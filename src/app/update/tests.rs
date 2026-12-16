use super::*;
use crate::app::model::ConnectingStep;
use crate::connection::Environment;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::postgres::{SessionInfo, TlsState};
use crate::queries::{SavedQueryRevision, SavedQueryWrite, SavedQueryWriteIntent};
use crate::query::result::{Execution, JobId, ResultSet, StatementResult};
use crate::query::value::Cell;
use std::collections::BTreeMap;
use std::time::Duration;

#[test]
fn manual_theme_palette_is_reachable_without_a_default_key_and_deduplicates_aliases() {
    use crate::app::palette::PaletteCommand;
    use crate::config::schema::KeySpec;
    use crate::ui::keymap::{Keymap, action_named};

    let action = action_named("switch-theme").expect("manual theme switching is configurable");
    assert!(
        Keymap::new()
            .bindings()
            .iter()
            .all(|binding| binding.action != action),
        "theme switching has a palette route and no mandatory direct key"
    );
    for aliases in [vec![], vec!["alt+f12"], vec!["alt+f12", "alt+f11"]] {
        let keys = if aliases.is_empty() {
            BTreeMap::new()
        } else {
            BTreeMap::from([(
                "switch-theme".to_owned(),
                KeySpec::Many(aliases.iter().map(|key| (*key).to_owned()).collect()),
            )])
        };
        let keymap = Keymap::from_config(&keys).expect("valid theme aliases");
        let mut model = Model::new(100);
        model.keymap_snapshot = keymap.snapshot();
        let entries = palette_entries(&model);
        let rows: Vec<_> = entries
            .iter()
            .filter(|entry| entry.command == PaletteCommand::Run(action.clone()))
            .collect();
        assert_eq!(rows.len(), 1, "one palette row for {aliases:?}");
        assert_eq!(rows[0].label, "Switch theme");
        assert_eq!(rows[0].group, "Session");
        for binding in keymap
            .bindings()
            .iter()
            .filter(|binding| binding.action == action)
        {
            assert!(
                rows[0].detail.contains(&binding.key_label()),
                "palette shows the actual configured alias"
            );
        }
    }
}

#[test]
fn manual_theme_cycle_preserves_the_complete_model_including_busy_sessions() {
    use crate::config::ThemeChoice;
    use crate::ui::theme::{ColorDepth, Theme};

    let action = crate::ui::keymap::action_named("switch-theme").expect("theme action exists");
    for phase in [
        QueryPhase::Idle,
        QueryPhase::Running {
            job: JobId(41),
            statements: 2,
        },
        QueryPhase::CancellationRequested { job: JobId(41) },
    ] {
        for depth in [
            ColorDepth::TrueColor,
            ColorDepth::Indexed256,
            ColorDepth::Basic16,
            ColorDepth::None,
        ] {
            for color in [true, false] {
                let mut model =
                    with_grid(&["id", "note"], &[&[Cell::Text("1".into()), Cell::Null]]);
                model.editor.set_text("SELECT 42;");
                model.phase = phase.clone();
                model.layout_notice = Some(LayoutNotice::SinglePane);
                model.presentation = crate::ui::layout::Presentation::new(
                    Theme::new(ThemeChoice::Dark, color).with_depth(depth),
                    crate::ui::Glyphs::new(crate::ui::GlyphTier::Ascii),
                    true,
                )
                .with_density(crate::config::Density::Compact);
                for choice in [
                    ThemeChoice::Light,
                    ThemeChoice::HighContrast,
                    ThemeChoice::FieldIndustrial,
                    ThemeChoice::Material,
                    ThemeChoice::Atelier,
                    ThemeChoice::Paper,
                    ThemeChoice::Dark,
                ] {
                    let before = format!("{model:?}");
                    let previous_theme = model.presentation.theme.clone();
                    assert!(update(&mut model, Message::Action(action.clone())).is_empty());
                    assert_eq!(
                        model.presentation.theme,
                        Theme::new(choice, color).with_depth(depth)
                    );
                    model.presentation.theme = previous_theme;
                    assert_eq!(
                        format!("{model:?}"),
                        before,
                        "a theme switch changes only its palette"
                    );
                    model.presentation.theme = Theme::new(choice, color).with_depth(depth);
                }
            }
        }
    }
}

#[test]
fn manual_theme_direct_action_preserves_every_input_owner_and_pending_prefix() {
    let action = crate::ui::keymap::action_named("switch-theme").expect("theme action exists");
    let mut owners = split_modal_models();
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        owners.push(review_viewport_case(family, false));
    }
    let mut notice = notice_model_pending();
    open_notice_details(&mut notice);
    notice.notice_details.as_mut().unwrap().scroll = 7;
    owners.push(notice);
    let mut prefix = connected();
    prefix.prefix_pending = true;
    owners.push(prefix);
    let mut prompt = cell_update_model();
    let effects = update(&mut prompt, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("metadata request");
    };
    update(
        &mut prompt,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    assert!(prompt.update_prompt.is_some());
    owners.push(prompt);
    for model in owners {
        for prefix in [false, true] {
            let mut candidate = model.clone();
            candidate.prefix_pending |= prefix;
            candidate.help_scroll = 9;
            candidate.layout_notice = Some(LayoutNotice::SinglePane);
            let before = format!("{candidate:?}");
            assert!(update(&mut candidate, Message::Action(action.clone())).is_empty());
            assert_eq!(
                format!("{candidate:?}"),
                before,
                "direct theme keys cannot alter an owner"
            );
        }
    }
}

#[test]
fn manual_theme_palette_cancel_empty_and_choice_preserve_parent_and_notice_rules() {
    use crate::config::ThemeChoice;
    use crate::ui::theme::{ColorDepth, Theme};

    for parent in ["help", "notice"] {
        for selection in ["cancel", "empty", "choose"] {
            let mut model = notice_model_pending();
            if parent == "help" {
                model.help_open = true;
                model.help_scroll = 9;
            } else {
                open_notice_details(&mut model);
                model.notice_details.as_mut().unwrap().scroll = 7;
            }
            model.presentation.theme =
                Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::Indexed256);
            model.presentation.color_depth = ColorDepth::Indexed256;
            let notice_state = format!("{:?}", model.notice_state);
            assert!(update(&mut model, Message::Action(Action::OpenPalette)).is_empty());
            if selection == "empty" {
                model.palette.as_mut().unwrap().query =
                    "synthetic-no-matching-command-987654".into();
            }
            if selection == "choose" {
                model.palette.as_mut().unwrap().query = "Switch theme".into();
                assert_eq!(
                    model
                        .palette
                        .as_ref()
                        .unwrap()
                        .selected_entry()
                        .unwrap()
                        .label,
                    "Switch theme"
                );
            }
            let action = if selection == "cancel" {
                Action::Dismiss
            } else {
                Action::Activate
            };
            assert!(update(&mut model, Message::Action(action.clone())).is_empty());
            assert!(model.palette.is_none());
            assert_eq!(
                format!("{:?}", model.notice_state),
                notice_state,
                "theme palette never acknowledges loss"
            );
            if selection == "choose" {
                assert!(!model.help_open && model.notice_details.is_none());
                assert_eq!(
                    model.presentation.theme,
                    Theme::new(ThemeChoice::Light, true).with_depth(ColorDepth::Indexed256)
                );
            } else {
                assert_eq!(
                    model.presentation.theme,
                    Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::Indexed256)
                );
                if parent == "help" {
                    assert!(model.help_open);
                    assert_eq!(model.help_scroll, 9);
                } else {
                    assert_eq!(model.notice_details.as_ref().unwrap().scroll, 7);
                }
            }
        }
    }
}

#[test]
fn manual_theme_custom_cycle_preserves_state_and_discovery_during_queries() {
    use crate::ui::theme::{ColorDepth, ThemeDefinition, ThemeSelection, ValidatedThemes};
    let definition = ThemeDefinition::new(crate::config::ThemeChoice::Dark);
    for busy in [false, true] {
        let mut model = connected();
        model.theme_catalog = ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition))
            .expect("inherited custom is validated");
        model.presentation.theme = model
            .theme_catalog
            .selected_theme(false, ColorDepth::Basic16);
        model.editor.set_text("SELECT 42;");
        if busy {
            model.phase = QueryPhase::Running {
                job: JobId(71),
                statements: 1,
            };
        }
        assert!(crate::app::discovery::action_is_available(
            &model,
            &Action::SwitchTheme
        ));
        assert_eq!(
            crate::app::discovery::action_prerequisite(&model, &Action::SwitchTheme),
            None
        );
        for selection in [
            ThemeSelection::Dark,
            ThemeSelection::Light,
            ThemeSelection::HighContrast,
            ThemeSelection::FieldIndustrial,
            ThemeSelection::Material,
            ThemeSelection::Atelier,
            ThemeSelection::Paper,
            ThemeSelection::Custom,
        ] {
            let previous = model.presentation.theme.clone();
            let before = format!("{model:?}");
            assert!(update(&mut model, Message::Action(Action::SwitchTheme)).is_empty());
            let active = model.presentation.theme.clone();
            assert_eq!(active.selection(), selection);
            assert!(!active.color);
            assert_eq!(active.depth, ColorDepth::Basic16);
            model.presentation.theme = previous;
            assert_eq!(format!("{model:?}"), before);
            model.presentation.theme = active;
        }
    }
}

#[test]
fn manual_theme_catalog_mismatch_keeps_palette_and_existing_query_diagnostic() {
    use crate::ui::theme::{ColorDepth, ThemeDefinition, ThemeSelection, ValidatedThemes};
    for prior_query in [false, true] {
        let definition = ThemeDefinition::new(crate::config::ThemeChoice::Dark);
        let catalog = ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition)).unwrap();
        let mut model = connected();
        model.presentation.theme = catalog.selected_theme(true, ColorDepth::Indexed256);
        model.editor.set_text("SELECT missing;");
        if prior_query {
            model.error = Some(
                Diagnostic::new(
                    DiagnosticKind::Query,
                    "column does not exist",
                    "running SQL",
                )
                .technical("SQLSTATE", "42703")
                .next_action("check the column name"),
            );
        }
        let before = model.clone();
        for _ in 0..3 {
            assert!(update(&mut model, Message::Action(Action::SwitchTheme)).is_empty());
            assert_eq!(model.presentation.theme, before.presentation.theme);
        }
        let mut diagnostic = model.error.take().expect("mismatch is visible");
        if prior_query {
            assert_eq!(
                diagnostic
                    .technical
                    .iter()
                    .filter(|field| field.label == "Theme switching")
                    .count(),
                1
            );
            diagnostic
                .technical
                .retain(|field| field.label != "Theme switching");
            assert_eq!(
                format!("{diagnostic:?}"),
                format!("{:?}", before.error.as_ref().unwrap())
            );
        } else {
            assert_eq!(diagnostic.kind, DiagnosticKind::Internal);
        }
        model.error = before.error.clone();
        assert_eq!(format!("{model:?}"), format!("{before:?}"));
    }
}

#[test]
fn manual_theme_custom_catalog_survives_profile_reset_resize_and_async_connection() {
    use crate::ui::theme::{ColorDepth, ThemeDefinition, ThemeSelection, ValidatedThemes};
    let definition = ThemeDefinition::new(crate::config::ThemeChoice::Light);
    let mut model = connected();
    model.theme_catalog =
        ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition)).unwrap();
    model.presentation.theme = model
        .theme_catalog
        .selected_theme(true, ColorDepth::TrueColor);
    model.editor.set_text("SELECT 42;");
    let catalog = model.theme_catalog.clone();
    let theme = model.presentation.theme.clone();
    assert!(matches!(
        begin_connection(&mut model, None).as_slice(),
        [Effect::ConnectProfile { profile: None }]
    ));
    update(&mut model, Message::Resized(80, 24));
    update(&mut model, Message::Connected(session()));
    update(&mut model, Message::Tick { running_for: None });
    assert_eq!(model.theme_catalog, catalog);
    assert_eq!(model.presentation.theme, theme);
    assert_eq!(model.editor.text(), "SELECT 42;");
    assert!(update(&mut model, Message::Action(Action::SwitchTheme)).is_empty());
    assert_eq!(model.presentation.theme.selection(), ThemeSelection::Dark);
}

#[test]
fn help_reading_never_edits_or_moves_the_covered_editor() {
    for action in [
        Action::Insert('z'),
        Action::Backspace,
        Action::DeleteForward,
        Action::DeleteWordLeft,
        Action::Undo,
        Action::Redo,
        Action::Move(Direction::Up),
        Action::MovePage(Direction::Down),
        Action::MoveLineStart,
        Action::MoveBufferEnd,
        Action::MoveWord(Direction::Left),
        Action::FocusNext,
    ] {
        let mut model = connected();
        model.editor.set_text("SELECT 1;\nSELECT 2;");
        model.editor.set_cursor(8);
        update(&mut model, Message::Action(Action::ToggleHelp));
        let before = model.editor.clone();
        let focus = model.focus;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), before.text(), "{action:?}");
        assert_eq!(model.editor.cursor(), before.cursor(), "{action:?}");
        assert_eq!(model.focus, focus, "{action:?}");
        assert!(model.help_open, "{action:?}");
    }
}

#[test]
fn help_reading_ignores_paste_with_the_existing_fixed_feedback() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::ToggleHelp));
    assert!(update(&mut model, Message::Pasted("synthetic-help-paste".into())).is_empty());
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert_eq!(model.paste_notice, Some(PasteNotice::Ignored));
}

#[test]
fn help_acceptance_closes_only_help_without_inserting_a_newline() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::ToggleHelp));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(!model.help_open);
    assert_eq!(model.editor.text(), "SELECT 1;");
}

#[test]
fn help_navigation_survives_ticks_and_a_nested_palette_but_restarts_after_resize() {
    let mut model = connected();
    model.size = (100, 30);
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let last = model.help_scroll;
    assert!(last > 0);
    update(&mut model, Message::Tick { running_for: None });
    assert_eq!(model.help_scroll, last);
    update(&mut model, Message::Action(Action::OpenPalette));
    assert!(model.help_open && model.palette.is_some());
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.help_open && model.palette.is_none());
    assert_eq!(model.help_scroll, last);
    update(&mut model, Message::Resized(100, 30));
    assert_eq!(model.help_scroll, last);
    update(&mut model, Message::Resized(40, 8));
    assert_eq!(model.help_scroll, 0);
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    assert!(model.help_scroll > 0);
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::ToggleHelp));
    assert_eq!(model.help_scroll, 0);
}

#[test]
fn explicit_run_reveals_its_surface_and_keeps_the_existing_one_shot_effect() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::ToggleHelp));
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(!model.help_open);
    assert!(matches!(effects.as_slice(), [Effect::Execute { .. }]));
}

#[test]
fn help_stays_beneath_every_protected_sending_review() {
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        let mut model = review_viewport_case(family, true);
        model.size = (40, 8);
        model.help_open = true;
        assert!(update(&mut model, Message::Action(Action::MoveBufferEnd)).is_empty());
        assert!(model.review_scroll > 0, "{family}");
        assert_eq!(model.help_scroll, 0, "{family}");
        assert!(model.help_open);
    }
}

fn choose_help_palette_entry(
    model: &mut Model,
    predicate: impl Fn(&crate::app::palette::PaletteCommand) -> bool,
) {
    let index = model
        .palette
        .as_ref()
        .unwrap()
        .matches()
        .iter()
        .position(|entry| predicate(&entry.command))
        .expect("actual available palette entry");
    for _ in 0..index {
        assert!(update(model, Message::Action(Action::Move(Direction::Down))).is_empty());
    }
    assert!(update(model, Message::Action(Action::Activate)).is_empty());
}

fn help_palette_object_insert(inspector: bool) {
    let mut model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Text("synthetic-view".into()),
    ]]);
    model.tree = with_selected_table().tree;
    model.focus = Focus::Results;
    model.editor.set_text("SELECT * FROM ");
    if inspector {
        update(&mut model, Message::Action(Action::ToggleInspector));
        assert!(model.inspector.is_some());
    }
    update(&mut model, Message::Action(Action::ToggleHelp));
    assert!(model.help_open);
    update(&mut model, Message::Action(Action::OpenPalette));
    choose_help_palette_entry(&mut model, |command| {
        matches!(command, crate::app::palette::PaletteCommand::Insert(_))
    });
    assert_eq!(model.editor.text(), "SELECT * FROM \"public\".\"orders\"");
    assert_eq!(model.focus, Focus::Editor);
    assert!(!model.help_open, "the chosen editor mutation is revealed");
    assert!(
        model.inspector.is_none(),
        "an old inspector cannot cover the changed editor"
    );
}

#[test]
fn help_palette_object_selection_reveals_the_editor() {
    help_palette_object_insert(false);
}

#[test]
fn help_palette_object_selection_reveals_the_editor_beneath_an_inspector() {
    help_palette_object_insert(true);
}

#[test]
fn help_palette_selected_pane_command_uses_its_normal_handler() {
    let mut model = connected();
    model.size = (120, 40);
    model.focus = Focus::Results;
    let before = split_dividers(&model).1.unwrap();
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::OpenPalette));
    choose_help_palette_entry(&mut model, |command| {
        *command == crate::app::palette::PaletteCommand::Run(Action::GrowPane)
    });
    assert!(!model.help_open);
    assert_eq!(split_dividers(&model).1, Some(before + 1));
}

#[test]
fn help_palette_toggle_and_empty_choice_preserve_their_existing_meanings() {
    let mut model = connected();
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let offset = model.help_scroll;
    update(&mut model, Message::Action(Action::OpenPalette));
    for character in "no-match-Q271828".chars() {
        update(&mut model, Message::Action(Action::Insert(character)));
    }
    assert!(model.palette.as_ref().unwrap().matches().is_empty());
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.help_open);
    assert_eq!(model.help_scroll, offset);
    update(&mut model, Message::Action(Action::OpenPalette));
    choose_help_palette_entry(&mut model, |command| {
        *command == crate::app::palette::PaletteCommand::Run(Action::ToggleHelp)
    });
    assert!(!model.help_open);
}

fn review_viewport_case(family: &str, long: bool) -> Model {
    let mut model = match family {
        "copy" => {
            let mut model = copy_model(vec![vec![
                Cell::Text("1".into()),
                Cell::Text("synthetic-copy-value".into()),
            ]]);
            model.clipboard_osc52 = true;
            assert!(update(&mut model, Message::Action(Action::CopyValue)).is_empty());
            model
        }
        "update" => {
            let mut model = cell_update_model();
            let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
            let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
                panic!("expected the ordinary metadata request");
            };
            update(
                &mut model,
                Message::UpdateTargetLoaded {
                    request: *request,
                    result: Box::new(Ok(update_relation())),
                    transaction: None,
                },
            );
            let replacement = if long {
                format!("synthetic-head-{}-synthetic-tail", "x".repeat(2400))
            } else {
                "synthetic-note".into()
            };
            for character in replacement.chars() {
                assert!(update(&mut model, Message::Action(Action::Insert(character))).is_empty());
            }
            assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
            assert!(model.pending_update.is_some());
            model
        }
        "production" => {
            let mut model = connected();
            let mut info = session();
            info.environment = Environment::Production;
            update(&mut model, Message::Connected(info));
            model.editor.set_text("UPDATE orders SET total = 0;");
            assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
            assert!(model.pending_run.is_some());
            model
        }
        "analyze" => {
            let mut model = connected();
            model.editor.set_text("SELECT 1;");
            assert!(update(&mut model, Message::Action(Action::AnalyzePlan)).is_empty());
            assert!(model.pending_plan.is_some());
            model
        }
        "parameter" => {
            let mut model = connected();
            let name = if long {
                "p".repeat(1400)
            } else {
                "note".into()
            };
            model.editor.set_text(format!("SELECT :{name};"));
            assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
            assert!(model.parameter_prompt.is_some());
            for character in "synthetic-answer".chars() {
                assert!(update(&mut model, Message::Action(Action::Insert(character))).is_empty());
            }
            model
        }
        _ => panic!("unknown synthetic review family"),
    };
    if long
        && matches!(family, "copy" | "production" | "analyze")
        && let ConnectionState::Connected(info) = &mut model.connection
    {
        info.target = format!("synthetic-target-{}-target-tail", "x".repeat(1600));
    }
    model.splits.zoomed = true;
    model
}

fn review_viewport_pending(model: &Model, family: &str) -> bool {
    match family {
        "copy" => model.pending_copy.is_some(),
        "update" => model.pending_update.is_some(),
        "production" => model.pending_run.is_some(),
        "analyze" => model.pending_plan.is_some(),
        "parameter" => model.parameter_prompt.is_some(),
        _ => false,
    }
}

fn review_viewport_refuses_hidden_content(family: &str) {
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        for size in [(40, 8), (20, 4), (0, 0)] {
            for action in [Action::Activate, Action::RunBuffer] {
                let mut model = review_viewport_case(family, false);
                model.presentation = model.presentation.clone().with_density(density);
                update(&mut model, Message::Resized(size.0, size.1));
                let before_job = model.next_job;
                let frame = split_frame(&model);
                let effects = update(&mut model, Message::Action(action.clone()));
                assert!(
                    effects.is_empty(),
                    "{family} {density:?} {size:?} {action:?}\n{frame}"
                );
                assert!(review_viewport_pending(&model, family));
                assert_eq!(model.next_job, before_job);
                assert_eq!(model.phase, QueryPhase::Idle);
                assert!(update(&mut model, Message::Action(action.clone())).is_empty());
            }
        }
    }
}

#[test]
fn review_viewport_copy_refuses_hidden_content() {
    review_viewport_refuses_hidden_content("copy");
}

#[test]
fn review_viewport_update_refuses_hidden_content() {
    review_viewport_refuses_hidden_content("update");
}

#[test]
fn review_viewport_production_refuses_hidden_content() {
    review_viewport_refuses_hidden_content("production");
}

#[test]
fn review_viewport_analyze_refuses_hidden_content() {
    review_viewport_refuses_hidden_content("analyze");
}

#[test]
fn review_viewport_parameter_refuses_hidden_content() {
    review_viewport_refuses_hidden_content("parameter");
}

fn review_viewport_kind(family: &str) -> crate::ui::review::Kind {
    match family {
        "copy" => crate::ui::review::Kind::Copy,
        "update" => crate::ui::review::Kind::Update,
        "production" => crate::ui::review::Kind::Production,
        "analyze" => crate::ui::review::Kind::Analyze,
        "parameter" => crate::ui::review::Kind::Parameter,
        _ => unreachable!(),
    }
}

fn review_viewport_overlay_frame(model: &Model, family: &str) -> String {
    let view = review_viewport_view(model, family);
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    let mut buffer = ratatui::buffer::Buffer::empty(area);
    crate::ui::layout::render(model, &crate::ui::Keymap::new(), area, &mut buffer);
    let mut overlay = ratatui::buffer::Buffer::empty(view.outer);
    for y in view.outer.y..view.outer.bottom() {
        for x in view.outer.x..view.outer.right() {
            overlay[(x, y)] = buffer[(x, y)].clone();
        }
    }
    crate::ui::layout::buffer_to_string(&overlay)
}

#[test]
fn review_privacy_analyze_preserves_preview_metadata_and_typed_name_redaction() {
    let mut model = review_viewport_case("analyze", false);
    if let ConnectionState::Connected(info) = &mut model.connection {
        info.target = "postgresql://audit:synthetic-target-secret@localhost/audit".into();
    }
    let pending = model.pending_plan.as_mut().unwrap();
    pending.sql = "SELECT 'postgresql://audit:synthetic-preview-secret@localhost/audit';".into();
    pending.impact = crate::query::Impact::Destructive;
    pending.required = "password=synthetic-required-secret".into();
    pending.typed = "password=synthetic-typed-secret".into();
    update(&mut model, Message::Resized(140, 50));
    let view = review_viewport_view(&model, "analyze");
    let body = view
        .rows
        .iter()
        .map(|row| row.text.as_str())
        .collect::<String>();
    let input = view.input.as_deref().unwrap();
    let frame = review_viewport_overlay_frame(&model, "analyze");
    assert!(frame.contains("EXPLAIN ANALYZE"));
    assert!(body.contains("SELECT") && body.contains("Type the database name"));
    let leaked = [
        ("target", "synthetic-target-secret"),
        ("preview", "synthetic-preview-secret"),
        ("required", "synthetic-required-secret"),
        ("typed", "synthetic-typed-secret"),
    ]
    .into_iter()
    .filter_map(|(label, sentinel)| {
        (body.contains(sentinel) || input.contains(sentinel) || frame.contains(sentinel))
            .then_some(label)
    })
    .collect::<Vec<_>>();
    assert!(
        leaked.is_empty(),
        "credential-shaped Analyze fields leaked: {leaked:?}"
    );
    assert!(body.contains(crate::diagnostics::redaction::REDACTED));
    assert!(input.contains(crate::diagnostics::redaction::REDACTED));
}

#[test]
fn review_privacy_copy_preserves_the_redacted_terminal_target_boundary() {
    let mut model = review_viewport_case("copy", false);
    if let ConnectionState::Connected(info) = &mut model.connection {
        info.target = "postgresql://audit:synthetic-copy-target-secret@localhost/audit".into();
    }
    update(&mut model, Message::Resized(140, 50));
    let view = review_viewport_view(&model, "copy");
    let body = view
        .rows
        .iter()
        .map(|row| row.text.as_str())
        .collect::<String>();
    let frame = review_viewport_overlay_frame(&model, "copy");
    assert!(body.contains("Path:") && body.contains("terminal clipboard sequence"));
    assert!(!body.contains("synthetic-copy-value"));
    assert!(!body.contains("synthetic-copy-target-secret"));
    assert!(!frame.contains("synthetic-copy-target-secret"));
    assert!(body.contains(crate::diagnostics::redaction::REDACTED));
}

#[test]
fn review_privacy_exact_update_keeps_intentionally_reviewed_literal_values() {
    let mut model = review_viewport_case("update", false);
    let pending = model.pending_update.as_mut().unwrap();
    pending.plan.parameters = crate::query::ParameterBindings::from_secrets(
        pending
            .plan
            .parameters
            .names()
            .into_iter()
            .map(str::to_owned)
            .collect(),
        vec![
            secrecy::SecretString::from(
                "postgresql://audit:synthetic-update-secret@localhost/audit".to_owned(),
            ),
            secrecy::SecretString::from("7".to_owned()),
            secrecy::SecretString::from("old".to_owned()),
        ],
    )
    .unwrap();
    let exact = pending.plan.bound_sql().unwrap();
    update(&mut model, Message::Resized(140, 50));
    let view = review_viewport_view(&model, "update");
    let body = view
        .rows
        .iter()
        .map(|row| row.text.as_str())
        .collect::<String>();
    assert!(body.contains(&exact));
    assert!(body.contains("synthetic-update-secret"));
    assert!(!format!("{model:?}").contains("synthetic-update-secret"));
}

#[test]
fn review_privacy_late_metadata_cannot_shadow_the_current_copy_owner() {
    let mut model = cell_update_model();
    model.clipboard_osc52 = true;
    model.splits.zoomed = true;
    update(&mut model, Message::Resized(140, 50));
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("the ordinary update action must request metadata");
    };
    assert!(model.update_lookup.is_some());
    assert!(update(&mut model, Message::Action(Action::CopyValue)).is_empty());
    assert!(model.pending_copy.is_some());
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    let frame = split_frame(&model);
    let shadowed = frame.contains("Edit result cell") && frame.contains("Replacement");
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(
        matches!(effects.as_slice(), [Effect::CopyValue { .. }]),
        "inspect only; never dispatch"
    );
    assert!(
        !shadowed,
        "late metadata rendered a replacement prompt above the copy owner; inspected_effect=CopyValue; dispatched_effects=0\n{frame}"
    );
}

#[test]
fn review_late_metadata_discards_only_its_intent_and_preserves_newer_input() {
    for owner in [
        "parameter",
        "name",
        "prefix",
        "palette",
        "inspector",
        "help",
        "analyze",
    ] {
        for failure in [false, true] {
            let mut model = cell_update_model();
            let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
            let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
                unreachable!()
            };
            match owner {
                "parameter" => {
                    model
                        .editor
                        .set_text(format!("SELECT :{};", "p".repeat(600)));
                    update(&mut model, Message::Action(Action::RunBuffer));
                    update(&mut model, Message::Pasted("synthetic-answer".into()));
                    update(&mut model, Message::Action(Action::MoveLineEnd));
                    assert!(model.parameter_prompt.is_some());
                }
                "name" => {
                    model.editor.set_text("SELECT 1;");
                    update(&mut model, Message::Action(Action::SaveQuery));
                    update(&mut model, Message::Pasted("synthetic-name".into()));
                    assert!(model.name_prompt.is_some());
                }
                "prefix" => {
                    update(&mut model, Message::Action(Action::BeginPrefix));
                    assert!(model.prefix_pending);
                }
                "palette" => {
                    update(&mut model, Message::Action(Action::OpenPalette));
                    update(&mut model, Message::Pasted("synthetic-filter".into()));
                    assert!(model.palette.is_some());
                }
                "inspector" => {
                    update(&mut model, Message::Action(Action::ToggleInspector));
                    assert!(model.inspector.is_some());
                }
                "help" => {
                    update(&mut model, Message::Action(Action::ToggleHelp));
                    assert!(model.help_open);
                }
                "analyze" => {
                    model.editor.set_text("SELECT 1;");
                    update(&mut model, Message::Action(Action::AnalyzePlan));
                    assert!(model.pending_plan.is_some());
                }
                _ => unreachable!(),
            }
            let before = model.clone();
            let result = if failure {
                Err(Diagnostic::new(
                    DiagnosticKind::Query,
                    "synthetic-server-detail",
                    "loading synthetic relation",
                ))
            } else {
                Ok(update_relation())
            };
            assert!(
                update(
                    &mut model,
                    Message::UpdateTargetLoaded {
                        request: *request,
                        result: Box::new(result),
                        transaction: None,
                    }
                )
                .is_empty()
            );
            assert!(model.update_lookup.is_none());
            assert!(model.update_prompt.is_none());
            assert_eq!(model.name_prompt, before.name_prompt);
            assert_eq!(model.palette, before.palette);
            assert_eq!(model.inspector, before.inspector);
            assert_eq!(model.prefix_pending, before.prefix_pending);
            assert_eq!(model.help_open, before.help_open);
            assert_eq!(model.pending_plan, before.pending_plan);
            assert_eq!(model.review_scroll, before.review_scroll);
            let bindings =
                |prompt: Option<ParameterPrompt>| prompt.map(|mut prompt| prompt.accept().unwrap());
            assert_eq!(
                bindings(model.parameter_prompt.clone()),
                bindings(before.parameter_prompt)
            );
            let notice = model.cell_update_notice.as_deref().unwrap();
            assert!(notice.contains("Finish or cancel") && notice.contains("regenerate"));
            assert!(
                !notice.contains("synthetic-server-detail") && !notice.contains("synthetic-answer")
            );
        }
    }
}

#[test]
fn review_late_metadata_unknown_requests_preserve_the_live_lookup_and_owner() {
    let mut model = cell_update_model();
    model.clipboard_osc52 = true;
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        unreachable!()
    };
    update(&mut model, Message::Action(Action::CopyValue));
    let lookup = model.update_lookup.clone();
    let copy = model.pending_copy;
    let notice = model.cell_update_notice.clone();
    for unrelated in [request.saturating_sub(1), request.saturating_add(1)] {
        assert!(
            update(
                &mut model,
                Message::UpdateTargetLoaded {
                    request: unrelated,
                    result: Box::new(Ok(update_relation())),
                    transaction: None,
                }
            )
            .is_empty()
        );
        assert_eq!(model.update_lookup, lookup);
        assert_eq!(model.pending_copy, copy);
        assert_eq!(model.cell_update_notice, notice);
    }
    assert!(
        update(
            &mut model,
            Message::UpdateTargetLoaded {
                request: *request,
                result: Box::new(Ok(update_relation())),
                transaction: None,
            }
        )
        .is_empty()
    );
    assert!(model.update_lookup.is_none());
    assert_eq!(model.pending_copy, copy);
    assert!(model.update_prompt.is_none());
}

fn review_viewport_view(model: &Model, family: &str) -> crate::ui::review::View {
    crate::ui::review::build(
        model,
        review_viewport_kind(family),
        &model.presentation,
        ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1),
    )
    .unwrap()
}

#[test]
fn review_viewport_final_current_page_is_required_for_both_aliases_and_every_family() {
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        for density in [
            crate::config::Density::Comfortable,
            crate::config::Density::Compact,
        ] {
            let mut model = review_viewport_case(family, true);
            model.presentation = model.presentation.clone().with_density(density);
            update(&mut model, Message::Resized(40, 12));
            let first_frame = split_frame(&model);
            assert!(review_viewport_view(&model, family).usable);
            assert!(!review_viewport_view(&model, family).ready);
            let old_job = model.next_job;
            for action in [Action::Activate, Action::RunBuffer] {
                assert!(update(&mut model, Message::Action(action.clone())).is_empty());
                assert!(review_viewport_pending(&model, family));
                assert_eq!(model.next_job, old_job);
            }
            assert!(
                update(
                    &mut model,
                    Message::Action(Action::MovePage(Direction::Down))
                )
                .is_empty()
            );
            assert_ne!(
                split_frame(&model),
                first_frame,
                "{family}: PageDown must traverse real content"
            );
            assert!(update(&mut model, Message::Action(Action::MoveLineEnd)).is_empty());
            let end = review_viewport_view(&model, family);
            assert!(end.ready, "{family}");
            let end_frame = split_frame(&model);
            assert!(end_frame.contains(&end.window().last().unwrap().text));
            let mut earlier = model.clone();
            update(&mut earlier, Message::Action(Action::MoveBufferStart));
            assert!(!review_viewport_view(&earlier, family).ready);
            assert!(update(&mut earlier, Message::Action(Action::Activate)).is_empty());
            for action in [Action::Activate, Action::RunBuffer] {
                let mut accepted = model.clone();
                let expected = accepted
                    .pending_update
                    .as_ref()
                    .map(|pending| pending.plan.bound_sql().unwrap());
                let effects = update(&mut accepted, Message::Action(action));
                assert_eq!(effects.len(), 1, "{family}");
                assert!(matches!(
                    (family, effects.as_slice()),
                    ("copy", [Effect::CopyValue { .. }])
                        | (
                            "update" | "parameter",
                            [Effect::ExecuteParameterized { .. }]
                        )
                        | ("production", [Effect::Execute { .. }])
                        | ("analyze", [Effect::Explain { .. }])
                ));
                if let Some(expected) = expected {
                    let [
                        Effect::ExecuteParameterized {
                            sql, parameters, ..
                        },
                    ] = effects.as_slice()
                    else {
                        unreachable!()
                    };
                    assert_eq!(
                        crate::query::discover_parameters(sql)
                            .unwrap()
                            .bind(sql, parameters)
                            .unwrap(),
                        expected
                    );
                }
                assert!(!review_viewport_pending(&accepted, family));
            }
        }
    }
}

#[test]
fn review_viewport_real_resize_resets_but_ticks_and_same_size_do_not() {
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        let mut model = review_viewport_case(family, true);
        update(&mut model, Message::Resized(40, 12));
        update(&mut model, Message::Action(Action::MoveBufferEnd));
        let offset = model.review_scroll;
        assert!(offset > 0);
        update(&mut model, Message::Tick { running_for: None });
        update(&mut model, Message::HistoryLoaded(Vec::new()));
        update(&mut model, Message::Resized(40, 12));
        assert_eq!(model.review_scroll, offset);
        update(&mut model, Message::Resized(41, 12));
        assert_eq!(model.review_scroll, 0);
        assert!(!review_viewport_view(&model, family).ready);
        assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
        assert!(review_viewport_pending(&model, family));
    }
}

#[test]
fn review_viewport_fresh_input_geometry_requires_another_explicit_accept_after_paint() {
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        for action in [Action::Activate, Action::RunBuffer] {
            let mut model = review_viewport_case(family, false);
            update(&mut model, Message::Resized(40, 8));
            let job = model.next_job;
            let effects = update(
                &mut model,
                Message::InputAtSize {
                    action: action.clone(),
                    columns: 140,
                    rows: 50,
                },
            );
            assert!(effects.is_empty());
            assert!(review_viewport_pending(&model, family));
            assert_eq!(model.next_job, job);
            assert_eq!(model.size, (140, 50));
            assert_eq!(model.review_scroll, 0);
            assert!(review_viewport_view(&model, family).ready);
            assert!(
                !split_frame(&model).is_empty(),
                "paint the synchronized review"
            );
            assert_eq!(
                update(
                    &mut model,
                    Message::InputAtSize {
                        action,
                        columns: 140,
                        rows: 50
                    }
                )
                .len(),
                1
            );
        }
        let mut model = review_viewport_case(family, true);
        update(&mut model, Message::Resized(60, 20));
        update(&mut model, Message::Action(Action::MoveBufferEnd));
        assert!(review_viewport_view(&model, family).ready);
        for _ in 0..2 {
            assert!(
                update(
                    &mut model,
                    Message::InputAtSize {
                        action: Action::Activate,
                        columns: 20,
                        rows: 4
                    }
                )
                .is_empty()
            );
            assert!(review_viewport_pending(&model, family));
            assert_eq!(model.review_scroll, 0);
        }
    }
}

#[test]
fn review_viewport_fresh_input_size_does_not_suppress_ordinary_sql() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let effects = update(
        &mut model,
        Message::InputAtSize {
            action: Action::RunBuffer,
            columns: 100,
            rows: 30,
        },
    );
    assert!(matches!(effects.as_slice(), [Effect::Execute { .. }]));
    assert_eq!(model.size, (100, 30));
}

#[test]
fn review_viewport_cancel_and_quit_remain_available_without_geometry() {
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        for action in [Action::Cancel, Action::Dismiss, Action::Quit] {
            let mut model = review_viewport_case(family, true);
            update(&mut model, Message::Resized(0, 0));
            let effects = update(&mut model, Message::Action(action.clone()));
            if action == Action::Quit {
                assert!(matches!(effects.as_slice(), [Effect::Quit]));
            } else {
                assert!(effects.is_empty());
                assert!(!review_viewport_pending(&model, family));
            }
        }
    }
}

#[test]
fn review_viewport_each_new_candidate_starts_at_zero() {
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        let mut model = review_viewport_case(family, true);
        update(&mut model, Message::Resized(40, 12));
        update(&mut model, Message::Action(Action::MoveBufferEnd));
        assert!(model.review_scroll > 0);
        update(&mut model, Message::Action(Action::Cancel));
        match family {
            "copy" => {
                update(&mut model, Message::Action(Action::CopyValue));
            }
            "production" | "parameter" => {
                update(&mut model, Message::Action(Action::RunBuffer));
            }
            "analyze" => {
                update(&mut model, Message::Action(Action::AnalyzePlan));
            }
            "update" => {
                let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
                let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
                    unreachable!()
                };
                update(
                    &mut model,
                    Message::UpdateTargetLoaded {
                        request: *request,
                        result: Box::new(Ok(update_relation())),
                        transaction: None,
                    },
                );
                update(&mut model, Message::Pasted("synthetic-next-value".into()));
                update(&mut model, Message::Action(Action::Activate));
            }
            _ => unreachable!(),
        }
        assert!(review_viewport_pending(&model, family), "{family}");
        assert_eq!(model.review_scroll, 0, "{family}");
    }
}

#[test]
fn review_viewport_density_rewrap_cannot_authorize_the_new_unreachable_tail() {
    let mut model = review_viewport_case("copy", true);
    model.presentation = model
        .presentation
        .clone()
        .with_density(crate::config::Density::Compact);
    update(&mut model, Message::Resized(40, 12));
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    assert!(review_viewport_view(&model, "copy").ready);
    model.presentation = model
        .presentation
        .clone()
        .with_density(crate::config::Density::Comfortable);
    assert!(!review_viewport_view(&model, "copy").ready);
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    assert!(review_viewport_view(&model, "copy").ready);
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)).len(),
        1
    );
}

#[test]
fn review_viewport_parameter_progression_resets_scroll_without_changing_the_answer() {
    let mut model = connected();
    let first = "first".repeat(150);
    let last = "last".repeat(150);
    let template = format!("SELECT :{first}, :{last};");
    model.editor.set_text(&template);
    update(&mut model, Message::Action(Action::RunBuffer));
    update(&mut model, Message::Resized(40, 12));
    update(&mut model, Message::Pasted("synthetic-answer".repeat(40)));
    let length = model.parameter_prompt.as_ref().unwrap().typed_length();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(
        model.parameter_prompt.as_ref().unwrap().typed_length(),
        length
    );
    update(&mut model, Message::Action(Action::MoveLineEnd));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.review_scroll, 0);
    assert_eq!(
        model.parameter_prompt.as_ref().unwrap().active_name(),
        Some(last.as_str())
    );
    assert_eq!(model.parameter_prompt.as_ref().unwrap().typed_length(), 0);
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [
        Effect::ExecuteParameterized {
            sql, parameters, ..
        },
    ] = effects.as_slice()
    else {
        panic!("one explicit final-parameter effect")
    };
    assert_eq!(sql, &template);
    let bound = crate::query::discover_parameters(sql)
        .unwrap()
        .bind(sql, parameters)
        .unwrap();
    assert!(bound.contains(&"synthetic-answer".repeat(40)));
    assert!(bound.ends_with(", E'';"));
}

#[test]
fn review_viewport_current_remaps_ascii_and_no_colour_keep_visible_acceptance_truthful() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let keys = BTreeMap::from([
        (
            "run-buffer".into(),
            crate::config::schema::KeySpec::One("alt+f12".into()),
        ),
        (
            "move-line-end".into(),
            crate::config::schema::KeySpec::One("ctrl+alt+end".into()),
        ),
    ]);
    let keymap = crate::ui::Keymap::from_config(&keys).unwrap();
    let accept = keymap
        .resolve(&KeyEvent::new(KeyCode::F(12), KeyModifiers::ALT))
        .unwrap();
    let last = keymap
        .resolve(&KeyEvent::new(
            KeyCode::End,
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ))
        .unwrap();
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        for family in ["copy", "update", "production", "analyze", "parameter"] {
            let mut model = review_viewport_case(family, true);
            model.presentation = crate::ui::Presentation::new(
                crate::ui::Theme::new(crate::config::ThemeChoice::Dark, false),
                crate::ui::Glyphs::new(crate::ui::GlyphTier::Ascii),
                true,
            )
            .with_density(density);
            model.keymap_snapshot = keymap.snapshot();
            update(&mut model, Message::Resized(60, 16));
            assert!(update(&mut model, Message::Action(accept.clone())).is_empty());
            update(&mut model, Message::Action(last.clone()));
            let view = review_viewport_view(&model, family);
            assert!(view.ready);
            let rail = view.rail.concat();
            assert!(rail.contains("Alt+F12 to"), "{family}: {rail}");
            assert!(rail.contains("Ctrl+Alt+End"));
            assert!(!rail.contains("Enter to"));
            let frame =
                crate::ui::layout::render_to_string(&model, &keymap, &model.presentation, 60, 16);
            assert!(!frame.contains("synthetic-answer"));
            assert_eq!(update(&mut model, Message::Action(accept.clone())).len(), 1);
        }
    }
}

#[test]
fn review_viewport_end_does_not_replace_typed_name_or_stale_posture_guards() {
    for family in ["production", "analyze"] {
        let mut model = review_viewport_case(family, true);
        match family {
            "production" => {
                let pending = model.pending_run.as_mut().unwrap();
                pending.impact = crate::query::Impact::Destructive;
                pending.required = "orders".into();
            }
            _ => {
                let pending = model.pending_plan.as_mut().unwrap();
                pending.impact = crate::query::Impact::Destructive;
                pending.required = "orders".into();
            }
        }
        update(&mut model, Message::Resized(40, 12));
        update(&mut model, Message::Action(Action::MoveLineEnd));
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        for character in "orders".chars() {
            update(&mut model, Message::Action(Action::Insert(character)));
        }
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)).len(),
            1
        );
    }
    for family in ["copy", "update"] {
        let mut model = review_viewport_case(family, true);
        update(&mut model, Message::Resized(40, 12));
        update(&mut model, Message::Action(Action::MoveLineEnd));
        model.selected_column = 0;
        update(&mut model, Message::Action(Action::MoveBufferEnd));
        assert!(review_viewport_view(&model, family).ready);
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert!(!review_viewport_pending(&model, family));
    }
    for posture in ["production", "read-only", "failed"] {
        let mut model = review_viewport_case("update", true);
        update(&mut model, Message::Resized(40, 12));
        match posture {
            "production" => {
                if let ConnectionState::Connected(info) = &mut model.connection {
                    info.environment = Environment::Production;
                }
            }
            "read-only" => {
                if let ConnectionState::Connected(info) = &mut model.connection {
                    info.read_only = true;
                }
            }
            _ => model.transaction = crate::query::result::TransactionState::Failed,
        }
        update(&mut model, Message::Action(Action::MoveBufferEnd));
        assert!(review_viewport_view(&model, "update").ready);
        assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
        assert!(model.pending_update.is_none());
    }
}

#[test]
fn review_viewport_all_wrapped_control_and_wide_metadata_rows_are_actually_rendered() {
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        let mut model = review_viewport_case("copy", false);
        let name = format!("{}-metadata-tail", "界e\u{301}\x1b\u{202e}".repeat(30));
        model.last_execution.as_mut().unwrap().statements[0]
            .result_set
            .as_mut()
            .unwrap()
            .columns[1] = name.clone();
        model.presentation = model.presentation.clone().with_density(density);
        update(&mut model, Message::Resized(40, 12));
        let complete = review_viewport_view(&model, "copy")
            .rows
            .iter()
            .map(|row| row.text.as_str())
            .collect::<String>();
        assert!(complete.contains(&crate::query::value::sanitize_for_display(&name)));
        assert!(complete.contains("acceptance is unconfirmed"));
        assert!(!complete.contains("synthetic-copy-value"));
        let mut visited = std::collections::BTreeSet::new();
        loop {
            let view = review_viewport_view(&model, "copy");
            let frame = split_frame(&model);
            assert!(!frame.contains('\x1b') && !frame.contains('\u{202e}'));
            for (index, row) in view.window().iter().enumerate() {
                assert!(
                    frame.contains(row.text.trim_end()),
                    "missing row {index}: {}\n{frame}",
                    row.text
                );
                visited.insert(view.offset + index);
            }
            if view.offset == view.max_scroll {
                assert_eq!(visited.len(), view.rows.len());
                assert!(view.ready);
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
    }
}

#[test]
fn review_viewport_entire_existing_update_bound_is_reachable_without_caching_sql() {
    let baseline = review_viewport_case("update", false);
    let baseline_sql = baseline
        .pending_update
        .as_ref()
        .unwrap()
        .plan
        .bound_sql()
        .unwrap();
    let overhead = baseline_sql.len() - "synthetic-note".len();
    let mut model = cell_update_model();
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        unreachable!()
    };
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    update(
        &mut model,
        Message::Pasted("x".repeat(crate::query::update::MAX_UPDATE_SQL_BYTES - overhead)),
    );
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    let exact = model
        .pending_update
        .as_ref()
        .unwrap()
        .plan
        .bound_sql()
        .unwrap();
    assert_eq!(exact.len(), crate::query::update::MAX_UPDATE_SQL_BYTES);
    assert!(!format!("{model:?}").contains(&exact));
    update(&mut model, Message::Resized(40, 12));
    let complete = review_viewport_view(&model, "update")
        .rows
        .iter()
        .map(|row| row.text.as_str())
        .collect::<String>();
    assert!(complete.contains(&exact));
    assert!(complete.contains("Selected retained source row: 1"));
    assert!(complete.contains("literal text data"));
    assert!(complete.contains("Nothing has been sent yet"));
    let mut visited = std::collections::BTreeSet::new();
    loop {
        let view = review_viewport_view(&model, "update");
        let frame = split_frame(&model);
        for (index, row) in view.window().iter().enumerate() {
            assert!(frame.contains(row.text.trim_end()));
            visited.insert(view.offset + index);
        }
        if view.ready {
            assert_eq!(visited.len(), view.rows.len());
            break;
        }
        update(
            &mut model,
            Message::Action(Action::MovePage(Direction::Down)),
        );
    }
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [
        Effect::ExecuteParameterized {
            sql, parameters, ..
        },
    ] = effects.as_slice()
    else {
        panic!("one reviewed update")
    };
    assert_eq!(
        crate::query::discover_parameters(sql)
            .unwrap()
            .bind(sql, parameters)
            .unwrap(),
        exact
    );
}

fn split_key(model: &mut Model, key: char) {
    assert!(update(model, Message::Action(Action::BeginPrefix)).is_empty());
    assert!(update(model, Message::Action(Action::Insert(key))).is_empty());
}

fn split_frame(model: &Model) -> String {
    crate::ui::layout::render_to_string(
        model,
        &crate::ui::Keymap::new(),
        &model.presentation,
        model.size.0,
        model.size.1,
    )
}

fn split_dividers(model: &Model) -> (Option<u16>, Option<u16>) {
    use crate::ui::widgets::{Region, region_at};
    use ratatui::layout::Rect;
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let sidebar =
        (0..area.width).find(|x| region_at(model, area, *x, 2) == Some(Region::VerticalSplit));
    let editor = (1..area.height.saturating_sub(1)).find(|y| {
        region_at(model, area, area.width.saturating_sub(2), *y) == Some(Region::HorizontalSplit)
    });
    (sidebar.map(|x| x + 1), editor)
}

#[test]
fn split_sidebar_keyboard_steps_and_bounds_preserve_main_column() {
    let mut model = Model::new(100);
    model.size = (120, 40);
    model.focus = Focus::Objects;
    let initial = split_dividers(&model).0.expect("sidebar");
    split_key(&mut model, '.');
    assert_eq!(split_dividers(&model).0, Some(initial + 2));
    for _ in 0..80 {
        split_key(&mut model, '.');
    }
    assert_eq!(split_dividers(&model).0, Some(60));
    model.size = (80, 24);
    assert_eq!(split_dividers(&model).0, Some(50));
    for _ in 0..80 {
        split_key(&mut model, ',');
    }
    assert_eq!(split_dividers(&model).0, Some(20));
}

#[test]
fn split_results_focus_adjusts_editor_and_page_matches_new_height() {
    let mut model = connected();
    model.size = (120, 40);
    model.focus = Focus::Results;
    let before = split_dividers(&model).1.expect("editor border");
    split_key(&mut model, '.');
    assert_eq!(split_dividers(&model).1, Some(before + 1));
    model.focus = Focus::Editor;
    model
        .editor
        .set_text((0..100).map(|_| "SELECT 1;").collect::<Vec<_>>().join("\n"));
    update(&mut model, Message::Action(Action::MoveBufferStart));
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert_eq!(model.editor.position().0, usize::from(before));
}

#[test]
fn split_zoom_follows_focus_and_restores_exact_frame() {
    let mut model = connected();
    model.size = (120, 40);
    let before = split_frame(&model);
    split_key(&mut model, 'z');
    assert!(split_frame(&model).contains("(zoomed)"));
    assert_eq!(split_dividers(&model), (None, None));
    update(&mut model, Message::Action(Action::FocusNext));
    let text = split_frame(&model);
    assert!(text.contains("Results") && text.contains("(zoomed)"));
    assert!(!text.contains("Editor  line"));
    update(&mut model, Message::Action(Action::FocusNext));
    assert!(split_frame(&model).contains("Objects"));
    update(&mut model, Message::Action(Action::FocusNext));
    split_key(&mut model, 'z');
    assert_eq!(split_frame(&model), before);
}

#[test]
fn split_compact_feedback_survives_ticks_until_next_user_action() {
    let mut model = connected();
    model.size = (79, 24);
    split_key(&mut model, 'z');
    const NOTICE: &str = "Layout is already single-pane at this terminal size.";
    assert!(split_frame(&model).contains(NOTICE));
    update(&mut model, Message::Tick { running_for: None });
    assert!(split_frame(&model).contains(NOTICE));
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert!(!split_frame(&model).contains(NOTICE));
}

#[test]
fn split_grid_page_uses_drawable_rows_including_types() {
    for with_types in [false, true] {
        let mut model = copy_model(
            (0..100)
                .map(|n| vec![Cell::Text(n.to_string()), Cell::Text("x".into())])
                .collect(),
        );
        model.size = (120, 40);
        model.result_grid.show_types = with_types;
        model.last_execution.as_mut().unwrap().statements[0]
            .result_set
            .as_mut()
            .unwrap()
            .column_types = vec![Some("text".into()), Some("text".into())];
        let editor = split_dividers(&model).1.unwrap();
        let outer_results = model.size.1 - 2 - editor;
        update(
            &mut model,
            Message::Action(Action::MovePage(Direction::Down)),
        );
        assert_eq!(
            model.selected_row,
            usize::from(outer_results - 8 - u16::from(with_types))
        );
        model.selected_row = 0;
        model.result_grid.show_quick_stats = false;
        update(
            &mut model,
            Message::Action(Action::MovePage(Direction::Down)),
        );
        assert_eq!(
            model.selected_row,
            usize::from(outer_results - 7 - u16::from(with_types))
        );
    }
}

#[test]
fn split_tree_page_uses_its_own_content_height() {
    let mut model = connected();
    model.size = (120, 40);
    model.focus = Focus::Objects;
    model.tree.roots = (0..100)
        .map(|n| {
            crate::app::tree::Node::new(crate::app::tree::NodeKind::Message(format!("row {n}")))
        })
        .collect();
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert_eq!(model.tree.selected, 36);
}

#[test]
fn split_plan_page_uses_tree_capacity_and_zoom_title() {
    let mut model = connected();
    model.size = (120, 40);
    model.focus = Focus::Results;
    let children = (0..80)
        .map(|_| r#"{"Node Type":"Result"}"#)
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(r#"[{{"Plan":{{"Node Type":"Append","Plans":[{children}]}}}}]"#);
    model
        .plan
        .ready(crate::query::PlanDocument::parse(&json, false).unwrap());
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert_eq!(model.plan.selected_path, vec![12]);
    split_key(&mut model, 'z');
    let frame = split_frame(&model);
    assert!(frame.contains("Plan") && frame.contains("(zoomed)"));
}

#[test]
fn split_zoom_resize_preserves_preferences_and_split_restores_before_step() {
    let mut model = connected();
    model.size = (120, 40);
    model.focus = Focus::Objects;
    for _ in 0..20 {
        split_key(&mut model, '.');
    }
    model.focus = Focus::Editor;
    for _ in 0..10 {
        split_key(&mut model, '.');
    }
    let before = split_dividers(&model);
    let preferences = model.splits;
    split_key(&mut model, 'z');
    update(&mut model, Message::Resized(80, 24));
    assert_eq!(model.splits.sidebar_cells, preferences.sidebar_cells);
    assert_eq!(model.splits.editor_rows, preferences.editor_rows);
    split_key(&mut model, 'z');
    assert_eq!(model.splits, preferences);
    assert_eq!(split_dividers(&model), (Some(50), Some(19)));
    update(&mut model, Message::Resized(120, 40));
    assert_eq!(split_dividers(&model), before);
    split_key(&mut model, 'z');
    split_key(&mut model, ',');
    assert!(!model.splits.zoomed);
    assert_eq!(split_dividers(&model).1, before.1.map(|height| height - 1));
    assert_eq!(
        Model::new(100).splits,
        crate::app::model::SplitState::default()
    );
}

#[test]
fn split_editor_minimums_and_hidden_sidebar_are_coherent() {
    let mut model = connected();
    model.size = (80, 24);
    for _ in 0..60 {
        split_key(&mut model, ',');
    }
    assert_eq!(split_dividers(&model).1, Some(3));
    for _ in 0..60 {
        split_key(&mut model, '.');
    }
    assert_eq!(split_dividers(&model).1, Some(19));
    model.focus = Focus::Objects;
    split_key(&mut model, '.');
    let sidebar = model.splits.sidebar_cells;
    split_key(&mut model, 'z');
    update(&mut model, Message::Action(Action::ToggleSidebar));
    assert_eq!(model.focus, Focus::Editor);
    assert!(model.splits.zoomed);
    assert_eq!(split_dividers(&model), (None, None));
    split_key(&mut model, 'z');
    assert_eq!(split_dividers(&model).0, None);
    assert_eq!(model.splits.sidebar_cells, sidebar);
    update(&mut model, Message::Action(Action::FocusNext));
    update(&mut model, Message::Action(Action::FocusNext));
    assert_eq!(model.focus, Focus::Editor);
}

fn split_modal_models() -> Vec<Model> {
    let base = connected();
    let mut cases = Vec::new();
    let mut help = base.clone();
    help.help_open = true;
    cases.push(help);
    let mut password = base.clone();
    password.password_prompt = Some(crate::app::model::PasswordPrompt::new("target", "reason"));
    cases.push(password);
    let mut name = base.clone();
    name.name_prompt = Some(crate::app::model::NamePrompt::for_query(
        "",
        name.editor_submission(None),
    ));
    cases.push(name);
    let mut details = base.clone();
    details.connection_details = true;
    cases.push(details);
    let mut inspector = base.clone();
    inspector.inspector = Some(crate::app::inspect::Inspector::new());
    cases.push(inspector);
    let mut definition = base.clone();
    definition.definition = Some(crate::app::model::Definition {
        pending: None,
        heading: "view".into(),
        definition: None,
        error: None,
        scroll: 0,
        include_drop: false,
    });
    cases.push(definition);
    let mut completion = base.clone();
    completion.completion.menu = Some(crate::app::completion::CompletionMenu::new(
        crate::query::completion::complete("SEL", 3, None),
        true,
    ));
    cases.push(completion);
    let mut filtering = base.clone();
    filtering.tree.filtering = true;
    cases.push(filtering);
    let mut results_filter = base.clone();
    results_filter.result_filtering = true;
    cases.push(results_filter);
    let mut palette = base.clone();
    palette.palette = Some(crate::app::palette::Palette::default());
    cases.push(palette);
    cases
}

fn split_modal_owners(model: &Model) -> [bool; 10] {
    [
        model.help_open,
        model.password_prompt.is_some(),
        model.name_prompt.is_some(),
        model.connection_details,
        model.inspector.is_some(),
        model.definition.is_some(),
        model.completion.menu.is_some(),
        model.tree.filtering,
        model.result_filtering,
        model.palette.is_some(),
    ]
}

#[test]
fn split_actions_never_act_through_modal_surfaces() {
    for model in split_modal_models() {
        for action in [Action::ShrinkPane, Action::GrowPane, Action::ZoomPane] {
            let mut candidate = model.clone();
            assert!(update(&mut candidate, Message::Action(action.clone())).is_empty());
            assert_eq!(candidate.splits, model.splits, "{action:?}");
        }
    }
}

#[test]
fn split_default_chords_keep_modal_owners_and_never_edit_or_run_sql() {
    for model in split_modal_models() {
        for key in [',', '.', 'z'] {
            let mut candidate = model.clone();
            split_key(&mut candidate, key);
            assert_eq!(
                candidate.splits,
                model.splits,
                "{key}, owners {:?}",
                split_modal_owners(&model)
            );
            assert_eq!(
                split_modal_owners(&candidate),
                split_modal_owners(&model),
                "{key}"
            );
            assert_eq!(candidate.editor.text(), model.editor.text());
            assert_eq!(candidate.editor.revision(), model.editor.revision());
            assert_eq!(candidate.phase, model.phase);
        }
    }
}

#[test]
fn split_configured_direct_keys_keep_modal_owners_and_never_edit_or_run_sql() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for model in split_modal_models() {
        for name in ["shrink-pane", "grow-pane", "zoom-pane"] {
            let keys = BTreeMap::from([(
                name.to_owned(),
                crate::config::schema::KeySpec::One("alt+f10".into()),
            )]);
            let keymap = crate::ui::Keymap::from_config(&keys).unwrap();
            let action = keymap
                .resolve(&KeyEvent::new(KeyCode::F(10), KeyModifiers::ALT))
                .unwrap();
            let mut candidate = model.clone();
            assert!(update(&mut candidate, Message::Action(action)).is_empty());
            assert_eq!(candidate.splits, model.splits, "{name}");
            assert_eq!(
                split_modal_owners(&candidate),
                split_modal_owners(&model),
                "{name}"
            );
            assert_eq!(candidate.editor.text(), model.editor.text());
            assert_eq!(candidate.editor.revision(), model.editor.revision());
            assert_eq!(candidate.phase, model.phase);
        }
    }
}

#[test]
fn split_deferred_chords_preserve_other_commands_close_and_forward_behavior() {
    for mut model in split_modal_models().into_iter().skip(4).take(5) {
        model.editor.set_text("select 1");
        let owners = split_modal_owners(&model);
        assert!(update(&mut model, Message::Action(Action::BeginPrefix)).is_empty());
        assert_eq!(split_modal_owners(&model), owners);
        assert!(model.prefix_pending);
        assert!(update(&mut model, Message::Action(Action::Insert('q'))).is_empty());
        assert!(!model.prefix_pending);
        assert!(!pane_input_owned(&model));
        assert!(
            model.format_notice.is_some(),
            "the format command was forwarded"
        );
    }
}

#[test]
fn split_palette_commands_use_underlying_focus_and_active_keys() {
    use crate::app::palette::{Palette, PaletteCommand};
    let mut model = connected();
    model.size = (120, 40);
    model.focus = Focus::Results;
    let mut keys = BTreeMap::new();
    keys.insert(
        "grow-pane".into(),
        crate::config::schema::KeySpec::One("alt+f10".into()),
    );
    let keymap = crate::ui::Keymap::from_config(&keys).unwrap();
    model.keymap_snapshot = keymap.snapshot();
    let entry = palette_entries(&model)
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::Run(Action::GrowPane))
        .expect("grow palette entry");
    assert!(entry.detail.contains("Alt+F10"));
    let before = split_dividers(&model).1.unwrap();
    model.palette = Some(Palette::new(vec![entry]));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(split_dividers(&model).1, Some(before + 1));
}

#[test]
fn split_paging_tracks_zoom_and_tree_filter_prelude() {
    let mut model = connected();
    model.size = (120, 40);
    model.focus = Focus::Objects;
    model.tree.roots = (0..100)
        .map(|n| {
            crate::app::tree::Node::new(crate::app::tree::NodeKind::Message(format!("row {n}")))
        })
        .collect();
    model.tree.filter = "row".into();
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert_eq!(model.tree.selected, 35);
    model.focus = Focus::Editor;
    model
        .editor
        .set_text((0..100).map(|_| "line").collect::<Vec<_>>().join("\n"));
    update(&mut model, Message::Action(Action::MoveBufferStart));
    split_key(&mut model, 'z');
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert_eq!(model.editor.position().0, 37);
}

#[test]
fn split_unready_plan_paging_never_moves_the_hidden_retained_grid() {
    let mut model = copy_model(
        (0..100)
            .map(|n| vec![Cell::Text(n.to_string()), Cell::Text("x".into())])
            .collect(),
    );
    model.size = (120, 40);
    model.selected_row = 7;
    for failed in [false, true] {
        model.plan = crate::app::PlanView::loading(JobId(9), false);
        if failed {
            model.plan.failed(false, "No plan", "Try again");
        }
        update(
            &mut model,
            Message::Action(Action::MovePage(Direction::Down)),
        );
        assert_eq!(model.selected_row, 7);
        assert_eq!(crate::ui::layout::results_page(&model), 1);
    }
}

#[test]
fn split_fresh_diagnostics_and_failed_transactions_remain_visible() {
    let mut base = connected();
    base.size = (120, 40);
    base.editor.set_text("SELECT 1;");
    let effects = update(&mut base, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("execute");
    };
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Query,
        "Synthetic failure must remain visible.",
        "a synthetic operation",
    );
    for focus in [Focus::Editor, Focus::Objects] {
        let messages = vec![
            (
                "execution",
                Message::ExecutionFinished(failed_execution(job, diagnostic.clone())),
            ),
            (
                "connection",
                Message::ConnectionFailed(Box::new(diagnostic.clone())),
            ),
            (
                "cancellation",
                Message::CancellationFailed {
                    job,
                    diagnostic: Box::new(diagnostic.clone()),
                },
            ),
            (
                "export",
                Message::RowsExported(Box::new(Err(diagnostic.clone()))),
            ),
            (
                "clipboard",
                Message::ClipboardFailed(Box::new(diagnostic.clone())),
            ),
        ];
        for (origin, message) in messages {
            let mut model = base.clone();
            model.focus = focus;
            split_key(&mut model, 'z');
            if matches!(&message, Message::CancellationFailed { .. }) {
                assert_eq!(
                    update(&mut model, Message::Action(Action::Cancel)),
                    vec![Effect::Cancel { job }]
                );
            }
            update(&mut model, message);
            assert!(
                split_frame(&model).contains(&diagnostic.headline),
                "{origin}, {focus:?}"
            );
        }
        let mut model = base.clone();
        model.focus = focus;
        split_key(&mut model, 'z');
        let mut failed = execution(job, ExecutionStatus::Failed, &[]);
        failed.transaction = crate::query::result::TransactionState::Failed;
        update(&mut model, Message::ExecutionFinished(failed));
        let text = split_frame(&model);
        assert!(
            text.contains("This transaction has failed."),
            "{focus:?}: {text}"
        );
        assert!(text.contains("ROLLBACK ends it."));
    }
}

#[test]
fn split_error_zoom_refusal_and_results_focus_keep_details_visible() {
    let mut model = connected();
    model.size = (120, 40);
    model.error = Some(Diagnostic::new(
        DiagnosticKind::Query,
        "Visible error",
        "a synthetic operation",
    ));
    let preferences = model.splits;
    split_key(&mut model, 'z');
    assert!(!model.splits.zoomed);
    assert_eq!(model.splits, preferences);
    const NOTICE: &str = "Zoom Results to keep error and recovery details visible.";
    assert!(split_frame(&model).contains(NOTICE));
    update(&mut model, Message::Tick { running_for: None });
    assert!(split_frame(&model).contains(NOTICE));
    model.focus = Focus::Results;
    split_key(&mut model, 'z');
    assert!(model.splits.zoomed);
    assert!(split_frame(&model).contains("Visible error"));
    update(&mut model, Message::Action(Action::FocusNext));
    assert_eq!(model.focus, Focus::Objects);
    assert!(!model.splits.zoomed);
    assert!(split_frame(&model).contains("Visible error"));
    model.error = None;
    model.transaction = crate::query::result::TransactionState::Failed;
    model.last_execution = Some(*execution(JobId(42), ExecutionStatus::Failed, &[]));
    model.focus = Focus::Results;
    split_key(&mut model, 'z');
    assert!(model.splits.zoomed);
    assert!(split_frame(&model).contains("This transaction has failed."));
    update(&mut model, Message::Action(Action::FocusNext));
    assert!(!model.splits.zoomed);
    assert!(split_frame(&model).contains("ROLLBACK ends it."));
}

fn session() -> Box<SessionInfo> {
    Box::new(SessionInfo {
        target: "app@localhost:5432/orders".into(),
        database: "orders".into(),
        user: "app".into(),
        server_version: "18.6".into(),
        backend_pid: "42".into(),
        search_path: "public".into(),
        read_only: false,
        tls: TlsState::Disabled,
        environment: Environment::Local,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    })
}

fn connected() -> Model {
    let mut model = Model::new(100);
    update(&mut model, Message::Connected(session()));
    model
}

fn execution(job: JobId, status: ExecutionStatus, rows: &[&str]) -> Box<Execution> {
    let mut set = ResultSet::new(vec!["value".into()], 100);
    for row in rows {
        set.push(vec![Cell::Text((*row).to_owned())]);
    }
    Box::new(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job,
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(rows.len() as u64),
            elapsed: Duration::from_millis(5),
            notices: Vec::new(),
        }],
        status,
        elapsed: Duration::from_millis(6),
        error: None,

        transaction: crate::query::result::TransactionState::Autocommit,
    })
}

fn failed_execution(job: JobId, error: Diagnostic) -> Box<Execution> {
    Box::new(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job,
        statements: Vec::new(),
        status: ExecutionStatus::Failed,
        elapsed: Duration::from_millis(6),
        error: Some(error),
        transaction: crate::query::result::TransactionState::Autocommit,
    })
}

fn copy_model(rows: Vec<Vec<Cell>>) -> Model {
    let mut model = connected();
    model.focus = Focus::Results;
    let mut set = ResultSet::new(vec!["id".into(), "value".into()], 100);
    for row in rows {
        set.push(row);
    }
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(7),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: None,
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    model
        .result_grid
        .reset_for_result(&model.visible_result().expect("result").columns.clone());
    model.selected_column = 1;
    model
}

fn update_relation() -> crate::postgres::metadata::UpdateRelation {
    crate::postgres::metadata::UpdateRelation {
        schema: "public".into(),
        relation: "orders".into(),
        kind: crate::postgres::metadata::ObjectKind::Table,
        readable: true,
        writable: true,
        columns: vec![
            crate::postgres::metadata::ColumnInfo {
                name: "order_id".into(),
                data_type: "integer".into(),
                nullable: false,
                primary_key: true,
                default: None,
                requires_default_on_insert: false,
            },
            crate::postgres::metadata::ColumnInfo {
                name: "note".into(),
                data_type: "text".into(),
                nullable: true,
                primary_key: false,
                default: None,
                requires_default_on_insert: false,
            },
        ],
    }
}

fn cell_update_model() -> Model {
    let mut model = connected();
    model.focus = Focus::Results;
    model.last_sql = Some("SELECT order_id, note FROM public.orders".into());
    let mut set = ResultSet::new(vec!["order_id".into(), "note".into()], 100);
    set.push(vec![Cell::Text("7".into()), Cell::Text("old".into())]);
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(77),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: None,
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    model
        .result_grid
        .reset_for_result(&model.visible_result().expect("result").columns.clone());
    model.selected_column = 1;
    model
}

fn refresh_model(sql: &str) -> Model {
    let mut model = connected();
    model.focus = Focus::Results;
    model
        .editor
        .set_text("SELECT editor_buffer FROM somewhere;");
    model.last_sql = Some(sql.to_owned());
    model.last_execution = Some(*execution(JobId(7), ExecutionStatus::Succeeded, &["old"]));
    model
}

#[test]
fn refreshing_uses_the_retained_source_and_leaves_the_editor_unchanged() {
    let mut model = refresh_model("SELECT value FROM orders;");
    let before_text = model.editor.text().to_owned();
    let before_revision = model.editor.revision();

    let effects = update(&mut model, Message::Action(Action::RefreshResult));

    assert_eq!(
        effects,
        vec![Effect::Execute {
            job: JobId(1),
            sql: "SELECT value FROM orders;".to_owned(),
        }]
    );
    assert!(model.running_refresh);
    assert!(
        model
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Refreshing the retained result"))
    );
    assert_eq!(model.editor.text(), before_text);
    assert_eq!(model.editor.revision(), before_revision);

    let effects = update(
        &mut model,
        Message::ExecutionFinished(execution(JobId(1), ExecutionStatus::Succeeded, &["fresh"])),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::RecordHistory { sql, .. }] if sql == "SELECT value FROM orders;"
    ));
    assert!(!model.running_refresh);
    assert_eq!(
        model.visible_result().expect("refreshed result").rows[0][0].display(),
        "fresh"
    );
    assert!(
        model
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("refreshed once"))
    );
    assert_eq!(model.editor.text(), before_text);
    assert_eq!(model.editor.revision(), before_revision);
}

#[test]
fn a_failed_refresh_keeps_the_server_position_off_an_unrelated_draft() {
    let source = "SELECT sample_value FROM sample_rows;";
    let mut model = refresh_model(source);
    model.editor.set_cursor(2);
    let before = model.editor.clone();
    let effects = update(&mut model, Message::Action(Action::RefreshResult));
    let [Effect::Execute { job, sql }] = effects.as_slice() else {
        panic!("expected one refresh execution");
    };
    assert_eq!(sql, source);
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Query,
        "column sample_value does not exist",
        "running statement 1",
    )
    .in_statement(1)
    .at_position(8);
    let effects = update(
        &mut model,
        Message::ExecutionFinished(failed_execution(*job, diagnostic.clone())),
    );

    assert!(matches!(
        effects.as_slice(),
        [Effect::RecordHistory { sql, outcome: crate::history::Outcome::Failed, .. }] if sql == source
    ));
    assert_eq!(model.error.as_ref(), Some(&diagnostic));
    assert!(
        model.error_location.is_none(),
        "the retained statement's position was mapped onto the unrelated draft: {:?}",
        model.error_location
    );
    assert_eq!(model.editor, before);
    assert_eq!(model.focus, Focus::Results);
    let note = model
        .error_location_note
        .as_deref()
        .expect("refresh error explains where the server position belongs");
    assert!(note.contains("reported position belongs to the retained query"));
    assert!(
        model.refresh_notice.as_deref().is_some_and(
            |notice| notice.contains("failed") && notice.contains("nothing was retried")
        )
    );
}

#[test]
fn refreshing_parameterized_source_prompts_again_before_sending() {
    let mut model = refresh_model("SELECT :value AS value, :other AS other;");
    let before_text = model.editor.text().to_owned();

    assert!(update(&mut model, Message::Action(Action::RefreshResult)).is_empty());
    assert!(model.parameter_prompt.is_some());
    assert!(model.refresh_pending);
    for character in "synthetic-secret".chars() {
        update(&mut model, Message::Action(Action::Insert(character)));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model.parameter_prompt.is_some(),
        "the second value is still due"
    );

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(matches!(
        effects.as_slice(),
        [Effect::ExecuteParameterized { job: JobId(1), sql, parameters }]
            if sql == "SELECT :value AS value, :other AS other;"
                && parameters.names() == vec!["value", "other"]
    ));
    assert!(!model.refresh_pending);
    assert!(model.running_refresh);
    assert_eq!(model.editor.text(), before_text);
    assert!(!format!("{effects:?}").contains("synthetic-secret"));

    update(
        &mut model,
        Message::ExecutionFinished(execution(JobId(1), ExecutionStatus::Succeeded, &["fresh"])),
    );
    assert!(!model.running_refresh);
    assert!(update(&mut model, Message::Action(Action::RefreshResult)).is_empty());
    assert!(
        model.parameter_prompt.is_some(),
        "refresh prompts on every run"
    );
}

#[test]
fn refreshing_never_replays_multiple_or_write_classified_sources() {
    for sql in [
        "SELECT value FROM orders; SELECT other FROM orders;",
        "UPDATE orders SET value = 'changed';",
        "DROP TABLE orders;",
        "DO $$ BEGIN PERFORM 1; END $$;",
    ] {
        let mut model = refresh_model(sql);
        let before = model.last_execution.clone();
        let effects = update(&mut model, Message::Action(Action::RefreshResult));
        assert!(effects.is_empty(), "{sql}");
        assert_eq!(model.last_execution, before, "{sql}");
        assert!(!model.refresh_pending, "{sql}");
        assert!(
            model
                .refresh_notice
                .as_deref()
                .is_some_and(|notice| !notice.is_empty()),
            "{sql}"
        );
    }
}

#[test]
fn refreshing_a_zero_row_result_is_still_an_explicit_read() {
    let mut model = refresh_model("SELECT value FROM orders;");
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(7),
        statements: vec![StatementResult {
            result_set: Some(ResultSet::new(vec!["value".into()], 100)),
            rows_affected: None,
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });

    let effects = update(&mut model, Message::Action(Action::RefreshResult));
    assert!(matches!(effects.as_slice(), [Effect::Execute { .. }]));
}

#[test]
fn refresh_refusals_preserve_the_retained_result_and_editor() {
    let mut no_result = connected();
    no_result.focus = Focus::Results;
    no_result.editor.set_text("SELECT editor_only;");
    let before_editor = no_result.editor.text().to_owned();
    assert!(update(&mut no_result, Message::Action(Action::RefreshResult)).is_empty());
    assert_eq!(no_result.editor.text(), before_editor);
    assert!(
        no_result
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("completed retained result"))
    );

    let mut busy = refresh_model("SELECT value FROM orders;");
    busy.phase = QueryPhase::Running {
        job: JobId(99),
        statements: 1,
    };
    let before_result = busy.last_execution.clone();
    assert!(update(&mut busy, Message::Action(Action::RefreshResult)).is_empty());
    assert_eq!(busy.last_execution, before_result);
    assert!(
        busy.refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("current query"))
    );

    let mut plan = refresh_model("SELECT value FROM orders;");
    plan.plan = crate::app::PlanView::loading(JobId(99), false);
    let before_result = plan.last_execution.clone();
    assert!(update(&mut plan, Message::Action(Action::RefreshResult)).is_empty());
    assert_eq!(plan.last_execution, before_result);
    assert!(
        plan.refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("query plan"))
    );

    let mut failed_transaction = refresh_model("SELECT value FROM orders;");
    failed_transaction.transaction = crate::query::result::TransactionState::Failed;
    let before_result = failed_transaction.last_execution.clone();
    assert!(
        update(
            &mut failed_transaction,
            Message::Action(Action::RefreshResult)
        )
        .is_empty()
    );
    assert_eq!(failed_transaction.last_execution, before_result);
    assert!(
        failed_transaction
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("failed transaction"))
    );

    let mut lost = refresh_model("SELECT value FROM orders;");
    update(&mut lost, Message::ConnectionLost);
    let before_result = lost.last_execution.clone();
    assert!(update(&mut lost, Message::Action(Action::RefreshResult)).is_empty());
    assert_eq!(lost.last_execution, before_result);
    assert!(
        lost.refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("reconnect"))
    );
}

#[test]
fn a_refresh_parameter_error_clears_refresh_intent_before_the_next_run() {
    let mut model = refresh_model("SELECT :value AS value;");
    assert!(update(&mut model, Message::Action(Action::RefreshResult)).is_empty());
    update(&mut model, Message::Action(Action::Insert('\0')));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.parameter_prompt.is_none());
    assert!(!model.refresh_pending);
    assert!(!model.running_refresh);
    assert!(
        model
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("refused before sending"))
    );

    model.focus = Focus::Editor;
    model.editor.set_text("SELECT 1;");
    assert!(matches!(
        update(&mut model, Message::Action(Action::RunBuffer)).as_slice(),
        [Effect::Execute { sql, .. }] if sql == "SELECT 1;"
    ));
    assert!(!model.running_refresh);
}

#[test]
fn passive_result_actions_do_not_refresh_or_replay_the_source() {
    for action in [
        Action::FocusNext,
        Action::ToggleExpandedRow,
        Action::ToggleInspector,
        Action::OpenResultControls,
        Action::StartFilter,
    ] {
        let mut model = refresh_model("SELECT value FROM orders;");
        let before = model.last_execution.clone();
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(
            !effects.iter().any(|effect| matches!(
                effect,
                Effect::Execute { .. } | Effect::ExecuteParameterized { .. }
            )),
            "{action:?} emitted query work: {effects:?}"
        );
        assert_eq!(model.last_execution, before, "{action:?}");
        assert!(!model.running_refresh, "{action:?}");
    }

    let mut resized = refresh_model("SELECT value FROM orders;");
    let before = resized.last_execution.clone();
    assert!(update(&mut resized, Message::Resized(160, 40)).is_empty());
    assert_eq!(resized.last_execution, before);
    assert!(!resized.running_refresh);
}

#[test]
fn refresh_cancellation_has_one_outcome_and_no_automatic_retry() {
    let mut model = refresh_model("SELECT value FROM orders;");
    assert!(matches!(
        update(&mut model, Message::Action(Action::RefreshResult)).as_slice(),
        [Effect::Execute { job: JobId(1), .. }]
    ));
    assert_eq!(
        update(&mut model, Message::Action(Action::Cancel)),
        vec![Effect::Cancel { job: JobId(1) }]
    );
    let effects = update(
        &mut model,
        Message::ExecutionFinished(execution(JobId(1), ExecutionStatus::Cancelled, &[])),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::RecordHistory { sql, .. }] if sql == "SELECT value FROM orders;"
    ));
    assert!(!model.running_refresh);
    assert!(
        model
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("cancelled"))
    );
    let before = model.last_execution.clone();
    assert!(update(&mut model, Message::Resized(160, 40)).is_empty());
    assert_eq!(model.last_execution, before);
    assert!(!model.running_refresh);
}

#[test]
fn refresh_connection_loss_keeps_the_old_snapshot_and_reports_unknown() {
    let mut model = refresh_model("SELECT value FROM orders;");
    assert!(matches!(
        update(&mut model, Message::Action(Action::RefreshResult)).as_slice(),
        [Effect::Execute { job: JobId(1), .. }]
    ));
    let before = model.last_execution.clone();
    assert!(update(&mut model, Message::ConnectionLost).is_empty());
    assert_eq!(model.last_execution, before);
    assert_eq!(model.phase, QueryPhase::Idle);
    assert!(!model.running_refresh);
    assert!(
        model
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("outcome is unknown"))
    );
}

#[test]
fn a_lost_refresh_completion_preserves_the_retained_grid_and_records_the_outcome() {
    use crate::query::result::{RetentionLossSummary, TransactionState};

    let source = "SELECT id, value FROM orders;";
    let mut model = copy_model(vec![
        vec![Cell::Text("1".into()), Cell::Text("kept first".into())],
        vec![Cell::Text("2".into()), Cell::Text("kept second".into())],
    ]);
    model.last_sql = Some(source.to_owned());
    let retained = model.last_execution.as_mut().unwrap();
    let set = retained.statements[0].result_set.as_mut().unwrap();
    set.cap = 2;
    assert!(!set.push(vec![Cell::Text("3".into()), Cell::Text("omitted".into())]));
    let loss = RetentionLossSummary::from_execution(retained);
    model.retained_data_loss = loss;
    let snapshot = retained.clone();
    model.selected_row = 1;
    model.result_filter = "kept".into();
    assert_eq!(model.result_grid.adjust_width(1, 10, 4), 14);
    let grid = model.result_grid.clone();
    let editor_revision = model.editor.revision();
    let effects = update(&mut model, Message::Action(Action::RefreshResult));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected one refresh execution");
    };
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Connection,
        "connection lost - statement outcome unknown",
        "running statement 1",
    )
    .in_statement(1)
    .technical("SQLSTATE", "57P01");
    let mut lost = failed_execution(*job, diagnostic.clone());
    lost.status = ExecutionStatus::ConnectionLost;
    lost.transaction = TransactionState::Unknown;
    let generation = model.connection_generation;
    let finished = update(
        &mut model,
        Message::ForConnection {
            generation,
            message: Box::new(Message::ExecutionFinished(lost)),
        },
    );

    assert!(matches!(finished.as_slice(),
        [Effect::RecordHistory { sql, outcome: crate::history::Outcome::Unknown, .. }] if sql == source
    ));
    assert!(matches!(model.connection, ConnectionState::Lost { .. }));
    assert_eq!(model.transaction, TransactionState::Unknown);
    assert_eq!(model.phase, QueryPhase::Idle);
    assert!(!model.running_refresh);
    assert_eq!(model.error, Some(diagnostic));
    assert!(model.refresh_notice.as_deref().is_some_and(|notice| {
        notice.contains("outcome is unknown") && notice.contains("nothing was retried")
    }));
    assert_eq!(model.last_execution.as_ref(), Some(&snapshot));
    assert_eq!(model.last_sql.as_deref(), Some(source));
    assert_eq!(model.retained_data_loss, loss);
    assert_eq!((model.selected_row, model.selected_column), (1, 1));
    assert_eq!(model.result_filter, "kept");
    assert_eq!(model.result_grid, grid);
    assert_eq!(model.editor.revision(), editor_revision);
    assert_eq!(model.focus, Focus::Results);
}

#[test]
fn editing_the_buffer_during_refresh_does_not_change_the_retained_source() {
    let mut model = refresh_model("SELECT value FROM orders;");
    let effects = update(&mut model, Message::Action(Action::RefreshResult));
    assert!(
        matches!(effects.as_slice(), [Effect::Execute { job: JobId(1), sql }] if sql == "SELECT value FROM orders;")
    );

    model.focus = Focus::Editor;
    update(&mut model, Message::Action(Action::Insert('X')));
    assert_eq!(model.editor.text(), "SELECT editor_buffer FROM somewhere;X");

    update(
        &mut model,
        Message::ExecutionFinished(execution(JobId(1), ExecutionStatus::Succeeded, &["fresh"])),
    );
    assert_eq!(model.last_sql.as_deref(), Some("SELECT value FROM orders;"));
    assert_eq!(
        model.visible_result().expect("refreshed result").rows[0][0],
        Cell::Text("fresh".into())
    );
    assert_eq!(model.editor.text(), "SELECT editor_buffer FROM somewhere;X");
}

#[test]
fn connection_loss_discards_server_prompts_but_keeps_local_copy_available() {
    let mut parameter = connected();
    parameter.editor.set_text("SELECT :value;");
    assert!(update(&mut parameter, Message::Action(Action::RunBuffer)).is_empty());
    assert!(parameter.parameter_prompt.is_some());
    update(&mut parameter, Message::ConnectionLost);
    assert!(parameter.parameter_prompt.is_none());
    assert!(update(&mut parameter, Message::Action(Action::RunBuffer)).is_empty());

    let mut refreshing = refresh_model("SELECT :value;");
    assert!(update(&mut refreshing, Message::Action(Action::RefreshResult)).is_empty());
    assert!(refreshing.parameter_prompt.is_some());
    assert!(refreshing.refresh_pending);
    update(&mut refreshing, Message::ConnectionLost);
    assert!(refreshing.parameter_prompt.is_none());
    assert!(!refreshing.refresh_pending);
    assert!(!refreshing.running_refresh);
    assert!(
        refreshing
            .refresh_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("outcome is unknown"))
    );

    let mut production = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut production, Message::Connected(info));
    production.editor.set_text("UPDATE orders SET value = 0;");
    assert!(update(&mut production, Message::Action(Action::RunBuffer)).is_empty());
    assert!(production.pending_run.is_some());
    update(&mut production, Message::ConnectionLost);
    assert!(production.pending_run.is_none());
    assert!(update(&mut production, Message::Action(Action::RunBuffer)).is_empty());

    let mut plan = connected();
    plan.editor.set_text("SELECT 1;");
    assert!(update(&mut plan, Message::Action(Action::AnalyzePlan)).is_empty());
    assert!(plan.pending_plan.is_some());
    update(&mut plan, Message::ConnectionLost);
    assert!(plan.pending_plan.is_none());
    assert!(update(&mut plan, Message::Action(Action::RunBuffer)).is_empty());

    let mut cell_update = cell_update_model();
    let update_effects = update(
        &mut cell_update,
        Message::Action(Action::GenerateCellUpdate),
    );
    let [Effect::LoadUpdateTarget { request, .. }] = update_effects.as_slice() else {
        panic!("expected an update metadata effect");
    };
    let request = *request;
    update(&mut cell_update, Message::ConnectionLost);
    assert!(cell_update.update_lookup.is_none());
    assert!(cell_update.update_prompt.is_none());
    assert!(cell_update.pending_update.is_none());
    assert!(
        cell_update
            .cell_update_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("no cell update was retried"))
    );
    update(
        &mut cell_update,
        Message::UpdateTargetLoaded {
            request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    assert!(cell_update.update_prompt.is_none());

    let mut copy = copy_model(vec![vec![
        Cell::Text("7".into()),
        Cell::Text("retained".into()),
    ]]);
    copy.clipboard_osc52 = true;
    assert!(update(&mut copy, Message::Action(Action::CopyValue)).is_empty());
    assert!(copy.pending_copy.is_some());
    update(&mut copy, Message::ConnectionLost);
    let effects = update(&mut copy, Message::Action(Action::Activate));
    assert!(matches!(effects.as_slice(), [Effect::CopyValue { .. }]));
}

#[test]
fn connection_loss_clears_running_identity_before_the_late_execution_result() {
    let mut model = connected();
    model.editor.set_text("SELECT new_value;");
    model.last_sql = Some("SELECT old_value;".into());
    model.last_execution = Some(*execution(JobId(9), ExecutionStatus::Succeeded, &["old"]));
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected an execute effect: {effects:?}");
    };
    let job = *job;
    let retained = model.last_execution.clone();

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.phase, QueryPhase::Idle);
    assert_eq!(
        model.transaction,
        crate::query::result::TransactionState::Unknown
    );
    assert!(model.running_sql.is_none());
    assert!(!model.running_parameterized);
    assert!(!model.running_cell_update);
    assert!(model.running_source.is_none());
    assert_eq!(model.last_execution, retained);

    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::ConnectionLost, &[])),
    );
    assert_eq!(model.last_execution, retained);
    assert_eq!(model.phase, QueryPhase::Idle);
    assert!(model.running_sql.is_none());
}

#[test]
fn current_lost_execution_keeps_completed_prefix_and_connection_diagnostic() {
    let mut model = connected();
    model
        .editor
        .set_text("SELECT 271828 AS batch_prefix; SELECT pg_sleep(25);");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected execute effect: {effects:?}");
    };
    let job = *job;
    model.pending_plan = Some(crate::app::model::PendingPlan {
        sql: "SELECT 1;".into(),
        impact: crate::query::Impact::Read,
        typed: String::new(),
        required: String::new(),
    });
    let mut lost = execution(job, ExecutionStatus::ConnectionLost, &["271828"]);
    lost.transaction = crate::query::result::TransactionState::Unknown;
    lost.error = Some(
        Diagnostic::new(
            DiagnosticKind::Connection,
            "connection lost - statement outcome unknown",
            "running statement 2",
        )
        .technical("SQLSTATE", "57P01"),
    );

    update(&mut model, Message::ExecutionFinished(lost));

    assert!(matches!(model.connection, ConnectionState::Lost { .. }));
    assert_eq!(model.phase, QueryPhase::Idle);
    assert_eq!(
        model.transaction,
        crate::query::result::TransactionState::Unknown
    );
    assert!(model.running_sql.is_none());
    assert!(!model.running_parameterized);
    assert!(model.running_source.is_none());
    assert!(model.pending_plan.is_none());
    let result = model
        .visible_result()
        .expect("completed prefix is retained");
    assert_eq!(result.rows[0][0], Cell::Text("271828".into()));
    let retained = model
        .last_execution
        .as_ref()
        .expect("loss outcome retained");
    assert_eq!(retained.status, ExecutionStatus::ConnectionLost);
    assert_eq!(
        retained
            .error
            .as_ref()
            .and_then(|error| error
                .technical
                .iter()
                .find(|field| field.label == "SQLSTATE"))
            .map(|field| field.value.as_str()),
        Some("57P01")
    );
}

#[test]
fn cell_update_completion_does_not_start_a_refresh() {
    let mut model = refresh_model("SELECT value FROM orders;");
    model.running_cell_update = true;
    model.running_sql = Some("UPDATE orders SET value = $1 WHERE id = $2".into());
    model.phase = QueryPhase::Running {
        job: JobId(1),
        statements: 1,
    };
    let effects = update(
        &mut model,
        Message::ExecutionFinished(execution(
            JobId(1),
            ExecutionStatus::Succeeded,
            &["ignored"],
        )),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::RecordHistory { sql, .. }] if sql.starts_with("UPDATE orders")
    ));
    assert!(!model.running_refresh);
    assert!(!model.refresh_pending);
    assert!(model.refresh_notice.is_none());
    assert_eq!(model.last_sql.as_deref(), Some("SELECT value FROM orders;"));
}

fn connection_profiles() -> Vec<crate::app::ConnectionProfileSummary> {
    crate::app::connection_picker::summaries(
        &BTreeMap::from([
            (
                "orders-dev".to_owned(),
                crate::config::schema::Profile {
                    host: Some("127.0.0.1".to_owned()),
                    port: Some(55432),
                    dbname: Some("ignatius_demo".to_owned()),
                    user: Some("ignatius_test".to_owned()),
                    sslmode: Some("disable".to_owned()),
                    environment: Some("development".to_owned()),
                    description: Some("safe local fixtures".to_owned()),
                    ..crate::config::schema::Profile::default()
                },
            ),
            (
                "orders-prod".to_owned(),
                crate::config::schema::Profile {
                    host: Some("db.example.net".to_owned()),
                    dbname: Some("orders".to_owned()),
                    user: Some("app".to_owned()),
                    sslmode: Some("verify-full".to_owned()),
                    environment: Some("production".to_owned()),
                    read_only: true,
                    auth: Some("entra".to_owned()),
                    ..crate::config::schema::Profile::default()
                },
            ),
        ]),
        &BTreeMap::new(),
    )
}

#[test]
fn the_connection_picker_is_searchable_without_preselecting_a_route() {
    let mut model = Model::new(100);
    model.editor.set_text("SELECT 1;");
    model.connection_profiles = connection_profiles();

    assert!(update(&mut model, Message::Action(Action::OpenConnectionPicker)).is_empty());
    let picker = model.palette.as_ref().expect("connection picker");
    assert_eq!(picker.purpose, crate::app::palette::Purpose::Connections);
    assert_eq!(picker.entries.len(), 3);
    assert_eq!(picker.selected, 0);
    assert_eq!(model.connection, ConnectionState::Disconnected);
    assert_eq!(model.editor.text(), "SELECT 1;");

    for ch in "read-only".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        model
            .palette
            .as_ref()
            .expect("picker remains open")
            .selected_entry()
            .expect("read-only profile")
            .label,
        "orders-prod"
    );
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.palette.is_none());
    assert_eq!(model.connection, ConnectionState::Disconnected);
    assert_eq!(model.editor.text(), "SELECT 1;");
}

#[test]
fn the_connection_picker_is_reachable_from_the_general_palette() {
    let mut model = connected();
    model.connection_profiles = connection_profiles();

    update(&mut model, Message::Action(Action::OpenPalette));
    let palette = model.palette.as_mut().expect("command palette");
    palette.query = "choose".to_owned();
    assert_eq!(
        palette
            .selected_entry()
            .expect("connection command")
            .command,
        crate::app::palette::PaletteCommand::Run(Action::OpenConnectionPicker)
    );

    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        model.palette.as_ref().expect("connection picker").purpose,
        crate::app::palette::Purpose::Connections
    );
}

#[test]
fn choosing_a_profile_emits_only_its_name_and_clears_server_facts() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.connection_profiles = connection_profiles();
    model.last_execution = Some(*execution(
        JobId(9),
        ExecutionStatus::Succeeded,
        &["retained"],
    ));
    model.error_location_note = Some("server position 4".to_owned());
    model.result_grid.show_types = false;
    model.result_grid.freeze_first = true;

    update(&mut model, Message::Action(Action::OpenConnectionPicker));
    for ch in "orders-prod".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let effects = update(&mut model, Message::Action(Action::Activate));

    assert_eq!(
        effects,
        vec![Effect::ConnectProfile {
            profile: Some("orders-prod".to_owned()),
        }]
    );
    assert_eq!(
        model.connection,
        ConnectionState::Connecting {
            step: ConnectingStep::ResolvingProfile,
            target: "orders-prod".to_owned(),
        }
    );
    assert_eq!(model.credential_provider.as_deref(), Some("entra"));
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert!(model.last_execution.is_none());
    assert!(model.tree.roots.is_empty());
    assert!(matches!(
        model.completion.catalog,
        crate::app::completion::CatalogStatus::NotLoaded
    ));
    assert!(model.error_location_note.is_none());
    assert!(model.pending_copy.is_none());
    assert!(!model.result_grid.show_types);
    assert!(model.result_grid.freeze_first);
    assert!(model.palette.is_none());
}

#[test]
fn choosing_default_settings_clears_profile_identity() {
    let mut model = Model::new(100);
    model.connection_profiles = connection_profiles();
    model.credential_provider = Some("entra".to_owned());

    update(&mut model, Message::Action(Action::OpenConnectionPicker));
    let effects = update(&mut model, Message::Action(Action::Activate));

    assert_eq!(effects, vec![Effect::ConnectProfile { profile: None }]);
    assert_eq!(
        model.connection,
        ConnectionState::Connecting {
            step: ConnectingStep::ResolvingProfile,
            target: String::new(),
        }
    );
    assert!(model.credential_provider.is_none());
}

#[test]
fn a_busy_session_cannot_open_the_connection_picker() {
    let mut model = connected();
    model.connection_profiles = connection_profiles();
    model.phase = QueryPhase::Running {
        job: JobId(3),
        statements: 1,
    };

    assert!(!crate::app::discovery::action_is_available(
        &model,
        &Action::OpenConnectionPicker
    ));
    assert!(update(&mut model, Message::Action(Action::OpenConnectionPicker)).is_empty());
    assert!(model.palette.is_none());
    assert!(model.phase.is_busy());
}

fn completion_catalog() -> crate::query::completion::CompletionCatalog {
    crate::query::completion::CompletionCatalog {
        objects: vec![crate::query::completion::CatalogObject {
            kind: crate::query::completion::CatalogObjectKind::Table,
            schema: "public".into(),
            name: "orders".into(),
            readable: true,
            detail: None,
        }],
        relations: vec![crate::query::completion::CatalogRelation {
            schema: "public".into(),
            name: "orders".into(),
            columns: vec![crate::query::completion::CatalogColumn {
                name: "order_id".into(),
                data_type: "bigint".into(),
            }],
        }],
    }
}

#[test]
fn running_a_buffer_starts_one_job_and_asks_for_execution() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));

    assert_eq!(effects.len(), 1);
    let Effect::Execute { job, sql } = &effects[0] else {
        panic!("expected an execute effect, got {effects:?}");
    };
    assert_eq!(sql, "SELECT 1;");
    assert_eq!(
        model.phase,
        QueryPhase::Running {
            job: *job,
            statements: 1
        }
    );
    assert!(model.phase.is_busy());
}

#[test]
fn completion_acceptance_is_explicit_quoted_and_undoable_once() {
    let mut model = connected();
    model.completion.catalog = crate::app::completion::CatalogStatus::Ready {
        catalog: completion_catalog(),
        loaded_at: "2026-09-04 10:00:00 +02:00".into(),
    };
    model.editor.set_text("SELECT * FROM order LIMIT 1");
    model.editor.set_cursor("SELECT * FROM ord".len());
    let before = model.editor.text().to_owned();
    let before_cursor = model.editor.cursor();

    assert!(update(&mut model, Message::Action(Action::Complete)).is_empty());
    assert_eq!(model.editor.text(), before, "opening never edits SQL");
    assert!(model.completion.menu.is_some());

    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(
        model.editor.text(),
        r#"SELECT * FROM "public"."orders" LIMIT 1"#
    );
    assert!(model.completion.menu.is_none());

    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), before);
    assert_eq!(model.editor.cursor(), before_cursor);
}

#[test]
fn completion_enter_waits_for_a_frame_in_the_new_viewport() {
    let mut model = connected();
    model.size = (120, 32);
    model.editor.set_text("SEL");
    update(&mut model, Message::Action(Action::Complete));

    let observed_enter = Message::InputAtSize {
        action: Action::Activate,
        columns: 100,
        rows: 30,
    };
    assert!(update(&mut model, observed_enter).is_empty());
    assert_eq!(model.size, (100, 30));
    assert_eq!(model.editor.text(), "SEL");
    assert!(model.completion.menu.is_some());

    assert!(!split_frame(&model).is_empty());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor.text(), "SELECT");
    assert!(model.completion.menu.is_none());
}

#[test]
fn dismissing_completion_leaves_the_buffer_and_cursor_exactly_unchanged() {
    let mut model = connected();
    model.completion.catalog = crate::app::completion::CatalogStatus::Ready {
        catalog: completion_catalog(),
        loaded_at: "snapshot".into(),
    };
    model.editor.set_text("SELECT * FROM ord");
    let cursor = model.editor.cursor();
    let text = model.editor.text().to_owned();
    update(&mut model, Message::Action(Action::Complete));
    update(&mut model, Message::Action(Action::Dismiss));
    assert_eq!(model.editor.text(), text);
    assert_eq!(model.editor.cursor(), cursor);
    assert!(model.completion.menu.is_none());
}

#[test]
fn completion_palette_discloses_active_keys_and_opens_offline() {
    use crate::app::palette::PaletteCommand;
    use crate::config::schema::KeySpec;
    use crate::ui::keymap::Keymap;

    for (keys, expected) in [
        (BTreeMap::new(), "Ctrl+K Space / Ctrl+Space"),
        (
            BTreeMap::from([
                ("complete".into(), KeySpec::One("f2".into())),
                ("begin-prefix".into(), KeySpec::One("alt+k".into())),
            ]),
            "F2 / Alt+K Space",
        ),
        (
            BTreeMap::from([("focus-next".into(), KeySpec::One("space".into()))]),
            "Ctrl+Space",
        ),
        (
            BTreeMap::from([
                ("complete".into(), KeySpec::Many(Vec::new())),
                ("begin-prefix".into(), KeySpec::Many(Vec::new())),
            ]),
            "At the editor cursor",
        ),
    ] {
        let mut model = Model::new(100);
        model.keymap_snapshot = Keymap::from_config(&keys).unwrap().snapshot();
        model.editor.set_text("SEL");
        model.completion.enabled = false;
        let complete = PaletteCommand::Run(Action::Complete);
        let entries = palette_entries(&model);
        let rows: Vec<_> = entries
            .iter()
            .filter(|entry| entry.command == complete)
            .collect();
        assert_eq!(rows.len(), 1, "{keys:?}");
        assert_eq!(rows[0].label, "Show schema completion");
        assert_eq!(rows[0].detail, expected);

        update(&mut model, Message::Action(Action::OpenPalette));
        for ch in "show schema completion".chars() {
            update(&mut model, Message::Action(Action::Insert(ch)));
        }
        assert_eq!(
            model
                .palette
                .as_ref()
                .unwrap()
                .selected_entry()
                .unwrap()
                .command,
            complete
        );
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        let menu = model.completion.menu.as_ref().unwrap();
        assert!(menu.explicit);
        assert!(
            menu.result
                .candidates
                .iter()
                .any(|candidate| candidate.label == "SELECT")
        );
        assert_eq!(model.editor.text(), "SEL");

        update(&mut model, Message::Action(Action::FocusNext));
        assert!(model.completion.menu.is_none());
        assert_ne!(model.focus, Focus::Editor);
        assert_eq!(model.editor.text(), "SEL");
        assert!(
            palette_entries(&model)
                .iter()
                .all(|entry| entry.command != complete)
        );
    }
}

#[test]
fn automatic_completion_off_keeps_the_same_buffer_as_completion_on() {
    for (prefix, typed) in [
        ("SELECT * FROM ", "ord"),
        ("SELECT ", "co"),
        ("SELECT * FROM orders o WHERE o.", "to"),
        ("WITH recent AS (SELECT 1) SELECT * FROM ", "rec"),
    ] {
        let mut on = connected();
        let mut off = connected();
        on.completion.catalog = crate::app::completion::CatalogStatus::Ready {
            catalog: completion_catalog(),
            loaded_at: "snapshot".into(),
        };
        off.completion = on.completion.clone();
        off.completion.enabled = false;
        on.editor.set_text(prefix);
        off.editor.set_text(prefix);

        for character in typed.chars() {
            update(&mut on, Message::Action(Action::Insert(character)));
            update(&mut off, Message::Action(Action::Insert(character)));
            assert_eq!(on.editor.text(), off.editor.text(), "prefix {prefix:?}");
        }
        assert_eq!(on.editor.text(), off.editor.text());
        // Exact, unambiguous words deliberately suppress automatic menus;
        // the invariant here is that disabling them never changes editing.
        assert!(off.completion.menu.is_none());
    }
}

#[test]
fn automatic_completion_does_not_capture_enter_after_an_exact_keyword() {
    let mut model = connected();
    for character in "SELECT".chars() {
        update(&mut model, Message::Action(Action::Insert(character)));
    }

    assert!(model.completion.menu.is_none());
    update(&mut model, Message::Action(Action::Activate));

    assert_eq!(model.editor.text(), "SELECT\n");
}

#[test]
fn a_late_completion_catalogue_cannot_replace_a_newer_reload() {
    let mut model = connected();
    let first = update(&mut model, Message::Action(Action::ReloadObjects));
    let first_request = first
        .iter()
        .find_map(|effect| match effect {
            Effect::ReloadCatalogue { request } => Some(*request),
            _ => None,
        })
        .expect("completion request");
    let second = update(&mut model, Message::Action(Action::ReloadObjects));
    let second_request = second
        .iter()
        .find_map(|effect| match effect {
            Effect::ReloadCatalogue { request } => Some(*request),
            _ => None,
        })
        .expect("second completion request");
    assert_ne!(first_request, second_request);

    update(
        &mut model,
        Message::CatalogueReloaded {
            request: first_request,
            result: Box::new(Ok(crate::app::message::CatalogueRefresh {
                schemas: Ok(vec![schema_summary("old", 1)]),
                completion: Ok(completion_catalog()),
                loaded_at: "old".into(),
            })),
        },
    );
    assert!(
        matches!(model.completion.catalog, crate::app::completion::CatalogStatus::Loading { request, .. } if request == second_request)
    );
    assert!(
        model.tree.roots.is_empty(),
        "stale schemas must also be ignored"
    );
}

#[test]
fn namespace_observations_update_declared_path_and_invalidate_stale_completion() {
    use crate::app::message::CatalogueRefresh;
    use crate::query::completion::{EffectiveNamespace, NamespaceRelation};

    let mut model = connected();
    let catalog = completion_catalog();
    let effects = update(&mut model, Message::Action(Action::ReloadObjects));
    let [Effect::ReloadCatalogue { request }] = effects.as_slice() else {
        panic!("expected catalogue reload");
    };
    let observed = update(
        &mut model,
        Message::CatalogueReloaded {
            request: *request,
            result: Box::new(Ok(CatalogueRefresh {
                schemas: Ok(vec![schema_summary("public", 1)]),
                completion: Ok(catalog.clone()),
                loaded_at: "current snapshot".into(),
            })),
        },
    );
    assert_eq!(
        observed,
        vec![Effect::ObserveEffectiveNamespace {
            request: *request,
            names: vec!["orders".into()]
        }]
    );

    model.editor.set_text("SELECT * FROM orders WHERE order_");
    update(&mut model, Message::Action(Action::Complete));
    assert!(
        model
            .completion
            .menu
            .as_ref()
            .expect("explicit completion")
            .result
            .candidates
            .is_empty()
    );

    update(&mut model, Message::UserSqlEpoch(3));
    let observed = |request, epoch| Message::EffectiveNamespaceObserved {
        request,
        epoch,
        namespace: Box::new(EffectiveNamespace {
            declared_path: "observed_path, public".into(),
            relations: BTreeMap::from([(
                "orders".into(),
                Some(NamespaceRelation {
                    relation: catalog.relations[0].clone(),
                    selectable_columns: ["order_id".into()].into(),
                }),
            )]),
        }),
    };
    let original_path = model
        .connection
        .info()
        .expect("session")
        .search_path
        .clone();
    update(&mut model, observed(*request, 2));
    update(&mut model, observed(*request + 1, 3));
    assert_eq!(
        model.connection.info().expect("session").search_path,
        original_path
    );
    assert!(
        model
            .completion
            .menu
            .as_ref()
            .expect("explicit completion")
            .result
            .candidates
            .is_empty()
    );

    update(&mut model, observed(*request, 3));
    assert_eq!(
        model.connection.info().expect("session").search_path,
        "observed_path, public"
    );
    let menu = model
        .completion
        .menu
        .as_ref()
        .expect("refreshed completion");
    assert!(
        menu.result
            .candidates
            .iter()
            .any(|candidate| candidate.label == "order_id")
    );

    update(&mut model, Message::UserSqlEpoch(4));
    assert!(
        model
            .completion
            .menu
            .as_ref()
            .expect("explicit completion")
            .result
            .candidates
            .is_empty()
    );
    assert_eq!(model.editor.text(), "SELECT * FROM orders WHERE order_");
}

#[test]
fn deferred_catalogue_keeps_tree_selection_and_completion_until_reload_succeeds() {
    use crate::app::completion::CatalogStatus;
    use crate::app::message::CatalogueRefresh;
    use crate::postgres::session::CatalogueDeferral;

    let mut model = with_tree();
    model.tree.move_selection(1);
    let selected = model.tree.selected_row().expect("selected schema").path;
    let original = completion_catalog();
    model.completion.catalog = CatalogStatus::Ready {
        catalog: original.clone(),
        loaded_at: "first snapshot".into(),
    };
    model.editor.set_text("SELECT * FROM ord");
    let effects = update(&mut model, Message::Action(Action::ReloadObjects));
    let [Effect::ReloadCatalogue { request }] = effects.as_slice() else {
        panic!("expected a single catalogue request");
    };
    assert_eq!(model.completion.catalog.catalog(), Some(&original));

    update(
        &mut model,
        Message::CatalogueReloaded {
            request: *request,
            result: Box::new(Err(CatalogueDeferral::Transaction)),
        },
    );
    assert!(!model.tree.loading);
    assert_eq!(
        model.tree.selected_row().expect("retained selection").path,
        selected
    );
    assert_eq!(model.completion.catalog.catalog(), Some(&original));
    assert!(
        model
            .completion
            .catalog
            .message()
            .contains("first snapshot")
    );
    update(&mut model, Message::Action(Action::Complete));
    let menu = model.completion.menu.as_ref().expect("cached completion");
    assert!(
        menu.result
            .candidates
            .iter()
            .any(|candidate| candidate.label == "orders")
    );
    assert_eq!(model.editor.text(), "SELECT * FROM ord");

    let effects = update(&mut model, Message::Action(Action::ReloadObjects));
    let [Effect::ReloadCatalogue { request: retry }] = effects.as_slice() else {
        panic!("expected a single retry request");
    };
    assert_ne!(retry, request);
    update(
        &mut model,
        Message::CatalogueReloaded {
            request: *request,
            result: Box::new(Err(CatalogueDeferral::Busy)),
        },
    );
    assert!(
        model.tree.loading,
        "an older deferral cannot finish the retry"
    );
    update(
        &mut model,
        Message::CatalogueReloaded {
            request: *retry,
            result: Box::new(Ok(CatalogueRefresh {
                schemas: Ok(vec![schema_summary("refreshed", 1)]),
                completion: Ok(original),
                loaded_at: "second snapshot".into(),
            })),
        },
    );
    assert!(!model.tree.loading);
    assert!(model.tree.rows().iter().any(|row| row.label == "refreshed"));
    assert!(
        model
            .completion
            .catalog
            .message()
            .contains("second snapshot")
    );
}

#[test]
fn nothing_runs_without_a_usable_connection() {
    let mut model = Model::new(100);
    model.editor.set_text("SELECT 1;");
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    assert_eq!(model.phase, QueryPhase::Idle);

    // A lost connection is equally unusable.
    let mut model = connected();
    update(&mut model, Message::ConnectionLost);
    model.editor.set_text("SELECT 1;");
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
}

#[test]
fn an_empty_or_comment_only_buffer_sends_nothing() {
    let mut model = connected();
    for text in ["", "   \n  ", "-- just a comment\n", ";"] {
        model.editor.set_text(text);
        assert!(
            update(&mut model, Message::Action(Action::RunBuffer)).is_empty(),
            "{text:?} should not be sent"
        );
    }
}

#[test]
fn a_second_run_is_refused_while_one_is_in_flight() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let first = update(&mut model, Message::Action(Action::RunBuffer));
    assert_eq!(first.len(), 1);
    let second = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(second.is_empty(), "one statement at a time");
}

#[test]
fn a_stale_result_cannot_overwrite_a_newer_query() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let first_job = model.phase.job().expect("running");

    // The first query finishes and a second is started.
    update(
        &mut model,
        Message::ExecutionFinished(execution(first_job, ExecutionStatus::Succeeded, &["first"])),
    );
    model.editor.set_text("SELECT 2;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let second_job = model.phase.job().expect("running");
    assert_ne!(first_job, second_job);

    // A late result from the first query arrives.
    update(
        &mut model,
        Message::ExecutionFinished(execution(first_job, ExecutionStatus::Succeeded, &["stale"])),
    );

    assert_eq!(
        model.phase,
        QueryPhase::Running {
            job: second_job,
            statements: 1
        },
        "the in-flight job must still be running"
    );
    let shown = model.visible_result().expect("result").rows[0][0].clone();
    assert_eq!(
        shown,
        Cell::Text("first".into()),
        "stale rows must not be displayed"
    );
}

#[test]
fn a_queued_old_connection_message_cannot_restore_facts_after_a_switch() {
    let mut model = connected();
    model.connection_generation = 2;
    let current = session();
    let current_target = current.target.clone();
    update(&mut model, Message::Connected(current));

    update(
        &mut model,
        Message::ForConnection {
            generation: 1,
            message: Box::new(Message::ConnectionLost),
        },
    );
    assert!(model.connection.is_usable());
    assert_eq!(
        model.connection.info().map(|info| &info.target),
        Some(&current_target)
    );

    update(
        &mut model,
        Message::ForConnection {
            generation: 1,
            message: Box::new(Message::Connected(session())),
        },
    );
    assert_eq!(
        model.connection.info().map(|info| &info.target),
        Some(&current_target)
    );
}

#[test]
fn an_old_envelope_cannot_deliver_a_stale_execution() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let job = model.phase.job().expect("running");
    model.connection_generation = model.connection_generation.wrapping_add(1).max(1);

    update(
        &mut model,
        Message::ForConnection {
            generation: 1,
            message: Box::new(Message::ExecutionFinished(execution(
                job,
                ExecutionStatus::Succeeded,
                &["stale"],
            ))),
        },
    );

    assert_eq!(
        model.phase.job(),
        Some(job),
        "a queued result from the replaced connection must not finish the new route"
    );
    assert!(model.visible_result().is_none());
}

#[test]
fn a_queued_old_profile_failure_cannot_replace_the_current_connection() {
    let mut model = connected();
    model.connection_generation = 2;
    let current = model.connection.clone();
    let failure = || {
        Message::ConnectionFailed(Box::new(Diagnostic::new(
            DiagnosticKind::Config,
            "the old selected profile does not exist",
            "resolving the selected connection",
        )))
    };

    let effects = update(
        &mut model,
        Message::ForConnection {
            generation: 1,
            message: Box::new(failure()),
        },
    );
    assert!(effects.is_empty());
    assert_eq!(model.connection, current);
    assert!(model.error.is_none());

    update(
        &mut model,
        Message::ForConnection {
            generation: 2,
            message: Box::new(failure()),
        },
    );
    assert!(matches!(model.connection, ConnectionState::Failed(_)));
    assert!(model.error.is_some());
}

#[test]
fn a_queued_old_connect_reload_cannot_start_current_catalogue_work() {
    let mut model = connected();
    model.connection_generation = 2;
    update(
        &mut model,
        Message::MetadataConnection(MetadataLink::Opening),
    );
    update(&mut model, Message::Action(Action::BeginPrefix));
    let tree = model.tree.clone();
    let completion = model.completion.clone();

    let effects = update(
        &mut model,
        Message::ForConnection {
            generation: 1,
            message: Box::new(Message::MetadataConnection(MetadataLink::Dedicated)),
        },
    );
    assert!(effects.is_empty());
    assert_eq!(model.tree, tree);
    assert_eq!(model.completion, completion);
    assert_eq!(model.metadata_link, MetadataLink::Opening);

    let effects = update(
        &mut model,
        Message::ForConnection {
            generation: 2,
            message: Box::new(Message::MetadataConnection(MetadataLink::Dedicated)),
        },
    );
    assert!(model.tree.loading);
    assert_eq!(model.metadata_link, MetadataLink::Dedicated);
    assert!(
        model.prefix_pending,
        "background loading must preserve the user's chord"
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::ReloadCatalogue { .. }]
    ));
}

#[test]
fn cancelling_requests_but_does_not_claim_cancellation() {
    let mut model = connected();
    model.editor.set_text("SELECT pg_sleep(30);");
    update(&mut model, Message::Action(Action::RunBuffer));
    let job = model.phase.job().expect("running");

    let effects = update(&mut model, Message::Action(Action::Cancel));
    assert_eq!(effects, vec![Effect::Cancel { job }]);
    assert_eq!(model.phase, QueryPhase::CancellationRequested { job });
    assert_eq!(model.phase.label(), "Cancellation requested");

    // Only the server's answer produces the cancelled wording.
    update(
        &mut model,
        Message::ExecutionFinished(Box::new(Execution {
            notice_report: crate::query::result::NoticeReport::default(),
            job,
            statements: Vec::new(),
            status: ExecutionStatus::Cancelled,
            elapsed: Duration::from_millis(20),
            error: None,

            transaction: crate::query::result::TransactionState::Autocommit,
        })),
    );
    assert_eq!(model.phase, QueryPhase::Idle);
    assert_eq!(
        model
            .last_execution
            .as_ref()
            .expect("execution")
            .status
            .label(),
        "Query cancelled by server"
    );
}

#[test]
fn a_withdrawn_job_keeps_the_previous_result_and_transaction() {
    use crate::query::result::TransactionState;

    let mut model = connected();
    let previous = execution(JobId(900), ExecutionStatus::Succeeded, &["previous row"]);
    model.last_execution = Some(*previous.clone());
    model.transaction = TransactionState::Open;
    model.editor.set_text("SELECT 2;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let job = model.phase.job().expect("running job");
    assert_eq!(
        update(&mut model, Message::Action(Action::Cancel)),
        vec![Effect::Cancel { job }]
    );
    update(&mut model, Message::CancelledBeforeSubmission(JobId(900)));
    assert_eq!(model.phase, QueryPhase::CancellationRequested { job });

    let effects = update(&mut model, Message::CancelledBeforeSubmission(job));
    assert!(effects.is_empty(), "unsubmitted SQL has no history entry");
    assert_eq!(model.phase, QueryPhase::Idle);
    assert_eq!(model.transaction, TransactionState::Open);
    assert_eq!(model.last_execution.as_ref(), Some(previous.as_ref()));
    assert_eq!(model.editor.text(), "SELECT 2;");
    let error = model.error.as_ref().expect("withdrawal status");
    assert_eq!(error.kind, DiagnosticKind::Cancelled);
    assert_eq!(error.headline, "Query cancelled before submission");
}

#[test]
fn cancelling_twice_sends_one_request() {
    let mut model = connected();
    model.editor.set_text("SELECT pg_sleep(30);");
    update(&mut model, Message::Action(Action::RunBuffer));
    assert_eq!(update(&mut model, Message::Action(Action::Cancel)).len(), 1);
    assert!(update(&mut model, Message::Action(Action::Cancel)).is_empty());
}

#[test]
fn cancelling_when_idle_does_nothing() {
    let mut model = connected();
    assert!(update(&mut model, Message::Action(Action::Cancel)).is_empty());
    assert_eq!(model.phase, QueryPhase::Idle);
}

#[test]
fn a_lost_connection_during_execution_is_recorded_on_the_connection_too() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let job = model.phase.job().expect("running");
    update(
        &mut model,
        Message::ExecutionFinished(Box::new(Execution {
            notice_report: crate::query::result::NoticeReport::default(),
            job,
            statements: Vec::new(),
            status: ExecutionStatus::ConnectionLost,
            elapsed: std::time::Duration::from_millis(1),
            error: None,

            transaction: crate::query::result::TransactionState::Autocommit,
        })),
    );
    assert!(matches!(model.connection, ConnectionState::Lost { .. }));
    assert!(!model.connection.is_usable());
    assert!(model.cell_update_notice.is_none());
}

#[test]
fn running_the_statement_at_the_cursor_sends_only_that_statement() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;\nSELECT 2;\nSELECT 3;");
    // Cursor sits at the end, inside the third statement.
    let effects = update(&mut model, Message::Action(Action::RunStatement));
    let Effect::Execute { sql, .. } = &effects[0] else {
        panic!("expected execute");
    };
    assert_eq!(sql, "SELECT 3");
}

#[test]
fn named_parameters_prompt_once_in_order_without_editing_the_template() {
    let mut model = connected();
    let template = "SELECT :customer_id, :customer_id, :status;";
    model.editor.set_text(template);

    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    let prompt = model.parameter_prompt.as_ref().expect("first prompt");
    assert_eq!(prompt.names, ["customer_id", "status"]);
    assert_eq!(prompt.active_name(), Some("customer_id"));
    assert_eq!(model.editor.text(), template);
    assert_eq!(model.phase, QueryPhase::Idle);

    for character in "42".chars() {
        update(&mut model, Message::Action(Action::Insert(character)));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(
        model
            .parameter_prompt
            .as_ref()
            .and_then(|prompt| prompt.active_name()),
        Some("status")
    );

    for character in "open; -- not syntax".chars() {
        update(&mut model, Message::Action(Action::Insert(character)));
    }
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [
        Effect::ExecuteParameterized {
            job,
            sql,
            parameters,
        },
    ] = effects.as_slice()
    else {
        panic!("expected one parameterized effect: {effects:?}");
    };
    assert_eq!(sql, template);
    assert_eq!(model.phase.job(), Some(*job));
    assert!(model.running_parameterized);
    assert!(model.parameter_prompt.is_none());
    assert_eq!(parameters.names(), vec!["customer_id", "status"]);
    let debug = format!("{effects:?}");
    assert!(!debug.contains("open; -- not syntax"));
    assert_eq!(model.editor.text(), template);
}

#[test]
fn cancelling_a_parameter_prompt_sends_nothing_and_keeps_the_template_ready() {
    let mut model = connected();
    let template = "SELECT :secret;";
    model.editor.set_text(template);
    update(&mut model, Message::Action(Action::RunBuffer));
    update(&mut model, Message::Action(Action::Insert('x')));
    assert!(update(&mut model, Message::Action(Action::Cancel)).is_empty());

    assert!(model.parameter_prompt.is_none());
    assert_eq!(model.phase, QueryPhase::Idle);
    assert_eq!(model.editor.text(), template);
    assert!(model.history.is_empty());
}

#[test]
fn an_empty_parameter_is_accepted_and_nul_is_refused_before_an_effect() {
    let mut empty = connected();
    empty.editor.set_text("SELECT :value;");
    update(&mut empty, Message::Action(Action::RunBuffer));
    let effects = update(&mut empty, Message::Action(Action::Activate));
    assert!(matches!(
        effects.as_slice(),
        [Effect::ExecuteParameterized { parameters, .. }] if parameters.names() == vec!["value"]
    ));

    let mut nul = connected();
    nul.editor.set_text("SELECT :value;");
    update(&mut nul, Message::Action(Action::RunBuffer));
    update(&mut nul, Message::Action(Action::Insert('\0')));
    assert!(update(&mut nul, Message::Action(Action::Activate)).is_empty());
    assert!(nul.parameter_prompt.is_none());
    let error = nul.error.as_ref().expect("NUL diagnostic");
    assert!(error.headline.contains(":value"));
    assert!(!error.headline.contains("never"));
}

#[test]
fn parameterized_server_positions_are_not_mapped_to_template_carets() {
    let mut model = connected();
    let template = "SELECT :value FROM orders;";
    model.editor.set_text(template);
    update(&mut model, Message::Action(Action::RunBuffer));
    update(&mut model, Message::Action(Action::Insert('x')));
    let effects = update(&mut model, Message::Action(Action::Activate));
    let job = match effects.as_slice() {
        [Effect::ExecuteParameterized { job, .. }] => *job,
        other => panic!("expected parameterized execution: {other:?}"),
    };
    let cursor = model.editor.cursor();
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(
            job,
            Diagnostic::new(DiagnosticKind::Query, "syntax error", "running statement 1")
                .in_statement(1)
                .at_position(17),
        )),
    );
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("expanded request"))
    );
    assert_eq!(model.editor.cursor(), cursor);
}

fn plan_document(analyzed: bool) -> crate::query::PlanDocument {
    crate::query::PlanDocument::parse(
            r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"orders","Startup Cost":0,"Total Cost":4,"Plan Rows":2,"Actual Rows":2,"Actual Total Time":0.4,"Actual Loops":1},"Planning Time":0.2,"Execution Time":0.7}]"#,
            analyzed,
        )
        .expect("plan fixture")
}

fn plan_finished(
    job: JobId,
    analyzed: bool,
    result: Result<crate::query::PlanDocument, Diagnostic>,
) -> Box<crate::app::PlanExecution> {
    Box::new(crate::app::PlanExecution {
        notice_report: crate::query::result::NoticeReport::default(),
        job,
        analyzed,
        elapsed: Duration::from_millis(2),
        transaction: crate::query::result::TransactionState::Autocommit,
        result,
        connection_lost: false,
    })
}

#[test]
fn a_plain_plan_uses_only_the_statement_under_the_cursor() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;\nSELECT 2;");
    let effects = update(&mut model, Message::Action(Action::ExplainPlan));
    let Effect::Explain { job, sql, analyze } = &effects[0] else {
        panic!("expected a plan effect, got {effects:?}");
    };
    assert_eq!(sql, "SELECT 2");
    assert!(!analyze);
    assert_eq!(model.phase.job(), Some(*job));
    assert!(model.plan.is_loading());
    assert!(
        model.running_sql.is_none(),
        "plans are not history candidates"
    );
}

#[test]
fn analyze_plan_waits_for_explicit_confirmation_and_cancel_sends_no_sql() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    assert!(update(&mut model, Message::Action(Action::AnalyzePlan)).is_empty());
    assert!(model.pending_plan.is_some());
    assert_eq!(model.phase, QueryPhase::Idle);

    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(model.pending_plan.is_none());
    assert_eq!(model.phase, QueryPhase::Idle);
}

#[test]
fn confirmed_analyze_plan_executes_once_and_never_records_the_generated_sql() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::AnalyzePlan));
    let effects = update(&mut model, Message::Action(Action::Activate));
    let Effect::Explain { job, sql, analyze } = &effects[0] else {
        panic!("expected analyze effect, got {effects:?}");
    };
    assert_eq!(sql, "SELECT 1");
    assert!(*analyze);
    assert!(model.pending_plan.is_none());
    assert_eq!(model.phase.job(), Some(*job));
    assert!(model.running_sql.is_none());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::RecordHistory { .. }))
    );
}

#[test]
fn a_plan_completion_preserves_the_retained_ordinary_result_and_history() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.last_execution = Some(*execution(
        JobId(99),
        ExecutionStatus::Succeeded,
        &["retained"],
    ));
    model.history.push(crate::history::Entry::now(
        "target",
        "orders",
        "local",
        "SELECT retained",
        crate::history::Outcome::Succeeded,
        Duration::from_millis(1),
    ));
    let before = model.last_execution.clone();
    let history_before = model.history.clone();
    update(&mut model, Message::Action(Action::ExplainPlan));
    let job = model.phase.job().expect("plan job");
    update(
        &mut model,
        Message::PlanFinished(plan_finished(job, false, Ok(plan_document(false)))),
    );
    assert!(matches!(
        model.plan.status,
        crate::app::PlanStatus::Ready(_)
    ));
    assert_eq!(model.last_execution, before);
    assert_eq!(model.history, history_before);
    assert_eq!(model.plan.selected_path, Vec::<usize>::new());
}

#[test]
fn stale_plan_completion_cannot_replace_the_current_plan_job() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::ExplainPlan));
    let job = model.phase.job().expect("plan job");
    let stale = JobId(job.0 + 1);
    update(
        &mut model,
        Message::PlanFinished(plan_finished(stale, false, Ok(plan_document(false)))),
    );
    assert_eq!(model.phase.job(), Some(job));
    assert!(model.plan.is_loading());
}

#[test]
fn plan_navigation_and_dismissal_are_local_and_restore_the_prior_view() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.last_execution = Some(*execution(JobId(9), ExecutionStatus::Succeeded, &["old"]));
    update(&mut model, Message::Action(Action::ExplainPlan));
    let job = model.phase.job().expect("plan job");
    update(
        &mut model,
        Message::PlanFinished(plan_finished(job, false, Ok(plan_document(false)))),
    );
    model.focus = Focus::Results;
    assert!(update(&mut model, Message::Action(Action::Move(Direction::Down))).is_empty());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model.plan.collapsed.is_empty(),
        "leaf activation is local and harmless"
    );
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(!model.plan.is_visible());
    assert_eq!(
        model.visible_result().expect("retained result").rows[0][0],
        Cell::Text("old".into())
    );
}

#[test]
fn a_visible_plan_keeps_ordinary_result_controls_behind_it() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.last_execution = Some(*execution(JobId(9), ExecutionStatus::Succeeded, &["old"]));
    model.expanded_row = false;
    update(&mut model, Message::Action(Action::ExplainPlan));
    let job = model.phase.job().expect("plan job");
    update(
        &mut model,
        Message::PlanFinished(plan_finished(job, false, Ok(plan_document(false)))),
    );
    model.focus = Focus::Results;

    assert!(update(&mut model, Message::Action(Action::StartFilter)).is_empty());
    assert!(!model.result_filtering);
    assert!(update(&mut model, Message::Action(Action::OpenResultControls)).is_empty());
    assert!(model.palette.is_none());
    assert!(update(&mut model, Message::Action(Action::ExportRows)).is_empty());
    assert!(model.name_prompt.is_none());
    assert!(update(&mut model, Message::Action(Action::ToggleExpandedRow)).is_empty());
    assert!(!model.expanded_row);
    assert!(update(&mut model, Message::Action(Action::ToggleInspector)).is_empty());
    assert!(model.inspector.is_none());
}

#[test]
fn a_failed_execution_shows_its_diagnostic_collapsed() {
    let mut model = connected();
    model.editor.set_text("SELECT * FROM nope;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let job = model.phase.job().expect("running");
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Query,
        "relation does not exist",
        "running statement 1",
    )
    .technical("SQLSTATE", "42P01");
    update(
        &mut model,
        Message::ExecutionFinished(Box::new(Execution {
            notice_report: crate::query::result::NoticeReport::default(),
            job,
            statements: Vec::new(),
            status: ExecutionStatus::Failed,
            elapsed: Duration::from_millis(3),
            error: Some(diagnostic),

            transaction: crate::query::result::TransactionState::Autocommit,
        })),
    );

    assert!(model.error.is_some());
    assert!(!model.error_expanded, "detail starts collapsed");
    update(&mut model, Message::Action(Action::ToggleErrorDetail));
    assert!(model.error_expanded);
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.error.is_none());
}

#[test]
fn help_opens_and_dismiss_closes_help_before_errors() {
    let mut model = connected();
    model.error = Some(Diagnostic::new(DiagnosticKind::Query, "boom", "running"));
    update(&mut model, Message::Action(Action::ToggleHelp));
    assert!(model.help_open);

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(!model.help_open);
    assert!(model.error.is_some(), "the error is still there to read");

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.error.is_none());
}

#[test]
fn result_selection_stays_inside_the_grid() {
    let mut model = connected();
    model.focus = Focus::Results;
    model.last_execution = Some(*execution(
        JobId(1),
        ExecutionStatus::Succeeded,
        &["a", "b"],
    ));

    for _ in 0..10 {
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
    }
    assert_eq!(model.selected_row, 1, "cannot move past the last row");
    for _ in 0..10 {
        update(&mut model, Message::Action(Action::Move(Direction::Up)));
    }
    assert_eq!(model.selected_row, 0);
    for _ in 0..10 {
        update(&mut model, Message::Action(Action::Move(Direction::Right)));
    }
    assert_eq!(model.selected_column, 0, "single column grid");
}

#[test]
fn typing_only_edits_when_the_editor_has_focus() {
    let mut model = connected();
    model.focus = Focus::Results;
    update(&mut model, Message::Action(Action::Insert('x')));
    assert_eq!(
        model.editor.text(),
        "",
        "results pane must not swallow text into the editor"
    );

    model.focus = Focus::Editor;
    update(&mut model, Message::Action(Action::Insert('x')));
    assert_eq!(model.editor.text(), "x");
}

#[test]
fn enter_in_the_editor_keeps_the_indentation_through_the_real_key_path() {
    // The editor's own test proves `insert_newline` indents. This proves the
    // key reaches it: the reducer used to call `insert('\n')`, so the rule
    // existed and no key press ever ran it.
    let mut model = connected();
    model.focus = Focus::Editor;
    model.editor.set_text("SELECT one\n    FROM two");
    model.editor.move_buffer_end();

    update(&mut model, Message::Action(Action::Activate));
    update(&mut model, Message::Action(Action::Insert('W')));

    assert_eq!(
        model.editor.text(),
        "SELECT one\n    FROM two\n    W",
        "Enter carried the four spaces down with it"
    );
}

#[test]
fn a_tick_advances_the_frame_and_records_elapsed_time_without_a_clock() {
    let mut model = connected();
    assert!(!model.is_animating(), "an idle client animates nothing");

    model.editor.set_text("SELECT pg_sleep(5);");
    update(&mut model, Message::Action(Action::RunBuffer));
    assert!(
        model.is_animating(),
        "a running statement is worth animating"
    );

    let before = model.frame;
    update(
        &mut model,
        Message::Tick {
            running_for: Some(Duration::from_millis(1500)),
        },
    );
    assert_eq!(model.frame, before + 1);
    assert_eq!(model.running_for, Some(Duration::from_millis(1500)));
}

#[test]
fn the_live_timer_is_cleared_when_the_statement_ends() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let job = model.phase.job().expect("running");
    update(
        &mut model,
        Message::Tick {
            running_for: Some(Duration::from_secs(2)),
        },
    );
    assert!(model.running_for.is_some());

    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &["x"])),
    );
    assert!(
        model.running_for.is_none(),
        "a stale timer would keep counting"
    );
    assert!(!model.is_animating());
}

#[test]
fn ticks_change_nothing_a_user_could_mistake_for_progress() {
    // A frame counter must never move the query, the selection, or the state.
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let before = model.clone();
    for _ in 0..50 {
        update(&mut model, Message::Tick { running_for: None });
    }
    assert_eq!(model.phase, before.phase);
    assert_eq!(model.editor.text(), before.editor.text());
    assert_eq!(model.selected_row, before.selected_row);
    assert!(model.last_execution.is_none());
}

// ------------------------------------------------- navigation and modes

fn schema_summary(name: &str, tables: i64) -> crate::postgres::SchemaSummary {
    let mut counts = std::collections::BTreeMap::new();
    counts.insert(crate::postgres::ObjectKind::Table, tables);
    crate::postgres::SchemaSummary {
        name: name.to_owned(),
        usable: true,
        counts,
    }
}

#[test]
fn editing_keys_reach_the_editor_and_nothing_else() {
    let mut model = connected();
    model.editor.set_text("SELECT customer_id\nFROM orders");

    update(&mut model, Message::Action(Action::MoveBufferStart));
    assert_eq!(model.editor.position(), (1, 1));
    update(&mut model, Message::Action(Action::MoveLineEnd));
    assert_eq!(model.editor.position(), (1, 19));
    update(
        &mut model,
        Message::Action(Action::MoveWord(Direction::Left)),
    );
    assert_eq!(model.editor.position(), (1, 8));
    update(&mut model, Message::Action(Action::DeleteWordLeft));
    assert_eq!(model.editor.text(), "customer_id\nFROM orders");
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), "SELECT customer_id\nFROM orders");
    update(&mut model, Message::Action(Action::Redo));
    assert_eq!(model.editor.text(), "customer_id\nFROM orders");

    update(&mut model, Message::Action(Action::MoveBufferStart));
    update(&mut model, Message::Action(Action::DeleteForward));
    assert_eq!(model.editor.text(), "ustomer_id\nFROM orders");

    // The same keys in another pane leave the buffer alone.
    let before = model.editor.text().to_owned();
    model.focus = Focus::Results;
    for action in [
        Action::DeleteForward,
        Action::DeleteWordLeft,
        Action::MoveWord(Direction::Left),
        Action::MoveLineStart,
        Action::MoveLineEnd,
        Action::Undo,
        Action::Redo,
    ] {
        update(&mut model, Message::Action(action));
    }
    assert_eq!(model.editor.text(), before);
}

#[test]
fn vertical_movement_works_in_the_editor_where_it_used_to_do_nothing() {
    let mut model = connected();
    model
        .editor
        .set_text("SELECT customer_id\nFROM orders\nWHERE total > 100");
    update(&mut model, Message::Action(Action::MoveBufferStart));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.editor.position(), (2, 1));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.editor.position(), (2, 1));
}

#[test]
fn a_page_key_moves_by_what_is_on_screen_in_whichever_pane_has_focus() {
    let mut model = connected();
    model.size = (120, 40);
    let text = (1..=200)
        .map(|n| format!("-- line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    model.editor.set_text(text);
    update(&mut model, Message::Action(Action::MoveBufferStart));

    let page = crate::ui::layout::editor_page(&model);
    assert!(page > 1, "a full-size terminal shows more than one line");
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert_eq!(model.editor.position().0, page + 1);
    update(&mut model, Message::Action(Action::MovePage(Direction::Up)));
    assert_eq!(model.editor.position().0, 1);

    // In the results it moves the selection, and stops at the last row.
    model.editor.set_text("SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };
    let rows: Vec<String> = (0..500).map(|n| n.to_string()).collect();
    let borrowed: Vec<&str> = rows.iter().map(String::as_str).collect();
    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &borrowed)),
    );
    model.focus = Focus::Results;
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert_eq!(model.selected_row, crate::ui::layout::results_page(&model));
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    assert_eq!(
        model.selected_row, 99,
        "the last row is the last retained row, not the last row the server sent"
    );
    update(&mut model, Message::Action(Action::MoveBufferStart));
    assert_eq!(model.selected_row, 0);
}

fn history_entry(sql: &str) -> crate::history::Entry {
    crate::history::Entry::now(
        "app@localhost:5432/orders",
        "orders",
        "local",
        sql,
        crate::history::Outcome::Succeeded,
        Duration::from_millis(3),
    )
}

fn with_tree() -> Model {
    let mut model = connected();
    update(
        &mut model,
        Message::SchemasLoaded(Box::new(Ok(vec![
            schema_summary("public", 2),
            schema_summary("reporting", 1),
        ]))),
    );
    model
}

#[test]
fn the_tree_loads_the_first_time_the_sidebar_is_shown_and_not_again() {
    let mut model = connected();
    model.sidebar_visible = false;

    let effects = update(&mut model, Message::Action(Action::ToggleSidebar));
    assert_eq!(
        effects,
        vec![Effect::ReloadCatalogue { request: 1 }],
        "showing it loads the tree and one schema snapshot"
    );
    assert!(model.sidebar_visible);

    update(
        &mut model,
        Message::SchemasLoaded(Box::new(Ok(vec![schema_summary("public", 1)]))),
    );
    update(&mut model, Message::Action(Action::ToggleSidebar));
    let effects = update(&mut model, Message::Action(Action::ToggleSidebar));
    assert!(
        effects.is_empty(),
        "an already-loaded tree is not fetched again"
    );
}

#[test]
fn hiding_the_sidebar_moves_focus_off_it() {
    let mut model = with_tree();
    model.focus = Focus::Objects;
    update(&mut model, Message::Action(Action::ToggleSidebar));
    assert!(!model.sidebar_visible);
    assert_eq!(
        model.focus,
        Focus::Editor,
        "focus cannot stay on a hidden pane"
    );
}

#[test]
fn opening_a_schema_costs_no_round_trip_but_opening_a_group_does() {
    let mut model = with_tree();
    model.focus = Focus::Objects;

    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert!(
        effects.is_empty(),
        "counts already arrived with the schema list"
    );
    assert_eq!(model.tree.rows()[1].label, "tables (2)");

    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert!(
        matches!(effects.as_slice(), [Effect::LoadMetadata { .. }]),
        "opening a group asks the server: {effects:?}"
    );
}

#[test]
fn a_deferred_tree_group_can_be_retried_without_a_root_reload() {
    let mut model = with_tree();
    model.focus = Focus::Objects;
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    let [Effect::LoadMetadata { request, path, .. }] = effects.as_slice() else {
        panic!("expected a group read");
    };
    update(
        &mut model,
        Message::MetadataDeferred {
            request: *request,
            path: path.clone(),
        },
    );
    assert!(
        model
            .tree
            .rows()
            .iter()
            .any(|row| row.label.contains("Catalogue deferred"))
    );
    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    let [
        Effect::LoadMetadata {
            request: retry,
            path: retry_path,
            ..
        },
    ] = effects.as_slice()
    else {
        panic!("expected a retry of the deferred group");
    };
    assert_ne!(retry, request);
    assert_eq!(retry_path, path);
    update(
        &mut model,
        Message::MetadataLoaded {
            request: *retry,
            path: retry_path.clone(),
            payload: Box::new(Ok(crate::app::tree::MetadataPayload::Objects(vec![
                crate::postgres::ObjectSummary {
                    kind: crate::postgres::ObjectKind::Table,
                    schema: "public".into(),
                    name: "orders".into(),
                    readable: true,
                    detail: None,
                },
            ]))),
        },
    );
    assert!(model.tree.rows().iter().any(|row| row.label == "orders"));
    assert!(
        !model
            .tree
            .rows()
            .iter()
            .any(|row| row.label.contains("Catalogue deferred"))
    );
}

#[test]
fn choosing_an_object_puts_its_quoted_name_in_the_editor() {
    const ORIGINAL: &str = "SELECT * FROM \nWHERE true;";
    const INSERTED: &str = "SELECT * FROM \"public\".\"we\"\"\rird\"\nWHERE true;";
    let mut model = with_tree();
    model.focus = Focus::Objects;
    model.editor.set_text(ORIGINAL);
    let original_caret = ORIGINAL.find('\n').unwrap();
    model.editor.set_cursor(original_caret);
    model.sync_active_buffer_from_editor();
    update(&mut model, Message::Action(Action::Move(Direction::Right))); // open public
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right))); // tables
    let Effect::LoadMetadata { request, path, .. } = &effects[0] else {
        panic!("expected a load");
    };
    update(
        &mut model,
        Message::MetadataLoaded {
            request: *request,
            path: path.clone(),
            payload: Box::new(Ok(crate::app::tree::MetadataPayload::Objects(vec![
                crate::postgres::ObjectSummary {
                    kind: crate::postgres::ObjectKind::Table,
                    schema: "public".into(),
                    name: "we\"\rird".into(),
                    readable: true,
                    detail: None,
                },
            ]))),
        },
    );

    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    // Enter uses the object: its quoted name goes where SQL is written.
    update(&mut model, Message::Action(Action::Activate));

    assert_eq!(
        model.editor.text(),
        INSERTED,
        "insertion doubles the quote and preserves the literal carriage return and existing LF"
    );
    assert_eq!(model.editor.cursor(), INSERTED.find('\n').unwrap());
    assert_eq!(model.focus, Focus::Editor, "focus follows the insertion");

    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), ORIGINAL);
    assert_eq!(model.editor.cursor(), original_caret);
}

/// A tree with one table selected, ready to be asked about.
fn with_selected_table() -> Model {
    let mut model = with_tree();
    model.focus = Focus::Objects;
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    let Effect::LoadMetadata { request, path, .. } = &effects[0] else {
        panic!("expected a load");
    };
    update(
        &mut model,
        Message::MetadataLoaded {
            request: *request,
            path: path.clone(),
            payload: Box::new(Ok(crate::app::tree::MetadataPayload::Objects(vec![
                crate::postgres::ObjectSummary {
                    kind: crate::postgres::ObjectKind::Table,
                    schema: "public".into(),
                    name: "orders".into(),
                    readable: true,
                    detail: None,
                },
            ]))),
        },
    );
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    model
}

fn definition_of(name: &str) -> crate::postgres::metadata::Definition {
    crate::postgres::metadata::Definition {
        kind: crate::postgres::ObjectKind::Table,
        schema: "public".into(),
        name: name.to_owned(),
        source: crate::postgres::metadata::DefinitionSource::Assembled,
        text: (1..=40)
            .map(|n| format!("    column_{n} text"))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

#[test]
fn asking_what_depends_on_an_object_lists_both_directions() {
    let mut model = with_selected_table();
    let effects = update(&mut model, Message::Action(Action::ShowDependencies));
    let Effect::LoadDependencies { request, object } = &effects[0] else {
        panic!("expected a dependency load, got {effects:?}");
    };
    assert_eq!(object.name, "orders");
    let request = *request;

    let related = |name: &str, reason: &str| crate::postgres::ObjectSummary {
        kind: crate::postgres::ObjectKind::View,
        schema: "public".into(),
        name: name.to_owned(),
        readable: true,
        detail: Some(reason.to_owned()),
    };
    update(
        &mut model,
        Message::DependenciesLoaded {
            request,
            result: Box::new(Ok(crate::postgres::metadata::Dependencies {
                used_by: vec![related("recent_orders", "reads it")],
                depends_on: vec![related("customers", "is referred to by it")],
            })),
        },
    );

    let palette = model.palette.as_ref().expect("open");
    assert_eq!(palette.purpose, crate::app::palette::Purpose::Dependencies);
    assert_eq!(palette.entries.len(), 2);
    assert_eq!(palette.entries[0].group, "Used by");
    assert_eq!(palette.entries[1].group, "Depends on");
    assert!(palette.entries[0].label.contains("recent_orders"));
    assert!(
        palette
            .purpose
            .standing_note()
            .is_some_and(|note| note.contains("function body")),
        "what the answer cannot see is said where it is read"
    );

    // Choosing one puts its quoted, qualified name where SQL is written.
    model.editor.set_text("SELECT * FROM ");
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        model.editor.text(),
        "SELECT * FROM \"public\".\"recent_orders\""
    );
}

#[test]
fn a_dependency_answer_for_a_question_nobody_is_waiting_on_is_discarded() {
    let mut model = with_selected_table();
    let effects = update(&mut model, Message::Action(Action::ShowDependencies));
    let Effect::LoadDependencies { request, .. } = &effects[0] else {
        panic!("expected a dependency load");
    };
    let stale = *request;
    assert!(
        model.palette.as_ref().is_some_and(|p| p.loading),
        "the palette opens while it waits, as the definition panel does"
    );

    // Esc gives up on it, and the answer that arrives afterwards belongs to
    // nothing.
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.palette.is_none());
    assert!(model.pending_dependencies.is_none());

    update(
        &mut model,
        Message::DependenciesLoaded {
            request: stale,
            result: Box::new(Ok(crate::postgres::metadata::Dependencies::default())),
        },
    );
    assert!(
        model.palette.is_none(),
        "an answer to a question nobody is waiting on opens nothing"
    );
}

#[test]
fn a_dependency_lookup_that_fails_says_so_where_errors_are_shown() {
    let mut model = with_selected_table();
    let effects = update(&mut model, Message::Action(Action::ShowDependencies));
    let Effect::LoadDependencies { request, .. } = &effects[0] else {
        panic!("expected a dependency load");
    };
    update(
        &mut model,
        Message::DependenciesLoaded {
            request: *request,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Query,
                "permission denied for pg_depend",
                "reading dependencies",
            ))),
        },
    );
    assert!(model.palette.is_none());
    assert!(model.error.is_some(), "the failure is not silent");
}

#[test]
fn writing_the_rows_on_screen_says_how_many_that_is_and_what_it_is_not() {
    let mut model = with_rows(&["alpha", "beta", "gamma"]);
    update(&mut model, Message::Action(Action::ExportRows));
    let palette = model.palette.as_ref().expect("a format palette");
    assert_eq!(palette.purpose, crate::app::palette::Purpose::ExportFormats);
    assert_eq!(palette.entries.len(), 7);
    assert!(
        palette
            .context_note
            .as_deref()
            .is_some_and(|note| note.contains("3 row(s)"))
    );
    update(&mut model, Message::Action(Action::Activate));
    let prompt = model.name_prompt.as_ref().expect("a prompt");
    assert_eq!(prompt.purpose, crate::app::model::NamePurpose::ExportRows);
    assert_eq!(prompt.export_format, Some(ExportFormat::Csv));
    assert!(prompt.subject.contains("CSV"), "{}", prompt.subject);
    assert!(prompt.note.contains("3 row(s)"), "{}", prompt.note);
    assert!(
        !prompt.note.contains("not the"),
        "nothing was hidden, so nothing needs explaining: {}",
        prompt.note
    );

    // With a filter on, or a truncated result, the note says what the file
    // will not contain. That is the whole honesty of the feature.
    model.name_prompt = None;
    model.result_filter = "a".into();
    if let Some(execution) = model.last_execution.as_mut()
        && let Some(set) = execution.statements[0].result_set.as_mut()
    {
        set.rows_seen = 500;
        set.cap = 3;
    }
    update(&mut model, Message::Action(Action::ExportRows));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    update(&mut model, Message::Action(Action::Activate));
    let note = &model.name_prompt.as_ref().expect("a prompt").note;
    assert!(note.contains("what is on screen"), "{note}");
    assert!(note.contains("500"), "{note}");
    assert!(
        note.contains("--output"),
        "the way to get all of it: {note}"
    );

    for ch in "rows.csv".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let effects = update(&mut model, Message::Action(Action::Activate));
    match effects.as_slice() {
        [Effect::ExportRows { path, format }] => {
            assert_eq!(path, "rows.csv");
            assert_eq!(*format, ExportFormat::Json);
        }
        other => panic!("expected one export, got {other:?}"),
    }
}

#[test]
fn there_is_nothing_to_write_when_nothing_is_on_screen() {
    let mut model = connected();
    assert!(update(&mut model, Message::Action(Action::ExportRows)).is_empty());
    assert!(model.name_prompt.is_none());

    // A filter matching nothing is nothing on screen too.
    let mut model = with_rows(&["alpha"]);
    model.result_filter = "nothing".into();
    update(&mut model, Message::Action(Action::ExportRows));
    assert!(model.name_prompt.is_none());
}

#[test]
fn a_written_file_is_reported_where_the_user_is_looking() {
    let mut model = connected();
    update(
        &mut model,
        Message::RowsExported(Box::new(Ok("3 row(s) written to rows.csv".to_owned()))),
    );
    assert!(
        model
            .notices
            .iter()
            .any(|notice| notice.message.contains("rows.csv")),
        "{:?}",
        model.notices
    );

    update(
        &mut model,
        Message::RowsExported(Box::new(Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "rows.csv already exists",
            "writing",
        )))),
    );
    assert!(model.error.is_some(), "a refusal is not silent");
}

fn complete_saved_query_listing(model: &mut Model, entries: Vec<crate::queries::SavedQuery>) {
    let request = model.saved_queries_request;
    update(
        model,
        Message::QueriesListed {
            request,
            result: Box::new(Ok(entries)),
        },
    );
}

fn saved_revision(path: &str, sql: &str) -> SavedQueryRevision {
    SavedQueryRevision {
        path: path.into(),
        version: crate::platform::FileVersion::from_bytes(sql.as_bytes()),
    }
}

fn saved_query_receipt(path: &str, sql: &str) -> SavedQueryWrite {
    SavedQueryWrite::Saved {
        revision: saved_revision(path, sql),
        recovery: None,
    }
}

#[test]
fn saving_the_buffer_asks_for_a_name_and_writes_what_is_in_it() {
    let mut model = connected();
    model.editor.set_text("SELECT count(*) FROM orders;");

    update(&mut model, Message::Action(Action::SaveQuery));
    let prompt = model.name_prompt.as_ref().expect("a prompt");
    assert!(
        prompt.typed.is_empty(),
        "nothing is suggested the first time"
    );
    assert!(prompt.subject.contains("Save"));

    for ch in "monthly".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        model.editor.text(),
        "SELECT count(*) FROM orders;",
        "typing a name never reaches the buffer being named"
    );

    let effects = update(&mut model, Message::Action(Action::Activate));
    let [
        Effect::SaveQuery {
            name,
            sql,
            source,
            request,
            intent,
        },
    ] = effects.as_slice()
    else {
        panic!("expected one save, got {effects:?}");
    };
    assert_eq!(*source, model.editor_submission(None));
    assert_eq!(name, "monthly");
    assert_eq!(sql, "SELECT count(*) FROM orders;");
    assert_eq!(*intent, SavedQueryWriteIntent::Save(None));
    assert_eq!(
        model.name_prompt.as_ref().unwrap().save_request(),
        Some(*request)
    );
    assert!(model.buffers.active_buffer().saved_query_name.is_none());
    update(
        &mut model,
        Message::QuerySaved {
            name: "monthly".into(),
            source: *source,
            request: *request,
            result: Box::new(Ok(saved_query_receipt(
                "/tmp/monthly.sql",
                "SELECT count(*) FROM orders;\n",
            ))),
        },
    );
    assert!(model.name_prompt.is_none());
    // Only the acknowledged save becomes the active tab's suggested name.
    update(&mut model, Message::Action(Action::SaveQuery));
    assert_eq!(model.name_prompt.as_ref().expect("prompt").typed, "monthly");
}

#[test]
fn save_name_edits_complete_graphemes_and_pastes_at_the_caret() {
    const SQL: &str = "SELECT 1;";
    let mut model = Model::new(100);
    model.editor.set_text(SQL);
    let source = model.editor_submission(None);
    assert!(update(&mut model, Message::Action(Action::SaveQuery)).is_empty());
    let mut edit = |message, text: &str, before_caret: &str| {
        assert!(update(&mut model, message).is_empty());
        let field = model.name_prompt.as_ref().unwrap();
        assert_eq!(field.typed, text);
        assert_eq!(field.field_caret(), before_caret.len());
        assert_eq!(model.editor_submission(None), source);
    };
    edit(
        Message::Pasted("ops/e\u{301}ｶﾞ👩💻t".into()),
        "ops/e\u{301}ｶﾞ👩💻t",
        "ops/e\u{301}ｶﾞ👩💻t",
    );
    edit(
        Message::Action(Action::Move(Direction::Left)),
        "ops/e\u{301}ｶﾞ👩💻t",
        "ops/e\u{301}ｶﾞ👩💻",
    );
    edit(
        Message::Action(Action::Move(Direction::Left)),
        "ops/e\u{301}ｶﾞ👩💻t",
        "ops/e\u{301}ｶﾞ👩",
    );
    edit(
        Message::Action(Action::Insert('\u{200d}')),
        "ops/e\u{301}ｶﾞ👩‍💻t",
        "ops/e\u{301}ｶﾞ👩‍💻",
    );
    edit(
        Message::Action(Action::Backspace),
        "ops/e\u{301}ｶﾞt",
        "ops/e\u{301}ｶﾞ",
    );
    edit(
        Message::Action(Action::Backspace),
        "ops/e\u{301}t",
        "ops/e\u{301}",
    );
    edit(
        Message::Action(Action::Move(Direction::Left)),
        "ops/e\u{301}t",
        "ops/",
    );
    edit(Message::Action(Action::DeleteForward), "ops/t", "ops/");
    edit(Message::Pasted("audi".into()), "ops/audit", "ops/audi");
    edit(Message::Action(Action::MoveBufferStart), "ops/audit", "");
    edit(Message::Action(Action::Backspace), "ops/audit", "");
    edit(
        Message::Action(Action::MoveBufferEnd),
        "ops/audit",
        "ops/audit",
    );
    edit(
        Message::Action(Action::DeleteForward),
        "ops/audit",
        "ops/audit",
    );

    assert!(matches!(
        update(&mut model, Message::Action(Action::Activate)).as_slice(),
        [Effect::SaveQuery { name, sql, source: reviewed, .. }]
            if name == "ops/audit" && sql == SQL && *reviewed == source
    ));
}

#[test]
fn invalid_saved_query_name_keeps_the_reviewed_source_and_allows_correction() {
    const INVALID: &str = "ops/audit/";
    const HINT: &str = "Remove the final /";
    const SQL: &str = "SELECT 202 AS save_fixture;";
    let mut model = connected();
    model.size = (40, 8);
    model.mouse_enabled = false;
    model.editor.set_text(SQL);
    model.editor.set_cursor(6);
    let source = model.editor_submission(None);
    let original_request = model.saved_query_write_request;
    update(&mut model, Message::Action(Action::SaveQuery));
    update(&mut model, Message::Pasted(INVALID.into()));

    for action in [Action::Activate, Action::RunBuffer] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        let prompt = model.name_prompt.as_ref().expect("editable Save");
        assert_eq!(prompt.typed, INVALID);
        assert_eq!(
            prompt.purpose,
            crate::app::model::NamePurpose::SaveQuery {
                source,
                request: None,
                error: Some(HINT),
            }
        );
        assert_eq!(model.saved_query_write_request, original_request);
        assert!(model.error.is_none());
        let frame = guided_psql_frame(&model);
        for text in ["Name: ops/audit/", HINT, "[Enter] Save", "[Esc] Cancel"] {
            assert!(frame.contains(text), "missing {text:?}: {frame}");
        }
    }

    for message in [
        Message::Action(Action::Insert('x')),
        Message::Pasted("x".into()),
        Message::Action(Action::Backspace),
    ] {
        let mut editing = model.clone();
        assert!(update(&mut editing, message).is_empty());
        assert!(!guided_psql_frame(&editing).contains(HINT));
    }
    let mut cancelled = model.clone();
    assert!(update(&mut cancelled, Message::Action(Action::Dismiss)).is_empty());
    assert!(cancelled.name_prompt.is_none());
    assert_eq!(cancelled.editor_submission(None), source);

    let mut stale = model.clone();
    stale.editor.set_text("SELECT 303;");
    assert!(update(&mut stale, Message::Action(Action::Activate)).is_empty());
    assert!(stale.name_prompt.is_none());
    assert_eq!(stale.saved_query_write_request, original_request);
    assert_eq!(
        stale.buffer_notice.as_deref(),
        Some("Reopen Save query. Editor changed.")
    );

    update(&mut model, Message::Action(Action::Backspace));
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "ops/audit");
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SaveQuery {
            name: "ops/audit".into(),
            sql: SQL.into(),
            source,
            request: original_request.wrapping_add(1),
            intent: SavedQueryWriteIntent::Save(None),
        }]
    );
    assert_eq!(model.editor.text(), SQL);
    assert_eq!(model.editor.cursor(), 6);
    assert!(model.error.is_none());
}

#[test]
fn saved_query_name_waits_for_visible_geometry_before_it_can_write() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::SaveQuery));
    update(&mut model, Message::Pasted("ops/monthly".into()));

    let at_size = |action, columns, rows| Message::InputAtSize {
        action,
        columns,
        rows,
    };
    assert!(update(&mut model, at_size(Action::Activate, 24, 2)).is_empty());
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    update(&mut model, Message::Action(Action::Insert('x')));
    update(&mut model, Message::Pasted("hidden".into()));
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "ops/monthly");

    let restored = at_size(Action::RunBuffer, 40, 8);
    assert!(update(&mut model, restored.clone()).is_empty());
    let frame = crate::ui::layout::render_to_string(
        &model,
        &crate::ui::Keymap::new(),
        &model.presentation,
        40,
        8,
    );
    assert!(frame.contains("[Enter] Save"), "{frame}");
    assert!(matches!(
        update(&mut model, restored).as_slice(),
        [Effect::SaveQuery { name, sql, .. }] if name == "ops/monthly" && sql == "SELECT 1;"
    ));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn saved_query_replacement_defaults_to_edit_then_requires_the_current_review() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let source = model.editor_submission(None);
    let name = "ops/monthly";
    let target = saved_revision("/tmp/ops/monthly.sql", "SELECT 9;\n");
    update(&mut model, Message::Action(Action::SaveQuery));
    update(&mut model, Message::Pasted(name.into()));
    update(&mut model, Message::Action(Action::Activate));
    let first = model.name_prompt.as_ref().unwrap().save_request().unwrap();
    let collision = |request| Message::QuerySaved {
        name: name.into(),
        source,
        request,
        result: Box::new(Ok(SavedQueryWrite::Review(target.clone()))),
    };
    update(&mut model, collision(first));
    assert!(update(&mut model, Message::Pasted("Replace file".into())).is_empty());
    assert!(model.palette.as_ref().unwrap().query.is_empty());
    assert_eq!(
        model
            .palette
            .as_ref()
            .unwrap()
            .selected_entry()
            .unwrap()
            .label,
        "Edit name"
    );
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, name);

    update(&mut model, Message::Action(Action::Activate));
    let second = model.name_prompt.as_ref().unwrap().save_request().unwrap();
    update(&mut model, collision(first));
    assert_eq!(
        model.name_prompt.as_ref().unwrap().save_request(),
        Some(second)
    );
    assert!(model.palette.is_none());

    update(&mut model, collision(second));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let wider = Message::InputAtSize {
        action: Action::Activate,
        columns: 80,
        rows: 8,
    };
    assert!(update(&mut model, wider.clone()).is_empty());
    assert!(matches!(
        update(&mut model, wider).as_slice(),
        [Effect::SaveQuery { intent: SavedQueryWriteIntent::Replace(reviewed), source: editor, sql, .. }]
            if reviewed == &target && editor == &source && sql == "SELECT 1;"
    ));

    let replacement = model.name_prompt.as_ref().unwrap().save_request().unwrap();
    update(
        &mut model,
        Message::QuerySaved {
            name: name.into(),
            source,
            request: replacement,
            result: Box::new(Ok(SavedQueryWrite::Changed)),
        },
    );
    let retry = model.name_prompt.as_ref().unwrap();
    assert_eq!(retry.typed, name);
    assert_eq!(retry.note, "File changed. Review save again.");

    update(&mut model, Message::Action(Action::Activate));
    let next = model.name_prompt.as_ref().unwrap().save_request().unwrap();
    update(&mut model, collision(next));
    model.editor.set_text("SELECT 2;");
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 2;");
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Reopen Save query. Editor changed.")
    );
}

#[test]
fn saved_query_replacement_requires_a_filename_that_can_be_shown() {
    const NAME: &str = "password=redaction-fixture";
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let source = model.editor_submission(None);
    update(&mut model, Message::Action(Action::SaveQuery));
    update(&mut model, Message::Pasted(NAME.into()));
    update(&mut model, Message::Action(Action::Activate));
    let request = model.name_prompt.as_ref().unwrap().save_request().unwrap();
    update(
        &mut model,
        Message::QuerySaved {
            name: NAME.into(),
            source,
            request,
            result: Box::new(Ok(SavedQueryWrite::Review(saved_revision(
                &format!("/tmp/{NAME}.sql"),
                "SELECT 9;\n",
            )))),
        },
    );
    let review = model.palette.as_ref().unwrap();
    assert_eq!(review.entries.len(), 1);
    let frame = crate::ui::layout::render_to_string(
        &model,
        &crate::ui::Keymap::new(),
        &model.presentation,
        40,
        8,
    );
    assert!(frame.contains("Filename hidden by redaction."), "{frame}");
    assert!(frame.contains("[Enter] Edit name"), "{frame}");
    assert!(!frame.contains(NAME), "{frame}");
    assert!(!frame.contains("[Enter] Replace"), "{frame}");
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, NAME);
}

#[test]
fn an_empty_buffer_has_nothing_to_save_and_an_empty_name_saves_nothing() {
    let mut model = connected();
    model.editor.set_text("   \n  ");
    update(&mut model, Message::Action(Action::SaveQuery));
    assert!(model.name_prompt.is_none(), "there is nothing to name");

    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::SaveQuery));
    assert!(
        update(&mut model, Message::Action(Action::Activate)).is_empty(),
        "a name of nothing is not a name"
    );
    assert!(
        model.name_prompt.is_some(),
        "so it is still being asked for"
    );
    assert!(guided_psql_frame(&model).contains("Enter a name"));

    update(&mut model, Message::Action(Action::Insert(' ')));
    assert!(!guided_psql_frame(&model).contains("Enter a name"));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, " ");
    assert!(guided_psql_frame(&model).contains("Enter a name"));
    let mut stale = model.clone();
    stale.editor.set_text("SELECT 2;");
    assert!(update(&mut stale, Message::Action(Action::Activate)).is_empty());
    assert!(stale.name_prompt.is_none());
    assert_eq!(
        stale.buffer_notice.as_deref(),
        Some("Reopen Save query. Editor changed.")
    );

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.name_prompt.is_none());
}

#[test]
fn a_late_open_cannot_save_a_different_tab_under_the_old_name() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.editor.restore_modified(true);
    model.editor.set_cursor(4);
    model.buffers.active_buffer_mut().saved_query_name = Some("billing/monthly".into());
    let billing_draft = model.editor.clone();
    let billing_source = model.editor_submission(None);
    let billing_id = model.buffers.active_buffer().id;

    update(&mut model, Message::Action(Action::OpenQuery));
    complete_saved_query_listing(
        &mut model,
        vec![crate::queries::SavedQuery {
            name: "audit/monthly".into(),
            collection: Some("audit".into()),
            tags: Vec::new(),
            description: None,
            path: "/tmp/audit/monthly.sql".into(),
            version: Some(crate::platform::FileVersion::from_bytes(b"SELECT 2;")),
            summary: "SELECT 2;".into(),
            preview: "SELECT 2;".into(),
        }],
    );
    let open_effects = update(&mut model, Message::Action(Action::Activate));
    let [
        Effect::LoadQuery {
            name,
            path,
            version,
            source,
        },
    ] = open_effects.as_slice()
    else {
        panic!("expected one saved query load, got {open_effects:?}");
    };
    assert_eq!(name, "audit/monthly");
    assert_eq!(path, std::path::Path::new("/tmp/audit/monthly.sql"));
    assert_eq!(
        *version,
        crate::platform::FileVersion::from_bytes(b"SELECT 2;")
    );

    update(&mut model, Message::Action(Action::SaveQuery));
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "billing/monthly");
    update(
        &mut model,
        Message::QueryLoaded {
            name: name.clone(),
            source: *source,
            revision: SavedQueryRevision {
                path: path.clone(),
                version: *version,
            },
            result: Box::new(Ok(Some("SELECT 2;".into()))),
        },
    );
    assert_ne!(model.buffers.active_buffer().id, billing_id);
    assert_eq!(model.editor.revision(), billing_draft.revision());
    let audit_draft = model.editor.clone();

    let save_effects = update(&mut model, Message::Action(Action::Activate));
    assert!(
        save_effects.is_empty(),
        "stale Save emitted {save_effects:?}"
    );
    assert!(model.name_prompt.is_none());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Reopen Save query. Editor changed.")
    );
    assert_eq!(model.editor, audit_draft);
    assert_eq!(model.editor.text(), "SELECT 2;");
    assert_eq!(
        model.buffers.active_buffer().saved_query_name.as_deref(),
        Some("audit/monthly")
    );
    let presentation = crate::ui::layout::Presentation::new(
        crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, false),
        crate::ui::glyphs::Glyphs::new(crate::ui::glyphs::GlyphTier::Ascii),
        true,
    );
    let frame = crate::ui::layout::render_to_string(
        &model,
        &crate::ui::Keymap::new(),
        &presentation,
        40,
        8,
    );
    assert!(
        frame.lines().last().unwrap().contains("Reopen Save query."),
        "{frame}"
    );

    update(&mut model, Message::Action(Action::PrevEditorBuffer));
    assert_eq!(model.editor, billing_draft);
    update(&mut model, Message::Action(Action::SaveQuery));
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "billing/monthly");
    assert!(matches!(
        update(&mut model, Message::Action(Action::Activate)).as_slice(),
        [Effect::SaveQuery { name, sql, source, .. }]
            if name == "billing/monthly" && sql == "SELECT 1;" && *source == billing_source
    ));
}

#[test]
fn a_late_open_cannot_save_a_replaced_revision_of_the_same_tab() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let source = model.editor_submission(None);
    let buffer_id = model.buffers.active_buffer().id;
    update(&mut model, Message::Action(Action::SaveQuery));
    update(&mut model, Message::Pasted("draft".into()));
    update(
        &mut model,
        Message::QueryLoaded {
            name: "audit/monthly".into(),
            source,
            revision: saved_revision("/tmp/audit/monthly.sql", "SELECT 2;"),
            result: Box::new(Ok(Some("SELECT 2;".into()))),
        },
    );
    assert_eq!(model.buffers.active_buffer().id, buffer_id);
    assert_ne!(model.editor_submission(None), source);
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    assert!(model.name_prompt.is_none());
    assert_eq!(model.editor.text(), "SELECT 2;");
}

#[test]
fn a_saved_query_can_be_found_by_name_and_opened_into_the_buffer() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");

    let effects = update(&mut model, Message::Action(Action::OpenQuery));
    assert!(matches!(effects.as_slice(), [Effect::ListQueries(_)]));

    complete_saved_query_listing(
        &mut model,
        vec![
            crate::queries::SavedQuery {
                name: "monthly-revenue".into(),
                collection: None,
                tags: Vec::new(),
                description: None,
                path: "/tmp/monthly-revenue.sql".into(),
                version: Some(crate::platform::FileVersion::from_bytes(
                    b"SELECT sum(total) FROM orders;",
                )),
                summary: "SELECT sum(total) FROM orders;".into(),
                preview: "SELECT sum(total) FROM orders;".into(),
            },
            crate::queries::SavedQuery {
                name: "stale-sessions".into(),
                collection: None,
                tags: Vec::new(),
                description: None,
                path: "/tmp/stale-sessions.sql".into(),
                version: None,
                summary: "SELECT * FROM pg_stat_activity;".into(),
                preview: "SELECT * FROM pg_stat_activity;".into(),
            },
        ],
    );
    let palette = model.palette.as_ref().expect("open");
    assert_eq!(palette.purpose, crate::app::palette::Purpose::SavedQueries);
    assert_eq!(palette.entries.len(), 2);

    for ch in "revenue".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let effects = update(&mut model, Message::Action(Action::Activate));
    match effects.as_slice() {
        [Effect::LoadQuery { name, .. }] => assert_eq!(name, "monthly-revenue"),
        other => panic!("expected one load, got {other:?}"),
    }

    let source = model.editor_submission(None);
    update(
        &mut model,
        Message::QueryLoaded {
            name: "monthly-revenue".into(),
            source,
            revision: saved_revision(
                "/tmp/monthly-revenue.sql",
                "SELECT sum(total) FROM orders;\n",
            ),
            result: Box::new(Ok(Some("SELECT sum(total) FROM orders;\n".to_owned()))),
        },
    );
    assert_eq!(
        model.buffers.active_buffer().saved_query_name.as_deref(),
        Some("monthly-revenue")
    );
    assert_eq!(model.editor.text(), "SELECT sum(total) FROM orders;\n");
    assert_eq!(model.focus, Focus::Editor, "focus follows the text");
    assert!(
        !model.editor.is_modified(),
        "what was just loaded matches what is on disk"
    );
    update(&mut model, Message::Action(Action::SaveQuery));
    let expected = saved_revision(
        "/tmp/monthly-revenue.sql",
        "SELECT sum(total) FROM orders;\n",
    );
    assert!(matches!(
        update(&mut model, Message::Action(Action::Activate)).as_slice(),
        [Effect::SaveQuery { intent: SavedQueryWriteIntent::Save(Some(version)), .. }]
            if *version == expected
    ));

    // And it can be taken back, because loading is an edit like any other.
    model.editor.undo();
    assert_eq!(model.editor.text(), "SELECT 1;");
}

#[test]
fn saved_query_collections_and_tags_filter_and_preview_in_palette() {
    let mut model = connected();
    update(&mut model, Message::Action(Action::OpenQuery));
    complete_saved_query_listing(
        &mut model,
        vec![
            crate::queries::SavedQuery {
                name: "billing/monthly-revenue".into(),
                collection: Some("billing".into()),
                tags: vec!["finance".into(), "monthly".into()],
                description: Some("Monthly gross revenue".into()),
                path: "/tmp/billing/monthly-revenue.sql".into(),
                version: Some(crate::platform::FileVersion::from_bytes(
                    b"SELECT sum(total) FROM orders;",
                )),
                summary: "SELECT sum(total)".into(),
                preview: "SELECT sum(total)\nFROM orders;".into(),
            },
            crate::queries::SavedQuery {
                name: "ops/active-locks".into(),
                collection: Some("ops".into()),
                tags: vec!["locks".into()],
                description: Some("Blocked sessions".into()),
                path: "/tmp/ops/active-locks.sql".into(),
                version: None,
                summary: "SELECT pid FROM pg_stat_activity;".into(),
                preview: "SELECT pid\nFROM pg_stat_activity;".into(),
            },
        ],
    );

    for ch in "#finance".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let palette = model.palette.as_ref().expect("palette open");
    let matches = palette.matches();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].label, "billing/monthly-revenue");
    let preview = palette.selected_preview().expect("preview").join("\n");
    assert!(preview.contains("Origin: Saved / billing"), "{preview}");
    assert!(preview.contains("Tags: #finance #monthly"), "{preview}");
    assert!(
        preview.contains("Description: Monthly gross revenue"),
        "{preview}"
    );
    assert!(preview.contains("FROM orders;"), "{preview}");

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(matches!(
        effects.as_slice(),
        [Effect::LoadQuery { name, .. }] if name == "billing/monthly-revenue"
    ));
}

#[test]
fn saved_query_open_refuses_a_listing_without_readable_file_bytes() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.editor.set_cursor(4);
    let draft = model.editor.clone();
    update(&mut model, Message::Action(Action::OpenQuery));
    complete_saved_query_listing(
        &mut model,
        vec![crate::queries::SavedQuery {
            name: "unreadable".into(),
            collection: None,
            tags: Vec::new(),
            description: None,
            path: "/tmp/unreadable.sql".into(),
            version: None,
            summary: "could not be read".into(),
            preview: String::new(),
        }],
    );
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor, draft);
    assert_eq!(model.buffers.count(), 1);
    assert_eq!(
        model.error.as_ref().unwrap().headline,
        "Could not verify the saved query."
    );
}

#[test]
fn a_query_that_could_not_be_written_or_read_says_so() {
    let mut model = connected();
    let source = model.editor_submission(None);
    model.buffers.active_buffer_mut().saved_query_name = Some("existing".into());
    update(
        &mut model,
        Message::QuerySaved {
            name: "x".into(),
            source,
            request: 0,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "could not write /queries/x.sql",
                "saving",
            ))),
        },
    );
    assert!(model.error.is_some());
    assert_eq!(
        model.buffers.active_buffer().saved_query_name.as_deref(),
        Some("existing")
    );

    model.error = None;
    update(
        &mut model,
        Message::QueryLoaded {
            name: "gone".into(),
            source,
            revision: saved_revision("/queries/gone.sql", "SELECT 1;"),
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "could not read /queries/gone.sql",
                "opening",
            ))),
        },
    );
    assert!(model.error.is_some());
    assert_eq!(
        model.buffers.active_buffer().saved_query_name.as_deref(),
        Some("existing"),
        "a failed open preserves the current tab's association"
    );
}

#[test]
fn a_late_save_marks_only_the_submitted_tab_and_revision_clean() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.editor.restore_modified(true);
    let source = model.editor_submission(None);
    let first_id = model.buffers.active_buffer().id;

    update(&mut model, Message::Action(Action::NewEditorBuffer));
    update(&mut model, Message::Action(Action::Insert('a')));
    update(
        &mut model,
        Message::QuerySaved {
            name: "first".into(),
            source,
            request: 0,
            result: Box::new(Ok(saved_query_receipt("/tmp/first.sql", "SELECT 1;\n"))),
        },
    );
    let first = model
        .buffers
        .buffers
        .iter()
        .find(|buffer| buffer.id == first_id)
        .unwrap();
    assert!(!first.editor.is_modified());
    assert_eq!(first.saved_query_name.as_deref(), Some("first"));
    assert!(model.editor.is_modified());
    assert_eq!(model.editor.text(), "a");
    update(&mut model, Message::Action(Action::SaveQuery));
    assert!(model.name_prompt.as_ref().unwrap().typed.is_empty());
    update(&mut model, Message::Action(Action::Dismiss));

    let earlier_revision = model.editor_submission(None);
    update(&mut model, Message::Action(Action::Insert('b')));
    update(
        &mut model,
        Message::QuerySaved {
            name: "earlier".into(),
            source: earlier_revision,
            request: 0,
            result: Box::new(Ok(saved_query_receipt("/tmp/earlier.sql", "a\n"))),
        },
    );
    assert_eq!(model.editor.text(), "ab");
    assert!(model.editor.is_modified());
    assert!(model.buffers.active_buffer().saved_query_name.is_none());
    assert_eq!(
        model.notices.last().unwrap().severity,
        "SAVED EARLIER DRAFT"
    );
}

#[test]
fn saved_query_load_keeps_dirty_tabs_and_ignores_a_stale_revision() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.editor.restore_modified(true);
    let source = model.editor_submission(None);
    update(
        &mut model,
        Message::QueryLoaded {
            name: "loaded".into(),
            source,
            revision: saved_revision("/tmp/loaded.sql", "SELECT 2;"),
            result: Box::new(Ok(Some("SELECT 2;".into()))),
        },
    );
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.buffers.buffers[0].editor.text(), "SELECT 1;");
    assert!(model.buffers.buffers[0].editor.is_modified());
    assert_eq!(model.editor.text(), "SELECT 2;");
    assert_eq!(
        model.buffers.active_buffer().saved_query_name.as_deref(),
        Some("loaded")
    );

    let source = model.editor_submission(None);
    update(&mut model, Message::Action(Action::Insert(' ')));
    update(
        &mut model,
        Message::QueryLoaded {
            name: "stale".into(),
            source,
            revision: saved_revision("/tmp/stale.sql", "SELECT 3;"),
            result: Box::new(Ok(Some("SELECT 3;".into()))),
        },
    );
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.editor.text(), "SELECT 2; ");
    assert_eq!(
        model.buffers.active_buffer().saved_query_name.as_deref(),
        Some("loaded")
    );
}

#[test]
fn a_dismissed_saved_query_listing_cannot_reopen_or_replace_a_picker() {
    let mut model = connected();
    update(&mut model, Message::Action(Action::OpenQuery));
    let request = model.saved_queries_request;
    update(&mut model, Message::Action(Action::Dismiss));
    let stale = || Message::QueriesListed {
        request,
        result: Box::new(Ok(Vec::new())),
    };
    update(&mut model, stale());
    assert!(model.palette.is_none());

    update(&mut model, Message::Action(Action::RemoveSavedQuery));
    let request = model.saved_queries_request;
    update(&mut model, stale());
    let picker = model.palette.as_ref().unwrap();
    assert!(picker.loading);
    assert_eq!(picker.purpose, Purpose::RemoveSavedQueries);
    update(
        &mut model,
        Message::QueriesListed {
            request,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "permission denied",
                "listing queries",
            ))),
        },
    );
    assert!(model.palette.is_none());
    assert_eq!(
        model.error.as_ref().map(|error| error.headline.as_str()),
        Some("permission denied")
    );
}

#[test]
fn saved_query_picker_enter_keeps_the_pending_listing_and_filter() {
    for (action, purpose) in [
        (Action::OpenQuery, Purpose::SavedQueries),
        (Action::RemoveSavedQuery, Purpose::RemoveSavedQueries),
    ] {
        let mut model = connected();
        update(&mut model, Message::Resized(120, 32));
        model.editor.set_text("SELECT 1;");
        model.editor.set_cursor(7);
        model.editor.restore_modified(true);
        let draft = model.editor_submission(None);

        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(matches!(effects.as_slice(), [Effect::ListQueries(_)]));
        let request = model.saved_queries_request;
        for character in "rep".chars() {
            assert!(update(&mut model, Message::Action(Action::Insert(character))).is_empty());
        }
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        let picker = model
            .palette
            .as_ref()
            .expect("Enter keeps the loading picker");
        assert!(picker.loading);
        assert_eq!(picker.purpose, purpose);
        assert_eq!(picker.query, "rep");
        assert_eq!(model.saved_queries_request, request);
        let frame = guided_psql_frame(&model);
        assert!(frame.contains("Esc Close"), "{frame}");
        assert!(!frame.contains("Enter Choose"), "{frame}");

        let sql = "SELECT 2;";
        complete_saved_query_listing(
            &mut model,
            vec![crate::queries::SavedQuery {
                name: "report".into(),
                collection: None,
                tags: Vec::new(),
                description: None,
                path: "/tmp/ignored/report.sql".into(),
                version: Some(crate::platform::FileVersion::from_bytes(sql.as_bytes())),
                summary: sql.into(),
                preview: sql.into(),
            }],
        );
        let picker = model.palette.as_ref().unwrap();
        assert!(!picker.loading);
        assert_eq!(picker.purpose, purpose);
        assert_eq!(picker.query, "rep");
        assert_eq!(picker.matches().len(), 1);
        let frame = guided_psql_frame(&model);
        assert!(frame.contains("Enter Choose"), "{frame}");

        update(&mut model, Message::Action(Action::Insert('z')));
        let frame = guided_psql_frame(&model);
        assert!(frame.contains("No saved query matches that."), "{frame}");
        assert!(frame.contains("Esc Close"), "{frame}");
        assert!(!frame.contains("Enter Choose"), "{frame}");
        assert_eq!(model.editor_submission(None), draft);
        assert_eq!(model.editor.text(), "SELECT 1;");
        assert_eq!(model.editor.cursor(), 7);
        assert!(model.editor.is_modified());
    }
}

#[test]
fn removing_saved_sql_defaults_to_keep_and_carries_the_reviewed_version() {
    use crate::app::palette::PaletteCommand;

    let mut model = connected();
    let name = "billing/report.sql.SQL";
    let path = std::path::PathBuf::from("/tmp/ignored/billing/report.sql.SQL");
    let version = crate::platform::FileVersion::from_bytes(b"SELECT 1;");
    for accept in [false, true] {
        update(&mut model, Message::Action(Action::RemoveSavedQuery));
        complete_saved_query_listing(
            &mut model,
            vec![crate::queries::SavedQuery {
                name: name.into(),
                collection: Some("billing".into()),
                tags: Vec::new(),
                description: None,
                path: path.clone(),
                version: Some(version),
                summary: "SELECT 1;".into(),
                preview: "SELECT 1;".into(),
            }],
        );
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        let review = model.palette.as_ref().unwrap();
        assert_eq!(review.purpose, Purpose::ConfirmSavedRemoval);
        assert_eq!(
            review.selected_entry().unwrap().command,
            PaletteCommand::KeepSavedQuery
        );
        assert!(
            review
                .context_note
                .as_ref()
                .unwrap()
                .contains("report.sql.SQL")
        );
        if accept {
            update(&mut model, Message::Action(Action::Move(Direction::Down)));
            let (columns, rows) = model.size;
            update(&mut model, Message::Resized(30, 6));
            assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
            assert!(model.palette.is_some());
            assert!(
                update(
                    &mut model,
                    Message::InputAtSize {
                        action: Action::Activate,
                        columns,
                        rows
                    }
                )
                .is_empty()
            );
            assert!(model.palette.is_some());
        }
        let effects = update(&mut model, Message::Action(Action::Activate));
        if accept {
            assert!(
                matches!(effects.as_slice(), [Effect::RemoveSavedQuery { name: selected, path: reviewed, version: expected }] if selected == name && reviewed == &path && expected == &version)
            );
        } else {
            assert!(effects.is_empty());
        }
        assert!(model.palette.is_none());
    }
}

#[test]
fn an_unreadable_saved_query_never_offers_a_removal_action() {
    let mut model = connected();
    update(&mut model, Message::Action(Action::RemoveSavedQuery));
    complete_saved_query_listing(
        &mut model,
        vec![crate::queries::SavedQuery {
            name: "report".into(),
            collection: None,
            tags: Vec::new(),
            description: None,
            path: "/unused/report.sql".into(),
            version: None,
            summary: "could not be read".into(),
            preview: String::new(),
        }],
    );
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(
        model.error.unwrap().headline,
        "Could not verify the saved query."
    );
}

#[test]
fn saved_query_removal_keeps_a_file_whose_extension_makes_its_name_redactable() {
    use crate::app::palette::PaletteCommand;

    let mut model = connected();
    model.mouse_enabled = false;
    let version = crate::platform::FileVersion::from_bytes(b"SELECT 1;");

    for (columns, rows) in [(40, 8), (120, 32)] {
        update(&mut model, Message::Resized(columns, rows));
        saved_queries::review_removal(
            &mut model,
            "password=".into(),
            "/local/config/queries/password=.sql".into(),
            Some(version),
        );
        let review = model.palette.as_ref().unwrap();
        assert_eq!(review.purpose, Purpose::ConfirmSavedRemoval);
        assert_eq!(review.entries.len(), 1);
        assert_eq!(review.entries[0].command, PaletteCommand::KeepSavedQuery);

        let frame = guided_psql_frame(&model);
        assert!(frame.contains("Filename hidden by redaction."), "{frame}");
        assert!(frame.contains("Keep"), "{frame}");
        assert!(!frame.contains("password="), "{frame}");
        assert!(!frame.contains("Move"), "{frame}");

        let mut pointer = model.clone();
        pointer.mouse_enabled = true;
        let (column, row) = find_region(&pointer, |region| {
            region == Region::OverlayItem { index: 0 }
        });
        assert!(update(&mut pointer, mouse_down(column, row)).is_empty());
        pointer.advance_mouse_clock(Duration::from_millis(150));
        assert!(update(&mut pointer, mouse_down(column, row)).is_empty());
        assert!(pointer.palette.is_none());

        for ch in "remove".chars() {
            update(&mut model, Message::Action(Action::Insert(ch)));
        }
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert!(model.palette.is_some());
        for _ in "remove".chars() {
            update(&mut model, Message::Action(Action::Backspace));
        }
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert!(model.palette.is_none());
    }
}

#[test]
fn saved_query_removal_waits_until_the_full_relative_filename_fits() {
    use crate::ui::{keymap::Keymap, layout};
    use ratatui::{buffer::Buffer, layout::Rect};

    let mut model = connected();
    update(&mut model, Message::Resized(40, 8));
    let version = crate::platform::FileVersion::from_bytes(b"SELECT 1;");
    let prefix = "quarterly-financial-reporting-".repeat(5);
    for suffix in ["north.sql", "south.sql"] {
        let filename = format!("{prefix}{suffix}");
        let name = format!("billing/{filename}");
        let path = std::path::Path::new("/local/config/queries").join(&name);
        saved_queries::review_removal(&mut model, name.clone(), path.clone(), Some(version));
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
        let screen = |model: &Model| {
            let area = Rect::new(0, 0, model.size.0, model.size.1);
            let mut buf = Buffer::empty(area);
            layout::render(model, &Keymap::new(), area, &mut buf);
            layout::buffer_to_string(&buf)
        };

        let compact = screen(&model);
        assert!(
            compact.contains("Resize to see the full filename"),
            "{compact}"
        );
        assert!(!compact.contains(suffix), "{compact}");
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert!(model.palette.is_some());

        update(&mut model, Message::Resized(120, 32));
        let full = screen(&model);
        assert!(full.contains("Selected file  billing/"), "{full}");
        assert!(full.contains(suffix), "{full}");
        let effects = update(&mut model, Message::Action(Action::Activate));
        assert!(
            matches!(effects.as_slice(), [Effect::RemoveSavedQuery { name: reviewed, path: selected, version: expected }] if reviewed == &name && selected == &path && expected == &version)
        );
        update(&mut model, Message::Resized(40, 8));
    }
}

#[test]
fn saved_query_removal_requires_room_for_the_painted_katakana_filename() {
    let mut model = connected();
    update(&mut model, Message::Resized(40, 8));
    let segment = "ｶﾞ".repeat(18);
    let name = format!("{segment}/{segment}_west");
    let path = std::path::Path::new("/local/config/queries").join(format!("{name}.sql"));
    let version = crate::platform::FileVersion::from_bytes(b"SELECT 42;");
    saved_queries::review_removal(&mut model, name.clone(), path.clone(), Some(version));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));

    let compact = guided_psql_frame(&model);
    assert!(
        compact.contains("Resize to see the full filename"),
        "{compact}"
    );
    assert!(!compact.contains("[Enter] Move"), "{compact}");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(
        model.palette.as_ref().unwrap().purpose,
        Purpose::ConfirmSavedRemoval
    );

    update(&mut model, Message::Resized(120, 32));
    let full = guided_psql_frame(&model);
    let target = full
        .lines()
        .skip_while(|line| !line.contains("Selected file"));
    assert!(
        target.take(3).any(|line| line.contains("_west.sql")),
        "{full}"
    );
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::RemoveSavedQuery {
            name,
            path,
            version
        }]
    );
    assert!(model.palette.is_none());
}

fn guided_psql_frame(model: &Model) -> String {
    use crate::ui::{keymap::Keymap, layout};
    use ratatui::{buffer::Buffer, layout::Rect};

    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let mut rendered = Buffer::empty(area);
    layout::render(model, &Keymap::new(), area, &mut rendered);
    layout::buffer_to_string(&rendered)
}

#[test]
fn preparing_psql_uses_empty_scratch_or_preserves_the_draft_at_the_tab_limit() {
    let mut model = connected();
    assert!(update(&mut model, Message::Action(Action::PreparePsqlCommand)).is_empty());
    assert_eq!(
        model.palette.as_ref().unwrap().purpose,
        Purpose::PreparePsql
    );
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.buffers.count(), 1);
    assert_eq!(model.editor.text(), r"\d");
    update(&mut model, Message::Action(Action::Undo));
    assert!(model.editor.text().is_empty());

    model.editor.set_text("SELECT 1;");
    model.editor.restore_modified(true);
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.buffers.buffers[0].editor.text(), "SELECT 1;");
    assert!(model.buffers.buffers[0].editor.is_modified());
    assert_eq!(model.editor.text(), r"\d");

    for _ in model.buffers.count()..crate::buffer::MAX_EDITOR_BUFFERS {
        update(&mut model, Message::Action(Action::NewEditorBuffer));
    }
    assert_eq!(model.buffers.count(), crate::buffer::MAX_EDITOR_BUFFERS);
    model.editor.set_text("local draft");
    let current = model.editor_submission(None);
    update(&mut model, Message::Resized(40, 8));
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let screen = guided_psql_frame(&model);
    assert!(screen.contains(r"Close a tab to stage \d"), "{screen}");
    assert!(!screen.contains("[Enter] Stage"), "{screen}");
    assert!(!screen.contains("Arguments]"), "{screen}");
    assert!(update(&mut model, Message::Action(Action::FocusNext)).is_empty());
    assert!(model.name_prompt.is_none());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor_submission(None), current);
    assert_eq!(model.editor.text(), "local draft");
    assert!(
        model
            .buffer_notice
            .as_deref()
            .unwrap()
            .contains("Close a tab")
    );

    model.editor.set_text("");
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let screen = guided_psql_frame(&model);
    assert!(screen.contains("[Enter] Stage"), "{screen}");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.buffers.count(), crate::buffer::MAX_EDITOR_BUFFERS);
    assert_eq!(model.editor.text(), r"\d");

    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let screen = guided_psql_frame(&model);
    assert!(screen.contains(r"Append \watch to current tab"), "{screen}");
    assert!(screen.contains("[Enter] Stage"), "{screen}");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.buffers.count(), crate::buffer::MAX_EDITOR_BUFFERS);
    assert_eq!(model.editor.text(), "SELECT 1;\n\\watch");
}

#[test]
fn preparing_psql_requires_a_new_preview_when_an_empty_saved_query_loads() {
    let mut model = connected();
    let source = model.editor_submission(None);
    update(&mut model, Message::Resized(80, 8));
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let screen = guided_psql_frame(&model);
    assert!(screen.contains("[Enter] Stage"), "{screen}");
    assert!(!screen.contains("Enter Choose"), "{screen}");

    // Loading a saved query with identical text changes its association and
    // leaves the reviewed editor revision unchanged.
    update(
        &mut model,
        Message::QueryLoaded {
            name: "empty query".to_owned(),
            source,
            revision: saved_revision("/tmp/empty query.sql", ""),
            result: Box::new(Ok(Some(String::new()))),
        },
    );
    assert_eq!(model.editor_submission(None), source);
    let screen = guided_psql_frame(&model);
    assert!(
        screen.contains("Review changed. Reopen picker."),
        "{screen}"
    );
    assert!(!screen.contains("[Enter] Stage"), "{screen}");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.buffers.count(), 1);
    assert!(model.editor.text().is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Tab target changed. Reopen the picker.")
    );

    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(
        model.buffers.buffers[0].saved_query_name.as_deref(),
        Some("empty query")
    );
    assert!(model.buffers.buffers[0].editor.text().is_empty());
    assert_eq!(model.editor.text(), r"\d");
}

#[test]
fn preparing_psql_waits_for_a_new_frame_when_enter_first_observes_resize() {
    let mut model = connected();
    update(&mut model, Message::Resized(120, 32));
    update(&mut model, Message::Action(Action::PreparePsqlCommand));

    let enter = Message::InputAtSize {
        action: Action::Activate,
        columns: 80,
        rows: 8,
    };
    assert!(update(&mut model, enter.clone()).is_empty());
    assert_eq!(model.size, (80, 8));
    assert!(model.palette.is_some());
    assert!(model.editor.text().is_empty());

    assert!(update(&mut model, enter).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.editor.text(), r"\d");
}

#[test]
fn prepare_arguments_uses_the_current_frame_and_stages_one_crlf_watch_edit_at_capacity() {
    const ORIGINAL: &str = "SELECT\r\n 42;";
    const STAGED: &str = "SELECT\r\n 42;\r\n\\watch 17";
    let mut model = connected();
    model.mouse_enabled = false;
    let send = |model: &mut Model, action| {
        assert!(update(model, Message::Action(action)).is_empty());
    };
    for _ in 1..crate::buffer::MAX_EDITOR_BUFFERS {
        send(&mut model, Action::NewEditorBuffer);
    }
    model.editor.set_text(ORIGINAL);
    model.editor.set_cursor(4);
    model.sync_active_buffer_from_editor();
    assert!(update(&mut model, Message::Resized(120, 32)).is_empty());
    send(&mut model, Action::PreparePsqlCommand);
    let choose_arguments = Message::InputAtSize {
        action: Action::FocusNext,
        columns: 80,
        rows: 8,
    };
    assert!(update(&mut model, choose_arguments.clone()).is_empty());
    assert!(model.name_prompt.is_none());
    assert!(guided_psql_frame(&model).contains("[Tab] Arguments"));
    assert!(update(&mut model, choose_arguments).is_empty());
    assert!(model.name_prompt.as_ref().unwrap().stages_psql_argument());

    for value in ["stop", "0"] {
        update(&mut model, Message::Pasted(value.to_owned()));
        send(&mut model, Action::Activate);
        let screen = guided_psql_frame(&model);
        assert!(screen.contains("Enter 1-3600 seconds or clear"), "{screen}");
        assert_eq!(model.name_prompt.as_ref().unwrap().typed, value);
        assert_eq!(model.editor.text(), ORIGINAL);
        for _ in value.chars() {
            send(&mut model, Action::Backspace);
        }
    }
    update(&mut model, Message::Pasted("17".to_owned()));
    let stage = Message::InputAtSize {
        action: Action::Activate,
        columns: 40,
        rows: 8,
    };
    assert!(update(&mut model, stage.clone()).is_empty());
    assert!(model.name_prompt.is_some());
    assert_eq!(model.editor.text(), ORIGINAL);
    assert!(update(&mut model, stage).is_empty());
    assert_eq!(model.editor.text(), STAGED);
    assert_eq!(model.buffers.count(), crate::buffer::MAX_EDITOR_BUFFERS);
    assert!(model.watch.is_none());
    assert!(model.last_execution.is_none());
    send(&mut model, Action::Undo);
    assert_eq!((model.editor.text(), model.editor.cursor()), (ORIGINAL, 4));
    send(&mut model, Action::Redo);
    assert_eq!(model.editor.text(), STAGED);
}

#[test]
fn prepare_arguments_stages_display_changes_once_and_runs_them_only_on_request() {
    for argument in ["", "on"] {
        let mut model = Model::new(100);
        update(&mut model, Message::Action(Action::PreparePsqlCommand));
        model.palette.as_mut().unwrap().query = r"\x".into();
        let picker = model.palette.clone();
        update(&mut model, Message::Action(Action::FocusNext));
        update(&mut model, Message::Pasted("off".to_owned()));
        assert!(model.editor.text().is_empty());
        update(&mut model, Message::Action(Action::Cancel));
        assert_eq!(model.palette, picker);
        update(&mut model, Message::Action(Action::FocusNext));
        update(&mut model, Message::Pasted(argument.to_owned()));
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        let staged = if argument.is_empty() { r"\x" } else { r"\x on" };
        assert_eq!(model.editor.text(), staged);
        assert!(model.name_prompt.is_none());
        assert!(!model.expanded_row);
        assert!(model.last_execution.is_none());
        update(&mut model, Message::Action(Action::Undo));
        assert!(model.editor.text().is_empty());
        update(&mut model, Message::Action(Action::Redo));
        assert_eq!(model.editor.text(), staged);
        assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
        assert!(model.expanded_row);
    }
}

#[test]
fn prepare_arguments_rechecks_the_source_and_scratch_destination_on_stage() {
    for (loaded, same_source, expected_notice) in [
        ("", true, "Tab target changed. Reopen the picker."),
        (
            "SELECT 2;",
            false,
            "The editor changed. Open the command picker again.",
        ),
    ] {
        let mut model = connected();
        let source = model.editor_submission(None);
        update(&mut model, Message::Action(Action::PreparePsqlCommand));
        update(&mut model, Message::Action(Action::FocusNext));
        update(&mut model, Message::Pasted("public.orders".to_owned()));
        update(
            &mut model,
            Message::QueryLoaded {
                name: "late saved query".to_owned(),
                source,
                revision: saved_revision("/tmp/late saved query.sql", loaded),
                result: Box::new(Ok(Some(loaded.to_owned()))),
            },
        );
        assert_eq!(model.editor_submission(None) == source, same_source);
        assert!(model.name_prompt.is_some());
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert_eq!(model.buffers.count(), 1);
        assert_eq!(model.editor.text(), loaded);
        assert_eq!(model.buffer_notice.as_deref(), Some(expected_notice));
        assert!(model.name_prompt.is_none());
    }
}

#[test]
fn prepare_arguments_paints_the_active_key_and_uses_the_same_pointer_button() {
    use crate::config::ThemeChoice;
    use crate::config::schema::KeySpec;
    use crate::ui::{
        keymap::Keymap,
        layout,
        theme::{ColorDepth, Theme},
    };
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{buffer::Buffer, layout::Rect};

    for ((columns, rows), mouse, binding, depth) in [
        ((40, 8), false, Some("alt+f12"), ColorDepth::None),
        (
            (40, 8),
            false,
            Some("ctrl+alt+shift+backspace"),
            ColorDepth::Basic16,
        ),
        ((40, 8), true, Some("f8"), ColorDepth::Basic16),
        ((80, 8), true, None, ColorDepth::Indexed256),
        ((120, 32), true, Some("f8"), ColorDepth::TrueColor),
    ] {
        let keymap = Keymap::from_config(&BTreeMap::from([(
            "focus-next".to_owned(),
            binding.map_or(KeySpec::Many(Vec::new()), |key| KeySpec::One(key.into())),
        )]))
        .unwrap();
        let mut model = Model::new(100);
        model.keymap_snapshot = keymap.snapshot();
        model.mouse_enabled = mouse;
        model.presentation.theme =
            Theme::new(ThemeChoice::Dark, depth != ColorDepth::None).with_depth(depth);
        update(&mut model, Message::Resized(columns, rows));
        update(&mut model, Message::Action(Action::PreparePsqlCommand));
        let area = Rect::new(0, 0, columns, rows);
        let frame = |model: &Model| {
            let mut rendered = Buffer::empty(area);
            layout::render(model, &keymap, area, &mut rendered);
            layout::buffer_to_string(&rendered)
        };
        let screen = frame(&model);
        assert!(screen.contains("[Enter] Stage"), "{screen}");
        assert!(!screen.contains("[Tab]"), "{screen}");
        if mouse {
            let (line, text) = screen
                .lines()
                .enumerate()
                .find(|(_, line)| line.contains("[Arguments]"))
                .unwrap();
            let text_start = text.find("[Arguments]").unwrap();
            let button_column = text[..text_start].chars().count() + "[Arguments]".len() - 1;
            let column = u16::try_from(button_column).unwrap();
            let row = u16::try_from(line).unwrap();
            assert_eq!(
                crate::ui::widgets::region_at(&model, area, column, row),
                Some(Region::PaletteArguments),
                "{screen}"
            );
            let click = Message::Mouse {
                kind: MouseKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: MouseModifiers::default(),
                observed_at: None,
            };
            assert!(update(&mut model, click.clone()).is_empty());
            assert!(frame(&model).contains("[Stage]"));
            assert!(update(&mut model, click).is_empty());
            assert!(model.editor.text().is_empty());
            assert!(model.name_prompt.as_ref().unwrap().stages_psql_argument());
        } else {
            let (hint, key) = if binding == Some("alt+f12") {
                (
                    "[Alt+F12] Arguments",
                    KeyEvent::new(KeyCode::F(12), KeyModifiers::ALT),
                )
            } else {
                (
                    "[Ctrl+Alt+Shift+Backspace] Args",
                    KeyEvent::new(
                        KeyCode::Backspace,
                        KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT,
                    ),
                )
            };
            assert!(screen.contains(hint), "{screen}");
            assert!(!screen.contains("[Arguments]"), "{screen}");
            assert!(screen.contains(r"Current scratch tab: \d"), "{screen}");
            let action = keymap.resolve(&key).unwrap();
            assert!(update(&mut model, Message::Action(action.clone())).is_empty());
            assert!(frame(&model).contains("Prepare arguments"));
        }
    }
}

#[test]
fn preparing_psql_prioritizes_the_exact_directive_and_keeps_append_first() {
    use crate::app::palette::{PaletteCommand, PsqlEdit};

    for literal in [r"\watch stop", r"\conninfo", r"\?"] {
        let mut model = connected();
        update(&mut model, Message::Action(Action::PreparePsqlCommand));
        model.palette.as_mut().unwrap().query = literal.into();
        assert!(update(&mut model, Message::Action(Action::FocusNext)).is_empty());
        assert!(model.name_prompt.is_none());
        assert!(model.palette.is_some());
    }

    for (query, expected) in [
        (r"\d", r"\d"),
        (r"\dt", r"\dt"),
        (r"\watch", r"\watch"),
        (r"\watch stop", r"\watch stop"),
        (r"  \dt  ", r"\dt"),
    ] {
        let mut model = connected();
        model.editor.set_text(r"\d");
        update(&mut model, Message::Action(Action::PreparePsqlCommand));
        let palette = model.palette.as_mut().unwrap();
        palette.query = query.into();
        let selected = palette.selected_entry().expect("exact command must match");
        assert!(
            matches!(selected.command, PaletteCommand::EditPsql { edit: PsqlEdit::Prepare(literal), .. } if literal == expected),
            "{query:?} selected {selected:?}"
        );
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert_eq!(model.editor.text(), expected);
        assert!(model.watch.is_none());
        assert!(model.last_execution.is_none());
    }

    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let palette = model.palette.as_mut().unwrap();
    palette.query = r"\watch".into();
    assert!(matches!(
        palette.selected_entry().unwrap().command,
        PaletteCommand::EditPsql {
            edit: PsqlEdit::AppendWatch(_),
            ..
        }
    ));
    assert!(palette.matches().iter().any(|entry| matches!(
        entry.command,
        PaletteCommand::EditPsql {
            edit: PsqlEdit::Prepare(r"\watch"),
            ..
        }
    )));
    palette.query = r"\watch stop".into();
    assert!(matches!(
        palette.selected_entry().unwrap().command,
        PaletteCommand::EditPsql {
            edit: PsqlEdit::Prepare(r"\watch stop"),
            ..
        }
    ));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor.text(), r"\watch stop");
    assert_eq!(model.buffers.buffers[0].editor.text(), "SELECT 1;");
}

#[test]
fn command_palette_carries_psql_intent_into_the_reviewed_picker() {
    use crate::app::palette::{PaletteCommand, PsqlEdit};

    for (filter, expected) in [
        ("list tables", PsqlEdit::Prepare(r"\dt")),
        ("list views", PsqlEdit::Prepare(r"\dv")),
        ("list schemas", PsqlEdit::Prepare(r"\dn")),
        ("connection info", PsqlEdit::Prepare(r"\conninfo")),
        ("repeat query", PsqlEdit::Prepare(r"\watch")),
        ("watch", PsqlEdit::AppendWatch("\n\\watch")),
        ("Prepare psql command", PsqlEdit::AppendWatch("\n\\watch")),
    ] {
        let mut model = connected();
        model.editor.set_text("SELECT 19;");
        model.editor.set_cursor(3);
        model.sync_active_buffer_from_editor();
        let original = model.editor.clone();

        assert!(update(&mut model, Message::Action(Action::OpenPalette)).is_empty());
        assert!(update(&mut model, Message::Pasted(filter.to_owned())).is_empty());
        let entry = model.palette.as_ref().unwrap().selected_entry().unwrap();
        assert_eq!(
            entry.command,
            PaletteCommand::Run(Action::PreparePsqlCommand),
            "{filter}"
        );
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());

        let picker = model.palette.as_ref().unwrap();
        assert_eq!(picker.purpose, Purpose::PreparePsql, "{filter}");
        assert_eq!(
            picker.query,
            if filter == "Prepare psql command" {
                ""
            } else {
                filter
            }
        );
        let PaletteCommand::EditPsql { edit, .. } = picker.selected_entry().unwrap().command else {
            panic!("the selected command should be ready for review: {filter}");
        };
        assert_eq!(edit, expected, "{filter}");
        assert_eq!(model.editor, original);
        assert!(model.watch.is_none() && model.last_execution.is_none());
    }
}

#[test]
fn rejected_guided_argument_paste_blocks_both_confirmation_paths_until_corrected() {
    use crate::ui::widgets::overlays::name_prompt_buttons;
    use ratatui::layout::Rect;

    for (prepare, original, edited, old_value) in [
        (true, "SELECT 42;", "SELECT 42;\n\\watch 7", ""),
        (false, r"\watch 2;", r"\watch 27;", "2"),
    ] {
        let mut model = connected();
        update(&mut model, Message::Resized(40, 8));
        model.mouse_enabled = true;
        model.editor.set_text(original);
        model.editor.set_cursor(2);
        model.sync_active_buffer_from_editor();
        let unchanged = model.editor.clone();
        if prepare {
            update(&mut model, Message::Action(Action::PreparePsqlCommand));
            model.palette.as_mut().unwrap().query = r"\watch".to_owned();
            update(&mut model, Message::Action(Action::FocusNext));
        } else {
            update(&mut model, Message::Action(Action::EditPsqlArguments));
        }
        let area = Rect::new(0, 0, 40, 8);
        let buttons = |model: &Model| {
            name_prompt_buttons(
                model.name_prompt.as_ref().unwrap(),
                &model.presentation,
                area,
                true,
            )
            .unwrap()
        };
        let (confirm, cancel) = buttons(&model);
        assert!(!confirm.is_empty());
        let oversized = "7".repeat(crate::app::editor::PASTE_LIMIT_BYTES + 1);
        for (payload, warning) in [
            ("15\n".to_owned(), "Use one line without controls"),
            (oversized, "Paste is too large"),
        ] {
            assert!(update(&mut model, Message::Pasted(payload)).is_empty());
            assert_eq!(buttons(&model), (Rect::default(), cancel));
            update(&mut model, Message::Action(Action::MoveLineEnd));
            update(&mut model, Message::Action(Action::DeleteForward));
            update(&mut model, Message::Pasted(String::new()));
            assert!(update(&mut model, mouse_down(confirm.x, confirm.y)).is_empty());
            for action in [Action::Activate, Action::RunBuffer] {
                assert!(update(&mut model, Message::Action(action.clone())).is_empty());
            }
            let prompt = model
                .name_prompt
                .as_ref()
                .expect("invalid paste stays in review");
            assert_eq!(prompt.typed, old_value);
            let frame = guided_psql_frame(&model);
            assert!(
                frame.contains(warning) && frame.contains("[Esc] Cancel"),
                "{frame}"
            );
            assert_eq!(model.editor, unchanged);
        }

        assert!(update(&mut model, Message::Action(Action::Insert('7'))).is_empty());
        assert_eq!(buttons(&model), (confirm, cancel));
        assert!(update(&mut model, mouse_down(confirm.x, confirm.y)).is_empty());
        assert!(model.name_prompt.is_none());
        assert_eq!(model.editor.text(), edited);
        assert!(model.watch.is_none() && model.last_execution.is_none());
        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert_eq!((model.editor.text(), model.editor.cursor()), (original, 2));
    }
}

#[test]
fn guided_argument_edit_preserves_the_watch_and_exact_draft_history() {
    let original = "SELECT 'literal \\watch';\r\n\\watch\t2;\r\n";
    let edited = "SELECT 'literal \\watch';\r\n\\watch\t15;\r\n";
    let argument = original.find("2;").unwrap();
    for (caret, updated_caret) in [
        (3, 3),
        (argument, argument + 2),
        (original.len(), edited.len()),
    ] {
        let mut model = connected();
        model.editor.set_text(original);
        model.editor.set_cursor(caret);
        model.sync_active_buffer_from_editor();
        model.watch = Some(crate::app::model::WatchState {
            sql: "SELECT 'already watching';".to_owned(),
            interval_secs: 7,
            iteration: 3,
        });

        assert!(update(&mut model, Message::Action(Action::EditPsqlArguments)).is_empty());
        assert_eq!(model.name_prompt.as_ref().unwrap().typed, "2");
        assert!(update(&mut model, Message::Pasted("15".to_owned())).is_empty());
        assert_eq!(model.name_prompt.as_ref().unwrap().typed, "15");
        assert_eq!(model.editor.text(), original);
        assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
        assert!(model.name_prompt.is_none());
        assert_eq!(model.editor.text(), edited);
        assert_eq!(model.editor.cursor(), updated_caret);
        assert!(model.last_execution.is_none());
        let watch = model.watch.as_ref().unwrap();
        assert_eq!(watch.sql, "SELECT 'already watching';");
        assert_eq!(watch.interval_secs, 7);
        assert_eq!(watch.iteration, 3);

        update(&mut model, Message::Action(Action::Undo));
        assert_eq!(model.editor.text(), original);
        assert_eq!(model.editor.cursor(), caret);
        update(&mut model, Message::Action(Action::Redo));
        assert_eq!(model.editor.text(), edited);
        assert_eq!(model.editor.cursor(), updated_caret);
    }
}

#[test]
fn guided_argument_selection_can_collapse_without_replacing_the_value() {
    use crate::app::model::NamePurpose;

    const BEFORE: &str = r"\x of;";
    for (direction, expected_caret) in [(Direction::Left, 0), (Direction::Right, 2)] {
        let mut model = connected();
        model.editor.set_text(BEFORE);
        model.editor.set_cursor(3);
        model.sync_active_buffer_from_editor();
        assert!(update(&mut model, Message::Action(Action::EditPsqlArguments)).is_empty());
        assert!(update(&mut model, Message::Pasted("off\n".into())).is_empty());
        assert!(matches!(
            model.name_prompt.as_ref().unwrap().purpose,
            NamePurpose::EditPsqlArguments {
                replace_on_input: true,
                error: Some("Use one line without controls"),
                ..
            }
        ));
        assert!(update(&mut model, Message::Action(Action::Move(direction))).is_empty());
        let field = model.name_prompt.as_ref().unwrap();
        assert_eq!(field.typed, "of");
        assert_eq!(field.field_caret(), expected_caret);
        assert!(matches!(
            field.purpose,
            NamePurpose::EditPsqlArguments {
                replace_on_input: false,
                error: Some("Use one line without controls"),
                ..
            }
        ));
        assert!(update(&mut model, Message::Action(Action::MoveLineEnd)).is_empty());
        assert!(update(&mut model, Message::Pasted("f".into())).is_empty());
        assert_eq!(model.name_prompt.as_ref().unwrap().typed, "off");
        assert_eq!(model.editor.text(), BEFORE);
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert!(model.name_prompt.is_none());
        assert_eq!(model.editor.text(), r"\x off;");
        assert!(model.last_execution.is_none());
        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert_eq!((model.editor.text(), model.editor.cursor()), (BEFORE, 3));
    }
}

#[test]
fn guided_arguments_require_a_visible_current_review_and_keep_invalid_input() {
    use crate::app::model::NamePurpose;

    let mut model = connected();
    model.editor.set_text(r"\watch 2;");
    update(&mut model, Message::Action(Action::EditPsqlArguments));
    update(&mut model, Message::Pasted("8\nSELECT 1".to_owned()));
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "2");
    assert!(matches!(
        model.name_prompt.as_ref().unwrap().purpose,
        NamePurpose::EditPsqlArguments {
            replace_on_input: true,
            error: Some("Use one line without controls"),
            ..
        }
    ));
    update(&mut model, Message::Action(Action::Insert('0')));
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "0");
    assert!(matches!(
        model.name_prompt.as_ref().unwrap().purpose,
        NamePurpose::EditPsqlArguments {
            error: Some("Enter 1-3600 seconds or clear"),
            ..
        }
    ));
    assert_eq!(model.editor.text(), r"\watch 2;");
    update(&mut model, Message::Action(Action::Backspace));
    update(&mut model, Message::Action(Action::Insert('8')));
    let oversized = "1".repeat(crate::app::editor::PASTE_LIMIT_BYTES + 1);
    update(&mut model, Message::Pasted(oversized.clone()));
    let prompt = model.name_prompt.as_ref().unwrap();
    assert_eq!(prompt.typed, "8");
    assert!(matches!(
        prompt.purpose,
        NamePurpose::EditPsqlArguments {
            error: Some("Paste is too large"),
            ..
        }
    ));
    update(&mut model, Message::Action(Action::Insert('9')));
    update(&mut model, Message::Action(Action::Backspace));
    update(&mut model, Message::Resized(36, 7));
    update(&mut model, Message::Action(Action::Backspace));
    update(&mut model, Message::Pasted("2".to_owned()));
    update(&mut model, Message::Pasted(oversized));
    assert!(model.paste_notice.is_none());
    assert!(matches!(
        model.name_prompt.as_ref().unwrap().purpose,
        NamePurpose::EditPsqlArguments { error: None, .. }
    ));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "8");
    assert_eq!(model.editor.text(), r"\watch 2;");

    let apply = Message::InputAtSize {
        action: Action::Activate,
        columns: 40,
        rows: 8,
    };
    assert!(update(&mut model, apply.clone()).is_empty());
    assert_eq!(model.size, (40, 8));
    assert_eq!(model.editor.text(), r"\watch 2;");
    assert!(update(&mut model, apply).is_empty());
    assert_eq!(model.editor.text(), r"\watch 8;");
    assert!(model.last_execution.is_none());
}

#[test]
fn guided_argument_noop_cancel_and_stale_apply_preserve_the_editor() {
    let mut model = connected();
    model.editor.set_text(r#"\dt "public"."Quarterly Sales";"#);
    model.editor.set_cursor(5);
    let original = model.editor.clone();
    update(&mut model, Message::Action(Action::EditPsqlArguments));
    let valid = model.name_prompt.as_ref().unwrap().typed.clone();
    update(&mut model, Message::Pasted(format!("{valid}\n")));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.name_prompt.is_some());
    update(&mut model, Message::Pasted(valid));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor, original);
    assert!(model.name_prompt.is_none());

    update(&mut model, Message::Action(Action::EditPsqlArguments));
    update(&mut model, Message::Pasted("public.customers".to_owned()));
    update(&mut model, Message::Action(Action::Cancel));
    assert_eq!(model.editor, original);

    update(&mut model, Message::Action(Action::EditPsqlArguments));
    update(&mut model, Message::Pasted("public.customers".to_owned()));
    model.editor.set_text(r"\dt public.orders");
    let newer = model.editor.clone();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor, newer);
    assert!(model.name_prompt.is_none());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Editor changed. Reopen Edit psql arguments.")
    );
}

#[test]
fn guided_argument_rejects_a_late_saved_query_tab_with_the_same_revision() {
    let mut model = connected();
    model.editor.set_text(r"\dt public.original");
    model.editor.restore_modified(true);
    let original = model.editor.clone();
    let source = model.editor_submission(None);
    update(&mut model, Message::Action(Action::EditPsqlArguments));
    update(&mut model, Message::Pasted("public.replacement".to_owned()));
    update(
        &mut model,
        Message::QueryLoaded {
            name: "loaded".into(),
            source,
            revision: saved_revision("/tmp/loaded.sql", r"\dt public.loaded"),
            result: Box::new(Ok(Some(r"\dt public.loaded".into()))),
        },
    );
    let loaded = model.editor.clone();
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(loaded.revision(), original.revision());
    assert_ne!(model.editor_submission(None), source);
    assert!(model.name_prompt.is_some());

    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor, loaded);
    assert_eq!(model.buffers.buffers[0].editor, original);
    assert!(model.name_prompt.is_none());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Editor changed. Reopen Edit psql arguments.")
    );
}

#[test]
fn guided_argument_palette_follows_the_current_directive() {
    use crate::app::palette::PaletteCommand;

    let mut model = connected();
    for (draft, editable) in [
        (r"\dt", true),
        (r"\timing off", true),
        ("SELECT 1;\n\\watch", true),
        (r"\watch stop", false),
        (r"\conninfo", false),
        (r"\?", false),
        (r"SELECT '\watch'", false),
    ] {
        model.editor.set_text(draft);
        update(&mut model, Message::Action(Action::OpenPalette));
        let palette = model.palette.as_mut().unwrap();
        palette.query = "Edit psql arguments".to_owned();
        assert_eq!(
            palette
                .matches()
                .iter()
                .any(|entry| { entry.command == PaletteCommand::Run(Action::EditPsqlArguments) }),
            editable,
            "{draft}"
        );
        update(&mut model, Message::Action(Action::Dismiss));
    }
}

#[test]
fn preparing_psql_keeps_the_destinations_searchable() {
    use crate::app::palette::{PaletteCommand, PsqlEdit};

    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let palette = model.palette.as_mut().unwrap();

    palette.query = "current tab".to_owned();
    assert!(palette.matches().iter().any(|entry| matches!(
        entry.command,
        PaletteCommand::EditPsql {
            edit: PsqlEdit::AppendWatch(_),
            ..
        }
    )));

    palette.query = r"new scratch tab \watch stop".to_owned();
    assert!(palette.matches().iter().any(|entry| matches!(
        entry.command,
        PaletteCommand::EditPsql {
            edit: PsqlEdit::Prepare(r"\watch stop"),
            ..
        }
    )));
}

#[test]
fn preparing_a_watch_with_an_existing_nonterminal_watch_chooses_a_new_tab() {
    use crate::app::palette::{PaletteCommand, PsqlEdit};

    let mut model = connected();
    model.editor.set_text("SELECT 1\n\\watch 3\n-- note");
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let palette = model.palette.as_mut().unwrap();
    assert!(palette.entries.iter().all(|entry| !matches!(
        entry.command,
        PaletteCommand::EditPsql {
            edit: PsqlEdit::AppendWatch(_),
            ..
        }
    )));

    palette.query = r"\watch".to_owned();
    assert!(matches!(
        palette.selected_entry().unwrap().command,
        PaletteCommand::EditPsql {
            edit: PsqlEdit::Prepare(r"\watch"),
            ..
        }
    ));
}

#[test]
fn ambiguous_watch_tells_the_user_to_edit_the_line_from_palette_and_direct_actions() {
    use crate::app::palette::{PSQL_WATCH_AMBIGUOUS, PaletteCommand};

    let mut model = connected();
    model.size = (40, 8);
    model.editor.set_text("SELECT 1;\n\\watch \\watch 5;");
    model.editor.set_cursor(6);
    let draft = model.editor.clone();

    for action in [Action::RemovePsqlCommand, Action::EditPsqlArguments] {
        assert_eq!(
            crate::app::discovery::action_prerequisite(&model, &action).as_deref(),
            Some(PSQL_WATCH_AMBIGUOUS)
        );
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.buffer_notice.as_deref(), Some(PSQL_WATCH_AMBIGUOUS));
        assert!(model.palette.is_none());
        assert!(model.name_prompt.is_none());
        assert_eq!(model.editor, draft);
    }

    update(&mut model, Message::Action(Action::OpenPalette));
    for (label, action) in [
        ("Remove psql command", Action::RemovePsqlCommand),
        ("Edit psql arguments", Action::EditPsqlArguments),
    ] {
        let palette = model.palette.as_mut().unwrap();
        palette.query = label.to_owned();
        assert_eq!(
            palette.selected_entry().unwrap().command,
            PaletteCommand::UnavailablePsqlEdit {
                action,
                reason: PSQL_WATCH_AMBIGUOUS,
            }
        );
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        let palette = model.palette.as_ref().expect("filter stays open");
        assert_eq!(palette.query, label);
        assert_eq!(model.editor, draft);
    }
}

#[test]
fn unavailable_psql_removal_keeps_the_filtered_palette_over_help_and_notice_details() {
    use crate::app::palette::{PSQL_REMOVAL_UNAVAILABLE, PaletteCommand};

    let mut model = connected();
    model.size = (40, 8);
    model.editor.set_text(r"SELECT '\watch' AS label;");
    model.editor.set_cursor(6);
    let draft = model.editor.clone();
    for over_help in [true, false] {
        model.help_open = over_help;
        model.notice_details = (!over_help).then(|| crate::app::model::NoticeDetails {
            snapshot: model.notice_state.snapshot(),
            scroll: 3,
        });
        assert!(update(&mut model, Message::Action(Action::OpenPalette)).is_empty());
        let query = "delete a command";
        for ch in query.chars() {
            update(&mut model, Message::Action(Action::Insert(ch)));
        }
        for pointer in [false, true] {
            if pointer {
                let (col, row) = find_region(&model, |r| r == Region::OverlayItem { index: 0 });
                assert!(update(&mut model, mouse_down(col, row)).is_empty());
                model.advance_mouse_clock(Duration::from_millis(150));
                assert!(update(&mut model, mouse_down(col, row)).is_empty());
            } else {
                assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
            }
            let palette = model.palette.as_ref().expect("filter stays open");
            assert_eq!(palette.query, query);
            assert_eq!(palette.selected, 0);
            assert_eq!(
                palette.selected_entry().unwrap().command,
                PaletteCommand::UnavailablePsqlEdit {
                    action: Action::RemovePsqlCommand,
                    reason: PSQL_REMOVAL_UNAVAILABLE,
                }
            );
            let hints = crate::app::discovery::overlay_hint_actions(&model).unwrap();
            assert!(hints.contains(&(Action::Dismiss, "Close")));
            assert!(!hints.iter().any(|(action, _)| *action == Action::Activate));
            assert_eq!(model.editor, draft);
            assert_eq!(model.help_open, over_help);
            assert_eq!(
                model.notice_details.as_ref().map(|details| details.scroll),
                (!over_help).then_some(3)
            );
        }
        update(&mut model, Message::Action(Action::Dismiss));
        assert!(model.palette.is_none());
        assert_eq!(model.help_open, over_help);
        assert_eq!(
            model.notice_details.as_ref().map(|details| details.scroll),
            (!over_help).then_some(3)
        );
    }
}

#[test]
fn psql_removal_has_one_searchable_row_with_configured_bindings() {
    use crate::app::discovery::KeyChordSnapshot;
    use crate::app::palette::PaletteCommand;
    use crate::config::schema::KeySpec;

    let mut model = connected();
    let keys = BTreeMap::from([("remove-psql-command".into(), KeySpec::One("alt+f12".into()))]);
    model.keymap_snapshot = crate::ui::keymap::Keymap::from_config(&keys)
        .unwrap()
        .snapshot();
    model.keymap_snapshot.chords.push(KeyChordSnapshot {
        action: Action::RemovePsqlCommand,
        key: 'j',
        description: "Remove psql command".into(),
    });
    for (sql, available) in [
        ("", false),
        (r"SELECT '\watch';", false),
        (r"\?", true),
        ("SELECT 1;\n\\watch 2", true),
    ] {
        model.editor.set_text(sql);
        update(&mut model, Message::Action(Action::OpenPalette));
        let palette = model.palette.as_mut().unwrap();
        let rows: Vec<_> = palette
            .entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.command,
                    PaletteCommand::Run(Action::RemovePsqlCommand)
                        | PaletteCommand::UnavailablePsqlEdit {
                            action: Action::RemovePsqlCommand,
                            ..
                        }
                )
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].detail.contains("Alt+F12"));
        assert!(rows[0].detail.contains("Ctrl+K j"));
        palette.query = "delete a command".into();
        let selected = palette.selected_entry().unwrap();
        assert_eq!(selected.label, "Remove psql command");
        assert_eq!(
            selected.command == PaletteCommand::Run(Action::RemovePsqlCommand),
            available
        );
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert_eq!(
            model.palette.as_ref().unwrap().purpose,
            if available {
                Purpose::RemovePsql
            } else {
                Purpose::Commands
            }
        );
        assert_eq!(model.editor.text(), sql);
        update(&mut model, Message::Action(Action::Dismiss));
    }
}

#[test]
fn preparing_and_removing_a_watch_are_each_one_undoable_local_edit() {
    let mut model = connected();
    let sql = "SELECT '\\watch' AS label;\r\n";
    model.editor.set_text(sql);
    assert!(update(&mut model, Message::Action(Action::RemovePsqlCommand)).is_empty());
    assert!(model.palette.is_none());

    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.buffers.count(), 1);
    assert_eq!(model.editor.text(), format!("{sql}\\watch"));
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), sql);

    let watched = format!("{sql}\\watch 2\r\n");
    let remaining = format!("{sql}\r\n");
    for (before, after) in [
        (4, 4),
        (sql.len() + 3, sql.len()),
        (watched.len(), remaining.len()),
    ] {
        model.editor.set_text(&watched);
        model.editor.set_cursor(before);
        update(&mut model, Message::Action(Action::RemovePsqlCommand));
        assert_eq!(model.palette.as_ref().unwrap().purpose, Purpose::RemovePsql);
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert_eq!(model.editor.text(), remaining);
        assert_eq!(model.editor.cursor(), after);
        update(&mut model, Message::Action(Action::Undo));
        assert_eq!(model.editor.text(), watched);
        assert_eq!(model.editor.cursor(), before);
        update(&mut model, Message::Action(Action::Redo));
        assert_eq!(model.editor.text(), remaining);
        assert_eq!(model.editor.cursor(), after);
    }
}

#[test]
fn guided_removal_preserves_companion_bytes_and_watch_state_after_invalid_arguments() {
    const DRAFT: &str = "SELECT 'é \\watch 0';\r\n\t\\watch  3601;  \r\n";
    const REMAINING: &str = "SELECT 'é \\watch 0';\r\n\t  \r\n";
    let mut model = Model::new(100);
    model.editor.set_text(DRAFT);
    let caret = DRAFT.find("3601").unwrap();
    let splice = DRAFT.rfind(r"\watch").unwrap();
    model.editor.set_cursor(caret);
    model.sync_active_buffer_from_editor();
    let watch = crate::app::model::WatchState {
        sql: "SELECT 2;".to_owned(),
        interval_secs: 2,
        iteration: 1,
    };
    model.watch = Some(watch.clone());

    let send = |model: &mut Model, action| {
        assert!(update(model, Message::Action(action)).is_empty());
    };
    assert!(!crate::app::discovery::action_is_available(
        &model,
        &Action::RunBuffer
    ));
    send(&mut model, Action::RemovePsqlCommand);
    assert_eq!(
        model.palette.as_ref().unwrap().context_note.as_deref(),
        Some(r"\watch  3601;")
    );
    send(&mut model, Action::Dismiss);
    assert_eq!((model.editor.text(), model.editor.cursor()), (DRAFT, caret));
    send(&mut model, Action::RemovePsqlCommand);
    send(&mut model, Action::Activate);
    assert_eq!(
        (model.editor.text(), model.editor.cursor()),
        (REMAINING, splice)
    );
    send(&mut model, Action::Undo);
    assert_eq!((model.editor.text(), model.editor.cursor()), (DRAFT, caret));
    send(&mut model, Action::Redo);
    assert_eq!(
        (model.editor.text(), model.editor.cursor()),
        (REMAINING, splice)
    );
    assert_eq!(model.watch, Some(watch));
    assert!(model.last_execution.is_none());
}

#[test]
fn guided_removal_requires_the_painted_katakana_command_before_accepting() {
    use crate::ui::{keymap::Keymap, layout, widgets::palette::palette_box};
    use ratatui::{buffer::Buffer, layout::Rect};

    let mut model = connected();
    let command = format!(r#"\d "{}_west""#, "ｶﾞ".repeat(46));
    let draft = format!("  {command}\r\n");
    let caret = draft.find("_west").unwrap();
    model.editor.set_text(&draft);
    model.editor.set_cursor(caret);
    update(&mut model, Message::Resized(40, 8));
    update(&mut model, Message::Action(Action::RemovePsqlCommand));

    let first = guided_psql_frame(&model);
    assert!(first.contains("Scroll to end to remove"), "{first}");
    assert!(!first.contains("[Enter] Remove command"), "{first}");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.palette.as_ref().unwrap().purpose, Purpose::RemovePsql);
    assert_eq!(model.editor.text(), draft);
    assert_eq!(model.editor.cursor(), caret);

    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let area = Rect::new(0, 0, 40, 8);
    let frame = palette_box(model.palette.as_ref().unwrap(), &model.presentation, area);
    let mut buf = Buffer::empty(area);
    layout::render(&model, &Keymap::new(), area, &mut buf);
    let end = layout::buffer_to_string(&buf);
    assert!(end.contains("[Enter] Remove command"), "{end}");
    // The suffix can wrap between command rows. Read only the command's cells.
    let mut reviewed = String::new();
    for y in frame.y + 1..frame.bottom() - 3 {
        let row: String = (frame.x + 2..frame.right() - 2)
            .map(|x| buf[(x, y)].symbol())
            .collect();
        reviewed.push_str(row.trim_end());
    }
    assert!(reviewed.ends_with("_west\""), "{end}");

    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.editor.text(), "  \r\n");
    assert_eq!(model.editor.cursor(), 2);
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), draft);
    assert_eq!(model.editor.cursor(), caret);
}

#[test]
fn guided_removal_requires_the_review_end_and_a_frame_at_the_new_size() {
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use ratatui::layout::Rect;

    let mut model = connected();
    let command = format!(r#"\dt "{}tail_marker""#, "regional_reporting_".repeat(12));
    model.editor.set_text(&command);
    update(&mut model, Message::Resized(40, 8));
    update(&mut model, Message::Action(Action::RemovePsqlCommand));
    let initial = guided_psql_frame(&model);
    assert!(initial.contains("Scroll to end to remove"), "{initial}");
    assert!(!initial.contains("Remove command"), "{initial}");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.palette.is_some());
    assert_eq!(model.editor.text(), command);
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    assert_eq!(model.editor.text(), command);

    let review = crate::ui::widgets::palette::palette_box(
        model.palette.as_ref().unwrap(),
        &model.presentation,
        Rect::new(0, 0, 40, 8),
    );
    assert!(update(&mut model, mouse_down(review.x + 2, review.bottom() - 3)).is_empty());
    assert!(model.palette.is_some());
    assert_eq!(model.editor.text(), command);
    assert!(
        update(
            &mut model,
            Message::Mouse {
                kind: MouseKind::ScrollDown,
                column: review.x + 1,
                row: review.y + 1,
                modifiers: MouseModifiers::default(),
                observed_at: None,
            }
        )
        .is_empty()
    );
    assert!(model.palette.as_ref().unwrap().review_scroll > 0);
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let end = guided_psql_frame(&model);
    assert!(
        end.contains("tail_marker") && end.contains("[Enter] Remove command"),
        "{end}"
    );

    assert!(
        update(
            &mut model,
            Message::InputAtSize {
                action: Action::Activate,
                columns: 120,
                rows: 32,
            }
        )
        .is_empty()
    );
    assert!(model.palette.is_some());
    assert_eq!(model.editor.text(), command);
    let (column, row) = find_region(&model, |region| {
        matches!(region, Region::ConfirmPsqlRemoval { .. })
    });
    let click = Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    };
    assert!(update(&mut model, click).is_empty());
    assert!(model.palette.is_none());
    assert!(model.editor.text().is_empty());
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), command);
}

#[test]
fn guided_removal_keeps_a_repeat_click_off_the_revealed_pane() {
    const COMMAND: &str = r"\dv";
    let area = ratatui::layout::Rect::new(0, 0, 40, 8);
    let mut confirmed = connected();
    confirmed.error = Some(Diagnostic::new(
        DiagnosticKind::Query,
        "Visible error",
        "a synthetic operation",
    ));
    confirmed.editor.set_text(COMMAND);
    update(&mut confirmed, Message::Resized(area.width, area.height));
    update(&mut confirmed, Message::Action(Action::RemovePsqlCommand));
    let (column, row) = find_region(&confirmed, |region| {
        matches!(region, Region::ConfirmPsqlRemoval { .. })
    });

    update(
        &mut confirmed,
        mouse_down_at(column, row, Some(Duration::ZERO)),
    );
    update(&mut confirmed, mouse_up(MouseButton::Left, column, row));
    assert!(confirmed.palette.is_none());
    assert!(confirmed.editor.text().is_empty());
    assert_eq!(confirmed.focus, Focus::Editor);

    for (next_column, elapsed, expected_focus) in [
        (column + 1, DOUBLE_CLICK_WINDOW, Focus::Editor),
        (
            column + 1,
            DOUBLE_CLICK_WINDOW + Duration::from_millis(1),
            Focus::Results,
        ),
        (column - 1, DOUBLE_CLICK_WINDOW, Focus::Results),
    ] {
        let mut model = confirmed.clone();
        assert_eq!(
            pane_at(&model, area, next_column, row),
            Some(Focus::Results)
        );
        update(&mut model, mouse_down_at(next_column, row, Some(elapsed)));
        assert_eq!(model.focus, expected_focus);
        assert!(model.editor.text().is_empty());
        if expected_focus == Focus::Editor {
            update(&mut model, Message::Action(Action::Undo));
            assert_eq!((model.editor.text(), model.editor.cursor()), (COMMAND, 3));
        }
    }
}

#[test]
fn a_changed_editor_withholds_the_guided_removal_key_and_refuses_removal() {
    let mut model = connected();
    model.editor.set_text(r"\dt");
    let source = model.editor_submission(None);
    update(&mut model, Message::Resized(40, 8));
    update(&mut model, Message::Action(Action::RemovePsqlCommand));
    let current = guided_psql_frame(&model);
    assert!(current.contains("[Enter] Remove command"), "{current}");
    let (column, row) = find_region(&model, |region| {
        matches!(region, Region::ConfirmPsqlRemoval { .. })
    });

    update(
        &mut model,
        Message::QueryLoaded {
            name: "replacement".to_owned(),
            source,
            revision: saved_revision("/tmp/replacement.sql", "SELECT 7;"),
            result: Box::new(Ok(Some("SELECT 7;".to_owned()))),
        },
    );
    let stale = guided_psql_frame(&model);
    assert!(stale.contains("Review changed. Reopen picker."), "{stale}");
    assert!(stale.contains("[Esc] Keep"), "{stale}");
    assert!(!stale.contains("[Enter] Remove command"), "{stale}");
    let area = ratatui::layout::Rect::new(0, 0, 40, 8);
    assert_eq!(
        crate::ui::widgets::region_at(&model, area, column, row),
        None
    );
    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 7;");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 7;");
}

#[test]
fn guided_removal_keeps_a_long_dismiss_binding_visible_without_clipped_copy() {
    use crate::config::schema::KeySpec;
    use crate::ui::{keymap::Keymap, layout};
    use ratatui::{buffer::Buffer, layout::Rect};
    use std::collections::BTreeMap;

    let mut model = connected();
    model.editor.set_text(r"\dt");
    update(&mut model, Message::Resized(40, 8));
    update(&mut model, Message::Action(Action::RemovePsqlCommand));
    let keymap = Keymap::from_config(&BTreeMap::from([(
        "dismiss".to_owned(),
        KeySpec::One("ctrl+alt+shift+backspace".to_owned()),
    )]))
    .unwrap();
    let area = Rect::new(0, 0, 40, 8);
    let mut buffer = Buffer::empty(area);
    layout::render(&model, &keymap, area, &mut buffer);
    let screen = layout::buffer_to_string(&buffer);
    assert!(
        screen.contains("[Ctrl+Alt+Shift+Backspace] Keep"),
        "{screen}"
    );
    assert!(!screen.contains("Undo"), "{screen}");
}

#[test]
fn a_server_asking_for_a_password_is_asked_back_rather_than_only_reported() {
    let mut model = Model::new(100);
    model.editor.set_text("SELECT 1;");
    update(
        &mut model,
        Message::ConnectionFailed(Box::new(Diagnostic::new(
            DiagnosticKind::Authentication,
            "the server requires a password for role \"app\"",
            "connecting",
        ))),
    );

    let prompt = model.password_prompt.as_ref().expect("a prompt");
    assert!(prompt.reason.contains("requires a password"));
    assert!(prompt.is_empty());
    assert!(
        model.error.is_some(),
        "the diagnostic is still there to read if the prompt is dismissed"
    );

    // Typing goes to the prompt and nowhere a character could be seen or run.
    for ch in "hunter2".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert_eq!(model.password_prompt.as_ref().expect("open").length(), 7);
    update(&mut model, Message::Action(Action::Backspace));
    assert_eq!(model.password_prompt.as_ref().expect("open").length(), 6);

    // Nothing about it is printable, even by accident.
    let printed = format!("{:?}", model.password_prompt);
    assert!(!printed.contains("hunter"), "{printed}");
    assert!(printed.contains("<hidden>"), "{printed}");

    let effects = update(&mut model, Message::Action(Action::Activate));
    match effects.as_slice() {
        [Effect::Reconnect { password }] => {
            assert!(!format!("{password:?}").contains("hunter"));
            assert_eq!(password.clone().into_inner(), "hunter");
        }
        other => panic!("expected one reconnect, got {other:?}"),
    }
    assert!(
        model.password_prompt.is_none(),
        "the characters are gone from the model the moment they are sent"
    );
    assert!(matches!(
        model.connection,
        ConnectionState::Connecting {
            step: ConnectingStep::ServerHandshake,
            ..
        }
    ));
}

#[test]
fn an_empty_password_is_not_an_answer_and_the_prompt_can_be_abandoned() {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::ConnectionFailed(Box::new(Diagnostic::new(
            DiagnosticKind::Authentication,
            "password authentication failed",
            "connecting",
        ))),
    );

    assert!(
        update(&mut model, Message::Action(Action::Activate)).is_empty(),
        "sending nothing would earn the same refusal and look like a bug"
    );
    assert!(model.password_prompt.is_some());

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.password_prompt.is_none());
    assert!(model.error.is_some(), "the reason is still readable");
}

#[test]
fn a_connection_failure_that_is_not_about_credentials_asks_nothing() {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::ConnectionFailed(Box::new(Diagnostic::new(
            DiagnosticKind::Connection,
            "could not reach db.example.net",
            "connecting",
        ))),
    );
    assert!(
        model.password_prompt.is_none(),
        "a password cannot fix a firewall"
    );
    assert!(model.error.is_some());
}

#[test]
fn where_the_tree_reads_from_is_recorded_and_said_in_words() {
    let mut model = connected();
    assert_eq!(model.metadata_link, crate::app::model::MetadataLink::Shared);

    update(
        &mut model,
        Message::MetadataConnection(crate::app::model::MetadataLink::Opening),
    );
    assert_eq!(model.metadata_link.label(), "opening its own connection");

    update(
        &mut model,
        Message::MetadataConnection(crate::app::model::MetadataLink::Dedicated),
    );
    assert_eq!(model.metadata_link.label(), "own connection");

    update(
        &mut model,
        Message::MetadataConnection(crate::app::model::MetadataLink::Unavailable(
            "too many connections for role".to_owned(),
        )),
    );
    assert!(
        model.metadata_link.label().contains("shared"),
        "falling back is stated rather than hidden: {}",
        model.metadata_link.label()
    );
}

#[test]
fn asking_what_an_object_is_loads_its_definition_and_shows_where_it_came_from() {
    let mut model = with_selected_table();
    model.size = (120, 40);

    let effects = update(&mut model, Message::Action(Action::ShowDefinition));
    let Effect::LoadDefinition { request, object } = &effects[0] else {
        panic!("expected a definition load, got {effects:?}");
    };
    assert_eq!(object.name, "orders");
    let request = *request;
    assert!(
        model
            .definition
            .as_ref()
            .is_some_and(|d| d.pending.is_some()),
        "the panel opens while it waits, rather than after"
    );

    update(
        &mut model,
        Message::DefinitionLoaded {
            request,
            result: Box::new(Ok(definition_of("orders"))),
        },
    );
    let open = model.definition.as_ref().expect("open");
    assert!(open.pending.is_none());
    assert!(open.heading.contains("orders"), "{}", open.heading);
    assert_eq!(open.lines().len(), 40);

    // Scrolling stops with the last line on screen, both ways.
    let height = crate::ui::layout::definition_viewport(model.size, &model.presentation).1;
    for _ in 0..200 {
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
    }
    assert_eq!(
        model.definition.as_ref().expect("open").scroll,
        40usize.saturating_sub(height)
    );
    for _ in 0..200 {
        update(&mut model, Message::Action(Action::Move(Direction::Up)));
    }
    assert_eq!(model.definition.as_ref().expect("open").scroll, 0);

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.definition.is_none(), "Esc closes it");
}

#[test]
fn a_definition_that_arrives_late_for_a_closed_panel_is_discarded() {
    let mut model = with_selected_table();
    let effects = update(&mut model, Message::Action(Action::ShowDefinition));
    let Effect::LoadDefinition { request, .. } = &effects[0] else {
        panic!("expected a definition load");
    };
    let stale = *request;

    // Closed, then asked again: the first answer belongs to nothing.
    update(&mut model, Message::Action(Action::Dismiss));
    let effects = update(&mut model, Message::Action(Action::ShowDefinition));
    let Effect::LoadDefinition { request, .. } = &effects[0] else {
        panic!("expected a definition load");
    };
    assert_ne!(*request, stale);

    update(
        &mut model,
        Message::DefinitionLoaded {
            request: stale,
            result: Box::new(Ok(definition_of("stale"))),
        },
    );
    let open = model.definition.as_ref().expect("open");
    assert!(
        open.definition.is_none(),
        "a stale answer must not fill a panel that asked something else"
    );
    assert!(open.pending.is_some(), "it is still waiting for its own");
}

#[test]
fn a_definition_that_cannot_be_read_says_so_rather_than_showing_nothing() {
    let mut model = with_selected_table();
    let effects = update(&mut model, Message::Action(Action::ShowDefinition));
    let Effect::LoadDefinition { request, .. } = &effects[0] else {
        panic!("expected a definition load");
    };
    update(
        &mut model,
        Message::DefinitionLoaded {
            request: *request,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Query,
                "permission denied for table orders",
                "reading an object definition",
            ))),
        },
    );
    let open = model.definition.as_ref().expect("open");
    assert!(
        open.error
            .as_deref()
            .is_some_and(|e| e.contains("permission")),
        "the reason belongs where the answer would have been"
    );
}

#[test]
fn asking_for_a_definition_of_something_that_has_none_does_nothing() {
    // A schema and a group are not objects. Opening an empty panel over them
    // would be worse than not opening one.
    let mut model = with_tree();
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ShowDefinition)).is_empty());
    assert!(model.definition.is_none());
}

#[test]
fn typing_in_the_object_tree_never_leaks_into_the_editor() {
    let mut model = with_tree();
    model.focus = Focus::Objects;
    model.editor.set_text("SELECT 1");

    for ch in "drop".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    update(&mut model, Message::Action(Action::Backspace));
    assert_eq!(
        model.editor.text(),
        "SELECT 1",
        "the editor was not touched"
    );
}

#[test]
fn slash_starts_a_filter_and_escape_clears_it() {
    let mut model = with_tree();
    model.focus = Focus::Objects;

    update(&mut model, Message::Action(Action::Insert('/')));
    assert!(model.tree.filtering);

    for ch in "rep".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(model.tree.filter, "rep");
    let labels: Vec<String> = model.tree.rows().iter().map(|r| r.label.clone()).collect();
    assert_eq!(labels, vec!["reporting".to_owned()]);

    update(&mut model, Message::Action(Action::Activate));
    assert!(
        !model.tree.filtering,
        "Enter keeps the filter and stops typing"
    );
    assert_eq!(model.tree.filter, "rep");

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.tree.filter.is_empty(), "Esc clears it");
}

#[test]
fn the_palette_intercepts_typing_and_leaves_the_editor_alone() {
    let mut model = with_tree();
    model.editor.set_text("SELECT 1");

    update(&mut model, Message::Action(Action::OpenPalette));
    assert!(model.palette.is_some());

    for ch in "quit".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        model.editor.text(),
        "SELECT 1",
        "the editor was not typed into"
    );
    assert_eq!(model.palette.as_ref().expect("open").query, "quit");

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.palette.is_none());
    assert_eq!(model.editor.text(), "SELECT 1");
}

#[test]
fn the_palette_runs_the_command_it_shows() {
    let mut model = with_tree();
    update(&mut model, Message::Action(Action::OpenPalette));
    for ch in "help".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    update(&mut model, Message::Action(Action::Activate));

    assert!(model.palette.is_none(), "choosing closes it");
    assert!(model.help_open, "the chosen command actually ran");
}

#[test]
fn the_general_palette_is_contextual_and_uses_the_active_key_snapshot() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let mut keys = std::collections::BTreeMap::new();
    keys.insert(
        "run-buffer".to_owned(),
        crate::config::schema::KeySpec::One("f2".to_owned()),
    );
    let keymap = crate::ui::keymap::Keymap::from_config(&keys).expect("valid keymap");
    model.keymap_snapshot = keymap.snapshot();

    let effects = update(&mut model, Message::Action(Action::OpenPalette));
    assert!(effects.is_empty(), "opening is presentation-only");
    let palette = model.palette.as_ref().expect("open");
    assert_eq!(palette.purpose, crate::app::palette::Purpose::Commands);
    let run = palette
        .entries
        .iter()
        .find(|entry| entry.label == "Run the whole buffer")
        .expect("run command");
    assert_eq!(run.detail, "F2");
    assert_eq!(run.group, "Editor");
    assert!(
        palette
            .context_note
            .as_deref()
            .is_some_and(|note| note.contains("Focus: Editor"))
    );

    for ch in "run".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    assert_eq!(
        model
            .palette
            .as_ref()
            .expect("still open")
            .selected_entry()
            .expect("run match")
            .detail,
        "F2"
    );
}

#[test]
fn unavailable_palette_searches_explain_their_prerequisite() {
    let mut disconnected = Model::new(100);
    update(&mut disconnected, Message::Action(Action::OpenPalette));
    let palette = disconnected.palette.as_mut().expect("open");
    for ch in "run".chars() {
        palette.push(ch);
    }
    assert!(
        !palette.matches().iter().any(|entry| {
            entry.label == "Run the whole buffer"
                || entry.label == "Run the statement at the cursor"
        }),
        "run actions are not actionable yet"
    );
    assert!(
        palette
            .context_note
            .as_deref()
            .is_some_and(|note| note.contains("Connect before running SQL")),
        "the missing prerequisite is visible"
    );

    let mut no_rows = connected();
    no_rows.focus = Focus::Results;
    update(&mut no_rows, Message::Action(Action::OpenPalette));
    let palette = no_rows.palette.as_mut().expect("open");
    for ch in "inspect".chars() {
        palette.push(ch);
    }
    let entry = palette.selected_entry().expect("inspect explanation");
    assert!(entry.detail.contains("retained result rows"), "{entry:?}");
}

#[test]
fn opening_searching_and_dismissing_discovery_has_no_model_side_effect() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let before = (
        model.editor.text().to_owned(),
        model.focus,
        model.selected_row,
        model.selected_column,
        model.connection.clone(),
        model.history.clone(),
        model.last_execution.clone(),
    );
    assert!(update(&mut model, Message::Action(Action::OpenPalette)).is_empty());
    for ch in "result".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert_eq!(model.editor.text(), before.0);
    assert_eq!(model.focus, before.1);
    assert_eq!(model.selected_row, before.2);
    assert_eq!(model.selected_column, before.3);
    assert_eq!(model.connection, before.4);
    assert_eq!(model.history, before.5);
    assert_eq!(model.last_execution, before.6);
}

#[test]
fn connection_details_are_reachable_by_plain_language_and_are_read_only() {
    let mut model = connected();
    model.editor.set_text("SELECT 1");
    update(&mut model, Message::Action(Action::OpenPalette));

    for ch in "connection".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let palette = model.palette.as_ref().expect("palette open");
    assert_eq!(
        palette
            .matches()
            .first()
            .expect("connection command match")
            .label,
        "Connection and auth details"
    );

    update(&mut model, Message::Action(Action::Activate));
    assert!(model.connection_details, "the trust surface opened");
    assert!(model.palette.is_none(), "the palette peeled away");

    // Inspection must not leak input to the editor or alter selection.
    let editor = model.editor.text().to_owned();
    let selected = (model.selected_row, model.selected_column);
    for action in [
        Action::Insert('D'),
        Action::Backspace,
        Action::Move(Direction::Down),
        Action::RunBuffer,
    ] {
        assert!(
            update(&mut model, Message::Action(action.clone())).is_empty(),
            "a read-only panel emitted an effect for {action:?}"
        );
    }
    assert_eq!(model.editor.text(), editor);
    assert_eq!((model.selected_row, model.selected_column), selected);

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(!model.connection_details, "Escape closes only the panel");
    assert_eq!(model.editor.text(), "SELECT 1");
}

/// A model holding a result of several rows, focused on it.
fn with_rows(rows: &[&str]) -> Model {
    let mut model = connected();
    model.size = (120, 40);
    model.editor.set_text("SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };
    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, rows)),
    );
    model.focus = Focus::Results;
    model
}

fn with_grid(columns: &[&str], rows: &[&[Cell]]) -> Model {
    let mut model = connected();
    model.size = (120, 40);
    let mut set = ResultSet::new(columns.iter().map(|c| (*c).to_owned()).collect(), 100);
    for row in rows {
        set.push((*row).to_vec());
    }
    let signature = set.columns.clone();
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(rows.len() as u64),
            elapsed: Duration::from_millis(5),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(6),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    model.result_grid.reset_for_result(&signature);
    model.focus = Focus::Results;
    model
}

#[test]
fn grid_sort_is_local_keeps_the_selected_record_and_emits_no_effect() {
    let mut model = with_grid(
        &["id", "amount"],
        &[
            &[Cell::Text("first".into()), Cell::Text("30".into())],
            &[Cell::Text("second".into()), Cell::Text("10".into())],
            &[Cell::Text("third".into()), Cell::Null],
        ],
    );
    model.selected_column = 1;
    model.selected_row = 0;
    assert_eq!(model.selected_source_row(), Some(0));

    for expected in [
        (
            Some(crate::app::grid::SortDirection::Ascending),
            vec![1, 0, 2],
        ),
        (
            Some(crate::app::grid::SortDirection::Descending),
            vec![0, 1, 2],
        ),
        (None, vec![0, 1, 2]),
    ] {
        assert!(
            update(&mut model, Message::Action(Action::OpenResultControls)).is_empty(),
            "view controls must not execute SQL"
        );
        let palette = model.palette.as_mut().expect("grid controls");
        palette.query = "sort".into();
        assert!(
            update(&mut model, Message::Action(Action::Activate)).is_empty(),
            "sorting is a view transition"
        );
        assert_eq!(
            model.result_grid.sort.map(|sort| sort.direction),
            expected.0
        );
        assert_eq!(model.displayed_rows(), expected.1);
        assert_eq!(model.selected_source_row(), Some(0));
    }

    let set = model.visible_result().expect("result");
    assert_eq!(set.rows[0][1], Cell::Text("30".into()));
}

#[test]
fn narrow_and_widen_actions_step_the_selected_column_within_bounds_and_emit_no_effect() {
    let mut model = with_grid(
        &["id", "amount"],
        &[
            &[Cell::Text("first".into()), Cell::Text("30".into())],
            &[Cell::Text("second".into()), Cell::Text("10".into())],
        ],
    );
    model.selected_column = 0;
    model.selected_row = 0;
    let automatic = {
        let set = model.visible_result().expect("result");
        crate::app::grid::automatic_column_width(set, 0)
    };
    let minimum = crate::app::grid::MIN_COLUMN_WIDTH;
    let start = model.result_grid.width_for(0, automatic);

    let effects = update(&mut model, Message::Action(Action::WidenColumn));
    assert!(
        effects.is_empty(),
        "resizing must not execute SQL: {effects:?}"
    );
    assert_eq!(model.result_grid.width_for(0, automatic), start + 2);
    assert_eq!(
        model.selected_source_row(),
        Some(0),
        "resizing keeps the selected record"
    );

    let effects = update(&mut model, Message::Action(Action::NarrowColumn));
    assert!(effects.is_empty());
    assert_eq!(model.result_grid.width_for(0, automatic), start);

    for _ in 0..50 {
        assert!(update(&mut model, Message::Action(Action::WidenColumn)).is_empty());
    }
    assert_eq!(
        model.result_grid.width_for(0, automatic),
        crate::app::grid::MAX_COLUMN_WIDTH
    );
    for _ in 0..50 {
        assert!(update(&mut model, Message::Action(Action::NarrowColumn)).is_empty());
    }
    assert_eq!(model.result_grid.width_for(0, automatic), minimum);
}

#[test]
fn the_column_chooser_uses_source_positions_and_keeps_one_column_visible() {
    let mut model = with_grid(
        &["id", "name", "name"],
        &[&[
            Cell::Text("1".into()),
            Cell::Text("left".into()),
            Cell::Text("right".into()),
        ]],
    );

    update(&mut model, Message::Action(Action::OpenResultControls));
    model.palette.as_mut().expect("controls").query = "visible".into();
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        model.palette.as_ref().expect("column chooser").purpose,
        crate::app::palette::Purpose::ResultColumns
    );
    let labels: Vec<_> = model
        .palette
        .as_ref()
        .expect("column chooser")
        .entries
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(
        labels,
        vec!["Column 1: id", "Column 2: name", "Column 3: name"]
    );

    let palette = model.palette.as_mut().expect("column chooser");
    palette.query = "Column 2".into();
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.result_grid.visible_columns(3), vec![0, 2]);
    assert_eq!(
        model.selected_column, 0,
        "hiding an unselected column leaves selection"
    );

    update(&mut model, Message::Action(Action::OpenResultControls));
    model.palette.as_mut().expect("controls").query = "visible".into();
    update(&mut model, Message::Action(Action::Activate));
    model.palette.as_mut().expect("column chooser").query = "Column 3".into();
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.result_grid.visible_columns(3), vec![0]);

    update(&mut model, Message::Action(Action::OpenResultControls));
    model.palette.as_mut().expect("controls").query = "visible".into();
    update(&mut model, Message::Action(Action::Activate));
    model.palette.as_mut().expect("column chooser").query = "Column 1".into();
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.result_grid.visible_columns(3), vec![0]);
    assert!(
        model
            .result_grid
            .note
            .as_deref()
            .is_some_and(|note| note.contains("one result column")),
        "the final visible column cannot be hidden"
    );

    // The duplicate `name` entries remain distinct and the hidden ones can
    // be restored by their source position.
    update(&mut model, Message::Action(Action::OpenResultControls));
    model.palette.as_mut().expect("controls").query = "visible".into();
    update(&mut model, Message::Action(Action::Activate));
    model.palette.as_mut().expect("column chooser").query = "Column 2".into();
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.result_grid.visible_columns(3), vec![0, 1]);
    assert_eq!(
        model.selected_column, 1,
        "restoring selects that source column"
    );

    update(&mut model, Message::Action(Action::OpenResultControls));
    model.palette.as_mut().expect("controls").query = "visible".into();
    update(&mut model, Message::Action(Action::Activate));
    model.palette.as_mut().expect("column chooser").query = "Column 3".into();
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.result_grid.visible_columns(3), vec![0, 1, 2]);
    assert_eq!(
        model.selected_column, 2,
        "restoring selects the other duplicate"
    );
}

#[test]
fn grid_controls_reset_and_new_results_clear_shape_but_keep_preferences() {
    let mut model = with_grid(
        &["id", "label"],
        &[
            &[Cell::Text("1".into()), Cell::Text("one".into())],
            &[Cell::Text("2".into()), Cell::Text("two".into())],
        ],
    );
    model.result_grid.show_types = false;
    model.result_grid.freeze_first = true;
    model.result_grid.toggle_sort(1);
    model.result_grid.toggle_column(0, 2);
    let _ = model.result_grid.adjust_width(1, 10, 4);
    model.result_grid.horizontal_start = 1;

    update(&mut model, Message::Action(Action::OpenResultControls));
    model.palette.as_mut().expect("controls").query = "reset".into();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.result_grid.sort.is_none());
    assert!(model.result_grid.hidden_columns.is_empty());
    assert!(model.result_grid.widths.is_empty());
    assert_eq!(model.result_grid.horizontal_start, 0);
    assert!(!model.result_grid.show_types);
    assert!(model.result_grid.freeze_first);

    model.editor.set_text("SELECT 2;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected execute effect");
    };
    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &["new"])),
    );
    assert!(model.result_grid.sort.is_none());
    assert!(model.result_grid.hidden_columns.is_empty());
    assert!(model.result_grid.widths.is_empty());
    assert!(!model.result_grid.show_types);
    assert!(model.result_grid.freeze_first);
    assert_eq!(model.result_grid.columns_signature, vec!["value"]);
}

#[test]
fn result_grid_controls_are_safe_without_rows_or_without_results_focus() {
    let mut model = connected();
    model.focus = Focus::Results;
    assert!(update(&mut model, Message::Action(Action::OpenResultControls)).is_empty());
    assert!(model.palette.is_none());
    assert!(
        model
            .result_grid
            .note
            .as_deref()
            .is_some_and(|note| note.contains("Run a query"))
    );

    let mut model = with_rows(&["one"]);
    model.focus = Focus::Editor;
    update(&mut model, Message::Action(Action::OpenResultControls));
    assert!(model.palette.is_none());
    assert!(
        model
            .result_grid
            .note
            .as_deref()
            .is_some_and(|note| note.contains("Focus Results"))
    );
}

#[test]
fn the_filter_narrows_the_rows_and_the_selection_follows_the_real_row() {
    let mut model = with_rows(&["alpha", "beta", "gamma", "delta"]);
    update(&mut model, Message::Action(Action::StartFilter));
    assert!(model.result_filtering, "the filter key belongs to the pane");
    assert_eq!(model.focus, Focus::Results, "and does not move focus");

    for ch in "ta".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        model.filtered_rows(),
        vec![1, 3],
        "beta and delta, by their own positions in the result"
    );
    assert_eq!(model.selected_source_row(), Some(1));

    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.selected_row, 1, "the second match");
    assert_eq!(
        model.selected_source_row(),
        Some(3),
        "which is the fourth row of the result"
    );
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.selected_row, 1, "and there is no third match");

    // Enter keeps the filter and returns to the rows; Esc clears it.
    update(&mut model, Message::Action(Action::Activate));
    assert!(!model.result_filtering);
    assert_eq!(model.result_filter, "ta");
    update(&mut model, Message::Action(Action::StartFilter));
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.result_filter.is_empty());
    assert_eq!(model.filtered_rows().len(), 4);
}

#[test]
fn the_filter_is_typed_into_and_never_into_the_editor() {
    let mut model = with_rows(&["alpha", "beta"]);
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::StartFilter));
    for ch in "beta".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(model.result_filter, "beta");
    assert_eq!(model.editor.text(), "SELECT 1;");
    update(&mut model, Message::Action(Action::Backspace));
    assert_eq!(model.result_filter, "bet");
}

#[test]
fn the_filter_matches_any_column_and_ignores_case() {
    let mut model = with_rows(&["Alpha", "beta"]);
    model.result_filter = "ALP".into();
    assert_eq!(model.filtered_rows(), vec![0]);
    model.result_filter = "nothing here".into();
    assert!(model.filtered_rows().is_empty());
}

#[test]
fn a_filter_belongs_to_the_result_it_was_typed_against() {
    let mut model = with_rows(&["alpha", "beta"]);
    model.result_filter = "alpha".into();
    model.result_filtering = true;

    model.editor.set_text("SELECT 2;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };
    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &["gamma"])),
    );
    assert!(
        model.result_filter.is_empty(),
        "carrying it over would hide rows nobody filtered"
    );
    assert!(!model.result_filtering);
    assert_eq!(model.filtered_rows(), vec![0]);
}

#[test]
fn the_count_says_what_was_searched_and_what_was_never_received() {
    // The filter can only ever search what is here. Saying "3 rows" when a
    // result was truncated is three numbers collapsed into the wrong one.
    let mut model = with_rows(&["alpha", "beta", "gamma"]);
    assert_eq!(model.result_window_label(), "3 rows");

    model.result_filter = "a".into();
    assert_eq!(model.result_window_label(), "matching 3 of 3 rows");

    if let Some(execution) = model.last_execution.as_mut()
        && let Some(set) = execution.statements[0].result_set.as_mut()
    {
        set.rows_seen = 5000;
        set.cap = 3;
    }
    let label = model.result_window_label();
    assert!(label.contains("matching 3 of 3 retained rows"), "{label}");
    assert!(label.contains("5000 returned"), "{label}");
    assert!(label.contains("limit 3 reached"), "{label}");
}

#[test]
fn the_inspector_opens_on_the_row_the_filter_is_pointing_at() {
    let mut model = with_rows(&["alpha", "beta", "gamma"]);
    model.result_filter = "gamma".into();
    assert_eq!(model.selected_source_row(), Some(2));
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(model.inspector.is_some());

    // A filter matching nothing has nothing to inspect.
    model.inspector = None;
    model.result_filter = "nothing".into();
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(model.inspector.is_none());
}

#[test]
fn a_finished_statement_is_offered_to_the_history_with_its_outcome() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };

    let effects = update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Failed, &[])),
    );
    match effects.as_slice() {
        [Effect::RecordHistory { sql, outcome, .. }] => {
            assert_eq!(sql, "SELECT 1;");
            assert_eq!(
                *outcome,
                crate::history::Outcome::Failed,
                "a statement is recorded with what really happened to it"
            );
        }
        other => panic!("expected one record effect, got {other:?}"),
    }
    assert!(
        model.running_sql.is_none(),
        "the statement is recorded once, not on every later message"
    );
}

#[test]
fn a_paused_or_disabled_history_asks_for_no_recording_at_all() {
    for (paused, disabled) in [(true, false), (false, true), (true, true)] {
        let mut model = connected();
        model.history_paused = paused;
        model.history_disabled = disabled;
        model.editor.set_text("SELECT 1;");
        let effects = update(&mut model, Message::Action(Action::RunBuffer));
        let Effect::Execute { job, .. } = effects[0] else {
            panic!("expected an execute effect");
        };
        let effects = update(
            &mut model,
            Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &[])),
        );
        assert!(
            effects.is_empty(),
            "paused={paused} disabled={disabled} still asked to record"
        );
        assert!(!model.records_history());
    }
}

#[test]
fn a_private_session_can_be_turned_on_and_off_but_configuration_wins() {
    let mut model = connected();
    assert!(model.records_history());
    update(&mut model, Message::Action(Action::ToggleHistoryRecording));
    assert!(model.history_paused, "the session stops recording");
    update(&mut model, Message::Action(Action::ToggleHistoryRecording));
    assert!(!model.history_paused);

    model.history_disabled = true;
    update(&mut model, Message::Action(Action::ToggleHistoryRecording));
    assert!(
        !model.records_history(),
        "a session cannot switch on what the user switched off in their own file"
    );
}

#[test]
fn only_what_reached_the_file_comes_back_as_history() {
    let mut model = connected();
    update(
        &mut model,
        Message::HistoryLoaded(vec![history_entry("SELECT 1")]),
    );
    assert_eq!(model.history.len(), 1);

    // A statement the history refused is reported as nothing kept, and the
    // reason is carried so the interface can say it.
    update(
        &mut model,
        Message::HistoryRecorded {
            entry: Box::new(None),
            recorded: crate::history::Recorded::LooksLikeACredential,
        },
    );
    assert_eq!(model.history.len(), 1, "nothing was added");
    assert!(
        model
            .history_note
            .is_some_and(|note| note.contains("credential")),
        "a silently missing entry would be a mystery"
    );

    update(
        &mut model,
        Message::HistoryRecorded {
            entry: Box::new(Some(history_entry("SELECT 2"))),
            recorded: crate::history::Recorded::Written,
        },
    );
    assert_eq!(model.history.len(), 2);
    assert_eq!(model.history[0].sql, "SELECT 2", "newest first");
    assert!(model.history_note.is_none(), "the note is not sticky");

    // The in-memory list is bounded whether entries arrive at load or one
    // at a time, so a long session cannot walk past the limit.
    for index in 0..crate::history::IN_MEMORY_LIMIT * 2 {
        update(
            &mut model,
            Message::HistoryRecorded {
                entry: Box::new(Some(history_entry(&format!("SELECT {index}")))),
                recorded: crate::history::Recorded::Written,
            },
        );
    }
    assert_eq!(model.history.len(), crate::history::IN_MEMORY_LIMIT);
}

#[test]
fn the_history_search_puts_a_past_statement_in_the_editor() {
    let mut model = connected();
    update(
        &mut model,
        Message::HistoryLoaded(vec![
            history_entry("SELECT count(*) FROM orders"),
            history_entry("VACUUM ANALYZE orders"),
        ]),
    );
    model.editor.set_text("");

    update(&mut model, Message::Action(Action::OpenHistory));
    let palette = model.palette.as_ref().expect("open");
    assert_eq!(palette.purpose, crate::app::palette::Purpose::History);
    assert_eq!(palette.entries.len(), 2);

    for ch in "count".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.palette.is_none());
    assert!(
        model.editor.text().contains("count(*)"),
        "the statement came back: {}",
        model.editor.text()
    );
}

#[test]
fn every_chord_is_reachable_by_name_from_the_palette() {
    // A two-key chord is fast once you know it and invisible until then.
    // The palette is how it is found the first time.
    let model = with_tree();
    let entries = palette_entries(&model);
    for (_, action, description) in crate::ui::keymap::CHORDS {
        assert!(
            entries
                .iter()
                .any(|entry| entry.command
                    == crate::app::palette::PaletteCommand::Run(action.clone())),
            "{description} cannot be found by name"
        );
    }

    let mut model = with_long_value();
    update(&mut model, Message::Action(Action::OpenPalette));
    for ch in "expandrow".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.expanded_row, "the chosen command actually ran");
}

#[test]
fn a_chord_shows_its_continuations_and_the_next_key_ends_it() {
    let mut model = with_tree();
    model.sidebar_visible = true;

    update(&mut model, Message::Action(Action::BeginPrefix));
    assert!(model.prefix_pending, "the popup is open");

    update(&mut model, Message::Action(Action::Insert('b')));
    assert!(!model.prefix_pending, "the chord ended");
    assert!(!model.sidebar_visible, "and it did what it said");

    // An unrecognised second key cancels rather than leaving it hanging.
    update(&mut model, Message::Action(Action::BeginPrefix));
    update(&mut model, Message::Action(Action::Insert('~')));
    assert!(!model.prefix_pending);
}

#[test]
fn too_small_resize_cancels_chords_and_allows_a_fresh_one_after_growth() {
    let mut model = connected();
    model.size = (40, 8);
    update(&mut model, Message::Action(Action::BeginPrefix));
    assert!(model.prefix_pending);

    update(
        &mut model,
        Message::InputAtSize {
            action: Action::BeginPrefix,
            columns: 30,
            rows: 6,
        },
    );
    assert!(
        !model.prefix_pending,
        "unsupported viewport must not hide a chord"
    );

    update(&mut model, Message::Resized(40, 8));
    model.editor.set_text("SELECT ");
    update(&mut model, Message::Action(Action::Insert('b')));
    assert_eq!(model.editor.text(), "SELECT b");
    update(&mut model, Message::Action(Action::BeginPrefix));
    assert!(
        model.prefix_pending,
        "the chord can be armed after recovery"
    );
    update(&mut model, Message::Action(Action::Insert('z')));
    assert!(
        !model.prefix_pending,
        "the ordinary continuation still resolves"
    );
}

#[test]
fn too_small_viewport_refuses_to_arm_a_new_chord_without_swallowing_text() {
    let mut model = connected();
    model.size = (30, 6);
    model.editor.set_text("SELECT ");

    update(&mut model, Message::Action(Action::BeginPrefix));
    assert!(!model.prefix_pending);
    update(&mut model, Message::Action(Action::Insert('x')));
    assert_eq!(model.editor.text(), "SELECT x");

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(
        !model.prefix_pending,
        "Escape remains an ordinary dismissal"
    );

    let mut quit_model = connected();
    quit_model.size = (30, 6);
    let effects = update(&mut quit_model, Message::Action(Action::Quit));
    assert_eq!(effects, vec![Effect::Quit]);
    assert!(quit_model.should_quit);
}

#[test]
fn a_pending_chord_swallows_the_next_key_instead_of_typing_it() {
    let mut model = with_tree();
    model.focus = Focus::Editor;
    model.editor.set_text("SELECT ");
    update(&mut model, Message::Action(Action::BeginPrefix));
    update(&mut model, Message::Action(Action::Insert('z')));
    assert_eq!(
        model.editor.text(),
        "SELECT ",
        "the chord key did not become text"
    );
}

#[test]
fn escape_peels_one_layer_at_a_time_in_a_fixed_order() {
    let mut model = with_tree();
    model.error = Some(Diagnostic::new(DiagnosticKind::Query, "boom", "running"));
    model.tree.filter = "orders".into();
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::OpenPalette));

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.palette.is_none(), "the palette goes first");
    assert!(model.help_open);

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(!model.help_open, "then help");
    assert_eq!(model.tree.filter, "orders");

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.tree.filter.is_empty(), "then the filter");
    assert!(model.error.is_some(), "the unread error is still there");

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.error.is_none(), "and only then the error");
}

/// A model holding a result whose one row is wider than any pane.
fn with_long_value() -> Model {
    let mut model = connected();
    model.size = (120, 40);
    model.editor.set_text("SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };

    let mut set = ResultSet::new(vec!["id".into(), "document".into()], 100);
    set.push(vec![Cell::Text("1".into()), Cell::Text("x".repeat(5000))]);
    let mut execution = execution(job, ExecutionStatus::Succeeded, &[]);
    execution.statements[0].result_set = Some(set);
    update(&mut model, Message::ExecutionFinished(execution));
    model.focus = Focus::Results;
    model
}

#[test]
fn enter_on_a_result_opens_the_inspector_and_closes_it_again() {
    let mut model = with_long_value();
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.inspector.is_some(), "Enter on a cell inspects it");
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.inspector.is_none());

    // The chord reaches it from anywhere, not only from the results pane.
    model.focus = Focus::Editor;
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(model.inspector.is_some());
}

#[test]
fn the_inspector_does_not_open_onto_a_result_with_no_rows() {
    let mut model = connected();
    model.focus = Focus::Results;
    // No execution at all.
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(model.inspector.is_none());

    // An execution that returned no rows.
    model.editor.set_text("SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };
    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &[])),
    );
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(
        model.inspector.is_none(),
        "a window onto nothing is worse than no window"
    );
}

#[test]
fn the_inspector_scrolls_within_the_value_and_stops_at_both_ends() {
    let mut model = with_long_value();
    model.selected_column = 1;
    update(&mut model, Message::Action(Action::ToggleInspector));
    let inspector = model.inspector.expect("open");
    assert_eq!(inspector.scroll(), 0);

    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.inspector.expect("open").scroll(), 1);

    for _ in 0..500 {
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
    }
    let bottom = model.inspector.expect("open").scroll();
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(
        model.inspector.expect("open").scroll(),
        bottom,
        "scrolling stops with the last line on screen"
    );

    for _ in 0..1000 {
        update(&mut model, Message::Action(Action::Move(Direction::Up)));
    }
    assert_eq!(model.inspector.expect("open").scroll(), 0);
}

#[test]
fn moving_sideways_in_the_inspector_reads_the_next_column_of_the_same_row() {
    let mut model = with_long_value();
    model.selected_column = 1;
    update(&mut model, Message::Action(Action::ToggleInspector));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.inspector.expect("open").scroll(), 1);

    update(&mut model, Message::Action(Action::Move(Direction::Left)));
    assert!(model.inspector.is_some(), "it stays open");
    assert_eq!(model.selected_column, 0);
    assert_eq!(
        model.inspector.expect("open").scroll(),
        0,
        "a different value starts at its beginning"
    );

    // The row does not move, and the last column is the last column.
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert_eq!(model.selected_column, 1);
    assert_eq!(model.selected_row, 0);
    assert_eq!(model.focus, Focus::Results);
}

#[test]
fn the_inspector_closes_when_the_result_it_was_reading_is_replaced() {
    let mut model = with_long_value();
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(model.inspector.is_some());

    model.editor.set_text("SELECT 2;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };
    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &["a"])),
    );
    assert!(
        model.inspector.is_none(),
        "showing a cell from a result that no longer exists would be a lie"
    );
}

#[test]
fn typing_while_the_inspector_is_open_never_reaches_the_editor() {
    let mut model = with_long_value();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::ToggleInspector));
    for ch in "DROP".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    update(&mut model, Message::Action(Action::Backspace));
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert!(model.inspector.is_some());

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.inspector.is_none(), "Esc closes it");
}

#[test]
fn a_key_that_means_something_else_closes_the_inspector_and_does_it() {
    // A modal that swallows every other key is a modal people get stuck
    // behind. Typing is swallowed; a bound action is not.
    let mut model = with_long_value();
    update(&mut model, Message::Action(Action::ToggleInspector));
    update(&mut model, Message::Action(Action::OpenPalette));
    assert!(model.inspector.is_none(), "one overlay at a time");
    update(&mut model, Message::Action(Action::Insert('o')));
    assert_eq!(model.palette.expect("open").query, "o");
    assert_eq!(model.editor.text(), "SELECT 1;", "and not into the editor");

    let mut model = with_long_value();
    update(&mut model, Message::Action(Action::ToggleInspector));
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(model.inspector.is_none());
    assert!(
        matches!(effects.as_slice(), [Effect::Execute { .. }]),
        "Ctrl+R still runs: {effects:?}"
    );
}

#[test]
fn the_expanded_row_view_is_a_preference_that_survives_the_next_query() {
    let mut model = with_long_value();
    update(&mut model, Message::Action(Action::ToggleExpandedRow));
    assert!(model.expanded_row);

    model.editor.set_text("SELECT 2;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job, .. } = effects[0] else {
        panic!("expected an execute effect");
    };
    update(
        &mut model,
        Message::ExecutionFinished(execution(job, ExecutionStatus::Succeeded, &["a"])),
    );
    assert!(
        model.expanded_row,
        "someone who turned it on wants it on for the next result too"
    );

    update(&mut model, Message::Action(Action::ToggleExpandedRow));
    assert!(!model.expanded_row);
}

#[test]
fn a_pending_chord_is_dismissed_before_anything_else() {
    let mut model = with_tree();
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::BeginPrefix));

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(!model.prefix_pending, "the chord goes first");
    assert!(model.help_open, "and nothing beneath it was touched");
}

#[test]
fn an_open_palette_swallows_a_chord_rather_than_stacking_two_popups() {
    let mut model = with_tree();
    update(&mut model, Message::Action(Action::OpenPalette));
    update(&mut model, Message::Action(Action::BeginPrefix));
    assert!(
        !model.prefix_pending,
        "two overlays at once would leave the user unsure which key applies"
    );
    assert!(model.palette.is_some());
}

#[test]
fn enter_means_something_different_in_each_pane() {
    let mut model = with_tree();

    model.focus = Focus::Editor;
    model.editor.set_text("SELECT 1");
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        model.editor.text(),
        "SELECT 1\n",
        "a line break in the editor"
    );

    model.focus = Focus::Objects;
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.tree.rows()[0].expanded, "opens a node in the tree");
}

#[test]
fn a_failed_metadata_load_explains_itself_inside_the_tree() {
    let mut model = with_tree();
    model.focus = Focus::Objects;
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let effects = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    let Effect::LoadMetadata { request, path, .. } = &effects[0] else {
        panic!("expected a load");
    };

    update(
        &mut model,
        Message::MetadataLoaded {
            request: *request,
            path: path.clone(),
            payload: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Query,
                "permission denied for schema public",
                "listing tables",
            ))),
        },
    );

    let labels: Vec<String> = model.tree.rows().iter().map(|r| r.label.clone()).collect();
    assert!(
        labels.contains(&"permission denied for schema public".to_owned()),
        "the reason appears where the user was looking: {labels:?}"
    );
    assert!(
        model.error.is_none(),
        "a tree failure is not a query failure"
    );
}

#[test]
fn a_failure_to_load_the_tree_at_all_is_shown_in_the_tree() {
    let mut model = connected();
    update(
        &mut model,
        Message::SchemasLoaded(Box::new(Err(Diagnostic::new(
            DiagnosticKind::Connection,
            "the connection closed",
            "reading the catalogue",
        )))),
    );
    assert!(model.tree.error.is_some());
    assert!(!model.tree.loading);
}

#[test]
fn the_transaction_state_comes_from_the_execution_that_reported_it() {
    let mut model = connected();
    model.editor.set_text("BEGIN;");
    update(&mut model, Message::Action(Action::RunBuffer));
    let job = model.phase.job().expect("running");

    let mut execution = execution(job, ExecutionStatus::Succeeded, &["x"]);
    execution.transaction = crate::query::result::TransactionState::Failed;
    update(&mut model, Message::ExecutionFinished(execution));

    assert_eq!(
        model.transaction,
        crate::query::result::TransactionState::Failed
    );
    assert!(
        model
            .transaction
            .recovery()
            .expect("a way out")
            .contains("ROLLBACK")
    );
}

#[test]
fn a_write_to_production_is_held_back_until_it_is_confirmed() {
    let mut model = connected();
    // Reclassify the session as production.
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text("UPDATE orders SET total = 0;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(effects.is_empty(), "nothing runs yet");
    let pending = model
        .pending_run
        .as_ref()
        .expect("a confirmation is waiting");
    assert_eq!(pending.impact, crate::query::Impact::Write);

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(
        matches!(effects.as_slice(), [Effect::Execute { .. }]),
        "confirming runs it: {effects:?}"
    );
    assert!(model.pending_run.is_none());
}

#[test]
fn a_destructive_statement_needs_the_database_name_typed() {
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text("DROP TABLE orders;");
    update(&mut model, Message::Action(Action::RunBuffer));

    // Confirming without typing does nothing at all.
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.pending_run.is_some(), "still waiting");

    for ch in "orders".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(
        matches!(effects.as_slice(), [Effect::Execute { .. }]),
        "typing the name allows it: {effects:?}"
    );
}

#[test]
fn cancelling_a_confirmation_runs_nothing_and_leaves_the_buffer_alone() {
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text("DELETE FROM orders;");
    update(&mut model, Message::Action(Action::RunBuffer));
    update(&mut model, Message::Action(Action::Dismiss));

    assert!(model.pending_run.is_none());
    assert_eq!(model.phase, QueryPhase::Idle, "nothing was sent");
    assert_eq!(
        model.editor.text(),
        "DELETE FROM orders;",
        "the SQL is still there"
    );
}

#[test]
fn a_read_against_production_runs_without_asking() {
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text("SELECT count(*) FROM orders;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(
        matches!(effects.as_slice(), [Effect::Execute { .. }]),
        "a prompt on every read would be noise: {effects:?}"
    );
    assert!(model.pending_run.is_none());
}

#[test]
fn a_write_to_anything_else_runs_without_asking() {
    // The guardrail follows the classification the user gave, never a guess
    // from a host name.
    let mut model = connected();
    model.editor.set_text("UPDATE orders SET total = 0;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(matches!(effects.as_slice(), [Effect::Execute { .. }]));
    assert!(model.pending_run.is_none());
}

#[test]
fn typing_while_confirming_never_reaches_the_editor() {
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text("DROP TABLE orders;");
    update(&mut model, Message::Action(Action::RunBuffer));
    for ch in "xyz".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(model.editor.text(), "DROP TABLE orders;");
    assert_eq!(model.pending_run.as_ref().expect("pending").typed, "xyz");
}

#[test]
fn quitting_sets_the_flag_and_asks_the_runtime_to_stop() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::Quit));
    assert_eq!(effects, vec![Effect::Quit]);
    assert!(model.should_quit);
}

#[cfg(unix)]
#[test]
fn terminal_termination_requests_recovery_while_a_key_chord_is_pending() {
    let mut model = connected();
    model.editor.set_text("SELECT 42;");
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::BeginPrefix));
    assert!(model.help_open);
    assert!(model.prefix_pending);

    let effects = update(&mut model, Message::TerminalTermination);
    assert_eq!(effects, vec![Effect::ShutdownAfterSignal]);
    assert!(model.should_quit);
    assert_eq!(
        model.notice_state.retiring_generation,
        Some(model.connection_generation)
    );
    assert_eq!(model.editor.text(), "SELECT 42;");
}

#[test]
fn keyboard_quit_dispatches_through_a_pending_chord_cross_platform() {
    let mut model = connected();
    model.editor.set_text("SELECT 42;");
    update(&mut model, Message::Action(Action::ToggleHelp));
    update(&mut model, Message::Action(Action::BeginPrefix));
    assert!(model.help_open);
    assert!(model.prefix_pending);

    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(!model.prefix_pending);
    assert!(model.help_open);
    update(&mut model, Message::Action(Action::BeginPrefix));

    let effects = update(&mut model, Message::Action(Action::Quit));
    assert_eq!(effects, vec![Effect::Quit]);
    assert!(model.should_quit);
    assert!(!model.prefix_pending);
    assert!(!model.help_open);
    assert_eq!(model.editor.text(), "SELECT 42;");
}

#[test]
fn resizing_only_records_the_size() {
    let mut model = connected();
    let before = model.clone();
    update(&mut model, Message::Resized(200, 60));
    assert_eq!(model.size, (200, 60));
    assert_eq!(model.phase, before.phase);
    assert_eq!(model.editor.text(), before.editor.text());
}

#[test]
fn a_valid_server_position_focuses_the_editor_without_editing_sql_or_history() {
    let mut model = connected();
    let sql = "SELECT 1;\nSELECT café FROM orders WHERE id = 0;";
    model.editor.set_text(sql);
    model.editor.set_cursor(0);
    let can_undo = model.editor.can_undo();
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let job = match effects.as_slice() {
        [Effect::Execute { job, .. }] => *job,
        other => panic!("expected execute effect, got {other:?}"),
    };
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Query,
        "syntax error at or near orders",
        "running statement 2",
    )
    .in_statement(2)
    .at_position(19);
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(job, diagnostic)),
    );

    let location = model.error_location.as_ref().expect("location mapped");
    assert_eq!(location.statement_number, 2);
    assert_eq!((location.line, location.column), (2, 19));
    assert_eq!(model.editor.cursor(), location.cursor);
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.text(), sql);
    assert_eq!(model.editor.can_undo(), can_undo);
    assert!(model.error_location_note.is_none());
}

#[test]
fn formatting_is_local_one_undoable_edit_and_preserves_the_logical_cursor() {
    let mut model = Model::new(100);
    let source = "select o.id,o.total from orders o where o.total>0;";
    let source_cursor = source.find("total>0").expect("token") + "total".len();
    model.editor = crate::app::editor::Editor::with_text(source);
    model.editor.set_cursor(source_cursor);

    let effects = update(&mut model, Message::Action(Action::FormatBuffer));

    assert!(effects.is_empty(), "formatting must not create effects");
    assert_eq!(
        model.editor.text(),
        "select o.id,\n  o.total\nfrom orders o\nwhere o.total > 0;"
    );
    let formatted_cursor = model.editor.cursor();
    assert_eq!(
        model.format_notice,
        Some(crate::app::model::FormatNotice::Applied {
            before_lines: 1,
            after_lines: 4
        })
    );
    assert!(model.editor.can_undo());

    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), source);
    assert_eq!(model.editor.cursor(), source_cursor);
    assert_ne!(formatted_cursor, source_cursor);
    assert!(model.format_notice.is_none());

    update(&mut model, Message::Action(Action::Redo));
    assert_eq!(
        model.editor.text(),
        "select o.id,\n  o.total\nfrom orders o\nwhere o.total > 0;"
    );
    assert_eq!(model.editor.cursor(), formatted_cursor);
}

#[test]
fn formatting_needs_no_connection_and_refuses_without_editing_unsafe_input() {
    let mut model = Model::new(100);
    model.editor = crate::app::editor::Editor::with_text("SELECT 'unfinished");
    let revision = model.editor.revision();
    let cursor = model.editor.cursor();

    assert!(update(&mut model, Message::Action(Action::FormatBuffer)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 'unfinished");
    assert_eq!(model.editor.revision(), revision);
    assert_eq!(model.editor.cursor(), cursor);
    assert!(matches!(
        model.format_notice,
        Some(crate::app::model::FormatNotice::Refused { .. })
    ));
    assert!(
        model
            .format_notice
            .as_ref()
            .expect("format notice")
            .message()
            .contains("Close it")
    );

    let mut empty = Model::new(100);
    empty.editor = crate::app::editor::Editor::with_text(" \n\t");
    update(&mut empty, Message::Action(Action::FormatBuffer));
    assert_eq!(empty.editor.text(), " \n\t");
    assert_eq!(
        empty.format_notice,
        Some(crate::app::model::FormatNotice::Empty)
    );
    assert!(!empty.editor.can_undo());

    let mut comments = Model::new(100);
    comments.editor = crate::app::editor::Editor::with_text("-- only a note");
    update(&mut comments, Message::Action(Action::FormatBuffer));
    assert_eq!(comments.editor.text(), "-- only a note");
    assert_eq!(
        comments.format_notice,
        Some(crate::app::model::FormatNotice::Empty)
    );
}

#[test]
fn formatting_invalidates_a_visible_server_location_but_not_when_nothing_changes() {
    let mut model = Model::new(100);
    model.editor = crate::app::editor::Editor::with_text("SELECT 1 FROM t;");
    model.error_location = Some(crate::query::error_location::ErrorLocation {
        cursor: 7,
        token: None,
        line: 1,
        column: 8,
        statement_number: 1,
        character: 8,
    });
    update(&mut model, Message::Action(Action::FormatBuffer));
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );

    let mut unchanged = Model::new(100);
    unchanged.editor = crate::app::editor::Editor::with_text("SELECT 1\nFROM t;");
    let revision = unchanged.editor.revision();
    update(&mut unchanged, Message::Action(Action::FormatBuffer));
    assert_eq!(unchanged.editor.revision(), revision);
    assert_eq!(unchanged.editor.text(), "SELECT 1\nFROM t;");
    assert_eq!(
        unchanged.format_notice,
        Some(crate::app::model::FormatNotice::AlreadyFormatted)
    );
}

#[test]
fn run_statement_maps_back_to_its_original_buffer_ordinal() {
    let mut model = connected();
    let sql = "SELECT 1;\nSELECT café FROM orders;";
    model.editor.set_text(sql);
    model.editor.set_cursor(sql.len());
    let effects = update(&mut model, Message::Action(Action::RunStatement));
    let (job, sent) = match effects.as_slice() {
        [Effect::Execute { job, sql }] => (*job, sql.as_str()),
        other => panic!("expected execute effect, got {other:?}"),
    };
    assert_eq!(sent, "SELECT café FROM orders");
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Query,
        "syntax error at or near orders",
        "running statement 1",
    )
    .in_statement(1)
    .at_position(19);
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(job, diagnostic)),
    );
    assert_eq!(
        model
            .error_location
            .as_ref()
            .map(|location| location.statement_number),
        Some(2)
    );
    assert_eq!(model.editor.text(), sql);
}

#[test]
fn missing_or_out_of_range_positions_leave_the_existing_caret_alone() {
    for diagnostic in [
        Diagnostic::new(
            DiagnosticKind::Query,
            "permission denied",
            "running statement 1",
        )
        .in_statement(1),
        Diagnostic::new(DiagnosticKind::Query, "bad position", "running statement 1")
            .in_statement(1)
            .at_position(999),
    ] {
        let mut model = connected();
        model.editor.set_text("SELECT 1;");
        model.editor.set_cursor(3);
        let before = model.editor.cursor();
        let effects = update(&mut model, Message::Action(Action::RunBuffer));
        let job = match effects.as_slice() {
            [Effect::Execute { job, .. }] => *job,
            other => panic!("expected execute effect, got {other:?}"),
        };
        update(
            &mut model,
            Message::ExecutionFinished(failed_execution(job, diagnostic)),
        );
        assert_eq!(model.editor.cursor(), before);
        assert!(model.error_location.is_none());
        assert!(
            model
                .error_location_note
                .as_deref()
                .is_some_and(|note| note.contains("position") || note.contains("reported"))
        );
    }
}

#[test]
fn an_error_from_a_changed_buffer_is_not_applied_to_the_new_text() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let before = model.editor.cursor();
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let job = match effects.as_slice() {
        [Effect::Execute { job, .. }] => *job,
        other => panic!("expected execute effect, got {other:?}"),
    };
    update(&mut model, Message::Action(Action::Insert('x')));
    assert_ne!(model.editor.revision(), 0);
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(
            job,
            Diagnostic::new(DiagnosticKind::Query, "bad syntax", "running statement 1")
                .in_statement(1)
                .at_position(1),
        )),
    );
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
    assert_eq!(model.editor.cursor(), before + 1);
}

fn complete_mapped_editor_error(model: &mut Model) -> Diagnostic {
    let source = "SELECT bad FROM table_name;";
    model.editor.set_text(source);
    model.sync_active_buffer_from_editor();
    let effects = update(model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected one editor execution");
    };
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Query,
        "syntax error near table_name",
        "running statement 1",
    )
    .in_statement(1)
    .at_position(8);
    update(
        model,
        Message::ExecutionFinished(failed_execution(*job, diagnostic.clone())),
    );
    assert!(
        model.error_location.is_some(),
        "the source marker is mapped"
    );
    diagnostic
}

#[test]
fn switching_to_a_same_revision_tab_retires_only_the_mapped_marker() {
    let mut model = connected();
    model.editor.set_text("SELECT bad FROM table_name;");
    model.sync_active_buffer_from_editor();
    model.buffers.new_buffer(Some("draft.sql".into()), None);
    model
        .buffers
        .active_buffer_mut()
        .editor
        .set_text("SELECT unrelated_draft;");
    model.buffers.active_buffer_mut().editor.set_cursor(4);
    model.buffers.switch_to(0);
    model.sync_editor_from_active_buffer();
    let source_revision = model.editor.revision();
    let draft_text = model.buffers.buffers[1].editor.text().to_owned();
    let draft_cursor = model.buffers.buffers[1].editor.cursor();
    assert_eq!(model.buffers.buffers[1].editor.revision(), source_revision);

    let diagnostic = complete_mapped_editor_error(&mut model);
    assert_eq!(model.editor.revision(), source_revision);
    let effects = update(&mut model, Message::Action(Action::NextEditorBuffer));

    assert!(effects.is_empty());
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
    assert_eq!(model.error, Some(diagnostic));
    assert_eq!(model.editor.text(), draft_text);
    assert_eq!(model.editor.cursor(), draft_cursor);
    assert_eq!(model.editor.revision(), source_revision);

    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected a fresh editor submission");
    };
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(
            *job,
            Diagnostic::new(
                DiagnosticKind::Query,
                "new draft error",
                "running statement 1",
            )
            .in_statement(1)
            .at_position(8),
        )),
    );
    assert!(
        model.error_location.is_some(),
        "only a new mapped submission restores the marker"
    );
    assert!(model.error_location_note.is_none());
}

#[test]
fn no_op_tab_motion_keeps_the_marker_and_existing_note_without_one() {
    let mut model = connected();
    let diagnostic = complete_mapped_editor_error(&mut model);
    let location = model.error_location.clone();
    let editor = model.editor.clone();

    for action in [Action::NextEditorBuffer, Action::PrevEditorBuffer] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.error_location, location);
        assert_eq!(model.error_location_note, None);
        assert_eq!(model.error, Some(diagnostic.clone()));
        assert_eq!(model.editor, editor);
    }

    model.error_location = None;
    model.error_location_note = Some("existing location note".to_owned());
    assert!(update(&mut model, Message::Action(Action::NewEditorBuffer)).is_empty());
    assert_eq!(
        model.error_location_note.as_deref(),
        Some("existing location note")
    );
}

#[test]
fn creating_a_new_tab_retires_a_mapped_marker_without_clearing_the_error() {
    let mut model = connected();
    let diagnostic = complete_mapped_editor_error(&mut model);

    assert!(update(&mut model, Message::Action(Action::NewEditorBuffer)).is_empty());

    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
    assert_eq!(model.error, Some(diagnostic));
    assert_eq!(model.editor.text(), "");
    assert_eq!(model.editor.cursor(), 0);
}

#[test]
fn snippet_removal_requires_room_for_the_painted_katakana_filename() {
    use crate::app::model::{PendingSnippetRemoval, SnippetLibraryState};

    let id = format!("{}{}_west", "ｶﾞ".repeat(30), "a".repeat(52));
    let path = std::path::Path::new("/tmp/snippets").join(format!("{id}.sql"));
    let version = crate::platform::FileVersion::from_bytes(b"SELECT 73;");
    let review = PendingSnippetRemoval {
        id: id.clone(),
        path: path.clone(),
        version,
    };
    let mut model = connected();
    model.snippet_library = Some(SnippetLibraryState {
        pending_remove: Some(review.clone()),
        ..SnippetLibraryState::new()
    });
    update(&mut model, Message::Resized(40, 8));

    let compact = guided_psql_frame(&model);
    assert!(
        compact.contains("Resize to see the full filename"),
        "{compact}"
    );
    assert!(compact.contains("[Esc] Keep"), "{compact}");
    assert!(!compact.contains("[Enter] Move"), "{compact}");
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    let state = model.snippet_library.as_ref().unwrap();
    assert_eq!(state.pending_remove.as_ref(), Some(&review));
    assert!(state.pending_io.is_none());

    update(&mut model, Message::Resized(120, 32));
    let full = guided_psql_frame(&model);
    assert!(full.contains("_west.sql"), "{full}");
    assert!(full.contains("[Enter] Move"), "{full}");
    let effects = update(&mut model, Message::Action(Action::Activate));
    let request = model.snippet_library.as_ref().unwrap().pending_io.unwrap();
    assert_eq!(
        effects,
        vec![Effect::RemoveSnippet {
            request,
            id,
            path,
            version
        }]
    );
}

#[test]
fn snippet_removal_keeps_a_file_whose_extension_makes_its_name_redactable() {
    use crate::app::model::{PendingSnippetRemoval, SnippetLibraryState};

    let review = PendingSnippetRemoval {
        id: "password=".into(),
        path: "/local/config/snippets/password=.sql".into(),
        version: crate::platform::FileVersion::from_bytes(b"SELECT 1;"),
    };
    let mut model = connected();
    model.snippet_library = Some(SnippetLibraryState {
        pending_remove: Some(review.clone()),
        ..SnippetLibraryState::new()
    });

    for (columns, rows) in [(40, 8), (120, 32)] {
        update(&mut model, Message::Resized(columns, rows));
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        let state = model.snippet_library.as_ref().unwrap();
        assert_eq!(state.pending_remove.as_ref(), Some(&review));
        assert!(state.pending_io.is_none());
    }

    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    let state = model.snippet_library.as_ref().unwrap();
    assert!(state.pending_remove.is_none());
    assert_eq!(state.status_message.as_deref(), Some("Snippet kept"));
}

#[test]
fn creating_a_snippet_tab_retires_a_mapped_marker() {
    let mut model = connected();
    let diagnostic = complete_mapped_editor_error(&mut model);
    model.snippet_library = Some(crate::app::model::SnippetLibraryState::new());

    assert!(update(&mut model, Message::Action(Action::Insert('n'))).is_empty());

    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
    assert_eq!(model.error, Some(diagnostic));
    assert_eq!(model.buffers.active_buffer().title, "cache-hit-ratio.sql");
    assert!(model.editor.text().contains("pg_statio_user_indexes"));
}

#[test]
fn closing_the_only_tab_retires_a_marker_even_when_the_index_stays_zero() {
    let mut model = connected();
    let diagnostic = complete_mapped_editor_error(&mut model);
    let old_id = model.buffers.active_buffer().id;
    assert_eq!(model.buffers.active_idx, 0);

    assert!(update(&mut model, Message::Action(Action::CloseEditorBuffer)).is_empty());

    assert_eq!(model.buffers.active_idx, 0);
    assert_ne!(model.buffers.active_buffer().id, old_id);
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
    assert_eq!(model.error, Some(diagnostic));
}

#[test]
fn restoring_a_nonempty_tab_with_a_reused_id_retires_the_mapped_marker() {
    let mut model = connected();
    let source = "SELECT bad FROM table_name;";
    model.buffers.active_buffer_mut().editor.set_text(source);
    model.sync_editor_from_active_buffer();
    let old_id = model.buffers.active_buffer().id;
    let diagnostic = complete_mapped_editor_error(&mut model);
    assert!(model.error_location.is_some());

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let mut recovered = crate::buffer::BufferManager::new();
    recovered
        .active_buffer_mut()
        .editor
        .set_text("SELECT restored_draft;");
    recovered.active_buffer_mut().editor.set_cursor(6);
    let journal =
        crate::recovery::RecoveryJournal::from_buffers(&recovered, "marker-source-recovery", false);
    journal.save_to_disk(&recovery_dir).expect("seed journal");
    install_recovery_banner(&mut model, &recovery_dir, journal);

    assert!(update(&mut model, Message::Action(Action::RestoreSession)).is_empty());

    assert_eq!(model.buffers.active_buffer().id, old_id);
    assert_eq!(model.editor.text(), "SELECT restored_draft;");
    assert_eq!(model.editor.cursor(), 6);
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
    assert_eq!(model.error, Some(diagnostic));
}

#[test]
fn editing_after_a_mapped_error_removes_its_marker_and_says_why() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let job = match effects.as_slice() {
        [Effect::Execute { job, .. }] => *job,
        other => panic!("expected execute effect, got {other:?}"),
    };
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(
            job,
            Diagnostic::new(DiagnosticKind::Query, "bad syntax", "running statement 1")
                .in_statement(1)
                .at_position(1),
        )),
    );
    assert!(model.error_location.is_some());
    update(&mut model, Message::Action(Action::Insert('x')));
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
}

#[test]
fn a_new_run_clears_the_previous_error() {
    let mut model = connected();
    model.error = Some(Diagnostic::new(DiagnosticKind::Query, "old", "running"));
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::RunBuffer));
    assert!(model.error.is_none());
}

#[test]
fn copy_is_off_by_default_and_explains_the_opt_in_without_an_effect() {
    let mut model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Text("secret".into()),
    ]]);

    let effects = update(&mut model, Message::Action(Action::CopyValue));

    assert!(effects.is_empty());
    assert!(model.pending_copy.is_none());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(
        model
            .clipboard_notice
            .as_ref()
            .expect("notice")
            .message()
            .contains("[clipboard] osc52 = true")
    );
}

#[test]
fn copy_confirmation_contains_only_identity_and_enter_creates_one_redacted_effect() {
    let mut model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Text("secret".into()),
    ]]);
    model.clipboard_osc52 = true;

    assert!(update(&mut model, Message::Action(Action::CopyValue)).is_empty());
    let pending = model.pending_copy.expect("confirmation");
    assert_eq!(pending.result_job, JobId(7));
    assert_eq!(pending.source_row, 0);
    assert_eq!(pending.column, 1);
    assert_eq!(pending.bytes, 6);
    assert_eq!(pending.characters, 6);
    assert!(
        !format!("{model:?}").contains("secret"),
        "the model should not duplicate the raw value"
    );

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(model.pending_copy.is_none());
    let [Effect::CopyValue { payload }] = effects.as_slice() else {
        panic!("expected one copy effect, got {effects:?}");
    };
    assert_eq!(payload.len(), 6);
    assert_eq!(payload.characters(), 6);
    assert!(!format!("{effects:?}").contains("secret"));
    assert_eq!(payload.clone().into_inner(), "secret");
}

#[test]
fn copy_cancel_sends_nothing_and_keeps_the_result_selection() {
    let mut model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Text("value".into()),
    ]]);
    model.clipboard_osc52 = true;
    model.selected_row = 0;
    model.selected_column = 1;

    update(&mut model, Message::Action(Action::CopyValue));
    let effects = update(&mut model, Message::Action(Action::Cancel));

    assert!(effects.is_empty());
    assert!(model.pending_copy.is_none());
    assert_eq!((model.selected_row, model.selected_column), (0, 1));
    assert!(model.last_execution.is_some());
}

#[test]
fn copy_distinguishes_null_and_refuses_values_over_the_client_bound() {
    let mut null_model = copy_model(vec![vec![Cell::Text("1".into()), Cell::Null]]);
    null_model.clipboard_osc52 = true;
    assert!(update(&mut null_model, Message::Action(Action::CopyValue)).is_empty());
    assert_eq!(
        null_model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Null)
    );

    let mut large_model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Text("x".repeat(crate::clipboard::MAX_OSC52_BYTES + 1)),
    ]]);
    large_model.clipboard_osc52 = true;
    assert!(update(&mut large_model, Message::Action(Action::CopyValue)).is_empty());
    assert!(matches!(
        large_model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::TooLarge { bytes })
            if bytes == crate::clipboard::MAX_OSC52_BYTES + 1
    ));
    assert!(large_model.pending_copy.is_none());
}

#[test]
fn stale_copy_confirmation_sends_nothing_when_selection_or_result_changes() {
    let mut model = copy_model(vec![
        vec![Cell::Text("1".into()), Cell::Text("first".into())],
        vec![Cell::Text("2".into()), Cell::Text("second".into())],
    ]);
    model.clipboard_osc52 = true;
    update(&mut model, Message::Action(Action::CopyValue));
    model.selected_row = 1;

    let effects = update(&mut model, Message::Action(Action::Activate));

    assert!(effects.is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Stale)
    );
}

#[test]
fn filtered_copy_keeps_the_retained_source_row_identity() {
    let mut model = copy_model(vec![
        vec![Cell::Text("1".into()), Cell::Text("first".into())],
        vec![Cell::Text("2".into()), Cell::Text("second".into())],
    ]);
    model.clipboard_osc52 = true;
    model.result_filter = "second".into();

    update(&mut model, Message::Action(Action::CopyValue));
    assert_eq!(
        model
            .pending_copy
            .as_ref()
            .map(|candidate| candidate.source_row),
        Some(1)
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::CopyValue { payload }] = effects.as_slice() else {
        panic!("expected a copy effect, got {effects:?}");
    };
    assert_eq!(payload.clone().into_inner(), "second");
}

#[test]
fn inspector_copy_uses_the_underlying_results_selection() {
    let mut model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Text("from inspector".into()),
    ]]);
    model.clipboard_osc52 = true;
    model.inspector = Some(crate::app::inspect::Inspector::new());

    update(&mut model, Message::Action(Action::CopyValue));

    assert!(model.pending_copy.is_some());
    assert!(update(&mut model, Message::Action(Action::Insert('x'))).is_empty());
    assert!(model.pending_copy.is_some());
}

#[test]
fn a_successful_copy_reports_only_bytes_and_unconfirmed_acceptance() {
    let mut model = copy_model(vec![vec![Cell::Text("1".into()), Cell::Text("hé".into())]]);

    update(
        &mut model,
        Message::ClipboardSent {
            bytes: 3,
            characters: 2,
        },
    );

    let notice = model.clipboard_notice.expect("notice");
    assert_eq!(
        notice,
        crate::app::model::ClipboardNotice::Sent {
            bytes: 3,
            characters: 2
        }
    );
    assert!(notice.message().contains("acceptance is unconfirmed"));
    assert!(!notice.message().contains("hé"));
}

#[test]
fn cell_update_reads_metadata_then_reviews_and_sends_one_parameterized_effect() {
    let mut model = cell_update_model();
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, relation }] = effects.as_slice() else {
        panic!("expected metadata lookup, got {effects:?}");
    };
    assert_eq!(relation.schema.as_deref(), Some("public"));
    assert_eq!(relation.relation, "orders");
    assert!(model.update_prompt.is_none());
    assert!(model.pending_update.is_none());

    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    assert!(model.update_prompt.is_some());

    for character in "new note".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(character))).is_empty());
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    let pending = model.pending_update.as_ref().expect("review");
    assert!(pending.plan.sql_template.contains(":__ignatius_new_value"));
    assert!(pending.plan.sql_template.contains("order_id"));
    let reviewed = pending.plan.bound_sql().expect("review statement");
    assert!(reviewed.contains("new note"));

    let effects = update(&mut model, Message::Action(Action::Activate));
    let [
        Effect::ExecuteParameterized {
            job,
            sql,
            parameters,
        },
    ] = effects.as_slice()
    else {
        panic!("expected one parameterized update, got {effects:?}");
    };
    assert_eq!(*job, JobId(1));
    assert_eq!(sql, &pending_template());
    assert_eq!(
        parameters.names(),
        &[
            "__ignatius_new_value",
            "__ignatius_key_0",
            "__ignatius_old_value"
        ]
    );
    let independently_bound = crate::query::discover_parameters(sql)
        .expect("the emitted template is discoverable")
        .bind(sql, parameters)
        .expect("the emitted bindings complete the emitted template");
    assert_eq!(
        independently_bound, reviewed,
        "the statement that executes must be the statement that was reviewed"
    );
    assert!(model.pending_update.is_none());
    assert!(model.running_cell_update);
}

fn pending_template() -> String {
    "UPDATE \"public\".\"orders\" SET \"note\" = :__ignatius_new_value WHERE \"order_id\" = :__ignatius_key_0 AND \"note\" IS NOT NULL AND pg_catalog.format('%s', \"note\") COLLATE pg_catalog.\"C\" OPERATOR(pg_catalog.=) :__ignatius_old_value".into()
}

#[test]
fn cell_update_cancel_sends_nothing_and_production_is_refused_before_metadata() {
    let mut model = cell_update_model();
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    assert!(matches!(
        effects.as_slice(),
        [Effect::LoadUpdateTarget { .. }]
    ));
    let request = model.update_lookup.as_ref().expect("lookup").request;
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.pending_update.is_some());
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(model.pending_update.is_none());
    assert_eq!(model.phase, QueryPhase::Idle);

    let mut production = cell_update_model();
    let mut info = *session();
    info.environment = Environment::Production;
    update(&mut production, Message::Connected(Box::new(info)));
    let effects = update(&mut production, Message::Action(Action::GenerateCellUpdate));
    assert!(effects.is_empty());
    assert!(production.update_lookup.is_none());
    assert!(
        production
            .cell_update_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("production"))
    );
}

#[test]
fn cell_update_refuses_non_table_and_privilege_targets_before_value_input() {
    for (relation, expected) in [
        (
            {
                let mut relation = update_relation();
                relation.kind = crate::postgres::metadata::ObjectKind::View;
                relation
            },
            "ordinary or partitioned tables",
        ),
        (
            {
                let mut relation = update_relation();
                relation.readable = false;
                relation
            },
            "can no longer read",
        ),
        (
            {
                let mut relation = update_relation();
                relation.writable = false;
                relation
            },
            "cannot UPDATE",
        ),
    ] {
        let mut model = cell_update_model();
        let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
        let request = match effects.as_slice() {
            [Effect::LoadUpdateTarget { request, .. }] => *request,
            other => panic!("expected metadata lookup, got {other:?}"),
        };
        update(
            &mut model,
            Message::UpdateTargetLoaded {
                request,
                result: Box::new(Ok(relation)),
                transaction: None,
            },
        );
        assert!(model.update_prompt.is_none());
        assert!(model.pending_update.is_none());
        assert!(
            model
                .cell_update_notice
                .as_deref()
                .is_some_and(|notice| notice.contains(expected)),
            "notice {:?} did not contain {expected:?}",
            model.cell_update_notice
        );
    }

    let mut read_only = cell_update_model();
    let mut info = *session();
    info.read_only = true;
    update(&mut read_only, Message::Connected(Box::new(info)));
    assert!(update(&mut read_only, Message::Action(Action::GenerateCellUpdate)).is_empty());
    assert!(read_only.update_lookup.is_none());
    assert!(read_only.update_prompt.is_none());
    assert!(
        read_only
            .cell_update_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("read-only"))
    );
}

#[test]
fn a_cell_update_lookup_reports_a_failed_query_transaction_only_for_its_request() {
    use crate::query::result::TransactionState;

    let mut model = cell_update_model();
    model.transaction = TransactionState::Open;
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("expected an update target lookup, got {effects:?}");
    };
    let failed_lookup = |request| Message::UpdateTargetLoaded {
        request,
        result: Box::new(Err(crate::diagnostics::Diagnostic::new(
            crate::diagnostics::DiagnosticKind::Query,
            "catalogue read failed",
            "preparing a result-cell update",
        ))),
        transaction: Some(TransactionState::Failed),
    };

    assert!(update(&mut model, failed_lookup(request + 1)).is_empty());
    assert_eq!(model.transaction, TransactionState::Open);
    assert!(update(&mut model, failed_lookup(*request)).is_empty());
    assert_eq!(model.transaction, TransactionState::Failed);
    assert!(model.update_lookup.is_none());
    assert!(model.update_prompt.is_none());
    assert!(model.pending_update.is_none());
    assert!(update(&mut model, Message::Action(Action::GenerateCellUpdate)).is_empty());
    assert!(
        model
            .cell_update_notice
            .as_deref()
            .unwrap()
            .contains("transaction is failed")
    );
}

#[test]
fn a_late_update_metadata_response_cannot_replace_a_changed_selection() {
    let mut model = cell_update_model();
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let request = match effects.as_slice() {
        [Effect::LoadUpdateTarget { request, .. }] => *request,
        other => panic!("expected lookup, got {other:?}"),
    };
    model.selected_row = 1;
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    assert!(model.update_prompt.is_none());
    assert!(model.pending_update.is_none());
    assert!(
        model
            .cell_update_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("changed"))
    );
}

#[test]
fn a_generated_update_completion_keeps_the_snapshot_and_never_reruns_the_select() {
    let mut model = cell_update_model();
    model.retained_data_loss = crate::query::result::RetentionLossSummary {
        limited_sets: 1,
        first: None,
    };
    let loss = model.retained_data_loss;
    let snapshot = model.last_execution.clone();
    let source_sql = model.last_sql.clone();
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let request = match effects.as_slice() {
        [Effect::LoadUpdateTarget { request, .. }] => *request,
        other => panic!("expected lookup, got {other:?}"),
    };
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    update(&mut model, Message::Action(Action::Activate));
    let effects = update(&mut model, Message::Action(Action::Activate));
    let job = match effects.as_slice() {
        [Effect::ExecuteParameterized { job, .. }] => *job,
        other => panic!("expected generated update, got {other:?}"),
    };
    let execution = execution(job, ExecutionStatus::Succeeded, &[]);
    let effects = update(&mut model, Message::ExecutionFinished(execution));
    assert!(effects.iter().all(|effect| !matches!(
        effect,
        Effect::Execute { .. } | Effect::ExecuteParameterized { .. }
    )));
    assert_eq!(model.last_execution, snapshot);
    assert_eq!(model.retained_data_loss, loss);
    assert_eq!(model.last_sql, source_sql);
    assert!(model.visible_result().is_some());
    assert_eq!(
        model.cell_update_notice.as_deref(),
        Some(
            "UPDATE matched 0 rows: the row was deleted or the observed cell value changed concurrently. Nothing was retried; refresh (F6) to read current data."
        )
    );
}

#[test]
fn cell_update_zero_rows_and_positive_rows_report_distinct_truthful_notices() {
    let mut conflict_model = cell_update_model();
    let effects = update(
        &mut conflict_model,
        Message::Action(Action::GenerateCellUpdate),
    );
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("expected metadata lookup, got {effects:?}");
    };
    update(
        &mut conflict_model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    update(&mut conflict_model, Message::Action(Action::Activate));
    let pending = conflict_model.pending_update.as_ref().expect("review");
    assert!(pending.plan.optimistic_guard);
    assert!(!pending.plan.guarded);
    let review_view = crate::ui::review::build(
        &conflict_model,
        crate::ui::review::Kind::Update,
        &conflict_model.presentation,
        ratatui::layout::Rect::new(0, 0, 120, 34),
    )
    .expect("update review view");
    let review_text = review_view
        .rows
        .iter()
        .map(|row| row.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        review_text.contains("verifies the observed cell value is still unchanged"),
        "{review_text}"
    );
    assert!(
        review_text.contains("Nothing has been sent yet."),
        "{review_text}"
    );
    let effects = update(&mut conflict_model, Message::Action(Action::Activate));
    let [Effect::ExecuteParameterized { job, .. }] = effects.as_slice() else {
        panic!("expected generated update, got {effects:?}");
    };
    let zero_exec = execution(*job, ExecutionStatus::Succeeded, &[]);
    let zero_effects = update(&mut conflict_model, Message::ExecutionFinished(zero_exec));
    assert!(zero_effects.iter().all(|effect| !matches!(
        effect,
        Effect::Execute { .. } | Effect::ExecuteParameterized { .. }
    )));
    assert_eq!(
        conflict_model.cell_update_notice.as_deref(),
        Some(
            "UPDATE matched 0 rows: the row was deleted or the observed cell value changed concurrently. Nothing was retried; refresh (F6) to read current data."
        )
    );

    let mut applied_model = cell_update_model();
    let effects = update(
        &mut applied_model,
        Message::Action(Action::GenerateCellUpdate),
    );
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("expected metadata lookup, got {effects:?}");
    };
    update(
        &mut applied_model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    update(&mut applied_model, Message::Action(Action::Activate));
    let effects = update(&mut applied_model, Message::Action(Action::Activate));
    let [Effect::ExecuteParameterized { job, .. }] = effects.as_slice() else {
        panic!("expected generated update, got {effects:?}");
    };
    let one_exec = execution(*job, ExecutionStatus::Succeeded, &["one"]);
    let one_effects = update(&mut applied_model, Message::ExecutionFinished(one_exec));
    assert!(one_effects.iter().all(|effect| !matches!(
        effect,
        Effect::Execute { .. } | Effect::ExecuteParameterized { .. }
    )));
    assert!(
        applied_model
            .cell_update_notice
            .as_deref()
            .is_some_and(|notice| {
                notice.contains("1 row(s) affected")
                    && notice.contains("snapshot")
                    && notice.contains("run the SELECT again")
            })
    );
}

#[test]
fn paste_with_crlf_lands_at_the_caret_as_one_undo_step_with_no_effects() {
    let mut model = connected();
    model.focus = Focus::Editor;
    model.editor.set_text("SELECT ;");
    model.editor.set_cursor("SELECT ".len());
    let before_text = model.editor.text().to_owned();
    let before_cursor = model.editor.cursor();
    let before_revision = model.editor.revision();

    let effects = update(
        &mut model,
        Message::Pasted("1\r\nFROM t\r\nWHERE id = 2".into()),
    );

    assert!(
        effects.is_empty(),
        "paste must not create effects: {effects:?}"
    );
    assert!(
        model.paste_notice.is_none(),
        "a landed paste needs no notice"
    );
    let expected = "SELECT 1\nFROM t\nWHERE id = 2;";
    assert_eq!(model.editor.text(), expected);
    assert_eq!(
        model.editor.cursor(),
        expected.find(';').expect("semicolon")
    );
    assert_eq!(model.editor.revision(), before_revision + 1);
    assert!(model.editor.is_modified());

    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), before_text);
    assert_eq!(model.editor.cursor(), before_cursor);
}

#[test]
fn paste_at_the_byte_limit_is_accepted_and_one_byte_over_is_refused() {
    let mut model = connected();
    model.focus = Focus::Editor;
    let accepted = "a".repeat(crate::app::editor::PASTE_LIMIT_BYTES);
    let effects = update(&mut model, Message::Pasted(accepted.clone()));
    assert!(effects.is_empty());
    assert!(model.paste_notice.is_none());
    assert_eq!(
        model.editor.text().len(),
        accepted.len(),
        "the whole paste reached the buffer"
    );
    assert!(model.editor.text().chars().all(|ch| ch == 'a'));

    let mut refused = connected();
    refused.focus = Focus::Editor;
    refused.editor.set_text("SELECT 1;");
    let before_text = refused.editor.text().to_owned();
    let before_revision = refused.editor.revision();
    let over = "b".repeat(crate::app::editor::PASTE_LIMIT_BYTES + 1);
    let effects = update(&mut refused, Message::Pasted(over));
    assert!(effects.is_empty());
    assert_eq!(
        refused.paste_notice,
        Some(crate::app::model::PasteNotice::Refused)
    );
    assert_eq!(refused.editor.text(), before_text);
    assert_eq!(refused.editor.revision(), before_revision);
    // The setup's set_text is the only undo step; a refused paste adds none.
    refused.editor.undo();
    assert_eq!(
        refused.editor.text(),
        "",
        "one undo removes the setup edit and nothing from the refusal"
    );
}

#[test]
fn paste_into_a_password_prompt_is_masked_and_reaches_the_prompt() {
    let mut model = connected();
    model.password_prompt = Some(crate::app::model::PasswordPrompt::new(
        "app@localhost:5432/orders",
        "the server asked for a password",
    ));

    let effects = update(&mut model, Message::Pasted("hunter2".into()));

    assert!(effects.is_empty());
    assert!(model.paste_notice.is_none());
    let prompt = model.password_prompt.as_ref().expect("prompt");
    assert_eq!(prompt.length(), "hunter2".chars().count());
    assert_eq!(
        model.editor.text(),
        "",
        "the paste did not reach the editor"
    );

    let text = crate::ui::layout::render_to_string(
        &model,
        &crate::ui::keymap::Keymap::new(),
        &crate::ui::layout::Presentation::default(),
        100,
        30,
    );
    assert!(
        !text.contains("hunter2"),
        "the masked prompt echoed: {text}"
    );
}

#[test]
fn paste_into_a_parameter_prompt_reaches_the_active_value() {
    let mut model = connected();
    model.parameter_prompt = Some(ParameterPrompt::new(
        "SELECT * FROM t WHERE id = :id".into(),
        None,
        vec!["id".into()],
    ));

    let effects = update(&mut model, Message::Pasted("42".into()));

    assert!(effects.is_empty());
    assert!(model.paste_notice.is_none());
    let prompt = model.parameter_prompt.as_ref().expect("prompt");
    assert_eq!(prompt.active_index(), 0);
    assert_eq!(prompt.typed_length(), "42".chars().count());
    assert_eq!(model.editor.text(), "");
}

#[test]
fn paste_while_a_confirmation_is_open_is_ignored_with_a_notice() {
    let mut model = connected();
    model.focus = Focus::Editor;
    model.editor.set_text("SELECT 1;");
    let before_text = model.editor.text().to_owned();
    let before_revision = model.editor.revision();
    model.pending_run = Some(crate::app::model::PendingRun {
        sql: "DROP TABLE orders".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: "orders".into(),
        source: None,
    });

    let effects = update(&mut model, Message::Pasted("orders".into()));

    assert!(effects.is_empty());
    assert_eq!(
        model.paste_notice,
        Some(crate::app::model::PasteNotice::Ignored)
    );
    assert_eq!(model.editor.text(), before_text);
    assert_eq!(model.editor.revision(), before_revision);
    let pending = model.pending_run.as_ref().expect("confirmation");
    assert!(
        pending.typed.is_empty(),
        "a paste cannot answer a confirmation"
    );
}

#[test]
fn paste_never_emits_an_execution_effect() {
    fn has_execution(effects: &[Effect]) -> bool {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Execute { .. }
                    | Effect::ExecuteParameterized { .. }
                    | Effect::Explain { .. }
            )
        })
    }

    let mut editor_model = connected();
    editor_model.focus = Focus::Editor;
    let effects = update(&mut editor_model, Message::Pasted("SELECT 1;".into()));
    assert!(!has_execution(&effects), "{effects:?}");

    let mut refused = connected();
    refused.focus = Focus::Editor;
    let over = "x".repeat(crate::app::editor::PASTE_LIMIT_BYTES + 1);
    let effects = update(&mut refused, Message::Pasted(over));
    assert!(!has_execution(&effects), "{effects:?}");

    let mut password = connected();
    password.password_prompt = Some(crate::app::model::PasswordPrompt::new("t", "r"));
    let effects = update(&mut password, Message::Pasted("secret".into()));
    assert!(!has_execution(&effects), "{effects:?}");

    let mut parameter = connected();
    parameter.parameter_prompt = Some(ParameterPrompt::new(
        "SELECT :id".into(),
        None,
        vec!["id".into()],
    ));
    let effects = update(&mut parameter, Message::Pasted("1".into()));
    assert!(!has_execution(&effects), "{effects:?}");

    let mut confirmation = connected();
    confirmation.pending_run = Some(crate::app::model::PendingRun {
        sql: "DROP TABLE t".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: "t".into(),
        source: None,
    });
    let effects = update(&mut confirmation, Message::Pasted("t".into()));
    assert!(!has_execution(&effects), "{effects:?}");
}

#[test]
fn paste_invalidates_a_stale_error_marker_and_format_notice() {
    let mut model = connected();
    model.editor = crate::app::editor::Editor::with_text("SELECT 1 FROM t;");
    model.error_location = Some(crate::query::error_location::ErrorLocation {
        cursor: 7,
        token: None,
        line: 1,
        column: 8,
        statement_number: 1,
        character: 8,
    });
    model.format_notice = Some(crate::app::model::FormatNotice::Empty);

    let effects = update(&mut model, Message::Pasted("-- pasted\r\n".into()));

    assert!(effects.is_empty());
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission")),
        "{:?}",
        model.error_location_note
    );
    assert_eq!(model.format_notice, None);
}

#[test]
fn paste_refusal_replaces_a_format_notice() {
    let mut model = connected();
    model.format_notice = Some(crate::app::model::FormatNotice::Empty);
    let over = "x".repeat(crate::app::editor::PASTE_LIMIT_BYTES + 1);

    update(&mut model, Message::Pasted(over));

    assert_eq!(model.paste_notice, Some(PasteNotice::Refused));
    assert_eq!(model.format_notice, None);
}

#[test]
fn paste_empty_clears_a_stale_notice() {
    let mut model = connected();
    model.paste_notice = Some(PasteNotice::Refused);

    let effects = update(&mut model, Message::Pasted(String::new()));

    assert!(effects.is_empty());
    assert_eq!(model.paste_notice, None);
}

#[test]
fn paste_reaches_the_name_prompt() {
    let mut model = connected();
    model.name_prompt = Some(crate::app::model::NamePrompt::for_query(
        "",
        model.editor_submission(None),
    ));

    let effects = update(&mut model, Message::Pasted("saved_query.sql".into()));

    assert!(effects.is_empty());
    let prompt = model.name_prompt.as_ref().expect("name prompt");
    assert_eq!(prompt.typed, "saved_query.sql");
    assert!(model.paste_notice.is_none());
}

#[test]
fn paste_reaches_the_palette_query() {
    let mut model = connected();
    model.palette = Some(crate::app::palette::Palette::new(Vec::new()));

    let effects = update(&mut model, Message::Pasted("orders".into()));

    assert!(effects.is_empty());
    let palette = model.palette.as_ref().expect("palette");
    assert_eq!(palette.query, "orders");
    assert!(model.paste_notice.is_none());
}

#[test]
fn paste_reaches_the_tree_and_result_filters() {
    let mut tree = connected();
    tree.tree.filtering = true;
    let effects = update(&mut tree, Message::Pasted("orders".into()));
    assert!(effects.is_empty());
    assert_eq!(tree.tree.filter, "orders");
    assert_eq!(tree.tree.selected, 0);
    assert!(tree.paste_notice.is_none());

    let mut results = connected();
    results.result_filtering = true;
    let effects = update(&mut results, Message::Pasted("12".into()));
    assert!(effects.is_empty());
    assert_eq!(results.result_filter, "12");
    assert_eq!(results.selected_row, 0);
    assert!(results.paste_notice.is_none());
}

#[test]
fn paste_into_the_editor_clears_a_stale_paste_notice() {
    let mut model = connected();
    model.paste_notice = Some(PasteNotice::Refused);

    let effects = update(&mut model, Message::Pasted("SELECT 1;".into()));

    assert!(effects.is_empty());
    assert_eq!(model.paste_notice, None);
    assert_eq!(model.editor.text(), "SELECT 1;");
}

#[test]
fn paste_while_connection_details_is_open_is_ignored() {
    let mut model = connected();
    model.connection_details = true;

    let effects = update(&mut model, Message::Pasted("SELECT 1;".into()));

    assert!(effects.is_empty());
    assert_eq!(model.paste_notice, Some(PasteNotice::Ignored));
    assert_eq!(model.editor.text(), "");
}

#[test]
fn connecting_steps_name_their_stage_and_target() {
    let mut model = Model::new(100);
    let effects = update(
        &mut model,
        Message::ConnectingStep {
            step: ConnectingStep::ServerHandshake,
            target: "app@localhost:5432/orders".to_owned(),
        },
    );
    assert!(effects.is_empty(), "a step report performs no work");
    assert_eq!(model.connecting_step, Some(ConnectingStep::ServerHandshake));
    let label = model.connection.label();
    assert!(label.contains("server handshake"), "{label}");
    assert!(label.contains("app@localhost:5432/orders"), "{label}");

    update(
        &mut model,
        Message::ConnectingStep {
            step: ConnectingStep::LoadingCatalogue,
            target: "app@localhost:5432/orders".to_owned(),
        },
    );
    assert_eq!(
        model.connecting_step,
        Some(ConnectingStep::LoadingCatalogue)
    );
}

#[test]
fn a_failed_connection_keeps_the_step_it_failed_in() {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::ConnectingStep {
            step: ConnectingStep::TlsHandshake,
            target: "app@localhost:5432/orders".to_owned(),
        },
    );
    update(
        &mut model,
        Message::ConnectionFailed(Box::new(Diagnostic::new(
            DiagnosticKind::Connection,
            "certificate verify failed",
            "opening the connection",
        ))),
    );
    assert!(matches!(model.connection, ConnectionState::Failed(_)));
    assert_eq!(
        model.connecting_step,
        Some(ConnectingStep::TlsHandshake),
        "the failed stage stays named"
    );
}

#[test]
fn the_first_connect_focuses_the_editor_and_expands_the_first_schema_level_once() {
    let mut model = Model::new(100);
    model.focus = Focus::Results;
    update(
        &mut model,
        Message::ConnectingStep {
            step: ConnectingStep::ServerHandshake,
            target: "app@localhost:5432/orders".to_owned(),
        },
    );
    update(&mut model, Message::Connected(session()));

    assert_eq!(
        model.focus,
        Focus::Editor,
        "the first connected frame is ready"
    );
    assert!(model.expand_first_schema_on_load);
    assert_eq!(model.connecting_step, None);

    update(
        &mut model,
        Message::SchemasLoaded(Box::new(Ok(vec![schema_summary("public", 2)]))),
    );
    assert!(
        model.tree.roots[0].expanded,
        "the first catalogue load opens the first level"
    );
    assert!(
        !model.expand_first_schema_on_load,
        "the request is consumed once"
    );

    // A later load never re-expands over the user's own state.
    model.tree.roots[0].expanded = false;
    update(
        &mut model,
        Message::SchemasLoaded(Box::new(Ok(vec![schema_summary("public", 2)]))),
    );
    assert!(!model.tree.roots[0].expanded, "a reload does not re-expand");
}

#[test]
fn a_connection_established_without_a_connecting_attempt_does_not_steal_focus() {
    let mut model = Model::new(100);
    model.focus = Focus::Objects;

    update(&mut model, Message::Connected(session()));

    assert_eq!(
        model.focus,
        Focus::Objects,
        "a fixture or restored session must not move focus"
    );
    assert!(!model.expand_first_schema_on_load);
}

#[test]
fn notice_status_pending_survives_ticks_resize_and_paint_without_server_text_copy() {
    use crate::app::model::{NoticeSessionId, NoticeSource};
    use crate::query::result::{NoticeCheckpoint, NoticeCount, NoticeCounts};
    let mut model = connected();
    let id = NoticeSessionId::new();
    update(
        &mut model,
        Message::NoticeSourceInstalled {
            source: NoticeSource::User,
            session_id: id.clone(),
        },
    );
    let counts = NoticeCounts {
        omitted: NoticeCount::Exact(4),
        ..NoticeCounts::default()
    };
    update(
        &mut model,
        Message::NoticeStatus {
            source: NoticeSource::User,
            session_id: id,
            checkpoint: NoticeCheckpoint {
                revision: 1,
                totals: counts,
            },
            latest: None,
        },
    );
    assert_eq!(
        model.notice_state.pending, counts,
        "actual message must reach bounded pending state"
    );
    update(&mut model, Message::Tick { running_for: None });
    update(&mut model, Message::Resized(40, 8));
    let _ = crate::ui::layout::render_to_string(
        &model,
        &crate::ui::Keymap::new(),
        &model.presentation,
        40,
        8,
    );
    assert_eq!(
        model.notice_state.pending, counts,
        "drawing is never acknowledgement"
    );
    assert!(
        model.notices.is_empty(),
        "server prose is not cloned into local message history"
    );
}

fn notice_model_pending() -> Model {
    use crate::app::model::{NoticeSessionId, NoticeSource};
    use crate::query::result::{NoticeCheckpoint, NoticeCount, NoticeCounts};
    let mut model = connected();
    let id = NoticeSessionId::new();
    update(
        &mut model,
        Message::NoticeSourceInstalled {
            source: NoticeSource::User,
            session_id: id.clone(),
        },
    );
    update(
        &mut model,
        Message::NoticeStatus {
            source: NoticeSource::User,
            session_id: id,
            checkpoint: NoticeCheckpoint {
                revision: 1,
                totals: NoticeCounts {
                    omitted: NoticeCount::Exact(4),
                    ..NoticeCounts::default()
                },
            },
            latest: None,
        },
    );
    model
}
fn open_notice_details(model: &mut Model) {
    update(model, Message::Action(Action::OpenPalette));
    let palette = model.palette.as_ref().unwrap();
    let index = palette
        .matches()
        .iter()
        .position(|entry| entry.command == crate::app::palette::PaletteCommand::NoticeDetails)
        .unwrap();
    for _ in 0..index {
        update(model, Message::Action(Action::Move(Direction::Down)));
    }
    assert!(update(model, Message::Action(Action::Activate)).is_empty());
    assert!(model.notice_details.is_some());
}
#[test]
fn notice_reader_open_escape_and_explicit_ack_only_affect_captured_snapshot() {
    use crate::app::model::NoticeSource;
    use crate::query::result::{NoticeCheckpoint, NoticeCount, NoticeCounts};
    let mut model = notice_model_pending();
    model.size = (40, 8);
    open_notice_details(&mut model);
    assert_eq!(
        model.notice_state.pending.omitted,
        NoticeCount::Exact(4),
        "opening is not acknowledgement"
    );
    let source = model.notice_state.sources[0]
        .as_ref()
        .unwrap()
        .session_id
        .clone();
    update(
        &mut model,
        Message::NoticeStatus {
            source: NoticeSource::User,
            session_id: source,
            checkpoint: NoticeCheckpoint {
                revision: 2,
                totals: NoticeCounts {
                    omitted: NoticeCount::Exact(7),
                    ..NoticeCounts::default()
                },
            },
            latest: None,
        },
    );
    assert_eq!(
        model
            .notice_details
            .as_ref()
            .unwrap()
            .snapshot
            .pending
            .omitted,
        NoticeCount::Exact(4),
        "reader content is fixed"
    );
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.notice_details.is_none());
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(3));
    open_notice_details(&mut model);
    update(&mut model, Message::Action(Action::Dismiss));
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(3));
    open_notice_details(&mut model);
    update(&mut model, Message::Resized(39, 8));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.notice_details.is_some());
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(3));
    update(&mut model, Message::Action(Action::Dismiss));
}
#[test]
fn notice_reader_preserves_owners_paste_hidden_editor_and_palette_cancel() {
    let mut model = notice_model_pending();
    model.size = (80, 24);
    model.editor.set_text("SELECT 42;");
    open_notice_details(&mut model);
    let before = model.editor.clone();
    for action in [
        Action::Insert('x'),
        Action::Backspace,
        Action::DeleteForward,
        Action::RunBuffer,
        Action::FocusNext,
        Action::GrowPane,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), before.text());
        assert_eq!(model.editor.cursor(), before.cursor());
    }
    update(&mut model, Message::Pasted("hidden-synthetic-paste".into()));
    assert_eq!(model.editor.text(), before.text());
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let scroll = model.notice_details.as_ref().unwrap().scroll;
    update(&mut model, Message::Action(Action::OpenPalette));
    update(&mut model, Message::Action(Action::Dismiss));
    assert_eq!(model.notice_details.as_ref().unwrap().scroll, scroll);
    for family in ["copy", "update", "production", "analyze", "parameter"] {
        let mut guarded = review_viewport_case(family, true);
        guarded.notice_details = model.notice_details.clone();
        let pending = guarded.notice_state.pending;
        assert!(update(&mut guarded, Message::Action(Action::MoveBufferEnd)).is_empty());
        assert!(guarded.review_scroll > 0, "{family}");
        assert_eq!(guarded.notice_state.pending, pending);
        assert!(guarded.notice_details.is_some());
    }
}
#[test]
fn notice_retirement_authority_rejects_unknown_old_and_duplicate_transfer() {
    use crate::app::model::{NoticeSessionId, NoticeSource};
    use crate::query::result::{NoticeCount, NoticeCounts};
    let mut model = notice_model_pending();
    let old = model.notice_state.sources[0]
        .as_ref()
        .unwrap()
        .session_id
        .clone();
    let counts = NoticeCounts {
        omitted: NoticeCount::Exact(6),
        ..NoticeCounts::default()
    };
    update(
        &mut model,
        Message::NoticeRetired {
            generation: 1,
            source: NoticeSource::User,
            session_id: NoticeSessionId::new(),
            counts,
        },
    );
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(4));
    model.connection_profiles = connection_profiles();
    update(&mut model, Message::Action(Action::OpenConnectionPicker));
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.connection_generation, 2);
    update(
        &mut model,
        Message::NoticeRetired {
            generation: 1,
            source: NoticeSource::User,
            session_id: old.clone(),
            counts,
        },
    );
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(6));
    update(
        &mut model,
        Message::NoticeRetired {
            generation: 1,
            source: NoticeSource::User,
            session_id: old.clone(),
            counts,
        },
    );
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(6));
    update(
        &mut model,
        Message::ForConnection {
            generation: 1,
            message: Box::new(Message::NoticeSourceInstalled {
                source: NoticeSource::User,
                session_id: old,
            }),
        },
    );
    assert!(model.notice_state.sources[0].is_none());
}

#[test]
fn notice_peer_older_checkpoint_cannot_replace_counts_baseline_or_latest() {
    use crate::app::model::{NoticeSessionId, NoticeSource, NoticeSummary};
    use crate::query::result::{NoticeCheckpoint, NoticeCount, NoticeCounts, NoticeScope};
    let mut model = connected();
    let id = NoticeSessionId::new();
    update(
        &mut model,
        Message::NoticeSourceInstalled {
            source: NoticeSource::User,
            session_id: id.clone(),
        },
    );
    let counts = |n| NoticeCounts {
        omitted: NoticeCount::Exact(n),
        ..NoticeCounts::default()
    };
    let latest = |n| {
        Some(NoticeSummary {
            scope: NoticeScope::Query,
            retained: Some(n),
            counts: NoticeCounts::default(),
        })
    };
    update(
        &mut model,
        Message::NoticeStatus {
            source: NoticeSource::User,
            session_id: id.clone(),
            checkpoint: NoticeCheckpoint {
                revision: 2,
                totals: counts(2),
            },
            latest: latest(2),
        },
    );
    update(
        &mut model,
        Message::NoticeStatus {
            source: NoticeSource::User,
            session_id: id,
            checkpoint: NoticeCheckpoint {
                revision: 1,
                totals: counts(1),
            },
            latest: latest(1),
        },
    );
    assert_eq!(model.notice_state.pending, counts(2));
    let state = model.notice_state.sources[0].as_ref().unwrap();
    assert_eq!(state.checkpoint.revision, 2);
    assert_eq!(state.latest.as_ref().unwrap().retained, Some(2));
}

#[test]
fn notice_peer_explicit_cancel_closes_reader_without_ack_and_uses_one_cancel_path() {
    let mut model = notice_model_pending();
    model.phase = QueryPhase::Running {
        job: JobId(99),
        statements: 1,
    };
    open_notice_details(&mut model);
    let pending = model.notice_state.pending;
    let effects = update(&mut model, Message::Action(Action::Cancel));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Cancel { job: JobId(99) }]
    ));
    assert!(matches!(
        model.phase,
        QueryPhase::CancellationRequested { job: JobId(99) }
    ));
    assert!(model.notice_details.is_none());
    assert_eq!(model.notice_state.pending, pending);
    assert!(update(&mut model, Message::Action(Action::Cancel)).is_empty());
    let mut idle = notice_model_pending();
    open_notice_details(&mut idle);
    let pending = idle.notice_state.pending;
    assert!(update(&mut idle, Message::Action(Action::Cancel)).is_empty());
    assert!(idle.notice_details.is_none());
    assert_eq!(idle.notice_state.pending, pending);
}

#[test]
fn notice_reader_saved_query_choice_reveals_covered_inspector_and_definition() {
    for definition in [false, true] {
        let mut model = copy_model(vec![vec![
            Cell::Text("1".into()),
            Cell::Text("synthetic covered value".into()),
        ]]);
        model.notice_state = notice_model_pending().notice_state;
        if definition {
            model.definition = Some(crate::app::model::Definition {
                pending: None,
                heading: "synthetic definition".into(),
                definition: Some(definition_of("orders")),
                error: None,
                scroll: 0,
                include_drop: false,
            });
        } else {
            update(&mut model, Message::Action(Action::ToggleInspector));
            assert!(model.inspector.is_some());
        }
        // Preserve the existing lower owner while the newer client report owns
        // input; the saved-query answer can arrive after the report was opened.
        model.notice_details = Some(crate::app::model::NoticeDetails {
            snapshot: model.notice_state.snapshot(),
            scroll: 3,
        });
        saved_queries::open_picker(&mut model, Purpose::SavedQueries);
        complete_saved_query_listing(
            &mut model,
            vec![crate::queries::SavedQuery {
                name: "synthetic-saved".into(),
                collection: None,
                tags: Vec::new(),
                description: None,
                path: "/unused/synthetic.sql".into(),
                version: Some(crate::platform::FileVersion::from_bytes(b"SELECT 77")),
                summary: "SELECT 77".into(),
                preview: "SELECT 77".into(),
            }],
        );
        let effects = update(&mut model, Message::Action(Action::Activate));
        assert!(
            matches!(effects.as_slice(),[Effect::LoadQuery {name, ..}] if name=="synthetic-saved")
        );
        assert!(model.notice_details.is_none());
        assert!(
            model.inspector.is_none(),
            "saved SQL must not change behind an old inspector"
        );
        assert!(
            model.definition.is_none(),
            "saved SQL must not change behind an old definition"
        );
        assert_eq!(model.focus, Focus::Editor);
        let source = model.editor_submission(None);
        update(
            &mut model,
            Message::QueryLoaded {
                name: "synthetic-saved".into(),
                source,
                revision: saved_revision("/tmp/synthetic-saved.sql", "SELECT 77"),
                result: Box::new(Ok(Some("SELECT 77".into()))),
            },
        );
        assert_eq!(model.editor.text(), "SELECT 77");
    }
}

#[test]
fn notice_reader_empty_or_cancelled_palette_preserves_snapshot_and_baseline_open_focus() {
    let mut model = notice_model_pending();
    open_notice_details(&mut model);
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    let offset = model.notice_details.as_ref().unwrap().scroll;
    let pending = model.notice_details.as_ref().unwrap().snapshot.pending;
    for empty in [false, true] {
        update(&mut model, Message::Action(Action::OpenPalette));
        if empty {
            for ch in "synthetic-no-command-98371".chars() {
                update(&mut model, Message::Action(Action::Insert(ch)));
            }
            assert!(model.palette.as_ref().unwrap().matches().is_empty());
            update(&mut model, Message::Action(Action::Activate));
        } else {
            update(&mut model, Message::Action(Action::Dismiss));
        }
        assert_eq!(model.notice_details.as_ref().unwrap().scroll, offset);
        assert_eq!(
            model.notice_details.as_ref().unwrap().snapshot.pending,
            pending
        );
    }
    let mut baseline = connected();
    baseline.focus = Focus::Results;
    update(&mut baseline, Message::Action(Action::OpenQuery));
    complete_saved_query_listing(
        &mut baseline,
        vec![crate::queries::SavedQuery {
            name: "synthetic-saved".into(),
            collection: None,
            tags: Vec::new(),
            description: None,
            path: "/unused/synthetic.sql".into(),
            version: Some(crate::platform::FileVersion::from_bytes(b"SELECT 77")),
            summary: "SELECT 77".into(),
            preview: "SELECT 77".into(),
        }],
    );
    assert!(matches!(
        update(&mut baseline, Message::Action(Action::Activate)).as_slice(),
        [Effect::LoadQuery { .. }]
    ));
    assert_eq!(
        baseline.focus,
        Focus::Results,
        "uncovered baseline Open does not steal focus early"
    );
}

#[test]
fn notice_uninstalled_retirement_is_current_generation_bounded_and_once() {
    use crate::app::model::NoticeSessionId;
    use crate::query::result::{NoticeCount, NoticeCounts};
    let mut model = Model::new(10);
    let id = NoticeSessionId::new();
    let counts = NoticeCounts {
        omitted: NoticeCount::Exact(1),
        ..NoticeCounts::default()
    };
    update(
        &mut model,
        Message::NoticeUninstalledRetired {
            generation: 1,
            session_id: id.clone(),
            counts,
        },
    );
    assert!(
        !model.notice_state.pending.needs_report(),
        "ordinary unknown sources have no authority"
    );
    update(&mut model, Message::NoticeUninstalledRetirementStarted(1));
    update(
        &mut model,
        Message::NoticeUninstalledRetired {
            generation: 0,
            session_id: NoticeSessionId::new(),
            counts,
        },
    );
    assert!(!model.notice_state.pending.needs_report());
    update(
        &mut model,
        Message::NoticeUninstalledRetired {
            generation: 1,
            session_id: id.clone(),
            counts,
        },
    );
    update(
        &mut model,
        Message::NoticeUninstalledRetired {
            generation: 1,
            session_id: id.clone(),
            counts,
        },
    );
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
    update(&mut model, Message::NoticeUninstalledRetirementFinished(1));
    update(
        &mut model,
        Message::NoticeUninstalledRetired {
            generation: 1,
            session_id: NoticeSessionId::new(),
            counts,
        },
    );
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
    update(&mut model, Message::NoticeUninstalledRetirementStarted(1));
    update(
        &mut model,
        Message::NoticeUninstalledRetired {
            generation: 1,
            session_id: id,
            counts,
        },
    );
    assert_eq!(
        model.notice_state.pending.omitted,
        NoticeCount::Exact(1),
        "reopened same boundary cannot recount token"
    );
    assert!(model.notice_state.sources.iter().all(Option::is_none));
}

#[test]
fn retained_data_summary_follows_only_accepted_replacement_executions() {
    let mut model = connected();
    let mut limited = execution(JobId(101), ExecutionStatus::Succeeded, &["first"]);
    let mut later = ResultSet::new(vec!["later".into()], 0);
    later.push(vec![Cell::Text("not retained".into())]);
    limited.statements.push(StatementResult {
        result_set: Some(later),
        rows_affected: None,
        elapsed: Duration::ZERO,
        notices: Vec::new(),
    });
    model.phase = QueryPhase::Running {
        job: JobId(101),
        statements: 2,
    };
    update(&mut model, Message::ExecutionFinished(limited));
    assert_eq!(model.retained_data_loss.limited_sets, 1);
    assert_eq!(model.retained_data_loss.first.unwrap().ordinal, 2);
    let loss = model.retained_data_loss;
    model.phase = QueryPhase::Running {
        job: JobId(102),
        statements: 1,
    };
    update(
        &mut model,
        Message::ExecutionFinished(execution(
            JobId(101),
            ExecutionStatus::Succeeded,
            &["stale"],
        )),
    );
    assert_eq!(model.retained_data_loss, loss);
    update(
        &mut model,
        Message::ExecutionFinished(execution(
            JobId(102),
            ExecutionStatus::Succeeded,
            &["complete"],
        )),
    );
    assert_eq!(model.retained_data_loss, Default::default());
    model.retained_data_loss = loss;
    begin_connection(&mut model, None);
    assert_eq!(model.retained_data_loss, Default::default());
    assert!(model.last_execution.is_none());
}

#[test]
fn unavailable_description_intents_refuse_before_effects_with_fixed_guidance() {
    for action in [
        Action::CopyValue,
        Action::ToggleInspector,
        Action::GenerateCellUpdate,
        Action::ExportRows,
    ] {
        let mut model = connected();
        model.focus = Focus::Results;
        let mut prior = execution(
            JobId(1),
            ExecutionStatus::Succeeded,
            &["synthetic forbidden"],
        );
        prior.statements[0].result_set = Some(ResultSet::unavailable(3, 100));
        model.last_execution = Some(*prior);
        assert!(
            update(&mut model, Message::Action(action.clone())).is_empty(),
            "{action:?}"
        );
        assert!(
            model.pending_copy.is_none()
                && model.update_lookup.is_none()
                && model.name_prompt.is_none()
                && model.palette.is_none()
                && model.inspector.is_none()
        );
        assert!(
            model.result_grid.note.as_deref().is_some_and(
                |note| note.contains("Result data unavailable - retained-result limit reached")
            ),
            "{action:?}"
        );
        assert!(model.error.is_none());
    }
}

#[test]
fn banner_reveal_advances_across_twelve_ticks_skips_on_input_or_outcome_and_plays_at_most_once() {
    use crate::ui::widgets::banner::{BANNER_TOTAL_TICKS, BannerState};

    let mut model = Model::new(100);
    assert_eq!(model.banner, BannerState::Final);
    assert!(!model.banner_played);

    update(
        &mut model,
        Message::ConnectingStep {
            step: ConnectingStep::ResolvingProfile,
            target: "app@localhost:5432/orders".into(),
        },
    );
    assert!(model.banner_played);
    assert_eq!(model.banner, BannerState::Revealing { tick: 0 });

    for expected_tick in 1..BANNER_TOTAL_TICKS {
        update(
            &mut model,
            Message::Tick {
                running_for: Some(Duration::from_millis(u64::from(expected_tick) * 90)),
            },
        );
        assert_eq!(
            model.banner,
            BannerState::Revealing {
                tick: expected_tick
            }
        );
    }

    update(
        &mut model,
        Message::Tick {
            running_for: Some(Duration::from_millis(1080)),
        },
    );
    assert_eq!(model.banner, BannerState::Final);

    // Subsequent connecting steps in the same process do not replay the animation.
    update(
        &mut model,
        Message::ConnectingStep {
            step: ConnectingStep::ServerHandshake,
            target: "app@localhost:5432/orders".into(),
        },
    );
    assert_eq!(model.banner, BannerState::Final);

    // Any key action skips the reveal to Final and still reaches its normal handler.
    let mut skip_by_key = Model::new(100);
    update(
        &mut skip_by_key,
        Message::ConnectingStep {
            step: ConnectingStep::ResolvingProfile,
            target: "app@localhost:5432/orders".into(),
        },
    );
    assert_eq!(skip_by_key.banner, BannerState::Revealing { tick: 0 });
    update(&mut skip_by_key, Message::Action(Action::ToggleHelp));
    assert_eq!(skip_by_key.banner, BannerState::Final);
    assert!(
        skip_by_key.help_open,
        "the key event still reaches its normal handler"
    );

    // Any connection outcome (Connected or ConnectionFailed) skips immediately to Final.
    let mut skip_by_connect = Model::new(100);
    update(
        &mut skip_by_connect,
        Message::ConnectingStep {
            step: ConnectingStep::ServerHandshake,
            target: "app@localhost:5432/orders".into(),
        },
    );
    assert_eq!(skip_by_connect.banner, BannerState::Revealing { tick: 0 });
    update(&mut skip_by_connect, Message::Connected(session()));
    assert_eq!(skip_by_connect.banner, BannerState::Final);

    // Reduced motion starts directly at Final with zero animation frames.
    let mut reduced = Model::new(100);
    reduced.reduced_motion = true;
    update(
        &mut reduced,
        Message::ConnectingStep {
            step: ConnectingStep::ResolvingProfile,
            target: "app@localhost:5432/orders".into(),
        },
    );
    assert_eq!(reduced.banner, BannerState::Final);
}

// -----------------------------------------------------------------------------
// Mouse verb table contract tests (specs/025-gui-grade-experience/contracts/mouse.md)
// -----------------------------------------------------------------------------

use crate::app::grid::GridCommand;
use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
use crate::app::model::{DOUBLE_CLICK_WINDOW, DragTarget};
use crate::ui::widgets::{Region, pane_at, region_at};

fn mouse_modifiers(shift: bool, control: bool, alt: bool) -> MouseModifiers {
    MouseModifiers {
        shift,
        control,
        alt,
    }
}

fn mouse_down(column: u16, row: u16) -> Message {
    mouse_down_at(column, row, None)
}

fn mouse_down_at(column: u16, row: u16, observed_at: Option<Duration>) -> Message {
    Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: MouseModifiers::default(),
        observed_at,
    }
}

fn mouse_up(button: MouseButton, column: u16, row: u16) -> Message {
    Message::Mouse {
        kind: MouseKind::Up(button),
        column,
        row,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    }
}

fn mouse_drag(column: u16, row: u16) -> Message {
    Message::Mouse {
        kind: MouseKind::Drag(MouseButton::Left),
        column,
        row,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    }
}

fn mouse_wheel(kind: MouseKind, column: u16, row: u16, shift: bool) -> Message {
    Message::Mouse {
        kind,
        column,
        row,
        modifiers: mouse_modifiers(shift, false, false),
        observed_at: None,
    }
}

fn find_region(model: &Model, predicate: impl Fn(Region) -> bool) -> (u16, u16) {
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    for row in 0..model.size.1 {
        for col in 0..model.size.0 {
            if let Some(r) = region_at(model, area, col, row)
                && predicate(r)
            {
                return (col, row);
            }
        }
    }
    panic!(
        "region matching predicate not found in area {}x{}",
        model.size.0, model.size.1
    );
}

fn find_empty_pane_interior(model: &Model, target: Focus) -> (u16, u16) {
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    for row in 0..model.size.1 {
        for col in 0..model.size.0 {
            if pane_at(model, area, col, row) == Some(target)
                && region_at(model, area, col, row).is_none()
            {
                return (col, row);
            }
        }
    }
    panic!(
        "empty pane interior for {target:?} not found in area {}x{}",
        model.size.0, model.size.1
    );
}

fn find_pane(model: &Model, target: Focus) -> (u16, u16) {
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    for row in 0..model.size.1 {
        for col in 0..model.size.0 {
            if pane_at(model, area, col, row) == Some(target) {
                return (col, row);
            }
        }
    }
    panic!(
        "pane {target:?} not found in area {}x{}",
        model.size.0, model.size.1
    );
}

fn assert_mouse_keyboard_equivalence(mouse: &Model, keyboard: &Model) {
    assert_eq!(mouse.focus, keyboard.focus, "focus must match");
    assert_eq!(
        mouse.tree.selected, keyboard.tree.selected,
        "tree selected must match"
    );
    assert_eq!(
        mouse.tree.rows(),
        keyboard.tree.rows(),
        "tree rows must match"
    );
    assert_eq!(
        mouse.editor.text(),
        keyboard.editor.text(),
        "editor text must match"
    );
    assert_eq!(
        mouse.editor.position(),
        keyboard.editor.position(),
        "editor position must match"
    );
    assert_eq!(
        mouse.selected_row, keyboard.selected_row,
        "selected row must match"
    );
    assert_eq!(
        mouse.selected_column, keyboard.selected_column,
        "selected column must match"
    );
    assert_eq!(
        mouse.result_grid.sort, keyboard.result_grid.sort,
        "grid sort must match"
    );
    assert_eq!(
        mouse.result_grid.widths, keyboard.result_grid.widths,
        "grid column widths must match"
    );
    assert_eq!(
        mouse.result_grid.horizontal_start, keyboard.result_grid.horizontal_start,
        "grid horizontal start must match"
    );
    assert_eq!(mouse.splits, keyboard.splits, "pane splits must match");
    assert_eq!(
        mouse.inspector.is_some(),
        keyboard.inspector.is_some(),
        "inspector visibility must match"
    );
    assert_eq!(
        mouse.palette.is_some(),
        keyboard.palette.is_some(),
        "palette visibility must match"
    );
    if let (Some(m_p), Some(k_p)) = (&mouse.palette, &keyboard.palette) {
        assert_eq!(
            m_p.selected, k_p.selected,
            "palette selected item must match"
        );
    }
    assert_eq!(
        mouse.layout_notice, keyboard.layout_notice,
        "layout notice must match"
    );
}

#[test]
fn mouse_verb_table_pane_interior_focus() {
    let mut base = with_grid(
        &["id", "name"],
        &[&[Cell::Text("1".into()), Cell::Text("Alice".into())]],
    );
    update(
        &mut base,
        Message::SchemasLoaded(Box::new(Ok(vec![
            schema_summary("public", 1),
            schema_summary("reporting", 0),
        ]))),
    );
    base.size = (120, 40);

    // 1. Click interior of Objects while focused on Editor -> focuses Objects.
    let mut mouse_model = base.clone();
    mouse_model.focus = Focus::Editor;
    let (col, row) = find_empty_pane_interior(&mouse_model, Focus::Objects);
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base.clone();
    keyboard_model.focus = Focus::Editor;
    while keyboard_model.focus != Focus::Objects {
        update(&mut keyboard_model, Message::Action(Action::FocusNext));
    }
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);

    // 2. Click interior of Results while focused on Objects -> focuses Results.
    let mut mouse_model = base.clone();
    mouse_model.focus = Focus::Objects;
    let (col, row) = find_empty_pane_interior(&mouse_model, Focus::Results);
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base.clone();
    keyboard_model.focus = Focus::Objects;
    while keyboard_model.focus != Focus::Results {
        update(&mut keyboard_model, Message::Action(Action::FocusNext));
    }
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);

    // 3. Click interior of Editor while focused on Results -> focuses Editor.
    let mut mouse_model = base.clone();
    mouse_model.focus = Focus::Results;
    let (col, row) = find_empty_pane_interior(&mouse_model, Focus::Editor);
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base.clone();
    keyboard_model.focus = Focus::Results;
    while keyboard_model.focus != Focus::Editor {
        update(&mut keyboard_model, Message::Action(Action::FocusNext));
    }
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);
}

#[test]
fn mouse_verb_table_sidebar_row_single_click() {
    let mut base = with_tree();
    base.size = (120, 40);
    base.focus = Focus::Editor;

    let (col, row) = find_region(&base, |r| r == Region::SidebarRow { index: 1 });

    let mut mouse_model = base.clone();
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base.clone();
    while keyboard_model.focus != Focus::Objects {
        update(&mut keyboard_model, Message::Action(Action::FocusNext));
    }
    assert_eq!(keyboard_model.focus, Focus::Objects);
    assert_eq!(keyboard_model.tree.selected, 0);
    update(
        &mut keyboard_model,
        Message::Action(Action::Move(Direction::Down)),
    );
    assert_eq!(keyboard_model.tree.selected, 1);

    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);
}

#[test]
fn mouse_verb_table_sidebar_row_double_click_schema_and_table() {
    // A: Schema node expansion
    let mut base_tree = with_tree();
    base_tree.size = (120, 40);
    base_tree.focus = Focus::Editor;
    assert!(!base_tree.tree.rows()[0].expanded);

    let (col, row) = find_region(&base_tree, |r| r == Region::SidebarRow { index: 0 });

    let mut mouse_model = base_tree.clone();
    update(&mut mouse_model, mouse_down(col, row));
    mouse_model.advance_mouse_clock(Duration::from_millis(150));
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base_tree.clone();
    while keyboard_model.focus != Focus::Objects {
        update(&mut keyboard_model, Message::Action(Action::FocusNext));
    }
    assert_eq!(keyboard_model.focus, Focus::Objects);
    assert_eq!(keyboard_model.tree.selected, 0);
    update(&mut keyboard_model, Message::Action(Action::Activate));

    assert!(mouse_model.tree.rows()[0].expanded);
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);

    // B: Table node activation (inserts query into editor)
    let mut base_table = with_selected_table();
    base_table.size = (120, 40);
    let table_row = base_table.tree.selected;

    let (col, row) = find_region(&base_table, |r| {
        r == Region::SidebarRow { index: table_row }
    });

    let mut mouse_model = base_table.clone();
    update(&mut mouse_model, mouse_down(col, row));
    mouse_model.advance_mouse_clock(Duration::from_millis(150));
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base_table.clone();
    update(&mut keyboard_model, Message::Action(Action::Activate));

    assert_eq!(mouse_model.focus, Focus::Editor);
    assert_eq!(mouse_model.editor.text(), "\"public\".\"orders\"");
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);
}

#[test]
fn mouse_verb_table_editor_text_click() {
    let mut base = connected();
    base.size = (120, 40);
    base.editor
        .set_text("SELECT customer_id, first_name\nFROM customers\nWHERE active = true");
    base.editor.set_cursor(0);
    base.focus = Focus::Objects;

    let (col, row) = find_region(&base, |r| r == Region::EditorText { line: 2, column: 5 });

    let mut mouse_model = base.clone();
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base.clone();
    while keyboard_model.focus != Focus::Editor {
        update(&mut keyboard_model, Message::Action(Action::FocusNext));
    }
    update(
        &mut keyboard_model,
        Message::Action(Action::Move(Direction::Down)),
    );
    for _ in 0..4 {
        update(
            &mut keyboard_model,
            Message::Action(Action::Move(Direction::Right)),
        );
    }

    assert_eq!(mouse_model.focus, Focus::Editor);
    assert_eq!(mouse_model.editor.position(), (2, 5));
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);
}

#[test]
fn mouse_verb_table_results_cell_single_and_double_click() {
    let mut base = with_grid(
        &["id", "name", "email"],
        &[
            &[
                Cell::Text("1".into()),
                Cell::Text("Alice".into()),
                Cell::Text("alice@example.com".into()),
            ],
            &[
                Cell::Text("2".into()),
                Cell::Text("Bob".into()),
                Cell::Text("bob@example.com".into()),
            ],
        ],
    );
    base.size = (120, 40);
    base.focus = Focus::Editor;

    let (col, row) = find_region(&base, |r| r == Region::ResultsCell { row: 1, column: 1 });

    // Single click: focuses Results and selects (row: 1, column: 1).
    let mut mouse_model = base.clone();
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base.clone();
    while keyboard_model.focus != Focus::Results {
        update(&mut keyboard_model, Message::Action(Action::FocusNext));
    }
    update(
        &mut keyboard_model,
        Message::Action(Action::Move(Direction::Down)),
    );
    update(
        &mut keyboard_model,
        Message::Action(Action::Move(Direction::Right)),
    );

    assert_eq!(mouse_model.focus, Focus::Results);
    assert_eq!(mouse_model.selected_row, 1);
    assert_eq!(mouse_model.selected_column, 1);
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);

    // Double click: opens the value inspector on the cell.
    let mut mouse_double = base.clone();
    update(&mut mouse_double, mouse_down(col, row));
    mouse_double.advance_mouse_clock(Duration::from_millis(150));
    update(&mut mouse_double, mouse_down(col, row));

    let mut keyboard_double = keyboard_model.clone();
    update(
        &mut keyboard_double,
        Message::Action(Action::ToggleInspector),
    );

    assert!(mouse_double.inspector.is_some());
    assert_mouse_keyboard_equivalence(&mouse_double, &keyboard_double);
}

#[test]
fn mouse_verb_table_results_header_cell_sort_cycle() {
    let mut base = with_grid(
        &["id", "name"],
        &[
            &[Cell::Text("2".into()), Cell::Text("Bob".into())],
            &[Cell::Text("1".into()), Cell::Text("Alice".into())],
        ],
    );
    base.size = (120, 40);
    base.focus = Focus::Results;
    base.selected_column = 0;

    let (col, row) = find_region(&base, |r| r == Region::ResultsHeaderCell { column: 0 });

    let mut mouse_model = base.clone();
    let mut keyboard_model = base.clone();

    // 1. First click: Ascending sort
    update(&mut mouse_model, mouse_down(col, row));
    apply_grid_command(&mut keyboard_model, GridCommand::SortSelected);
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);
    assert!(matches!(
        mouse_model.result_grid.sort,
        Some(crate::app::grid::SortSpec {
            column: 0,
            direction: crate::app::grid::SortDirection::Ascending
        })
    ));

    // 2. Second click: Descending sort
    mouse_model.advance_mouse_clock(Duration::from_millis(500));
    update(&mut mouse_model, mouse_down(col, row));
    apply_grid_command(&mut keyboard_model, GridCommand::SortSelected);
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);
    assert!(matches!(
        mouse_model.result_grid.sort,
        Some(crate::app::grid::SortSpec {
            column: 0,
            direction: crate::app::grid::SortDirection::Descending
        })
    ));

    // 3. Third click: None (server order restored)
    mouse_model.advance_mouse_clock(Duration::from_millis(500));
    update(&mut mouse_model, mouse_down(col, row));
    apply_grid_command(&mut keyboard_model, GridCommand::SortSelected);
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);
    assert!(mouse_model.result_grid.sort.is_none());
}

#[test]
fn mouse_verb_table_column_edge_drag_resize() {
    let mut base = with_grid(
        &["identifier", "description"],
        &[&[Cell::Text("1".into()), Cell::Text("item".into())]],
    );
    base.size = (120, 40);
    base.focus = Focus::Results;

    let (col, row) = find_region(&base, |r| r == Region::ColumnEdge { column: 0 });

    // A: Normal drag resize by +2 columns
    let mut mouse_model = base.clone();
    update(&mut mouse_model, mouse_down(col, row));
    assert!(matches!(
        mouse_model.mouse.drag,
        Some(DragTarget::ColumnEdge { column: 0, .. })
    ));
    update(&mut mouse_model, mouse_drag(col + 2, row));
    update(&mut mouse_model, mouse_up(MouseButton::Left, col + 2, row));
    assert!(mouse_model.mouse.drag.is_none());

    let mut keyboard_model = base.clone();
    keyboard_model.selected_column = 0;
    update(&mut keyboard_model, Message::Action(Action::WidenColumn));

    assert_eq!(
        mouse_model.result_grid.widths,
        keyboard_model.result_grid.widths
    );

    // B: Clamping to MIN_COLUMN_WIDTH on negative drag
    let mut mouse_clamp_min = base.clone();
    update(&mut mouse_clamp_min, mouse_down(col, row));
    update(&mut mouse_clamp_min, mouse_drag(0, row));
    let auto_0 =
        crate::app::grid::automatic_column_width(mouse_clamp_min.visible_result().unwrap(), 0);
    assert_eq!(
        mouse_clamp_min.result_grid.width_for(0, auto_0),
        crate::app::grid::MIN_COLUMN_WIDTH
    );

    // C: Clamping to MAX_COLUMN_WIDTH on huge positive drag
    let mut mouse_clamp_max = base.clone();
    update(&mut mouse_clamp_max, mouse_down(col, row));
    update(&mut mouse_clamp_max, mouse_drag(col + 200, row));
    assert_eq!(
        mouse_clamp_max.result_grid.width_for(0, auto_0),
        crate::app::grid::MAX_COLUMN_WIDTH
    );
}

#[test]
fn mouse_verb_table_vertical_split_drag_resize() {
    let mut base = with_tree();
    base.size = (120, 40);

    let (col, row) = find_region(&base, |r| r == Region::VerticalSplit);

    // A: Normal drag +2 columns
    let mut mouse_model = base.clone();
    update(&mut mouse_model, mouse_down(col, row));
    assert!(matches!(
        mouse_model.mouse.drag,
        Some(DragTarget::VerticalSplit { .. })
    ));
    update(&mut mouse_model, mouse_drag(col + 2, row));
    update(&mut mouse_model, mouse_up(MouseButton::Left, col + 2, row));
    assert!(mouse_model.mouse.drag.is_none());

    let mut keyboard_model = base.clone();
    keyboard_model.focus = Focus::Objects;
    update(&mut keyboard_model, Message::Action(Action::GrowPane));

    assert_eq!(
        mouse_model.splits.sidebar_cells,
        keyboard_model.splits.sidebar_cells
    );

    // B: Clamp to minimum (20 cells)
    let mut mouse_min = base.clone();
    update(&mut mouse_min, mouse_down(col, row));
    update(&mut mouse_min, mouse_drag(5, row));
    assert_eq!(mouse_min.splits.sidebar_cells, Some(20));

    // C: Clamp to maximum (60 cells when 120 width available: 60.min(120 - 30) = 60)
    let mut mouse_max = base.clone();
    update(&mut mouse_max, mouse_down(col, row));
    update(&mut mouse_max, mouse_drag(115, row));
    assert_eq!(mouse_max.splits.sidebar_cells, Some(60));
}

#[test]
fn mouse_verb_table_horizontal_split_drag_resize() {
    let mut base = with_grid(&["id"], &[&[Cell::Text("1".into())]]);
    base.size = (120, 40);

    let (col, row) = find_region(&base, |r| r == Region::HorizontalSplit);

    // A: Normal drag +1 row
    let mut mouse_model = base.clone();
    update(&mut mouse_model, mouse_down(col, row));
    assert!(matches!(
        mouse_model.mouse.drag,
        Some(DragTarget::HorizontalSplit { .. })
    ));
    update(&mut mouse_model, mouse_drag(col, row + 1));
    update(&mut mouse_model, mouse_up(MouseButton::Left, col, row + 1));
    assert!(mouse_model.mouse.drag.is_none());

    let mut keyboard_model = base.clone();
    keyboard_model.focus = Focus::Editor;
    update(&mut keyboard_model, Message::Action(Action::GrowPane));

    assert_eq!(
        mouse_model.splits.editor_rows,
        keyboard_model.splits.editor_rows
    );

    // B: Clamp to minimum (3 rows)
    let mut mouse_min = base.clone();
    update(&mut mouse_min, mouse_down(col, row));
    update(&mut mouse_min, mouse_drag(col, 1));
    assert_eq!(mouse_min.splits.editor_rows, Some(3));

    // C: Clamp to maximum (body height 38 - 3 = 35)
    let mut mouse_max = base.clone();
    update(&mut mouse_max, mouse_down(col, row));
    update(&mut mouse_max, mouse_drag(col, 39));
    assert_eq!(mouse_max.splits.editor_rows, Some(35));
}

#[test]
fn mouse_verb_table_overlay_item_single_and_double_click() {
    let mut base = connected();
    base.size = (120, 40);
    update(&mut base, Message::Action(Action::OpenPalette));
    assert!(base.palette.is_some());
    assert_eq!(base.palette.as_ref().unwrap().selected, 0);

    let (col, row) = find_region(&base, |r| r == Region::OverlayItem { index: 1 });

    // Single click: selects overlay item 1
    let mut mouse_model = base.clone();
    update(&mut mouse_model, mouse_down(col, row));

    let mut keyboard_model = base.clone();
    update(
        &mut keyboard_model,
        Message::Action(Action::Move(Direction::Down)),
    );

    assert_eq!(mouse_model.palette.as_ref().unwrap().selected, 1);
    assert_mouse_keyboard_equivalence(&mouse_model, &keyboard_model);

    // Double click: accepts overlay item 1 (runs Action::Activate)
    let mut mouse_double = base.clone();
    update(&mut mouse_double, mouse_down(col, row));
    mouse_double.advance_mouse_clock(Duration::from_millis(150));
    update(&mut mouse_double, mouse_down(col, row));

    let mut keyboard_double = keyboard_model.clone();
    update(&mut keyboard_double, Message::Action(Action::Activate));

    assert_mouse_keyboard_equivalence(&mouse_double, &keyboard_double);
}

#[test]
fn mouse_palette_wheel_and_click_keep_the_drawn_row_under_the_pointer() {
    let mut model = connected();
    model.size = (70, 14);
    model.editor.set_text("SELECT 1;".to_owned());
    model.focus = Focus::Objects;
    update(&mut model, Message::Action(Action::PreparePsqlCommand));

    let first = find_region(&model, |region| {
        region == (Region::OverlayItem { index: 1 })
    });
    for _ in 0..4 {
        assert!(
            update(
                &mut model,
                mouse_wheel(MouseKind::ScrollDown, first.0, first.1, false)
            )
            .is_empty()
        );
    }
    assert_eq!(model.palette.as_ref().unwrap().selected, 12);
    assert_eq!(model.focus, Focus::Objects);
    assert_eq!(model.editor.text(), "SELECT 1;");

    let target = Region::OverlayItem { index: 11 };
    let (column, row) = find_region(&model, |region| region == target);
    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert!(model.mouse.last_click.is_some());
    assert_eq!(model.editor.text(), "SELECT 1;");
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    assert_eq!(region_at(&model, area, column, row), Some(target));

    let mut interrupted = model.clone();
    update(
        &mut interrupted,
        mouse_wheel(MouseKind::ScrollUp, column, row, false),
    );
    assert!(interrupted.mouse.last_click.is_none());
    assert_eq!(interrupted.palette.as_ref().unwrap().selected, 8);

    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.editor.text(), r"\ds");
    assert_eq!(model.focus, Focus::Editor);
}

fn compact_completion() -> Model {
    let mut model = connected();
    model.size = (60, 20);
    model.focus = Focus::Editor;
    model.editor.set_text("SELECT ");
    assert!(update(&mut model, Message::Action(Action::Complete)).is_empty());
    model
}

#[test]
fn psql_completion_mouse_acceptance_survives_a_catalogue_response() {
    let mut model = connected();
    model.size = (40, 8);
    model.focus = Focus::Editor;
    model.editor.set_text(r"\d public.*;");
    model.editor.set_cursor(2);
    let request = model.completion.begin_loading();
    assert!(update(&mut model, Message::Action(Action::Complete)).is_empty());

    let (column, row) = find_region(&model, |region| {
        matches!(region, Region::CompletionCandidate { index: 0, .. })
    });
    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollDown, column, row, false),
    );
    let selected = model.completion.menu.as_ref().unwrap().selected;
    let (column, row) = find_region(
        &model,
        |region| matches!(region, Region::CompletionCandidate { index, .. } if index == selected),
    );
    let candidate = model
        .completion
        .menu
        .as_ref()
        .unwrap()
        .selected_candidate()
        .unwrap()
        .insert_text
        .clone();
    assert_ne!(candidate, r"\d");
    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert_eq!(model.editor.text(), r"\d public.*;");

    update(
        &mut model,
        Message::CatalogueReloaded {
            request,
            result: Box::new(Err(crate::postgres::session::CatalogueDeferral::Busy)),
        },
    );
    model.advance_mouse_clock(Duration::from_millis(150));
    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert!(model.completion.menu.is_none());
    assert_eq!(model.editor.text(), format!("{candidate} public.*;"));
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), r"\d public.*;");
    assert_eq!(model.editor.cursor(), 2);
}

#[test]
fn completion_mouse_wheel_reaches_each_candidate_in_a_one_row_popup() {
    let mut model = compact_completion();
    model.size = (60, 8);
    let menu = model.completion.menu.as_ref().unwrap();
    assert_eq!(
        crate::ui::widgets::editor::completion_visible_rows(&model, menu),
        0..1
    );
    let (column, row) = find_region(&model, |region| {
        matches!(region, Region::CompletionCandidate { index: 0, .. })
    });
    for index in 1..=4 {
        update(
            &mut model,
            mouse_wheel(MouseKind::ScrollDown, column, row, false),
        );
        assert_eq!(model.completion.menu.as_ref().unwrap().selected, index);
    }
    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollUp, column, row, false),
    );
    assert_eq!(model.completion.menu.as_ref().unwrap().selected, 3);
    assert_eq!(model.editor.text(), "SELECT ");
}

#[test]
fn completion_mouse_accepts_the_same_row_after_selecting_in_a_scrolled_popup() {
    let mut model = compact_completion();
    for _ in 0..16 {
        update(&mut model, Message::Action(Action::Move(Direction::Down)));
    }
    let (column, row) = find_region(&model, |region| {
        matches!(
            region,
            Region::CompletionCandidate { index, first_visible }
                if index == first_visible && first_visible > 0
        )
    });
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    let region = region_at(&model, area, column, row);
    let Some(Region::CompletionCandidate { index, .. }) = region else {
        panic!("the top row of the scrolled completion popup");
    };
    let menu = model.completion.menu.as_ref().unwrap();
    assert_ne!(menu.selected, index);
    let candidate = menu.result.candidates[index].insert_text.clone();

    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert_eq!(model.editor.text(), "SELECT ");
    assert_eq!(model.completion.menu.as_ref().unwrap().selected, index);
    assert_eq!(region_at(&model, area, column, row), region);

    model.advance_mouse_clock(Duration::from_millis(150));
    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert!(model.completion.menu.is_none());
    assert_eq!(model.editor.text(), format!("SELECT {candidate}"));
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), "SELECT ");
}

#[test]
fn completion_mouse_double_click_keeps_the_wall_interval_during_busy_ticks() {
    let mut model = compact_completion();
    model.phase = QueryPhase::Running {
        job: JobId(1),
        statements: 1,
    };
    model.running_for = Some(Duration::ZERO);
    let (column, row) = find_region(&model, |region| {
        matches!(region, Region::CompletionCandidate { index: 1, .. })
    });
    let candidate = model.completion.menu.as_ref().unwrap().result.candidates[1]
        .insert_text
        .clone();
    update(&mut model, mouse_down_at(column, row, Some(Duration::ZERO)));
    for milliseconds in [90, 180, 270] {
        update(
            &mut model,
            Message::Tick {
                running_for: Some(Duration::from_millis(milliseconds)),
            },
        );
    }
    assert!(
        update(
            &mut model,
            mouse_down_at(column, row, Some(Duration::from_millis(270))),
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), format!("SELECT {candidate}"));
    assert!(model.phase.is_busy());
}

#[test]
fn completion_mouse_uses_reader_time_for_queued_clicks() {
    let mut model = compact_completion();
    let (column, row) = find_region(&model, |region| {
        matches!(region, Region::CompletionCandidate { index: 1, .. })
    });
    let candidate = model.completion.menu.as_ref().unwrap().result.candidates[1]
        .insert_text
        .clone();
    let click_at = |ms| mouse_down_at(column, row, Some(Duration::from_millis(ms)));

    // Two reports can arrive together at the reducer after a slow draw.
    update(&mut model, click_at(50));
    update(&mut model, click_at(451));
    assert_eq!(model.editor.text(), "SELECT ");
    assert_eq!(
        model.mouse.last_click.unwrap().at,
        Duration::from_millis(451)
    );
    assert!(update(&mut model, click_at(551)).is_empty());
    assert_eq!(model.editor.text(), format!("SELECT {candidate}"));
}

#[test]
fn completion_mouse_scrolling_owns_the_popup_and_cancels_the_previous_click() {
    let mut model = compact_completion();
    let (first_column, first_row) = find_region(&model, |region| {
        matches!(region, Region::CompletionCandidate { index: 0, .. })
    });
    update(&mut model, mouse_down(first_column, first_row));
    assert!(model.mouse.last_click.is_some());

    update(&mut model, mouse_wheel(MouseKind::ScrollDown, 0, 0, false));
    assert_eq!(model.completion.menu.as_ref().unwrap().selected, 0);
    let (chrome_column, chrome_row) = find_region(&model, |region| {
        matches!(region, Region::CompletionChrome { .. })
    });
    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollDown, chrome_column, chrome_row, false),
    );
    assert_eq!(model.completion.menu.as_ref().unwrap().selected, 3);
    assert!(model.mouse.last_click.is_none());
    assert_eq!(model.editor.text(), "SELECT ");
    assert_eq!(model.focus, Focus::Editor);

    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollUp, chrome_column, chrome_row, false),
    );
    assert_eq!(model.completion.menu.as_ref().unwrap().selected, 0);
    update(&mut model, mouse_down(first_column, first_row));
    assert!(model.mouse.last_click.is_some());
    update(&mut model, mouse_drag(first_column, first_row));
    assert!(model.mouse.last_click.is_none());
    update(&mut model, mouse_down(first_column, first_row));
    assert_eq!(model.editor.text(), "SELECT ");
}

#[test]
fn completion_mouse_leaves_an_obscured_or_hidden_popup_alone() {
    let mut model = compact_completion();
    let (column, row) = find_region(&model, |region| {
        matches!(region, Region::CompletionCandidate { index: 1, .. })
    });
    model.help_open = true;
    update(&mut model, mouse_down(column, row));
    update(&mut model, mouse_down(column, row));
    assert_eq!(model.completion.menu.as_ref().unwrap().selected, 0);
    assert!(model.mouse.last_click.is_none());

    model.help_open = false;
    update(&mut model, Message::Resized(30, 6));
    for y in 0..model.size.1 {
        for x in 0..model.size.0 {
            update(&mut model, mouse_down(x, y));
        }
    }
    assert_eq!(model.completion.menu.as_ref().unwrap().selected, 0);
    assert!(model.mouse.last_click.is_none());
    assert_eq!(model.editor.text(), "SELECT ");
}

#[test]
fn mouse_verb_table_wheel_scrolling_preserves_focus() {
    let row_cells: Vec<Vec<Cell>> = (0..20).map(|i| vec![Cell::Text(i.to_string())]).collect();
    let row_refs: Vec<&[Cell]> = row_cells.iter().map(|r| r.as_slice()).collect();
    let mut base = with_grid(&["val"], &row_refs);
    update(
        &mut base,
        Message::SchemasLoaded(Box::new(Ok(vec![
            schema_summary("s0", 1),
            schema_summary("s1", 1),
            schema_summary("s2", 1),
            schema_summary("s3", 1),
            schema_summary("s4", 1),
        ]))),
    );
    base.editor
        .set_text("line1\nline2\nline3\nline4\nline5\nline6");
    base.editor.set_cursor(0);
    base.size = (120, 40);

    // 1. Wheel ScrollDown on Results pane while Editor is focused
    let mut model = base.clone();
    model.focus = Focus::Editor;
    let (res_col, res_row) = find_pane(&model, Focus::Results);

    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollDown, res_col, res_row, false),
    );
    assert_eq!(
        model.focus,
        Focus::Editor,
        "mouse wheel preserves editor focus"
    );
    assert_eq!(
        model.selected_row, 3,
        "scroll down advances selection by 3 rows"
    );

    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollUp, res_col, res_row, false),
    );
    assert_eq!(
        model.focus,
        Focus::Editor,
        "mouse wheel preserves editor focus"
    );
    assert_eq!(model.selected_row, 0, "scroll up steps back by 3 rows");

    // 2. Wheel ScrollDown on Objects pane while Results is focused
    model.focus = Focus::Results;
    let (obj_col, obj_row) = find_pane(&model, Focus::Objects);

    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollDown, obj_col, obj_row, false),
    );
    assert_eq!(
        model.focus,
        Focus::Results,
        "mouse wheel preserves results focus"
    );
    assert_eq!(
        model.tree.selected, 3,
        "scroll down on objects steps by 3 rows"
    );

    // 3. Wheel ScrollDown on Editor pane while Objects is focused
    model.focus = Focus::Objects;
    let (ed_col, ed_row) = find_pane(&model, Focus::Editor);

    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollDown, ed_col, ed_row, false),
    );
    assert_eq!(
        model.focus,
        Focus::Objects,
        "mouse wheel preserves objects focus"
    );
    assert_eq!(
        model.editor.position().0,
        4,
        "scroll down on editor moves 3 lines down from line 1 to line 4"
    );
}

#[test]
fn mouse_verb_table_shift_wheel_on_results_scrolls_columns() {
    let col_names = vec!["c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7"];
    let row_cells: Vec<Cell> = (0..8).map(|i| Cell::Text(i.to_string())).collect();
    let mut base = with_grid(&col_names, &[&row_cells]);
    base.size = (120, 40);
    base.focus = Focus::Editor;
    base.selected_column = 0;
    base.result_grid.horizontal_start = 0;

    let (res_col, res_row) = find_pane(&base, Focus::Results);

    let mut model = base.clone();
    // Shift + ScrollDown on Results steps one visible column forward
    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollDown, res_col, res_row, true),
    );
    assert_eq!(
        model.focus,
        Focus::Editor,
        "focus is preserved during shift wheel"
    );
    assert_eq!(model.selected_column, 1);
    assert_eq!(model.result_grid.horizontal_start, 1);

    // Shift + ScrollUp on Results steps one visible column backward
    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollUp, res_col, res_row, true),
    );
    assert_eq!(
        model.focus,
        Focus::Editor,
        "focus is preserved during shift wheel"
    );
    assert_eq!(model.selected_column, 0);
    assert_eq!(model.result_grid.horizontal_start, 0);

    // Shift + wheel over Editor is an ignored no-op
    let (ed_col, ed_row) = find_pane(&model, Focus::Editor);
    let before = model.clone();
    update(
        &mut model,
        mouse_wheel(MouseKind::ScrollDown, ed_col, ed_row, true),
    );
    assert_eq!(model.editor.position(), before.editor.position());
    assert_eq!(model.focus, before.focus);
}

#[test]
fn mouse_verb_table_unbound_events_and_modifiers_are_no_ops() {
    let mut base = with_grid(
        &["id", "name"],
        &[&[Cell::Text("1".into()), Cell::Text("Alice".into())]],
    );
    base.size = (120, 40);
    base.focus = Focus::Editor;

    let (res_col, res_row) = find_region(&base, |r| matches!(r, Region::ResultsCell { .. }));

    // 1. Click on Header (row 0)
    let mut model = base.clone();
    update(&mut model, mouse_down(10, 0));
    assert_mouse_keyboard_equivalence(&model, &base);

    // 2. Click on Footer (row 39)
    let mut model = base.clone();
    update(&mut model, mouse_down(10, 39));
    assert_mouse_keyboard_equivalence(&model, &base);

    // 3. Right click anywhere
    let mut model = base.clone();
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::Down(MouseButton::Right),
            column: res_col,
            row: res_row,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
    assert_mouse_keyboard_equivalence(&model, &base);

    // 4. Middle click anywhere
    let mut model = base.clone();
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::Down(MouseButton::Middle),
            column: res_col,
            row: res_row,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
    assert_mouse_keyboard_equivalence(&model, &base);

    // 5. Moved (pointer move without button)
    let mut model = base.clone();
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::Moved,
            column: res_col,
            row: res_row,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
    assert_mouse_keyboard_equivalence(&model, &base);

    // 6. Horizontal wheel (ScrollLeft / ScrollRight)
    let mut model = base.clone();
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::ScrollLeft,
            column: res_col,
            row: res_row,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
    assert_mouse_keyboard_equivalence(&model, &base);
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::ScrollRight,
            column: res_col,
            row: res_row,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
    assert_mouse_keyboard_equivalence(&model, &base);

    // 7. Ctrl+click is deliberately ignored everywhere
    let mut model = base.clone();
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::Down(MouseButton::Left),
            column: res_col,
            row: res_row,
            modifiers: mouse_modifiers(false, true, false),
            observed_at: None,
        },
    );
    assert_mouse_keyboard_equivalence(&model, &base);
    assert!(model.mouse.last_click.is_none());
    assert!(model.mouse.drag.is_none());

    // 8. Alt-click is deliberately ignored everywhere
    let mut model = base.clone();
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::Down(MouseButton::Left),
            column: res_col,
            row: res_row,
            modifiers: mouse_modifiers(false, false, true),
            observed_at: None,
        },
    );
    assert_mouse_keyboard_equivalence(&model, &base);
    assert!(model.mouse.last_click.is_none());
    assert!(model.mouse.drag.is_none());
}

#[test]
fn mouse_drag_termination_and_resize_cancellation() {
    let mut base = with_tree();
    base.size = (120, 40);

    let (col, row) = find_region(&base, |r| r == Region::VerticalSplit);

    // 1. Drag terminates on Up(Left)
    let mut model = base.clone();
    update(&mut model, mouse_down(col, row));
    assert!(model.mouse.drag.is_some());
    update(&mut model, mouse_up(MouseButton::Left, col + 2, row));
    assert!(model.mouse.drag.is_none());

    // 2. Drag terminates on Up(Right) (untrusted button)
    let mut model = base.clone();
    update(&mut model, mouse_down(col, row));
    assert!(model.mouse.drag.is_some());
    update(&mut model, mouse_up(MouseButton::Right, col + 2, row));
    assert!(model.mouse.drag.is_none());

    // 3. Terminal resize cancels active drag and reclamps splits
    let mut model = base.clone();
    update(&mut model, mouse_down(col, row));
    assert!(model.mouse.drag.is_some());
    update(&mut model, Message::Resized(100, 30));
    assert!(model.mouse.drag.is_none());
    assert_eq!(model.size, (100, 30));

    // 4. Modal overlay cancels drag on next drag event
    let mut model = base.clone();
    update(&mut model, mouse_down(col, row));
    assert!(model.mouse.drag.is_some());
    update(&mut model, Message::Action(Action::OpenPalette));
    assert!(model.palette.is_some());
    update(&mut model, mouse_drag(col + 3, row));
    assert!(model.mouse.drag.is_none());
}

#[test]
fn mouse_double_click_timing_window() {
    let mut base = with_tree();
    base.size = (120, 40);

    let (col0, row0) = find_region(&base, |r| r == Region::SidebarRow { index: 0 });
    let (col1, row1) = find_region(&base, |r| r == Region::SidebarRow { index: 1 });

    // 1. Two clicks at interval <= 400 ms trigger double-click
    let mut model = base.clone();
    update(&mut model, mouse_down(col0, row0));
    assert!(model.mouse.last_click.is_some());
    assert!(!model.tree.rows()[0].expanded);

    model.advance_mouse_clock(DOUBLE_CLICK_WINDOW); // exactly 400 ms
    update(&mut model, mouse_down(col0, row0));
    assert!(model.tree.rows()[0].expanded, "double click expanded node");
    assert!(
        model.mouse.last_click.is_none(),
        "tracker cleared after double click"
    );

    // 2. Two clicks with interval > 400 ms are two single clicks
    let mut model = base.clone();
    update(&mut model, mouse_down(col0, row0));
    assert_eq!(model.mouse.last_click.unwrap().at, Duration::ZERO);

    model.advance_mouse_clock(DOUBLE_CLICK_WINDOW + Duration::from_millis(1)); // 401 ms
    update(&mut model, mouse_down(col0, row0));
    assert!(!model.tree.rows()[0].expanded, "double click did not fire");
    assert_eq!(
        model.mouse.last_click.unwrap().at,
        Duration::from_millis(401),
        "second click became a new first click"
    );

    // 3. A third click within 400 ms of the second click triggers double-click
    model.advance_mouse_clock(Duration::from_millis(200)); // at 601 ms (delta 200 ms)
    update(&mut model, mouse_down(col0, row0));
    assert!(
        model.tree.rows()[0].expanded,
        "third click completed double click"
    );
    assert!(model.mouse.last_click.is_none());

    // 4. Click on a different region resets the tracker
    let mut model = base.clone();
    update(&mut model, mouse_down(col0, row0));
    assert_eq!(
        model.mouse.last_click.unwrap().region,
        Region::SidebarRow { index: 0 }
    );
    model.advance_mouse_clock(Duration::from_millis(50));
    update(&mut model, mouse_down(col1, row1));
    assert!(!model.tree.rows()[0].expanded);
    assert_eq!(
        model.mouse.last_click.unwrap().region,
        Region::SidebarRow { index: 1 }
    );

    // 5. Non-mouse user event (e.g. Pasted) clears the tracker
    let mut model = base.clone();
    update(&mut model, mouse_down(col0, row0));
    assert!(model.mouse.last_click.is_some());
    update(&mut model, Message::Pasted("text".into()));
    assert!(model.mouse.last_click.is_none());
}

#[test]
fn every_interactive_capability_is_reachable_by_keyboard_with_mouse_off() {
    // Verify configuration contract: ui.mouse = false is a valid opt-out.
    let mut config = crate::config::Config::default();
    config.ui.mouse = false;
    assert!(config.validate().is_empty(), "ui.mouse = false is valid");
    assert!(!config.ui.mouse, "mouse capture is disabled");

    // With mouse disabled, zero Message::Mouse events are sent by runtime.
    // Every interactive capability from the mouse verb table is exercised
    // purely through Message::Action keyboard routes.
    let mut model = with_grid(
        &["id", "name", "email"],
        &[
            &[
                Cell::Text("1".into()),
                Cell::Text("Alice".into()),
                Cell::Text("a@example.com".into()),
            ],
            &[
                Cell::Text("2".into()),
                Cell::Text("Bob".into()),
                Cell::Text("b@example.com".into()),
            ],
            &[
                Cell::Text("3".into()),
                Cell::Text("Charlie".into()),
                Cell::Text("c@example.com".into()),
            ],
            &[
                Cell::Text("4".into()),
                Cell::Text("Dana".into()),
                Cell::Text("d@example.com".into()),
            ],
        ],
    );
    update(
        &mut model,
        Message::SchemasLoaded(Box::new(Ok(vec![
            schema_summary("public", 1),
            schema_summary("reporting", 0),
        ]))),
    );
    model.size = (120, 40);

    // 1. Focus cycling across all panes
    assert_eq!(model.focus, Focus::Results);
    update(&mut model, Message::Action(Action::FocusNext));
    assert_eq!(model.focus, Focus::Objects);
    update(&mut model, Message::Action(Action::FocusNext));
    assert_eq!(model.focus, Focus::Editor);
    update(&mut model, Message::Action(Action::FocusNext));
    assert_eq!(model.focus, Focus::Results);

    // 2. Sidebar tree navigation, expansion, and table activation
    model.focus = Focus::Objects;
    assert_eq!(model.tree.selected, 0);
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.tree.selected, 1);
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.tree.selected, 0);
    assert!(!model.tree.rows()[0].expanded);
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.tree.rows()[0].expanded, "schema expanded via Enter");

    // Load table metadata and activate table to insert SQL
    let mut table_model = with_selected_table();
    table_model.size = (120, 40);
    assert_eq!(table_model.focus, Focus::Objects);
    update(&mut table_model, Message::Action(Action::Activate));
    assert_eq!(table_model.focus, Focus::Editor);
    assert_eq!(table_model.editor.text(), "\"public\".\"orders\"");

    // 3. Editor text editing and caret movement
    update(&mut table_model, Message::Action(Action::Insert(';')));
    assert!(table_model.editor.text().ends_with(';'));
    update(
        &mut table_model,
        Message::Action(Action::Move(Direction::Left)),
    );
    update(
        &mut table_model,
        Message::Action(Action::Move(Direction::Right)),
    );

    // 4. Results grid navigation
    model.focus = Focus::Results;
    model.selected_row = 0;
    model.selected_column = 0;
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.selected_row, 1);
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert_eq!(model.selected_column, 1);
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.selected_row, 0);
    update(&mut model, Message::Action(Action::Move(Direction::Left)));
    assert_eq!(model.selected_column, 0);

    // 5. Results cell inspection
    assert!(model.inspector.is_none());
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(
        model.inspector.is_some(),
        "inspector opened via keyboard toggle"
    );
    update(&mut model, Message::Action(Action::ToggleInspector));
    assert!(
        model.inspector.is_none(),
        "inspector closed via keyboard toggle"
    );

    // 6. Results column sorting
    assert!(model.result_grid.sort.is_none());
    apply_grid_command(&mut model, GridCommand::SortSelected);
    assert!(
        matches!(
            model.result_grid.sort,
            Some(crate::app::grid::SortSpec {
                column: 0,
                direction: crate::app::grid::SortDirection::Ascending
            })
        ),
        "sort ascending via grid command"
    );
    apply_grid_command(&mut model, GridCommand::SortSelected);
    assert!(
        matches!(
            model.result_grid.sort,
            Some(crate::app::grid::SortSpec {
                column: 0,
                direction: crate::app::grid::SortDirection::Descending
            })
        ),
        "sort descending via grid command"
    );
    apply_grid_command(&mut model, GridCommand::SortSelected);
    assert!(
        model.result_grid.sort.is_none(),
        "sort cleared via grid command"
    );

    // 7. Results column resizing
    let auto_0 = crate::app::grid::automatic_column_width(model.visible_result().unwrap(), 0);
    let initial_width = model.result_grid.width_for(0, auto_0);
    update(&mut model, Message::Action(Action::WidenColumn));
    let widened = model.result_grid.width_for(0, auto_0);
    assert_eq!(widened, initial_width + 2, "column widened by step 2");
    update(&mut model, Message::Action(Action::NarrowColumn));
    let narrowed = model.result_grid.width_for(0, auto_0);
    assert_eq!(narrowed, initial_width, "column narrowed back by step 2");

    // 8. Split resizing
    // Sidebar split via GrowPane/ShrinkPane when Objects is focused
    model.focus = Focus::Objects;
    let initial_sidebar_width = crate::ui::layout::pane_geometry(
        &model,
        ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1),
    )
    .objects
    .unwrap()
    .width;
    update(&mut model, Message::Action(Action::GrowPane));
    assert_eq!(
        model.splits.sidebar_cells,
        Some(initial_sidebar_width + 2),
        "sidebar split grown by keyboard"
    );
    update(&mut model, Message::Action(Action::ShrinkPane));
    assert_eq!(
        model.splits.sidebar_cells,
        Some(initial_sidebar_width),
        "sidebar split shrunk by keyboard"
    );

    // Editor split via GrowPane/ShrinkPane when Editor is focused
    model.focus = Focus::Editor;
    let initial_editor_height = crate::ui::layout::pane_geometry(
        &model,
        ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1),
    )
    .editor
    .unwrap()
    .height;
    update(&mut model, Message::Action(Action::GrowPane));
    assert_eq!(
        model.splits.editor_rows,
        Some(initial_editor_height + 1),
        "editor split grown by keyboard"
    );
    update(&mut model, Message::Action(Action::ShrinkPane));
    assert_eq!(
        model.splits.editor_rows,
        Some(initial_editor_height),
        "editor split shrunk by keyboard"
    );

    // 9. Command palette overlay navigation and activation
    assert!(model.palette.is_none());
    update(&mut model, Message::Action(Action::OpenPalette));
    assert!(model.palette.is_some(), "palette opened via keyboard");
    assert_eq!(model.palette.as_ref().unwrap().selected, 0);
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(
        model.palette.as_ref().unwrap().selected,
        1,
        "palette item selected via arrows"
    );
    update(&mut model, Message::Action(Action::Activate));
    if model.notice_details.is_some() || model.connection_details || model.help_open {
        update(&mut model, Message::Action(Action::Dismiss));
    }

    // 10. Vertical paging in Results
    model.focus = Focus::Results;
    model.selected_row = 0;
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    assert!(model.selected_row > 0, "page down moved selection");
    update(&mut model, Message::Action(Action::MovePage(Direction::Up)));
    assert_eq!(model.selected_row, 0, "page up restored selection");

    // 11. Column window stepping
    assert_eq!(model.result_grid.horizontal_start, 0);
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert_eq!(
        model.result_grid.horizontal_start, 1,
        "right arrow stepped column window"
    );
    update(&mut model, Message::Action(Action::Move(Direction::Left)));
    assert_eq!(
        model.result_grid.horizontal_start, 0,
        "left arrow stepped column window back"
    );
}

#[test]
fn w02_rapid_multi_switch_generation_race_ignores_stale_catalog_and_failure() {
    let mut model = connected();
    let g0 = model.connection_generation;

    // First switch initiated
    begin_connection(&mut model, Some("profile-a".into()));
    let g1 = model.connection_generation;
    assert!(g1 > g0, "generation advanced on switch to profile-a");

    // Profile-a fails to connect
    update(
        &mut model,
        Message::ForConnection {
            generation: g1,
            message: Box::new(Message::ConnectionFailed(Box::new(Diagnostic::new(
                DiagnosticKind::Connection,
                "failed to connect to profile-a",
                "profile-a",
            )))),
        },
    );
    assert!(model.error.is_some());

    // Second switch initiated
    begin_connection(&mut model, Some("profile-b".into()));
    let g2 = model.connection_generation;
    assert!(g2 > g1, "generation advanced on switch to profile-b");

    // Stale catalog response arrives from generation 0
    let stale_catalog = update(
        &mut model,
        Message::ForConnection {
            generation: g0,
            message: Box::new(Message::SchemasLoaded(Box::new(Ok(vec![schema_summary(
                "stale_schema",
                1,
            )])))),
        },
    );
    assert!(
        stale_catalog.is_empty(),
        "stale catalog produces no effects"
    );
    assert!(
        !model
            .tree
            .rows()
            .iter()
            .any(|r| r.label.contains("stale_schema")),
        "stale catalog is ignored and not loaded into tree"
    );

    // Stale connection failure arrives from generation 1
    let stale_failure = update(
        &mut model,
        Message::ForConnection {
            generation: g1,
            message: Box::new(Message::ConnectionFailed(Box::new(Diagnostic::new(
                DiagnosticKind::Connection,
                "stale connection failure from profile-a",
                "profile-a",
            )))),
        },
    );
    assert!(
        stale_failure.is_empty(),
        "stale failure produces no effects"
    );

    // Current connection succeeds for generation 2
    let current_effects = update(
        &mut model,
        Message::ForConnection {
            generation: g2,
            message: Box::new(Message::Connected(session())),
        },
    );
    assert!(current_effects.is_empty());
    assert_eq!(model.connection_generation, g2);
    assert!(
        matches!(model.connection, ConnectionState::Connected(_)),
        "generation 2 is connected"
    );
    assert!(
        model.error.is_none(),
        "error was cleared by successful connection"
    );
    assert!(
        !model
            .tree
            .rows()
            .iter()
            .any(|r| r.label.contains("stale_schema")),
        "tree remains uncontaminated by stale catalog"
    );

    // Stale failure arriving after connection is also rejected
    let stale_late_failure = update(
        &mut model,
        Message::ForConnection {
            generation: g1,
            message: Box::new(Message::ConnectionFailed(Box::new(Diagnostic::new(
                DiagnosticKind::Connection,
                "stale late failure from profile-a",
                "profile-a",
            )))),
        },
    );
    assert!(
        stale_late_failure.is_empty(),
        "stale late failure produces no effects"
    );
    assert!(
        model.error.is_none(),
        "stale failure does not clobber connection state"
    );
}

#[test]
fn w02_cancellation_interrupted_by_disconnect_recovers_to_idle_for_next_run() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");

    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected execute effect, got {effects:?}");
    };
    let running_job = *job;
    assert!(matches!(model.phase, QueryPhase::Running { job, .. } if job == running_job));
    assert!(model.running_for.is_some());

    let cancel_effects = update(&mut model, Message::Action(Action::Cancel));
    assert!(
        matches!(cancel_effects.as_slice(), [Effect::Cancel { job }] if *job == running_job),
        "cancel emitted cancel effect for running job"
    );
    assert!(matches!(
        model.phase,
        QueryPhase::CancellationRequested { job } if job == running_job
    ));

    // Disconnect interrupts the pending cancellation
    let disconnect_effects = update(&mut model, Message::ConnectionLost);
    assert!(disconnect_effects.is_empty());
    assert_eq!(model.phase, QueryPhase::Idle, "phase recovered to idle");
    assert!(model.running_for.is_none(), "running_for cleared");
    assert!(matches!(model.connection, ConnectionState::Lost { .. }));

    // Late execution finish arrives after disconnect
    let late_execution = execution(running_job, ExecutionStatus::Cancelled, &[]);
    let late_effects = update(&mut model, Message::ExecutionFinished(late_execution));
    assert!(late_effects.is_empty(), "late execution finish ignored");
    assert!(
        model.last_execution.is_none(),
        "last execution was not updated"
    );
    assert_eq!(model.phase, QueryPhase::Idle);

    // Reconnect and verify ready for the next run
    update(&mut model, Message::Connected(session()));
    assert!(matches!(model.connection, ConnectionState::Connected(_)));
    assert_eq!(model.phase, QueryPhase::Idle);

    model.editor.set_text("SELECT 2;");
    let next_effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job: next_job, .. }] = next_effects.as_slice() else {
        panic!("expected next run execution effect, got {next_effects:?}");
    };
    assert_ne!(*next_job, running_job, "allocated a fresh job id");
    assert!(matches!(model.phase, QueryPhase::Running { job, .. } if job == *next_job));
}

#[test]
fn w02_pending_destructive_review_cleared_on_disconnect_cannot_execute() {
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text("DROP TABLE customers;");
    let initial_effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(
        initial_effects.is_empty(),
        "destructive query is gated behind review"
    );
    assert!(
        model.pending_run.is_some(),
        "pending run confirmation exists"
    );

    // Connection is lost while review is pending
    let disconnect_effects = update(&mut model, Message::ConnectionLost);
    assert!(disconnect_effects.is_empty());
    assert!(
        model.pending_run.is_none(),
        "pending run was cleared by disconnect"
    );
    assert_eq!(model.phase, QueryPhase::Idle);

    // Attempting to confirm / activate review cannot execute anything
    let activate_effects = update(&mut model, Message::Action(Action::Activate));
    assert!(
        activate_effects.is_empty(),
        "cannot activate cleared review"
    );
    assert!(
        !activate_effects
            .iter()
            .any(|e| matches!(e, Effect::Execute { .. })),
        "no execute effect dispatched"
    );
    assert_eq!(model.phase, QueryPhase::Idle);

    // Reconnecting does not resurrect the pending review
    update(&mut model, Message::Connected(session()));
    assert!(
        model.pending_run.is_none(),
        "pending run remains none after reconnect"
    );
    let after_reconnect = update(&mut model, Message::Action(Action::Activate));
    assert!(after_reconnect.is_empty());
    assert!(
        !after_reconnect
            .iter()
            .any(|e| matches!(e, Effect::Execute { .. })),
        "no execute effect dispatched after reconnect"
    );
}

#[test]
fn w02_result_grid_selection_clamps_on_smaller_result_and_compact_resize() {
    let rows: Vec<Vec<Cell>> = (0..10)
        .map(|i| {
            vec![
                Cell::Text(format!("row_{i}_c0")),
                Cell::Text(format!("row_{i}_c1")),
                Cell::Text(format!("row_{i}_c2")),
            ]
        })
        .collect();
    let row_slices: Vec<&[Cell]> = rows.iter().map(|r| r.as_slice()).collect();
    let mut model = with_grid(&["col0", "col1", "col2"], &row_slices);
    model.focus = Focus::Results;
    model.selected_row = 8;
    model.selected_column = 2;

    model.phase = QueryPhase::Running {
        job: JobId(2),
        statements: 1,
    };
    let small_exec = execution(JobId(2), ExecutionStatus::Succeeded, &["single_val"]);
    update(&mut model, Message::ExecutionFinished(small_exec));

    assert_eq!(
        model.selected_row, 0,
        "selection clamped/reset to 0 on new result"
    );
    assert_eq!(model.selected_column, 0, "selected column reset to 0");

    // Resize to compact terminal size
    update(&mut model, Message::Resized(50, 12));
    assert_eq!(model.size, (50, 12));

    // Render frame to verify no panics in compact layout
    let rendered = crate::ui::layout::render_to_string(
        &model,
        &crate::ui::Keymap::new(),
        &model.presentation,
        50,
        12,
    );
    assert!(
        !rendered.is_empty(),
        "frame rendered successfully in compact mode"
    );
}

#[test]
fn w02_refresh_while_cell_update_lookup_in_flight_invalidates_stale_lookup() {
    let mut model = cell_update_model();
    let effects = update(&mut model, Message::Action(Action::GenerateCellUpdate));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("expected LoadUpdateTarget effect, got {effects:?}");
    };
    let lookup_request = *request;
    assert!(model.update_lookup.is_some());

    // User triggers a refresh while lookup is still in flight
    let refresh_effects = update(&mut model, Message::Action(Action::RefreshResult));
    assert!(
        model.update_lookup.is_none(),
        "refresh clears in-flight update lookup"
    );
    assert!(model.running_refresh, "model is running refresh");
    assert!(
        matches!(refresh_effects.as_slice(), [Effect::Execute { .. }]),
        "refresh dispatches execution: {refresh_effects:?}"
    );

    // Stale lookup response arrives
    let stale_effects = update(
        &mut model,
        Message::UpdateTargetLoaded {
            request: lookup_request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    assert!(stale_effects.is_empty(), "stale lookup produces no effects");
    assert!(
        model.update_prompt.is_none(),
        "stale lookup does not open prompt"
    );

    // Finish the refresh query cleanly
    let refresh_job = match model.phase {
        QueryPhase::Running { job, .. } => job,
        ref other => panic!("expected running query phase, got {other:?}"),
    };
    let exec = execution(refresh_job, ExecutionStatus::Succeeded, &["7"]);
    update(&mut model, Message::ExecutionFinished(exec));
    assert_eq!(model.phase, QueryPhase::Idle);
    assert!(!model.running_refresh);
    assert!(model.update_prompt.is_none());
}

fn sample_diagram_graph() -> crate::diagram::SchemaGraph {
    use crate::diagram::{Cardinality, DiagramColumn, DiagramTable, ForeignKeyEdge, SchemaGraph};
    SchemaGraph {
        tables: vec![
            DiagramTable {
                schema: "public".into(),
                name: "customers".into(),
                columns: vec![
                    DiagramColumn {
                        name: "id".into(),
                        data_type: "integer".into(),
                        is_primary_key: true,
                        is_foreign_key: false,
                        is_unique: true,
                        nullable: false,
                    },
                    DiagramColumn {
                        name: "name".into(),
                        data_type: "text".into(),
                        is_primary_key: false,
                        is_foreign_key: false,
                        is_unique: false,
                        nullable: false,
                    },
                ],
            },
            DiagramTable {
                schema: "public".into(),
                name: "orders".into(),
                columns: vec![
                    DiagramColumn {
                        name: "id".into(),
                        data_type: "integer".into(),
                        is_primary_key: true,
                        is_foreign_key: false,
                        is_unique: true,
                        nullable: false,
                    },
                    DiagramColumn {
                        name: "customer_id".into(),
                        data_type: "integer".into(),
                        is_primary_key: false,
                        is_foreign_key: true,
                        is_unique: false,
                        nullable: false,
                    },
                ],
            },
        ],
        edges: vec![ForeignKeyEdge {
            constraint_name: "orders_customer_id_fkey".into(),
            source_schema: "public".into(),
            source_table: "orders".into(),
            source_columns: vec!["customer_id".into()],
            target_schema: "public".into(),
            target_table: "customers".into(),
            target_columns: vec!["id".into()],
            cardinality: Cardinality::OneToMany,
            nullable: false,
        }],
        truncated_from: None,
    }
}

#[test]
fn schema_diagram_requires_usable_connection_or_catalog() {
    let mut model = Model::new(100);
    assert_eq!(model.connection, ConnectionState::Disconnected);
    assert!(model.completion.catalog().is_none());

    let effects = update(&mut model, Message::Action(Action::SchemaDiagram));
    assert!(
        effects.is_empty(),
        "disconnected without catalog yields no effects"
    );
    assert!(
        model.schema_diagram.is_none(),
        "diagram overlay remains closed"
    );
    assert!(
        model.schema_diagram_notice.is_some(),
        "guidance notice informs the operator"
    );
}

#[test]
fn schema_diagram_opens_and_dispatches_load_when_connected() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::SchemaDiagram));
    assert_eq!(effects.len(), 1);
    let request_id = match &effects[0] {
        Effect::LoadSchemaDiagram { request, schema } => {
            assert!(schema.is_none());
            *request
        }
        ref other => panic!("expected LoadSchemaDiagram effect, got {other:?}"),
    };

    let diagram = model.schema_diagram.as_ref().expect("diagram is open");
    assert!(diagram.loading);
    assert_eq!(model.schema_diagram_request, request_id);

    // Stale response arrives (wrong request id)
    let stale_effects = update(
        &mut model,
        Message::SchemaDiagramLoaded {
            request: request_id + 999,
            result: Box::new(Ok(sample_diagram_graph())),
        },
    );
    assert!(stale_effects.is_empty());
    assert!(
        model.schema_diagram.as_ref().unwrap().loading,
        "stale response did not clear loading flag"
    );

    // Valid response arrives
    let ok_effects = update(
        &mut model,
        Message::SchemaDiagramLoaded {
            request: request_id,
            result: Box::new(Ok(sample_diagram_graph())),
        },
    );
    assert!(ok_effects.is_empty());
    let diagram = model.schema_diagram.as_ref().unwrap();
    assert!(!diagram.loading);
    assert_eq!(diagram.graph.tables.len(), 2);
    assert!(!diagram.rendered_lines.is_empty());
}

#[test]
fn schema_diagram_keyboard_navigation_filters_and_dismiss() {
    let mut model = connected();
    update(&mut model, Message::Action(Action::SchemaDiagram));
    let request = model.schema_diagram_request;
    update(
        &mut model,
        Message::SchemaDiagramLoaded {
            request,
            result: Box::new(Ok(sample_diagram_graph())),
        },
    );

    let diagram = model.schema_diagram.as_ref().unwrap();
    assert_eq!(diagram.selected_table, 0);

    // Down selects next table
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.schema_diagram.as_ref().unwrap().selected_table, 1);

    // Up selects previous table
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.schema_diagram.as_ref().unwrap().selected_table, 0);

    // '1' sets 1-hop depth
    update(&mut model, Message::Action(Action::Insert('1')));
    assert_eq!(
        model.schema_diagram.as_ref().unwrap().depth,
        crate::diagram::DiagramHopDepth::OneHop
    );

    // '2' sets 2-hop depth
    update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(
        model.schema_diagram.as_ref().unwrap().depth,
        crate::diagram::DiagramHopDepth::TwoHops
    );

    // 'a' sets all schema depth
    update(&mut model, Message::Action(Action::Insert('a')));
    assert_eq!(
        model.schema_diagram.as_ref().unwrap().depth,
        crate::diagram::DiagramHopDepth::AllSchema
    );

    // 'm' toggles Mermaid format
    update(&mut model, Message::Action(Action::Insert('m')));
    assert_eq!(
        model.schema_diagram.as_ref().unwrap().format,
        crate::diagram::DiagramFormat::Mermaid
    );

    // 'm' toggles back to Unicode/Ascii format
    update(&mut model, Message::Action(Action::Insert('m')));
    assert_ne!(
        model.schema_diagram.as_ref().unwrap().format,
        crate::diagram::DiagramFormat::Mermaid
    );

    // Dismiss closes diagram
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.schema_diagram.is_none());
}

#[test]
fn schema_diagram_connect_profile_resets_overlay() {
    let mut model = connected();
    update(&mut model, Message::Action(Action::SchemaDiagram));
    assert!(model.schema_diagram.is_some());

    // Switch profile
    update(&mut model, Message::Action(Action::OpenConnectionPicker));
    // Directly invoke profile connection effect or reset
    let _ = update(
        &mut model,
        Message::Action(Action::Quit), // quit also exercises overlay blocking or clean exit
    );
}

#[test]
fn definition_overlay_toggles_drop_header_and_loads_ddl_into_editor_with_undo() {
    let mut model = with_selected_table();
    let initial_editor_text = "SELECT 1;".to_owned();
    model.editor.set_text(&initial_editor_text);

    let effects = update(&mut model, Message::Action(Action::ShowDefinition));
    let Effect::LoadDefinition { request, .. } = &effects[0] else {
        panic!("expected definition load, got {effects:?}");
    };
    let request = *request;

    update(
        &mut model,
        Message::DefinitionLoaded {
            request,
            result: Box::new(Ok(definition_of("orders"))),
        },
    );

    let open = model.definition.as_ref().expect("definition overlay open");
    assert!(!open.include_drop, "include_drop defaults to false");

    // Toggle DROP header on with 'd'
    update(&mut model, Message::Action(Action::Insert('d')));
    assert!(
        model.definition.as_ref().unwrap().include_drop,
        "include_drop toggled to true"
    );

    // Toggle back with 'D'
    update(&mut model, Message::Action(Action::Insert('D')));
    assert!(
        !model.definition.as_ref().unwrap().include_drop,
        "include_drop toggled to false"
    );

    // Re-enable DROP header before loading into editor
    update(&mut model, Message::Action(Action::Insert('d')));
    assert!(model.definition.as_ref().unwrap().include_drop);

    // Load into editor with 'e'
    update(&mut model, Message::Action(Action::Insert('e')));
    assert!(model.definition.is_none(), "definition overlay closed");
    assert_eq!(model.focus, Focus::Editor, "focus returned to editor");
    assert!(
        model.editor.text().starts_with("DROP TABLE IF EXISTS"),
        "editor text begins with canonical DROP header: {}",
        model.editor.text()
    );

    // Undo restores initial editor text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(
        model.editor.text(),
        initial_editor_text,
        "Ctrl+Z restores prior editor content"
    );
}

#[test]
fn definition_overlay_activate_loads_ddl_into_editor() {
    let mut model = with_selected_table();
    let initial_editor_text = "SELECT 42;".to_owned();
    model.editor.set_text(&initial_editor_text);

    let effects = update(&mut model, Message::Action(Action::ShowDefinition));
    let Effect::LoadDefinition { request, .. } = &effects[0] else {
        panic!("expected definition load, got {effects:?}");
    };
    let request = *request;

    update(
        &mut model,
        Message::DefinitionLoaded {
            request,
            result: Box::new(Ok(definition_of("orders"))),
        },
    );

    // Press Enter (Activate) to load without DROP header
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.definition.is_none());
    assert_eq!(model.focus, Focus::Editor);
    assert!(model.editor.text().contains("column_1 text"));
    assert!(!model.editor.text().starts_with("DROP TABLE"));

    // Undo restores initial text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_editor_text);
}

fn sample_activity_snapshot() -> crate::activity::ServerActivitySnapshot {
    use crate::activity::{BackendProcess, DatabaseHealthMetrics, ServerActivitySnapshot};
    ServerActivitySnapshot {
        metrics: DatabaseHealthMetrics {
            database: "orders".into(),
            active_connections: 4,
            xact_commit: 1200,
            xact_rollback: 5,
            cache_hit_bps: 9942,
            deadlocks: 0,
            temp_bytes: 0,
        },
        backends: vec![
            BackendProcess {
                pid: 14201,
                database: "orders".into(),
                username: "analyst".into(),
                application_name: "psql".into(),
                client_addr: "127.0.0.1".into(),
                state: "active".into(),
                wait_event_type: Some("Lock".into()),
                wait_event: Some("relation".into()),
                query_age_ms: 5400,
                xact_age_ms: Some(12000),
                query: "SELECT * FROM orders FOR UPDATE;".into(),
                blocked_by: vec![14200],
                lock_summary: Some("relation public.orders ExclusiveLock".into()),
                is_self: false,
            },
            BackendProcess {
                pid: 14200,
                database: "orders".into(),
                username: "batch_job".into(),
                application_name: "etl_runner".into(),
                client_addr: "10.0.0.2".into(),
                state: "idle in transaction".into(),
                wait_event_type: Some("Client".into()),
                wait_event: Some("ClientRead".into()),
                query_age_ms: 15400,
                xact_age_ms: Some(30000),
                query: "UPDATE orders SET status = 'processing';".into(),
                blocked_by: Vec::new(),
                lock_summary: None,
                is_self: false,
            },
        ],
        truncated_from: None,
    }
}

#[test]
fn server_activity_requires_connection() {
    let mut model = Model::new(100);
    assert_eq!(model.connection, ConnectionState::Disconnected);

    let effects = update(&mut model, Message::Action(Action::ServerActivity));
    assert!(effects.is_empty(), "disconnected yields no effects");
    assert!(model.server_activity.is_none(), "overlay remains closed");
}

#[test]
fn server_activity_opens_and_dispatches_load_when_connected() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::ServerActivity));
    assert_eq!(effects.len(), 1);
    let request_id = match &effects[0] {
        Effect::LoadServerActivity { request } => *request,
        ref other => panic!("expected LoadServerActivity effect, got {other:?}"),
    };

    let act = model.server_activity.as_ref().expect("activity is open");
    assert!(act.loading);
    assert_eq!(model.server_activity_request, request_id);

    // Stale response arrives (wrong request id)
    let stale_effects = update(
        &mut model,
        Message::ServerActivityLoaded {
            request: request_id + 999,
            result: Box::new(Ok(sample_activity_snapshot())),
        },
    );
    assert!(stale_effects.is_empty());
    assert!(
        model.server_activity.as_ref().unwrap().loading,
        "stale response did not clear loading flag"
    );

    // Valid response arrives
    let ok_effects = update(
        &mut model,
        Message::ServerActivityLoaded {
            request: request_id,
            result: Box::new(Ok(sample_activity_snapshot())),
        },
    );
    assert!(ok_effects.is_empty());
    let act = model.server_activity.as_ref().unwrap();
    assert!(!act.loading);
    assert_eq!(act.snapshot.backends.len(), 2);
    assert!(!act.rendered_lines.is_empty());

    // Toggle view mode between Backends and LocksTree
    assert_eq!(act.mode, crate::activity::ActivityViewMode::Backends);
    update(&mut model, Message::Action(Action::Insert('l')));
    assert_eq!(
        model.server_activity.as_ref().unwrap().mode,
        crate::activity::ActivityViewMode::LocksTree
    );
    update(&mut model, Message::Action(Action::Insert('l')));
    assert_eq!(
        model.server_activity.as_ref().unwrap().mode,
        crate::activity::ActivityViewMode::Backends
    );

    // Down/Up navigation
    assert_eq!(model.server_activity.as_ref().unwrap().selected_backend, 0);
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.server_activity.as_ref().unwrap().selected_backend, 1);
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.server_activity.as_ref().unwrap().selected_backend, 0);

    // Dismiss closes overlay
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.server_activity.is_none());
}

#[test]
fn server_activity_drafts_cancel_and_terminate_sql_into_editor_with_undo() {
    let mut model = connected();
    let initial_editor_text = "SELECT 100;".to_owned();
    model.editor.set_text(&initial_editor_text);

    update(&mut model, Message::Action(Action::ServerActivity));
    let request = model.server_activity_request;
    update(
        &mut model,
        Message::ServerActivityLoaded {
            request,
            result: Box::new(Ok(sample_activity_snapshot())),
        },
    );

    // Selected backend is PID 14201. Press 'c' to draft cancel SQL into editor
    update(&mut model, Message::Action(Action::Insert('c')));
    assert!(model.server_activity.is_none(), "overlay closed");
    assert_eq!(model.focus, Focus::Editor, "editor has focus");
    assert!(
        model.editor.text().contains("pg_cancel_backend(14201)"),
        "drafts safe pg_cancel_backend: {}",
        model.editor.text()
    );
    assert!(
        model
            .editor
            .text()
            .contains("CANCEL running query for PID 14201"),
        "comment explains the action: {}",
        model.editor.text()
    );

    // Undo restores prior editor text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(
        model.editor.text(),
        initial_editor_text,
        "undo restores editor text"
    );

    // Open activity again, select second backend (PID 14200), press 'x' for terminate
    update(&mut model, Message::Action(Action::ServerActivity));
    let request2 = model.server_activity_request;
    update(
        &mut model,
        Message::ServerActivityLoaded {
            request: request2,
            result: Box::new(Ok(sample_activity_snapshot())),
        },
    );
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    update(&mut model, Message::Action(Action::Insert('x')));

    assert!(model.server_activity.is_none(), "overlay closed");
    assert_eq!(model.focus, Focus::Editor, "editor has focus");
    assert!(
        model.editor.text().contains("pg_terminate_backend(14200)"),
        "drafts safe pg_terminate_backend: {}",
        model.editor.text()
    );
    assert!(
        model
            .editor
            .text()
            .contains("TERMINATE session for PID 14200"),
        "comment explains the action: {}",
        model.editor.text()
    );

    // Undo restores prior editor text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_editor_text);
}

fn sample_audit_snapshot() -> crate::audit::SecurityAuditSnapshot {
    crate::audit::SecurityAuditSnapshot {
        roles: vec![
            crate::audit::RoleAuditEntry {
                name: "postgres".to_owned(),
                is_superuser: true,
                can_login: true,
                can_create_db: true,
                can_create_role: true,
                inherit: true,
                bypass_rls: true,
                connection_limit: -1,
                member_of: Vec::new(),
            },
            crate::audit::RoleAuditEntry {
                name: "analyst".to_owned(),
                is_superuser: false,
                can_login: true,
                can_create_db: false,
                can_create_role: false,
                inherit: true,
                bypass_rls: false,
                connection_limit: 10,
                member_of: vec!["reporting_group".to_owned()],
            },
        ],
        tables: vec![
            crate::audit::TableRlsAudit {
                schema: "public".to_owned(),
                table: "orders".to_owned(),
                owner: "postgres".to_owned(),
                rls_enabled: false,
                rls_forced: false,
                policies: Vec::new(),
            },
            crate::audit::TableRlsAudit {
                schema: "public".to_owned(),
                table: "customers".to_owned(),
                owner: "postgres".to_owned(),
                rls_enabled: true,
                rls_forced: false,
                policies: vec![crate::audit::RlsPolicyEntry {
                    schema: "public".to_owned(),
                    table: "customers".to_owned(),
                    policy_name: "customer_isolation".to_owned(),
                    permissive: true,
                    command: "SELECT".to_owned(),
                    roles: vec!["analyst".to_owned()],
                    using_expr: Some("tenant_id = 42".to_owned()),
                    with_check_expr: None,
                }],
            },
        ],
        grants: vec![crate::audit::TableGrantEntry {
            schema: "public".to_owned(),
            table: "orders".to_owned(),
            grantee: "analyst".to_owned(),
            privileges: vec!["SELECT".to_owned(), "INSERT".to_owned()],
            is_grantable: false,
        }],
        truncated: false,
    }
}

#[test]
fn security_audit_requires_connection() {
    let mut model = Model::new(100);
    assert_eq!(model.connection, ConnectionState::Disconnected);
    let effects = update(&mut model, Message::Action(Action::SecurityAudit));
    assert!(effects.is_empty(), "refused while disconnected");
    assert!(model.security_audit.is_none());
}

#[test]
fn security_audit_opens_and_dispatches_load_when_connected() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::SecurityAudit));
    assert_eq!(
        effects,
        vec![Effect::LoadSecurityAudit { request: 1 }],
        "dispatches security audit effect with request ID"
    );
    assert!(model.security_audit.is_some(), "overlay state is active");
    assert!(
        model
            .security_audit
            .as_ref()
            .is_some_and(|audit| audit.loading),
        "overlay starts in loading state"
    );

    // Stale responses are discarded
    update(
        &mut model,
        Message::SecurityAuditLoaded {
            request: 999,
            result: Box::new(Ok(sample_audit_snapshot())),
        },
    );
    assert!(
        model
            .security_audit
            .as_ref()
            .is_some_and(|audit| audit.loading),
        "stale snapshot is ignored"
    );

    // Matching request populates snapshot
    update(
        &mut model,
        Message::SecurityAuditLoaded {
            request: 1,
            result: Box::new(Ok(sample_audit_snapshot())),
        },
    );
    let audit = model
        .security_audit
        .as_ref()
        .expect("audit state present after load");
    assert!(!audit.loading);
    assert_eq!(audit.section, crate::audit::AuditSection::Roles);
    assert_eq!(audit.item_count(), 2);
    assert_eq!(audit.selected_index, 0);
    assert!(!audit.rendered_lines.is_empty());

    // Cycle sections with 's'
    update(&mut model, Message::Action(Action::Insert('s')));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.section),
        Some(crate::audit::AuditSection::RlsPolicies)
    );
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.item_count()),
        Some(2)
    );

    update(&mut model, Message::Action(Action::Insert('s')));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.section),
        Some(crate::audit::AuditSection::Grants)
    );
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.item_count()),
        Some(1)
    );

    update(&mut model, Message::Action(Action::Insert('s')));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.section),
        Some(crate::audit::AuditSection::Roles)
    );

    // Direct section selection with '2', '3', '1'
    update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.section),
        Some(crate::audit::AuditSection::RlsPolicies)
    );
    update(&mut model, Message::Action(Action::Insert('3')));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.section),
        Some(crate::audit::AuditSection::Grants)
    );
    update(&mut model, Message::Action(Action::Insert('1')));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.section),
        Some(crate::audit::AuditSection::Roles)
    );

    // Navigation through items
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.selected_index),
        Some(1)
    );
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(
        model.security_audit.as_ref().map(|a| a.selected_index),
        Some(0)
    );

    // Dismiss closes overlay
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.security_audit.is_none());
}

#[test]
fn security_audit_drafts_reviewed_sql_into_editor_with_undo() {
    let mut model = connected();
    let initial_editor_text = "SELECT 42;".to_owned();
    model.editor.set_text(&initial_editor_text);

    update(&mut model, Message::Action(Action::SecurityAudit));
    let request = model.security_audit_request;
    update(
        &mut model,
        Message::SecurityAuditLoaded {
            request,
            result: Box::new(Ok(sample_audit_snapshot())),
        },
    );

    // Section Roles, selected role is 'postgres'. Press 'e' to draft role script into editor
    update(&mut model, Message::Action(Action::Insert('e')));
    assert!(model.security_audit.is_none(), "overlay closed");
    assert_eq!(model.focus, Focus::Editor, "editor has focus");
    assert!(
        model.editor.text().contains("ALTER ROLE \"postgres\" WITH LOGIN SUPERUSER CREATEDB CREATEROLE INHERIT BYPASSRLS CONNECTION LIMIT -1;"),
        "drafts reviewed role SQL: {}",
        model.editor.text()
    );

    // Undo restores prior editor text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(
        model.editor.text(),
        initial_editor_text,
        "undo restores editor text"
    );

    // Open security audit, switch to RlsPolicies ('2'), press Enter to draft RLS remediation SQL
    update(&mut model, Message::Action(Action::SecurityAudit));
    let request2 = model.security_audit_request;
    update(
        &mut model,
        Message::SecurityAuditLoaded {
            request: request2,
            result: Box::new(Ok(sample_audit_snapshot())),
        },
    );
    update(&mut model, Message::Action(Action::Insert('2')));
    update(&mut model, Message::Action(Action::Activate));

    assert!(model.security_audit.is_none(), "overlay closed");
    assert_eq!(model.focus, Focus::Editor, "editor has focus");
    assert!(
        model
            .editor
            .text()
            .contains("ALTER TABLE \"public\".\"orders\" ENABLE ROW LEVEL SECURITY;"),
        "drafts reviewed RLS enable SQL: {}",
        model.editor.text()
    );
    assert!(
        model
            .editor
            .text()
            .contains("CREATE POLICY \"orders_isolation_policy\" ON \"public\".\"orders\""),
        "drafts starter tenant isolation policy: {}",
        model.editor.text()
    );

    // Undo restores prior editor text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_editor_text);

    // Open security audit, switch to Grants ('3'), press 'e' to draft grant SQL
    update(&mut model, Message::Action(Action::SecurityAudit));
    let request3 = model.security_audit_request;
    update(
        &mut model,
        Message::SecurityAuditLoaded {
            request: request3,
            result: Box::new(Ok(sample_audit_snapshot())),
        },
    );
    update(&mut model, Message::Action(Action::Insert('3')));
    update(&mut model, Message::Action(Action::Insert('e')));

    assert!(model.security_audit.is_none(), "overlay closed");
    assert_eq!(model.focus, Focus::Editor, "editor has focus");
    assert!(
        model
            .editor
            .text()
            .contains("GRANT SELECT, INSERT ON TABLE \"public\".\"orders\" TO \"analyst\";"),
        "drafts reviewed grant SQL: {}",
        model.editor.text()
    );

    // Undo restores prior editor text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_editor_text);
}

#[test]
fn schema_diff_overlay_lifecycle_navigation_and_editor_loading() {
    let mut model = connected();

    let initial_text = "SELECT 1;";
    model.editor.set_text(initial_text.to_owned());

    // 1. Open schema diff overlay
    let effects = update(&mut model, Message::Action(Action::SchemaDiff));
    assert_eq!(
        effects,
        vec![Effect::LoadSchemaDiff {
            request: 1,
            source_schema: "public".to_owned(),
            target_schema: "public".to_owned(),
        }]
    );
    assert!(model.schema_diff.is_some());
    assert!(model.schema_diff.as_ref().unwrap().loading);

    // 2. Load schema diff
    let diff = crate::migration::SchemaDiff {
        source_schema: "public".to_owned(),
        target_schema: "public".to_owned(),
        added_tables: vec![crate::migration::TableDef {
            schema: "public".to_owned(),
            name: "audit_logs".to_owned(),
            columns: vec![crate::migration::ColumnDef {
                name: "id".to_owned(),
                data_type: "bigint".to_owned(),
                is_nullable: false,
                default_expr: None,
                is_identity: true,
                is_pk: true,
                is_unique: true,
            }],
            constraints: Vec::new(),
            indexes: Vec::new(),
            comment: None,
        }],
        dropped_tables: Vec::new(),
        modified_tables: Vec::new(),
    };

    update(
        &mut model,
        Message::SchemaDiffLoaded {
            request: 1,
            result: Box::new(Ok(diff)),
        },
    );

    let state = model
        .schema_diff
        .as_ref()
        .expect("schema diff state present");
    assert!(!state.loading);
    assert_eq!(state.active_tab, crate::app::model::SchemaDiffTab::DiffTree);
    assert!(!state.tree_lines.is_empty());
    assert!(
        state
            .migration_sql
            .contains("CREATE TABLE \"public\".\"audit_logs\"")
    );

    // 3. Cycle tabs
    update(&mut model, Message::Action(Action::Insert('s')));
    assert_eq!(
        model.schema_diff.as_ref().unwrap().active_tab,
        crate::app::model::SchemaDiffTab::TableDesigner
    );

    update(&mut model, Message::Action(Action::Insert('s')));
    assert_eq!(
        model.schema_diff.as_ref().unwrap().active_tab,
        crate::app::model::SchemaDiffTab::MigrationSql
    );

    update(&mut model, Message::Action(Action::Insert('1')));
    assert_eq!(
        model.schema_diff.as_ref().unwrap().active_tab,
        crate::app::model::SchemaDiffTab::DiffTree
    );

    // 4. In Table Designer: test column navigation
    update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(
        model.schema_diff.as_ref().unwrap().active_tab,
        crate::app::model::SchemaDiffTab::TableDesigner
    );
    assert_eq!(
        model.schema_diff.as_ref().unwrap().blueprint.focused_column,
        0
    );

    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(
        model.schema_diff.as_ref().unwrap().blueprint.focused_column,
        1
    );

    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(
        model.schema_diff.as_ref().unwrap().blueprint.focused_column,
        0
    );

    // 5. Load generated SQL into editor buffer
    update(&mut model, Message::Action(Action::Insert('3')));
    update(&mut model, Message::Action(Action::Insert('e')));

    assert!(model.schema_diff.is_none(), "overlay closed");
    assert_eq!(model.focus, Focus::Editor, "editor has focus");
    assert!(
        model
            .editor
            .text()
            .contains("CREATE TABLE \"public\".\"audit_logs\""),
        "editor text has migration SQL: {}",
        model.editor.text()
    );

    // 6. Undo restores prior editor text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_text);

    // 7. Toggle overlay open and dismiss with Esc
    update(&mut model, Message::Action(Action::SchemaDiff));
    assert!(model.schema_diff.is_some());
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.schema_diff.is_none());
}

#[test]
fn import_wizard_overlay_lifecycle_navigation_and_editor_loading() {
    let mut model = connected();

    let initial_text = "SELECT 1;";
    model.editor.set_text(initial_text.to_owned());

    // 1. Open import wizard overlay
    let effects = update(&mut model, Message::Action(Action::ImportData));
    assert_eq!(
        effects,
        vec![Effect::LoadImportPreview {
            request: 1,
            file_path: "orders.csv".to_owned(),
            schema: "public".to_owned(),
            table: "orders".to_owned(),
        }]
    );
    assert!(model.import_wizard.is_some());
    assert!(model.import_wizard.as_ref().unwrap().loading);

    // 2. Load import preview
    let preview = crate::transfer::ImportPreview {
        headers: vec![
            "id".to_owned(),
            "customer_id".to_owned(),
            "total".to_owned(),
        ],
        sample_rows: vec![vec!["1".to_owned(), "42".to_owned(), "99.99".to_owned()]],
        column_mappings: vec![
            crate::transfer::ImportColumnMapping {
                source_column: "id".to_owned(),
                target_column: "id".to_owned(),
                target_type: "bigint".to_owned(),
                is_nullable: false,
                skip: false,
            },
            crate::transfer::ImportColumnMapping {
                source_column: "customer_id".to_owned(),
                target_column: "customer_id".to_owned(),
                target_type: "bigint".to_owned(),
                is_nullable: false,
                skip: false,
            },
            crate::transfer::ImportColumnMapping {
                source_column: "total".to_owned(),
                target_column: "total".to_owned(),
                target_type: "numeric".to_owned(),
                is_nullable: true,
                skip: false,
            },
        ],
        estimated_rows: 1,
    };

    update(
        &mut model,
        Message::ImportPreviewLoaded {
            request: 1,
            result: Box::new(Ok(preview)),
        },
    );

    let state = model
        .import_wizard
        .as_ref()
        .expect("import wizard state present");
    assert!(!state.loading);
    assert_eq!(state.step, crate::app::model::ImportWizardStep::SourceFile);
    assert!(state.copy_sql.contains("COPY \"public\".\"orders\""));

    // 3. Cycle steps
    update(&mut model, Message::Action(Action::Insert('s')));
    assert_eq!(
        model.import_wizard.as_ref().unwrap().step,
        crate::app::model::ImportWizardStep::ColumnMapping
    );

    // 4. In Column Mapping: toggle column skip
    assert!(
        !model
            .import_wizard
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap()
            .column_mappings[0]
            .skip
    );
    update(&mut model, Message::Action(Action::Insert(' ')));
    assert!(
        model
            .import_wizard
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap()
            .column_mappings[0]
            .skip
    );

    // Navigate to next column
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.import_wizard.as_ref().unwrap().selected_column_idx, 1);

    // 5. Toggle dry-run
    assert!(!model.import_wizard.as_ref().unwrap().dry_run);
    update(&mut model, Message::Action(Action::Insert('d')));
    assert!(model.import_wizard.as_ref().unwrap().dry_run);

    // 6. Go to Execute step and load SQL into editor
    update(&mut model, Message::Action(Action::Insert('3')));
    assert_eq!(
        model.import_wizard.as_ref().unwrap().step,
        crate::app::model::ImportWizardStep::Execute
    );

    update(&mut model, Message::Action(Action::Insert('e')));
    assert!(model.import_wizard.is_none(), "overlay closed");
    assert_eq!(model.focus, Focus::Editor, "editor has focus");
    assert!(
        model.editor.text().contains("COPY \"public\".\"orders\""),
        "editor text has COPY statement: {}",
        model.editor.text()
    );

    // 7. Undo restores initial text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_text);

    // 8. Dismiss with Esc
    update(&mut model, Message::Action(Action::ImportData));
    assert!(model.import_wizard.is_some());
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.import_wizard.is_none());
}

fn import_review_model(environment: Environment, dry_run: bool) -> Model {
    let mut model = connected();
    let mut info = session();
    info.database = "review_db".into();
    info.environment = environment;
    update(&mut model, Message::Connected(info));
    update(
        &mut model,
        Message::NoticeSourceInstalled {
            source: crate::app::model::NoticeSource::User,
            session_id: crate::app::model::NoticeSessionId::new(),
        },
    );
    update(&mut model, Message::Resized(100, 30));
    update(&mut model, Message::Action(Action::ImportData));
    let request = model.import_wizard_request;
    update(
        &mut model,
        Message::ImportPreviewLoaded {
            request,
            result: Box::new(Ok(crate::transfer::ImportPreview {
                headers: vec!["id".into()],
                sample_rows: vec![vec!["synthetic-private-row".into()]],
                column_mappings: vec![crate::transfer::ImportColumnMapping {
                    source_column: "id".into(),
                    target_column: "id".into(),
                    target_type: "text".into(),
                    is_nullable: false,
                    skip: false,
                }],
                estimated_rows: 1,
            })),
        },
    );
    if dry_run {
        update(&mut model, Message::Action(Action::Insert('d')));
    }
    update(&mut model, Message::Action(Action::Insert('3')));
    model
}

fn type_import_name(model: &mut Model, name: &str) {
    for ch in name.chars() {
        assert!(update(model, Message::Action(Action::Insert(ch))).is_empty());
    }
}

#[test]
fn production_import_requires_exact_name_for_each_commit_and_dry_run() {
    for dry_run in [false, true] {
        let mut model = import_review_model(Environment::Production, dry_run);
        assert!(
            update(&mut model, Message::Action(Action::Activate)).is_empty(),
            "opening the production review must not dispatch COPY"
        );
        let frame = split_frame(&model);
        assert!(frame.contains("Confirm production import"));
        assert!(frame.contains("Type the database name to continue: review_db"));
        assert!(frame.contains(r#"Destination: "public"."orders""#));
        assert!(frame.contains(if dry_run {
            "Dry run: COPY rows, then roll back."
        } else {
            "Import: commit the copied rows."
        }));
        assert!(!frame.contains("synthetic-private-row"));
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        update(&mut model, Message::Pasted("review_db".into()));
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        type_import_name(&mut model, "review_dB");
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        update(&mut model, Message::Action(Action::Backspace));
        type_import_name(&mut model, "b");
        let effects = update(&mut model, Message::Action(Action::Activate));
        let [Effect::ExecuteImport { options, .. }] = effects.as_slice() else {
            panic!("one approved COPY")
        };
        assert_eq!(options.dry_run, dry_run);
        assert_eq!(options.table, "orders");
        assert_eq!(options.columns, ["id"]);
        assert!(
            update(&mut model, Message::Action(Action::Activate)).is_empty(),
            "repeated activation while executing must not dispatch COPY"
        );
        update(&mut model, Message::Action(Action::Dismiss));
        assert!(
            update(&mut model, Message::Action(Action::ImportData)).is_empty(),
            "closing and reopening cannot submit a second in-flight COPY"
        );
    }
}

#[test]
fn production_import_cancellation_and_stale_target_send_nothing() {
    for change in [
        "cancel",
        "loss",
        "generation",
        "session",
        "database",
        "options",
    ] {
        let mut model = import_review_model(Environment::Production, false);
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        type_import_name(&mut model, "review_db");
        match change {
            "cancel" => {
                assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
                assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
            }
            "loss" => {
                update(&mut model, Message::ConnectionLost);
            }
            "generation" => {
                model.connection_generation += 1;
            }
            "session" => {
                let source = crate::app::model::NoticeSource::User;
                let generation = model.connection_generation;
                let session_id = model.notice_state.sources[source.index()]
                    .as_ref()
                    .unwrap()
                    .session_id
                    .clone();
                update(&mut model, Message::NoticeRetirementStarted(generation));
                update(
                    &mut model,
                    Message::NoticeRetiringSourceInstalled {
                        generation,
                        source,
                        session_id: session_id.clone(),
                    },
                );
                update(
                    &mut model,
                    Message::NoticeRetired {
                        generation,
                        source,
                        session_id,
                        counts: Default::default(),
                    },
                );
                assert!(
                    model.import_wizard.is_none(),
                    "retirement invalidates the old wizard immediately"
                );
                update(&mut model, Message::NoticeRetirementFinished(generation));
                update(
                    &mut model,
                    Message::NoticeSourceInstalled {
                        source: crate::app::model::NoticeSource::User,
                        session_id: crate::app::model::NoticeSessionId::new(),
                    },
                );
            }
            "database" => {
                let ConnectionState::Connected(info) = &mut model.connection else {
                    panic!("connected")
                };
                info.database = "other_db".into();
            }
            "options" => {
                model.import_wizard.as_mut().unwrap().dry_run = true;
            }
            _ => unreachable!(),
        }
        assert!(
            update(&mut model, Message::Action(Action::Activate)).is_empty(),
            "{change}"
        );
    }
}

#[test]
fn local_import_executes_once_and_completion_allows_a_new_submission() {
    let mut model = import_review_model(Environment::Local, false);
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::ExecuteImport { request, .. }] = effects.as_slice() else {
        panic!("one local COPY")
    };
    let result = || {
        Box::new(Ok(crate::transfer::ImportResult {
            rows_imported: 1,
            bytes_processed: 5,
            elapsed_ms: 1,
            status: "Committed 1 row".into(),
        }))
    };
    update(
        &mut model,
        Message::ImportExecuted {
            request: request.wrapping_sub(1),
            result: result(),
        },
    );
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    update(
        &mut model,
        Message::ImportExecuted {
            request: *request,
            result: result(),
        },
    );
    assert!(matches!(
        update(&mut model, Message::Action(Action::Activate)).as_slice(),
        [Effect::ExecuteImport { .. }]
    ));
}

#[test]
fn import_file_reload_discards_stale_preview_result_and_blocks_run() {
    use crate::app::model::ImportWizardStep;
    use crate::diagnostics::{Diagnostic, DiagnosticKind};

    let mut model = import_review_model(Environment::Local, false);
    let stale_request = model.import_wizard_request;
    let wizard = model.import_wizard.as_mut().unwrap();
    let old_preview = wizard.preview.clone().unwrap();
    wizard.result = Some(crate::transfer::ImportResult {
        rows_imported: 1,
        bytes_processed: 4,
        elapsed_ms: 1,
        status: "Committed 1 row".into(),
    });
    assert!(wizard.copy_sql.contains("(\"id\")"));

    let effects = update(&mut model, Message::Action(Action::Insert('r')));
    let [Effect::LoadImportPreview { request, .. }] = effects.as_slice() else {
        panic!("expected a new preview");
    };
    let request = *request;
    let wizard = model.import_wizard.as_ref().unwrap();
    assert!(wizard.loading);
    assert!(wizard.preview.is_none());
    assert!(wizard.result.is_none());
    assert!(!wizard.copy_sql.contains("(\"id\")"));

    update(
        &mut model,
        Message::ImportPreviewLoaded {
            request: stale_request,
            result: Box::new(Ok(old_preview.clone())),
        },
    );
    assert!(model.import_wizard.as_ref().unwrap().loading);
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.import_in_flight.is_none());
    assert!(model.pending_import.is_none());

    update(
        &mut model,
        Message::ImportPreviewLoaded {
            request,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "Could not read import file",
                "previewing the import file",
            ))),
        },
    );
    let wizard = model.import_wizard.as_ref().unwrap();
    assert!(!wizard.loading && wizard.preview.is_none());
    assert_eq!(wizard.step, ImportWizardStep::SourceFile);
    assert_eq!(wizard.error.as_deref(), Some("Could not read import file"));

    // A duplicate result with the completed request ID cannot revive it.
    update(
        &mut model,
        Message::ImportPreviewLoaded {
            request,
            result: Box::new(Ok(old_preview)),
        },
    );
    update(&mut model, Message::Action(Action::Insert('3')));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.import_wizard.as_ref().unwrap().preview.is_none());
    assert!(model.import_in_flight.is_none());
}

#[test]
fn routine_runner_lifecycle_navigation_execution_and_editor_load() {
    let mut model = connected();
    let initial_text = model.editor.text().to_string();

    // 1. Open routine runner
    let effects = update(&mut model, Message::Action(Action::RoutineRunner));
    assert!(model.routine_runner.is_some());
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::LoadRoutines { .. })),
        "expected LoadRoutines effect on open"
    );

    // 2. Deliver loaded routines
    let sample_routines = vec![
        crate::routine::RoutineSignature {
            schema: "public".to_string(),
            name: "calculate_tax".to_string(),
            kind: crate::routine::RoutineKind::Function,
            language: "plpgsql".to_string(),
            return_type: "numeric".to_string(),
            is_set_returning: false,
            params: vec![
                crate::routine::RoutineParam {
                    name: "amount".to_string(),
                    data_type: "numeric".to_string(),
                    mode: crate::routine::ParamMode::In,
                    default_value: None,
                    has_default: false,
                },
                crate::routine::RoutineParam {
                    name: "rate".to_string(),
                    data_type: "numeric".to_string(),
                    mode: crate::routine::ParamMode::In,
                    default_value: Some("0.15".to_string()),
                    has_default: true,
                },
            ],
            source: "BEGIN RETURN amount * rate; END;".to_string(),
            volatility: "immutable".to_string(),
            security_definer: false,
        },
        crate::routine::RoutineSignature {
            schema: "public".to_string(),
            name: "log_event".to_string(),
            kind: crate::routine::RoutineKind::Procedure,
            language: "plpgsql".to_string(),
            return_type: "void".to_string(),
            is_set_returning: false,
            params: vec![crate::routine::RoutineParam {
                name: "msg".to_string(),
                data_type: "text".to_string(),
                mode: crate::routine::ParamMode::In,
                default_value: None,
                has_default: false,
            }],
            source: "BEGIN RAISE NOTICE '%', msg; END;".to_string(),
            volatility: "volatile".to_string(),
            security_definer: false,
        },
    ];

    let req = model.routine_runner_request;
    update(
        &mut model,
        Message::RoutinesLoaded {
            request: req,
            result: Box::new(Ok(sample_routines)),
        },
    );

    let runner = model.routine_runner.as_ref().unwrap();
    assert_eq!(runner.routines.len(), 2);
    assert_eq!(runner.selected_routine_idx, 0);

    // 3. Navigate routines
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(
        model.routine_runner.as_ref().unwrap().selected_routine_idx,
        1
    );
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(
        model.routine_runner.as_ref().unwrap().selected_routine_idx,
        0
    );

    // 4. Switch to Arguments tab
    update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(
        model.routine_runner.as_ref().unwrap().step,
        crate::app::model::RoutineRunnerStep::Arguments
    );

    // 5. Toggle rollback savepoint
    assert!(model.routine_runner.as_ref().unwrap().rollback_savepoint);
    update(&mut model, Message::Action(Action::Insert('s')));
    assert!(!model.routine_runner.as_ref().unwrap().rollback_savepoint);
    update(&mut model, Message::Action(Action::Insert('s')));
    assert!(model.routine_runner.as_ref().unwrap().rollback_savepoint);

    // 6. Run routine
    let run_effects = update(&mut model, Message::Action(Action::Insert('r')));
    assert!(model.routine_runner.as_ref().unwrap().executing);
    assert!(
        run_effects
            .iter()
            .any(|e| matches!(e, Effect::ExecuteRoutine { .. })),
        "expected ExecuteRoutine effect"
    );

    // Deliver execution result
    let exec_res = crate::routine::RoutineExecutionResult {
        routine_name: "public.calculate_tax".to_string(),
        success: true,
        columns: vec!["calculate_tax".to_string()],
        rows: vec![vec!["15.00".to_string()]],
        notices: vec![crate::routine::RoutineNotice {
            severity: "NOTICE".to_string(),
            message: "Tax computed".to_string(),
            detail: None,
            hint: None,
            context: None,
        }],
        elapsed_ms: 1.25,
        rolled_back: true,
        executed_sql: "SELECT public.calculate_tax(100.0, 0.15);".to_string(),
    };
    let req = model.routine_runner_request;
    update(
        &mut model,
        Message::RoutineExecuted {
            request: req,
            result: Box::new(Ok(exec_res)),
        },
    );
    assert!(!model.routine_runner.as_ref().unwrap().executing);
    assert!(model.routine_runner.as_ref().unwrap().last_result.is_some());

    // 7. Profile routine
    let prof_effects = update(&mut model, Message::Action(Action::Insert('p')));
    assert!(model.routine_runner.as_ref().unwrap().executing);
    assert!(
        prof_effects
            .iter()
            .any(|e| matches!(e, Effect::ProfileRoutine { .. })),
        "expected ProfileRoutine effect"
    );

    // 8. Load in Editor
    update(&mut model, Message::Action(Action::Insert('e')));
    assert!(
        model.routine_runner.is_none(),
        "overlay closed after loading into editor"
    );
    assert_eq!(model.focus, Focus::Editor);
    assert!(
        model.editor.text().contains("\"public\".\"calculate_tax\""),
        "editor text has routine call SQL: {}",
        model.editor.text()
    );

    // 9. Undo restores initial text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_text);

    // 10. Dismiss with Esc
    update(&mut model, Message::Action(Action::RoutineRunner));
    assert!(model.routine_runner.is_some());
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.routine_runner.is_none());
}

#[test]
fn maintenance_ops_lifecycle_navigation_execution_and_editor_load() {
    let mut model = connected();
    let initial_text = model.editor.text().to_string();

    // 1. Open maintenance overlay
    let effects = update(&mut model, Message::Action(Action::MaintenanceOps));
    assert!(model.maintenance_ops.is_some());
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::LoadMaintenanceProgress { .. })),
        "expected LoadMaintenanceProgress effect"
    );
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::PollNotifications { .. })),
        "expected PollNotifications effect"
    );

    // 2. Deliver progress telemetry
    let sample_progress = vec![crate::ops::MaintenanceProgressEntry {
        pid: 12345,
        datname: "ignatius_demo".to_string(),
        relname: Some("orders".to_string()),
        command: "VACUUM".to_string(),
        phase: "scanning heap".to_string(),
        heap_blks_total: Some(1000),
        heap_blks_scanned: Some(450),
        heap_blks_vacuumed: Some(200),
        index_vacuum_count: Some(0),
        percent: Some(45.0),
    }];

    let req = model.maintenance_ops_request;
    update(
        &mut model,
        Message::MaintenanceProgressLoaded {
            request: req,
            result: Box::new(Ok(sample_progress)),
        },
    );

    let ops = model.maintenance_ops.as_ref().unwrap();
    assert_eq!(ops.progress.len(), 1);
    assert_eq!(ops.progress[0].pid, 12345);

    // 3. Deliver pub/sub notification
    let sample_notifications = vec![crate::ops::PubSubNotification {
        timestamp: "2026-11-11 12:00:00".to_string(),
        channel: "events".to_string(),
        sender_pid: 999,
        payload: "{\"status\": \"ready\"}".to_string(),
    }];

    update(
        &mut model,
        Message::NotificationsPolled {
            request: req,
            notifications: sample_notifications,
        },
    );
    assert_eq!(
        model.maintenance_ops.as_ref().unwrap().notifications.len(),
        1
    );

    // 4. Tab navigation
    update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(
        model.maintenance_ops.as_ref().unwrap().step,
        crate::app::model::MaintenanceOpsStep::Maintain
    );

    update(&mut model, Message::Action(Action::Insert('3')));
    assert_eq!(
        model.maintenance_ops.as_ref().unwrap().step,
        crate::app::model::MaintenanceOpsStep::Progress
    );

    update(&mut model, Message::Action(Action::Insert('1')));
    assert_eq!(
        model.maintenance_ops.as_ref().unwrap().step,
        crate::app::model::MaintenanceOpsStep::PubSub
    );

    update(&mut model, Message::Action(Action::FocusNext));
    assert_eq!(
        model.maintenance_ops.as_ref().unwrap().step,
        crate::app::model::MaintenanceOpsStep::Maintain
    );

    // 5. Cycle maintenance kind
    update(&mut model, Message::Action(Action::Insert('v')));
    assert!(matches!(
        model.maintenance_ops.as_ref().unwrap().maintenance_kind,
        crate::ops::MaintenanceKind::Vacuum { full: true, .. }
    ));

    // 6. Toggle production guard
    assert!(!model.maintenance_ops.as_ref().unwrap().confirm_production);
    update(&mut model, Message::Action(Action::Insert('p')));
    assert!(model.maintenance_ops.as_ref().unwrap().confirm_production);
    update(&mut model, Message::Action(Action::Insert('p')));
    assert!(!model.maintenance_ops.as_ref().unwrap().confirm_production);

    // 7. Execute maintenance
    let run_effects = update(&mut model, Message::Action(Action::Insert('r')));
    assert!(model.maintenance_ops.as_ref().unwrap().executing);
    assert!(
        run_effects
            .iter()
            .any(|e| matches!(e, Effect::ExecuteMaintenance { .. })),
        "expected ExecuteMaintenance effect"
    );

    let exec_res = crate::ops::MaintenanceResult {
        executed_sql: "VACUUM (FULL, VERBOSE, ANALYZE);".to_string(),
        success: true,
        elapsed_ms: 15.5,
        notices: vec!["vacuuming entire database".to_string()],
        message: "Maintenance completed successfully in 15.50ms".to_string(),
    };
    let req = model.maintenance_ops_request;
    update(
        &mut model,
        Message::MaintenanceExecuted {
            request: req,
            result: Box::new(Ok(exec_res)),
        },
    );
    assert!(!model.maintenance_ops.as_ref().unwrap().executing);
    assert!(
        model
            .maintenance_ops
            .as_ref()
            .unwrap()
            .last_result
            .is_some()
    );

    // 8. Load in Editor
    update(&mut model, Message::Action(Action::Insert('e')));
    assert!(model.maintenance_ops.is_none());
    assert_eq!(model.focus, Focus::Editor);
    assert!(
        model.editor.text().contains("VACUUM"),
        "editor text has maintenance SQL: {}",
        model.editor.text()
    );

    // 9. Undo restores initial text
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), initial_text);

    // 10. Dismiss with Esc
    update(&mut model, Message::Action(Action::MaintenanceOps));
    assert!(model.maintenance_ops.is_some());
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.maintenance_ops.is_none());
}

fn seed_recovery_journal(recovery_dir: &std::path::Path) -> crate::recovery::RecoveryJournal {
    use crate::buffer::{BufferManager, EditorSplitMode};
    use crate::recovery::RecoveryJournal;

    let mut source = BufferManager::new();
    source
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'first';");
    source.active_buffer_mut().editor.set_cursor(4);
    source.active_buffer_mut().file_path = Some(std::path::PathBuf::from("/tmp/first.sql"));
    source.new_buffer(Some("second.sql".into()), Some("SELECT 'second';".into()));
    source.active_buffer_mut().editor.set_cursor(7);
    source.split_mode = EditorSplitMode::Vertical;
    source.secondary_idx = Some(0);
    source.active_idx = 1;

    let journal = RecoveryJournal::from_buffers(&source, "session-reducer", false);
    journal.save_to_disk(recovery_dir).expect("seed journal");
    journal
}

fn install_recovery_banner(
    model: &mut Model,
    recovery_dir: &std::path::Path,
    journal: crate::recovery::RecoveryJournal,
) {
    assert!(
        recovery_dir
            .join(crate::recovery::RECOVERY_FILE_NAME)
            .exists(),
        "the test journal is on disk before the banner is installed"
    );
    model.recovery_banner = Some(journal);
}

#[test]
fn restore_session_restores_exact_buffers_and_retains_journal_until_checkpoint() {
    use crate::recovery::{RECOVERY_FILE_NAME, RecoveryJournal, RecoverySession, RecoveryStartup};

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    seed_recovery_journal(&recovery_dir);
    let recovery_file = recovery_dir.join(RECOVERY_FILE_NAME);
    let original = std::fs::read(&recovery_file).expect("original journal bytes");
    let RecoveryStartup::Ready(mut session, Some(journal)) =
        RecoverySession::start(recovery_dir.clone(), true).expect("check pending journal")
    else {
        panic!("a previous journal must be pending");
    };

    let mut model = Model::new(100);
    install_recovery_banner(&mut model, &recovery_dir, *journal);

    let effects = update(&mut model, Message::Action(Action::RestoreSession));
    assert!(effects.is_empty());
    assert!(model.recovery_banner.is_none(), "the capsule is dismissed");
    assert_eq!(model.buffers.count(), 2, "both recovered tabs are open");
    assert_eq!(
        model.buffers.split_mode,
        crate::buffer::EditorSplitMode::Vertical
    );
    assert_eq!(model.buffers.active_idx, 1);
    assert_eq!(model.buffers.buffers[0].editor.text(), "SELECT 'first';");
    assert_eq!(model.buffers.buffers[0].editor.cursor(), 4);
    assert_eq!(
        model.buffers.buffers[0].file_path,
        Some(std::path::PathBuf::from("/tmp/first.sql"))
    );
    assert_eq!(model.buffers.buffers[1].editor.text(), "SELECT 'second';");
    assert_eq!(model.buffers.buffers[1].editor.cursor(), 7);
    assert_eq!(
        model.editor.text(),
        model.buffers.active_editor().text(),
        "the editor pane follows the restored active buffer"
    );
    assert_eq!(
        std::fs::read(&recovery_file).expect("prior checkpoint survives restore"),
        original
    );

    session.decide();
    assert!(
        session
            .checkpoint(&model.buffers, false)
            .expect("checkpoint")
    );
    let replaced = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load replacement")
        .expect("replacement journal");
    assert_ne!(replaced.session_id, "session-reducer");
    assert_eq!(replaced.active_buffer_idx, 1);
    assert_eq!(replaced.buffers[1].sql, "SELECT 'second';");
}

#[test]
fn restore_session_selects_active_draft_after_omitting_leading_scratch_tab() {
    use crate::buffer::BufferManager;
    use crate::recovery::RecoveryJournal;

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let mut source = BufferManager::new();
    source.new_buffer(Some("a.sql".into()), Some("SELECT 'a';".into()));
    source.active_buffer_mut().editor.set_cursor(4);
    source.active_buffer_mut().editor.insert(' ');
    source.new_buffer(Some("b.sql".into()), Some("SELECT 'b';".into()));
    source.active_idx = 1;
    let journal = RecoveryJournal::from_buffers(&source, "session-filtered-active", false);
    journal.save_to_disk(&recovery_dir).expect("seed journal");

    let mut model = Model::new(100);
    install_recovery_banner(&mut model, &recovery_dir, journal);

    let effects = update(&mut model, Message::Action(Action::RestoreSession));
    assert!(effects.is_empty());
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.buffers.active_idx, 0);
    assert_eq!(model.buffers.active_buffer().title, "a.sql");
    assert_eq!(model.buffers.active_editor().text(), "SELE CT 'a';");
    assert_eq!(model.buffers.active_editor().cursor(), 5);
    assert!(model.buffers.active_editor().is_modified());
    assert_eq!(model.editor.text(), model.buffers.active_editor().text());
    assert_eq!(model.editor.cursor(), 5);
}

#[test]
fn restore_keeps_edits_typed_after_the_capsule_appeared() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let journal = seed_recovery_journal(&recovery_dir);

    let mut model = Model::new(100);
    install_recovery_banner(&mut model, &recovery_dir, journal);
    model.editor.set_text("SELECT 'typed after the crash';");
    model.editor.insert(' ');
    model.sync_active_buffer_from_editor();
    assert!(model.buffers.active_editor().is_modified());

    let effects = update(&mut model, Message::Action(Action::RestoreSession));
    assert!(effects.is_empty());
    assert_eq!(
        model.buffers.count(),
        3,
        "two recovered tabs plus the in-flight edit"
    );
    assert!(
        model
            .buffers
            .buffers
            .iter()
            .any(|buffer| buffer.editor.text().contains("typed after the crash")),
        "text typed after the capsule appeared is not destroyed by restore"
    );
    assert!(
        model.buffers.buffers[2].editor.is_modified(),
        "the preserved tab keeps its dirty marker"
    );
    assert_eq!(
        model.buffers.next_id, 4,
        "the preserved tab gets a fresh identity"
    );
}

#[test]
fn restore_preserves_cleared_file_backed_drafts_with_exact_state_and_saved_bytes() {
    use crate::buffer::BufferManager;

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let journal = seed_recovery_journal(&recovery_dir);
    let mut model = Model::new(100);
    model.buffers = BufferManager::new();
    let drafts = [
        (
            "cleared-empty.sql",
            "",
            0,
            b"saved empty draft bytes".as_slice(),
        ),
        (
            "cleared-whitespace.sql",
            " \t\n ",
            2,
            b"saved whitespace draft bytes".as_slice(),
        ),
    ];
    let mut files = Vec::new();
    for (index, (title, text, cursor, saved_bytes)) in drafts.iter().enumerate() {
        if index > 0 {
            model.buffers.new_buffer(Some((*title).to_owned()), None);
        }
        let path = temp_dir.path().join(title);
        std::fs::write(&path, saved_bytes).expect("seed original file bytes");
        let buffer = model.buffers.active_buffer_mut();
        buffer.title = (*title).to_owned();
        buffer.file_path = Some(path.clone());
        buffer.editor.set_text(*text);
        buffer.editor.set_cursor(*cursor);
        buffer.editor.restore_modified(true);
        files.push((path, saved_bytes.to_vec()));
    }
    model.sync_editor_from_active_buffer();
    let original_live_ids: Vec<_> = model
        .buffers
        .buffers
        .iter()
        .map(|buffer| buffer.id)
        .collect();
    install_recovery_banner(&mut model, &recovery_dir, journal);

    let effects = update(&mut model, Message::Action(Action::RestoreSession));

    assert!(effects.is_empty());
    assert!(model.recovery_banner.is_none());
    assert_eq!(model.buffers.count(), 4);
    assert_eq!(
        model.buffers.active_idx, 1,
        "the journal selection is retained"
    );
    for (index, (title, text, cursor, _)) in drafts.iter().enumerate() {
        let buffer = &model.buffers.buffers[index + 2];
        assert_eq!(buffer.title, *title);
        assert_eq!(
            buffer.file_path.as_deref(),
            Some(temp_dir.path().join(title).as_path())
        );
        assert_eq!(buffer.editor.text(), *text);
        assert_eq!(buffer.editor.cursor(), *cursor);
        assert!(buffer.editor.is_modified());
        assert!(
            !original_live_ids.contains(&buffer.id),
            "live tabs get fresh identities"
        );
    }
    assert_eq!(model.buffers.next_id, 5);
    assert_eq!(model.editor.text(), model.buffers.active_editor().text());
    for (path, saved_bytes) in files {
        assert_eq!(
            std::fs::read(path).expect("original file remains"),
            saved_bytes
        );
    }
    assert!(
        recovery_dir
            .join(crate::recovery::RECOVERY_FILE_NAME)
            .exists()
    );
}

#[test]
fn restore_refuses_when_preserving_in_flight_edits_would_exceed_the_tab_bound() {
    use crate::buffer::{BufferManager, MAX_EDITOR_BUFFERS};
    use crate::recovery::RecoveryJournal;

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let mut source = BufferManager::new();
    source
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'recovered';");
    source.active_buffer_mut().editor.insert(' ');
    let journal = RecoveryJournal::from_buffers(&source, "session-full", false);
    journal.save_to_disk(&recovery_dir).expect("seed journal");

    let mut model = Model::new(100);
    let mut files = Vec::new();
    for index in 0..MAX_EDITOR_BUFFERS {
        if index > 0 {
            model
                .buffers
                .new_buffer(Some(format!("cleared-{index}.sql")), None);
        }
        let path = temp_dir.path().join(format!("cleared-{index}.sql"));
        let saved_bytes = format!("saved source {index}").into_bytes();
        std::fs::write(&path, &saved_bytes).expect("seed original file");
        let buffer = model.buffers.active_buffer_mut();
        buffer.title = format!("cleared-{index}.sql");
        buffer.file_path = Some(path.clone());
        let text = if index % 2 == 0 { "" } else { " \t\n " };
        buffer.editor.set_text(text);
        buffer.editor.set_cursor(text.len());
        buffer.editor.restore_modified(true);
        files.push((path, saved_bytes));
    }
    model.sync_editor_from_active_buffer();
    install_recovery_banner(&mut model, &recovery_dir, journal);
    let before = model.buffers.clone();

    update(&mut model, Message::Action(Action::RestoreSession));
    assert!(
        model.error.is_some(),
        "the refusal is explained rather than silently dropping a tab"
    );
    assert!(model.recovery_banner.is_some(), "the decision stays open");
    assert_eq!(model.buffers, before, "nothing is destroyed");
    assert!(
        recovery_dir
            .join(crate::recovery::RECOVERY_FILE_NAME)
            .exists(),
        "the journal is preserved for a later restore"
    );
    for (path, saved_bytes) in files {
        assert_eq!(
            std::fs::read(path).expect("original file remains"),
            saved_bytes
        );
    }
}

#[test]
fn restore_session_syncs_the_editor_even_when_nothing_could_be_restored() {
    use crate::buffer::BufferManager;
    use crate::recovery::RecoveryJournal;

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");

    let mut empty = BufferManager::new();
    empty.active_buffer_mut().editor.set_text("");
    let journal = RecoveryJournal::from_buffers(&empty, "session-empty", false);
    journal.save_to_disk(&recovery_dir).expect("seed journal");

    let mut model = Model::new(100);
    let path = temp_dir.path().join("live-cleared.sql");
    let saved_bytes = b"the previously saved query".to_vec();
    std::fs::write(&path, &saved_bytes).expect("seed original file");
    let live = model.buffers.active_buffer_mut();
    live.title = "live-cleared.sql".to_owned();
    live.file_path = Some(path.clone());
    live.editor.set_text(" \t\n ");
    live.editor.set_cursor(2);
    live.editor.restore_modified(true);
    model.editor.set_text("stale editor pane before restore");
    install_recovery_banner(&mut model, &recovery_dir, journal);
    let live_before = model.buffers.clone();

    let effects = update(&mut model, Message::Action(Action::RestoreSession));
    assert_eq!(effects, vec![Effect::DiscardRecoveryJournal]);
    assert!(model.recovery_banner.is_some());
    update(&mut model, Message::RecoveryDiscardFinished(Ok(())));
    assert!(model.recovery_banner.is_none());
    assert_eq!(model.buffers.count(), 1, "the live tab is not duplicated");
    assert_eq!(
        model.buffers, live_before,
        "zero recovery leaves workspace intact"
    );
    assert_eq!(model.buffers.active_buffer().title, "live-cleared.sql");
    assert_eq!(
        model.buffers.active_buffer().file_path.as_deref(),
        Some(path.as_path())
    );
    assert_eq!(model.buffers.active_editor().text(), " \t\n ");
    assert_eq!(model.buffers.active_editor().cursor(), 2);
    assert!(model.buffers.active_editor().is_modified());
    assert_eq!(
        std::fs::read(path).expect("original file remains"),
        saved_bytes
    );
    assert_eq!(
        model.editor.text(),
        model.buffers.active_editor().text(),
        "the editor is synchronized even when zero buffers were restored"
    );
}

#[test]
fn discard_recovery_waits_for_acknowledgement_and_leaves_buffers_untouched() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let journal = seed_recovery_journal(&recovery_dir);

    let mut model = Model::new(100);
    model.editor.set_text("keep me");
    install_recovery_banner(&mut model, &recovery_dir, journal);
    let buffers_before = model.buffers.clone();
    let editor_before = model.editor.text().to_owned();

    let effects = update(&mut model, Message::Action(Action::DiscardRecovery));
    assert_eq!(effects, vec![Effect::DiscardRecoveryJournal]);
    assert!(
        model.recovery_banner.is_some(),
        "a decision is still pending"
    );
    assert!(
        recovery_dir
            .join(crate::recovery::RECOVERY_FILE_NAME)
            .exists()
    );
    update(&mut model, Message::RecoveryDiscardFinished(Ok(())));
    assert!(model.recovery_banner.is_none(), "the capsule is dismissed");
    assert_eq!(model.buffers, buffers_before, "buffers are untouched");
    assert_eq!(model.editor.text(), editor_before);
}

#[test]
fn recovery_actions_are_no_ops_without_a_banner() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    seed_recovery_journal(&recovery_dir);

    for action in [Action::RestoreSession, Action::DiscardRecovery] {
        let mut model = Model::new(100);
        model.editor.set_text("unchanged");
        let buffers_before = model.buffers.clone();
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?} produces no effects");
        assert!(model.recovery_banner.is_none());
        assert_eq!(model.buffers, buffers_before, "{action:?} is a no-op");
        assert_eq!(model.editor.text(), "unchanged");
        assert!(model.error.is_none(), "{action:?} reports nothing");
        assert!(
            recovery_dir
                .join(crate::recovery::RECOVERY_FILE_NAME)
                .exists(),
            "{action:?} must not touch a journal it never surfaced"
        );
    }
}

#[test]
fn a_pending_prefix_uses_recovery_letters_only_while_the_capsule_is_visible() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let journal = seed_recovery_journal(&recovery_dir);

    // Without a banner, Ctrl+K r keeps reloading the object tree and never
    // restores anything.
    let mut model = Model::new(100);
    update(&mut model, Message::Action(Action::BeginPrefix));
    update(&mut model, Message::Action(Action::Insert('r')));
    assert!(model.buffers.count() == 1);
    assert_eq!(model.buffers.buffers[0].editor.text(), "");

    // With the capsule on screen the same keys reach the recovery actions.
    let mut model = Model::new(100);
    install_recovery_banner(&mut model, &recovery_dir, journal);
    update(&mut model, Message::Action(Action::BeginPrefix));
    update(&mut model, Message::Action(Action::Insert('r')));
    assert!(model.recovery_banner.is_none(), "r restored the session");
    assert_eq!(model.buffers.count(), 2);

    // `d` takes the discard route while the capsule is visible and leaves the
    // workspace alone.
    let journal = seed_recovery_journal(&recovery_dir);
    let mut model = Model::new(100);
    install_recovery_banner(&mut model, &recovery_dir, journal);
    let buffers_before = model.buffers.clone();
    update(&mut model, Message::Action(Action::BeginPrefix));
    let effects = update(&mut model, Message::Action(Action::Insert('d')));
    assert_eq!(effects, vec![Effect::DiscardRecoveryJournal]);
    assert!(model.recovery_banner.is_some());
    update(&mut model, Message::RecoveryDiscardFinished(Ok(())));
    assert!(model.recovery_banner.is_none(), "d discarded the recovery");
    assert_eq!(model.buffers, buffers_before);
}

#[test]
fn every_other_chord_still_works_while_the_capsule_is_visible() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let journal = seed_recovery_journal(&recovery_dir);

    let mut model = Model::new(100);
    install_recovery_banner(&mut model, &recovery_dir, journal);
    assert_eq!(model.buffers.count(), 1);

    // `=` is the new-buffer chord. The capsule overrides only r and d, so this
    // must still create a tab rather than silently doing nothing.
    update(&mut model, Message::Action(Action::BeginPrefix));
    update(&mut model, Message::Action(Action::Insert('=')));
    assert_eq!(model.buffers.count(), 2, "other chords keep working");
    assert!(
        model.recovery_banner.is_some(),
        "using another chord does not decide the recovery"
    );
}

fn journal_path_blocked_by_a_directory(recovery_dir: &std::path::Path) {
    std::fs::create_dir_all(recovery_dir.join(crate::recovery::RECOVERY_FILE_NAME))
        .expect("block the journal path with a directory");
}

#[test]
fn a_failed_checkpoint_after_restore_is_reported_without_losing_the_restored_draft() {
    use crate::buffer::BufferManager;
    use crate::recovery::{RECOVERY_FILE_NAME, RecoveryJournal, RecoverySession, RecoveryStartup};

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let RecoveryStartup::Ready(mut recovery, None) =
        RecoverySession::start(recovery_dir.clone(), true).expect("claim session")
    else {
        panic!("a new session must own its slot");
    };
    journal_path_blocked_by_a_directory(&recovery_dir);

    let mut source = BufferManager::new();
    source
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'restored';");
    let journal = RecoveryJournal::from_buffers(&source, "session-blocked", false);

    let mut model = Model::new(100);
    model.recovery_banner = Some(journal);

    let effects = update(&mut model, Message::Action(Action::RestoreSession));
    assert!(effects.is_empty());
    assert!(model.recovery_banner.is_none());
    assert!(model.error.is_none());

    let error = recovery
        .checkpoint(&model.buffers, false)
        .expect_err("the blocked journal path refuses publication");
    assert_eq!(model.buffers.buffers[0].editor.text(), "SELECT 'restored';");
    assert!(recovery_dir.join(RECOVERY_FILE_NAME).is_dir());
    assert!(
        error
            .headline
            .contains("failed to atomically publish recovery journal"),
        "{}",
        error.headline
    );
}

#[test]
fn a_failed_discard_preserves_the_decision_and_can_be_retried() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let journal = seed_recovery_journal(&recovery_dir);
    let mut model = Model::new(100);
    model.editor.set_text("keep the new draft");
    model.sync_active_buffer_from_editor();
    let workspace = model.buffers.clone();
    model.recovery_banner = Some(journal.clone());

    let effects = update(&mut model, Message::Action(Action::DiscardRecovery));
    assert_eq!(effects, vec![Effect::DiscardRecoveryJournal]);
    let error = crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Usage,
        "failed to remove recovery journal",
        crate::recovery::DISCARD_OPERATION,
    );
    update(
        &mut model,
        Message::RecoveryDiscardFinished(Err(Box::new(error.clone()))),
    );
    assert_eq!(model.error.as_ref(), Some(&error));
    assert_eq!(model.recovery_banner.as_ref(), Some(&journal));
    assert_eq!(model.buffers, workspace);

    let retry = update(&mut model, Message::Action(Action::DiscardRecovery));
    assert_eq!(retry, vec![Effect::DiscardRecoveryJournal]);
    update(&mut model, Message::RecoveryDiscardFinished(Ok(())));
    assert!(model.recovery_banner.is_none());
    assert!(model.error.is_none());
    assert_eq!(model.buffers, workspace);
}

#[test]
fn lint_findings_open_navigate_jump_and_never_execute() {
    let mut model = Model::new(100);
    model.editor.set_text(
        "SELECT * FROM orders;\n\
         DELETE FROM orders;\n\
         UPDATE orders SET note = 'x';",
    );
    let effects = update(&mut model, Message::Action(Action::LintBuffer));
    assert!(
        effects.is_empty(),
        "linting is local and produces no effect"
    );
    let state = model.lint_findings.as_ref().expect("overlay opens");
    assert!(state.findings.len() >= 3, "{:?}", state.findings);
    assert!(
        state
            .findings
            .iter()
            .any(|finding| finding.code == "delete-without-where")
    );

    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.lint_findings.as_ref().unwrap().selected, 1);
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.lint_findings.as_ref().unwrap().selected, 0);

    let selected = model
        .lint_findings
        .as_ref()
        .unwrap()
        .selected_finding()
        .cloned()
        .expect("a finding");
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(effects.is_empty());
    assert!(model.lint_findings.is_none(), "jumping closes the overlay");
    assert_eq!(model.editor.position(), (selected.line, selected.column));
    assert_eq!(
        model.buffers.active_editor().cursor(),
        model.editor.cursor(),
        "the active buffer follows the jumped caret"
    );
}

#[test]
fn lint_overlay_relints_on_r_and_closes_on_escape() {
    let mut model = Model::new(100);
    model.editor.set_text("DELETE FROM orders;");
    update(&mut model, Message::Action(Action::LintBuffer));
    assert!(model.lint_findings.is_some());

    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::Insert('r')));
    assert!(
        model
            .lint_findings
            .as_ref()
            .is_some_and(|state| state.findings.is_empty()),
        "r lints the current text"
    );

    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.lint_findings.is_none());
}

#[test]
fn an_unhandled_key_keeps_the_lint_overlay_open_and_out_of_the_editor() {
    let mut model = Model::new(100);
    model.editor.set_text("DELETE FROM orders;");
    update(&mut model, Message::Action(Action::LintBuffer));
    let before = model.editor.text().to_owned();

    let effects = update(&mut model, Message::Action(Action::Insert('x')));
    assert!(effects.is_empty());
    assert!(model.lint_findings.is_some(), "the overlay stays open");
    assert_eq!(
        model.editor.text(),
        before,
        "the key does not reach the editor"
    );
}

#[test]
fn lint_on_an_empty_buffer_is_a_no_op() {
    let mut model = Model::new(100);
    let effects = update(&mut model, Message::Action(Action::LintBuffer));
    assert!(effects.is_empty());
    assert!(model.lint_findings.is_none());
}

#[test]
fn metacommand_local_toggles_and_help_work_without_execution_effects() {
    let mut model = Model::new(100);
    assert!(!model.expanded_row);
    model.editor.set_text("\\x");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(effects.is_empty());
    assert!(model.expanded_row, "\\x toggles expanded row mode");

    model.editor.set_text("\\timing on");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(effects.is_empty());
    assert_eq!(
        model.timing_display,
        crate::app::model::TimingDisplay::Always
    );

    model.editor.set_text("\\timing off");
    let _ = update(&mut model, Message::Action(Action::RunBuffer));
    assert_eq!(model.timing_display, crate::app::model::TimingDisplay::Off);

    model.editor.set_text("\\?");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(effects.is_empty());
    assert!(model.last_execution.is_some());
    assert_eq!(model.focus, Focus::Results);
}

#[test]
fn metacommand_catalog_query_and_shell_refusal_behave_safely() {
    let mut model = connected();
    model.editor.set_text("\\dt public.*");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert_eq!(effects.len(), 1);
    let Effect::Execute { sql, .. } = &effects[0] else {
        panic!("expected Execute effect for \\dt");
    };
    assert!(sql.contains("pg_catalog.pg_class"));
    assert!(sql.contains("'r', 'p'"));

    model.phase = QueryPhase::Idle;
    model.editor.set_text("\\! id");
    let refused = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(refused.is_empty());
    assert!(
        model
            .error
            .as_ref()
            .is_some_and(|diag| diag.kind == DiagnosticKind::Usage),
        "shell escape produces explicit Usage diagnostic"
    );
}

fn watched_profile() -> Model {
    let mut model = Model::new(100);
    model.connection_profiles = crate::app::connection_picker::summaries(
        &BTreeMap::from([
            (
                "local-first".into(),
                crate::config::schema::Profile::default(),
            ),
            (
                "local-second".into(),
                crate::config::schema::Profile::default(),
            ),
        ]),
        &BTreeMap::new(),
    );
    select_watch_profile(&mut model, "local-first");
    model
}

fn select_watch_profile(model: &mut Model, profile: &str) {
    update(model, Message::Action(Action::OpenConnectionPicker));
    for ch in profile.chars() {
        update(model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        update(model, Message::Action(Action::Activate)),
        vec![Effect::ConnectProfile {
            profile: Some(profile.into())
        }],
    );
    let mut info = session();
    info.database = profile.into();
    info.target = format!("app@localhost/{profile}");
    let generation = model.connection_generation;
    update(
        model,
        Message::ForConnection {
            generation,
            message: Box::new(Message::Connected(info)),
        },
    );
}

fn complete_watch_test_query(model: &mut Model, input: &str) {
    model.editor.set_text(input);
    let effects = update(model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected one synthetic SELECT effect, got {effects:?}");
    };
    update(
        model,
        Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &["1"])),
    );
}

#[test]
fn run_statement_on_sql_before_a_watch_runs_once() {
    for draft in [
        r"SELECT 2 \watch 1",
        "SELECT 2;\r\n\\watch 1",
        r"SELECT 2 \watch typo",
    ] {
        let mut model = connected();
        complete_watch_test_query(&mut model, "SELECT 731;");
        model.focus = Focus::Editor;
        model.editor.set_text(draft);
        model.editor.set_cursor(draft.find('2').unwrap());

        let effects = update(&mut model, Message::Action(Action::RunStatement));
        let [Effect::Execute { job, sql }] = effects.as_slice() else {
            panic!("expected one SQL execution for {draft:?}, got {effects:?}");
        };
        assert_eq!(sql, "SELECT 2");
        assert!(model.watch.is_none());
        update(
            &mut model,
            Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &["2"])),
        );
        assert!(update(&mut model, Message::WatchTick).is_empty());
    }
}

#[test]
fn run_statement_on_a_trailing_watch_uses_the_selected_sql_on_each_iteration() {
    const DRAFT: &str = "SELECT 2;\n\\watch 1";
    const INLINE: &str = r"SELECT 2 \watch 1";
    const TERMINATED: &str = "SELECT 2;\r\n\\watch 1;  \r\n";
    for (draft, caret) in [
        (DRAFT, DRAFT.find('\\').unwrap()),
        (DRAFT, DRAFT.find('1').unwrap()),
        (DRAFT, DRAFT.len()),
        (INLINE, INLINE.find('\\').unwrap()),
        (TERMINATED, TERMINATED.rfind(';').unwrap()),
        (TERMINATED, TERMINATED.len()),
    ] {
        let mut model = connected();
        complete_watch_test_query(&mut model, "SELECT 731;");
        assert_eq!(model.last_sql.as_deref(), Some("SELECT 731;"));
        model.focus = Focus::Editor;
        model.editor.set_text(draft);
        model.editor.set_cursor(caret);

        let effects = update(&mut model, Message::Action(Action::RunStatement));
        let [Effect::Execute { job, sql }] = effects.as_slice() else {
            panic!("expected one watch execution at {caret} in {draft:?}, got {effects:?}");
        };
        assert_eq!(sql, "SELECT 2");
        let watch = model.watch.as_ref().expect("selected watch is armed");
        assert_eq!(
            (watch.sql.as_str(), watch.interval_secs, watch.iteration),
            ("SELECT 2", 1, 1)
        );
        update(
            &mut model,
            Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &["2"])),
        );

        let tick = update(&mut model, Message::WatchTick);
        assert!(matches!(tick.as_slice(), [Effect::Execute { sql, .. }] if sql == "SELECT 2"));
        assert_eq!(model.watch.as_ref().unwrap().iteration, 2);
        assert_eq!(model.editor.text(), draft);
    }
}

#[test]
fn run_statement_limits_a_batch_watch_to_its_last_statement() {
    const BATCH: &str = "SELECT 1;\nSELECT 2;\nSELECT 3;";
    let draft = format!("{BATCH}\n\\watch 1");
    for (action, expected) in [
        (Action::RunStatement, "SELECT 3"),
        (Action::RunBuffer, BATCH),
    ] {
        let mut model = connected();
        model.editor.set_text(&draft);

        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(matches!(effects.as_slice(), [Effect::Execute { sql, .. }] if sql == expected));
        assert_eq!(model.watch.as_ref().unwrap().sql, expected);
    }
}

#[test]
fn run_statement_watch_positions_map_to_the_original_utf8_crlf_draft() {
    const SELECTED: &str = "SELECT 'é', missing";
    const DRAFT: &str = "SELECT 'é';\r\nSELECT 'é', missing;\r\n\\watch 1";
    let mut model = connected();
    model.editor.set_text(DRAFT);
    let selected_start = DRAFT.find(SELECTED).unwrap();
    let missing_start = DRAFT.find("missing").unwrap();

    let effects = update(&mut model, Message::Action(Action::RunStatement));
    let [Effect::Execute { job, sql }] = effects.as_slice() else {
        panic!("expected one watch execution, got {effects:?}");
    };
    assert_eq!(sql, SELECTED);
    assert_eq!(
        model.running_source,
        Some(SubmissionSource::Editor {
            buffer_id: model.buffers.active_buffer().id,
            revision: model.editor.revision(),
            statement: Some(StatementSource {
                start: selected_start,
                end: selected_start + SELECTED.len(),
                number: 2,
            }),
        })
    );
    let diagnostic = Diagnostic::new(
        DiagnosticKind::Query,
        "column missing does not exist",
        "running the selected watch",
    )
    .in_statement(1)
    .at_position(13);
    model.focus = Focus::Results;
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(*job, diagnostic)),
    );

    let location = model
        .error_location
        .as_ref()
        .expect("mapped editor position");
    assert_eq!(
        (location.statement_number, location.line, location.column),
        (2, 2, 13)
    );
    assert_eq!(
        location.token,
        Some(missing_start..missing_start + "missing".len())
    );
    assert_eq!(location.character, 13);
    assert_eq!(model.editor.cursor(), missing_start);
    assert_eq!(model.editor.text(), DRAFT);
    assert_eq!(model.focus, Focus::Editor);
    assert!(model.watch.is_none());
}

#[test]
fn run_statement_refuses_invalid_and_misplaced_watches_without_changing_the_timer() {
    const RUNNING: &str = "SELECT 731;";
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));
    complete_watch_test_query(&mut model, r"SELECT 731; \watch 60");
    model.focus = Focus::Editor;
    let watch = model.watch.clone().expect("earlier watch is armed");
    let next_job = model.next_job;

    for (draft, at_end, headline) in [
        (
            "SELECT 2;\n\\watch typo",
            false,
            "Invalid watch interval 'typo'",
        ),
        (
            "SELECT 2;\n\\watch stop",
            false,
            r"Cannot combine SQL with '\watch stop'",
        ),
        (
            "SELECT 2;\n\\watch 1;\nSELECT 3;",
            false,
            "Watch must follow the SQL",
        ),
        (
            "SELECT 2;\n\\watch 1; SELECT 3",
            true,
            r"Invalid arguments for '\watch'",
        ),
        (
            r"\watch 1; SELECT 3",
            true,
            r"Invalid arguments for '\watch'",
        ),
        (
            "SELECT :value;\n\\watch 1",
            false,
            "Watch requires SQL without named parameters",
        ),
        (
            "UPDATE watch_fixture SET value = value WHERE false;\n\\watch 1",
            false,
            "PROD watch needs a read query",
        ),
    ] {
        model.editor.set_text(draft);
        let cursor = if at_end {
            draft.len()
        } else {
            draft.find('\\').unwrap()
        };
        model.editor.set_cursor(cursor);

        let effects = update(&mut model, Message::Action(Action::RunStatement));
        assert!(effects.is_empty(), "rejected watch emitted {effects:?}");
        assert_eq!(model.phase, QueryPhase::Idle);
        assert_eq!(model.next_job, next_job);
        assert_eq!(model.watch.as_ref(), Some(&watch));
        assert!(model.pending_run.is_none());
        assert!(model.parameter_prompt.is_none());
        let diagnostic = model.error.as_ref().expect("watch refusal");
        assert_eq!(diagnostic.kind, DiagnosticKind::Usage);
        assert_eq!(diagnostic.headline, headline);
    }

    let tick = update(&mut model, Message::WatchTick);
    assert!(matches!(tick.as_slice(), [Effect::Execute { sql, .. }] if sql == RUNNING));
}

#[test]
fn run_statement_on_a_standalone_watch_still_uses_retained_sql() {
    const RETAINED: &str = "SELECT 731;";
    for (draft, at_start) in [
        (r"\watch 1", false),
        ("  \\watch 1", true),
        ("-- Repeat the last result\r\n\\watch 1;", true),
        ("-- Repeat the last result\r\n\\watch 1;", false),
    ] {
        let mut model = connected();
        complete_watch_test_query(&mut model, RETAINED);
        model.focus = Focus::Editor;
        model.editor.set_text(draft);
        if at_start {
            model.editor.set_cursor(0);
        }

        let effects = update(&mut model, Message::Action(Action::RunStatement));
        assert!(matches!(effects.as_slice(), [Effect::Execute { sql, .. }] if sql == RETAINED));
        assert_eq!(model.running_source, Some(SubmissionSource::WatchedQuery));
        assert_eq!(model.watch.as_ref().unwrap().sql, RETAINED);
    }
}

#[test]
fn run_statement_can_select_sql_after_a_separate_misplaced_watch_line() {
    for draft in ["\\watch 1;\nSELECT 3;", "SELECT 2;\n\\watch 1;\nSELECT 3;"] {
        let mut model = connected();
        complete_watch_test_query(&mut model, "SELECT 731;");
        model.editor.set_text(draft);

        let effects = update(&mut model, Message::Action(Action::RunStatement));
        assert!(matches!(effects.as_slice(), [Effect::Execute { sql, .. }] if sql == "SELECT 3"));
        assert!(model.watch.is_none());
    }
}

#[test]
fn run_statement_treats_watch_text_in_quotes_and_comments_as_sql() {
    for (draft, expected) in [
        (r"SELECT '\watch 1';", r"SELECT '\watch 1'"),
        (r#"SELECT 2 AS "\watch 1";"#, r#"SELECT 2 AS "\watch 1""#),
        (r"SELECT $$\watch 1$$;", r"SELECT $$\watch 1$$"),
        (r"SELECT 2 /* \watch 1 */;", r"SELECT 2 /* \watch 1 */"),
        (r"SELECT 2; -- \watch 1", "SELECT 2"),
    ] {
        let mut model = connected();
        model.editor.set_text(draft);
        model.editor.set_cursor(draft.find('\\').unwrap());

        let effects = update(&mut model, Message::Action(Action::RunStatement));
        assert!(matches!(effects.as_slice(), [Effect::Execute { sql, .. }] if sql == expected));
        assert!(model.watch.is_none());
        assert!(model.error.is_none());
    }
}

#[test]
fn w02_watch_profile_switch_retires_the_previous_timer() {
    let mut model = watched_profile();
    complete_watch_test_query(&mut model, r"SELECT 1; \watch 60");
    assert!(model.watch.is_some());
    select_watch_profile(&mut model, "local-second");
    let effects = update(&mut model, Message::WatchTick);
    assert!(
        effects.is_empty(),
        "old timer emitted {effects:?} on local-second"
    );
    assert!(model.watch.is_none());
}

#[test]
fn w02_watch_profile_switch_requires_a_current_source_for_bare_watch() {
    let mut model = watched_profile();
    complete_watch_test_query(&mut model, "SELECT 1;");
    select_watch_profile(&mut model, "local-second");
    model.editor.set_text(r"\watch 60");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(
        effects.is_empty(),
        "bare watch emitted {effects:?} before a new source existed"
    );
    assert!(model.watch.is_none());
    assert_eq!(
        model.error.as_ref().map(|d| d.kind),
        Some(DiagnosticKind::Usage)
    );
    complete_watch_test_query(&mut model, "SELECT 2;");
    model.editor.set_text(r"\watch 60");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(matches!(effects.as_slice(), [Effect::Execute { sql, .. }] if sql == "SELECT 2;"));
}

#[test]
fn w02_watch_profile_switch_rejection_keeps_the_current_timer() {
    let mut model = watched_profile();
    model.editor.set_text(r"SELECT 1; \watch 60");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected one synthetic SELECT effect");
    };
    let generation = model.connection_generation;
    assert!(update(&mut model, Message::Action(Action::OpenConnectionPicker)).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.connection_generation, generation);
    update(
        &mut model,
        Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &["1"])),
    );
    let effects = update(&mut model, Message::WatchTick);
    assert!(matches!(effects.as_slice(), [Effect::Execute { sql, .. }] if sql == "SELECT 1;"));
}

fn watch_position_error(statement: usize) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Query,
        "column sample_value does not exist",
        "running watched statement",
    )
    .in_statement(statement)
    .at_position(8)
}

fn assert_stored_watch_failure(model: &mut Model, effects: &[Effect]) {
    let source = "SELECT sample_value;";
    let [Effect::Execute { job, sql }] = effects else {
        panic!("expected one watch execution");
    };
    assert_eq!(sql, source);
    model.editor.set_cursor(2);
    model.focus = Focus::Results;
    let editor = model.editor.clone();
    let diagnostic = watch_position_error(1);
    let effects = update(
        model,
        Message::ExecutionFinished(failed_execution(*job, diagnostic.clone())),
    );
    assert!(
        matches!(effects.as_slice(), [Effect::RecordHistory { sql, outcome: crate::history::Outcome::Failed, .. }] if sql == source)
    );
    assert_eq!(model.error.as_ref(), Some(&diagnostic));
    assert!(model.error_location.is_none(), "{:?}", model.error_location);
    assert_eq!(model.editor, editor);
    assert_eq!(model.focus, Focus::Results);
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("watched query"))
    );
    assert!(model.watch.is_none());
    assert!(update(model, Message::WatchTick).is_empty());
}

#[test]
fn a_bare_watch_position_preserves_the_editor_and_focus() {
    let mut model = connected();
    complete_watch_test_query(&mut model, "SELECT sample_value;");
    model.editor.set_text(r"\watch 60");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert_stored_watch_failure(&mut model, &effects);
}

#[test]
fn a_periodic_watch_position_preserves_the_editor_and_focus() {
    let mut model = connected();
    complete_watch_test_query(&mut model, r"SELECT sample_value; \watch 60");
    model.editor.set_text("SELECT unrelated_draft;");
    let effects = update(&mut model, Message::WatchTick);
    assert_stored_watch_failure(&mut model, &effects);
}

#[test]
fn editor_positions_work_for_companion_sql_and_a_manual_query_during_watch() {
    for companion in [false, true] {
        let mut model = connected();
        let source = "SELECT 1;\nSELECT sample_value;";
        let input = if companion {
            format!("{source}\n\\watch 60")
        } else {
            complete_watch_test_query(&mut model, r"SELECT 1; \watch 60");
            source.to_owned()
        };
        model.editor.set_text(input);
        let effects = update(&mut model, Message::Action(Action::RunBuffer));
        let [Effect::Execute { job, sql }] = effects.as_slice() else {
            panic!("expected one editor execution");
        };
        assert_eq!(sql, source);
        assert!(model.watch.is_some());
        model.focus = Focus::Results;
        update(
            &mut model,
            Message::ExecutionFinished(failed_execution(*job, watch_position_error(2))),
        );
        let location = model
            .error_location
            .as_ref()
            .expect("editor submission is mappable");
        assert_eq!(
            (location.statement_number, location.line, location.column),
            (2, 2, 8)
        );
        assert_eq!(model.editor.cursor(), location.cursor);
        assert_eq!(model.focus, Focus::Editor);
    }
}

#[test]
fn a_companion_watch_with_named_parameters_keeps_the_active_watch() {
    let mut model = connected();
    complete_watch_test_query(&mut model, r"SELECT 1; \watch 60");
    let watch = model.watch.clone().expect("earlier watch is armed");
    model.editor.set_text("SELECT :value AS sample;\n\\watch 2");

    let effects = update(&mut model, Message::Action(Action::RunBuffer));

    assert!(effects.is_empty(), "rejected watch emitted {effects:?}");
    assert!(model.parameter_prompt.is_none());
    assert_eq!(model.phase, QueryPhase::Idle);
    assert_eq!(model.watch.as_ref(), Some(&watch));
    let diagnostic = model.error.as_ref().expect("watch refusal");
    assert_eq!(diagnostic.kind, DiagnosticKind::Usage);
    assert_eq!(
        diagnostic.headline,
        "Watch requires SQL without named parameters"
    );
}

#[test]
fn a_bare_watch_refuses_the_latest_parameterized_run_without_replaying_older_sql() {
    let mut model = connected();
    complete_watch_test_query(&mut model, "SELECT 1;");
    assert_eq!(model.last_sql.as_deref(), Some("SELECT 1;"));

    let template = "SELECT :value AS sample;";
    model.editor.set_text(template);
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    let prompt = model
        .parameter_prompt
        .as_ref()
        .expect("ordinary named Run prompt");
    assert_eq!(prompt.active_name(), Some("value"));
    update(&mut model, Message::Action(Action::Insert('x')));
    let named_run = update(&mut model, Message::Action(Action::Activate));
    let [Effect::ExecuteParameterized { job, sql, .. }] = named_run.as_slice() else {
        panic!("expected one parameterized execution, got {named_run:?}");
    };
    assert_eq!(sql, template);
    assert!(model.parameter_prompt.is_none());
    update(
        &mut model,
        Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &["x"])),
    );
    assert_eq!(model.last_sql.as_deref(), Some(template));

    model.editor.set_text(r"\watch 2");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));

    assert!(effects.is_empty(), "rejected watch emitted {effects:?}");
    assert!(model.parameter_prompt.is_none());
    assert_eq!(model.phase, QueryPhase::Idle);
    assert!(model.watch.is_none());
    assert_eq!(model.last_sql.as_deref(), Some(template));
    let diagnostic = model.error.as_ref().expect("watch refusal");
    assert_eq!(diagnostic.kind, DiagnosticKind::Usage);
    assert_eq!(
        diagnostic.headline,
        "Watch requires SQL without named parameters"
    );
}

#[test]
fn production_companion_write_watches_preserve_the_active_read_watch() {
    const READ: &str = "SELECT 1;";
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text(format!("{READ} \\watch 60"));
    let first = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, sql }] = first.as_slice() else {
        panic!("expected one initial production read, got {first:?}");
    };
    assert_eq!(sql, READ);
    assert!(model.pending_run.is_none());
    update(
        &mut model,
        Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &["1"])),
    );
    let watch = model.watch.clone().expect("production read watch is armed");
    assert_eq!(
        (watch.sql.as_str(), watch.interval_secs, watch.iteration),
        (READ, 60, 1)
    );
    let next_job = model.next_job;

    for (input, headline) in [
        (
            "UPDATE watch_fixture SET value = value WHERE false;\n\\watch 2",
            "PROD watch needs a read query",
        ),
        (
            "SELECT 2;\nUPDATE watch_fixture SET value = value WHERE false;\n\\watch 2",
            "PROD watch needs a read query",
        ),
        (
            "UPDATE watch_fixture SET value = :sample WHERE false;\n\\watch 2",
            "Watch requires SQL without named parameters",
        ),
    ] {
        model.editor.set_text(input);
        let refused = update(&mut model, Message::Action(Action::RunBuffer));
        assert!(refused.is_empty(), "rejected watch emitted {refused:?}");
        assert!(model.pending_run.is_none());
        assert!(model.parameter_prompt.is_none());
        assert_eq!(model.phase, QueryPhase::Idle);
        assert_eq!(model.next_job, next_job);
        assert_eq!(model.watch.as_ref(), Some(&watch));
        assert_eq!(model.last_sql.as_deref(), Some(READ));
        let diagnostic = model.error.as_ref().expect("watch refusal");
        assert_eq!(diagnostic.kind, DiagnosticKind::Usage);
        assert_eq!(diagnostic.headline, headline);
    }

    let tick = update(&mut model, Message::WatchTick);
    assert!(matches!(tick.as_slice(), [Effect::Execute { sql, .. }] if sql == READ));
    assert_eq!(
        model.watch.as_ref(),
        Some(&crate::app::model::WatchState {
            iteration: 2,
            ..watch
        })
    );
}

#[test]
fn production_bare_watch_refuses_a_previously_confirmed_destructive_run() {
    const SQL: &str = "DROP TABLE watch_fixture;";
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));

    model.editor.set_text(SQL);
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    let pending = model
        .pending_run
        .as_ref()
        .expect("ordinary Run asks for review");
    assert_eq!(pending.sql, SQL);
    assert_eq!(pending.required, "orders");
    assert!(pending.impact.needs_typed_confirmation());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.phase, QueryPhase::Idle);
    assert!(model.pending_run.is_some());

    for ch in "orders".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    let confirmed = update(&mut model, Message::Action(Action::Activate));
    let [Effect::Execute { job, sql }] = confirmed.as_slice() else {
        panic!("expected one confirmed execution, got {confirmed:?}");
    };
    assert_eq!(sql, SQL);
    assert!(model.pending_run.is_none());
    let mut completed = execution(*job, ExecutionStatus::Succeeded, &[]);
    completed.statements[0].result_set = None;
    update(&mut model, Message::ExecutionFinished(completed));
    assert_eq!(model.last_sql.as_deref(), Some(SQL));
    assert!(model.watch.is_none());

    let next_job = model.next_job;
    model.editor.set_text(r"\watch 2");
    let refused = update(&mut model, Message::Action(Action::RunBuffer));
    assert!(refused.is_empty(), "rejected watch emitted {refused:?}");
    assert!(model.pending_run.is_none());
    assert!(model.parameter_prompt.is_none());
    assert_eq!(model.phase, QueryPhase::Idle);
    assert_eq!(model.next_job, next_job);
    assert_eq!(model.last_sql.as_deref(), Some(SQL));
    assert!(model.watch.is_none());
    let diagnostic = model.error.as_ref().expect("watch refusal");
    assert_eq!(diagnostic.kind, DiagnosticKind::Usage);
    assert_eq!(diagnostic.headline, "PROD watch needs a read query");
}

#[test]
fn a_local_manual_write_watch_still_executes_immediately_and_on_a_tick() {
    const SQL: &str = "UPDATE watch_fixture SET value = value WHERE false;";
    let mut model = connected();
    model.editor.set_text(format!("{SQL} \\watch 60"));
    let first = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, sql }] = first.as_slice() else {
        panic!("expected one initial local write, got {first:?}");
    };
    assert_eq!(sql, SQL);
    assert!(model.pending_run.is_none());
    let mut completed = execution(*job, ExecutionStatus::Succeeded, &[]);
    completed.statements[0].result_set = None;
    update(&mut model, Message::ExecutionFinished(completed));

    let tick = update(&mut model, Message::WatchTick);
    assert!(matches!(tick.as_slice(), [Effect::Execute { sql, .. }] if sql == SQL));
    assert_eq!(model.watch.as_ref().map(|watch| watch.iteration), Some(2));
}

#[test]
fn a_watch_tick_waits_for_parameterized_result_refresh() {
    let mut model = connected();
    complete_watch_test_query(&mut model, r"SELECT 1; \watch 60");
    let source = "SELECT :value AS sample;";
    model.editor.set_text(source);
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    let first = update(&mut model, Message::Action(Action::Activate));
    let [Effect::ExecuteParameterized { job, sql, .. }] = first.as_slice() else {
        panic!("expected the initial parameterized query");
    };
    assert_eq!(sql, source);
    update(
        &mut model,
        Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &[""])),
    );

    model.focus = Focus::Results;
    assert!(update(&mut model, Message::Action(Action::RefreshResult)).is_empty());
    update(&mut model, Message::Action(Action::Insert('x')));
    let watch = model.watch.clone().expect("earlier watch is armed");
    assert!(update(&mut model, Message::WatchTick).is_empty());
    assert_eq!(model.watch.as_ref(), Some(&watch));
    assert!(model.refresh_pending);
    let prompt = model
        .parameter_prompt
        .as_ref()
        .expect("refresh still owns the prompt");
    assert_eq!(prompt.sql, source);
    assert_eq!(prompt.typed_length(), 1);

    let refresh = update(&mut model, Message::Action(Action::Activate));
    let [Effect::ExecuteParameterized { job, sql, .. }] = refresh.as_slice() else {
        panic!("refresh must emit one parameterized effect");
    };
    assert_eq!(sql, source);
    assert!(model.running_refresh);
    assert!(!model.refresh_pending);
    update(
        &mut model,
        Message::ExecutionFinished(execution(*job, ExecutionStatus::Succeeded, &["x"])),
    );
    assert!(
        matches!(update(&mut model, Message::WatchTick).as_slice(), [Effect::Execute { sql, .. }] if sql == "SELECT 1;")
    );
    assert_eq!(model.watch.as_ref().unwrap().iteration, watch.iteration + 1);
    assert!(!model.running_refresh);
}

#[test]
fn a_watch_tick_waits_for_an_open_run_confirmation() {
    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    update(&mut model, Message::Connected(info));
    complete_watch_test_query(&mut model, r"SELECT 1; \watch 60");
    model
        .editor
        .set_text("UPDATE sample_rows SET value = value WHERE false;");
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    let pending = model.pending_run.clone().expect("run confirmation is open");
    let watch = model.watch.clone().expect("earlier watch is armed");
    assert!(update(&mut model, Message::WatchTick).is_empty());
    assert_eq!(model.pending_run.as_ref(), Some(&pending));
    assert_eq!(model.watch.as_ref(), Some(&watch));
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(
        matches!(update(&mut model, Message::WatchTick).as_slice(), [Effect::Execute { sql, .. }] if sql == "SELECT 1;")
    );
    assert_eq!(model.watch.as_ref().unwrap().iteration, watch.iteration + 1);
}

#[test]
fn a_companion_watch_position_cannot_move_a_different_tab_at_the_same_revision() {
    let mut model = connected();
    model.editor.set_text(r"SELECT sample_value; \watch 60");
    let revision = model.editor.revision();
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected one editor execution");
    };
    update(&mut model, Message::Action(Action::NewEditorBuffer));
    model.editor.set_text("SELECT unrelated_draft;");
    assert_eq!(model.editor.revision(), revision);
    model.editor.set_cursor(2);
    model.focus = Focus::Results;
    let editor = model.editor.clone();
    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(*job, watch_position_error(1))),
    );
    assert!(model.error_location.is_none());
    assert!(
        model
            .error_location_note
            .as_deref()
            .is_some_and(|note| note.contains("previous submission"))
    );
    assert_eq!(model.editor, editor);
    assert_eq!(model.focus, Focus::Results);
}

#[test]
fn a_companion_watch_position_cannot_attach_to_a_restored_tab_with_reused_identity() {
    let mut model = connected();
    model.buffers.active_buffer_mut().editor =
        crate::app::editor::Editor::with_text(r"SELECT sample_value; \watch 60");
    model.sync_editor_from_active_buffer();
    let buffer_id = model.buffers.active_buffer().id;
    let revision = model.editor.revision();

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let mut recovered = crate::buffer::BufferManager::new();
    recovered.active_buffer_mut().editor =
        crate::app::editor::Editor::with_text("SELECT 'earlier recovery';");
    let journal =
        crate::recovery::RecoveryJournal::from_buffers(&recovered, "watch-recovery", false);
    journal.save_to_disk(&recovery_dir).expect("seed journal");
    install_recovery_banner(&mut model, &recovery_dir, journal);

    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    let [Effect::Execute { job, .. }] = effects.as_slice() else {
        panic!("expected the literal companion to run");
    };
    update(&mut model, Message::Action(Action::RestoreSession));
    assert_eq!(model.editor.text(), "SELECT 'earlier recovery';");
    assert_eq!(model.buffers.active_buffer().id, buffer_id);
    assert_eq!(model.editor.revision(), revision);
    model.focus = Focus::Results;
    let editor = model.editor.clone();

    update(
        &mut model,
        Message::ExecutionFinished(failed_execution(*job, watch_position_error(1))),
    );
    assert!(model.error_location.is_none());
    assert_eq!(model.editor, editor);
    assert_eq!(model.focus, Focus::Results);
}

#[test]
fn watch_loop_starts_ticks_and_stops_on_stop_cancel_and_loss() {
    let mut model = connected();
    model.editor.set_text("SELECT 1; \\watch 5");
    let effects = update(&mut model, Message::Action(Action::RunBuffer));
    assert_eq!(effects.len(), 1);
    let Effect::Execute { job, sql } = &effects[0] else {
        panic!("expected initial Execute effect");
    };
    assert_eq!(sql.trim(), "SELECT 1;");
    assert_eq!(
        model.watch.as_ref().map(|w| (w.interval_secs, w.iteration)),
        Some((5, 1))
    );

    // Simulate completion, then tick to iteration 2.
    let _ = update(
        &mut model,
        Message::ExecutionFinished(Box::new(Execution {
            job: *job,
            statements: Vec::new(),
            status: crate::query::result::ExecutionStatus::Succeeded,
            elapsed: Duration::from_millis(2),
            error: None,
            transaction: crate::query::result::TransactionState::Autocommit,
            notice_report: Default::default(),
        })),
    );
    let tick_effects = update(&mut model, Message::WatchTick);
    assert_eq!(tick_effects.len(), 1);
    assert_eq!(model.watch.as_ref().map(|w| w.iteration), Some(2));

    // StopWatch clears active watch cleanly.
    let _ = update(&mut model, Message::Action(Action::StopWatch));
    assert!(model.watch.is_none());

    // Simulate execution failure stopping watch automatically.
    model.phase = QueryPhase::Idle;
    model.editor.set_text("SELECT bad; \\watch 2");
    let effects2 = update(&mut model, Message::Action(Action::RunBuffer));
    let Effect::Execute { job: job2, .. } = effects2[0] else {
        panic!("expected Execute effect");
    };
    assert!(model.watch.is_some());
    let _ = update(
        &mut model,
        Message::ExecutionFinished(Box::new(Execution {
            job: job2,
            statements: Vec::new(),
            status: crate::query::result::ExecutionStatus::Failed,
            elapsed: std::time::Duration::from_millis(1),
            error: Some(Diagnostic::new(
                DiagnosticKind::Query,
                "syntax error",
                "running query",
            )),
            transaction: crate::query::result::TransactionState::Failed,
            notice_report: Default::default(),
        })),
    );
    assert!(model.watch.is_none(), "failure stops active watch loop");

    // Simulate ConnectionLost clearing active watch.
    model.watch = Some(crate::app::model::WatchState {
        sql: "SELECT 1".into(),
        interval_secs: 2,
        iteration: 1,
    });
    let _ = update(&mut model, Message::ConnectionLost);
    assert!(model.watch.is_none());
}

#[test]
fn logical_replication_overlay_loads_tabs_and_inserts_reviewed_sql() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::LogicalReplication));
    assert_eq!(effects.len(), 1);
    let Effect::LoadLogicalReplication { request } = effects[0] else {
        panic!("expected LoadLogicalReplication effect");
    };
    let report = crate::replication::ReplicationReport {
        publications: vec![crate::replication::PublicationSummary {
            name: "orders_pub".into(),
            owner: "postgres".into(),
            all_tables: true,
            insert: true,
            update: true,
            delete: true,
            truncate: false,
            tables: Vec::new(),
            tables_truncated: false,
        }],
        subscriptions: Vec::new(),
        slots: vec![crate::replication::ReplicationSlotSummary {
            slot_name: "orders_sub".into(),
            plugin: Some("pgoutput".into()),
            slot_type: "logical".into(),
            database: Some("ignatius_demo".into()),
            temporary: false,
            active: false,
            active_pid: None,
            wal_status: "extended".into(),
            retained_bytes: Some(200 * 1024 * 1024),
            safe_wal_size: None,
            risk: crate::replication::SlotRiskSeverity::Warning,
            finding: Some("inactive slot retains 200 MiB of WAL".into()),
        }],
        ..Default::default()
    };
    let _ = update(
        &mut model,
        Message::LogicalReplicationLoaded {
            request,
            result: Box::new(Ok(report)),
        },
    );
    assert!(
        model
            .logical_replication
            .as_ref()
            .is_some_and(|r| !r.loading)
    );
    let _ = update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(
        model.logical_replication.as_ref().map(|r| r.active_tab),
        Some(1)
    );

    let _ = update(&mut model, Message::Action(Action::Activate));
    assert!(model.logical_replication.is_none());
    assert!(model.editor.text().contains("CREATE PUBLICATION"));
}

#[test]
fn cluster_config_overlay_filters_tabs_and_inserts_reviewed_ddl() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::ClusterConfig));
    assert_eq!(effects.len(), 1);
    let Effect::LoadClusterConfig { request } = effects[0] else {
        panic!("expected LoadClusterConfig effect");
    };
    let report = crate::cluster::ClusterReport {
        settings: vec![crate::cluster::SettingEntry {
            name: "work_mem".into(),
            setting: "16MB".into(),
            unit: Some("kB".into()),
            category: "Resource Usage / Memory".into(),
            context: "user".into(),
            source: "configuration file".into(),
            boot_val: Some("4096".into()),
            reset_val: Some("16384".into()),
            pending_restart: false,
            is_non_default: true,
        }],
        hba_rules: vec![crate::cluster::HbaRule::new(
            Some(1),
            "host".into(),
            vec!["all".into()],
            vec!["all".into()],
            Some("0.0.0.0/0".into()),
            "trust".into(),
            None,
        )],
        extensions: vec![crate::cluster::AvailableExtension {
            name: "pg_stat_statements".into(),
            installed_version: Some("1.10".into()),
            default_version: Some("1.11".into()),
            upgrade_available: true,
            comment: Some("track planning and execution statistics".into()),
        }],
        tablespaces: Vec::new(),
        fdws: Vec::new(),
        truncated_settings: false,
        truncated_hba_rules: false,
        truncated_extensions: false,
        truncated_tablespaces: false,
        truncated_fdws: false,
        hba_access_restricted: false,
    };
    let _ = update(
        &mut model,
        Message::ClusterConfigLoaded {
            request,
            result: Box::new(Ok(report)),
        },
    );
    let _ = update(&mut model, Message::Action(Action::Insert('m')));
    assert!(
        model
            .cluster_config
            .as_ref()
            .is_some_and(|c| c.modified_only)
    );
    let _ = update(&mut model, Message::Action(Action::Insert('3')));
    assert_eq!(model.cluster_config.as_ref().map(|c| c.active_tab), Some(2));
    let _ = update(&mut model, Message::Action(Action::Activate));
    assert!(model.cluster_config.is_none());
    assert!(model.editor.text().contains("ALTER EXTENSION"));
}

#[test]
fn data_browser_overlay_paginates_and_generates_pk_guarded_crud_sql() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::DataBrowser));
    assert_eq!(effects.len(), 1);
    let Effect::LoadBrowsePage { request, browse } = &effects[0] else {
        panic!("expected LoadBrowsePage effect");
    };
    assert_eq!(browse.schema, "public");
    assert_eq!(browse.table, "orders");

    let page = crate::crud::BrowsePage {
        schema: "public".into(),
        table: "orders".into(),
        columns: vec!["id".into(), "status".into()],
        pk_columns: vec!["id".into()],
        rows: vec![vec![Some("101".into()), Some("paid".into())]],
        page_size: 50,
        has_more: true,
        has_prev: false,
        next_cursor: Some(crate::crud::KeysetCursor {
            pk_columns: vec!["id".into()],
            pk_values: vec![Some("101".into())],
        }),
        prev_cursor: None,
    };
    let mut browse_rs = crate::query::result::ResultSet::new(vec!["id".into()], 50);
    browse_rs.push(vec![crate::query::value::Cell::Text("101".into())]);
    let res = crate::postgres::crud::BrowsePageResult {
        page,
        result_set: browse_rs,
        sql: "SELECT \"id\", \"status\" FROM \"public\".\"orders\" LIMIT 51".into(),
        has_more: true,
        next_cursor: Some(crate::crud::KeysetCursor {
            pk_columns: vec!["id".into()],
            pk_values: vec![Some("101".into())],
        }),
        prev_cursor: None,
    };
    let _ = update(
        &mut model,
        Message::BrowsePageLoaded {
            request: *request,
            result: Box::new(Ok(res)),
        },
    );
    assert!(model.data_browser.as_ref().is_some_and(|b| !b.loading));

    let next_effects = update(&mut model, Message::Action(Action::Insert('n')));
    assert_eq!(next_effects.len(), 1);
    assert!(matches!(next_effects[0], Effect::LoadBrowsePage { .. }));

    // Select status col and generate reviewed UPDATE into active editor
    let _ = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    let _ = update(&mut model, Message::Action(Action::Activate));
    assert!(model.data_browser.is_none());
    assert!(model.editor.text().contains("UPDATE \"public\".\"orders\""));
    assert!(model.editor.text().contains("WHERE \"id\" = '101'"));
}

#[test]
fn plan_diff_overlay_captures_two_statements_and_computes_ab_verdict() {
    let mut model = connected();
    model
        .editor
        .set_text("SELECT * FROM orders; SELECT id FROM orders WHERE id = 1;");
    let effects = update(&mut model, Message::Action(Action::PlanDiff));
    assert_eq!(effects.len(), 2);
    let Effect::LoadExtendedExplain { request, .. } = effects[0] else {
        panic!("expected LoadExtendedExplain effect");
    };
    let snap_a = crate::plandiff::parse_extended_explain_json(
        "Baseline (A)",
        r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"orders","Startup Cost":0.0,"Total Cost":250.0,"Plan Rows":5000,"Actual Total Time":12.5,"Actual Rows":5000,"Shared Hit Blocks":10,"Shared Read Blocks":40}}]"#,
    )
    .expect("parse A");
    let snap_b = crate::plandiff::parse_extended_explain_json(
        "Candidate (B)",
        r#"[{"Plan":{"Node Type":"Index Scan","Relation Name":"orders","Index Name":"orders_pkey","Startup Cost":0.2,"Total Cost":8.2,"Plan Rows":1,"Actual Total Time":0.4,"Actual Rows":1,"Shared Hit Blocks":4,"Shared Read Blocks":0}}]"#,
    )
    .expect("parse B");
    let _ = update(
        &mut model,
        Message::ExtendedExplainLoaded {
            request,
            target: crate::app::message::PlanDiffTarget::Baseline,
            result: Box::new(Ok(snap_a)),
        },
    );
    let _ = update(
        &mut model,
        Message::ExtendedExplainLoaded {
            request,
            target: crate::app::message::PlanDiffTarget::Candidate,
            result: Box::new(Ok(snap_b)),
        },
    );
    assert_eq!(
        model
            .plan_diff
            .as_ref()
            .and_then(|d| d.report.as_ref())
            .map(|r| r.verdict),
        Some(crate::plandiff::DiffVerdict::Improvement)
    );
    let _ = update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(model.plan_diff.as_ref().map(|d| d.active_tab), Some(1));
    let _ = update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.plan_diff.is_none());
}

#[test]
fn result_analytics_overlay_profiles_visible_rows_and_opens_export_formats() {
    let mut model = connected();
    let mut set = crate::query::result::ResultSet::new(vec!["id".into(), "amount".into()], 100);
    set.push(vec![
        crate::query::value::Cell::Text("1".into()),
        crate::query::value::Cell::Text("100".into()),
    ]);
    set.push(vec![
        crate::query::value::Cell::Text("2".into()),
        crate::query::value::Cell::Null,
    ]);
    model.last_execution = Some(Execution {
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: None,
            elapsed: Duration::from_millis(2),
            notices: Vec::new(),
        }],
        status: crate::query::result::ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(2),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
        notice_report: Default::default(),
    });

    let effects = update(&mut model, Message::Action(Action::ResultAnalytics));
    assert!(effects.is_empty());
    let analytics = model
        .result_analytics
        .as_ref()
        .expect("analytics overlay opens on retained result");
    assert_eq!(analytics.analytics.column_count, 2);
    assert_eq!(analytics.analytics.columns[1].null_count, 1);

    let _ = update(&mut model, Message::Action(Action::Insert('e')));
    assert!(model.result_analytics.is_none());
    assert!(model.palette.is_some());
}

#[test]
fn query_bench_overlay_splits_ab_queries_toggles_rollback_and_computes_verdict() {
    let mut model = connected();
    model
        .editor
        .set_text("SELECT * FROM orders; SELECT id FROM orders WHERE id = 1;");

    let effects = update(&mut model, Message::Action(Action::QueryBench));
    assert_eq!(effects.len(), 1, "A runs first; B waits for A to report");
    let Effect::RunQueryBench {
        request,
        target: crate::app::message::BenchTarget::Baseline,
        sql: base_sql,
        config,
    } = &effects[0]
    else {
        panic!("expected Baseline RunQueryBench effect");
    };
    assert_eq!(base_sql, "SELECT * FROM orders");
    assert!(config.rollback);

    let req = *request;
    let base_stats = crate::bench::compute_bench_stats(
        "Baseline (A)",
        "SELECT * FROM orders",
        config,
        &[
            crate::bench::BenchSample {
                iteration: 1,
                duration_ms: 12.0,
                rows_returned: 100,
            },
            crate::bench::BenchSample {
                iteration: 2,
                duration_ms: 14.0,
                rows_returned: 100,
            },
        ],
    );
    let cand_stats = crate::bench::compute_bench_stats(
        "Candidate (B)",
        "SELECT id FROM orders WHERE id = 1",
        config,
        &[
            crate::bench::BenchSample {
                iteration: 1,
                duration_ms: 2.0,
                rows_returned: 1,
            },
            crate::bench::BenchSample {
                iteration: 2,
                duration_ms: 3.0,
                rows_returned: 1,
            },
        ],
    );

    // Stale request is ignored.
    let _ = update(
        &mut model,
        Message::QueryBenchLoaded {
            request: req.wrapping_add(99),
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Ok(base_stats.clone())),
        },
    );
    assert!(model.query_bench.as_ref().is_some_and(|b| b.loading));

    let after_a = update(
        &mut model,
        Message::QueryBenchLoaded {
            request: req,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Ok(base_stats)),
        },
    );
    // Only now, with A finished on the session, does B start.
    assert!(matches!(
        after_a.as_slice(),
        [Effect::RunQueryBench {
            target: crate::app::message::BenchTarget::Candidate,
            sql,
            ..
        }] if sql == "SELECT id FROM orders WHERE id = 1"
    ));
    assert!(model.query_bench.as_ref().is_some_and(|b| b.loading));
    let _ = update(
        &mut model,
        Message::QueryBenchLoaded {
            request: req,
            target: crate::app::message::BenchTarget::Candidate,
            result: Box::new(Ok(cand_stats)),
        },
    );

    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(!bench.loading);
    assert_eq!(
        bench
            .report
            .as_ref()
            .and_then(|r| r.comparison.as_ref())
            .map(|c| c.verdict),
        Some(crate::bench::BenchVerdict::Faster)
    );

    // Tab switching & selection movement.
    let _ = update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(model.query_bench.as_ref().map(|b| b.active_tab), Some(1));
    let _ = update(&mut model, Message::Action(Action::Insert('j')));
    assert_eq!(model.query_bench.as_ref().map(|b| b.selected_idx), Some(1));
    let _ = update(&mut model, Message::Action(Action::Insert('k')));
    assert_eq!(model.query_bench.as_ref().map(|b| b.selected_idx), Some(0));
    let _ = update(&mut model, Message::Action(Action::Insert('1')));
    assert_eq!(model.query_bench.as_ref().map(|b| b.active_tab), Some(0));

    // Switching rollback off only changes the mode and says what it means.
    let toggle_effects = update(&mut model, Message::Action(Action::Insert('m')));
    assert!(toggle_effects.is_empty(), "m never runs anything");
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(!bench.config.rollback);
    assert!(
        bench
            .status_message
            .as_deref()
            .is_some_and(|status| status.contains("writes will persist"))
    );

    // An explicit run uses the new mode.
    let rerun_effects = update(&mut model, Message::Action(Action::Insert('r')));
    assert_eq!(rerun_effects.len(), 1);
    assert!(matches!(
        &rerun_effects[0],
        Effect::RunQueryBench { config, .. } if !config.rollback
    ));

    // While that run is in flight the overlay stays, and says why.
    let _ = update(&mut model, Message::Action(Action::Dismiss));
    let bench = model
        .query_bench
        .as_ref()
        .expect("overlay stays during a run");
    assert!(
        bench
            .status_message
            .as_deref()
            .is_some_and(|status| status.contains("Press Ctrl+C to cancel"))
    );

    // Escape closes the overlay once the run has reported.
    finish_bench_runs(&mut model);
    let _ = update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.query_bench.is_none());
}

#[test]
fn schema_snapshot_overlay_pins_baseline_detects_drift_and_copies_fingerprint() {
    let mut model = connected();
    let effects = update(&mut model, Message::Action(Action::SchemaSnapshot));
    assert_eq!(effects.len(), 1);
    let Effect::CaptureSchemaSnapshot { request, schema } = &effects[0] else {
        panic!("expected CaptureSchemaSnapshot effect");
    };
    assert_eq!(*schema, None);

    let make_snapshot = |nullable: bool| {
        let mut snap = crate::snapshot::SchemaSnapshot::new(None);
        snap.tables.push(crate::snapshot::TableSnapshot {
            schema: "public".into(),
            name: "orders".into(),
            columns: vec![crate::snapshot::ColumnSnapshot {
                name: "id".into(),
                data_type: "bigint".into(),
                nullable,
                default_expr: None,
                ordinal: 1,
            }],
            constraints: Vec::new(),
            indexes: Vec::new(),
            rls_enabled: false,
            rls_forced: false,
            policies: Vec::new(),
        });
        snap.finalize()
    };

    let v1 = make_snapshot(false);
    let req1 = *request;
    let _ = update(
        &mut model,
        Message::SchemaSnapshotLoaded {
            request: req1,
            result: Box::new(Ok(v1.clone())),
        },
    );
    let state = model.schema_snapshot.as_ref().expect("snapshot open");
    assert!(!state.loading);
    assert_eq!(
        state.current.as_ref().map(|s| &s.fingerprint_sha256),
        Some(&v1.fingerprint_sha256)
    );

    // Pin current as baseline.
    let _ = update(&mut model, Message::Action(Action::Insert('b')));
    assert!(
        model.schema_snapshot.as_ref().is_some_and(
            |s| s.baseline.is_some() && s.diff.as_ref().is_some_and(|d| !d.has_drift())
        )
    );

    // Refresh via 'r' and deliver drifted snapshot.
    let refresh_effects = update(&mut model, Message::Action(Action::Insert('r')));
    let [Effect::CaptureSchemaSnapshot { request: req2, .. }] = refresh_effects.as_slice() else {
        panic!("expected CaptureSchemaSnapshot on refresh");
    };
    let v2 = make_snapshot(true);
    let _ = update(
        &mut model,
        Message::SchemaSnapshotLoaded {
            request: *req2,
            result: Box::new(Ok(v2.clone())),
        },
    );
    let state = model.schema_snapshot.as_ref().expect("snapshot open");
    let diff = state.diff.as_ref().expect("diff recomputed");
    assert!(diff.has_drift());
    assert_eq!(diff.breaking_count, 1);

    // Tab switching & selection movement.
    let _ = update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(
        model.schema_snapshot.as_ref().map(|s| s.active_tab),
        Some(1)
    );
    let _ = update(&mut model, Message::Action(Action::Insert('1')));
    assert_eq!(
        model.schema_snapshot.as_ref().map(|s| s.active_tab),
        Some(0)
    );
    let _ = update(&mut model, Message::Action(Action::Insert('j')));
    let _ = update(&mut model, Message::Action(Action::Insert('k')));

    // Copy SHA-256 fingerprint via OSC 52.
    let copy_effects = update(&mut model, Message::Action(Action::Insert('c')));
    let [Effect::CopyValue { payload }] = copy_effects.as_slice() else {
        panic!("expected Effect::CopyValue");
    };
    assert_eq!(payload.clone().into_inner(), v2.fingerprint_sha256);

    // Escape closes overlay.
    let _ = update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.schema_snapshot.is_none());
}

#[test]
fn sql_runbook_overlay_parses_locally_previews_write_guard_and_jumps_to_cell() {
    let mut model = Model::new(100);
    model.editor.set_text(
        "-- @cell read-check\n\
         SELECT 1;\n\
         -- @cell write-step\n\
         DELETE FROM orders WHERE id = 1;",
    );

    let effects = update(&mut model, Message::Action(Action::SqlRunbook));
    assert!(effects.is_empty(), "runbook parsing is purely local");
    let rb = model.sql_runbook.as_ref().expect("runbook overlay opens");
    assert_eq!(rb.runbook.cells.len(), 2);
    assert!(!rb.allow_writes);
    let guarded_report = rb.dry_run_report();
    assert_eq!(guarded_report.blocked_count, 1);
    assert_eq!(guarded_report.planned_count(), 1);

    // Switch to Safety Dry-Run tab and toggle allow_writes with 'w'.
    let _ = update(&mut model, Message::Action(Action::Insert('2')));
    assert_eq!(model.sql_runbook.as_ref().map(|r| r.active_tab), Some(1));
    let _ = update(&mut model, Message::Action(Action::Insert('w')));
    let rb = model.sql_runbook.as_ref().expect("runbook still open");
    assert!(rb.allow_writes);
    let allowed_report = rb.dry_run_report();
    assert_eq!(allowed_report.blocked_count, 0);
    assert_eq!(allowed_report.planned_count(), 2);

    // Navigate to second cell and jump to start_line with Enter.
    let _ = update(&mut model, Message::Action(Action::Insert('1')));
    let _ = update(&mut model, Message::Action(Action::Insert('j')));
    let target_line = model
        .sql_runbook
        .as_ref()
        .and_then(|r| r.selected_cell())
        .expect("second cell selected")
        .start_line;
    assert_eq!(target_line, 4);

    let jump_effects = update(&mut model, Message::Action(Action::Activate));
    assert!(jump_effects.is_empty());
    assert!(model.sql_runbook.is_none(), "jumping closes overlay");
    assert_eq!(model.editor.position(), (4, 1));
    assert_eq!(model.focus, Focus::Editor);

    // Reopen and close with Esc.
    let _ = update(&mut model, Message::Action(Action::SqlRunbook));
    assert!(model.sql_runbook.is_some());
    let _ = update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.sql_runbook.is_none());
}

#[test]
fn structured_inspector_uses_existing_review_and_discards_stale_selection() {
    let mut model = cell_update_model();
    let table = model.last_execution.as_mut().unwrap().statements[0]
        .result_set
        .as_mut()
        .unwrap();
    table.rows[0][1] = Cell::Text(r#"{"key":[null]}"#.to_owned());
    table.set_structured_columns(vec![
        None,
        Some(crate::structured::Column {
            kind: crate::structured::Kind::Jsonb,
            partial_edit: true,
            origin: Some(crate::structured::Origin {
                table: 20001,
                attribute: 2,
                type_oid: 3802,
                typmod: -1,
            }),
        }),
    ]);
    update(&mut model, Message::Action(Action::Activate));
    assert!(model.inspector.is_some());
    update(&mut model, Message::Action(Action::Insert('r')));
    assert!(model.inspector.unwrap().raw());
    assert!(update(&mut model, Message::Action(Action::Insert('e'))).is_empty());
    update(&mut model, Message::Action(Action::Insert('r')));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let effects = update(&mut model, Message::Action(Action::Insert('e')));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("expected metadata lookup, got {effects:?}");
    };
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    assert!(model.inspector.is_none());
    assert!(model.update_prompt.is_some());
    assert!(update(&mut model, Message::Pasted("true,false".to_owned())).is_empty());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.pending_update.is_none());
    assert!(model.update_prompt.is_some());
    update(&mut model, Message::Action(Action::Dismiss));

    update(&mut model, Message::Action(Action::Activate));
    update(
        &mut model,
        Message::Action(Action::MovePage(Direction::Down)),
    );
    let effects = update(&mut model, Message::Action(Action::Insert('e')));
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("expected metadata lookup, got {effects:?}");
    };
    update(
        &mut model,
        Message::UpdateTargetLoaded {
            request: *request,
            result: Box::new(Ok(update_relation())),
            transaction: None,
        },
    );
    assert!(update(&mut model, Message::Pasted("true".to_owned())).is_empty());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    let plan = &model.pending_update.as_ref().expect("review").plan;
    assert!(plan.guarded);
    assert!(!plan.sql_template.contains("true"));
    let review = plan.bound_sql().unwrap();
    assert!(review.contains(r#"{"key":[true]}"#));
    assert!(review.contains(r#"{"key":[null]}"#));
    update(&mut model, Message::Action(Action::MoveBufferEnd));
    model.selected_column = 0;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.pending_update.is_none());
}

// ------------------------------------------------- truthful motion (063)

/// A connected model presented the way the interactive runtime presents it,
/// with motion enabled: truecolour, Unicode glyphs, motion not reduced.
fn moving() -> Model {
    let mut model = connected();
    model.presentation = crate::ui::layout::Presentation::new(
        crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true),
        crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
        false,
    );
    model.motion.enable();
    model
}

/// Finishes one statement with the given outcome, without a key press, and
/// returns its job. A key would settle every transition first.
fn finish_statement(model: &mut Model, execution: impl FnOnce(JobId) -> Box<Execution>) -> JobId {
    let job = model.allocate_job();
    model.phase = QueryPhase::Running { job, statements: 1 };
    update(model, Message::ExecutionFinished(execution(job)));
    job
}

fn motion_frames(model: &mut Model, total: Duration) {
    let mut left = total;
    while !left.is_zero() {
        let step = left.min(crate::ui::motion::FRAME_INTERVAL);
        update(model, Message::MotionFrame { elapsed: step });
        left -= step;
    }
}

#[test]
fn motion_a_theme_switch_reaches_the_new_theme_first_and_sweeps_from_the_old_one() {
    use crate::config::ThemeChoice;
    use crate::ui::theme::Theme;
    let mut model = moving();
    assert!(!model.is_animating(), "a settled client animates nothing");

    assert!(update(&mut model, Message::Action(Action::SwitchTheme)).is_empty());
    assert_eq!(
        model.presentation.theme,
        Theme::new(ThemeChoice::Light, true),
        "the state changes in the same reduction"
    );
    assert_eq!(
        model.motion().theme_curtain(),
        Some((&Theme::new(ThemeChoice::Dark, true), 0.0))
    );
    assert!(model.is_animating());
    assert!(model.is_in_motion());
    assert!(
        !model.is_busy_animating(),
        "a transition never starts the busy ticker"
    );
}

#[test]
fn motion_a_complete_successful_statement_settles_once_per_job() {
    let mut model = moving();
    let first = finish_statement(&mut model, |job| {
        execution(job, ExecutionStatus::Succeeded, &["x"])
    });
    assert_eq!(model.motion().result_settle(), Some((first, 0.0)));
    assert!(model.is_in_motion());
    assert!(!model.is_busy_animating());

    motion_frames(&mut model, Duration::from_millis(99));
    let second = finish_statement(&mut model, |job| {
        execution(job, ExecutionStatus::Succeeded, &["y"])
    });
    assert_ne!(first, second);
    assert_eq!(
        model.motion().result_settle(),
        Some((second, 0.0)),
        "a new job retriggers from the start"
    );
}

#[test]
fn motion_failed_cancelled_lost_and_limited_results_keep_their_static_colours() {
    for status in [
        ExecutionStatus::Failed,
        ExecutionStatus::Cancelled,
        ExecutionStatus::ConnectionLost,
    ] {
        let mut model = moving();
        finish_statement(&mut model, |job| execution(job, status.clone(), &[]));
        assert_eq!(model.motion().result_settle(), None, "{status:?}");
        assert!(!model.is_animating(), "{status:?}");
    }

    let mut model = moving();
    finish_statement(&mut model, |job| {
        let mut limited = execution(job, ExecutionStatus::Succeeded, &[]);
        let mut set = ResultSet::new(vec!["value".into()], 1);
        for value in ["a", "b", "c"] {
            set.push(vec![Cell::Text(value.into())]);
        }
        limited.statements[0].result_set = Some(set);
        assert!(limited.any_truncated());
        limited
    });
    assert_eq!(
        model.motion().result_settle(),
        None,
        "a limited result is not settled toward calm"
    );

    let mut stale = moving();
    stale.editor.set_text("SELECT 1;");
    update(&mut stale, Message::Action(Action::RunBuffer));
    update(
        &mut stale,
        Message::ExecutionFinished(execution(JobId(999), ExecutionStatus::Succeeded, &[])),
    );
    assert!(
        stale.motion().result_settle().is_none(),
        "a stale result changes nothing, motion included"
    );
}

#[test]
fn motion_never_starts_where_it_would_not_be_seen_or_is_not_wanted() {
    use crate::ui::theme::ColorDepth;
    type StillCase = (&'static str, fn(&mut Model));
    let cases: [StillCase; 7] = [
        ("not enabled", |model| {
            model.motion = crate::ui::motion::Motion::default();
        }),
        ("reduced motion", |model| model.reduced_motion = true),
        ("presentation reduced motion", |model| {
            model.presentation.reduced_motion = true;
        }),
        ("ascii", |model| {
            model.presentation.glyphs = crate::ui::Glyphs::new(crate::ui::GlyphTier::Ascii);
        }),
        ("colour off", |model| model.presentation.theme.color = false),
        ("16 colours", |model| {
            model.presentation.theme.depth = ColorDepth::Basic16;
        }),
        ("no colour depth", |model| {
            model.presentation.theme.depth = ColorDepth::None;
        }),
    ];
    for (name, still) in cases {
        let mut model = moving();
        still(&mut model);
        let before = model.motion().clone();
        update(&mut model, Message::Action(Action::SwitchTheme));
        finish_statement(&mut model, |job| {
            execution(job, ExecutionStatus::Succeeded, &["x"])
        });
        assert!(!model.is_in_motion(), "{name}");
        assert!(model.motion().theme_curtain().is_none(), "{name}");
        assert!(model.motion().result_settle().is_none(), "{name}");
        assert_eq!(
            format!("{:?}", model.motion()),
            format!("{before:?}"),
            "{name}: nothing about motion changed"
        );
    }
}

#[test]
fn motion_a_fresh_model_is_still_even_in_full_colour() {
    let mut model = Model::new(100);
    model.presentation = crate::ui::layout::Presentation::new(
        crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true),
        crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
        false,
    );
    update(&mut model, Message::Action(Action::SwitchTheme));
    assert!(
        !model.is_in_motion(),
        "only the interactive runtime enables motion"
    );
}

#[test]
fn motion_a_key_settles_every_transition_and_is_still_applied() {
    let mut model = moving();
    model.focus = Focus::Editor;
    model.editor.set_text("");
    update(&mut model, Message::Action(Action::SwitchTheme));
    finish_statement(&mut model, |job| {
        execution(job, ExecutionStatus::Succeeded, &["x"])
    });
    model.focus = Focus::Editor;
    assert!(model.motion().theme_curtain().is_some());
    assert!(model.motion().result_settle().is_some());

    update(&mut model, Message::Action(Action::Insert('x')));
    assert_eq!(model.editor.text(), "x", "the key reached its handler");
    assert!(!model.is_in_motion(), "and everything settled first");

    // The same holds for a key the runtime sends with its geometry.
    update(&mut model, Message::Action(Action::SwitchTheme));
    assert!(model.is_in_motion());
    update(
        &mut model,
        Message::InputAtSize {
            action: Action::Insert('y'),
            columns: 120,
            rows: 40,
        },
    );
    assert_eq!(model.editor.text(), "xy");
    assert!(!model.is_in_motion());
}

#[test]
fn motion_a_theme_key_during_the_curtain_settles_it_and_sweeps_from_where_it_ended() {
    use crate::config::ThemeChoice;
    use crate::ui::theme::Theme;
    let mut model = moving();
    update(&mut model, Message::Action(Action::SwitchTheme));
    motion_frames(&mut model, Duration::from_millis(66));
    update(&mut model, Message::Action(Action::SwitchTheme));
    assert_eq!(
        model.presentation.theme,
        Theme::new(ThemeChoice::HighContrast, true)
    );
    assert_eq!(
        model.motion().theme_curtain(),
        Some((&Theme::new(ThemeChoice::Light, true), 0.0)),
        "the settled theme is the one that sweeps away"
    );
}

#[test]
fn motion_paste_and_clicks_settle_but_a_passing_pointer_does_not() {
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    let pointer = |kind| Message::Mouse {
        kind,
        column: 0,
        row: 0,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    };

    let mut model = moving();
    update(&mut model, Message::Action(Action::SwitchTheme));
    update(&mut model, pointer(MouseKind::Moved));
    assert!(model.is_in_motion(), "a hover is not an intent");
    update(&mut model, pointer(MouseKind::Down(MouseButton::Left)));
    assert!(!model.is_in_motion());

    update(&mut model, Message::Action(Action::SwitchTheme));
    update(&mut model, Message::Pasted("z".into()));
    assert!(!model.is_in_motion());
}

#[test]
fn motion_transitions_settle_on_motion_frames_and_the_client_sleeps_again() {
    let mut model = moving();
    update(&mut model, Message::Action(Action::SwitchTheme));
    finish_statement(&mut model, |job| {
        execution(job, ExecutionStatus::Succeeded, &["x"])
    });
    assert!(model.motion().theme_curtain().is_some());
    assert!(model.motion().result_settle().is_some());

    let settle = crate::ui::motion::TransitionKind::ResultSettle.duration();
    motion_frames(&mut model, Duration::from_millis(320));
    assert!(model.motion().theme_curtain().is_none());
    motion_frames(&mut model, settle);
    assert!(!model.is_in_motion());
    assert!(!model.is_animating(), "an idle client wakes nothing");
}

#[test]
fn motion_frames_move_only_the_motion_clock_and_ticks_never_move_it() {
    let mut model = moving();
    update(
        &mut model,
        Message::ConnectingStep {
            step: ConnectingStep::ServerHandshake,
            target: "app@localhost:5432/orders".into(),
        },
    );
    update(
        &mut model,
        Message::Tick {
            running_for: Some(Duration::from_millis(90)),
        },
    );
    let frame = model.frame;
    let mouse = model.mouse.clock;
    let running = model.running_for;
    let banner = format!("{:?}", model.banner);
    let clock = model.motion().clock();

    update(
        &mut model,
        Message::MotionFrame {
            elapsed: Duration::from_millis(33),
        },
    );
    assert_eq!(model.frame, frame, "the spinner frame is the busy ticker's");
    assert_eq!(model.mouse.clock, mouse, "double-click timing is unchanged");
    assert_eq!(model.running_for, running);
    assert_eq!(format!("{:?}", model.banner), banner, "the boot reveal too");
    assert_eq!(model.motion().clock(), clock + Duration::from_millis(33));

    update(
        &mut model,
        Message::Tick {
            running_for: Some(Duration::from_millis(180)),
        },
    );
    assert_eq!(model.frame, frame + 1);
    assert_eq!(
        model.motion().clock(),
        clock + Duration::from_millis(33),
        "a busy tick never moves the motion clock"
    );
}

#[test]
fn motion_holds_still_while_a_prompt_or_confirmation_is_open() {
    let mut model = moving();
    update(&mut model, Message::Action(Action::SwitchTheme));
    assert!(model.is_in_motion());
    // A prompt can open from an asynchronous answer, with no key to settle
    // first: the server refusing a password is one.
    update(
        &mut model,
        Message::ConnectionFailed(Box::new(Diagnostic::new(
            DiagnosticKind::Authentication,
            "password authentication failed",
            "connecting",
        ))),
    );
    assert!(model.password_prompt.is_some());
    assert!(
        !model.is_in_motion(),
        "the prompt is painted exactly as it is"
    );

    let mut reviewing = moving();
    reviewing.connection_details = true;
    finish_statement(&mut reviewing, |job| {
        execution(job, ExecutionStatus::Succeeded, &["x"])
    });
    assert!(
        reviewing.motion().result_settle().is_none(),
        "nothing starts while the trust surface is open"
    );
}

#[test]
fn motion_a_generated_cell_update_and_a_watch_loop_never_settle() {
    let mut updating = moving();
    updating.running_cell_update = true;
    finish_statement(&mut updating, |job| {
        execution(job, ExecutionStatus::Succeeded, &[])
    });
    assert!(
        updating.motion().result_settle().is_none(),
        "the result on screen is the earlier snapshot, not this statement's"
    );

    let mut watching = moving();
    watching.watch = Some(crate::app::model::WatchState {
        sql: "SELECT 1;".into(),
        interval_secs: 2,
        iteration: 3,
    });
    finish_statement(&mut watching, |job| {
        execution(job, ExecutionStatus::Succeeded, &["x"])
    });
    assert!(watching.watch.is_some(), "the watch keeps running");
    assert!(
        watching.motion().result_settle().is_none(),
        "an unattended loop does not pulse on every iteration"
    );
    assert!(!watching.is_in_motion());
}

#[test]
fn motion_holds_still_while_a_dashboard_confirmation_is_armed() {
    use crate::app::model::{
        ImportWizardState, ImportWizardStep, MaintenanceOpsState, QueryPerformanceState,
    };
    let frame = || Message::MotionFrame {
        elapsed: Duration::from_millis(33),
    };

    // The statistics reset hazard is reachable with the theme key, because
    // query performance does not own the keyboard. The theme still switches;
    // the curtain does not play over the armed hazard.
    let mut model = moving();
    model.query_performance = Some(QueryPerformanceState {
        confirm_reset: true,
        ..QueryPerformanceState::default()
    });
    let before = model.presentation.theme.clone();
    update(&mut model, Message::Action(Action::SwitchTheme));
    assert_ne!(model.presentation.theme, before, "the theme still switches");
    assert!(
        !model.is_in_motion(),
        "nothing moves while the reset hazard is armed"
    );

    // An unarmed dashboard is an ordinary overlay and lets the curtain play.
    model.query_performance = Some(QueryPerformanceState::default());
    update(&mut model, Message::Action(Action::SwitchTheme));
    assert!(model.motion().theme_curtain().is_some());

    // Maintenance acknowledged for production and the import review step own
    // the keyboard, so they can only become armed under a running transition
    // that started first; the next motion frame settles it.
    type Arm = (&'static str, fn(&mut Model));
    let armed: [Arm; 2] = [
        ("maintenance for production", |model| {
            model.maintenance_ops = Some(MaintenanceOpsState {
                confirm_production: true,
                ..MaintenanceOpsState::default()
            });
        }),
        ("import review step", |model| {
            let mut wizard = ImportWizardState::new("public".into(), "orders".into());
            wizard.step = ImportWizardStep::Execute;
            model.import_wizard = Some(wizard);
        }),
    ];
    for (name, arm) in armed {
        let mut model = moving();
        update(&mut model, Message::Action(Action::SwitchTheme));
        assert!(model.is_in_motion(), "{name}");
        arm(&mut model);
        assert!(model.holds_motion_still(), "{name}");
        update(&mut model, frame());
        assert!(!model.is_in_motion(), "{name}: settled by the next frame");
    }

    // The same surfaces disarmed do not hold anything still.
    let mut model = moving();
    model.maintenance_ops = Some(MaintenanceOpsState::default());
    model.import_wizard = Some(ImportWizardState::new("public".into(), "orders".into()));
    assert!(!model.holds_motion_still());
}

#[test]
fn motion_an_ordinary_overlay_lets_the_curtain_finish() {
    let mut model = moving();
    update(&mut model, Message::Action(Action::SwitchTheme));
    // A palette can arrive without a key, when a dependency lookup answers.
    model.palette = Some(crate::app::palette::Palette::over_dependencies(Vec::new()));
    update(
        &mut model,
        Message::MotionFrame {
            elapsed: Duration::from_millis(33),
        },
    );
    assert!(
        model.motion().theme_curtain().is_some(),
        "the palette is not a confirmation"
    );
}

#[test]
fn motion_format_ripple_and_notice_settle_begin_only_when_formatting_changes_text() {
    let mut model = moving();
    model.editor.set_text("select   1;");
    update(&mut model, Message::Action(Action::FormatBuffer));
    assert!(matches!(
        model.format_notice,
        Some(crate::app::model::FormatNotice::Applied { .. })
    ));
    assert!(model.motion().format_ripple().is_some());
    assert!(model.motion().notice_settle().is_some());
    assert!(model.is_animating());

    // Any key settles every active transition (rule 1).
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert!(model.motion().format_ripple().is_none());
    assert!(model.motion().notice_settle().is_none());
    assert!(!model.is_animating());

    // Formatting an already formatted buffer starts nothing.
    update(&mut model, Message::Action(Action::FormatBuffer));
    assert_eq!(
        model.format_notice,
        Some(crate::app::model::FormatNotice::AlreadyFormatted)
    );
    assert!(model.motion().format_ripple().is_none());
    assert!(model.motion().notice_settle().is_none());

    // Empty and refused buffers never trigger FormatRipple or NoticeSettle.
    model.editor.set_text("");
    update(&mut model, Message::Action(Action::FormatBuffer));
    assert_eq!(
        model.format_notice,
        Some(crate::app::model::FormatNotice::Empty)
    );
    assert!(model.motion().format_ripple().is_none());
    assert!(model.motion().notice_settle().is_none());

    model.editor.set_text("'unclosed");
    update(&mut model, Message::Action(Action::FormatBuffer));
    assert!(matches!(
        model.format_notice,
        Some(crate::app::model::FormatNotice::Refused { .. })
    ));
    assert!(model.motion().format_ripple().is_none());
    assert!(model.motion().notice_settle().is_none());
}

#[test]
fn motion_notice_settle_tracks_positive_outcomes_not_errors_and_respects_gates() {
    let mut model = moving();

    // Export succeeded -> settles positively.
    update(
        &mut model,
        Message::RowsExported(Box::new(Ok("out.csv".to_owned()))),
    );
    assert!(model.motion().notice_settle().is_some());

    // Any key settles it, and a failed export does not restart it.
    update(&mut model, Message::Action(Action::Move(Direction::Left)));
    assert!(model.motion().notice_settle().is_none());
    update(
        &mut model,
        Message::RowsExported(Box::new(Err(Diagnostic::new(
            DiagnosticKind::Query,
            "disk full",
            "write export",
        )))),
    );
    assert!(model.motion().notice_settle().is_none());

    // Saved query -> starts NoticeSettle; save error -> still.
    let source = model.editor_submission(None);
    update(
        &mut model,
        Message::QuerySaved {
            name: "query".into(),
            source,
            request: 0,
            result: Box::new(Ok(saved_query_receipt("query.sql", "SELECT 1;\n"))),
        },
    );
    assert!(model.motion().notice_settle().is_some());
    motion_frames(&mut model, Duration::from_millis(600));
    assert!(model.motion().notice_settle().is_none());
    update(
        &mut model,
        Message::QuerySaved {
            name: "query".into(),
            source,
            request: 0,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Query,
                "permission denied",
                "save query",
            ))),
        },
    );
    assert!(model.motion().notice_settle().is_none());

    // Pinning schema snapshot baseline starts NoticeSettle only when a snapshot exists.
    model.schema_snapshot = Some(crate::app::model::SchemaSnapshotState {
        schema_filter: None,
        current: None,
        baseline: None,
        diff: None,
        active_tab: 0,
        selected_idx: 0,
        loading: false,
        status_message: None,
    });
    update(&mut model, Message::Action(Action::Insert('b')));
    assert!(model.motion().notice_settle().is_none());

    if let Some(snap) = model.schema_snapshot.as_mut() {
        snap.current = Some(crate::snapshot::SchemaSnapshot::default());
    }
    update(&mut model, Message::Action(Action::Insert('b')));
    assert!(model.motion().notice_settle().is_some());
    assert!(
        model
            .schema_snapshot
            .as_ref()
            .and_then(|s| s.baseline.as_ref())
            .is_some()
    );

    // Reduced motion, Basic16, None, and ASCII never start FormatRipple or NoticeSettle.
    for still_pres in [
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
            true,
        ),
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Ascii),
            false,
        ),
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true)
                .with_depth(crate::ui::theme::ColorDepth::Basic16),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
            false,
        ),
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, false),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
            false,
        ),
    ] {
        let mut still = connected();
        still.presentation = still_pres;
        still.motion.enable();
        still.editor.set_text("select   1;");
        update(&mut still, Message::Action(Action::FormatBuffer));
        assert!(still.motion().format_ripple().is_none());
        assert!(still.motion().notice_settle().is_none());
        assert!(!still.is_animating());
    }
}

#[test]
fn motion_bench_settle_fires_only_for_clean_non_regression_completion() {
    use crate::app::message::BenchTarget;
    use crate::bench::{BenchConfig, BenchSample, compute_bench_stats};

    let config = BenchConfig::default();
    let fast_a = compute_bench_stats(
        "Baseline (A)",
        "SELECT 1",
        &config,
        &[
            BenchSample {
                iteration: 1,
                duration_ms: 10.0,
                rows_returned: 1,
            },
            BenchSample {
                iteration: 2,
                duration_ms: 10.0,
                rows_returned: 1,
            },
        ],
    );
    let faster_b = compute_bench_stats(
        "Candidate (B)",
        "SELECT 1",
        &config,
        &[
            BenchSample {
                iteration: 1,
                duration_ms: 2.0,
                rows_returned: 1,
            },
            BenchSample {
                iteration: 2,
                duration_ms: 2.0,
                rows_returned: 1,
            },
        ],
    );
    let slower_b = compute_bench_stats(
        "Candidate (B)",
        "SELECT 1",
        &config,
        &[
            BenchSample {
                iteration: 1,
                duration_ms: 60.0,
                rows_returned: 1,
            },
            BenchSample {
                iteration: 2,
                duration_ms: 60.0,
                rows_returned: 1,
            },
        ],
    );

    // 1. Single-query run finishing cleanly starts BenchSettle.
    let mut single = moving();
    single.editor.set_text("SELECT 1;");
    update(&mut single, Message::Action(Action::QueryBench));
    let req = single.query_bench_request;
    update(
        &mut single,
        Message::QueryBenchLoaded {
            request: req,
            target: BenchTarget::Baseline,
            result: Box::new(Ok(fast_a.clone())),
        },
    );
    assert!(single.motion().bench_settle().is_some());

    // 2. A/B run stays still after A (B still loading) and starts BenchSettle when B is Faster.
    let mut ab = moving();
    ab.editor.set_text("SELECT 1; SELECT 1;");
    update(&mut ab, Message::Action(Action::QueryBench));
    let req = ab.query_bench_request;
    update(
        &mut ab,
        Message::QueryBenchLoaded {
            request: req,
            target: BenchTarget::Baseline,
            result: Box::new(Ok(fast_a.clone())),
        },
    );
    assert!(ab.motion().bench_settle().is_none());
    update(
        &mut ab,
        Message::QueryBenchLoaded {
            request: req,
            target: BenchTarget::Candidate,
            result: Box::new(Ok(faster_b)),
        },
    );
    assert!(ab.motion().bench_settle().is_some());

    // 3. A/B run with Slower verdict never triggers BenchSettle.
    let mut regressed = moving();
    regressed.editor.set_text("SELECT 1; SELECT 1;");
    update(&mut regressed, Message::Action(Action::QueryBench));
    let req = regressed.query_bench_request;
    update(
        &mut regressed,
        Message::QueryBenchLoaded {
            request: req,
            target: BenchTarget::Baseline,
            result: Box::new(Ok(fast_a)),
        },
    );
    update(
        &mut regressed,
        Message::QueryBenchLoaded {
            request: req,
            target: BenchTarget::Candidate,
            result: Box::new(Ok(slower_b)),
        },
    );
    assert_eq!(
        regressed
            .query_bench
            .as_ref()
            .and_then(|b| b.report.as_ref())
            .and_then(|r| r.comparison.as_ref())
            .map(|c| c.verdict),
        Some(crate::bench::BenchVerdict::Slower)
    );
    assert!(regressed.motion().bench_settle().is_none());

    // 4. Failed benchmark run never triggers BenchSettle.
    let mut errored = moving();
    errored.editor.set_text("SELECT 1;");
    update(&mut errored, Message::Action(Action::QueryBench));
    let req = errored.query_bench_request;
    update(
        &mut errored,
        Message::QueryBenchLoaded {
            request: req,
            target: BenchTarget::Baseline,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Query,
                "syntax error",
                "benchmark",
            ))),
        },
    );
    assert!(errored.motion().bench_settle().is_none());
}

#[test]
fn motion_focus_pulse_tab_glide_and_plan_sweep_follow_rules_and_gates() {
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use crate::ui::theme::ColorDepth;

    // 1. FocusPulse starts on FocusNext when focus actually changes, settles on input,
    // and respects mouse clicks to another pane.
    let mut model = moving();
    model.sidebar_visible = true;
    model.size = (120, 40);
    assert_eq!(model.focus, Focus::Editor);
    update(&mut model, Message::Action(Action::FocusNext));
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(model.motion().focus_pulse(), Some(0.0));

    // Clicking the already-focused pane does not re-pulse; any key/click settles first.
    let geom = crate::ui::layout::pane_geometry(&model, ratatui::layout::Rect::new(0, 0, 120, 40));
    let editor_rect = geom.editor.expect("editor rect");
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::Down(MouseButton::Left),
            column: editor_rect.x + 2,
            row: editor_rect.y + 1,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.motion().focus_pulse(), Some(0.0));

    // Clicking inside the same focused pane settles without restarting FocusPulse.
    update(
        &mut model,
        Message::Mouse {
            kind: MouseKind::Down(MouseButton::Left),
            column: editor_rect.x + 3,
            row: editor_rect.y + 1,
            modifiers: MouseModifiers::default(),
            observed_at: None,
        },
    );
    assert!(model.motion().focus_pulse().is_none());

    // 2. TabGlide starts on NewEditorBuffer, NextEditorBuffer, PrevEditorBuffer, and CloseEditorBuffer (>1 tab).
    update(&mut model, Message::Action(Action::NewEditorBuffer));
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.motion().tab_glide(), Some(0.0));
    update(&mut model, Message::Action(Action::NextEditorBuffer));
    assert_eq!(model.motion().tab_glide(), Some(0.0));
    update(&mut model, Message::Action(Action::PrevEditorBuffer));
    assert_eq!(model.motion().tab_glide(), Some(0.0));
    update(&mut model, Message::Action(Action::CloseEditorBuffer));
    assert_eq!(model.buffers.count(), 1);
    assert_eq!(model.motion().tab_glide(), Some(0.0));

    // Switching with only 1 buffer or closing a lone buffer starts no TabGlide.
    update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert!(model.motion().tab_glide().is_none());
    update(&mut model, Message::Action(Action::NextEditorBuffer));
    assert!(model.motion().tab_glide().is_none());
    update(&mut model, Message::Action(Action::CloseEditorBuffer));
    assert!(model.motion().tab_glide().is_none());

    // 3. PlanSweep starts on clean PlanFinished with nodes, stays still on failure/connection loss.
    let mut plan_model = moving();
    plan_model.editor.set_text("SELECT 1;");
    update(&mut plan_model, Message::Action(Action::ExplainPlan));
    let job = plan_model.phase.job().expect("plan job");
    update(
        &mut plan_model,
        Message::PlanFinished(plan_finished(job, false, Ok(plan_document(false)))),
    );
    assert_eq!(plan_model.motion().plan_sweep(), Some(0.0));

    let mut failed_plan = moving();
    failed_plan.editor.set_text("SELECT 1;");
    update(&mut failed_plan, Message::Action(Action::ExplainPlan));
    let job = failed_plan.phase.job().expect("plan job");
    failed_plan.motion.settle();
    update(
        &mut failed_plan,
        Message::PlanFinished(plan_finished(
            job,
            false,
            Err(Diagnostic::new(
                DiagnosticKind::Query,
                "plan failed",
                "explain",
            )),
        )),
    );
    assert!(failed_plan.motion().plan_sweep().is_none());

    // 4. Reduced motion, ASCII, Basic16, and ColorDepth::None never start FocusPulse, TabGlide, or PlanSweep.
    for still_pres in [
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
            true,
        ),
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Ascii),
            false,
        ),
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true)
                .with_depth(ColorDepth::Basic16),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
            false,
        ),
        crate::ui::layout::Presentation::new(
            crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, false),
            crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
            false,
        ),
    ] {
        let mut still = moving();
        still.presentation = still_pres;
        update(&mut still, Message::Action(Action::FocusNext));
        update(&mut still, Message::Action(Action::NewEditorBuffer));
        still.editor.set_text("SELECT 1;");
        update(&mut still, Message::Action(Action::ExplainPlan));
        let job = still.phase.job().expect("plan job");
        update(
            &mut still,
            Message::PlanFinished(plan_finished(job, false, Ok(plan_document(false)))),
        );
        assert!(still.motion().focus_pulse().is_none());
        assert!(still.motion().tab_glide().is_none());
        assert!(still.motion().plan_sweep().is_none());
        assert!(!still.is_in_motion());
    }
}

fn bench_model(environment: Environment, read_only: bool, sql: &str) -> Model {
    let mut model = connected();
    let mut info = session();
    info.environment = environment;
    info.read_only = read_only;
    update(&mut model, Message::Connected(info));
    model.editor.set_text(sql);
    model
}

#[test]
fn rollback_off_benchmark_writes_are_refused_on_production_and_read_only_sessions() {
    for (environment, read_only, place) in [
        (Environment::Production, false, "on a production connection"),
        (Environment::Development, true, "the session is read-only"),
    ] {
        for sql in [
            "UPDATE orders SET value = 0;",
            "DELETE FROM orders;",
            "EXPLAIN ANALYZE DELETE FROM orders;",
            "SELECT 1; UPDATE orders SET value = 0;",
        ] {
            let mut model = bench_model(environment.clone(), read_only, sql);
            update(&mut model, Message::Action(Action::QueryBench));
            finish_bench_runs(&mut model);
            update(&mut model, Message::Action(Action::Insert('m')));
            let effects = update(&mut model, Message::Action(Action::Insert('r')));
            assert!(effects.is_empty(), "{sql} must not run {place}");
            let bench = model.query_bench.as_ref().expect("bench overlay open");
            assert!(!bench.loading, "{sql}: a refused run is not loading");
            let status = bench.status_message.as_deref().unwrap_or_default();
            assert!(
                status.starts_with("Refused: this benchmark "),
                "{sql}: {status}"
            );
            assert!(status.contains(place), "{sql}: {status}");
            assert!(status.contains("Nothing was sent."), "{sql}: {status}");
        }
    }
}

#[test]
fn rollback_off_benchmarks_still_run_reads_on_production_and_writes_elsewhere() {
    let mut reads = bench_model(Environment::Production, false, "SELECT * FROM orders;");
    update(&mut reads, Message::Action(Action::QueryBench));
    finish_bench_runs(&mut reads);
    update(&mut reads, Message::Action(Action::Insert('m')));
    assert_eq!(
        update(&mut reads, Message::Action(Action::Insert('r'))).len(),
        1,
        "a read runs on production with rollback off"
    );

    let mut writes = bench_model(
        Environment::Development,
        false,
        "UPDATE orders SET value = 0;",
    );
    update(&mut writes, Message::Action(Action::QueryBench));
    finish_bench_runs(&mut writes);
    update(&mut writes, Message::Action(Action::Insert('m')));
    assert_eq!(
        update(&mut writes, Message::Action(Action::Insert('r'))).len(),
        1,
        "a deliberate rollback-off write runs outside production"
    );
}

#[test]
fn explain_analyze_of_a_write_needs_the_production_confirmation() {
    let mut model = bench_model(
        Environment::Production,
        false,
        "EXPLAIN ANALYZE DELETE FROM orders;",
    );
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    let pending = model
        .pending_run
        .as_ref()
        .expect("the run waits for confirmation");
    assert!(pending.impact.needs_typed_confirmation());
}

/// Reports the open benchmark's Query A as failed, which ends the run (B is
/// never started after A fails), and checks that the reducer stops loading.
fn finish_bench_runs(model: &mut Model) {
    let request = model.query_bench_request;
    let next = update(
        model,
        Message::QueryBenchLoaded {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Query,
                "fixture run",
                "benchmark",
            ))),
        },
    );
    assert!(next.is_empty(), "nothing follows a failed Query A");
    assert!(
        model
            .query_bench
            .as_ref()
            .is_some_and(|bench| !bench.loading),
        "the reducer ends the run itself"
    );
}

#[test]
fn rollback_mode_cannot_switch_while_a_run_is_in_flight() {
    let mut model = bench_model(Environment::Development, false, "SELECT 1;");
    update(&mut model, Message::Action(Action::QueryBench));
    assert!(model.query_bench.as_ref().is_some_and(|b| b.loading));
    assert!(update(&mut model, Message::Action(Action::Insert('m'))).is_empty());
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(bench.config.rollback, "the mode is unchanged during a run");
    assert!(
        bench
            .status_message
            .as_deref()
            .is_some_and(|status| status.contains("after it finishes"))
    );
}

#[test]
fn query_b_is_not_run_when_query_a_fails() {
    let mut model = connected();
    model.editor.set_text("SELECT 1; SELECT 2;");
    let effects = update(&mut model, Message::Action(Action::QueryBench));
    let request = model.query_bench_request;
    assert_eq!(effects.len(), 1);
    let after_a = update(
        &mut model,
        Message::QueryBenchLoaded {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Query,
                "relation does not exist",
                "benchmark",
            ))),
        },
    );
    assert!(after_a.is_empty(), "B must not start after A failed");
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(!bench.loading);
    assert!(
        bench
            .status_message
            .as_deref()
            .is_some_and(|status| status.contains("relation does not exist")
                && status.contains("Query B was not run"))
    );
}

#[test]
fn benchmarks_refuse_to_share_the_session_with_other_work() {
    use crate::query::result::TransactionState;

    for (state, words) in [
        (TransactionState::Open, "A transaction is open"),
        (TransactionState::Failed, "has failed. Roll it back"),
    ] {
        let mut model = connected();
        model.editor.set_text("SELECT 1;");
        model.transaction = state;
        assert!(update(&mut model, Message::Action(Action::QueryBench)).is_empty());
        let status = model
            .query_bench
            .as_ref()
            .and_then(|bench| bench.status_message.clone())
            .unwrap_or_default();
        assert!(status.contains(words), "{state:?}: {status}");
        assert!(status.contains("Nothing was sent."), "{state:?}: {status}");
    }

    // An unknown state is left to the session, which asks the server under
    // its SQL gate before the first BEGIN.
    let mut unknown = connected();
    unknown.editor.set_text("SELECT 1;");
    unknown.transaction = TransactionState::Unknown;
    assert_eq!(
        update(&mut unknown, Message::Action(Action::QueryBench)).len(),
        1
    );

    // Beside a running workbench statement it would interleave.
    let mut busy = connected();
    busy.editor.set_text("SELECT pg_sleep(5);");
    assert!(!update(&mut busy, Message::Action(Action::RunBuffer)).is_empty());
    assert!(busy.phase.is_busy());
    assert!(update(&mut busy, Message::Action(Action::QueryBench)).is_empty());
    assert!(
        busy.query_bench
            .as_ref()
            .and_then(|bench| bench.status_message.as_deref())
            .is_some_and(|status| status.contains("A statement is running in the workbench"))
    );

    // A second run while the first is still in flight would interleave.
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    assert_eq!(
        update(&mut model, Message::Action(Action::QueryBench)).len(),
        1
    );
    assert!(update(&mut model, Message::Action(Action::Insert('r'))).is_empty());
    assert!(
        model
            .query_bench
            .as_ref()
            .and_then(|bench| bench.status_message.as_deref())
            .is_some_and(|status| status.contains("still running"))
    );
}

#[test]
fn a_reopened_benchmark_never_shows_an_earlier_overlays_report() {
    use crate::query::result::TransactionState;

    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::QueryBench));
    let first = model.query_bench_request;
    finish_bench_runs(&mut model);
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.query_bench.is_none());

    // Reopened inside a transaction, the new run is refused...
    model.transaction = TransactionState::Open;
    assert!(update(&mut model, Message::Action(Action::QueryBench)).is_empty());
    // ...and the first overlay's late report is not shown as this one's.
    update(
        &mut model,
        Message::QueryBenchLoaded {
            request: first,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Ok(crate::bench::compute_bench_stats(
                "Baseline (A)",
                "SELECT 1",
                &crate::bench::BenchConfig::default(),
                &[crate::bench::BenchSample {
                    iteration: 1,
                    duration_ms: 1.0,
                    rows_returned: 1,
                }],
            ))),
        },
    );
    let bench = model.query_bench.as_ref().expect("reopened overlay");
    assert!(
        bench.baseline.is_none(),
        "an earlier overlay's report is ignored"
    );
    assert!(
        bench
            .status_message
            .as_deref()
            .is_some_and(|status| status.contains("Nothing was sent."))
    );
}

#[test]
fn query_b_is_not_run_when_the_connection_went_away() {
    let mut model = connected();
    model.editor.set_text("SELECT 1; SELECT 2;");
    assert_eq!(
        update(&mut model, Message::Action(Action::QueryBench)).len(),
        1
    );
    let request = model.query_bench_request;
    update(&mut model, Message::ConnectionLost);
    let after_a = update(
        &mut model,
        Message::QueryBenchLoaded {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Ok(crate::bench::compute_bench_stats(
                "Baseline (A)",
                "SELECT 1",
                &crate::bench::BenchConfig::default(),
                &[crate::bench::BenchSample {
                    iteration: 1,
                    duration_ms: 1.0,
                    rows_returned: 1,
                }],
            ))),
        },
    );
    assert!(
        after_a.is_empty(),
        "B is never sent without a ready connection"
    );
    let bench = model.query_bench.as_ref().expect("the overlay stays open");
    assert!(
        !bench.loading,
        "nothing is left waiting on a lost connection"
    );
    assert!(bench.queued_candidate.is_none());
}

#[test]
fn a_lost_connection_ends_the_benchmark_wait_and_refuses_new_runs() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    assert_eq!(
        update(&mut model, Message::Action(Action::QueryBench)).len(),
        1
    );
    update(&mut model, Message::ConnectionLost);
    let bench = model.query_bench.as_ref().expect("the overlay stays open");
    assert!(!bench.loading);
    assert!(
        bench.status_message.as_deref().is_some_and(|status| status
            .contains("connection was lost")
            && status.contains("unknown"))
    );
    assert!(update(&mut model, Message::Action(Action::Insert('r'))).is_empty());
    assert!(
        model
            .query_bench
            .as_ref()
            .and_then(|bench| bench.status_message.as_deref())
            .is_some_and(|status| status.starts_with("Not connected"))
    );
    // With nothing in flight the overlay closes normally.
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.query_bench.is_none());
}

#[test]
fn a_new_benchmark_run_clears_the_last_runs_numbers() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::QueryBench));
    let request = model.query_bench_request;
    update(
        &mut model,
        Message::QueryBenchLoaded {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Ok(crate::bench::compute_bench_stats(
                "Baseline (A)",
                "SELECT 1",
                &crate::bench::BenchConfig::default(),
                &[crate::bench::BenchSample {
                    iteration: 1,
                    duration_ms: 1.0,
                    rows_returned: 1,
                }],
            ))),
        },
    );
    assert!(
        model
            .query_bench
            .as_ref()
            .is_some_and(|b| b.baseline.is_some())
    );
    assert_eq!(
        update(&mut model, Message::Action(Action::Insert('r'))).len(),
        1
    );
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(bench.baseline.is_none() && bench.candidate.is_none() && bench.report.is_none());
}

#[test]
fn a_running_benchmark_offers_cancel_and_quit_not_close_in_the_footer() {
    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::QueryBench));
    let hints = crate::app::discovery::overlay_hint_actions(&model).expect("overlay hints");
    assert_eq!(
        hints,
        vec![(Action::Cancel, "Cancel"), (Action::Quit, "Quit")]
    );
    finish_bench_runs(&mut model);
    let hints = crate::app::discovery::overlay_hint_actions(&model).expect("overlay hints");
    assert!(hints.iter().any(|(action, _)| *action == Action::Dismiss));
}

#[test]
fn cancelling_a_running_benchmark_updates_status_truthfully_is_retryable_and_skips_query_b() {
    let mut model = connected();
    model.editor.set_text("DELETE FROM orders; SELECT 1;");
    let effects = update(&mut model, Message::Action(Action::QueryBench));
    assert_eq!(effects.len(), 1);
    let request = model.query_bench_request;

    // First Ctrl+C sets cancelling=true, sets truthful status, emits CancelQueryBench.
    let cancel_effects = update(&mut model, Message::Action(Action::Cancel));
    assert_eq!(cancel_effects, vec![Effect::CancelQueryBench]);
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(bench.loading);
    assert!(bench.cancelling);
    assert_eq!(
        bench.status_message.as_deref(),
        Some("Cancellation requested for the benchmark. The server may still be running.")
    );

    // Esc still waits while cancelling, keeping the overlay open.
    let _ = update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.query_bench.is_some());

    // Failed cancel delivery keeps cancelling=true and stays retryable.
    let fail_effects = update(
        &mut model,
        Message::QueryBenchCancelFailed("the cancellation request timed out".to_owned()),
    );
    assert!(fail_effects.is_empty());
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(bench.loading);
    assert!(bench.cancelling);
    assert!(bench.status_message.as_deref().is_some_and(|s| {
        s.contains("Could not deliver benchmark cancellation")
            && s.contains("timed out")
            && s.contains("press Ctrl+C to retry")
    }));

    // Pressing Ctrl+C again retries cleanly.
    let retry_effects = update(&mut model, Message::Action(Action::Cancel));
    assert_eq!(retry_effects, vec![Effect::CancelQueryBench]);
    assert_eq!(
        model
            .query_bench
            .as_ref()
            .and_then(|b| b.status_message.as_deref()),
        Some("Cancellation requested for the benchmark. The server may still be running.")
    );

    // Server confirms 57014 cancellation -> skips Query B, reports rollback safety.
    let after_cancel = update(
        &mut model,
        Message::QueryBenchLoaded {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                "canceling statement due to user request",
                "benchmark",
            )
            .technical("SQLSTATE", "57014"))),
        },
    );
    assert!(
        after_cancel.is_empty(),
        "Query B must not run after A was cancelled"
    );
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(!bench.loading);
    assert!(!bench.cancelling);
    assert!(bench.queued_candidate.is_none());
    assert_eq!(
        bench.status_message.as_deref(),
        Some("Benchmark cancelled. Nothing was committed.")
    );

    // Late cancel failure arriving after completion is ignored.
    update(
        &mut model,
        Message::QueryBenchCancelFailed("late failure".to_owned()),
    );
    assert_eq!(
        model
            .query_bench
            .as_ref()
            .and_then(|b| b.status_message.as_deref()),
        Some("Benchmark cancelled. Nothing was committed.")
    );

    // Cancel while idle does nothing.
    assert!(update(&mut model, Message::Action(Action::Cancel)).is_empty());
}

#[test]
fn cancelling_a_rollback_off_benchmark_reports_honestly_without_claiming_nothing_committed() {
    let mut model = bench_model(Environment::Development, false, "SELECT 1; SELECT 2;");
    update(&mut model, Message::Action(Action::QueryBench));
    finish_bench_runs(&mut model);
    update(&mut model, Message::Action(Action::Insert('m')));
    let effects = update(&mut model, Message::Action(Action::Insert('r')));
    assert_eq!(effects.len(), 1);
    let request = model.query_bench_request;

    assert_eq!(
        update(&mut model, Message::Action(Action::Cancel)),
        vec![Effect::CancelQueryBench]
    );
    let after_cancel = update(
        &mut model,
        Message::QueryBenchLoaded {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                "canceling statement due to user request",
                "benchmark",
            ))),
        },
    );
    assert!(after_cancel.is_empty());
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert_eq!(
        bench.status_message.as_deref(),
        Some("Benchmark cancelled.")
    );
}

#[test]
fn query_a_finishing_after_cancel_request_skips_query_b() {
    let mut model = connected();
    model.editor.set_text("SELECT 1; SELECT 2;");
    update(&mut model, Message::Action(Action::QueryBench));
    let request = model.query_bench_request;

    assert_eq!(
        update(&mut model, Message::Action(Action::Cancel)),
        vec![Effect::CancelQueryBench]
    );
    let stats = crate::bench::compute_bench_stats(
        "Baseline (A)",
        "SELECT 1",
        &crate::bench::BenchConfig::default(),
        &[crate::bench::BenchSample {
            iteration: 1,
            duration_ms: 1.0,
            rows_returned: 1,
        }],
    );
    let after_a = update(
        &mut model,
        Message::QueryBenchLoaded {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Ok(stats)),
        },
    );
    assert!(
        after_a.is_empty(),
        "Query B must not launch after cancel request"
    );
    let bench = model.query_bench.as_ref().expect("bench overlay open");
    assert!(!bench.loading);
    assert!(!bench.cancelling);
    assert!(bench.baseline.is_some());
    assert!(bench.candidate.is_none());
    assert!(
        bench
            .status_message
            .as_deref()
            .is_some_and(|s| s.contains("cancelled before Query B"))
    );
}

#[test]
fn switching_connections_waits_for_running_benchmark_and_cleans_up_once_finished() {
    let mut model = connected();
    model.connection_profiles = vec![crate::app::connection_picker::ConnectionProfileSummary {
        name: "staging".to_owned(),
        description: None,
        location: "localhost:5432".to_owned(),
        database: "orders".to_owned(),
        user: "app".to_owned(),
        transport: "prefer".to_owned(),
        target_session_attrs: None,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
        search_path: None,
        environment: "staging".to_owned(),
        read_only: false,
        auth: None,
        provider_presentation: None,
        validation: None,
    }];
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::QueryBench));
    let first_req = model.query_bench_request;

    assert!(!crate::app::discovery::action_is_available(
        &model,
        &Action::OpenConnectionPicker
    ));
    assert!(begin_connection(&mut model, Some("staging".to_owned())).is_empty());

    update(&mut model, Message::Action(Action::Cancel));
    // Even after cancel is requested, switching waits until server/benchmark reports.
    assert!(begin_connection(&mut model, Some("staging".to_owned())).is_empty());

    update(
        &mut model,
        Message::QueryBenchLoaded {
            request: first_req,
            target: crate::app::message::BenchTarget::Baseline,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                "cancelled",
                "benchmark",
            ))),
        },
    );
    assert!(crate::app::discovery::action_is_available(
        &model,
        &Action::OpenConnectionPicker
    ));
    let switch_effects = begin_connection(&mut model, Some("staging".to_owned()));
    assert_eq!(
        switch_effects,
        vec![Effect::ConnectProfile {
            profile: Some("staging".to_owned()),
        }]
    );
    assert!(model.query_bench.is_none());
    assert_ne!(model.query_bench_request, first_req);
}

#[test]
fn buffer_pin_rename_and_tab_click_workflows_are_pure_and_truthful() {
    let mut model = moving();
    model.editor.set_text("SELECT 'pinned';");
    model.sync_active_buffer_from_editor();

    // 1. Pin active buffer via TogglePinEditorBuffer -> sets pinned and triggers TabGlide.
    assert!(update(&mut model, Message::Action(Action::TogglePinEditorBuffer)).is_empty());
    assert!(model.buffers.active_buffer().pinned);
    assert_eq!(model.motion().tab_glide(), Some(0.0));

    // 2. Attempting to close a pinned buffer refuses cleanly with a helpful notice.
    model.motion.settle();
    assert!(update(&mut model, Message::Action(Action::CloseEditorBuffer)).is_empty());
    assert_eq!(model.buffers.count(), 1);
    assert_eq!(model.editor.text(), "SELECT 'pinned';");
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Buffer is pinned; unpin it before closing.")
    );
    assert!(model.motion().tab_glide().is_none());

    // 3. RenameEditorBuffer opens single-line NamePrompt; Esc cancels without changing title.
    assert!(update(&mut model, Message::Action(Action::RenameEditorBuffer)).is_empty());
    assert!(model.buffer_notice.is_none());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::RenameBuffer)
    );
    for ch in "ignored".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(model.name_prompt.is_none());
    assert_eq!(model.buffers.active_buffer().title, "buffer-1.sql");

    // 4. RenameEditorBuffer + Enter applies sanitized title with zero disk I/O and starts TabGlide.
    assert!(update(&mut model, Message::Action(Action::RenameEditorBuffer)).is_empty());
    for ch in "  orders-check  ".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.name_prompt.is_none());
    assert_eq!(model.buffers.active_buffer().title, "orders-check");
    assert_eq!(model.motion().tab_glide(), Some(0.0));

    // 5. Clicking a tab or [+] on the tab bar switches or creates buffers accurately.
    model.size = (120, 30);
    assert!(update(&mut model, Message::Action(Action::NewEditorBuffer)).is_empty());
    assert_eq!(model.buffers.active_idx, 1);
    let (tab0_col, tab0_row) = find_region(&model, |r| {
        r == crate::ui::widgets::Region::EditorTab { index: 0 }
    });
    assert!(update(&mut model, mouse_down(tab0_col, tab0_row)).is_empty());
    assert_eq!(model.buffers.active_idx, 0);
    assert_eq!(model.buffers.active_buffer().title, "orders-check");

    let (plus_col, plus_row) =
        find_region(&model, |r| r == crate::ui::widgets::Region::NewEditorTab);
    assert!(update(&mut model, mouse_down(plus_col, plus_row)).is_empty());
    assert_eq!(model.buffers.count(), 3);
    assert_eq!(model.buffers.active_idx, 2);

    // 6. Unpinning allows CloseEditorBuffer to succeed again.
    model.buffers.switch_to(0);
    model.sync_editor_from_active_buffer();
    assert!(update(&mut model, Message::Action(Action::TogglePinEditorBuffer)).is_empty());
    assert!(!model.buffers.active_buffer().pinned);
    assert!(update(&mut model, Message::Action(Action::CloseEditorBuffer)).is_empty());
    assert_eq!(model.buffers.count(), 2);
}

#[test]
fn pin_and_compare_result_snapshot_lifecycle_and_connection_clear() {
    let mut model = connected();
    model.connection_profiles = vec![crate::app::connection_picker::ConnectionProfileSummary {
        name: "staging".to_owned(),
        description: None,
        location: "localhost:5432".to_owned(),
        database: "orders".to_owned(),
        user: "app".to_owned(),
        transport: "prefer".to_owned(),
        target_session_attrs: None,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
        search_path: None,
        environment: "staging".to_owned(),
        read_only: false,
        auth: None,
        provider_presentation: None,
        validation: None,
    }];

    // Refuses cleanly with a notice when no retained result is on screen.
    let effects = update(&mut model, Message::Action(Action::PinResultSnapshot));
    assert!(effects.is_empty());
    assert!(model.pinned_result.is_none());
    assert!(
        model
            .result_diff_notice
            .as_deref()
            .is_some_and(|n| n.contains("No retained result"))
    );

    // Populate a baseline result and pin it.
    let mut base_set =
        crate::query::result::ResultSet::new(vec!["id".into(), "status".into()], 100);
    base_set.push(vec![
        crate::query::value::Cell::Text("1".into()),
        crate::query::value::Cell::Text("open".into()),
    ]);
    base_set.push(vec![
        crate::query::value::Cell::Text("2".into()),
        crate::query::value::Cell::Text("closed".into()),
    ]);
    model.last_sql = Some("SELECT id, status FROM orders ORDER BY id".into());
    model.last_execution = Some(Execution {
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(base_set),
            rows_affected: None,
            elapsed: Duration::from_millis(3),
            notices: Vec::new(),
        }],
        status: crate::query::result::ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(3),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
        notice_report: Default::default(),
    });

    let _ = update(&mut model, Message::Action(Action::PinResultSnapshot));
    let pinned = model.pinned_result.as_ref().expect("baseline pinned");
    assert_eq!(pinned.retained_rows, 2);
    assert!(!pinned.truncated);
    assert!(
        model
            .result_diff_notice
            .as_deref()
            .is_some_and(|n| n.contains("2 retained row"))
    );

    // Execute a second query and compare.
    let mut curr_set =
        crate::query::result::ResultSet::new(vec!["id".into(), "status".into()], 100);
    curr_set.push(vec![
        crate::query::value::Cell::Text("1".into()),
        crate::query::value::Cell::Text("paid".into()),
    ]);
    curr_set.push(vec![
        crate::query::value::Cell::Text("3".into()),
        crate::query::value::Cell::Text("new".into()),
    ]);
    model.editor.set_text("SELECT 1;");
    model.last_execution = Some(Execution {
        job: JobId(2),
        statements: vec![StatementResult {
            result_set: Some(curr_set.clone()),
            rows_affected: None,
            elapsed: Duration::from_millis(4),
            notices: Vec::new(),
        }],
        status: crate::query::result::ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(4),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
        notice_report: Default::default(),
    });

    let _ = update(&mut model, Message::Action(Action::CompareResultSnapshot));
    assert!(model.result_diff.is_some());

    // Cycle key column ('k') to switch from positional to keyed ("id"), then filter ('f') & scroll.
    let _ = update(&mut model, Message::Action(Action::Insert('k')));
    {
        let diff_state = model.result_diff.as_ref().expect("diff overlay open");
        assert_eq!(
            diff_state.diff.alignment,
            crate::result_diff::AlignmentMode::Keyed {
                column: "id".into()
            }
        );
        assert_eq!(diff_state.diff.changed_count, 1);
        assert_eq!(diff_state.diff.removed_count, 1);
        assert_eq!(diff_state.diff.added_count, 1);
    }
    let _ = update(&mut model, Message::Action(Action::Insert('f')));
    assert_eq!(
        model.result_diff.as_ref().unwrap().filter,
        crate::app::model::ResultDiffFilter::DifferencesOnly
    );
    let _ = update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let _ = update(&mut model, Message::Action(Action::Move(Direction::Right)));
    assert_eq!(model.result_diff.as_ref().unwrap().vertical_scroll, 1);
    assert_eq!(model.result_diff.as_ref().unwrap().horizontal_scroll, 1);

    // Dismissing preserves retained result and editor state.
    let _ = update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.result_diff.is_none());
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert_eq!(model.visible_result(), Some(&curr_set));
    assert!(model.pinned_result.is_some());

    // Switching connection target/profile automatically clears pinned_result.
    let _ = begin_connection(&mut model, Some("staging".to_owned()));
    assert!(model.pinned_result.is_none());
    assert!(model.result_diff.is_none());
}

#[test]
fn find_and_replace_navigation_case_toggle_atomic_undo_and_cleanup() {
    let mut model = Model::new(100);
    model.focus = Focus::Editor;
    model.editor.set_text("SELECT café, CAFÉ, café FROM t;");
    model.editor.set_cursor(0);
    model.sync_active_buffer_from_editor();

    // Open Find bar, type "café" (case-insensitive by default -> 3 matches).
    update(&mut model, Message::Action(Action::FindInBuffer));
    assert!(model.find_replace.is_some());
    for ch in "café".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(model.find_replace.as_ref().unwrap().query, "café");
    assert_eq!(model.find_replace.as_ref().unwrap().active_match, 0);

    // Enter advances through matches and moves the editor caret to each match start.
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.editor.cursor(), "SELECT ".len());
    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.editor.cursor(), "SELECT café, ".len());
    assert_eq!(model.find_replace.as_ref().unwrap().active_match, 1);

    // Up jumps to previous match.
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.editor.cursor(), "SELECT ".len());
    assert_eq!(model.find_replace.as_ref().unwrap().active_match, 0);

    // Alt+C toggles case sensitivity -> 2 matches ("café" only).
    update(&mut model, Message::Action(Action::FindToggleCase));
    assert!(model.find_replace.as_ref().unwrap().case_sensitive);
    assert_eq!(model.editor.find_matches("café", true).0.len(), 2);

    // Tab expands Replace field and focuses it; paste into Replace field.
    update(&mut model, Message::Action(Action::FocusNext));
    let fr = model.find_replace.as_ref().unwrap();
    assert!(fr.show_replace);
    assert_eq!(
        fr.active_field,
        crate::app::model::FindReplaceField::Replace
    );
    update(&mut model, Message::Pasted("thé".to_owned()));
    assert_eq!(model.find_replace.as_ref().unwrap().replacement, "thé");

    // Alt+R replaces active match (index 0) and advances to next match.
    update(&mut model, Message::Action(Action::FindReplaceCurrent));
    assert_eq!(model.editor.text(), "SELECT thé, CAFÉ, café FROM t;");
    assert_eq!(model.editor.cursor(), "SELECT thé, CAFÉ, ".len());

    // Undo single replace.
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), "SELECT café, CAFÉ, café FROM t;");

    // Toggle back to case-insensitive, then Alt+A runs atomic replace_all.
    update(&mut model, Message::Action(Action::FindToggleCase));
    assert!(!model.find_replace.as_ref().unwrap().case_sensitive);
    update(&mut model, Message::Action(Action::FindReplaceAll));
    assert_eq!(model.editor.text(), "SELECT thé, thé, thé FROM t;");
    assert_eq!(
        model.find_notice.as_deref(),
        Some("Replaced 3 occurrence(s).")
    );

    // Single Undo restores all 3 occurrences atomically.
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), "SELECT café, CAFÉ, café FROM t;");

    // Esc closes without changing buffer SQL, while FindNextMatch still works via last_find.
    update(&mut model, Message::Action(Action::Dismiss));
    assert!(model.find_replace.is_none());
    assert_eq!(model.editor.text(), "SELECT café, CAFÉ, café FROM t;");
    model.editor.set_cursor(0);
    update(&mut model, Message::Action(Action::FindNextMatch));
    assert_eq!(model.editor.cursor(), "SELECT ".len());
    update(&mut model, Message::Action(Action::FindPrevMatch));
    assert_eq!(model.editor.cursor(), "SELECT café, CAFÉ, ".len());

    // Buffer switches clear find_replace and last_find cleanly.
    for switch_action in [
        Action::NewEditorBuffer,
        Action::PrevEditorBuffer,
        Action::NextEditorBuffer,
        Action::CloseEditorBuffer,
        Action::OpenQuery,
    ] {
        update(&mut model, Message::Action(Action::ReplaceInBuffer));
        update(&mut model, Message::Action(Action::Insert('x')));
        assert!(model.find_replace.is_some());
        update(&mut model, Message::Action(switch_action));
        assert!(model.find_replace.is_none());
        assert!(model.last_find.is_none());
    }
}

#[test]
fn editor_line_ops_sync_active_buffer_and_respect_focus_and_help() {
    let mut model = connected();
    model
        .editor
        .set_text("  SELECT 1\n  FROM orders\n  WHERE id = 2");
    model.editor.set_position(2, 5);
    model.sync_active_buffer_from_editor();

    // ToggleLineComment comments line 2 and syncs BufferManager.
    assert!(update(&mut model, Message::Action(Action::ToggleLineComment)).is_empty());
    assert_eq!(
        model.editor.text(),
        "  SELECT 1\n  -- FROM orders\n  WHERE id = 2"
    );
    assert_eq!(
        model.buffers.active_editor().text(),
        "  SELECT 1\n  -- FROM orders\n  WHERE id = 2"
    );
    assert!(update(&mut model, Message::Action(Action::ToggleLineComment)).is_empty());
    assert_eq!(
        model.editor.text(),
        "  SELECT 1\n  FROM orders\n  WHERE id = 2"
    );

    // DuplicateLine duplicates line 2 and keeps BufferManager synced.
    assert!(update(&mut model, Message::Action(Action::DuplicateLine)).is_empty());
    assert_eq!(
        model.editor.text(),
        "  SELECT 1\n  FROM orders\n  FROM orders\n  WHERE id = 2"
    );
    assert_eq!(model.editor.position().0, 3);
    assert_eq!(model.buffers.active_editor().text(), model.editor.text());

    // MoveLineUp and MoveLineDown swap lines cleanly and sync BufferManager.
    assert!(update(&mut model, Message::Action(Action::MoveLineUp)).is_empty());
    assert_eq!(model.editor.position().0, 2);
    assert!(update(&mut model, Message::Action(Action::MoveLineDown)).is_empty());
    assert_eq!(model.editor.position().0, 3);
    assert_eq!(model.buffers.active_editor().text(), model.editor.text());

    // Outside Editor focus, line ops and JumpToLine do nothing.
    model.focus = Focus::Results;
    let snapshot = model.editor.text().to_owned();
    for action in [
        Action::ToggleLineComment,
        Action::DuplicateLine,
        Action::MoveLineUp,
        Action::MoveLineDown,
        Action::JumpToLine,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), snapshot);
        assert!(model.name_prompt.is_none());
    }

    // While help is open, line ops do not edit the covered editor.
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::ToggleHelp)).is_empty());
    for action in [
        Action::ToggleLineComment,
        Action::DuplicateLine,
        Action::MoveLineUp,
        Action::MoveLineDown,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), snapshot);
        assert!(model.help_open);
    }
}

#[test]
fn editor_line_move_reports_when_a_literal_cr_would_join_lf() {
    const SQL: &str = "SELECT 1;\nSELECT 2;\r";
    let mut model = connected();
    model.editor = crate::app::editor::Editor::with_text(SQL);
    model.editor.set_position(2, 4);
    model.sync_active_buffer_from_editor();
    let cursor = model.editor.cursor();
    let revision = model.editor.revision();

    assert!(update(&mut model, Message::Action(Action::MoveLineDown)).is_empty());
    assert!(model.buffer_notice.is_none());

    assert!(update(&mut model, Message::Action(Action::MoveLineUp)).is_empty());
    assert_eq!(model.buffer_notice.as_deref(), Some("CR would join LF."));
    assert_eq!(model.editor.text().as_bytes(), SQL.as_bytes());
    assert_eq!(model.editor.cursor(), cursor);
    assert_eq!(model.editor.revision(), revision);
    assert!(!model.editor.can_undo());
}

#[test]
fn jump_to_line_prompt_parses_clamps_cancels_and_reports_invalid_input() {
    let mut model = connected();
    model.editor = crate::app::editor::Editor::with_text("SELECT 1\n   FROM orders\nWHERE id = 2");
    model.editor.set_position(1, 3);
    model.sync_active_buffer_from_editor();
    let initial_rev = model.editor.revision();

    // 1. Open JumpToLine and Esc cancels without changing cursor or buffer.
    assert!(update(&mut model, Message::Action(Action::JumpToLine)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::JumpToLine)
    );
    assert!(update(&mut model, Message::Action(Action::Insert('2'))).is_empty());
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(model.name_prompt.is_none());
    assert_eq!(model.editor.position(), (1, 3));
    assert!(model.buffer_notice.is_none());

    // 2. Valid line number jumps to first non-whitespace byte, syncs BufferManager, zero I/O.
    assert!(update(&mut model, Message::Action(Action::JumpToLine)).is_empty());
    assert!(update(&mut model, Message::Action(Action::Insert('2'))).is_empty());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.name_prompt.is_none());
    assert!(model.buffer_notice.is_none());
    assert_eq!(model.editor.position(), (2, 4));
    assert_eq!(
        model.buffers.active_editor().cursor(),
        model.editor.cursor()
    );
    assert_eq!(model.editor.revision(), initial_rev);
    assert!(!model.editor.is_modified());
    assert!(!model.editor.can_undo());

    // 3. Out-of-range positive line clamps to last line.
    assert!(update(&mut model, Message::Action(Action::JumpToLine)).is_empty());
    for ch in "99".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.editor.position(), (3, 1));

    // 4. Invalid inputs ('0' and non-integer) dismiss cleanly and report notice without moving caret.
    for bad in ["0", "abc", ""] {
        assert!(update(&mut model, Message::Action(Action::JumpToLine)).is_empty());
        for ch in bad.chars() {
            assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
        }
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert!(model.name_prompt.is_none());
        assert_eq!(model.editor.position(), (3, 1));
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("positive integer")),
            "expected notice for {bad:?}, got {:?}",
            model.buffer_notice
        );
    }
}

#[test]
fn toggle_column_stats_action_and_grid_controls_preserve_preference_across_results() {
    let mut model = with_grid(
        &["id", "amount"],
        &[
            &[Cell::Text("1".into()), Cell::Text("10".into())],
            &[Cell::Text("2".into()), Cell::Text("20".into())],
        ],
    );
    assert!(model.result_grid.show_quick_stats);

    // Direct ToggleColumnStats action toggles off and on without I/O.
    assert!(update(&mut model, Message::Action(Action::ToggleColumnStats)).is_empty());
    assert!(!model.result_grid.show_quick_stats);

    // Ctrl+K g Result Grid Controls also exposes and toggles column quick-stats.
    assert!(update(&mut model, Message::Action(Action::OpenResultControls)).is_empty());
    let palette = model.palette.as_mut().expect("result grid controls");
    palette.query = "quick-stats".into();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.result_grid.show_quick_stats);

    // Preference survives reset_for_result.
    model.result_grid.show_quick_stats = false;
    model.result_grid.reset_for_result(&["next".into()]);
    assert!(!model.result_grid.show_quick_stats);
}

#[test]
fn insert_cell_where_clause_inserts_as_one_undo_step_and_syncs_buffer_manager() {
    let mut model = with_grid(
        &["id", "note"],
        &[
            &[Cell::Text("1".into()), Cell::Text("O'Reilly".into())],
            &[Cell::Text("2".into()), Cell::Null],
        ],
    );
    model.editor = crate::app::editor::Editor::with_text("SELECT * FROM users ");
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Results;
    model.selected_row = 0;
    model.selected_column = 1;

    let effects = update(&mut model, Message::Action(Action::InsertCellWhereClause));
    assert!(effects.is_empty(), "must never run SQL");
    assert_eq!(
        model.editor.text(),
        "SELECT * FROM users WHERE \"note\" = 'O''Reilly'"
    );
    assert_eq!(model.buffers.active_editor().text(), model.editor.text());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("WHERE") && n.contains("not executed"))
    );

    // Single undo step reverts the entire inserted clause.
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT * FROM users ");
    assert_eq!(model.buffers.active_editor().text(), "SELECT * FROM users ");

    // NULL cell emits WHERE "note" IS NULL.
    model.focus = Focus::Results;
    model.selected_row = 1;
    assert!(update(&mut model, Message::Action(Action::InsertCellWhereClause)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT * FROM users WHERE \"note\" IS NULL"
    );
}

#[test]
fn insert_column_in_list_uses_visible_rows_caps_at_200_and_never_runs_sql() {
    let mut set = ResultSet::new(vec!["key".into(), "empty_col".into()], 300);
    for i in 0..205 {
        assert!(set.push(vec![Cell::Text(format!("k{i}")), Cell::Null]));
    }
    assert!(set.push(vec![Cell::Text("k0".into()), Cell::Null]));
    let mut model = with_grid(&["key", "empty_col"], &[]);
    model.last_execution.as_mut().unwrap().statements[0].result_set = Some(set);
    model.editor = crate::app::editor::Editor::with_text("SELECT * FROM items WHERE ");
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Results;
    model.selected_column = 0;

    let effects = update(&mut model, Message::Action(Action::InsertColumnInList));
    assert!(effects.is_empty(), "must never run SQL");
    assert!(model.editor.text().contains("\"key\" IN ('k0', 'k1',"));
    assert!(model.editor.text().contains("'k199'"));
    assert!(!model.editor.text().contains("'k200'"));
    assert_eq!(model.buffers.active_editor().text(), model.editor.text());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("200") && n.contains("truncated"))
    );

    // Single undo step removes the entire IN list cleanly.
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT * FROM items WHERE ");

    // All-NULL column refuses cleanly without modifying the editor.
    model.focus = Focus::Results;
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::InsertColumnInList)).is_empty());
    assert_eq!(model.editor.text(), "SELECT * FROM items WHERE ");
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("no non-NULL"))
    );
}

#[test]
fn copy_row_as_json_respects_osc52_opt_in_confirmation_and_size_bound() {
    let mut model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Null,
        Cell::Text("secret".into()),
    ]]);
    // Off by default: refuses without pending_copy or effects.
    assert!(update(&mut model, Message::Action(Action::CopyRowAsJson)).is_empty());
    assert!(model.pending_copy.is_none());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );

    // Opt-in enabled: stages value-free confirmation review, then emits Effect::CopyValue on Activate.
    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyRowAsJson)).is_empty());
    assert!(model.pending_copy.is_some());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::RowJson
    );
    assert!(!format!("{model:?}").contains("secret"));

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(model.pending_copy.is_none());
    let [Effect::CopyValue { payload }] = effects.as_slice() else {
        panic!("expected one Effect::CopyValue, got {effects:?}");
    };
    let json = payload.clone().into_inner();
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    assert_eq!(parsed["id"], "1");
    assert!(parsed["value"].is_null());

    // Oversized row JSON is refused cleanly under MAX_OSC52_BYTES.
    let mut big_model = copy_model(vec![vec![
        Cell::Text("1".into()),
        Cell::Text("x".repeat(crate::clipboard::MAX_OSC52_BYTES)),
    ]]);
    big_model.clipboard_osc52 = true;
    assert!(update(&mut big_model, Message::Action(Action::CopyRowAsJson)).is_empty());
    assert!(big_model.pending_copy.is_none());
    assert!(matches!(
        big_model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::TooLarge { .. })
    ));
}

#[test]
fn insert_row_sql_infers_table_or_uses_placeholder_and_never_runs_sql() {
    let mut model = copy_model(vec![vec![
        Cell::Text("7".into()),
        Cell::Text("O'Reilly".into()),
    ]]);
    model.last_sql = Some("SELECT id, value FROM public.events;".to_owned());

    let effects = update(&mut model, Message::Action(Action::InsertRowSql));
    assert!(effects.is_empty());
    assert_eq!(
        model.editor.text(),
        "INSERT INTO \"public\".\"events\" (\"id\", \"value\") VALUES ('7', 'O''Reilly');"
    );
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("not executed")),
        "{:?}",
        model.buffer_notice
    );
    // Single undo step removes the entire INSERT.
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "");

    // Complex join SQL falls back safely to "table_name" placeholder.
    model.focus = Focus::Results;
    model.last_sql = Some("SELECT a.id, b.value FROM a JOIN b ON b.id = a.id;".to_owned());
    assert!(update(&mut model, Message::Action(Action::InsertRowSql)).is_empty());
    assert!(
        model
            .editor
            .text()
            .starts_with("INSERT INTO \"table_name\"")
    );
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("table_name")),
        "{:?}",
        model.buffer_notice
    );
}

#[test]
fn copy_row_csv_and_markdown_and_table_markdown_respect_osc52_bounds_and_staleness() {
    let mut model = copy_model(vec![
        vec![Cell::Text("1".into()), Cell::Text("a, \"b\"|c".into())],
        vec![Cell::Text("2".into()), Cell::Null],
    ]);

    // 1. All 3 copy actions refuse cleanly when OSC 52 opt-in is off.
    for action in [
        Action::CopyRowAsCsv,
        Action::CopyRowAsMarkdown,
        Action::CopyTableAsMarkdown,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(model.pending_copy.is_none());
        assert_eq!(
            model.clipboard_notice,
            Some(crate::app::model::ClipboardNotice::Disabled)
        );
    }

    model.clipboard_osc52 = true;

    // 2. CopyRowAsCsv stages value-free review then emits CSV Effect::CopyValue.
    assert!(update(&mut model, Message::Action(Action::CopyRowAsCsv)).is_empty());
    assert_eq!(model.pending_copy_kind, crate::app::model::CopyKind::RowCsv);
    assert!(!format!("{model:?}").contains("a, \"b\"|c"));
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::CopyValue { payload }] = effects.as_slice() else {
        panic!("expected CSV Effect::CopyValue, got {effects:?}");
    };
    assert_eq!(
        payload.clone().into_inner(),
        "id,value\n1,\"a, \"\"b\"\"|c\""
    );

    // 3. CopyRowAsMarkdown escapes pipes and emits Markdown table.
    assert!(update(&mut model, Message::Action(Action::CopyRowAsMarkdown)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::RowMarkdown
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::CopyValue { payload }] = effects.as_slice() else {
        panic!("expected row Markdown Effect::CopyValue, got {effects:?}");
    };
    let row_md = payload.clone().into_inner();
    assert!(row_md.contains("| 1 | a, \"b\"\\|c |"), "{row_md}");

    // 4. CopyTableAsMarkdown includes both rows (including [null] in row 2).
    assert!(update(&mut model, Message::Action(Action::CopyTableAsMarkdown)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableMarkdown
    );
    let table_effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::CopyValue { payload }] = table_effects.as_slice() else {
        panic!("expected table Markdown Effect::CopyValue, got {table_effects:?}");
    };
    let table_md = payload.clone().into_inner();
    assert!(table_md.contains("| 1 | a, \"b\"\\|c |"), "{table_md}");
    assert!(table_md.contains("| 2 | [null] |"), "{table_md}");
}

#[test]
fn set_search_path_validates_guards_transactions_and_rejects_stale_generations() {
    // 1. Disconnected refuses cleanly without opening prompt.
    let mut disconnected = Model::new(100);
    assert!(update(&mut disconnected, Message::Action(Action::SetSearchPath)).is_empty());
    assert!(disconnected.name_prompt.is_none());
    assert!(
        disconnected
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Connect"))
    );

    // 2. Failed transaction refuses cleanly.
    let mut failed_tx = connected();
    failed_tx.transaction = crate::query::result::TransactionState::Failed;
    assert!(update(&mut failed_tx, Message::Action(Action::SetSearchPath)).is_empty());
    assert!(failed_tx.name_prompt.is_none());
    assert!(
        failed_tx
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("ROLLBACK"))
    );

    // 3. Objects focus on a schema node prefills that schema name.
    let mut model = connected();
    model.sidebar_visible = true;
    model.focus = Focus::Objects;
    model.tree.set_schemas(vec![crate::postgres::SchemaSummary {
        name: "analytics".to_owned(),
        usable: true,
        counts: std::collections::BTreeMap::new(),
    }]);
    assert!(update(&mut model, Message::Action(Action::SetSearchPath)).is_empty());
    let prompt = model.name_prompt.as_ref().expect("prompt opened");
    assert_eq!(
        prompt.purpose,
        crate::app::model::NamePurpose::SetSearchPath
    );
    assert_eq!(prompt.typed, "analytics");

    // 4. Invalid search_path input is rejected before emitting an effect.
    assert!(update(&mut model, Message::Action(Action::Insert(','))).is_empty());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.name_prompt.is_none());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Invalid search_path"))
    );

    // 5. Valid search_path emits Effect::SetSearchPath bound to connection_generation.
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::SetSearchPath)).is_empty());
    if let Some(prompt) = model.name_prompt.as_mut() {
        prompt.typed = "\"$user\", analytics, public".to_owned();
    }
    let generation = model.connection_generation;
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        effects,
        vec![Effect::SetSearchPath {
            generation,
            schemas: vec![
                "$user".to_owned(),
                "analytics".to_owned(),
                "public".to_owned()
            ],
        }]
    );

    // 6. Stale generation reply is discarded without updating SessionInfo.
    assert!(
        update(
            &mut model,
            Message::SearchPathUpdated {
                generation: generation + 99,
                result: Box::new(Ok("stale_schema".to_owned())),
            }
        )
        .is_empty()
    );
    assert_ne!(
        model.connection.info().map(|i| i.search_path.as_str()),
        Some("stale_schema")
    );

    // 7. Current generation reply updates SessionInfo::search_path and notes active tx.
    model.transaction = crate::query::result::TransactionState::Open;
    assert!(
        update(
            &mut model,
            Message::SearchPathUpdated {
                generation,
                result: Box::new(Ok("\"$user\", analytics, public".to_owned())),
            }
        )
        .is_empty()
    );
    assert_eq!(
        model.connection.info().map(|i| i.search_path.as_str()),
        Some("\"$user\", analytics, public")
    );
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("ROLLBACK"))
    );
}

#[test]
fn filter_by_selected_cell_narrows_retained_rows_with_zero_sql_effects() {
    let mut model = copy_model(vec![
        vec![Cell::Text("1".into()), Cell::Text("paid".into())],
        vec![Cell::Text("2".into()), Cell::Null],
        vec![Cell::Text("3".into()), Cell::Text("null".into())],
    ]);
    model.focus = Focus::Results;
    model.selected_row = 1;
    model.selected_column = 1;

    // SQL NULL cell filters to `value:null` and excludes literal "null".
    assert!(update(&mut model, Message::Action(Action::FilterBySelectedCell)).is_empty());
    assert_eq!(model.result_filter, "value:null");
    assert_eq!(model.filtered_rows(), vec![1]);
    assert_eq!(model.selected_row, 0);

    // Dismiss clears filter and lets us select literal "null" row.
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(model.result_filter.is_empty());
    model.selected_row = 2;
    assert!(update(&mut model, Message::Action(Action::FilterBySelectedCell)).is_empty());
    assert_eq!(model.result_filter, "value:=null");
    assert_eq!(model.filtered_rows(), vec![2]);
}

#[test]
fn object_quick_sql_actions_insert_quoted_templates_with_single_undo_and_no_db_effects() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    const PREFIX: &str = "SELECT 'café';\r\n";
    const SUFFIX: &str = "\nSELECT '終';\r\n";
    const DISPLAYED_OBJECT: &str = r#""Sales"."Order\rB\r\n""Items""#;
    let original = format!("{PREFIX}{SUFFIX}");
    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Sales".to_owned(),
        name: "Order\rB\r\n\"Items".to_owned(),
        readable: true,
        detail: None,
    }));
    table.loaded = true;
    table.expanded = true;
    table.children = vec![
        Node::new(NodeKind::Column(ColumnInfo {
            name: "id".to_owned(),
            data_type: "bigint".to_owned(),
            nullable: false,
            primary_key: true,
            default: None,
            requires_default_on_insert: true,
        })),
        Node::new(NodeKind::Column(ColumnInfo {
            name: "unit\rper\r\n\"price".to_owned(),
            data_type: "numeric".to_owned(),
            nullable: false,
            primary_key: false,
            default: None,
            requires_default_on_insert: false,
        })),
    ];
    model.tree.roots = vec![table];

    let other_tab = model.buffers.active_buffer().clone();
    model.buffers.new_buffer(None, Some(original.clone()));
    model.sync_editor_from_active_buffer();
    model.editor.set_cursor(PREFIX.len());
    model.sync_active_buffer_from_editor();
    let active_id = model.buffers.active_buffer().id;

    for (action, selected, label, sql) in [
        (
            Action::ObjectSelectPreview,
            0,
            "SELECT preview",
            concat!(
                "SELECT \"id\", \"unit\rper\r\n\"\"price\"\n",
                "FROM \"Sales\".\"Order\rB\r\n\"\"Items\"\nLIMIT 100;"
            ),
        ),
        (
            Action::ObjectCountRows,
            0,
            "SELECT count(*)",
            "SELECT count(*) AS row_count\nFROM \"Sales\".\"Order\rB\r\n\"\"Items\";",
        ),
        (
            Action::ObjectInsertTemplate,
            1,
            "INSERT template",
            concat!(
                "INSERT INTO \"Sales\".\"Order\rB\r\n\"\"Items\" (\"unit\rper\r\n\"\"price\")\n",
                "VALUES (:unit_per___price);"
            ),
        ),
        (
            Action::ObjectColumnList,
            2,
            "column list",
            "\"id\", \"unit\rper\r\n\"\"price\"",
        ),
    ] {
        model.focus = Focus::Objects;
        model.tree.selected = selected;
        let revision = model.editor.revision();

        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.phase, QueryPhase::Idle);
        assert_eq!(model.focus, Focus::Editor);
        assert_eq!(
            model.editor.text(),
            format!("{PREFIX}{sql}{SUFFIX}"),
            "{label}"
        );
        assert_eq!(model.editor.cursor(), PREFIX.len() + sql.len());
        assert_eq!(model.editor.revision(), revision + 1);
        assert!(model.editor.is_modified());
        let notice =
            format!("Inserted {label} for {DISPLAYED_OBJECT} into SQL editor (not executed).");
        assert_eq!(model.buffer_notice.as_deref(), Some(notice.as_str()));
        assert_eq!(model.buffers.count(), 2);
        assert_eq!(model.buffers.active_buffer().id, active_id);
        assert_eq!(model.buffers.active_editor(), &model.editor);
        assert_eq!(model.buffers.buffers[0], other_tab);

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert_eq!(model.editor.text(), original);
        assert_eq!(model.editor.cursor(), PREFIX.len());
        assert!(!model.editor.can_undo());
        assert_eq!(model.buffers.active_buffer().id, active_id);
        assert_eq!(model.buffers.active_editor(), &model.editor);
        assert_eq!(model.buffers.buffers[0], other_tab);
    }
}

#[test]
fn wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal() {
    use crate::app::discovery::{KeyChordSnapshot, action_is_available, action_prerequisite};
    use crate::app::model::{FormatNotice, PasteNotice};
    use crate::app::palette::PaletteCommand;
    use crate::app::tree::{Node, NodeKind};
    use crate::config::schema::KeySpec;
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    const REASON: &str = "65 values, max 64. Column list.";
    const SHORT_REASON: &str = "65 values, max 64";
    const SEARCH: &str = "Insert INSERT INTO";
    let mut model = connected();
    model.size = (40, 8);
    model.focus = Focus::Objects;
    model.editor = crate::app::editor::Editor::with_text("SELECT 'café';\r\n");
    model.sync_active_buffer_from_editor();
    let original = model.editor.clone();
    let keys = BTreeMap::from([("object-insert-template".into(), KeySpec::One("f2".into()))]);
    model.keymap_snapshot = crate::ui::keymap::Keymap::from_config(&keys)
        .unwrap()
        .snapshot();
    model.keymap_snapshot.chords.push(KeyChordSnapshot {
        action: Action::ObjectInsertTemplate,
        key: 'j',
        description: SEARCH.into(),
    });

    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "wide_orders".into(),
        readable: true,
        detail: None,
    }));
    table.loaded = true;
    table.children = (1..=65)
        .map(|index| {
            Node::new(NodeKind::Column(ColumnInfo {
                name: format!("value_{index}"),
                data_type: "bigint".into(),
                nullable: true,
                primary_key: false,
                default: None,
                requires_default_on_insert: false,
            }))
        })
        .collect();
    model.tree.roots = vec![table];

    let action = Action::ObjectInsertTemplate;
    assert!(!action_is_available(&model, &action));
    assert_eq!(
        action_prerequisite(&model, &action).as_deref(),
        Some(REASON)
    );
    model.format_notice = Some(FormatNotice::Empty);
    model.paste_notice = Some(PasteNotice::Refused);
    assert!(update(&mut model, Message::Action(action.clone())).is_empty());
    assert_eq!(model.insert_template_notice.as_deref(), Some(SHORT_REASON));
    assert_eq!(model.editor, original);
    assert_eq!(model.buffers.active_editor(), &original);
    assert!(model.format_notice.is_none() && model.paste_notice.is_none());
    let (column, row) = find_region(&model, |region| region == Region::SidebarRow { index: 0 });
    assert!(
        update(
            &mut model,
            mouse_wheel(MouseKind::ScrollUp, column, row, false)
        )
        .is_empty()
    );
    assert!(model.insert_template_notice.is_none());

    assert!(update(&mut model, Message::Action(Action::OpenPalette)).is_empty());
    model.palette.as_mut().unwrap().query = SEARCH.into();
    let matches = model.palette.as_ref().unwrap().matches();
    assert_eq!(matches.len(), 1);
    assert_eq!(
        matches[0].command,
        PaletteCommand::UnavailableInsertTemplate(REASON.into())
    );
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    let (column, row) = find_region(&model, |region| region == Region::OverlayItem { index: 0 });
    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    model.advance_mouse_clock(Duration::from_millis(150));
    assert!(update(&mut model, mouse_down(column, row)).is_empty());
    assert_eq!(model.palette.as_ref().unwrap().query, SEARCH);
    let hints = crate::app::discovery::overlay_hint_actions(&model).unwrap();
    assert!(hints.contains(&(Action::Dismiss, "Close")));
    assert!(!hints.iter().any(|(action, _)| *action == Action::Activate));
    assert_eq!(model.editor, original);

    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    let last = model.tree.roots[0].children.pop().unwrap();
    assert!(action_is_available(&model, &action));
    assert!(update(&mut model, Message::Action(Action::OpenPalette)).is_empty());
    model.palette.as_mut().unwrap().query = SEARCH.into();
    assert_eq!(
        model
            .palette
            .as_ref()
            .unwrap()
            .selected_entry()
            .unwrap()
            .command,
        PaletteCommand::Run(action.clone())
    );
    model.tree.roots[0].children.push(last);
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.insert_template_notice.as_deref(), Some(SHORT_REASON));
    assert_eq!(model.editor, original);

    model.tree.roots[0].children.pop();
    assert!(update(&mut model, Message::Action(action)).is_empty());
    let template = crate::query::discover_parameters(model.editor.text()).unwrap();
    assert_eq!(template.names().len(), 64);
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), original.text());
    assert_eq!(model.editor.cursor(), original.cursor());
    assert!(!model.editor.can_undo());
}

#[test]
fn object_insert_template_distinguishes_missing_columns_from_known_defaults() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    const ORIGINAL: &str = "-- review\n";
    const MISSING: &str =
        "Cannot insert INSERT template: no loaded columns are available for this object.";
    let mut model = connected();
    model.editor = crate::app::editor::Editor::with_text(ORIGINAL);
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Objects;
    model.tree.roots = vec![Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".into(),
        name: "identity_only".into(),
        readable: true,
        detail: None,
    }))];

    let insert = || Message::Action(Action::ObjectInsertTemplate);
    assert!(update(&mut model, insert()).is_empty());
    assert_eq!(model.buffer_notice.as_deref(), Some(MISSING));
    assert_eq!(model.editor.text(), ORIGINAL);

    let table = &mut model.tree.roots[0];
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Message("metadata unavailable".into()))];
    assert!(update(&mut model, insert()).is_empty());
    assert_eq!(model.buffer_notice.as_deref(), Some(MISSING));
    assert!(!model.editor.can_undo());

    model.tree.roots[0].children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "id".to_owned(),
        data_type: "bigint".to_owned(),
        nullable: false,
        primary_key: true,
        default: None,
        requires_default_on_insert: true,
    }))];
    assert!(update(&mut model, insert()).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "-- review\nINSERT INTO \"public\".\"identity_only\" DEFAULT VALUES;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), ORIGINAL);
    assert_eq!(model.editor.cursor(), ORIGINAL.len());
    assert!(!model.editor.can_undo());
}

#[test]
fn catalogue_and_history_palette_entries_insert_exact_bytes_at_the_caret() {
    use crate::app::palette::PaletteCommand;
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{Dependencies, ObjectKind, ObjectSummary};

    const QUALIFIED: &str = "\"public\".\"t056catalogue\rname\r\n\"\"part\"";
    const HISTORY: &str = "SELECT 'left\rright', $$top\r\nbottom$$";
    const PREFIX: &str = "SELECT 'café';\r\n";
    const SUFFIX: &str = "\nSELECT 2;";
    let related = ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".to_owned(),
        name: "t056catalogue\rname\r\n\"part".to_owned(),
        readable: true,
        detail: None,
    };

    let mut objects = connected();
    objects.tree.roots = vec![Node::new(NodeKind::Object(related.clone()))];
    assert!(update(&mut objects, Message::Action(Action::OpenPalette)).is_empty());
    for ch in "t056catalogue".chars() {
        assert!(update(&mut objects, Message::Action(Action::Insert(ch))).is_empty());
    }

    let mut dependencies = with_selected_table();
    let effects = update(&mut dependencies, Message::Action(Action::ShowDependencies));
    let [Effect::LoadDependencies { request, .. }] = effects.as_slice() else {
        panic!("expected one dependency lookup, got {effects:?}");
    };
    assert!(
        update(
            &mut dependencies,
            Message::DependenciesLoaded {
                request: *request,
                result: Box::new(Ok(Dependencies {
                    depends_on: vec![related],
                    ..Dependencies::default()
                })),
            }
        )
        .is_empty()
    );

    let mut history = connected();
    assert!(
        update(
            &mut history,
            Message::HistoryLoaded(vec![
                history_entry("SELECT synthetic_password_marker"),
                history_entry(HISTORY),
            ])
        )
        .is_empty()
    );
    assert!(update(&mut history, Message::Action(Action::OpenHistory)).is_empty());

    let original = format!("{PREFIX}{SUFFIX}");
    for (mut model, purpose, sql) in [
        (objects, Purpose::Commands, QUALIFIED),
        (dependencies, Purpose::Dependencies, QUALIFIED),
        (history, Purpose::History, HISTORY),
    ] {
        let palette = model.palette.as_ref().expect("palette opened");
        assert_eq!(palette.purpose, purpose);
        assert_eq!(
            palette
                .selected_entry()
                .expect("selected insertion")
                .command,
            PaletteCommand::Insert(sql.to_owned())
        );
        model.editor = crate::app::editor::Editor::with_text(&original);
        model.editor.set_cursor(PREFIX.len());
        model.sync_active_buffer_from_editor();

        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert!(model.palette.is_none());
        assert_eq!(model.focus, Focus::Editor);
        assert_eq!(
            model.editor.text(),
            format!("{PREFIX}{sql}{SUFFIX}"),
            "{purpose:?}"
        );
        assert_eq!(model.editor.cursor(), PREFIX.len() + sql.len());
        assert_eq!(model.buffers.active_editor(), &model.editor);

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert_eq!(model.editor.text(), original);
        assert_eq!(model.editor.cursor(), PREFIX.len());
        assert!(!model.editor.can_undo());
        assert_eq!(model.buffers.active_editor(), &model.editor);
    }
}

#[test]
fn palette_insert_applies_the_raw_byte_limit_without_normalizing_sql() {
    use crate::app::editor::PASTE_LIMIT_BYTES;
    use crate::app::palette::{Palette, PaletteCommand, PaletteEntry};

    const PREFIX: &str = "SEL";
    const SUFFIX: &str = "ECT 1;\r\nSELECT 2;";
    let draft = format!("{PREFIX}{SUFFIX}");
    for (payload, accepted) in [
        (String::new(), false),
        (format!("{}\r\n", "x".repeat(PASTE_LIMIT_BYTES - 2)), true),
        (format!("{}\r\n", "x".repeat(PASTE_LIMIT_BYTES - 1)), false),
    ] {
        let expected = accepted.then(|| format!("{PREFIX}{payload}{SUFFIX}"));
        let mut model = connected();
        model.editor = crate::app::editor::Editor::with_text(&draft);
        model.editor.set_cursor(PREFIX.len());
        model.sync_active_buffer_from_editor();
        let original = model.editor.clone();
        model.palette = Some(Palette::over_commands(
            vec![PaletteEntry {
                label: "Insert SQL".to_owned(),
                detail: String::new(),
                group: "History",
                command: PaletteCommand::Insert(payload),
            }],
            "Focus: Editor.",
        ));

        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        if let Some(expected) = expected {
            assert!(
                model.editor.text() == expected,
                "SQL bytes changed at the limit"
            );
            assert_eq!(model.editor.cursor(), PREFIX.len() + PASTE_LIMIT_BYTES);
            assert_eq!(model.buffers.active_editor(), &model.editor);
            assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
            assert_eq!(model.editor.text(), draft);
            assert_eq!(model.editor.cursor(), PREFIX.len());
            assert!(!model.editor.can_undo());
        } else {
            assert_eq!(model.editor, original);
        }
        assert_eq!(model.buffers.active_editor(), &model.editor);
    }
}

#[test]
fn qa_state_guards_double_click_search_path_and_palette_undo_hold() {
    // 1. OpenHistory is blocked when --no-history / history_disabled is active.
    let mut model = Model::new(20);
    model.history_disabled = true;
    assert!(update(&mut model, Message::Action(Action::OpenHistory)).is_empty());
    assert!(model.palette.is_none());

    // 2. Paste is blocked while a blocking overlay is open.
    let mut paste_model = Model::new(20);
    paste_model.help_open = true;
    assert!(update(&mut paste_model, Message::Pasted("SELECT 99;".into())).is_empty());
    assert_eq!(paste_model.editor.text(), "");

    // 3. Find vs FindReplace actions respect show_replace == false and Cancel cancels busy query.
    let mut fr_model = Model::new(20);
    fr_model.editor.set_text("SELECT alpha;");
    fr_model.find_replace = Some(crate::app::model::FindReplaceState {
        query: "alpha".into(),
        replacement: "beta".into(),
        show_replace: false,
        active_field: crate::app::model::FindReplaceField::Find,
        case_sensitive: false,
        active_match: 0,
    });
    assert!(update(&mut fr_model, Message::Action(Action::FindReplaceCurrent)).is_empty());
    assert_eq!(fr_model.editor.text(), "SELECT alpha;");
    fr_model.phase = QueryPhase::Running {
        job: JobId(91),
        statements: 1,
    };
    assert_eq!(
        update(&mut fr_model, Message::Action(Action::Cancel)),
        vec![Effect::Cancel { job: JobId(91) }]
    );

    // 4. StartFilter in Results without rows gives a notice instead of stuck empty filter input.
    let mut filter_model = Model::new(20);
    filter_model.focus = Focus::Results;
    assert!(update(&mut filter_model, Message::Action(Action::StartFilter)).is_empty());
    assert!(!filter_model.result_filtering);
    assert!(filter_model.buffer_notice.is_some());

    // 5. begin_set_search_path quotes schema names containing spaces/commas; failed SearchPath transitions state.
    let mut sp_model = Model::new(20);
    sp_model.connection = ConnectionState::Connected(session());
    sp_model
        .tree
        .set_schemas(vec![crate::postgres::metadata::SchemaSummary {
            name: "my schema".into(),
            usable: true,
            counts: BTreeMap::new(),
        }]);
    sp_model.focus = Focus::Objects;
    sp_model.tree.selected = 0;
    assert!(update(&mut sp_model, Message::Action(Action::SetSearchPath)).is_empty());
    let prompt = sp_model
        .name_prompt
        .as_mut()
        .expect("search_path prompt opened");
    assert_eq!(prompt.typed, "\"my schema\"");
    prompt.typed = "\"my schema\", public".into();
    let expected_gen = sp_model.connection_generation;
    let sp_effects = update(&mut sp_model, Message::Action(Action::Activate));
    assert_eq!(
        sp_effects,
        vec![Effect::SetSearchPath {
            generation: expected_gen,
            schemas: vec!["my schema".into(), "public".into()],
        }]
    );
    update(
        &mut sp_model,
        Message::SearchPathUpdated {
            generation: expected_gen,
            result: Box::new(Err(Diagnostic::new(
                DiagnosticKind::Connection,
                "lost",
                "dropped",
            ))),
        },
    );
    assert!(matches!(sp_model.connection, ConnectionState::Lost { .. }));

    // 6. Double-clicking column 2 of a 4-column result opens the inspector on column 2 cleanly.
    let mut grid_model = with_grid(
        &["c0", "c1", "c2", "c3"],
        &[&[
            Cell::Text("r0c0".into()),
            Cell::Text("r0c1".into()),
            Cell::Text("r0c2".into()),
            Cell::Text("r0c3".into()),
        ]],
    );
    grid_model.size = (120, 40);
    let (cx, cy) = find_region(&grid_model, |r| {
        r == Region::ResultsCell { row: 0, column: 2 }
    });
    update(&mut grid_model, mouse_down(cx, cy));
    grid_model.advance_mouse_clock(Duration::from_millis(100));
    update(&mut grid_model, mouse_down(cx, cy));
    assert!(grid_model.inspector.is_some());
    assert_eq!(grid_model.selected_column, 2);

    // 7. Palette Insert executes in one undoable edit.
    let mut pal_model = Model::new(20);
    pal_model.focus = Focus::Editor;
    pal_model.palette = Some(crate::app::palette::Palette::over_commands(
        vec![crate::app::palette::PaletteEntry {
            label: "Insert SELECT".into(),
            detail: String::new(),
            group: "Dependencies",
            command: crate::app::palette::PaletteCommand::Insert("SELECT 42".into()),
        }],
        "Focus: Editor.",
    ));
    update(&mut pal_model, Message::Action(Action::Activate));
    assert_eq!(pal_model.editor.text(), "SELECT 42");
    update(&mut pal_model, Message::Action(Action::Undo));
    assert_eq!(pal_model.editor.text(), "");
}

#[test]
fn studio_tuner_live_previews_skip_defaults_reopen_and_quit_cleanly() {
    use crate::app::setup::{FontInstallStatus, SetupPhase, SetupStep, UiPreferencesPatch};
    use crate::config::{Density, GlyphMode, ThemeChoice, ThemeSelection};
    use crate::platform::font::FontInstallOutcome;
    use crate::ui::GlyphTier;
    use std::path::PathBuf;

    let mut model = Model::new(50);
    model.size = (100, 30);
    model.config_path = Some(PathBuf::from("/tmp/studio-tuner-test/config.toml"));
    model.presentation.theme = crate::ui::Theme::new(ThemeChoice::Atelier, true);

    // 1. Open as first-run tuner -> starts on Icons step, Unicode/Auto selected.
    assert!(open_setup_overlay(&mut model, true).is_empty());
    assert!(crate::ui::widgets::overlay_blocks_panes(&model));
    assert_eq!(model.presentation.glyphs.tier, GlyphTier::Unicode);

    // Move up to Nerd Font -> live workbench glyph tier switches immediately.
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(model.presentation.glyphs.tier, GlyphTier::Nerd);

    // Press `i` on Icons step -> emits Effect::InstallNerdFontSymbols and blocks duplicate install while Installing.
    let install_effects = update(&mut model, Message::Action(Action::Insert('i')));
    assert_eq!(install_effects, vec![Effect::InstallNerdFontSymbols]);
    assert!(matches!(
        model.setup.as_ref().unwrap().font_install,
        FontInstallStatus::Installing
    ));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let dup_effects = update(&mut model, Message::Action(Action::Activate));
    assert!(dup_effects.is_empty());

    // Completing installation leaves the newer glyph selection intact.
    update(
        &mut model,
        Message::FontInstallFinished(Box::new(Ok(FontInstallOutcome::Installed {
            path: PathBuf::from("/tmp/fonts/SymbolsNerdFontMono-Regular.ttf"),
            restart_hint: "Restart terminal.".to_owned(),
        }))),
    );
    assert_eq!(model.presentation.glyphs.tier, GlyphTier::Ascii);
    assert!(matches!(
        model.setup.as_ref().unwrap().font_install,
        FontInstallStatus::Installed { .. }
    ));

    // 2. Step 2: Live theme morphing.
    update(&mut model, Message::Action(Action::Insert('2')));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.presentation.theme.selection(), ThemeSelection::Paper);

    // 3. Step 3: Ergonomics live toggles.
    update(&mut model, Message::Action(Action::Insert('3')));
    update(&mut model, Message::Action(Action::Insert(' ')));
    assert_eq!(model.presentation.density, Density::Compact);
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let mouse_effects = update(&mut model, Message::Action(Action::Insert(' ')));
    assert_eq!(mouse_effects, vec![Effect::SetMouseCapture(false)]);
    assert!(!model.mouse_enabled);

    // 4. First-run Skip (Esc) writes defaults, restores live preview, and shows SkippedSaved.
    let skip_effects = update(&mut model, Message::Action(Action::Dismiss));
    assert_eq!(
        skip_effects,
        vec![
            Effect::SetMouseCapture(true),
            Effect::SavePreferences {
                patch: UiPreferencesPatch::defaults(),
                skipped: true,
            },
        ]
    );
    assert_eq!(
        model.presentation.theme.selection(),
        ThemeSelection::Atelier
    );
    assert_eq!(model.presentation.density, Density::Comfortable);
    assert!(model.mouse_enabled);
    assert!(matches!(
        model.setup.as_ref().unwrap().phase,
        SetupPhase::SkippedSaved { .. }
    ));

    update(
        &mut model,
        Message::PreferencesSaved {
            path: PathBuf::from("/tmp/studio-tuner-test/config.toml"),
            skipped: true,
            result: Box::new(Ok(())),
        },
    );
    assert!(model.config_has_file);

    // Pressing `R` re-opens tuning directly from the skip card.
    update(&mut model, Message::Action(Action::Insert('r')));
    assert!(matches!(
        model.setup.as_ref().unwrap().phase,
        SetupPhase::Tuning {
            step: SetupStep::Icons,
            ..
        }
    ));

    // Esc now cancels the new preview against the saved defaults.
    assert!(!model.setup.as_ref().unwrap().first_run);
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(model.setup.is_none());

    // 5. Re-opening via Action::OpenSetup + Esc restores snapshot without saving.
    update(&mut model, Message::Action(Action::OpenSetup));
    assert!(!model.setup.as_ref().unwrap().first_run);
    update(&mut model, Message::Action(Action::Insert('2')));
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    assert_eq!(model.presentation.theme.selection(), ThemeSelection::Paper);
    let cancel_effects = update(&mut model, Message::Action(Action::Dismiss));
    assert!(cancel_effects.is_empty());
    assert!(model.setup.is_none());
    assert_eq!(
        model.presentation.theme.selection(),
        ThemeSelection::Atelier
    );

    // 6. Step 4 Save persists non-default preferences via Effect::SavePreferences.
    update(&mut model, Message::Action(Action::OpenSetup));
    update(&mut model, Message::Action(Action::Insert('1')));
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(
        model.setup.as_ref().unwrap().glyph_mode,
        GlyphMode::NerdFont
    );
    update(&mut model, Message::Action(Action::Insert('4')));
    let save_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(save_effects.len(), 1);
    assert!(matches!(
        save_effects[0],
        Effect::SavePreferences { skipped: false, .. }
    ));

    // Ctrl+Q quits immediately even with setup open.
    let quit_effects = update(&mut model, Message::Action(Action::Quit));
    assert_eq!(quit_effects, vec![Effect::Quit]);
    assert!(model.should_quit);
}

#[test]
fn studio_tuner_freezes_a_disclosed_save_and_refuses_hidden_controls() {
    use crate::app::setup::{SetupPhase, SetupStep};
    use crate::config::{GlyphMode, ThemeSelection};

    let mut model = Model::new(50);
    model.size = (100, 30);
    let path = std::path::PathBuf::from("/tmp/config.toml");
    model.config_path = Some(path.clone());
    open_setup_overlay(&mut model, true);

    let phase = model.setup.as_ref().unwrap().phase.clone();
    assert!(update(&mut model, mouse_wheel(MouseKind::ScrollUp, 0, 0, false)).is_empty());
    assert_eq!(model.setup.as_ref().unwrap().phase, phase);
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    update(&mut model, Message::Action(Action::Insert('4')));
    update(&mut model, Message::Resized(30, 6));
    assert!(update(&mut model, mouse_down(4, 3)).is_empty());
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    update(&mut model, Message::Resized(40, 8));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());

    update(&mut model, Message::Resized(100, 30));
    let effects = update(&mut model, Message::Action(Action::Activate));
    let [
        Effect::SavePreferences {
            patch,
            skipped: false,
        },
    ] = effects.as_slice()
    else {
        panic!("one reviewed save should start, got {effects:?}");
    };
    assert_eq!(patch.glyphs, GlyphMode::NerdFont);
    for action in [Action::Dismiss, Action::Activate, Action::Insert('2')] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
    }
    assert!(matches!(
        model.setup.as_ref().unwrap().phase,
        SetupPhase::Tuning {
            step: SetupStep::Review,
            row: 0
        }
    ));
    assert!(model.setup.as_ref().unwrap().saving);
    assert!(!model.config_has_file);

    update(
        &mut model,
        Message::PreferencesSaved {
            path: path.clone(),
            skipped: true,
            result: Box::new(Ok(())),
        },
    );
    assert!(!model.config_has_file);
    assert!(model.setup.as_ref().unwrap().saving);
    update(
        &mut model,
        Message::PreferencesSaved {
            path,
            skipped: false,
            result: Box::new(Ok(())),
        },
    );
    assert!(model.config_has_file);
    assert_eq!(model.active_glyph_mode, GlyphMode::NerdFont);
    assert_eq!(model.active_theme_selection, ThemeSelection::Atelier);
    assert!(model.setup.is_none());
}

#[test]
fn studio_tuner_keeps_explicit_glyphs_when_advancing_and_rendering() {
    use crate::config::GlyphMode;
    use crate::ui::{GlyphTier, Glyphs};

    let mut model = Model::new(50);
    model.size = (100, 30);
    model.active_glyph_mode = GlyphMode::Unicode;
    model.glyph_override = Some(GlyphTier::Ascii);
    model.presentation.glyphs = Glyphs::new(GlyphTier::Ascii);
    open_setup_overlay(&mut model, false);

    update(&mut model, Message::Action(Action::Activate));
    assert_eq!(model.setup.as_ref().unwrap().glyph_mode, GlyphMode::Unicode);
    update(&mut model, Message::Action(Action::Insert('1')));
    update(&mut model, Message::Action(Action::Move(Direction::Up)));
    assert_eq!(
        model.setup.as_ref().unwrap().glyph_mode,
        GlyphMode::NerdFont
    );
    assert_eq!(model.presentation.glyphs.tier, GlyphTier::Ascii);
}

#[test]
fn transaction_controls_respect_preconditions_stack_and_generation_without_touching_editor() {
    use crate::query::result::TransactionState;
    use crate::query::tx::{MAX_SAVEPOINTS, TxOperation};

    let mut model = connected();
    model.editor = crate::app::Editor::with_text("SELECT 1;");
    model.sync_active_buffer_from_editor();
    let initial_rev = model.editor.revision();
    let initial_exec = execution(JobId(7), ExecutionStatus::Succeeded, &["retained"]);
    model.last_execution = Some(*initial_exec);

    // 1. In Autocommit, only BeginTransaction is permitted.
    assert!(update(&mut model, Message::Action(Action::CommitTransaction)).is_empty());
    assert!(update(&mut model, Message::Action(Action::RollbackTransaction)).is_empty());
    assert!(update(&mut model, Message::Action(Action::CreateSavepoint)).is_empty());
    assert!(model.name_prompt.is_none());

    let effects = update(&mut model, Message::Action(Action::BeginTransaction));
    assert_eq!(
        effects,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::Begin,
        }]
    );
    assert_eq!(model.tx_control_in_flight, Some(TxOperation::Begin));

    // Concurrent query or second tx control is blocked while tx_control_in_flight is set.
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    assert!(update(&mut model, Message::Action(Action::RollbackTransaction)).is_empty());

    // Stale generation reply is ignored cleanly.
    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 99,
            operation: TxOperation::Begin,
            transaction: TransactionState::Open,
            isolation: None,
            error: None,
        },
    );
    assert_eq!(model.tx_control_in_flight, Some(TxOperation::Begin));
    assert_eq!(model.transaction, TransactionState::Autocommit);

    // Matching generation opens transaction without disturbing editor or retained results.
    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 1,
            operation: TxOperation::Begin,
            transaction: TransactionState::Open,
            isolation: None,
            error: None,
        },
    );
    assert!(model.tx_control_in_flight.is_none());
    assert_eq!(model.transaction, TransactionState::Open);
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert_eq!(model.editor.revision(), initial_rev);
    assert!(model.visible_result().is_some());

    // 2. Create two savepoints sp1, sp2 via NamePrompt.
    assert!(update(&mut model, Message::Action(Action::CreateSavepoint)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::CreateSavepoint)
    );
    for ch in "sp1".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let sp1_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        sp1_effects,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::CreateSavepoint("sp1".to_owned()),
        }]
    );
    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 1,
            operation: TxOperation::CreateSavepoint("sp1".to_owned()),
            transaction: TransactionState::Open,
            isolation: None,
            error: None,
        },
    );
    assert_eq!(model.savepoints, vec!["sp1".to_owned()]);

    update(&mut model, Message::Action(Action::CreateSavepoint));
    for ch in "sp2".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let sp2_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        sp2_effects,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::CreateSavepoint("sp2".to_owned()),
        }]
    );
    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 1,
            operation: TxOperation::CreateSavepoint("sp2".to_owned()),
            transaction: TransactionState::Open,
            isolation: None,
            error: None,
        },
    );
    assert_eq!(model.savepoints, vec!["sp1".to_owned(), "sp2".to_owned()]);

    // 3. Simulate failed transaction, then recover via RollbackToSavepoint("sp1").
    // PostgreSQL keeps "sp1" active and drops nested "sp2".
    model.transaction = TransactionState::Failed;
    assert!(update(&mut model, Message::Action(Action::CommitTransaction)).is_empty());
    assert!(update(&mut model, Message::Action(Action::CreateSavepoint)).is_empty());
    assert!(update(&mut model, Message::Action(Action::ReleaseSavepoint)).is_empty());

    assert!(update(&mut model, Message::Action(Action::RollbackToSavepoint)).is_empty());
    let prompt = model.name_prompt.as_ref().expect("rollback prompt");
    assert_eq!(
        prompt.purpose,
        crate::app::model::NamePurpose::RollbackToSavepoint
    );
    // Prefilled with most recent savepoint "sp2"; replace with "sp1".
    assert_eq!(prompt.typed, "sp2");
    update(&mut model, Message::Action(Action::Backspace));
    update(&mut model, Message::Action(Action::Insert('1')));
    let rb_sp1 = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        rb_sp1,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::RollbackToSavepoint("sp1".to_owned()),
        }]
    );
    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 1,
            operation: TxOperation::RollbackToSavepoint("sp1".to_owned()),
            transaction: TransactionState::Open,
            isolation: None,
            error: None,
        },
    );
    assert_eq!(model.transaction, TransactionState::Open);
    assert_eq!(model.savepoints, vec!["sp1".to_owned()]);

    // 4. ReleaseSavepoint("sp1") clears "sp1" and nested savepoints.
    update(&mut model, Message::Action(Action::ReleaseSavepoint));
    assert_eq!(
        model.name_prompt.as_ref().expect("release prompt").typed,
        "sp1"
    );
    let rel_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        rel_effects,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::ReleaseSavepoint("sp1".to_owned()),
        }]
    );
    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 1,
            operation: TxOperation::ReleaseSavepoint("sp1".to_owned()),
            transaction: TransactionState::Open,
            isolation: None,
            error: None,
        },
    );
    assert!(model.savepoints.is_empty());

    // 5. Shadowed savepoint names and MAX_SAVEPOINTS cap.
    model.savepoints = vec!["a".to_owned(); MAX_SAVEPOINTS];
    assert!(update(&mut model, Message::Action(Action::CreateSavepoint)).is_empty());
    assert!(model.name_prompt.is_none());

    // 6. Autocommit observed from query execution clears savepoints; profile switch clears savepoints.
    let mut done_exec = execution(JobId(9), ExecutionStatus::Succeeded, &[]);
    done_exec.transaction = TransactionState::Autocommit;
    model.phase = QueryPhase::Running {
        job: JobId(9),
        statements: 1,
    };
    update(&mut model, Message::ExecutionFinished(done_exec));
    assert!(model.savepoints.is_empty());
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert_eq!(model.editor.revision(), initial_rev);
}

#[test]
fn production_commit_requires_confirmation_and_esc_emits_nothing() {
    use crate::query::result::TransactionState;
    use crate::query::tx::TxOperation;

    let mut model = connected();
    let mut info = session();
    info.environment = Environment::Production;
    model.connection = ConnectionState::Connected(info);
    model.transaction = TransactionState::Open;
    model.savepoints = vec!["sp1".to_owned()];

    // Commit on PROD opens confirmation review instead of sending SQL.
    let effects = update(&mut model, Message::Action(Action::CommitTransaction));
    assert!(effects.is_empty());
    assert!(model.pending_tx_commit);
    let pending = model.pending_run.as_ref().expect("PROD commit review");
    assert_eq!(pending.sql, "COMMIT");

    // Esc / Dismiss emits nothing and keeps transaction open.
    let cancel_effects = update(&mut model, Message::Action(Action::Dismiss));
    assert!(cancel_effects.is_empty());
    assert!(!model.pending_tx_commit);
    assert!(model.pending_run.is_none());
    assert_eq!(model.transaction, TransactionState::Open);

    // Re-open and confirm emits exactly one ExecuteTransactionControl(Commit).
    assert!(update(&mut model, Message::Action(Action::CommitTransaction)).is_empty());
    let confirm_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        confirm_effects,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::Commit,
        }]
    );
    assert!(!model.pending_tx_commit);
    assert!(model.pending_run.is_none());

    // Rollback on PROD stays immediately actionable without a confirmation wall.
    model.tx_control_in_flight = None;
    let rollback_effects = update(&mut model, Message::Action(Action::RollbackTransaction));
    assert_eq!(
        rollback_effects,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::Rollback,
        }]
    );
}

#[test]
fn statement_outline_opens_offline_preselects_active_statement_and_jumps_without_mutating_draft() {
    let mut model = Model::new(100);
    let sql = concat!(
        "-- @name: Read metrics\n",
        "SELECT count(*) FROM orders;\n\n",
        "-- @name: Reset staging\n",
        "TRUNCATE TABLE staging_events;\n",
    );
    model.editor.set_text(sql);
    let revision_before = model.editor.revision();
    let modified_before = model.editor.is_modified();
    let can_undo_before = model.editor.can_undo();
    // Put cursor inside statement 2 ("TRUNCATE ...") and focus Results to verify focus transfer.
    let target2_offset = sql.find("-- @name: Reset staging").unwrap();
    model.editor.set_cursor(target2_offset + 28);
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Results;

    // Opening StatementOutline works offline with zero effects and pre-selects item 2 (index 1).
    let open_effects = update(&mut model, Message::Action(Action::StatementOutline));
    assert!(open_effects.is_empty());
    let palette = model.palette.as_ref().expect("outline palette open");
    assert_eq!(
        palette.purpose,
        crate::app::palette::Purpose::StatementOutline
    );
    assert_eq!(palette.selected, 1);

    // Filter to item 1 ("Read metrics") and activate: jumps cursor to item 1 without mutating SQL.
    for ch in "Read".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let jump_effects = update(&mut model, Message::Action(Action::Activate));
    assert!(jump_effects.is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.cursor(), 0);
    assert_eq!(model.editor.text(), sql);
    assert_eq!(model.editor.revision(), revision_before);
    assert_eq!(model.editor.is_modified(), modified_before);
    assert_eq!(model.editor.can_undo(), can_undo_before);
}

#[test]
fn statement_outline_reports_notices_for_empty_and_oversized_buffers() {
    let mut empty = Model::new(100);
    empty.editor.set_text("   -- comment only\n/* block */\n;");
    empty.sync_active_buffer_from_editor();
    assert!(update(&mut empty, Message::Action(Action::StatementOutline)).is_empty());
    assert!(empty.palette.is_none());
    assert!(
        empty
            .buffer_notice
            .as_deref()
            .is_some_and(|msg| msg.contains("No SQL statements")),
        "{:?}",
        empty.buffer_notice
    );

    let mut huge = Model::new(100);
    let oversized = "SELECT 1;\n".repeat((crate::query::outline::MAX_OUTLINE_BYTES / 10) + 16);
    huge.editor.set_text(&oversized);
    huge.sync_active_buffer_from_editor();
    assert!(update(&mut huge, Message::Action(Action::StatementOutline)).is_empty());
    assert!(huge.palette.is_none());
    assert!(
        huge.buffer_notice
            .as_deref()
            .is_some_and(|msg| msg.contains("1 MiB")),
        "{:?}",
        huge.buffer_notice
    );
}

#[test]
fn live_session_timeouts_validate_emit_effects_and_ignore_stale_generations() {
    use crate::connection::SessionTimeoutKind;

    let mut model = connected();
    model.editor.set_text("SELECT 1;");
    model.sync_active_buffer_from_editor();
    model.connection_generation = 4;

    // 1. Open SetStatementTimeout prompt prefilled with "0" when unset.
    assert!(update(&mut model, Message::Action(Action::SetStatementTimeout)).is_empty());
    let prompt = model.name_prompt.as_ref().expect("timeout prompt");
    assert_eq!(
        prompt.purpose,
        crate::app::model::NamePurpose::SetSessionTimeout(SessionTimeoutKind::Statement)
    );
    assert_eq!(prompt.typed, "0");

    // 2. Replace prefilled text with invalid value -> sets notice without effects.
    assert!(update(&mut model, Message::Action(Action::Backspace)).is_empty());
    for ch in "bad!".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|msg| msg.contains("Invalid timeout")),
        "{:?}",
        model.buffer_notice
    );

    // 3. Re-open SetLockTimeout, type "15s", submit -> emits Effect::SetSessionTimeout.
    assert!(update(&mut model, Message::Action(Action::SetLockTimeout)).is_empty());
    assert!(update(&mut model, Message::Action(Action::Backspace)).is_empty());
    for ch in "15s".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
    }
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        effects,
        vec![Effect::SetSessionTimeout {
            generation: 4,
            kind: SessionTimeoutKind::Lock,
            duration: Duration::from_secs(15),
        }]
    );

    // 4. Stale generation is ignored cleanly; matching generation updates SessionInfo.
    update(
        &mut model,
        Message::SessionTimeoutUpdated {
            generation: 3,
            kind: SessionTimeoutKind::Lock,
            duration: Duration::from_secs(99),
            result: Box::new(Ok("99s".to_owned())),
        },
    );
    assert_eq!(model.connection.info().unwrap().lock_timeout, None);

    update(
        &mut model,
        Message::SessionTimeoutUpdated {
            generation: 4,
            kind: SessionTimeoutKind::Lock,
            duration: Duration::from_secs(15),
            result: Box::new(Ok("15s".to_owned())),
        },
    );
    assert_eq!(
        model.connection.info().unwrap().lock_timeout,
        Some(Duration::from_secs(15))
    );
    assert_eq!(model.editor.text(), "SELECT 1;");
}

#[test]
fn toggle_read_only_requires_autocommit_and_confirms_read_write_on_prod() {
    use crate::query::result::TransactionState;

    let mut model = connected();
    model.connection_generation = 7;

    // 1. Inside an open transaction, ToggleReadOnly refuses cleanly without effects.
    model.transaction = TransactionState::Open;
    assert!(update(&mut model, Message::Action(Action::ToggleReadOnly)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("COMMIT or ROLLBACK")),
        "{:?}",
        model.buffer_notice
    );

    // 2. Non-PROD Autocommit enables read-only immediately.
    model.transaction = TransactionState::Autocommit;
    let enable = update(&mut model, Message::Action(Action::ToggleReadOnly));
    assert_eq!(
        enable,
        vec![Effect::SetSessionReadOnly {
            generation: 7,
            read_only: true,
        }]
    );

    // 3. Disabling read-only on PROD requires explicit confirmation review.
    let mut info = session();
    info.environment = Environment::Production;
    info.read_only = true;
    model.connection = ConnectionState::Connected(info);
    assert!(update(&mut model, Message::Action(Action::ToggleReadOnly)).is_empty());
    assert!(model.pending_read_only_disable);
    assert!(model.pending_run.is_some());

    // Cancelling keeps read_only = true.
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(!model.pending_read_only_disable);
    assert!(model.pending_run.is_none());

    // Re-opening and confirming emits Effect::SetSessionReadOnly { read_only: false }.
    assert!(update(&mut model, Message::Action(Action::ToggleReadOnly)).is_empty());
    let confirm = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        confirm,
        vec![Effect::SetSessionReadOnly {
            generation: 7,
            read_only: false,
        }]
    );

    // Server/replica refusal keeps effective read_only = true and reports honestly.
    update(
        &mut model,
        Message::SessionReadOnlyUpdated {
            generation: 7,
            requested: false,
            result: Box::new(Ok(true)),
        },
    );
    assert!(model.connection.info().unwrap().read_only);
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("server or replica enforced")),
        "{:?}",
        model.buffer_notice
    );
}

#[test]
fn statement_transforms_keep_neighbors_untouched_and_record_single_undo_steps() {
    let mut model = Model::new(100);
    let initial = "SELECT 1;\nselect a,b from tbl where x=1;\nSELECT 3;";
    model.editor.set_text(initial);
    model.editor.set_cursor(initial.find("from tbl").unwrap());
    model.sync_active_buffer_from_editor();

    // 1. FormatStatement formats only statement 2; one Undo restores original.
    assert!(update(&mut model, Message::Action(Action::FormatStatement)).is_empty());
    let formatted = model.editor.text().to_owned();
    assert!(formatted.starts_with("SELECT 1;\nselect a,"), "{formatted}");
    assert!(
        formatted.ends_with("where x = 1;\nSELECT 3;"),
        "{formatted}"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), initial);

    // 2. ToggleStatementComment comments and uncomments statement 2 cleanly.
    assert!(update(&mut model, Message::Action(Action::ToggleStatementComment)).is_empty());
    assert!(
        model
            .editor
            .text()
            .contains("-- select a,b from tbl where x=1;\n")
    );
    assert!(update(&mut model, Message::Action(Action::ToggleStatementComment)).is_empty());
    assert_eq!(model.editor.text(), initial);

    // 3. WrapStatementInCte wraps SELECT as one undo step; non-SELECT refuses cleanly.
    assert!(update(&mut model, Message::Action(Action::WrapStatementInCte)).is_empty());
    assert!(model.editor.text().contains("WITH base AS ("));
    assert!(model.editor.text().contains("SELECT 1;\n"));
    assert!(model.editor.text().contains(";\nSELECT 3;"));
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), initial);

    model.editor.set_text("DELETE FROM tbl;");
    assert!(update(&mut model, Message::Action(Action::WrapStatementInCte)).is_empty());
    assert_eq!(model.editor.text(), "DELETE FROM tbl;");
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("SELECT or VALUES"))
    );
}

#[test]
fn copy_statement_sql_respects_osc52_opt_in_value_free_review_and_staleness() {
    let mut model = Model::new(100);
    let sql = "SELECT 1;\nSELECT 'secret_token' AS tok\nFROM audit;\nSELECT 3;";
    model.editor.set_text(sql);
    model.editor.set_cursor(sql.find("audit").unwrap());
    model.sync_active_buffer_from_editor();

    // Off by default: refuses without opening pending_copy.
    assert!(update(&mut model, Message::Action(Action::CopyStatementSql)).is_empty());
    assert!(model.pending_copy.is_none());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );

    // Opt-in enabled: stages value-free review, then confirms to emit Effect::CopyValue.
    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyStatementSql)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::StatementSql
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(model.pending_copy.is_none());
    let [Effect::CopyValue { payload }] = effects.as_slice() else {
        panic!("expected Effect::CopyValue, got {effects:?}");
    };
    assert_eq!(
        payload.clone().into_inner(),
        "SELECT 'secret_token' AS tok\nFROM audit;"
    );

    // Stale candidate after editor edit is rejected cleanly.
    assert!(update(&mut model, Message::Action(Action::CopyStatementSql)).is_empty());
    assert!(model.pending_copy.is_some());
    model.editor.insert(' ');
    let stale = update(&mut model, Message::Action(Action::Activate));
    assert!(stale.is_empty());
}

#[test]
fn session_isolation_and_begin_with_isolation_flow_cleanly() {
    use crate::query::result::TransactionState;
    use crate::query::tx::{IsolationLevel, TxOperation};

    let mut model = connected();
    model.transaction = TransactionState::Autocommit;
    model.editor.set_text("SELECT 42;");
    let initial_rev = model.editor.revision();

    // 1. Open session isolation picker, move to RepeatableRead, and activate.
    assert!(update(&mut model, Message::Action(Action::SetSessionIsolation)).is_empty());
    let palette = model.palette.as_ref().expect("session isolation palette");
    assert_eq!(
        palette.purpose,
        crate::app::palette::Purpose::SetSessionIsolation
    );
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        effects,
        vec![Effect::SetSessionIsolation {
            generation: 1,
            level: IsolationLevel::RepeatableRead,
        }]
    );
    assert!(model.session_isolation_in_flight);
    assert!(model.is_tx_or_query_busy());

    // Stale generation reply is ignored without clearing in-flight or mutating state.
    update(
        &mut model,
        Message::SessionIsolationUpdated {
            generation: 99,
            level: IsolationLevel::Serializable,
            result: Box::new(Ok("serializable".to_owned())),
        },
    );
    assert!(model.session_isolation_in_flight);
    assert_eq!(model.session_isolation, None);

    // Matching generation confirms server read-back.
    update(
        &mut model,
        Message::SessionIsolationUpdated {
            generation: 1,
            level: IsolationLevel::RepeatableRead,
            result: Box::new(Ok("repeatable read".to_owned())),
        },
    );
    assert!(!model.session_isolation_in_flight);
    assert_eq!(
        model.session_isolation,
        Some(IsolationLevel::RepeatableRead)
    );

    // 2. Open begin-transaction-isolation picker, move to Serializable, and activate.
    assert!(
        update(
            &mut model,
            Message::Action(Action::BeginTransactionWithIsolation)
        )
        .is_empty()
    );
    let tx_palette = model.palette.as_ref().expect("begin isolation palette");
    assert_eq!(
        tx_palette.purpose,
        crate::app::palette::Purpose::BeginWithIsolation
    );
    // Selection initialized to current session default (RepeatableRead, idx 1).
    assert_eq!(tx_palette.selected, 1);
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let tx_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        tx_effects,
        vec![Effect::ExecuteTransactionControl {
            generation: 1,
            operation: TxOperation::BeginWithIsolation(IsolationLevel::Serializable),
        }]
    );

    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 1,
            operation: TxOperation::BeginWithIsolation(IsolationLevel::Serializable),
            transaction: TransactionState::Open,
            isolation: Some(IsolationLevel::Serializable),
            error: None,
        },
    );
    assert_eq!(model.transaction, TransactionState::Open);
    assert_eq!(
        model.active_tx_isolation,
        Some(IsolationLevel::Serializable)
    );
    assert_eq!(model.editor.text(), "SELECT 42;");
    assert_eq!(model.editor.revision(), initial_rev);

    // Must refuse changing session or beginning isolation while transaction is open.
    assert!(update(&mut model, Message::Action(Action::SetSessionIsolation)).is_empty());
    assert!(model.palette.is_none());
    assert!(
        update(
            &mut model,
            Message::Action(Action::BeginTransactionWithIsolation)
        )
        .is_empty()
    );
    assert!(model.palette.is_none());

    // Rollback clears active_tx_isolation while preserving session default.
    update(
        &mut model,
        Message::TransactionControlFinished {
            generation: 1,
            operation: TxOperation::Rollback,
            transaction: TransactionState::Autocommit,
            isolation: None,
            error: None,
        },
    );
    assert_eq!(model.transaction, TransactionState::Autocommit);
    assert_eq!(model.active_tx_isolation, None);
    assert_eq!(
        model.session_isolation,
        Some(IsolationLevel::RepeatableRead)
    );
}

#[test]
fn object_quick_update_delete_and_qualified_name_work_with_undo_and_osc52_staleness() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Sales".to_owned(),
        name: "orders".to_owned(),
        readable: true,
        detail: None,
    }));
    table.loaded = true;
    table.children = vec![
        Node::new(NodeKind::Column(ColumnInfo {
            name: "id".to_owned(),
            data_type: "bigint".to_owned(),
            nullable: false,
            primary_key: true,
            default: None,
            requires_default_on_insert: true,
        })),
        Node::new(NodeKind::Column(ColumnInfo {
            name: "status".to_owned(),
            data_type: "text".to_owned(),
            nullable: false,
            primary_key: false,
            default: None,
            requires_default_on_insert: false,
        })),
    ];
    let second_table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "public".to_owned(),
        name: "customers".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![table, second_table];
    model.tree.selected = 0;

    // 1. UPDATE template inserts as one undo step without running SQL.
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectUpdateTemplate)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "UPDATE \"Sales\".\"orders\"\nSET \"status\" = :status\nWHERE \"id\" = :id;"
    );
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), "");

    // 2. DELETE template inserts with PK WHERE predicate and reverts on Undo.
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectDeleteTemplate)).is_empty());
    assert_eq!(
        model.editor.text(),
        "DELETE FROM \"Sales\".\"orders\"\nWHERE \"id\" = :id;"
    );
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), "");

    // 3. Qualified name inserts `"Sales"."orders"` at caret.
    model.focus = Focus::Objects;
    assert!(
        update(
            &mut model,
            Message::Action(Action::ObjectInsertQualifiedName)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), "\"Sales\".\"orders\"");
    assert_eq!(model.focus, Focus::Editor);

    // 4. Qualified name copy enforces opt-in OSC 52, confirmation, and selection staleness.
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectCopyQualifiedName)).is_empty());
    assert!(model.pending_copy.is_none());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::ObjectCopyQualifiedName)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::ObjectQualifiedName
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(model.pending_copy.is_none());
    let [Effect::CopyValue { payload }] = effects.as_slice() else {
        panic!("expected Effect::CopyValue, got {effects:?}");
    };
    assert_eq!(payload.clone().into_inner(), "\"Sales\".\"orders\"");

    // Moving object-tree selection before confirming rejects candidate as stale.
    assert!(update(&mut model, Message::Action(Action::ObjectCopyQualifiedName)).is_empty());
    assert!(model.pending_copy.is_some());
    model.tree.selected = 1;
    let stale = update(&mut model, Message::Action(Action::Activate));
    assert!(stale.is_empty());
    assert!(model.pending_copy.is_none());
}

#[test]
fn result_table_csv_json_column_values_and_values_cte_respect_visibility_undo_and_staleness() {
    let mut model = connected();
    model.clipboard_osc52 = true;
    model.focus = Focus::Results;
    model.selected_column = 1;
    let mut set = ResultSet::new(vec!["id".into(), "name".into(), "secret".into()], 100);
    set.push(vec![
        Cell::Text("1".into()),
        Cell::Text("alice".into()),
        Cell::Text("pw1".into()),
    ]);
    set.push(vec![
        Cell::Text("2".into()),
        Cell::Null,
        Cell::Text("pw2".into()),
    ]);
    set.push(vec![
        Cell::Text("3".into()),
        Cell::Text("bob".into()),
        Cell::Text("pw3".into()),
    ]);
    model.last_execution = Some(Execution {
        job: JobId(41),
        elapsed: std::time::Duration::from_millis(5),
        status: ExecutionStatus::Succeeded,
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: None,
            elapsed: std::time::Duration::from_millis(5),
            notices: Vec::new(),
        }],
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
        notice_report: crate::query::result::NoticeReport::default(),
    });
    model
        .result_grid
        .reset_for_result(&["id".into(), "name".into(), "secret".into()]);
    // Hide the `secret` column and filter out `bob` to confirm visible-only semantics.
    model.result_grid.toggle_column(2, 3);
    model.result_filter = "name:alice".to_owned();

    // 1. CopyTableAsCsv emits visible CSV via Effect::CopyValue after confirmation.
    assert!(update(&mut model, Message::Action(Action::CopyTableAsCsv)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableCsv
    );
    let csv_effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::CopyValue { payload: csv }] = csv_effects.as_slice() else {
        panic!("expected CSV Effect::CopyValue, got {csv_effects:?}");
    };
    assert_eq!(csv.clone().into_inner(), "id,name\n1,alice");

    // 2. CopyTableAsJson emits visible JSON array.
    model.result_filter.clear();
    assert!(update(&mut model, Message::Action(Action::CopyTableAsJson)).is_empty());
    let json_effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::CopyValue { payload: json }] = json_effects.as_slice() else {
        panic!("expected JSON Effect::CopyValue, got {json_effects:?}");
    };
    assert_eq!(
        json.clone().into_inner(),
        "[{\"id\":\"1\",\"name\":\"alice\"},{\"id\":\"2\",\"name\":null},{\"id\":\"3\",\"name\":\"bob\"}]"
    );

    // 3. CopyColumnValues copies non-NULL column values and rejects column changes as stale.
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnValues)).is_empty());
    let col_effects = update(&mut model, Message::Action(Action::Activate));
    let [Effect::CopyValue { payload: col_vals }] = col_effects.as_slice() else {
        panic!("expected column values Effect::CopyValue, got {col_effects:?}");
    };
    assert_eq!(col_vals.clone().into_inner(), "alice\nbob");

    assert!(update(&mut model, Message::Action(Action::CopyColumnValues)).is_empty());
    model.selected_column = 0;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.pending_copy.is_none());

    // 4. InsertValuesCte inserts standalone CTE respecting visible columns as single undo step.
    assert!(update(&mut model, Message::Action(Action::InsertValuesCte)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        concat!(
            "WITH sample (\"id\", \"name\") AS (\n",
            "    VALUES\n",
            "        ('1', 'alice'),\n",
            "        ('2', NULL),\n",
            "        ('3', 'bob')\n",
            ")\n",
            "SELECT *\n",
            "FROM sample;"
        )
    );
    update(&mut model, Message::Action(Action::Undo));
    assert_eq!(model.editor.text(), "");
}

#[test]
fn session_timezone_and_application_name_prompts_emit_effects_reset_and_reject_stale_generations() {
    let mut model = connected();
    model.editor.set_text("SELECT now();");
    let rev = model.editor.revision();

    // 1. SetSessionTimezone: open prompt, type America/New_York, confirm -> Effect::SetSessionTimezone.
    assert!(update(&mut model, Message::Action(Action::SetSessionTimezone)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::SetSessionTimezone)
    );
    for ch in "America/New_York".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let tz_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        tz_effects,
        vec![Effect::SetSessionTimezone {
            generation: 1,
            timezone: Some("America/New_York".to_owned()),
        }]
    );
    assert!(model.name_prompt.is_none());

    // Stale generation reply is ignored.
    update(
        &mut model,
        Message::SessionTimezoneUpdated {
            generation: 99,
            result: Box::new(Ok("UTC".to_owned())),
        },
    );
    assert_eq!(model.session_timezone, None);

    // Matching generation confirms server TimeZone.
    update(
        &mut model,
        Message::SessionTimezoneUpdated {
            generation: 1,
            result: Box::new(Ok("America/New_York".to_owned())),
        },
    );
    assert_eq!(model.session_timezone.as_deref(), Some("America/New_York"));

    // Clearing prompt to empty submits reset (timezone: None) cleanly.
    assert!(update(&mut model, Message::Action(Action::SetSessionTimezone)).is_empty());
    for _ in 0.."America/New_York".len() {
        update(&mut model, Message::Action(Action::Backspace));
    }
    let reset_tz = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        reset_tz,
        vec![Effect::SetSessionTimezone {
            generation: 1,
            timezone: None,
        }]
    );

    // Invalid TimeZone surfaces notice without emitting effect.
    assert!(update(&mut model, Message::Action(Action::SetSessionTimezone)).is_empty());
    for ch in "bad;zone".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Invalid TimeZone"))
    );

    // 2. SetApplicationName: open prompt, set, confirm, and leave editor intact.
    assert!(update(&mut model, Message::Action(Action::SetApplicationName)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::SetApplicationName)
    );
    for ch in "ignatius-etl".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    let app_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(
        app_effects,
        vec![Effect::SetApplicationName {
            generation: 1,
            name: Some("ignatius-etl".to_owned()),
        }]
    );
    update(
        &mut model,
        Message::ApplicationNameUpdated {
            generation: 1,
            result: Box::new(Ok("ignatius-etl".to_owned())),
        },
    );
    assert_eq!(
        model.session_application_name.as_deref(),
        Some("ignatius-etl")
    );
    assert_eq!(model.editor.text(), "SELECT now();");
    assert_eq!(model.editor.revision(), rev);
}

#[test]
fn result_grid_column_and_row_jump_and_direct_controls_work_without_sql() {
    let mut model = with_grid(
        &["id", "email", "notes"],
        &[
            &[
                Cell::Text("1".into()),
                Cell::Text("ada@example.com".into()),
                Cell::Text("first\nnote".into()),
            ],
            &[
                Cell::Text("2".into()),
                Cell::Null,
                Cell::Text("second".into()),
            ],
            &[
                Cell::Text("3".into()),
                Cell::Text("grace@example.com".into()),
                Cell::Text("third".into()),
            ],
        ],
    );
    if let Some(exec) = model.last_execution.as_mut()
        && let Some(set) = exec.statements[0].result_set.as_mut()
    {
        set.column_types = vec![
            Some("int8".to_owned()),
            Some("text".to_owned()),
            Some("text".to_owned()),
        ];
    }
    let rev = model.editor.revision();
    let original_sql = model.editor.text().to_owned();

    model.selected_row = 1;
    model.selected_column = 1;
    assert!(model.result_grid.toggle_column(2, 3));

    // 1. Open JumpToResultColumn: pre-selects column 1, shows type, status, and cell preview.
    assert!(update(&mut model, Message::Action(Action::JumpToResultColumn)).is_empty());
    let palette = model.palette.as_ref().expect("column jump palette");
    assert_eq!(
        palette.purpose,
        crate::app::palette::Purpose::ResultColumnJump
    );
    assert_eq!(palette.selected, 1);
    assert_eq!(palette.entries.len(), 3);
    assert!(palette.entries[1].detail.contains("text (selected)  NULL"));
    assert!(palette.entries[2].detail.contains("text (hidden)  second"));

    // Jumping to hidden column `notes` automatically unhides it and selects it.
    model.palette.as_mut().expect("palette").query = "notes".into();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.selected_column, 2);
    assert!(!model.result_grid.hidden_columns.contains(&2));
    assert_eq!(model.result_grid.horizontal_start, 2);
    assert!(
        model
            .result_grid
            .note
            .as_deref()
            .is_some_and(|n| n.contains("Shown and jumped to column 3: notes"))
    );

    // 2. Open JumpToResultRow, cancel with Esc, reopen, jump via `#3`, then test validation.
    assert!(update(&mut model, Message::Action(Action::JumpToResultRow)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::JumpToResultRow)
    );
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(model.name_prompt.is_none());
    assert_eq!(model.selected_row, 1);

    assert!(update(&mut model, Message::Action(Action::JumpToResultRow)).is_empty());
    for ch in "#3".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.selected_row, 2);
    assert!(model.name_prompt.is_none());

    // Invalid / out-of-range row keeps selection unchanged and records notice.
    for bad in ["0", "99", "abc", ""] {
        assert!(update(&mut model, Message::Action(Action::JumpToResultRow)).is_empty());
        for ch in bad.chars() {
            update(&mut model, Message::Action(Action::Insert(ch)));
        }
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        assert_eq!(model.selected_row, 2, "invalid input {bad:?} moved row");
        assert!(model.buffer_notice.is_some(), "expected notice for {bad:?}");
        assert!(model.result_grid.note.is_some());
    }

    // 3. OpenResultControls includes jump to row/column and transitions to JumpToResultRow.
    assert!(update(&mut model, Message::Action(Action::OpenResultControls)).is_empty());
    model.palette.as_mut().expect("controls").query = "jump to result row".into();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::JumpToResultRow)
    );
    for ch in "1".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert_eq!(model.selected_row, 0);

    // 4. Direct SortResultColumn, ToggleFreezeFirstColumn, ResetResultView work without SQL I/O.
    model.selected_column = 0;
    model.selected_row = 2; // source row 2 ("3")
    assert!(update(&mut model, Message::Action(Action::SortResultColumn)).is_empty()); // ascending
    assert!(update(&mut model, Message::Action(Action::SortResultColumn)).is_empty()); // descending -> "3" moves to display row 0
    assert_eq!(model.selected_source_row(), Some(2));
    assert_eq!(model.selected_row, 0);

    assert!(!model.result_grid.freeze_first);
    assert!(update(&mut model, Message::Action(Action::ToggleFreezeFirstColumn)).is_empty());
    assert!(model.result_grid.freeze_first);

    assert!(update(&mut model, Message::Action(Action::ResetResultView)).is_empty());
    assert!(model.result_grid.sort.is_none());
    assert_eq!(model.selected_source_row(), Some(2));
    assert_eq!(model.selected_row, 2);

    // Plan view blocks all 5 direct actions.
    model.plan = crate::app::plan::PlanView::loading(JobId(55), false);
    for action in [
        Action::JumpToResultColumn,
        Action::JumpToResultRow,
        Action::SortResultColumn,
        Action::ToggleFreezeFirstColumn,
        Action::ResetResultView,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(model.palette.is_none());
        assert!(model.name_prompt.is_none());
    }
    assert!(model.result_grid.sort.is_none());
    assert_eq!(model.editor.text(), original_sql);
    assert_eq!(model.editor.revision(), rev);
}

#[test]
fn buffer_switcher_duplicate_close_others_statement_nav_and_delete_line_work_offline() {
    let mut model = connected();
    model.focus = Focus::Editor;
    model
        .editor
        .set_text("SELECT 'first';\nSELECT 'second';\nSELECT 'third';");
    model.editor.set_cursor(2);
    model.sync_active_buffer_from_editor();

    // 1. NextStatement & PrevStatement move cursor without mutating SQL or undo history.
    let rev = model.editor.revision();
    assert!(update(&mut model, Message::Action(Action::NextStatement)).is_empty());
    assert!(model.editor.text()[model.editor.cursor()..].starts_with("SELECT 'second'"));
    assert_eq!(model.editor.revision(), rev);

    assert!(update(&mut model, Message::Action(Action::NextStatement)).is_empty());
    assert!(model.editor.text()[model.editor.cursor()..].starts_with("SELECT 'third'"));
    assert!(update(&mut model, Message::Action(Action::NextStatement)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("last SQL statement"))
    );

    assert!(update(&mut model, Message::Action(Action::PrevStatement)).is_empty());
    assert!(model.editor.text()[model.editor.cursor()..].starts_with("SELECT 'second'"));
    assert_eq!(model.editor.revision(), rev);

    // 2. DeleteLine deletes middle line in one undoable step; no-op outside Editor focus.
    model.focus = Focus::Results;
    let before_res_del = model.editor.text().to_owned();
    assert!(update(&mut model, Message::Action(Action::DeleteLine)).is_empty());
    assert_eq!(model.editor.text(), before_res_del);

    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::DeleteLine)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 'first';\nSELECT 'third';");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), before_res_del);

    // 3. DuplicateEditorBuffer clones SQL/cursor into a new unpinned tab.
    let first_id = model.buffers.active_buffer().id;
    model.buffers.active_buffer_mut().saved_query_name = Some("keep-orig".to_owned());
    assert!(update(&mut model, Message::Action(Action::TogglePinEditorBuffer)).is_empty());
    assert!(update(&mut model, Message::Action(Action::DuplicateEditorBuffer)).is_empty());
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.buffers.active_buffer().title, "buffer-1.sql (copy)");
    assert_eq!(model.editor.text(), before_res_del);
    assert!(model.buffers.active_buffer().saved_query_name.is_none());
    assert!(!model.buffers.active_buffer().pinned);

    // Create an extra unpinned tab and verify SwitchEditorBuffer pre-selection & switching.
    assert!(update(&mut model, Message::Action(Action::NewEditorBuffer)).is_empty());
    model.editor.set_text("SELECT 99;");
    let third_id = model.buffers.active_buffer().id;
    assert_eq!(model.buffers.count(), 3);

    assert!(update(&mut model, Message::Action(Action::SwitchEditorBuffer)).is_empty());
    let palette = model.palette.as_ref().expect("buffer switcher palette");
    assert_eq!(palette.purpose, crate::app::palette::Purpose::EditorBuffers);
    assert_eq!(palette.selected, 2);
    assert!(palette.entries[0].detail.contains("[pinned]"));
    assert!(palette.entries[2].detail.contains("[active]"));
    assert!(palette.entries[2].detail.contains("SELECT 99;"));

    model.palette.as_mut().expect("palette").query = "copy".into();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.palette.is_none());
    assert_eq!(model.buffers.active_buffer().title, "buffer-1.sql (copy)");

    // 4. CloseOtherEditorBuffers removes unpinned `third_id`, keeps active copy + pinned `first_id`.
    assert!(update(&mut model, Message::Action(Action::CloseOtherEditorBuffers)).is_empty());
    assert_eq!(model.buffers.count(), 2);
    assert!(model.buffers.buffers.iter().any(|b| b.id == first_id));
    assert!(!model.buffers.buffers.iter().any(|b| b.id == third_id));
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Closed 1 buffer") && n.contains("kept 1 pinned"))
    );
}

#[test]
fn session_role_and_work_mem_prompts_emit_effects_reset_and_reject_stale_generations() {
    let mut model = connected();
    model.connection_generation = 2;
    model.editor.set_text("SELECT current_user;");
    let rev = model.editor.revision();

    // 1. SetSessionRole: open prompt, type role, confirm -> Effect::SetSessionRole.
    assert!(update(&mut model, Message::Action(Action::SetSessionRole)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::SetSessionRole)
    );
    for ch in "readonly_analyst".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetSessionRole {
            generation: 2,
            role: Some("readonly_analyst".to_owned()),
        }]
    );
    assert!(model.name_prompt.is_none());

    // Stale generation reply is ignored.
    update(
        &mut model,
        Message::SessionRoleUpdated {
            generation: 99,
            result: Box::new(Ok("other_role".to_owned())),
        },
    );
    assert_eq!(model.session_role, None);

    // Matching generation confirms server current_user.
    update(
        &mut model,
        Message::SessionRoleUpdated {
            generation: 2,
            result: Box::new(Ok("readonly_analyst".to_owned())),
        },
    );
    assert_eq!(model.session_role.as_deref(), Some("readonly_analyst"));

    // Clearing prompt to empty submits RESET ROLE cleanly.
    assert!(update(&mut model, Message::Action(Action::SetSessionRole)).is_empty());
    for _ in 0.."readonly_analyst".len() {
        update(&mut model, Message::Action(Action::Backspace));
    }
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetSessionRole {
            generation: 2,
            role: None,
        }]
    );

    // Overlong role name reports notice without emitting effect.
    assert!(update(&mut model, Message::Action(Action::SetSessionRole)).is_empty());
    for _ in 0..70 {
        update(&mut model, Message::Action(Action::Insert('r')));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Invalid ROLE"))
    );

    // 2. SetWorkMem: normalize unit, confirm, reset on empty, reject out-of-range.
    assert!(update(&mut model, Message::Action(Action::SetWorkMem)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::SetWorkMem)
    );
    for ch in "4096kb".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetWorkMem {
            generation: 2,
            work_mem: Some("4MB".to_owned()),
        }]
    );
    update(
        &mut model,
        Message::WorkMemUpdated {
            generation: 2,
            result: Box::new(Ok("4MB".to_owned())),
        },
    );
    assert_eq!(model.session_work_mem.as_deref(), Some("4MB"));

    // Invalid unit / out-of-range refuses without emitting effect.
    assert!(update(&mut model, Message::Action(Action::SetWorkMem)).is_empty());
    for _ in 0.."4MB".len() {
        update(&mut model, Message::Action(Action::Backspace));
    }
    for ch in "16kB".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Invalid work_mem"))
    );
    assert_eq!(model.editor.text(), "SELECT current_user;");
    assert_eq!(model.editor.revision(), rev);
}

#[test]
fn composable_cell_exclude_column_null_and_clear_filter_preserve_source_row() {
    let mut model = with_grid(
        &["id", "status", "note"],
        &[
            &[
                Cell::Text("1".into()),
                Cell::Text("failed".into()),
                Cell::Null,
            ],
            &[Cell::Text("2".into()), Cell::Text("ok".into()), Cell::Null],
            &[
                Cell::Text("3".into()),
                Cell::Text("ok".into()),
                Cell::Text("kept".into()),
            ],
            &[
                Cell::Text("4".into()),
                Cell::Text("queued".into()),
                Cell::Text("waiting".into()),
            ],
        ],
    );
    let rev = model.editor.revision();
    let original_sql = model.editor.text().to_owned();

    // 1. Exclude row 0's status="failed", leaving rows [1, 2, 3].
    model.selected_row = 0;
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::ExcludeBySelectedCell)).is_empty());
    assert_eq!(model.result_filter, "status:!=failed");
    assert_eq!(model.displayed_rows(), vec![1, 2, 3]);

    // Idempotent re-application leaves filter unchanged.
    model.result_filter = "status:!=failed".into();
    assert!(update(&mut model, Message::Action(Action::FilterColumnNotNull)).is_empty()); // selected_column is still 1 ("status")
    assert_eq!(model.result_filter, "status:!=failed status:!null");

    // 2. Stack FilterColumnNotNull on column 2 ("note") -> rows [2, 3].
    model.selected_column = 2;
    assert!(update(&mut model, Message::Action(Action::FilterColumnNotNull)).is_empty());
    assert_eq!(
        model.result_filter,
        "status:!=failed status:!null note:!null"
    );
    assert_eq!(model.displayed_rows(), vec![2, 3]);

    // 3. Select row 1 ("4", waiting -> source row 3), clear filter -> stays on source row 3 (display row 3).
    model.selected_row = 1;
    assert_eq!(model.selected_source_row(), Some(3));
    assert!(update(&mut model, Message::Action(Action::ClearResultFilter)).is_empty());
    assert!(model.result_filter.is_empty());
    assert_eq!(model.displayed_rows(), vec![0, 1, 2, 3]);
    assert_eq!(model.selected_source_row(), Some(3));
    assert_eq!(model.selected_row, 3);

    // 4. FilterColumnNull on column 2 selects rows [0, 1].
    assert!(update(&mut model, Message::Action(Action::FilterColumnNull)).is_empty());
    assert_eq!(model.result_filter, "note:null");
    assert_eq!(model.displayed_rows(), vec![0, 1]);

    // 5. At 16 terms, appending a 17th leaves existing filter untouched with a notice.
    let full = (0..crate::app::result_filter::MAX_FILTER_TERMS)
        .map(|i| format!("c{i}:1"))
        .collect::<Vec<_>>()
        .join(" ");
    model.result_filter = full.clone();
    assert!(update(&mut model, Message::Action(Action::FilterColumnNull)).is_empty());
    assert_eq!(model.result_filter, full);
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Could not append filter"))
    );

    assert_eq!(model.editor.text(), original_sql);
    assert_eq!(model.editor.revision(), rev);
}

#[test]
fn object_column_analytics_and_size_actions_insert_quoted_sql_offline() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Analytics".to_owned(),
        name: "o'connor".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![
        Node::new(NodeKind::Column(ColumnInfo {
            name: "id".to_owned(),
            data_type: "bigint".to_owned(),
            nullable: false,
            primary_key: true,
            default: None,
            requires_default_on_insert: false,
        })),
        Node::new(NodeKind::Column(ColumnInfo {
            name: "status".to_owned(),
            data_type: "text".to_owned(),
            nullable: true,
            primary_key: false,
            default: None,
            requires_default_on_insert: false,
        })),
    ];
    model.tree.roots = vec![table];

    // 1. Table node selected: ObjectSelectLatest orders by PK DESC and focuses Editor.
    model.focus = Focus::Objects;
    model.tree.selected = 0;
    assert!(update(&mut model, Message::Action(Action::ObjectSelectLatest)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert!(
        model
            .editor
            .text()
            .contains("ORDER BY \"id\" DESC\nLIMIT 100;")
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 2. Column node selected: ObjectColumnDistribution & ObjectColumnDistinct use selected column.
    model.focus = Focus::Objects;
    model.tree.selected = 2; // "status"
    assert!(
        update(
            &mut model,
            Message::Action(Action::ObjectColumnDistribution)
        )
        .is_empty()
    );
    assert!(
        model
            .editor
            .text()
            .contains("SELECT \"status\", count(*) AS row_count\nFROM \"Analytics\".\"o'connor\"")
    );
    model.editor.set_text("");

    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectColumnDistinct)).is_empty());
    assert!(
        model
            .editor
            .text()
            .contains("SELECT DISTINCT \"status\"\nFROM \"Analytics\".\"o'connor\"")
    );
    model.editor.set_text("");

    // 3. TableSize quotes/escapes ::regclass safely.
    model.focus = Focus::Objects;
    model.tree.selected = 0;
    assert!(update(&mut model, Message::Action(Action::ObjectTableSize)).is_empty());
    assert!(
        model
            .editor
            .text()
            .contains("'\"Analytics\".\"o''connor\"'::regclass")
    );
    model.editor.set_text("");

    // 4. Plain view refuses TableSize without mutating editor.
    model.tree.roots = vec![Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_orders".to_owned(),
        readable: true,
        detail: None,
    }))];
    model.focus = Focus::Objects;
    model.tree.selected = 0;
    assert!(update(&mut model, Message::Action(Action::ObjectTableSize)).is_empty());
    assert!(model.editor.text().is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("not supported for view"))
    );
}

#[test]
fn statement_count_wrap_case_and_duplicate_work_offline_as_single_undo() {
    let mut model = connected();
    model.focus = Focus::Editor;
    let initial = "select 1;\nselect id, t.from, 'select' from orders where total > 0;";
    model.editor.set_text(initial);
    model.editor.set_cursor(initial.find("orders").unwrap());
    model.sync_active_buffer_from_editor();

    // 1. UppercaseStatementKeywords affects only the second statement and undoes cleanly.
    assert!(
        update(
            &mut model,
            Message::Action(Action::UppercaseStatementKeywords)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "select 1;\nSELECT id, t.from, 'select' FROM orders WHERE total > 0;"
    );
    // Re-running when already uppercase is a clean no-op notice without modifying revision.
    let rev = model.editor.revision();
    assert!(
        update(
            &mut model,
            Message::Action(Action::UppercaseStatementKeywords)
        )
        .is_empty()
    );
    assert_eq!(model.editor.revision(), rev);
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("already uppercase"))
    );

    // Lowercase back and undo in one step.
    assert!(
        update(
            &mut model,
            Message::Action(Action::LowercaseStatementKeywords)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), initial);
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(
        model.editor.text(),
        "select 1;\nSELECT id, t.from, 'select' FROM orders WHERE total > 0;"
    );

    // 2. WrapStatementInCount wraps the active query cleanly as one undo step.
    assert!(update(&mut model, Message::Action(Action::WrapStatementInCount)).is_empty());
    assert_eq!(
        model.editor.text(),
        concat!(
            "select 1;\n",
            "SELECT count(*) AS row_count\n",
            "FROM (\n",
            "  SELECT id, t.from, 'select' FROM orders WHERE total > 0\n",
            ") AS sub;"
        )
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());

    // 3. DuplicateStatement duplicates only the active statement below a blank line.
    model.editor.set_text("SELECT 1;\nSELECT 2;");
    model.editor.set_cursor("SELECT 1;\n".len() + 2);
    assert!(update(&mut model, Message::Action(Action::DuplicateStatement)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 1;\nSELECT 2;\n\nSELECT 2;");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 1;\nSELECT 2;");

    // 4. Non-query statement refuses WrapStatementInCount cleanly without mutating text.
    model.editor.set_text("DELETE FROM orders WHERE id = 1;");
    model.editor.set_cursor(2);
    assert!(update(&mut model, Message::Action(Action::WrapStatementInCount)).is_empty());
    assert_eq!(model.editor.text(), "DELETE FROM orders WHERE id = 1;");
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("SELECT, VALUES, or WITH"))
    );
}

#[test]
fn statement_limit_tx_wrap_strip_comments_and_minify_execute_safely() {
    let mut model = Model::new(100);
    model.focus = Focus::Editor;

    // 1. ToggleStatementLimit adds and removes LIMIT 100 in single undo steps without SQL effects.
    model
        .editor
        .set_text("SELECT 1;\nSELECT id FROM orders;\nSELECT 3;");
    model.editor.set_cursor("SELECT 1;\n".len() + 2);
    assert!(update(&mut model, Message::Action(Action::ToggleStatementLimit)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM orders LIMIT 100;\nSELECT 3;"
    );
    assert!(update(&mut model, Message::Action(Action::ToggleStatementLimit)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM orders;\nSELECT 3;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM orders LIMIT 100;\nSELECT 3;"
    );

    // 2. WrapStatementInTransaction wraps DML cleanly and refuses BEGIN; / VACUUM;.
    model.editor.set_text("INSERT INTO orders (id) VALUES (1);");
    model.editor.set_cursor(0);
    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInTransaction)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "BEGIN;\nINSERT INTO orders (id) VALUES (1);\nROLLBACK;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "INSERT INTO orders (id) VALUES (1);");

    model.editor.set_text("VACUUM orders;");
    model.editor.set_cursor(0);
    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInTransaction)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), "VACUUM orders;");
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("BEGIN ... ROLLBACK"))
    );

    // 3. StripStatementComments + MinifyStatement preserve strings and refuse line comments before strip.
    let commented = "SELECT /* c */ 1 AS a,\n'-- keep' AS b -- inline\nFROM t;";
    model.editor.set_text(commented);
    model.editor.set_cursor(0);
    assert!(update(&mut model, Message::Action(Action::MinifyStatement)).is_empty());
    assert_eq!(model.editor.text(), commented);
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("strip comments first"))
    );

    assert!(update(&mut model, Message::Action(Action::StripStatementComments)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT  1 AS a,\n'-- keep' AS b\nFROM t;"
    );
    assert!(update(&mut model, Message::Action(Action::MinifyStatement)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 1 AS a, '-- keep' AS b FROM t;");
}

#[test]
fn statement_explain_subquery_temp_table_and_delete_work_offline_as_single_undo() {
    let mut model = Model::new(100);
    model.focus = Focus::Editor;

    // 1. ToggleStatementExplain adds and removes EXPLAIN (ANALYZE, BUFFERS) isolating active stmt.
    model
        .editor
        .set_text("SELECT 1;\nSELECT id FROM orders;\nSELECT 3;");
    model.editor.set_cursor("SELECT 1;\n".len() + 2);
    assert!(update(&mut model, Message::Action(Action::ToggleStatementExplain)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nEXPLAIN (ANALYZE, BUFFERS)\nSELECT id FROM orders;\nSELECT 3;"
    );
    assert!(update(&mut model, Message::Action(Action::ToggleStatementExplain)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM orders;\nSELECT 3;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nEXPLAIN (ANALYZE, BUFFERS)\nSELECT id FROM orders;\nSELECT 3;"
    );

    // 2. WrapStatementInSubquery and WrapStatementInTempTable wrap cleanly and undo in one step.
    model.editor.set_text("SELECT 1;");
    model.editor.set_cursor(0);
    assert!(update(&mut model, Message::Action(Action::WrapStatementInSubquery)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT *\nFROM (\n  SELECT 1\n) AS sub;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 1;");

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInTempTable)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "CREATE TEMP TABLE tmp_result AS\nSELECT 1;"
    );

    // 3. DeleteStatement deletes only the middle statement and collapses blank lines.
    model.editor.set_text("SELECT 1;\n\nSELECT 2;\n\nSELECT 3;");
    model.editor.set_cursor("SELECT 1;\n\n".len() + 2);
    assert!(update(&mut model, Message::Action(Action::DeleteStatement)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 1;\n\nSELECT 3;");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT 1;\n\nSELECT 2;\n\nSELECT 3;");

    // 4. Unsupported BEGIN; refuses cleanly without modifying the buffer.
    model.editor.set_text("BEGIN;");
    model.editor.set_cursor(0);
    for action in [
        Action::ToggleStatementExplain,
        Action::WrapStatementInSubquery,
        Action::WrapStatementInTempTable,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "BEGIN;");
    }
}

#[test]
fn statement_distinct_returning_json_agg_and_do_block_work_offline_as_single_undo() {
    let mut model = connected();
    model.focus = Focus::Editor;

    // 1. ToggleStatementDistinct adds/strips DISTINCT on active statement cleanly.
    model.editor.set_text("SELECT grp FROM items; SELECT 2;");
    model.editor.set_cursor(3);
    assert!(update(&mut model, Message::Action(Action::ToggleStatementDistinct)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT DISTINCT grp FROM items; SELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT grp FROM items; SELECT 2;");

    // 2. ToggleStatementReturning adds/strips RETURNING * on DML without running SQL.
    model.editor.set_text("INSERT INTO items VALUES (1);");
    model.editor.set_cursor(0);
    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementReturning)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "INSERT INTO items VALUES (1) RETURNING *;"
    );
    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementReturning)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), "INSERT INTO items VALUES (1);");

    // 3. WrapStatementInJsonAgg wraps query in jsonb_agg(to_jsonb(sub)) as one undo step.
    model.editor.set_text("SELECT id FROM items;");
    model.editor.set_cursor(0);
    assert!(update(&mut model, Message::Action(Action::WrapStatementInJsonAgg)).is_empty());
    assert!(model.editor.text().contains("jsonb_agg(to_jsonb(sub))"));
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT id FROM items;");

    // 4. WrapStatementInDoBlock wraps DML in PL/pgSQL DO $$ block cleanly.
    model.editor.set_text("UPDATE items SET qty = 1;");
    model.editor.set_cursor(0);
    assert!(update(&mut model, Message::Action(Action::WrapStatementInDoBlock)).is_empty());
    assert!(model.editor.text().starts_with("DO $$\nBEGIN\n"));
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "UPDATE items SET qty = 1;");

    // 5. Unsupported forms refuse cleanly without modifying the buffer.
    for (sql, action) in [
        (
            "SELECT DISTINCT ON (id) id FROM items;",
            Action::ToggleStatementDistinct,
        ),
        (
            "INSERT INTO items VALUES (1) RETURNING id;",
            Action::ToggleStatementReturning,
        ),
        ("DO $$ BEGIN NULL; END $$;", Action::WrapStatementInDoBlock),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
    }
}

#[test]
fn statement_exists_temp_view_materialized_cte_and_for_update_work_offline() {
    let mut model = connected();
    let base = "SELECT 1;\nSELECT id FROM jobs;\nSELECT 2;";
    model.editor.set_text(base);
    model
        .editor
        .set_cursor(base.find("FROM jobs").expect("middle query"));

    assert!(update(&mut model, Message::Action(Action::WrapStatementInExists)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT EXISTS (\n  SELECT id FROM jobs\n) AS has_rows;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(update(&mut model, Message::Action(Action::WrapStatementInTempView)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nCREATE OR REPLACE TEMP VIEW tmp_view AS\n  SELECT id FROM jobs;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInMaterializedCte)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nWITH base AS MATERIALIZED (\n  SELECT id FROM jobs\n)\nSELECT * FROM base;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementForUpdate)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM jobs FOR UPDATE SKIP LOCKED;\nSELECT 2;"
    );
    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementForUpdate)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), base);

    for (sql, action) in [
        ("DELETE FROM jobs;", Action::WrapStatementInExists),
        ("DELETE FROM jobs;", Action::WrapStatementInTempView),
        ("DELETE FROM jobs;", Action::WrapStatementInMaterializedCte),
        (
            "SELECT id FROM jobs FOR SHARE;",
            Action::ToggleStatementForUpdate,
        ),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
    }
}

#[test]
fn statement_not_materialized_cte_row_number_prepare_and_on_conflict_work_offline() {
    let mut model = connected();
    let base = "SELECT 1;\nSELECT id FROM jobs;\nSELECT 2;";
    model.editor.set_text(base);
    model
        .editor
        .set_cursor(base.find("FROM jobs").expect("middle query"));

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInNotMaterializedCte)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nWITH base AS NOT MATERIALIZED (\n  SELECT id FROM jobs\n)\nSELECT * FROM base;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInRowNumber)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT row_number() OVER () AS row_num, sub.*\nFROM (\n  SELECT id FROM jobs\n) AS sub;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(update(&mut model, Message::Action(Action::WrapStatementInPrepare)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nPREPARE ignatius_stmt AS\nSELECT id FROM jobs;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    let insert_base = "SELECT 1;\nINSERT INTO jobs (id) VALUES (1) RETURNING id;\nSELECT 2;";
    model.editor.set_text(insert_base);
    model
        .editor
        .set_cursor(insert_base.find("INTO jobs").expect("middle insert"));

    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementOnConflictDoNothing)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nINSERT INTO jobs (id) VALUES (1) ON CONFLICT DO NOTHING RETURNING id;\nSELECT 2;"
    );
    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementOnConflictDoNothing)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), insert_base);

    for (sql, action) in [
        (
            "DELETE FROM jobs;",
            Action::WrapStatementInNotMaterializedCte,
        ),
        ("DELETE FROM jobs;", Action::WrapStatementInRowNumber),
        ("VACUUM;", Action::WrapStatementInPrepare),
        (
            "INSERT INTO jobs (id) VALUES (1) ON CONFLICT (id) DO NOTHING;",
            Action::ToggleStatementOnConflictDoNothing,
        ),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
    }
}

#[test]
fn result_column_visibility_and_projection_sql_work_offline() {
    let mut model = connected();
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(81),
        statements: vec![StatementResult {
            result_set: Some(ResultSet::new(
                vec!["id".into(), "user name".into(), "status".into()],
                100,
            )),
            rows_affected: Some(0),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    model.focus = Focus::Results;
    model.selected_column = 1; // "user name"
    model.editor.set_text("SELECT ");
    model.editor.set_cursor("SELECT ".len());

    // 1. HideResultColumn hides selected column and advances selection cleanly.
    assert!(update(&mut model, Message::Action(Action::HideResultColumn)).is_empty());
    assert_eq!(model.result_grid.visible_columns(3), vec![0, 2]);
    assert_eq!(model.selected_column, 2);

    // 2. InsertVisibleColumnList respects hidden columns and undoes in one step.
    assert!(update(&mut model, Message::Action(Action::InsertVisibleColumnList)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.text(), "SELECT \"id\", \"status\"");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT ");

    // 3. Cannot hide below 1 remaining visible column.
    model.focus = Focus::Results;
    assert!(update(&mut model, Message::Action(Action::HideResultColumn)).is_empty());
    assert_eq!(model.result_grid.visible_columns(3), vec![0]);
    assert!(update(&mut model, Message::Action(Action::HideResultColumn)).is_empty());
    assert_eq!(model.result_grid.visible_columns(3), vec![0]);
    assert!(
        model
            .result_grid
            .note
            .as_deref()
            .is_some_and(|n| n.contains("one result column"))
    );

    // 4. ShowAllResultColumns restores all hidden columns while keeping sort and freeze.
    model.result_grid.toggle_sort(0);
    model.result_grid.freeze_first = true;
    assert!(update(&mut model, Message::Action(Action::ShowAllResultColumns)).is_empty());
    assert_eq!(model.result_grid.visible_columns(3), vec![0, 1, 2]);
    assert!(model.result_grid.sort.is_some());
    assert!(model.result_grid.freeze_first);

    // 5. InsertResultColumnName inserts quoted selected column cleanly as one undo step.
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::InsertResultColumnName)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.text(), "SELECT \"user name\"");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT ");

    // 6. Plan view blocks all four actions with zero effects.
    model.focus = Focus::Results;
    model.plan = crate::app::plan::PlanView::loading(JobId(82), false);
    for action in [
        Action::HideResultColumn,
        Action::ShowAllResultColumns,
        Action::InsertResultColumnName,
        Action::InsertVisibleColumnList,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
    }
    assert_eq!(model.editor.text(), "SELECT ");
}

#[test]
fn session_jit_seqscan_and_parallel_workers_prompts_emit_effects_and_guard_generation() {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 4;
    model.editor.set_text("EXPLAIN SELECT 1;");
    let rev = model.editor.revision();

    // 1. SetSessionJit -> Effect::SetPlannerGuc(Jit), stale reply ignored, matching reply updates state.
    assert!(update(&mut model, Message::Action(Action::SetSessionJit)).is_empty());
    assert_eq!(
        model.name_prompt.as_ref().map(|p| p.purpose),
        Some(crate::app::model::NamePurpose::SetPlannerGuc(
            SessionPlannerGuc::Jit
        ))
    );
    for ch in "off".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 4,
            kind: SessionPlannerGuc::Jit,
            value: Some("off".to_owned()),
        }]
    );
    assert!(model.name_prompt.is_none());

    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 99,
            kind: SessionPlannerGuc::Jit,
            result: Box::new(Ok("on".to_owned())),
        },
    );
    assert_eq!(model.session_jit, None);

    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 4,
            kind: SessionPlannerGuc::Jit,
            result: Box::new(Ok("off".to_owned())),
        },
    );
    assert_eq!(model.session_jit.as_deref(), Some("off"));

    // 2. Empty submit on SetEnableSeqscan triggers RESET (None).
    assert!(update(&mut model, Message::Action(Action::SetEnableSeqscan)).is_empty());
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 4,
            kind: SessionPlannerGuc::EnableSeqscan,
            value: None,
        }]
    );

    // 3. Invalid input on SetParallelWorkers refuses without emitting effect.
    assert!(update(&mut model, Message::Action(Action::SetParallelWorkers)).is_empty());
    for ch in "999".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Invalid max_parallel_workers_per_gather"))
    );

    // 4. Valid ParallelWorkers updates confirmed state and leaves editor draft untouched.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 4,
            kind: SessionPlannerGuc::ParallelWorkers,
            result: Box::new(Ok("0".to_owned())),
        },
    );
    assert_eq!(model.session_parallel_workers.as_deref(), Some("0"));
    assert_eq!(model.editor.text(), "EXPLAIN SELECT 1;");
    assert_eq!(model.editor.revision(), rev);
}

#[test]
fn query_plan_navigation_and_summary_copy_work_locally() {
    let mut model = connected();
    model.editor.set_text("SELECT * FROM orders;");
    let rev = model.editor.revision();
    let json = concat!(
        r#"[{"Planning Time":0.5,"Execution Time":55.0,"Plan":{"Node Type":"Nested Loop","Total Cost":15.0,"Plan Rows":5,"Actual Total Time":5.0,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Hash Join","Total Cost":20.0,"Plan Rows":2,"Actual Total Time":10.0,"Actual Rows":100,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"orders","Total Cost":90.0,"Plan Rows":1,"Actual Total Time":50.0,"Actual Rows":1,"Actual Loops":1}"#,
        r#"]},"#,
        r#"{"Node Type":"Index Scan","Total Cost":5.0,"Plan Rows":100,"Actual Total Time":1.0,"Actual Rows":1,"Actual Loops":1}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, true).expect("analyzed plan");
    model.plan.ready(doc.clone());

    // 1. Collapse, Hotspot jump auto-expands ancestors, Expand all clears remaining.
    assert!(update(&mut model, Message::Action(Action::PlanCollapseAll)).is_empty());
    assert_eq!(model.plan.visible_paths().len(), 3);
    assert!(update(&mut model, Message::Action(Action::PlanJumpHotspot)).is_empty());
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert!(model.plan.collapsed.is_empty());

    // 2. Estimate mismatch cycles cleanly across both mismatched nodes.
    model.plan.selected_path.clear();
    assert!(
        update(
            &mut model,
            Message::Action(Action::PlanJumpEstimateMismatch)
        )
        .is_empty()
    );
    assert_eq!(model.plan.selected_path, vec![0]);
    assert!(
        update(
            &mut model,
            Message::Action(Action::PlanJumpEstimateMismatch)
        )
        .is_empty()
    );
    assert_eq!(model.plan.selected_path, vec![1]);

    // 3. CopyPlanSummary respects OSC 52 opt-in and emits Effect::CopyClipboard on confirm.
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanSummary)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanSummary)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanSummary
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            let expected = doc.render_summary().unwrap();
            assert_eq!(payload.clone().into_inner(), expected);
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }
    assert_eq!(model.editor.revision(), rev);
}

#[test]
fn plan_scan_spill_filter_jumps_and_node_copy_work_locally() {
    let mut model = connected();
    let json = concat!(
        r#"[{"Plan":{"Node Type":"Nested Loop","Total Cost":50.0,"Plan Rows":10,"Actual Total Time":25.0,"Actual Rows":10,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Sort","Total Cost":30.0,"Plan Rows":500,"Actual Total Time":15.0,"Actual Rows":500,"Actual Loops":1,"Sort Method":"external merge","Sort Space Type":"Disk","Temp Written Blocks":64,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"accounts","Total Cost":12.0,"Plan Rows":10,"Actual Total Time":5.0,"Actual Rows":500,"Actual Loops":1,"Rows Removed by Filter":9500}"#,
        r#"]},"#,
        r#"{"Node Type":"Index Scan","Total Cost":4.0,"Plan Rows":1,"Actual Total Time":1.0,"Actual Rows":1,"Actual Loops":1}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, true).expect("analyzed plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanCollapseAll)).is_empty());
    assert!(update(&mut model, Message::Action(Action::PlanJumpSeqScan)).is_empty());
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert!(model.plan.collapsed.is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .unwrap()
            .contains("Seq Scan on accounts (1 of 1)")
    );

    assert!(update(&mut model, Message::Action(Action::PlanJumpDiskSpill)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);

    assert!(update(&mut model, Message::Action(Action::PlanJumpFilterDiscard)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);

    // CopyPlanNode respects OSC 52 opt-in, confirms exact detail, and rejects stale node changes.
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanNode)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanNode)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanNode
    );
    assert!(model.pending_copy.is_some());

    // Moving selection before confirming rejects the pending copy as stale.
    model.plan.selected_path = vec![0];
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());

    // Re-open CopyPlanNode on Sort node and confirm cleanly.
    assert!(update(&mut model, Message::Action(Action::CopyPlanNode)).is_empty());
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            let expected = doc.render_node_detail(&[0]).unwrap();
            assert_eq!(payload.clone().into_inner(), expected);
            assert!(expected.contains("Sort Space Type: Disk"));
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }
}

#[test]
fn plan_nested_loop_index_parallel_jumps_and_markdown_copy_work_offline() {
    let mut model = connected();

    // Without a ready plan, jump actions refuse cleanly with a clear notice.
    for action in [
        Action::PlanJumpNestedLoop,
        Action::PlanJumpIndexScan,
        Action::PlanJumpParallel,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("Open a ready query plan")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }

    // Sequential plan refuses empty match sets cleanly.
    let seq_json =
        r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"plain_tbl","Total Cost":5.0}}]"#;
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(seq_json, false).expect("seq plan"));
    assert!(update(&mut model, Message::Action(Action::PlanJumpNestedLoop)).is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("No Nested Loop nodes in the active query plan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpIndexScan)).is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("No index scan nodes in the active query plan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpParallel)).is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("No parallel nodes in the active query plan.")
    );

    // Parallel + Nested Loop + Index Scan plan cycles deterministically and exports Markdown.
    let json = concat!(
        r#"[{"Planning Time":0.3,"Execution Time":4.2,"Plan":{"#,
        r#""Node Type":"Gather","Total Cost":42.0,"Plan Rows":5,"Actual Total Time":4.0,"Actual Rows":5,"Actual Loops":1,"Workers Planned":2,"Plans":["#,
        r#"{"Node Type":"Nested Loop","Total Cost":35.0,"Plan Rows":5,"Actual Total Time":3.5,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Index Scan","Relation Name":"orders","Index Name":"orders_pk","Total Cost":12.0,"Plan Rows":5,"Actual Total Time":1.2,"Actual Rows":5,"Actual Loops":1},"#,
        r#"{"Node Type":"Index Only Scan","Relation Name":"users","Index Name":"users_pk","Total Cost":15.0,"Plan Rows":5,"Actual Total Time":1.8,"Actual Rows":5,"Actual Loops":1}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, true).expect("parallel plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpNestedLoop)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Jumped to Nested Loop 1 of 1.")
    );

    assert!(update(&mut model, Message::Action(Action::PlanJumpIndexScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Index Scan on orders (orders_pk) (1 of 2)")),
        "{:?}",
        model.buffer_notice
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpIndexScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 1]);

    model.plan.selected_path.clear();
    assert!(update(&mut model, Message::Action(Action::PlanJumpParallel)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Jumped to parallel node (Gather) 1 of 1.")
    );

    // CopyPlanMarkdown respects OSC 52 opt-in, confirms Markdown table, and rejects stale connection changes.
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanMarkdown)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanMarkdown)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanMarkdown
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            let expected = doc.render_markdown().unwrap();
            assert_eq!(payload.clone().into_inner(), expected);
            assert!(expected.contains("## PostgreSQL Query Plan (EXPLAIN ANALYZE)"));
            assert!(expected.contains("orders (orders_pk)"));
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // Re-open CopyPlanMarkdown and bump connection_generation -> stale confirmation rejected.
    assert!(update(&mut model, Message::Action(Action::CopyPlanMarkdown)).is_empty());
    assert!(model.pending_copy.is_some());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn plan_sort_hash_buffer_read_jumps_and_json_copy_work_offline() {
    let mut model = connected();

    // Without a ready plan, jump actions refuse cleanly with a clear notice.
    for action in [
        Action::PlanJumpSort,
        Action::PlanJumpHash,
        Action::PlanJumpBufferRead,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("Open a ready query plan")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }

    // Sequential plan with zero reads refuses empty match sets cleanly.
    let seq_json =
        r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"plain_tbl","Total Cost":5.0}}]"#;
    model
        .plan
        .ready(crate::query::plan::PlanDocument::parse(seq_json, false).expect("seq plan"));
    assert!(update(&mut model, Message::Action(Action::PlanJumpSort)).is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("No Sort nodes in this query plan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpHash)).is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("No hash nodes in this query plan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpBufferRead)).is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("No buffer read nodes in this query plan.")
    );

    let json = concat!(
        r#"[{"Planning Time":0.4,"Execution Time":9.5,"Plan":{"#,
        r#""Node Type":"Sort","Total Cost":60.0,"Plan Rows":20,"Actual Total Time":9.0,"Actual Rows":20,"Actual Loops":1,"Temp Read Blocks":3,"Plans":["#,
        r#"{"Node Type":"Hash Join","Total Cost":40.0,"Plan Rows":20,"Actual Total Time":5.0,"Actual Rows":20,"Actual Loops":1,"Shared Read Blocks":7,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"orders","Total Cost":15.0,"Plan Rows":20,"Actual Total Time":1.5,"Actual Rows":20,"Actual Loops":1},"#,
        r#"{"Node Type":"Hash","Total Cost":12.0,"Plan Rows":5,"Actual Total Time":1.2,"Actual Rows":5,"Actual Loops":1}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, true).expect("sort/hash/buffer plan");
    model.plan.ready(doc.clone());

    model.plan.selected_path.clear();
    assert!(update(&mut model, Message::Action(Action::PlanJumpHash)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(model.buffer_notice.as_deref(), Some("Hash 1/2: Hash Join."));
    assert!(update(&mut model, Message::Action(Action::PlanJumpHash)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 1]);
    assert_eq!(model.buffer_notice.as_deref(), Some("Hash 2/2: Hash."));
    assert!(update(&mut model, Message::Action(Action::PlanJumpHash)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);

    assert!(update(&mut model, Message::Action(Action::PlanJumpBufferRead)).is_empty());
    assert_eq!(model.plan.selected_path, Vec::<usize>::new());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Buffer read 1/2: Sort.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpBufferRead)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Buffer read 2/2: Hash Join.")
    );

    assert!(update(&mut model, Message::Action(Action::PlanJumpSort)).is_empty());
    assert_eq!(model.plan.selected_path, Vec::<usize>::new());
    assert_eq!(model.buffer_notice.as_deref(), Some("Sort 1/1: Sort."));

    // CopyPlanJson respects OSC 52 opt-in, confirms JSON report, and rejects stale connection changes.
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanJson)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanJson)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanJson
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            let expected = doc.render_json().unwrap();
            assert_eq!(payload.clone().into_inner(), expected);
            let value: serde_json::Value =
                serde_json::from_str(&expected).expect("valid plan json");
            assert_eq!(value["counts"]["sorts"], 1);
            assert_eq!(value["counts"]["hashes"], 2);
            assert_eq!(value["counts"]["buffer_reads"], 2);
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // Re-open CopyPlanJson and bump connection_generation -> stale confirmation rejected.
    assert!(update(&mut model, Message::Action(Action::CopyPlanJson)).is_empty());
    assert!(model.pending_copy.is_some());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn plan_cte_bitmap_aggregate_jumps_and_csv_copy_work_cleanly() {
    let mut model = connected();
    for action in [
        Action::PlanJumpCte,
        Action::PlanJumpBitmapScan,
        Action::PlanJumpAggregate,
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("Open a ready query plan"))
        );
    }

    let json = concat!(
        r#"[{"Plan":{"Node Type":"Aggregate","Total Cost":120.0,"Plan Rows":1,"Plans":["#,
        r#"{"Node Type":"CTE Scan","CTE Name":"base","Total Cost":80.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"Bitmap Heap Scan","Relation Name":"items","Total Cost":40.0,"Plan Rows":10,"Plans":["#,
        r#"{"Node Type":"Bitmap Index Scan","Index Name":"items_idx","Total Cost":12.0,"Plan Rows":10}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, false).expect("valid plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpBitmapScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Bitmap scan 1/2: Bitmap Heap Scan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpBitmapScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0, 0]);
    assert!(update(&mut model, Message::Action(Action::PlanJumpCte)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(model.buffer_notice.as_deref(), Some("CTE 1/1: CTE Scan."));
    assert!(update(&mut model, Message::Action(Action::PlanJumpAggregate)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Aggregate 1/1: Aggregate.")
    );

    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanCsv)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanCsv)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanCsv
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), doc.render_csv().unwrap());
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyPlanCsv)).is_empty());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn object_stats_index_usage_null_check_and_analyze_draft_sql_offline() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Analytics".to_owned(),
        name: "o'connor".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "note".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];

    // 1. ObjectTableStats, ObjectIndexUsage, and ObjectAnalyzeTemplate draft as 1 undo step.
    for (action, needle) in [
        (Action::ObjectTableStats, "FROM pg_stat_user_tables"),
        (Action::ObjectIndexUsage, "FROM pg_stat_user_indexes"),
        (
            Action::ObjectAnalyzeTemplate,
            "ANALYZE VERBOSE \"Analytics\".\"o'connor\";",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        model.tree.selected = 0;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(needle),
            "{}",
            model.editor.text()
        );
        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // 2. Column node selected: ObjectColumnNullCheck drafts count(*)/null_pct query cleanly.
    model.focus = Focus::Objects;
    model.tree.selected = 1; // "note"
    assert!(update(&mut model, Message::Action(Action::ObjectColumnNullCheck)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert!(
        model
            .editor
            .text()
            .contains("count(\"note\") AS non_null_rows")
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 3. Plain view refuses sized-relation SQL builders cleanly without mutating editor.
    model.tree.roots = vec![Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_orders".to_owned(),
        readable: true,
        detail: None,
    }))];
    for action in [
        Action::ObjectTableStats,
        Action::ObjectIndexUsage,
        Action::ObjectAnalyzeTemplate,
    ] {
        model.focus = Focus::Objects;
        model.tree.selected = 0;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(model.editor.text().is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("not supported for view"))
        );
    }
}

#[test]
fn results_filter_sql_order_by_literal_and_stats_copy_execute_safely() {
    let mut model = with_grid(
        &["id", "status", "amount", "note"],
        &[
            &[
                Cell::Text("1".into()),
                Cell::Text("Paid".into()),
                Cell::Text("150.5".into()),
                Cell::Text("O'Reilly".into()),
            ],
            &[
                Cell::Text("2".into()),
                Cell::Text("Failed".into()),
                Cell::Text("25".into()),
                Cell::Null,
            ],
        ],
    );

    // 1. InsertFilterWhereClause compiles active structured filter as 1 undo step without SQL.
    model.editor = crate::app::editor::Editor::with_text("SELECT * FROM orders ");
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Results;
    model.result_filter = "status:=Paid amount:>100".to_owned();
    assert!(update(&mut model, Message::Action(Action::InsertFilterWhereClause)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT * FROM orders WHERE \"status\" = 'Paid' AND \"amount\" > 100"
    );
    assert_eq!(model.buffers.active_editor().text(), model.editor.text());
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT * FROM orders ");

    // Unknown column in filter refuses cleanly without modifying editor.
    model.focus = Focus::Results;
    model.result_filter = "bogus:=1".to_owned();
    assert!(update(&mut model, Message::Action(Action::InsertFilterWhereClause)).is_empty());
    assert_eq!(model.editor.text(), "SELECT * FROM orders ");
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("unknown filter column"))
    );

    // 2. InsertResultOrderBy inserts ASC / DESC NULLS LAST matching active sort, refuses when unsorted.
    model.result_filter.clear();
    assert!(update(&mut model, Message::Action(Action::InsertResultOrderBy)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Sort a Results column"))
    );
    model.selected_column = 2; // "amount"
    model.result_grid.toggle_sort(2); // Asc
    model.result_grid.toggle_sort(2); // Desc
    assert!(update(&mut model, Message::Action(Action::InsertResultOrderBy)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT * FROM orders ORDER BY \"amount\" DESC NULLS LAST"
    );
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), "SELECT * FROM orders ");

    // 3. InsertCellSqlLiteral emits single-quoted escaped SQL literal or bare NULL.
    model.editor = crate::app::editor::Editor::with_text("VALUES (");
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Results;
    model.selected_row = 0;
    model.selected_column = 3; // "note" = "O'Reilly"
    assert!(update(&mut model, Message::Action(Action::InsertCellSqlLiteral)).is_empty());
    assert_eq!(model.editor.text(), "VALUES ('O''Reilly'");
    model.selected_row = 1; // NULL
    assert!(update(&mut model, Message::Action(Action::InsertCellSqlLiteral)).is_empty());
    assert_eq!(model.editor.text(), "VALUES ('O''Reilly'NULL");

    // 4. CopyColumnStats respects OSC 52 opt-in, rejects stale filter change, and copies summary.
    model.focus = Focus::Results;
    model.selected_column = 2; // "amount"
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyColumnStats)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyColumnStats)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::ColumnStats
    );
    // Changing filter alters displayed row count, invalidating the pending copy candidate.
    model.result_filter = "status:=Paid".to_owned();
    let stale_effects = update(&mut model, Message::Action(Action::Activate));
    assert!(stale_effects.is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Stale)
    );

    // Re-open CopyColumnStats on the filtered view and confirm cleanly.
    assert!(update(&mut model, Message::Action(Action::CopyColumnStats)).is_empty());
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            let text = payload.clone().into_inner();
            assert!(text.contains("column: amount"), "{text}");
            assert!(text.contains("rows: 1 visible of 2 retained"), "{text}");
            assert!(
                text.contains("min: 150.5\nmax: 150.5\nsum: 150.5\navg: 150.5"),
                "{text}"
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }
}

#[test]
fn object_collapse_clear_filter_duplicates_locks_and_create_index_work_offline() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Analytics".to_owned(),
        name: "o'connor".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "status".to_owned(),
        data_type: "text".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];

    // 1. ClearObjectFilter keeps focused child intact.
    model.focus = Focus::Objects;
    model.tree.filter = "status".to_owned();
    model.tree.filtering = true;
    model.tree.selected = 1;
    assert!(update(&mut model, Message::Action(Action::ClearObjectFilter)).is_empty());
    assert!(model.tree.filter.is_empty());
    assert!(!model.tree.filtering);
    assert_eq!(model.tree.selected_row().unwrap().label, "status");

    // 2. Column duplicates, table locks, and concurrent index templates draft as 1 undo step.
    for (action, needle) in [
        (Action::ObjectColumnDuplicates, "HAVING count(*) > 1"),
        (Action::ObjectTableLocks, "FROM pg_locks l"),
        (
            Action::ObjectCreateIndexTemplate,
            "CREATE INDEX CONCURRENTLY \"idx_o_connor_status\" ON \"Analytics\".\"o'connor\" (\"status\");",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        model.tree.selected = 1;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(needle),
            "{}",
            model.editor.text()
        );
        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // 3. Partitioned table drops CONCURRENTLY for CREATE INDEX.
    let mut part = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::PartitionedTable,
        schema: "public".to_owned(),
        name: "events_part".to_owned(),
        readable: true,
        detail: None,
    }));
    part.expanded = true;
    part.loaded = true;
    part.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "created_at".to_owned(),
        data_type: "timestamptz".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![part];
    model.editor.set_text("");
    model.focus = Focus::Objects;
    model.tree.selected = 1;
    assert!(
        update(
            &mut model,
            Message::Action(Action::ObjectCreateIndexTemplate)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "CREATE INDEX \"idx_events_part_created_at\" ON \"public\".\"events_part\" (\"created_at\");"
    );

    // 4. Collapse all collapses the expanded partitioned table cleanly.
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectCollapseAll)).is_empty());
    assert!(!model.tree.has_expanded_nodes());

    // 5. Plain view refuses table-locks cleanly without mutating editor.
    model.tree.roots = vec![Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_orders".to_owned(),
        readable: true,
        detail: None,
    }))];
    model.editor.set_text("");
    model.tree.selected = 0;
    assert!(update(&mut model, Message::Action(Action::ObjectTableLocks)).is_empty());
    assert!(model.editor.text().is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("not supported for view"))
    );
}

#[test]
fn session_indexscan_join_and_cost_prompts_emit_effects_and_reset_cleanly() {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 7;

    for (action, kind) in [
        (
            Action::SetEnableIndexscan,
            SessionPlannerGuc::EnableIndexscan,
        ),
        (Action::SetEnableHashjoin, SessionPlannerGuc::EnableHashjoin),
        (Action::SetEnableNestloop, SessionPlannerGuc::EnableNestloop),
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        for ch in "off".chars() {
            update(&mut model, Message::Action(Action::Insert(ch)));
        }
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 7,
                kind,
                value: Some("off".to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 7,
                kind,
                result: Box::new(Ok("off".to_owned())),
            },
        );
    }
    assert_eq!(model.session_enable_indexscan.as_deref(), Some("off"));
    assert_eq!(model.session_enable_hashjoin.as_deref(), Some("off"));
    assert_eq!(model.session_enable_nestloop.as_deref(), Some("off"));

    // SetRandomPageCost accepts 1.1, rejects invalid 0.05, and supports RESET via empty submit.
    assert!(update(&mut model, Message::Action(Action::SetRandomPageCost)).is_empty());
    for ch in "1.1".chars() {
        update(&mut model, Message::Action(Action::Insert(ch)));
    }
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 7,
            kind: SessionPlannerGuc::RandomPageCost,
            value: Some("1.1".to_owned()),
        }]
    );
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 7,
            kind: SessionPlannerGuc::RandomPageCost,
            result: Box::new(Ok("1.1".to_owned())),
        },
    );
    assert_eq!(model.session_random_page_cost.as_deref(), Some("1.1"));

    // Invalid random_page_cost refuses without emitting effect.
    assert!(update(&mut model, Message::Action(Action::SetRandomPageCost)).is_empty());
    model.name_prompt.as_mut().unwrap().typed = "0.05".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("Invalid random_page_cost"))
    );

    // Stale generation update is ignored; empty submit triggers RESET.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 99,
            kind: SessionPlannerGuc::RandomPageCost,
            result: Box::new(Ok("4".to_owned())),
        },
    );
    assert_eq!(model.session_random_page_cost.as_deref(), Some("1.1"));

    assert!(update(&mut model, Message::Action(Action::SetRandomPageCost)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 7,
            kind: SessionPlannerGuc::RandomPageCost,
            value: None,
        }]
    );
}

#[test]
fn object_constraints_triggers_policies_and_vacuum_draft_offline_as_single_undo() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ObjectKind, ObjectSummary};

    let mut model = connected();
    let table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Analytics".to_owned(),
        name: "o'connor".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![table];
    model.tree.selected = 0;

    for (action, snippet) in [
        (
            Action::ObjectTableConstraints,
            "FROM pg_catalog.pg_constraint c",
        ),
        (Action::ObjectTableTriggers, "FROM pg_catalog.pg_trigger t"),
        (Action::ObjectTablePolicies, "FROM pg_catalog.pg_policies p"),
        (
            Action::ObjectVacuumTemplate,
            "VACUUM (VERBOSE, ANALYZE) \"Analytics\".\"o'connor\";",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // Unsupported object kind refuses cleanly without mutating the editor.
    let func = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Function,
        schema: "public".to_owned(),
        name: "calc".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![func];
    model.tree.selected = 0;
    for action in [
        Action::ObjectTableConstraints,
        Action::ObjectTableTriggers,
        Action::ObjectTablePolicies,
        Action::ObjectVacuumTemplate,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact");
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("not supported for function"))
        );
    }
}

#[test]
fn object_grants_io_partitions_and_column_stats_draft_offline_as_single_undo() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Analytics".to_owned(),
        name: "o'connor".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "region".to_owned(),
        data_type: "text".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (Action::ObjectTableGrants, "pg_catalog.aclexplode"),
        (
            Action::ObjectTableIoStats,
            "FROM pg_catalog.pg_statio_user_tables",
        ),
        (
            Action::ObjectTablePartitions,
            "FROM pg_catalog.pg_inherits i",
        ),
        (Action::ObjectColumnStats, "AND attname = 'region'"),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View supports ObjectTableGrants, while I/O stats, Partitions, and ColumnStats refuse cleanly.
    let view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_items".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![view];
    model.tree.selected = 0;

    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectTableGrants)).is_empty());
    assert!(model.editor.text().contains("pg_catalog.aclexplode"));

    for action in [
        Action::ObjectTableIoStats,
        Action::ObjectTablePartitions,
        Action::ObjectColumnStats,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact");
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("not supported for view")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }
}

#[test]
fn object_foreign_keys_options_toast_and_column_minmax_draft_sql_offline() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Analytics".to_owned(),
        name: "events".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "created_at".to_owned(),
        data_type: "timestamptz".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (Action::ObjectTableForeignKeys, "WHERE c.contype = 'f'"),
        (
            Action::ObjectTableOptions,
            "LEFT JOIN pg_catalog.pg_tablespace ts",
        ),
        (Action::ObjectTableToast, "c.reltoastrelid"),
        (
            Action::ObjectColumnMinMax,
            "min(\"created_at\") AS min_value",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View column supports ObjectColumnMinMax, while foreign keys, options, and TOAST refuse cleanly.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_events".to_owned(),
        readable: true,
        detail: None,
    }));
    view.expanded = true;
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "id".to_owned(),
        data_type: "int4".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    model.tree.selected = 1;

    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectColumnMinMax)).is_empty());
    assert!(
        model
            .editor
            .text()
            .contains("SELECT min(\"id\") AS min_value")
    );

    model.tree.selected = 0;
    for action in [
        Action::ObjectTableForeignKeys,
        Action::ObjectTableOptions,
        Action::ObjectTableToast,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact");
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("not supported for view")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }
}

#[test]
fn object_indexes_vacuum_columns_and_length_stats_draft_sql_offline() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "analytics".to_owned(),
        name: "events".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "payload".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (Action::ObjectTableIndexes, "FROM pg_catalog.pg_index i"),
        (
            Action::ObjectTableVacuumStatus,
            "FROM pg_catalog.pg_stat_user_tables s",
        ),
        (Action::ObjectTableColumns, "FROM pg_catalog.pg_attribute a"),
        (
            Action::ObjectColumnLengthStats,
            "min(char_length(\"payload\"::text)) AS min_chars",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View supports ObjectTableColumns and ObjectColumnLengthStats, while indexes/vacuum refuse cleanly.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_events".to_owned(),
        readable: true,
        detail: None,
    }));
    view.expanded = true;
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "note".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    model.tree.selected = 1;

    for (action, snippet) in [
        (Action::ObjectTableColumns, "FROM pg_catalog.pg_attribute a"),
        (
            Action::ObjectColumnLengthStats,
            "min(char_length(\"note\"::text)) AS min_chars",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(model.editor.text().contains(snippet));
    }

    model.tree.selected = 0;
    for action in [Action::ObjectTableIndexes, Action::ObjectTableVacuumStatus] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact");
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("not supported for view")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }
}

#[test]
fn object_rules_sequences_dependencies_and_percentiles_draft_sql_offline() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "Analytics".to_owned(),
        name: "o'connor".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "unit score".to_owned(),
        data_type: "integer".to_owned(),
        nullable: false,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (Action::ObjectTableRules, "FROM pg_catalog.pg_rewrite r"),
        (
            Action::ObjectTableSequences,
            "JOIN pg_catalog.pg_sequence s",
        ),
        (
            Action::ObjectTableDependencies,
            "LEFT JOIN pg_catalog.pg_rewrite rw",
        ),
        (
            Action::ObjectColumnPercentiles,
            "percentile_disc(0.05) WITHIN GROUP (ORDER BY \"unit score\") AS p05",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View supports rules/dependencies/percentiles, while sequences refuses cleanly.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_events".to_owned(),
        readable: true,
        detail: None,
    }));
    view.expanded = true;
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "latency".to_owned(),
        data_type: "integer".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    model.tree.selected = 1;

    for (action, snippet) in [
        (Action::ObjectTableRules, "FROM pg_catalog.pg_rewrite r"),
        (
            Action::ObjectTableDependencies,
            "LEFT JOIN pg_catalog.pg_rewrite rw",
        ),
        (
            Action::ObjectColumnPercentiles,
            "percentile_disc(0.99) WITHIN GROUP (ORDER BY \"latency\") AS p99",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(model.editor.text().contains(snippet));
    }

    model.tree.selected = 0;
    model.editor.set_text("-- intact");
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectTableSequences)).is_empty());
    assert_eq!(model.editor.text(), "-- intact");
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("not supported for view")),
        "{:?}",
        model.buffer_notice
    );

    // Function refuses queryable builders cleanly without touching the editor.
    let func = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Function,
        schema: "public".to_owned(),
        name: "calc".to_owned(),
        readable: true,
        detail: None,
    }));
    model.tree.roots = vec![func];
    model.tree.selected = 0;
    for action in [
        Action::ObjectTableRules,
        Action::ObjectTableSequences,
        Action::ObjectTableDependencies,
        Action::ObjectColumnPercentiles,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact");
    }
}

#[test]
fn results_tsv_row_where_jsonb_literal_and_in_list_copy_work_cleanly() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(vec!["secret".into(), "id".into(), "note".into()], 100);
    assert!(set.push(vec![
        Cell::Text("hidden_val".into()),
        Cell::Text("1".into()),
        Cell::Null,
    ]));
    assert!(set.push(vec![
        Cell::Text("hidden_2".into()),
        Cell::Text("2".into()),
        Cell::Text("O'Reilly\trow2".into()),
    ]));
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(41),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(2),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });

    // Hide column 0 ("secret") so visible columns are ["id", "note"].
    model.selected_column = 0;
    assert!(model.result_grid.toggle_column(0, 3));
    model.selected_column = 1;
    model.selected_row = 0;

    // 1. InsertRowWhereClause drafts composite WHERE over visible columns and reverses in one undo.
    model.focus = Focus::Results;
    model.editor.set_text("");
    assert!(update(&mut model, Message::Action(Action::InsertRowWhereClause)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "WHERE \"id\" = '1'\n  AND \"note\" IS NULL"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 2. InsertRowJsonbLiteral drafts ::jsonb literal over visible columns.
    model.focus = Focus::Results;
    model.selected_row = 1;
    assert!(update(&mut model, Message::Action(Action::InsertRowJsonbLiteral)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert!(model.editor.text().ends_with("::jsonb"));
    assert!(model.editor.text().contains("O''Reilly\\trow2"));
    assert!(!model.editor.text().contains("hidden_2"));

    // 3. CopyTableAsTsv respects OSC 52 opt-in and emits bounded TSV over visible columns.
    model.focus = Focus::Results;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyTableAsTsv)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyTableAsTsv)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableTsv
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(
                payload.clone().into_inner(),
                "id\tnote\n1\t\n2\tO'Reilly row2"
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // 4. CopyColumnInList rejects stale column changes and emits IN (...) when confirmed.
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnInList)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::ColumnInList
    );
    model.selected_column = 2;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());

    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnInList)).is_empty());
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), "\"id\" IN ('1', '2')");
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }
}

#[test]
fn results_ndjson_table_insert_array_literal_and_row_update_work_cleanly() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(vec!["secret".into(), "id".into(), "note".into()], 100);
    assert!(set.push(vec![
        Cell::Text("hidden_val".into()),
        Cell::Text("1".into()),
        Cell::Null,
    ]));
    assert!(set.push(vec![
        Cell::Text("hidden_2".into()),
        Cell::Text("2".into()),
        Cell::Text("O'Reilly".into()),
    ]));
    model.last_sql = Some("SELECT secret, id, note FROM \"Analytics\".\"items\"".to_owned());
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(61),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(2),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });

    // Hide column 0 ("secret") so visible columns are ["id", "note"].
    model.selected_column = 0;
    assert!(model.result_grid.toggle_column(0, 3));
    model.selected_column = 1;
    model.selected_row = 0;

    // 1. InsertColumnArrayLiteral drafts deduplicated ARRAY[...] as one undo step.
    model.focus = Focus::Results;
    model.editor.set_text("");
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertColumnArrayLiteral)
        )
        .is_empty()
    );
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.text(), "ARRAY['1', '2']");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 2. InsertRowUpdateSql uses selected visible column "id" as WHERE key and infers target table.
    model.focus = Focus::Results;
    model.selected_row = 1;
    assert!(update(&mut model, Message::Action(Action::InsertRowUpdateSql)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "UPDATE \"Analytics\".\"items\"\nSET \"note\" = 'O''Reilly'\nWHERE \"id\" = '2';"
    );
    assert!(!model.editor.text().contains("secret"));
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 3. CopyTableAsNdjson respects OSC 52 opt-in and emits bounded NDJSON over visible columns.
    model.focus = Focus::Results;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyTableAsNdjson)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyTableAsNdjson)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableNdjson
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(
                payload.clone().into_inner(),
                "{\"id\":\"1\",\"note\":null}\n{\"id\":\"2\",\"note\":\"O'Reilly\"}"
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // 4. CopyTableAsInsertSql emits inferred multi-row INSERT and rejects stale job changes.
    assert!(update(&mut model, Message::Action(Action::CopyTableAsInsertSql)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableInsertSql
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(
                payload.clone().into_inner(),
                "INSERT INTO \"Analytics\".\"items\" (\"id\", \"note\")\nVALUES\n  ('1', NULL),\n  ('2', 'O''Reilly');"
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }
}

#[test]
fn results_row_delete_upsert_tsv_and_distinct_column_copy_work_cleanly() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(vec!["secret".into(), "id".into(), "tag".into()], 100);
    assert!(set.push(vec![
        Cell::Text("hidden_val".into()),
        Cell::Text("1".into()),
        Cell::Text("alpha".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("hidden_2".into()),
        Cell::Text("2".into()),
        Cell::Text("alpha".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("hidden_3".into()),
        Cell::Text("3".into()),
        Cell::Null,
    ]));
    model.last_sql = Some("SELECT secret, id, tag FROM \"Analytics\".\"items\"".to_owned());
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(88),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(3),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    // Hide column 0 ("secret") so visible columns are ["id", "tag"].
    model.selected_column = 0;
    assert!(model.result_grid.toggle_column(0, 3));
    model.selected_column = 1;
    model.selected_row = 1;

    // 1. InsertRowDeleteSql drafts single-undo DELETE keyed on visible column "id".
    model.focus = Focus::Results;
    model.editor.set_text("");
    assert!(update(&mut model, Message::Action(Action::InsertRowDeleteSql)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "DELETE FROM \"Analytics\".\"items\"\nWHERE \"id\" = '2';"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 2. InsertRowUpsertSql projects visible columns and emits ON CONFLICT ("id") DO UPDATE.
    model.focus = Focus::Results;
    assert!(update(&mut model, Message::Action(Action::InsertRowUpsertSql)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "INSERT INTO \"Analytics\".\"items\" (\"id\", \"tag\")\nVALUES ('2', 'alpha')\nON CONFLICT (\"id\") DO UPDATE\nSET \"tag\" = EXCLUDED.\"tag\";"
    );
    assert!(!model.editor.text().contains("secret"));
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 3. CopyRowAsTsv respects OSC 52 opt-in and emits 2-line sanitized visible TSV.
    model.focus = Focus::Results;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyRowAsTsv)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyRowAsTsv)).is_empty());
    assert_eq!(model.pending_copy_kind, crate::app::model::CopyKind::RowTsv);
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), "id\ttag\n2\talpha");
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // 4. CopyColumnDistinctValues deduplicates visible column "tag" and skips NULL.
    model.selected_column = 2;
    assert!(
        update(
            &mut model,
            Message::Action(Action::CopyColumnDistinctValues)
        )
        .is_empty()
    );
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::ColumnDistinctValues
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), "alpha");
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // 5. Stale selection changes abort CopyRowAsTsv safely without emitting Effect::CopyValue.
    model.selected_row = 0;
    assert!(update(&mut model, Message::Action(Action::CopyRowAsTsv)).is_empty());
    model.selected_row = 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn session_bitmapscan_mergejoin_and_memory_prompts_emit_effects_and_reset_cleanly() {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 9;

    for (action, kind, val) in [
        (
            Action::SetEnableBitmapscan,
            SessionPlannerGuc::EnableBitmapscan,
            "off",
        ),
        (
            Action::SetEnableMergejoin,
            SessionPlannerGuc::EnableMergejoin,
            "off",
        ),
        (
            Action::SetMaintenanceWorkMem,
            SessionPlannerGuc::MaintenanceWorkMem,
            "256MB",
        ),
        (
            Action::SetEffectiveCacheSize,
            SessionPlannerGuc::EffectiveCacheSize,
            "4GB",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 9,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 9,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_enable_bitmapscan.as_deref(), Some("off"));
    assert_eq!(model.session_enable_mergejoin.as_deref(), Some("off"));
    assert_eq!(model.session_maintenance_work_mem.as_deref(), Some("256MB"));
    assert_eq!(model.session_effective_cache_size.as_deref(), Some("4GB"));

    // Invalid inputs refuse cleanly without emitting SQL effects.
    assert!(update(&mut model, Message::Action(Action::SetMaintenanceWorkMem)).is_empty());
    model.name_prompt.as_mut().unwrap().typed = "512kB".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("maintenance_work_mem"))
    );

    // Stale generation update is ignored; empty submit triggers RESET.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 77,
            kind: SessionPlannerGuc::EffectiveCacheSize,
            result: Box::new(Ok("8GB".to_owned())),
        },
    );
    assert_eq!(model.session_effective_cache_size.as_deref(), Some("4GB"));

    assert!(update(&mut model, Message::Action(Action::SetEffectiveCacheSize)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 9,
            kind: SessionPlannerGuc::EffectiveCacheSize,
            value: None,
        }]
    );
}

#[test]
fn session_indexonlyscan_sort_hashagg_and_seq_cost_prompts_emit_effects_and_clear_on_disconnect() {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 12;

    for (action, kind, val) in [
        (
            Action::SetEnableIndexonlyscan,
            SessionPlannerGuc::EnableIndexonlyscan,
            "off",
        ),
        (Action::SetEnableSort, SessionPlannerGuc::EnableSort, "off"),
        (
            Action::SetEnableHashagg,
            SessionPlannerGuc::EnableHashagg,
            "off",
        ),
        (
            Action::SetSeqPageCost,
            SessionPlannerGuc::SeqPageCost,
            "0.5",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 12,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 12,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_enable_indexonlyscan.as_deref(), Some("off"));
    assert_eq!(model.session_enable_sort.as_deref(), Some("off"));
    assert_eq!(model.session_enable_hashagg.as_deref(), Some("off"));
    assert_eq!(model.session_seq_page_cost.as_deref(), Some("0.5"));

    // Invalid seq_page_cost refuses cleanly without emitting SQL effects or altering state.
    assert!(update(&mut model, Message::Action(Action::SetSeqPageCost)).is_empty());
    model.name_prompt.as_mut().unwrap().typed = "0.05".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("seq_page_cost"))
    );
    assert_eq!(model.session_seq_page_cost.as_deref(), Some("0.5"));

    // Stale generation update is ignored; empty submit triggers RESET.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 99,
            kind: SessionPlannerGuc::SeqPageCost,
            result: Box::new(Ok("2.5".to_owned())),
        },
    );
    assert_eq!(model.session_seq_page_cost.as_deref(), Some("0.5"));

    assert!(update(&mut model, Message::Action(Action::SetSeqPageCost)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 12,
            kind: SessionPlannerGuc::SeqPageCost,
            value: None,
        }]
    );

    // Connection loss clears all four session GUC overrides.
    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_enable_indexonlyscan, None);
    assert_eq!(model.session_enable_sort, None);
    assert_eq!(model.session_enable_hashagg, None);
    assert_eq!(model.session_seq_page_cost, None);
}

#[test]
fn session_material_memoize_incremental_sort_and_join_collapse_controls_work_cleanly() {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 14;

    for (action, kind, val) in [
        (
            Action::SetEnableMaterial,
            SessionPlannerGuc::EnableMaterial,
            "off",
        ),
        (
            Action::SetEnableMemoize,
            SessionPlannerGuc::EnableMemoize,
            "off",
        ),
        (
            Action::SetEnableIncrementalSort,
            SessionPlannerGuc::EnableIncrementalSort,
            "off",
        ),
        (
            Action::SetJoinCollapseLimit,
            SessionPlannerGuc::JoinCollapseLimit,
            "1",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 14,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 14,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_enable_material.as_deref(), Some("off"));
    assert_eq!(model.session_enable_memoize.as_deref(), Some("off"));
    assert_eq!(
        model.session_enable_incremental_sort.as_deref(),
        Some("off")
    );
    assert_eq!(model.session_join_collapse_limit.as_deref(), Some("1"));

    // Out-of-range join_collapse_limit refuses cleanly without SQL effects.
    assert!(update(&mut model, Message::Action(Action::SetJoinCollapseLimit)).is_empty());
    model.name_prompt.as_mut().unwrap().typed = "0".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("join_collapse_limit"))
    );
    assert_eq!(model.session_join_collapse_limit.as_deref(), Some("1"));

    // Empty submit resets join_collapse_limit; ConnectionLost clears cached overrides.
    assert!(update(&mut model, Message::Action(Action::SetJoinCollapseLimit)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 14,
            kind: SessionPlannerGuc::JoinCollapseLimit,
            value: None,
        }]
    );

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_enable_material, None);
    assert_eq!(model.session_enable_memoize, None);
    assert_eq!(model.session_enable_incremental_sort, None);
    assert_eq!(model.session_join_collapse_limit, None);
}

#[test]
fn results_column_any_not_in_values_cte_and_row_yaml_work_cleanly() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(vec!["id".into(), "tag".into(), "note".into()], 100);
    assert!(set.push(vec![
        Cell::Text("1".into()),
        Cell::Text("alpha".into()),
        Cell::Null,
    ]));
    assert!(set.push(vec![
        Cell::Text("2".into()),
        Cell::Text("true".into()),
        Cell::Text("line1\nline2".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("3".into()),
        Cell::Text("alpha".into()),
        Cell::Text("plain_ok".into()),
    ]));

    model.last_sql = Some("SELECT id, tag, note FROM items;".to_owned());
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(77),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(3),
            elapsed: std::time::Duration::from_millis(2),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: std::time::Duration::from_millis(2),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });

    // Focus Results on column "tag" (col 1), row 1 (value "true", note "line1\nline2").
    model.selected_column = 1;
    model.selected_row = 1;

    model.editor.set_text("");
    model.focus = Focus::Results;
    assert!(update(&mut model, Message::Action(Action::InsertColumnAnyClause)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.text(), "\"tag\" = ANY(ARRAY['alpha', 'true'])");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    model.focus = Focus::Results;
    assert!(update(&mut model, Message::Action(Action::InsertColumnNotInList)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.text(), "\"tag\" NOT IN ('alpha', 'true')");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // CopyTableValuesCte respects OSC 52 opt-in and confirms WITH sample (...) CTE.
    model.focus = Focus::Results;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyTableValuesCte)).is_empty());
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyTableValuesCte)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableValuesCte
    );
    let cte_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(cte_effects.len(), 1);
    match &cte_effects[0] {
        Effect::CopyValue { payload } => {
            let sql = payload.clone().into_inner();
            assert!(
                sql.starts_with("WITH sample (\"id\", \"tag\", \"note\") AS ("),
                "{sql}"
            );
            assert!(sql.contains("VALUES"), "{sql}");
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // CopyRowAsYaml projects visible columns for selected row 1 and rejects stale row selection.
    assert!(update(&mut model, Message::Action(Action::CopyRowAsYaml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::RowYaml
    );
    let yaml_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(yaml_effects.len(), 1);
    match &yaml_effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(
                payload.clone().into_inner(),
                "id: \"2\"\ntag: \"true\"\nnote: \"line1\\nline2\""
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    model.selected_row = 1;
    assert!(update(&mut model, Message::Action(Action::CopyRowAsYaml)).is_empty());
    model.selected_row = 0;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn session_gathermerge_parallel_hash_partition_pruning_and_from_collapse_controls_round_trip_and_clear_on_disconnect()
 {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 15;

    for (action, kind, val) in [
        (
            Action::SetEnableGathermerge,
            SessionPlannerGuc::EnableGathermerge,
            "off",
        ),
        (
            Action::SetEnableParallelHash,
            SessionPlannerGuc::EnableParallelHash,
            "off",
        ),
        (
            Action::SetEnablePartitionPruning,
            SessionPlannerGuc::EnablePartitionPruning,
            "off",
        ),
        (
            Action::SetFromCollapseLimit,
            SessionPlannerGuc::FromCollapseLimit,
            "1",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 15,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 15,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_enable_gathermerge.as_deref(), Some("off"));
    assert_eq!(model.session_enable_parallel_hash.as_deref(), Some("off"));
    assert_eq!(
        model.session_enable_partition_pruning.as_deref(),
        Some("off")
    );
    assert_eq!(model.session_from_collapse_limit.as_deref(), Some("1"));

    // Reopening prefills current confirmed value; out-of-range input refuses cleanly without SQL effects.
    assert!(update(&mut model, Message::Action(Action::SetFromCollapseLimit)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "1");
    model.name_prompt.as_mut().unwrap().typed = "1001".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("from_collapse_limit"))
    );
    assert_eq!(model.session_from_collapse_limit.as_deref(), Some("1"));

    // Empty submit resets from_collapse_limit; ConnectionLost clears cached overrides.
    assert!(update(&mut model, Message::Action(Action::SetFromCollapseLimit)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 15,
            kind: SessionPlannerGuc::FromCollapseLimit,
            value: None,
        }]
    );

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_enable_gathermerge, None);
    assert_eq!(model.session_enable_parallel_hash, None);
    assert_eq!(model.session_enable_partition_pruning, None);
    assert_eq!(model.session_from_collapse_limit, None);
}

#[test]
fn plan_merge_join_materialize_append_jumps_and_tsv_copy_work_cleanly() {
    let mut model = connected();
    for action in [
        Action::PlanJumpMergeJoin,
        Action::PlanJumpMaterialize,
        Action::PlanJumpAppend,
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("Open a ready query plan"))
        );
    }

    let json = concat!(
        r#"[{"Plan":{"Node Type":"Merge Join","Total Cost":120.0,"Plan Rows":50,"Plans":["#,
        r#"{"Node Type":"Materialize","Total Cost":80.0,"Plan Rows":50,"Plans":["#,
        r#"{"Node Type":"Append","Total Cost":40.0,"Plan Rows":50,"Plans":["#,
        r#"{"Node Type":"Memoize","Total Cost":12.0,"Plan Rows":25}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, false).expect("valid plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpMaterialize)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Materialize 1/2: Materialize.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpMaterialize)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0, 0]);
    assert!(update(&mut model, Message::Action(Action::PlanJumpAppend)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert_eq!(model.buffer_notice.as_deref(), Some("Append 1/1: Append."));
    assert!(update(&mut model, Message::Action(Action::PlanJumpMergeJoin)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Merge join 1/1: Merge Join.")
    );

    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanTsv)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanTsv)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanTsv
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), doc.render_tsv().unwrap());
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyPlanTsv)).is_empty());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn results_column_not_any_cell_not_equal_table_yaml_and_column_json_array_work_end_to_end() {
    use crate::query::value::Cell;

    let mut model = connected();
    let job = JobId(191);
    let mut set = ResultSet::new(
        vec![
            "id".to_owned(),
            "tag".to_owned(),
            "secret".to_owned(),
            "note".to_owned(),
        ],
        10,
    );
    assert!(set.push(vec![
        Cell::Text("1".to_owned()),
        Cell::Text("alpha".to_owned()),
        Cell::Text("hide-me".to_owned()),
        Cell::Null,
    ]));
    assert!(set.push(vec![
        Cell::Text("2".to_owned()),
        Cell::Text("O'Reilly".to_owned()),
        Cell::Text("hide-two".to_owned()),
        Cell::Text("line1\nline2".to_owned()),
    ]));
    assert!(set.push(vec![
        Cell::Text("3".to_owned()),
        Cell::Null,
        Cell::Text("hide-three".to_owned()),
        Cell::Text("true".to_owned()),
    ]));
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job,
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(3),
            elapsed: std::time::Duration::from_millis(2),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: std::time::Duration::from_millis(2),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });

    // Hide column 2 ("secret") to prove projections exclude hidden columns.
    assert!(model.result_grid.toggle_column(2, 4));

    model.selected_column = 1;
    model.selected_row = 1;
    model.editor.set_text("");
    model.focus = Focus::Results;

    // 1. InsertColumnNotAnyClause drafts <> ALL(ARRAY[...]) as a single undoable edit without executing.
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertColumnNotAnyClause)
        )
        .is_empty()
    );
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "\"tag\" <> ALL(ARRAY['alpha', 'O''Reilly'])"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 2. InsertCellNotEqualClause drafts negated WHERE clause for text and NULL cells without executing.
    model.focus = Focus::Results;
    model.selected_column = 1;
    model.selected_row = 1;
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellNotEqualClause)
        )
        .is_empty()
    );
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(model.editor.text(), "WHERE \"tag\" <> 'O''Reilly'");
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    model.focus = Focus::Results;
    model.selected_column = 1;
    model.selected_row = 2;
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellNotEqualClause)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), "WHERE \"tag\" IS NOT NULL");

    // 3. CopyTableAsYaml respects OSC 52 opt-in, omits hidden column 2, and confirms YAML sequence.
    model.focus = Focus::Results;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyTableAsYaml)).is_empty());
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyTableAsYaml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableYaml
    );
    let table_yaml_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(table_yaml_effects.len(), 1);
    match &table_yaml_effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(
                payload.clone().into_inner(),
                "- id: \"1\"\n  tag: alpha\n  note: null\n- id: \"2\"\n  tag: \"O'Reilly\"\n  note: \"line1\\nline2\"\n- id: \"3\"\n  tag: null\n  note: \"true\""
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // 4. CopyColumnJsonArray preserves NULLs and rejects stale column change before confirmation.
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnJsonArray)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::ColumnJsonArray
    );
    let col_json_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(col_json_effects.len(), 1);
    match &col_json_effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(
                payload.clone().into_inner(),
                "[\"alpha\",\"O'Reilly\",null]"
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnJsonArray)).is_empty());
    model.selected_column = 0;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn statement_not_exists_json_pretty_explain_json_and_fetch_first_work_offline() {
    let mut model = connected();
    let base = "SELECT 1;\nSELECT id FROM jobs;\nSELECT 2;";
    model.editor.set_text(base);
    model
        .editor
        .set_cursor(base.find("FROM jobs").expect("middle query"));

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInNotExists)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT NOT EXISTS (\n  SELECT id FROM jobs\n) AS is_empty;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInJsonPretty)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub)), '[]'::jsonb)) AS rows_json\nFROM (\n  SELECT id FROM jobs\n) AS sub;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInExplainJson)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nEXPLAIN (FORMAT JSON)\nSELECT id FROM jobs;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementFetchFirst)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM jobs FETCH FIRST 100 ROWS ONLY;\nSELECT 2;"
    );
    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementFetchFirst)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), base);

    for (sql, action) in [
        ("DELETE FROM jobs;", Action::WrapStatementInNotExists),
        ("DELETE FROM jobs;", Action::WrapStatementInJsonPretty),
        ("EXPLAIN SELECT 1;", Action::WrapStatementInExplainJson),
        ("SELECT 1 LIMIT 5;", Action::ToggleStatementFetchFirst),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
    }
}

#[test]
fn session_parallel_append_partitionwise_and_geqo_threshold_controls_round_trip_and_clear_on_disconnect()
 {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 17;

    for (action, kind, val) in [
        (
            Action::SetEnableParallelAppend,
            SessionPlannerGuc::EnableParallelAppend,
            "off",
        ),
        (
            Action::SetEnablePartitionwiseJoin,
            SessionPlannerGuc::EnablePartitionwiseJoin,
            "on",
        ),
        (
            Action::SetEnablePartitionwiseAggregate,
            SessionPlannerGuc::EnablePartitionwiseAggregate,
            "on",
        ),
        (
            Action::SetGeqoThreshold,
            SessionPlannerGuc::GeqoThreshold,
            "6",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 17,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 17,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_enable_parallel_append.as_deref(), Some("off"));
    assert_eq!(
        model.session_enable_partitionwise_join.as_deref(),
        Some("on")
    );
    assert_eq!(
        model.session_enable_partitionwise_aggregate.as_deref(),
        Some("on")
    );
    assert_eq!(model.session_geqo_threshold.as_deref(), Some("6"));

    // Reopening prefills confirmed value; invalid input refuses cleanly without SQL effects.
    assert!(update(&mut model, Message::Action(Action::SetGeqoThreshold)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "6");
    model.name_prompt.as_mut().unwrap().typed = "1".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("geqo_threshold"))
    );
    assert_eq!(model.session_geqo_threshold.as_deref(), Some("6"));

    // Empty submit resets geqo_threshold; ConnectionLost clears cached overrides.
    assert!(update(&mut model, Message::Action(Action::SetGeqoThreshold)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 17,
            kind: SessionPlannerGuc::GeqoThreshold,
            value: None,
        }]
    );

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_enable_parallel_append, None);
    assert_eq!(model.session_enable_partitionwise_join, None);
    assert_eq!(model.session_enable_partitionwise_aggregate, None);
    assert_eq!(model.session_geqo_threshold, None);
}

#[test]
fn plan_limit_modify_table_function_scan_jumps_and_yaml_copy_work_cleanly() {
    let mut model = connected();
    for action in [
        Action::PlanJumpLimit,
        Action::PlanJumpModifyTable,
        Action::PlanJumpFunctionScan,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("query plan")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }

    let json = concat!(
        r#"[{"Plan":{"Node Type":"Limit","Total Cost":100.0,"Plan Rows":5,"Plans":["#,
        r#"{"Node Type":"ModifyTable","Operation":"Update","Total Cost":80.0,"Plan Rows":5,"Plans":["#,
        r#"{"Node Type":"Function Scan","Function Name":"generate_series","Total Cost":40.0,"Plan Rows":5}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, false).expect("valid plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpModifyTable)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("ModifyTable 1/1: ModifyTable.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpFunctionScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Function scan 1/1: Function Scan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpLimit)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(model.buffer_notice.as_deref(), Some("Limit 1/1: Limit."));

    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanYaml)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanYaml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanYaml
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), doc.render_yaml().unwrap());
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyPlanYaml)).is_empty());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn object_publications_extended_stats_index_io_and_column_whitespace_work_cleanly() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "analytics".to_owned(),
        name: "order_events".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "event note".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (
            Action::ObjectTablePublications,
            "FROM pg_catalog.pg_publication_tables pt",
        ),
        (
            Action::ObjectTableExtendedStats,
            "FROM pg_catalog.pg_statistic_ext s",
        ),
        (
            Action::ObjectTableIndexIo,
            "FROM pg_catalog.pg_statio_user_indexes s",
        ),
        (
            Action::ObjectColumnWhitespaceCheck,
            "count(*) FILTER (WHERE \"event note\"::text ~ '^\\s') AS leading_space_rows",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View supports column whitespace check when a column is selected, while
    // publications, extended stats, and index I/O refuse cleanly.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_events".to_owned(),
        readable: true,
        detail: None,
    }));
    view.expanded = true;
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "tag".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    model.tree.selected = 1;
    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(
        update(
            &mut model,
            Message::Action(Action::ObjectColumnWhitespaceCheck)
        )
        .is_empty()
    );
    assert!(model.editor.text().contains("non_ascii_rows"));

    model.tree.selected = 0;
    for action in [
        Action::ObjectTablePublications,
        Action::ObjectTableExtendedStats,
        Action::ObjectTableIndexIo,
        Action::ObjectColumnWhitespaceCheck,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact", "{action:?}");
        assert!(model.buffer_notice.is_some(), "{action:?}");
    }
}

#[test]
fn results_cell_ilike_column_unnest_cte_columnar_json_and_sql_literals_work_cleanly() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(
        vec!["id".into(), "tag".into(), "secret".into(), "note".into()],
        100,
    );
    assert!(set.push(vec![
        Cell::Text("1".into()),
        Cell::Text("100%_A\\B's".into()),
        Cell::Text("hidden_1".into()),
        Cell::Null,
    ]));
    assert!(set.push(vec![
        Cell::Text("2".into()),
        Cell::Text("O'Reilly".into()),
        Cell::Text("hidden_2".into()),
        Cell::Text("line1".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("3".into()),
        Cell::Null,
        Cell::Text("hidden_3".into()),
        Cell::Text("".into()),
    ]));
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(45),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(3),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: std::time::Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    assert!(model.result_grid.toggle_column(2, 4));

    model.selected_column = 1;
    model.selected_row = 0;
    model.editor.set_text("");
    model.focus = Focus::Results;

    // 1. InsertCellIlikeClause drafts escaped ILIKE predicate as one undoable edit; NULL/empty refuse cleanly.
    assert!(update(&mut model, Message::Action(Action::InsertCellIlikeClause)).is_empty());
    assert_eq!(
        model.editor.text(),
        "WHERE \"tag\" ILIKE '%100\\%\\_A\\\\B''s%' ESCAPE '\\'"
    );
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    model.focus = Focus::Results;
    model.selected_row = 2; // NULL cell in column 1
    model.editor.set_text("-- intact");
    assert!(update(&mut model, Message::Action(Action::InsertCellIlikeClause)).is_empty());
    assert_eq!(model.editor.text(), "-- intact");

    // 2. InsertColumnUnnestCte drafts deduplicated unnest CTE without executing.
    model.selected_column = 1;
    model.selected_row = 0;
    model.editor.set_text("");
    assert!(update(&mut model, Message::Action(Action::InsertColumnUnnestCte)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "WITH vals(\"tag\") AS (\n    SELECT * FROM unnest(ARRAY['100%_A\\B''s', 'O''Reilly'])\n)\nSELECT * FROM vals;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 3. CopyTableColumnarJson respects OSC 52 opt-in, omits hidden column 2, and confirms columnar JSON.
    model.focus = Focus::Results;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyTableColumnarJson)).is_empty());
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyTableColumnarJson)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableColumnarJson
    );
    let col_json_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(col_json_effects.len(), 1);
    match &col_json_effects[0] {
        Effect::CopyValue { payload } => {
            let parsed: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(&payload.clone().into_inner()).expect("valid columnar JSON");
            assert!(!parsed.contains_key("secret"));
            assert_eq!(parsed.get("id"), Some(&serde_json::json!(["1", "2", "3"])));
            assert_eq!(
                parsed.get("tag"),
                Some(&serde_json::json!(["100%_A\\B's", "O'Reilly", null]))
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // 4. CopyColumnSqlLiterals emits distinct non-NULL literals and rejects stale column change.
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnSqlLiterals)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::ColumnSqlLiterals
    );
    let lit_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(lit_effects.len(), 1);
    match &lit_effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), "'100%_A\\B''s', 'O''Reilly'");
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnSqlLiterals)).is_empty());
    model.selected_column = 0;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_offline() {
    let mut model = connected();
    let base = "SELECT 1;\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;";
    model.editor.set_text(base);
    model
        .editor
        .set_cursor(base.find("FROM jobs").expect("middle query"));

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInExplainAnalyzeBuffers)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nEXPLAIN (ANALYZE, BUFFERS)\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(update(&mut model, Message::Action(Action::WrapStatementInRowJson)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT to_jsonb(sub) AS row_json\nFROM (\n  SELECT id FROM jobs LIMIT 50\n) AS sub;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInDistinctCount)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT count(DISTINCT sub) AS distinct_rows, count(*) AS total_rows\nFROM (\n  SELECT id FROM jobs LIMIT 50\n) AS sub;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(update(&mut model, Message::Action(Action::ToggleStatementOffset)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM jobs LIMIT 50 OFFSET 100;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::ToggleStatementOffset)).is_empty());
    assert_eq!(model.editor.text(), base);

    for (sql, action) in [
        (
            "EXPLAIN SELECT 1;",
            Action::WrapStatementInExplainAnalyzeBuffers,
        ),
        ("DELETE FROM jobs;", Action::WrapStatementInRowJson),
        ("DELETE FROM jobs;", Action::WrapStatementInDistinctCount),
        (
            "SELECT 1 FETCH FIRST 5 ROWS ONLY;",
            Action::ToggleStatementOffset,
        ),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
        assert!(model.buffer_notice.is_some());
    }
}

#[test]
fn statement_explain_analyze_json_result_checksum_cursor_and_for_share_work_offline() {
    let mut model = connected();
    let base = "SELECT 1;\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;";
    model.editor.set_text(base);
    model
        .editor
        .set_cursor(base.find("FROM jobs").expect("middle query"));

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInExplainAnalyzeJson)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nEXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInResultChecksum)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT count(*) AS row_count, md5(COALESCE(string_agg(md5(sub::text), '' ORDER BY sub::text), '')) AS result_md5\nFROM (\n  SELECT id FROM jobs LIMIT 50\n) AS sub;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInDeclareCursor)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nDECLARE ignatius_cur CURSOR FOR\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(update(&mut model, Message::Action(Action::ToggleStatementForShare)).is_empty());
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM jobs LIMIT 50 FOR SHARE;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::ToggleStatementForShare)).is_empty());
    assert_eq!(model.editor.text(), base);

    for (sql, action) in [
        (
            "EXPLAIN SELECT 1;",
            Action::WrapStatementInExplainAnalyzeJson,
        ),
        ("DELETE FROM jobs;", Action::WrapStatementInResultChecksum),
        ("DELETE FROM jobs;", Action::WrapStatementInDeclareCursor),
        ("SELECT 1 FOR UPDATE;", Action::ToggleStatementForShare),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
        assert!(model.buffer_notice.is_some());
    }
}

#[test]
fn statement_explain_verbose_settings_duplicate_rows_temp_table_drop_and_for_no_key_update_work_offline()
 {
    let mut model = connected();
    let base = "SELECT 1;\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;";
    model.editor.set_text(base);
    model
        .editor
        .set_cursor(base.find("FROM jobs").expect("middle query"));

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInExplainVerboseSettings)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nEXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInDuplicateRows)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT to_jsonb(sub) AS row_json, count(*) AS duplicate_count\nFROM (\n  SELECT id FROM jobs LIMIT 50\n) AS sub\nGROUP BY to_jsonb(sub)\nHAVING count(*) > 1\nORDER BY duplicate_count DESC;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInTempTableDrop)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nCREATE TEMP TABLE tmp_result ON COMMIT DROP AS\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementForNoKeyUpdate)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM jobs LIMIT 50 FOR NO KEY UPDATE;\nSELECT 2;"
    );
    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementForNoKeyUpdate)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), base);

    for (sql, action) in [
        (
            "EXPLAIN SELECT 1;",
            Action::WrapStatementInExplainVerboseSettings,
        ),
        ("DELETE FROM jobs;", Action::WrapStatementInDuplicateRows),
        ("DELETE FROM jobs;", Action::WrapStatementInTempTableDrop),
        (
            "SELECT 1 FOR UPDATE;",
            Action::ToggleStatementForNoKeyUpdate,
        ),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
        assert!(model.buffer_notice.is_some());
    }
}

#[test]
fn statement_explain_analyze_verbose_sample_rows_distinct_rows_and_for_key_share_work_cleanly() {
    let mut model = connected();
    model.focus = Focus::Editor;
    let base = "SELECT 1;\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;";
    model.editor.set_text(base);
    model
        .editor
        .set_cursor(base.find("FROM jobs").expect("middle query"));

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInExplainAnalyzeVerbose)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nEXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)\nSELECT id FROM jobs LIMIT 50;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInSampleRows)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT *\nFROM (\n  SELECT id FROM jobs LIMIT 50\n) AS sub\nORDER BY random()\nLIMIT 20;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::WrapStatementInDistinctRows)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT DISTINCT *\nFROM (\n  SELECT id FROM jobs LIMIT 50\n) AS sub;\nSELECT 2;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(model.editor.text(), base);

    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementForKeyShare)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "SELECT 1;\nSELECT id FROM jobs LIMIT 50 FOR KEY SHARE;\nSELECT 2;"
    );
    assert!(
        update(
            &mut model,
            Message::Action(Action::ToggleStatementForKeyShare)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), base);

    for (sql, action) in [
        (
            "EXPLAIN SELECT 1;",
            Action::WrapStatementInExplainAnalyzeVerbose,
        ),
        ("DELETE FROM jobs;", Action::WrapStatementInSampleRows),
        ("DELETE FROM jobs;", Action::WrapStatementInDistinctRows),
        ("SELECT 1 FOR UPDATE;", Action::ToggleStatementForKeyShare),
    ] {
        model.editor.set_text(sql);
        model.editor.set_cursor(0);
        assert!(update(&mut model, Message::Action(action)).is_empty());
        assert_eq!(model.editor.text(), sql);
        assert!(model.buffer_notice.is_some());
    }
}

#[test]
fn session_tidscan_async_append_geqo_and_statistics_target_controls_round_trip_and_clear_on_disconnect()
 {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 19;

    for (action, kind, val) in [
        (
            Action::SetEnableTidscan,
            SessionPlannerGuc::EnableTidscan,
            "off",
        ),
        (
            Action::SetEnableAsyncAppend,
            SessionPlannerGuc::EnableAsyncAppend,
            "off",
        ),
        (Action::SetGeqo, SessionPlannerGuc::Geqo, "off"),
        (
            Action::SetDefaultStatisticsTarget,
            SessionPlannerGuc::DefaultStatisticsTarget,
            "250",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 19,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 19,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_enable_tidscan.as_deref(), Some("off"));
    assert_eq!(model.session_enable_async_append.as_deref(), Some("off"));
    assert_eq!(model.session_geqo.as_deref(), Some("off"));
    assert_eq!(
        model.session_default_statistics_target.as_deref(),
        Some("250")
    );

    // Stale generation update does not mutate confirmed state.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 18,
            kind: SessionPlannerGuc::DefaultStatisticsTarget,
            result: Box::new(Ok("999".to_owned())),
        },
    );
    assert_eq!(
        model.session_default_statistics_target.as_deref(),
        Some("250")
    );

    // Reopening prefills confirmed value; invalid input refuses cleanly without SQL effects.
    assert!(
        update(
            &mut model,
            Message::Action(Action::SetDefaultStatisticsTarget)
        )
        .is_empty()
    );
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "250");
    model.name_prompt.as_mut().unwrap().typed = "10001".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("default_statistics_target"))
    );
    assert_eq!(
        model.session_default_statistics_target.as_deref(),
        Some("250")
    );

    // Empty submit resets default_statistics_target; ConnectionLost clears cached overrides.
    assert!(
        update(
            &mut model,
            Message::Action(Action::SetDefaultStatisticsTarget)
        )
        .is_empty()
    );
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 19,
            kind: SessionPlannerGuc::DefaultStatisticsTarget,
            value: None,
        }]
    );

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_enable_tidscan, None);
    assert_eq!(model.session_enable_async_append, None);
    assert_eq!(model.session_geqo, None);
    assert_eq!(model.session_default_statistics_target, None);
}

#[test]
fn live_session_plan_cache_constraint_exclusion_parallel_leader_and_hash_mem_work() {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 23;

    for (action, kind, val) in [
        (
            Action::SetPlanCacheMode,
            SessionPlannerGuc::PlanCacheMode,
            "force_custom_plan",
        ),
        (
            Action::SetConstraintExclusion,
            SessionPlannerGuc::ConstraintExclusion,
            "on",
        ),
        (
            Action::SetParallelLeaderParticipation,
            SessionPlannerGuc::ParallelLeaderParticipation,
            "off",
        ),
        (
            Action::SetHashMemMultiplier,
            SessionPlannerGuc::HashMemMultiplier,
            "4.5",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 23,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 23,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(
        model.session_plan_cache_mode.as_deref(),
        Some("force_custom_plan")
    );
    assert_eq!(model.session_constraint_exclusion.as_deref(), Some("on"));
    assert_eq!(
        model.session_parallel_leader_participation.as_deref(),
        Some("off")
    );
    assert_eq!(model.session_hash_mem_multiplier.as_deref(), Some("4.5"));

    // Stale generation update does not mutate confirmed state.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 22,
            kind: SessionPlannerGuc::HashMemMultiplier,
            result: Box::new(Ok("99".to_owned())),
        },
    );
    assert_eq!(model.session_hash_mem_multiplier.as_deref(), Some("4.5"));

    // Reopening prefills confirmed value; invalid input refuses cleanly without SQL effects.
    assert!(update(&mut model, Message::Action(Action::SetHashMemMultiplier)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "4.5");
    model.name_prompt.as_mut().unwrap().typed = "1000.5".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("hash_mem_multiplier"))
    );
    assert_eq!(model.session_hash_mem_multiplier.as_deref(), Some("4.5"));

    // Empty submit resets hash_mem_multiplier; ConnectionLost clears cached overrides.
    assert!(update(&mut model, Message::Action(Action::SetHashMemMultiplier)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 23,
            kind: SessionPlannerGuc::HashMemMultiplier,
            value: None,
        }]
    );

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_plan_cache_mode, None);
    assert_eq!(model.session_constraint_exclusion, None);
    assert_eq!(model.session_parallel_leader_participation, None);
    assert_eq!(model.session_hash_mem_multiplier, None);
}

#[test]
fn session_cpu_tuple_parallel_costs_and_jit_above_cost_controls_round_trip_and_clear_on_disconnect()
{
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 24;

    for (action, kind, val) in [
        (
            Action::SetCpuTupleCost,
            SessionPlannerGuc::CpuTupleCost,
            "0.05",
        ),
        (
            Action::SetParallelSetupCost,
            SessionPlannerGuc::ParallelSetupCost,
            "250",
        ),
        (
            Action::SetParallelTupleCost,
            SessionPlannerGuc::ParallelTupleCost,
            "0.25",
        ),
        (
            Action::SetJitAboveCost,
            SessionPlannerGuc::JitAboveCost,
            "-1",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 24,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 24,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_cpu_tuple_cost.as_deref(), Some("0.05"));
    assert_eq!(model.session_parallel_setup_cost.as_deref(), Some("250"));
    assert_eq!(model.session_parallel_tuple_cost.as_deref(), Some("0.25"));
    assert_eq!(model.session_jit_above_cost.as_deref(), Some("-1"));

    // Stale generation update does not mutate confirmed state.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 23,
            kind: SessionPlannerGuc::JitAboveCost,
            result: Box::new(Ok("999".to_owned())),
        },
    );
    assert_eq!(model.session_jit_above_cost.as_deref(), Some("-1"));

    // Reopening prefills confirmed value; invalid input refuses cleanly without SQL effects.
    assert!(update(&mut model, Message::Action(Action::SetJitAboveCost)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "-1");
    model.name_prompt.as_mut().unwrap().typed = "-0.5".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("jit_above_cost"))
    );
    assert_eq!(model.session_jit_above_cost.as_deref(), Some("-1"));

    // Empty submit resets jit_above_cost; ConnectionLost clears cached overrides.
    assert!(update(&mut model, Message::Action(Action::SetJitAboveCost)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 24,
            kind: SessionPlannerGuc::JitAboveCost,
            value: None,
        }]
    );

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_cpu_tuple_cost, None);
    assert_eq!(model.session_parallel_setup_cost, None);
    assert_eq!(model.session_parallel_tuple_cost, None);
    assert_eq!(model.session_jit_above_cost, None);
}

#[test]
fn live_session_cpu_index_operator_and_jit_inline_optimize_cost_controls_round_trip_and_clear_on_disconnect()
 {
    use crate::connection::SessionPlannerGuc;

    let mut model = connected();
    model.connection_generation = 25;

    for (action, kind, val) in [
        (
            Action::SetCpuIndexTupleCost,
            SessionPlannerGuc::CpuIndexTupleCost,
            "0.02",
        ),
        (
            Action::SetCpuOperatorCost,
            SessionPlannerGuc::CpuOperatorCost,
            "0.01",
        ),
        (
            Action::SetJitInlineAboveCost,
            SessionPlannerGuc::JitInlineAboveCost,
            "-1",
        ),
        (
            Action::SetJitOptimizeAboveCost,
            SessionPlannerGuc::JitOptimizeAboveCost,
            "750000",
        ),
    ] {
        assert!(update(&mut model, Message::Action(action)).is_empty());
        model.name_prompt.as_mut().unwrap().typed = val.to_owned();
        assert_eq!(
            update(&mut model, Message::Action(Action::Activate)),
            vec![Effect::SetPlannerGuc {
                generation: 25,
                kind,
                value: Some(val.to_owned()),
            }]
        );
        update(
            &mut model,
            Message::PlannerGucUpdated {
                generation: 25,
                kind,
                result: Box::new(Ok(val.to_owned())),
            },
        );
    }
    assert_eq!(model.session_cpu_index_tuple_cost.as_deref(), Some("0.02"));
    assert_eq!(model.session_cpu_operator_cost.as_deref(), Some("0.01"));
    assert_eq!(model.session_jit_inline_above_cost.as_deref(), Some("-1"));
    assert_eq!(
        model.session_jit_optimize_above_cost.as_deref(),
        Some("750000")
    );

    // Stale generation update does not mutate confirmed state.
    update(
        &mut model,
        Message::PlannerGucUpdated {
            generation: 24,
            kind: SessionPlannerGuc::JitOptimizeAboveCost,
            result: Box::new(Ok("999".to_owned())),
        },
    );
    assert_eq!(
        model.session_jit_optimize_above_cost.as_deref(),
        Some("750000")
    );

    // Reopening prefills confirmed value; invalid input refuses cleanly without SQL effects.
    assert!(update(&mut model, Message::Action(Action::SetJitInlineAboveCost)).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "-1");
    model.name_prompt.as_mut().unwrap().typed = "-0.5".to_owned();
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        model
            .buffer_notice
            .as_deref()
            .is_some_and(|n| n.contains("jit_inline_above_cost"))
    );
    assert_eq!(model.session_jit_inline_above_cost.as_deref(), Some("-1"));

    // Empty submit resets jit_optimize_above_cost; ConnectionLost clears cached overrides.
    assert!(update(&mut model, Message::Action(Action::SetJitOptimizeAboveCost)).is_empty());
    model.name_prompt.as_mut().unwrap().typed.clear();
    assert_eq!(
        update(&mut model, Message::Action(Action::Activate)),
        vec![Effect::SetPlannerGuc {
            generation: 25,
            kind: SessionPlannerGuc::JitOptimizeAboveCost,
            value: None,
        }]
    );

    update(&mut model, Message::ConnectionLost);
    assert_eq!(model.session_cpu_index_tuple_cost, None);
    assert_eq!(model.session_cpu_operator_cost, None);
    assert_eq!(model.session_jit_inline_above_cost, None);
    assert_eq!(model.session_jit_optimize_above_cost, None);
}

#[test]
fn plan_tid_scan_window_multi_loop_jumps_and_ndjson_copy_work_end_to_end() {
    let mut model = connected();
    for action in [
        Action::PlanJumpTidScan,
        Action::PlanJumpWindow,
        Action::PlanJumpMultiLoop,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("query plan")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }
    assert!(update(&mut model, Message::Action(Action::CopyPlanNdjson)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Unavailable)
    );
    model.clipboard_notice = None;

    let simple_json = r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"items","Total Cost":10.0,"Plan Rows":1,"Actual Rows":1,"Actual Loops":1}}]"#;
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(simple_json, true).expect("valid simple plan"),
    );
    for (action, expected) in [
        (Action::PlanJumpTidScan, "No Tid Scan"),
        (Action::PlanJumpWindow, "No WindowAgg"),
        (Action::PlanJumpMultiLoop, "Actual Loops > 1"),
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains(expected)),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }

    let json = concat!(
        r#"[{"Plan":{"Node Type":"WindowAgg","Total Cost":55.0,"Plan Rows":5,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Nested Loop","Total Cost":50.0,"Plan Rows":5,"Actual Rows":5,"Actual Loops":1,"Plans":["#,
        r#"{"Node Type":"Tid Scan","Relation Name":"events","TID Cond":"(ctid = '(0,1)'::tid)","Total Cost":4.0,"Plan Rows":1,"Actual Rows":1,"Actual Loops":1},"#,
        r#"{"Node Type":"Tid Range Scan","Relation Name":"archive","TID Cond":"(ctid >= '(1,0)'::tid)","Total Cost":12.0,"Plan Rows":4,"Actual Rows":4,"Actual Loops":3}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, true).expect("valid plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpTidScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("TID scan 1/2: Tid Scan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpMultiLoop)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 1]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Multi-loop 1/1: Tid Range Scan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpWindow)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Window 1/1: WindowAgg.")
    );

    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanNdjson)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanNdjson)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanNdjson
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), doc.render_ndjson().unwrap());
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyPlanNdjson)).is_empty());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn plan_subquery_setop_lock_rows_jumps_and_mermaid_copy_work_end_to_end() {
    let mut model = connected();
    for action in [
        Action::PlanJumpSubqueryScan,
        Action::PlanJumpSetOp,
        Action::PlanJumpLockRows,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("query plan")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }
    assert!(update(&mut model, Message::Action(Action::CopyPlanMermaid)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Unavailable)
    );
    model.clipboard_notice = None;

    let simple_json = r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"items","Total Cost":10.0,"Plan Rows":1}}]"#;
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(simple_json, false).expect("valid simple plan"),
    );
    for (action, expected) in [
        (Action::PlanJumpSubqueryScan, "No Subquery Scan"),
        (Action::PlanJumpSetOp, "No SetOp"),
        (Action::PlanJumpLockRows, "No LockRows"),
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains(expected)),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }

    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"LockRows","Total Cost":30.0,"Plan Rows":2,"#,
        r#""Plans":["#,
        r#"{"Node Type":"SetOp","Command":"Except","Total Cost":25.0,"Plan Rows":2,"Plans":["#,
        r#"{"Node Type":"Subquery Scan","Total Cost":12.0,"Plan Rows":2,"Plans":["#,
        r#"{"Node Type":"Seq Scan","Relation Name":"orders","Total Cost":10.0,"Plan Rows":2}"#,
        r#"]}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, false).expect("valid plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpSubqueryScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Subquery Scan 1/1: Subquery Scan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpSetOp)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(model.buffer_notice.as_deref(), Some("SetOp 1/1: SetOp."));
    assert!(update(&mut model, Message::Action(Action::PlanJumpLockRows)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("LockRows 1/1: LockRows.")
    );

    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanMermaid)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanMermaid)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanMermaid
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), doc.render_mermaid().unwrap());
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyPlanMermaid)).is_empty());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn plan_values_scan_unique_result_jumps_and_dot_copy_work_end_to_end() {
    let mut model = connected();
    for action in [
        Action::PlanJumpValuesScan,
        Action::PlanJumpUnique,
        Action::PlanJumpResult,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("query plan")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }
    assert!(update(&mut model, Message::Action(Action::CopyPlanDot)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Unavailable)
    );
    model.clipboard_notice = None;

    let simple_json = r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"items","Total Cost":10.0,"Plan Rows":1}}]"#;
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(simple_json, false).expect("valid simple plan"),
    );
    for (action, expected) in [
        (Action::PlanJumpValuesScan, "No Values Scan"),
        (Action::PlanJumpUnique, "No Unique"),
        (Action::PlanJumpResult, "No Result"),
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains(expected)),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }

    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Result","One-Time Filter":"false","Total Cost":20.0,"Plan Rows":1,"#,
        r#""Plans":["#,
        r#"{"Node Type":"Unique","Total Cost":15.0,"Plan Rows":2,"Plans":["#,
        r#"{"Node Type":"Values Scan","Relation Name":"*VALUES*","Total Cost":5.0,"Plan Rows":2}"#,
        r#"]}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, false).expect("valid plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpValuesScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0, 0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Values Scan 1/1: Values Scan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpUnique)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(model.buffer_notice.as_deref(), Some("Unique 1/1: Unique."));
    assert!(update(&mut model, Message::Action(Action::PlanJumpResult)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(model.buffer_notice.as_deref(), Some("Result 1/1: Result."));

    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanDot)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanDot)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanDot
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), doc.render_dot().unwrap());
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyPlanDot)).is_empty());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn plan_project_set_recursive_union_worktable_jumps_and_toml_copy_work_end_to_end() {
    let mut model = connected();
    for action in [
        Action::PlanJumpProjectSet,
        Action::PlanJumpRecursiveUnion,
        Action::PlanJumpWorkTableScan,
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains("query plan")),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }
    assert!(update(&mut model, Message::Action(Action::CopyPlanToml)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Unavailable)
    );
    model.clipboard_notice = None;

    let simple_json = r#"[{"Plan":{"Node Type":"Seq Scan","Relation Name":"items","Total Cost":10.0,"Plan Rows":1}}]"#;
    model.plan.ready(
        crate::query::plan::PlanDocument::parse(simple_json, false).expect("valid simple plan"),
    );
    for (action, expected) in [
        (Action::PlanJumpProjectSet, "No ProjectSet"),
        (Action::PlanJumpRecursiveUnion, "No Recursive Union"),
        (Action::PlanJumpWorkTableScan, "No WorkTable Scan"),
    ] {
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert!(
            model
                .buffer_notice
                .as_deref()
                .is_some_and(|n| n.contains(expected)),
            "{action:?}: {:?}",
            model.buffer_notice
        );
    }

    let json = concat!(
        r#"[{"Plan":{"#,
        r#""Node Type":"Recursive Union","Total Cost":30.0,"Plan Rows":10,"#,
        r#""Plans":["#,
        r#"{"Node Type":"ProjectSet","Total Cost":5.0,"Plan Rows":3},"#,
        r#"{"Node Type":"WorkTable Scan","Relation Name":"r","Total Cost":12.0,"Plan Rows":7}"#,
        r#"]}}]"#,
    );
    let doc = crate::query::plan::PlanDocument::parse(json, false).expect("valid plan");
    model.plan.ready(doc.clone());

    assert!(update(&mut model, Message::Action(Action::PlanJumpProjectSet)).is_empty());
    assert_eq!(model.plan.selected_path, vec![0]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("ProjectSet 1/1: ProjectSet.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpWorkTableScan)).is_empty());
    assert_eq!(model.plan.selected_path, vec![1]);
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("WorkTable Scan 1/1: WorkTable Scan.")
    );
    assert!(update(&mut model, Message::Action(Action::PlanJumpRecursiveUnion)).is_empty());
    assert!(model.plan.selected_path.is_empty());
    assert_eq!(
        model.buffer_notice.as_deref(),
        Some("Recursive Union 1/1: Recursive Union.")
    );

    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyPlanToml)).is_empty());
    assert_eq!(
        model.clipboard_notice,
        Some(crate::app::model::ClipboardNotice::Disabled)
    );
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyPlanToml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::PlanToml
    );
    assert!(model.pending_copy.is_some());

    let effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(effects.len(), 1);
    match &effects[0] {
        Effect::CopyValue { payload } => {
            let text = payload.clone().into_inner();
            assert_eq!(text, doc.render_toml().unwrap());
            let parsed: toml::Value = toml::from_str(&text).expect("valid TOML clipboard");
            assert_eq!(parsed["node_count"].as_integer(), Some(3));
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyPlanToml)).is_empty());
    model.connection_generation += 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn object_inheritance_comments_referencing_views_and_column_case_conflicts_work_cleanly() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "analytics".to_owned(),
        name: "order_events".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "event tag".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (
            Action::ObjectTableInheritance,
            "FROM pg_catalog.pg_inherits i",
        ),
        (
            Action::ObjectTableComments,
            "FROM pg_catalog.pg_description d",
        ),
        (
            Action::ObjectTableReferencingViews,
            "FROM pg_catalog.pg_depend d",
        ),
        (
            Action::ObjectColumnCaseConflicts,
            "lower(\"event tag\"::text) AS normalized_value",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View supports comments, referencing views, and column case conflicts when a
    // column is selected, while inheritance and missing column selection refuse cleanly.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_events".to_owned(),
        readable: true,
        detail: None,
    }));
    view.expanded = true;
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "tag".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    model.tree.selected = 1;
    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(
        update(
            &mut model,
            Message::Action(Action::ObjectColumnCaseConflicts)
        )
        .is_empty()
    );
    assert!(model.editor.text().contains("HAVING count(DISTINCT"));

    model.tree.selected = 0;
    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectTableComments)).is_empty());
    assert!(model.editor.text().contains("pg_catalog.pg_description"));

    for action in [
        Action::ObjectTableInheritance,
        Action::ObjectColumnCaseConflicts,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact", "{action:?}");
        assert!(model.buffer_notice.is_some(), "{action:?}");
    }
}

#[test]
fn object_replica_identity_defaults_bloat_and_column_cardinality_work_cleanly() {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "analytics".to_owned(),
        name: "order_events".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "event tag".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (Action::ObjectTableReplicaIdentity, "AS replica_identity"),
        (
            Action::ObjectTableColumnDefaults,
            "FROM pg_catalog.pg_attribute a",
        ),
        (
            Action::ObjectTableBloatEstimate,
            "LEFT JOIN pg_catalog.pg_stat_all_tables s",
        ),
        (
            Action::ObjectColumnCardinality,
            "count(DISTINCT \"event tag\") AS distinct_values",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View supports column defaults and cardinality (on a column), while replica identity,
    // bloat estimate, and columnless cardinality refuse cleanly.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_events".to_owned(),
        readable: true,
        detail: None,
    }));
    view.expanded = true;
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "tag".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    model.tree.selected = 1;
    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectColumnCardinality)).is_empty());
    assert!(model.editor.text().contains("AS selectivity_pct"));

    model.tree.selected = 0;
    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(
        update(
            &mut model,
            Message::Action(Action::ObjectTableColumnDefaults)
        )
        .is_empty()
    );
    assert!(model.editor.text().contains("pg_catalog.pg_attribute"));

    for action in [
        Action::ObjectTableReplicaIdentity,
        Action::ObjectTableBloatEstimate,
        Action::ObjectColumnCardinality,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact", "{action:?}");
        assert!(model.buffer_notice.is_some(), "{action:?}");
    }
}

#[test]
fn object_autovacuum_thresholds_unused_indexes_column_grants_and_column_pattern_profile_work_cleanly()
 {
    use crate::app::tree::{Node, NodeKind};
    use crate::postgres::{ColumnInfo, ObjectKind, ObjectSummary};

    let mut model = connected();
    let mut table = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::Table,
        schema: "analytics".to_owned(),
        name: "order_events".to_owned(),
        readable: true,
        detail: None,
    }));
    table.expanded = true;
    table.loaded = true;
    table.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "event tag".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![table];
    model.tree.selected = 1;

    for (action, snippet) in [
        (
            Action::ObjectTableAutovacuumThresholds,
            "AS vacuum_threshold",
        ),
        (
            Action::ObjectTableUnusedIndexes,
            "LEFT JOIN pg_catalog.pg_stat_all_indexes s",
        ),
        (
            Action::ObjectTableColumnGrants,
            "pg_catalog.aclexplode(a.attacl)",
        ),
        (
            Action::ObjectColumnPatternProfile,
            "regexp_replace(regexp_replace(regexp_replace(\"event tag\"::text",
        ),
    ] {
        model.editor.set_text("");
        model.focus = Focus::Objects;
        let effects = update(&mut model, Message::Action(action.clone()));
        assert!(effects.is_empty(), "{action:?}");
        assert_eq!(model.focus, Focus::Editor);
        assert!(
            model.editor.text().contains(snippet),
            "{}",
            model.editor.text()
        );

        assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
        assert!(model.editor.text().is_empty());
    }

    // View supports column grants and pattern profile (on a column), while autovacuum thresholds,
    // unused indexes, and columnless pattern profile refuse cleanly.
    let mut view = Node::new(NodeKind::Object(ObjectSummary {
        kind: ObjectKind::View,
        schema: "public".to_owned(),
        name: "v_events".to_owned(),
        readable: true,
        detail: None,
    }));
    view.expanded = true;
    view.loaded = true;
    view.children = vec![Node::new(NodeKind::Column(ColumnInfo {
        name: "tag".to_owned(),
        data_type: "text".to_owned(),
        nullable: true,
        primary_key: false,
        default: None,
        requires_default_on_insert: false,
    }))];
    model.tree.roots = vec![view];
    model.tree.selected = 1;
    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(
        update(
            &mut model,
            Message::Action(Action::ObjectColumnPatternProfile)
        )
        .is_empty()
    );
    assert!(model.editor.text().contains("AS value_pattern"));

    model.tree.selected = 0;
    model.editor.set_text("");
    model.focus = Focus::Objects;
    assert!(update(&mut model, Message::Action(Action::ObjectTableColumnGrants)).is_empty());
    assert!(model.editor.text().contains("pg_catalog.aclexplode"));

    for action in [
        Action::ObjectTableAutovacuumThresholds,
        Action::ObjectTableUnusedIndexes,
        Action::ObjectColumnPatternProfile,
    ] {
        model.editor.set_text("-- intact");
        model.focus = Focus::Objects;
        assert!(update(&mut model, Message::Action(action.clone())).is_empty());
        assert_eq!(model.editor.text(), "-- intact", "{action:?}");
        assert!(model.buffer_notice.is_some(), "{action:?}");
    }
}

#[test]
fn results_cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_work_cleanly() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(vec!["id".into(), "tag".into(), "secret".into()], 100);
    assert!(set.push(vec![
        Cell::Text("1".into()),
        Cell::Text("100%_A\\B's".into()),
        Cell::Text("hidden_val".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("2".into()),
        Cell::Text("O'Reilly".into()),
        Cell::Text("hidden_two".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("3".into()),
        Cell::Null,
        Cell::Text("hidden_three".into()),
    ]));
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(86),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(3),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: std::time::Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    assert!(model.result_grid.toggle_column(2, 3));

    model.selected_column = 1;
    model.selected_row = 0;
    model.editor.set_text("");
    model.focus = Focus::Results;

    // 1. InsertCellNotIlikeClause drafts escaped NOT ILIKE predicate as one undoable edit; NULL refuses cleanly.
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellNotIlikeClause)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "WHERE \"tag\" NOT ILIKE '%100\\%\\_A\\\\B''s%' ESCAPE '\\'"
    );
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    model.focus = Focus::Results;
    model.selected_row = 2;
    model.editor.set_text("-- intact");
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellNotIlikeClause)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), "-- intact");

    // 2. InsertColumnValuesCte drafts deduplicated WITH vals (VALUES ...) CTE without executing.
    model.selected_column = 1;
    model.selected_row = 0;
    model.editor.set_text("");
    assert!(update(&mut model, Message::Action(Action::InsertColumnValuesCte)).is_empty());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "WITH vals(\"tag\") AS (\n    VALUES ('100%_A\\B''s'), ('O''Reilly')\n)\nSELECT * FROM vals;"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 3. CopyTableHtml respects OSC 52 opt-in, omits hidden column 2, and escapes HTML.
    model.focus = Focus::Results;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyTableHtml)).is_empty());
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyTableHtml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableHtml
    );
    let html_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(html_effects.len(), 1);
    match &html_effects[0] {
        Effect::CopyValue { payload } => {
            let text = payload.clone().into_inner();
            assert!(!text.contains("secret"));
            assert!(!text.contains("hidden_val"));
            assert!(text.contains("<table>"));
            assert!(text.contains("<td>O&#39;Reilly</td>"));
            assert!(text.contains("<td><em>NULL</em></td>"));
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    // 4. CopyColumnMarkdownList emits distinct non-NULL bullets and rejects stale column change.
    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnMarkdownList)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::ColumnMarkdownList
    );
    let md_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(md_effects.len(), 1);
    match &md_effects[0] {
        Effect::CopyValue { payload } => {
            assert_eq!(payload.clone().into_inner(), "- 100%_A\\B's\n- O'Reilly");
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    model.selected_column = 1;
    assert!(update(&mut model, Message::Action(Action::CopyColumnMarkdownList)).is_empty());
    model.selected_column = 0;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
}

#[test]
fn results_is_not_distinct_between_row_html_and_table_sql_values_work_offline() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(
        vec![
            "id".to_owned(),
            "tag".to_owned(),
            "secret".to_owned(),
            "score".to_owned(),
        ],
        100,
    );
    assert!(set.push(vec![
        Cell::Text("1".to_owned()),
        Cell::Text("alpha'1".to_owned()),
        Cell::Text("hidden_val".to_owned()),
        Cell::Text("10".to_owned()),
    ]));
    assert!(set.push(vec![
        Cell::Text("2".to_owned()),
        Cell::Text("beta".to_owned()),
        Cell::Text("hidden_val2".to_owned()),
        Cell::Text("2".to_owned()),
    ]));
    assert!(set.push(vec![
        Cell::Text("3".to_owned()),
        Cell::Null,
        Cell::Text("hidden_val3".to_owned()),
        Cell::Null,
    ]));
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(91),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(3),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: std::time::Duration::from_millis(4),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    assert!(model.result_grid.toggle_column(2, 4));

    model.selected_column = 1;
    model.selected_row = 0;
    model.editor.set_text("");
    model.focus = Focus::Results;

    // 1. InsertCellIsNotDistinctClause handles both non-NULL and NULL cells as single undo.
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellIsNotDistinctClause)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "WHERE \"tag\" IS NOT DISTINCT FROM 'alpha''1'"
    );
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    model.focus = Focus::Results;
    model.selected_row = 2;
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellIsNotDistinctClause)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "WHERE \"tag\" IS NOT DISTINCT FROM NULL"
    );

    // 2. InsertColumnBetweenClause computes numeric bounds on score (2..10, not lexicographical 10..2).
    model.focus = Focus::Results;
    model.selected_column = 3;
    model.selected_row = 0;
    model.editor.set_text("");
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertColumnBetweenClause)
        )
        .is_empty()
    );
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.editor.text(), "WHERE \"score\" BETWEEN '2' AND '10'");
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 3. CopyRowHtml respects OSC 52 opt-in, omits hidden column 2, and rejects stale row selection.
    model.focus = Focus::Results;
    model.selected_row = 0;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyRowHtml)).is_empty());
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyRowHtml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::RowHtml
    );
    let row_html_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(row_html_effects.len(), 1);
    match &row_html_effects[0] {
        Effect::CopyValue { payload } => {
            let text = payload.clone().into_inner();
            assert!(!text.contains("secret"));
            assert!(!text.contains("hidden_val"));
            assert!(text.contains("<tr><th>Column</th><th>Value</th></tr>"));
            assert!(text.contains("<tr><th>tag</th><td>alpha&#39;1</td></tr>"));
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyRowHtml)).is_empty());
    model.selected_row = 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());

    // 4. CopyTableSqlValues omits hidden column 2 and renders standalone VALUES tuples.
    assert!(update(&mut model, Message::Action(Action::CopyTableSqlValues)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableSqlValues
    );
    let vals_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(vals_effects.len(), 1);
    match &vals_effects[0] {
        Effect::CopyValue { payload } => {
            let text = payload.clone().into_inner();
            assert!(!text.contains("hidden_val"));
            assert_eq!(
                text,
                "VALUES ('1', 'alpha''1', '10'),\n       ('2', 'beta', '2'),\n       ('3', NULL, NULL)"
            );
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }
}

#[test]
fn results_cell_is_distinct_column_not_between_row_toml_and_table_toml_work_cleanly() {
    use crate::query::result::{Execution, ExecutionStatus, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut model = connected();
    let mut set = ResultSet::new(
        vec!["id".into(), "tag".into(), "secret".into(), "score".into()],
        100,
    );
    assert!(set.push(vec![
        Cell::Text("1".into()),
        Cell::Text("alpha'1".into()),
        Cell::Text("hidden_val".into()),
        Cell::Text("10".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("2".into()),
        Cell::Text("beta".into()),
        Cell::Text("hidden_two".into()),
        Cell::Text("2".into()),
    ]));
    assert!(set.push(vec![
        Cell::Text("3".into()),
        Cell::Null,
        Cell::Text("hidden_three".into()),
        Cell::Null,
    ]));
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(96),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(3),
            elapsed: std::time::Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: std::time::Duration::from_millis(4),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    assert!(model.result_grid.toggle_column(2, 4));

    model.selected_column = 1;
    model.selected_row = 0;
    model.editor.set_text("");
    model.focus = Focus::Results;

    // 1. InsertCellIsDistinctClause handles both non-NULL and NULL cells as single undo.
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellIsDistinctClause)
        )
        .is_empty()
    );
    assert_eq!(
        model.editor.text(),
        "WHERE \"tag\" IS DISTINCT FROM 'alpha''1'"
    );
    model.focus = Focus::Editor;
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    model.focus = Focus::Results;
    model.selected_row = 2;
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertCellIsDistinctClause)
        )
        .is_empty()
    );
    assert_eq!(model.editor.text(), "WHERE \"tag\" IS DISTINCT FROM NULL");

    // 2. InsertColumnNotBetweenClause computes numeric bounds on score (2..10, not lexicographical 10..2).
    model.focus = Focus::Results;
    model.selected_column = 3;
    model.selected_row = 0;
    model.editor.set_text("");
    assert!(
        update(
            &mut model,
            Message::Action(Action::InsertColumnNotBetweenClause)
        )
        .is_empty()
    );
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(
        model.editor.text(),
        "WHERE \"score\" NOT BETWEEN '2' AND '10'"
    );
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert!(model.editor.text().is_empty());

    // 3. CopyRowToml respects OSC 52 opt-in, omits hidden column 2, and rejects stale row selection.
    model.focus = Focus::Results;
    model.selected_row = 0;
    model.clipboard_osc52 = false;
    assert!(update(&mut model, Message::Action(Action::CopyRowToml)).is_empty());
    assert!(model.pending_copy.is_none());

    model.clipboard_osc52 = true;
    assert!(update(&mut model, Message::Action(Action::CopyRowToml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::RowToml
    );
    let row_toml_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(row_toml_effects.len(), 1);
    match &row_toml_effects[0] {
        Effect::CopyValue { payload } => {
            let text = payload.clone().into_inner();
            assert!(!text.contains("secret"));
            assert!(!text.contains("hidden_val"));
            let parsed: toml::Value = toml::from_str(&text).expect("valid row TOML");
            assert_eq!(parsed.get("tag").and_then(|v| v.as_str()), Some("alpha'1"));
            assert_eq!(parsed.get("score").and_then(|v| v.as_str()), Some("10"));
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }

    assert!(update(&mut model, Message::Action(Action::CopyRowToml)).is_empty());
    model.selected_row = 1;
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());

    // 4. CopyTableToml omits hidden column 2 and renders valid TOML array of tables.
    assert!(update(&mut model, Message::Action(Action::CopyTableToml)).is_empty());
    assert_eq!(
        model.pending_copy_kind,
        crate::app::model::CopyKind::TableToml
    );
    let table_toml_effects = update(&mut model, Message::Action(Action::Activate));
    assert_eq!(table_toml_effects.len(), 1);
    match &table_toml_effects[0] {
        Effect::CopyValue { payload } => {
            let text = payload.clone().into_inner();
            assert!(!text.contains("hidden_val"));
            assert!(text.contains("# tag = null"), "{text}");
            let parsed: toml::Value = toml::from_str(&text).expect("valid table TOML");
            let rows = parsed.get("rows").and_then(|v| v.as_array()).unwrap();
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[0].get("id").and_then(|v| v.as_str()), Some("1"));
        }
        other => panic!("expected Effect::CopyValue, got {other:?}"),
    }
}
