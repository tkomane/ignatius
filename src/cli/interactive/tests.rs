use super::*;
use crate::query::result::ExecutionStatus;

fn model_with_observed_completion(sql: &str, explicit: bool) -> Model {
    use crate::app::completion::CatalogStatus;
    use crate::query::completion::{
        CatalogColumn, CatalogRelation, CompletionCatalog, EffectiveNamespace, NamespaceRelation,
    };

    let mut model = Model::new(10);
    model.size = (120, 32);
    model.editor.set_text(sql);
    let relation = CatalogRelation {
        schema: "public".into(),
        name: "orders".into(),
        columns: vec![CatalogColumn {
            name: "order_count".into(),
            data_type: "bigint".into(),
        }],
    };
    model.completion.catalog = CatalogStatus::Ready {
        catalog: CompletionCatalog {
            objects: Vec::new(),
            relations: vec![relation.clone()],
            ..CompletionCatalog::default()
        },
        loaded_at: "fixture".into(),
    };
    model.completion.observe_namespace_for(1);
    assert!(
        model.completion.accept_namespace(
            1,
            0,
            EffectiveNamespace {
                declared_path: "public".into(),
                relations: [(
                    "orders".into(),
                    Some(NamespaceRelation {
                        relation,
                        selectable_columns: ["order_count".into()].into(),
                    }),
                )]
                .into(),
            },
        )
    );
    let candidates = model.completion.candidates_at(sql, model.editor.cursor());
    let mut menu = crate::app::completion::CompletionMenu::new(candidates, explicit);
    if let Some(position) = menu
        .result
        .candidates
        .iter()
        .position(|candidate| candidate.label == "order_count")
    {
        menu.selected = position;
    }
    model.completion.menu = Some(menu);
    model
}

#[test]
fn namespace_epoch_refresh_requires_another_enter_for_a_changed_completion() {
    use crate::app::Action;

    let sql = "SELECT * FROM orders WHERE ord";
    let mut model = model_with_observed_completion(sql, true);
    assert_eq!(
        model
            .completion
            .menu
            .as_ref()
            .and_then(|menu| menu.selected_candidate())
            .map(|candidate| candidate.label.as_str()),
        Some("order_count")
    );

    let enter = Message::Action(Action::Activate);
    assert!(update_epoch_before_input(&mut model, 1, &enter));
    let changed = model
        .completion
        .menu
        .as_ref()
        .and_then(|menu| menu.selected_candidate())
        .expect("a keyword still matches the prefix")
        .insert_text
        .clone();
    assert_ne!(changed, "order_count");
    assert_eq!(model.editor.text(), sql);
    assert!(!update_epoch_before_input(&mut model, 1, &enter));
    update(&mut model, enter);
    assert_eq!(
        model.editor.text(),
        format!("SELECT * FROM orders WHERE {changed}")
    );
}

#[test]
fn namespace_epoch_refresh_preserves_input_when_the_popup_closes_or_stays_the_same() {
    use crate::app::Action;

    let enter = Message::Action(Action::Activate);
    let sql = "SELECT * FROM orders WHERE order_c";
    let mut closed = model_with_observed_completion(sql, false);
    assert!(update_epoch_before_input(&mut closed, 1, &enter));
    assert!(closed.completion.menu.is_none());
    assert_eq!(closed.editor.text(), sql);

    let mut typing = model_with_observed_completion(sql, false);
    assert!(!update_epoch_before_input(
        &mut typing,
        1,
        &Message::Action(Action::Insert('x')),
    ));
    assert!(typing.completion.menu.is_none());

    let mut unchanged = model_with_observed_completion("SEL", true);
    assert!(!update_epoch_before_input(&mut unchanged, 1, &enter));
    assert!(unchanged.completion.menu.is_some());
}

fn completion_candidate_click(model: &Model) -> Message {
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use crate::ui::widgets::{Region, region_at};
    use ratatui::layout::Rect;

    let (width, height) = model.size;
    let area = Rect::new(0, 0, width, height);
    let selected = model.completion.menu.as_ref().unwrap().selected;
    let (column, row) = (0..height)
        .flat_map(|row| (0..width).map(move |column| (column, row)))
        .find(|&(column, row)| {
            matches!(
                region_at(model, area, column, row),
                Some(Region::CompletionCandidate { index, .. }) if index == selected
            )
        })
        .expect("the selected completion row is visible");
    Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    }
}

#[test]
fn completion_pointer_epoch_refresh_clears_the_click_and_repaints_before_acceptance() {
    let sql = "SELECT * FROM orders WHERE ord";
    let mut model = model_with_observed_completion(sql, true);
    let click = completion_candidate_click(&model);
    assert!(update(&mut model, click.clone()).is_empty());
    assert!(model.mouse.last_click.is_some());

    assert!(update_epoch_before_input(&mut model, 1, &click));
    assert!(model.mouse.last_click.is_none());
    assert_eq!(model.editor.text(), sql);

    let fresh_click = completion_candidate_click(&model);
    assert!(!update_epoch_before_input(&mut model, 1, &fresh_click));
    assert!(update(&mut model, fresh_click).is_empty());
    assert_eq!(model.editor.text(), sql);
}

#[test]
fn completion_pointer_resize_requires_a_painted_viewport_before_selection() {
    use ratatui::layout::Size;

    let mut model = model_with_observed_completion("SEL", true);
    let click = completion_candidate_click(&model);
    update(&mut model, click.clone());
    assert!(model.mouse.last_click.is_some());

    assert!(
        reduce_input_with_size(&mut model, click.clone(), || Ok(Size::new(30, 6)))
            .unwrap()
            .is_empty()
    );
    assert_eq!(model.size, (30, 6));
    assert!(model.mouse.last_click.is_none());

    assert!(
        reduce_input_with_size(&mut model, click.clone(), || Ok(Size::new(120, 32)))
            .unwrap()
            .is_empty()
    );
    assert_eq!(model.size, (120, 32));
    assert!(model.mouse.last_click.is_none());
    assert_eq!(model.editor.text(), "SEL");

    assert!(
        reduce_input_with_size(&mut model, click, || Ok(Size::new(120, 32)))
            .unwrap()
            .is_empty()
    );
    assert!(model.mouse.last_click.is_some());
    assert_eq!(model.editor.text(), "SEL");
}

#[test]
fn palette_pointer_resize_requires_a_painted_viewport_before_selection() {
    use crate::app::Action;
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use crate::ui::widgets::{Region, region_at};
    use ratatui::layout::{Rect, Size};

    let mut model = Model::new(100);
    model.size = (70, 14);
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    let area = Rect::new(0, 0, 70, 14);
    let (column, row) = (0..area.height)
        .flat_map(|row| (0..area.width).map(move |column| (column, row)))
        .find(|&(column, row)| {
            region_at(&model, area, column, row) == Some(Region::OverlayItem { index: 1 })
        })
        .expect("a painted picker row");
    let input = |kind| Message::Mouse {
        kind,
        column,
        row,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    };
    let click = input(MouseKind::Down(MouseButton::Left));
    update(&mut model, click.clone());
    assert!(model.mouse.last_click.is_some());
    assert_eq!(model.palette.as_ref().unwrap().selected, 1);

    let mut pasted = model.clone();
    reduce_input_with_size(&mut pasted, Message::Pasted("filter".to_owned()), || {
        Ok(Size::new(30, 6))
    })
    .unwrap();
    let palette = pasted.palette.as_ref().unwrap();
    assert_eq!(pasted.size, (30, 6));
    assert!(palette.query.is_empty());
    assert_eq!(palette.selected, 1);

    reduce_input_with_size(&mut model, click.clone(), || Ok(Size::new(30, 6))).unwrap();
    reduce_input_with_size(&mut model, Message::Action(Action::Activate), || {
        Ok(Size::new(30, 6))
    })
    .unwrap();
    update(&mut model, Message::Pasted("filter".to_owned()));
    assert!(model.palette.as_ref().unwrap().query.is_empty());
    let mut restoring = model.clone();
    reduce_input_with_size(&mut restoring, Message::Action(Action::Activate), || {
        Ok(Size::new(70, 14))
    })
    .unwrap();
    assert!(restoring.palette.is_some());
    reduce_input_with_size(&mut model, input(MouseKind::ScrollDown), || {
        Ok(Size::new(70, 14))
    })
    .unwrap();
    assert_eq!(model.size, (70, 14));
    assert!(model.mouse.last_click.is_none());
    assert_eq!(model.palette.as_ref().unwrap().selected, 1);

    reduce_input_with_size(&mut model, click, || Ok(Size::new(70, 14))).unwrap();
    assert!(model.mouse.last_click.is_some());
    assert!(model.palette.is_some());
}

#[test]
fn the_header_palette_control_waits_for_the_resized_frame() {
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use ratatui::layout::Size;

    let mut model = Model::new(100);
    model.size = (36, 7);
    let click = Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column: 39,
        row: 0,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    };
    assert!(
        reduce_input_with_size(&mut model, click.clone(), || Ok(Size::new(40, 8)))
            .unwrap()
            .is_empty()
    );
    assert_eq!(model.size, (40, 8));
    assert!(model.palette.is_none());

    assert!(
        reduce_input_with_size(&mut model, click, || Ok(Size::new(40, 8)))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        model.palette.as_ref().unwrap().purpose,
        crate::app::palette::Purpose::Commands
    );
}

#[test]
fn closing_automatic_completion_repaints_the_header_before_a_click_can_open_the_palette() {
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};

    let sql = "SELECT * FROM orders WHERE order_c";
    let mut model = model_with_observed_completion(sql, false);
    let click = Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column: model.size.0 - 1,
        row: 0,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    };
    assert!(!palette_open_at_pointer(&model, &click));
    assert!(update_epoch_before_input(&mut model, 1, &click));
    assert!(model.completion.menu.is_none());
    assert!(model.palette.is_none());
    assert!(!update_epoch_before_input(&mut model, 1, &click));
    assert!(update(&mut model, click).is_empty());
    assert!(model.palette.is_some());
    assert_eq!(model.editor.text(), sql);
}

fn configured_colour_facts(is_terminal: bool) -> crate::diagnostics::doctor::TerminalFacts {
    crate::diagnostics::doctor::TerminalFacts {
        is_terminal,
        term: Some("xterm-256color".into()),
        term_program: None,
        no_color: false,
        colorterm: Some("truecolor".into()),
        size: Some((100, 30)),
        unicode: true,
        color_depth: crate::ui::theme::ColorDepth::TrueColor,
        color_depth_source: crate::ui::theme::DepthSource::Default,
        background_rgb: None,
    }
}

#[test]
fn configured_colour_bootstrap_uses_actual_loaded_config_before_depth_and_cache() {
    use crate::ui::theme::{ColorDepth, ThemeSelection, Token};
    for (selection, custom) in [("dark", ""), ("custom", "[theme]\nextends = \"dark\"\n")] {
        for (configured, expected_without_flag) in [
            ("auto", [true, false]),
            ("never", [false, false]),
            ("always", [true, true]),
        ] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("config.toml"), format!("schema_version = 1\n[ui]\ntheme = \"{selection}\"\ncolor = \"{configured}\"\n{custom}")).unwrap();
            let loaded = crate::config::load(&crate::config::Paths::rooted_at(dir.path())).unwrap();
            for (index, terminal) in [true, false].into_iter().enumerate() {
                let facts = configured_colour_facts(terminal);
                for (flag, expected) in [
                    (None, expected_without_flag[index]),
                    (Some(crate::cli::ColorChoice::Always), true),
                    (Some(crate::cli::ColorChoice::Never), false),
                    (Some(crate::cli::ColorChoice::Auto), terminal),
                ] {
                    let initial = crate::cli::resolve_presentation(
                        &crate::cli::GlobalArgs {
                            color: flag,
                            ..Default::default()
                        },
                        &facts,
                    );
                    let (presentation, depth) = configured_presentation(&loaded, &initial, &facts);
                    let theme = loaded.themes.selected_theme(presentation.color, depth);
                    assert_eq!(
                        theme.color, expected,
                        "{selection}/{configured}/{flag:?}/terminal={terminal}"
                    );
                    assert_eq!(
                        theme.selection(),
                        if selection == "custom" {
                            ThemeSelection::Custom
                        } else {
                            ThemeSelection::Dark
                        }
                    );
                    assert_eq!(
                        depth,
                        if expected {
                            ColorDepth::TrueColor
                        } else {
                            ColorDepth::None
                        }
                    );
                    assert_eq!(theme.color(Token::Text).is_some(), expected);
                    assert_eq!(presentation.glyphs, initial.glyphs);
                    assert_eq!(presentation.glyph_override, initial.glyph_override);
                    assert_eq!(presentation.unicode_capable, initial.unicode_capable);
                    assert_eq!(presentation.verbose, initial.verbose);
                }
            }
        }
    }
}

#[test]
fn configured_colour_absolute_off_routes_win_without_mutating_facts() {
    use crate::config::ColorMode;
    for configured in [ColorMode::Auto, ColorMode::Always, ColorMode::Never] {
        for flag in [
            None,
            Some(crate::cli::ColorChoice::Always),
            Some(crate::cli::ColorChoice::Never),
            Some(crate::cli::ColorChoice::Auto),
        ] {
            for route in ["plain", "no_color", "dumb"] {
                let mut facts = configured_colour_facts(true);
                facts.no_color = route == "no_color";
                if route == "dumb" {
                    facts.term = Some("dumb".into());
                }
                let before = facts.clone();
                let initial = crate::cli::resolve_presentation(
                    &crate::cli::GlobalArgs {
                        color: flag,
                        plain: route == "plain",
                        ..Default::default()
                    },
                    &facts,
                );
                let presentation = initial.with_configured_color(configured, &facts);
                assert!(!presentation.color, "{configured:?}/{flag:?}/{route}");
                let (depth, source) = crate::cli::resolve_depth(
                    Some(crate::config::ColorDepthChoice::TrueColor),
                    crate::config::ColorDepthChoice::TrueColor,
                    presentation.color,
                    &facts,
                );
                assert_eq!(depth, crate::ui::theme::ColorDepth::None);
                assert_eq!(source, crate::ui::theme::DepthSource::ForcedOff);
                assert_eq!(facts.no_color, before.no_color);
                assert_eq!(facts.term, before.term);
                assert_eq!(facts.is_terminal, before.is_terminal);
            }
        }
    }
}

#[test]
fn configured_colour_builtin_never_is_honoured_by_the_real_bootstrap_seam() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("config.toml"),
        "schema_version = 1\n[ui]\ntheme = \"dark\"\ncolor = \"never\"\n",
    )
    .unwrap();
    let loaded = crate::config::load(&crate::config::Paths::rooted_at(dir.path())).unwrap();
    let facts = configured_colour_facts(true);
    let initial = crate::cli::resolve_presentation(&crate::cli::GlobalArgs::default(), &facts);
    let (presentation, depth) = configured_presentation(&loaded, &initial, &facts);
    assert!(!presentation.color);
    assert_eq!(depth, crate::ui::theme::ColorDepth::None);
}

#[test]
fn w10_actual_streaming_sink_does_not_count_rejected_insert_rows() {
    use crate::cli::output::{Format, OutputOptions, StreamWriter};
    use crate::postgres::StreamEvent;
    use crate::query::value::Cell;
    let mut wrong_counts = Vec::new();
    for prefix in [0, 1] {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("runtime.sql");
        let mut export = crate::query::export::Export::create(&destination, false).unwrap();
        let mut writer = StreamWriter::new(OutputOptions {
            format: Format::Insert,
            insert_table: Some("snapshot".into()),
            ..OutputOptions::default()
        })
        .unwrap();
        write_export_event(
            &mut export,
            &mut writer,
            StreamEvent::Columns(vec!["value".into()]),
        )
        .unwrap();
        if prefix == 1 {
            write_export_event(
                &mut export,
                &mut writer,
                StreamEvent::Row(vec![Cell::Text("synthetic-prefix".into())]),
            )
            .unwrap();
        }
        assert_eq!(writer.rows(), prefix);
        assert_eq!(export.rows(), prefix);
        let error = write_export_event(
            &mut export,
            &mut writer,
            StreamEvent::Row(vec![Cell::Text("synthetic\0rejected".into())]),
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(writer.rows(), prefix);
        if export.rows() != prefix {
            wrong_counts.push((prefix, export.rows()));
        }
        let abandoned = export.abandon();
        let expected = "INSERT INTO \"snapshot\" (\"value\") VALUES (E'synthetic-prefix');\n"
            .repeat(usize::try_from(prefix).unwrap());
        assert_eq!(
            std::fs::read_to_string(&abandoned.partial).unwrap(),
            expected
        );
        assert!(!destination.exists());
    }
    assert!(
        wrong_counts.is_empty(),
        "rejected runtime rows counted after (accepted-prefix, observed-count): {wrong_counts:?}"
    );
}

#[test]
fn w10_actual_streaming_sink_column_validation_failure_keeps_zero_counts() {
    use crate::cli::output::{Format, OutputOptions, StreamWriter};
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("columns.sql");
    let mut export = crate::query::export::Export::create(&destination, false).unwrap();
    let mut writer = StreamWriter::new(OutputOptions {
        format: Format::Insert,
        insert_table: Some("snapshot".into()),
        ..OutputOptions::default()
    })
    .unwrap();
    let result = write_export_event(
        &mut export,
        &mut writer,
        crate::postgres::StreamEvent::Columns(vec!["same".into(), "same".into()]),
    );
    assert!(result.is_err());
    assert_eq!(writer.rows(), 0);
    assert_eq!(export.rows(), 0);
    let abandoned = export.abandon();
    assert!(std::fs::read(&abandoned.partial).unwrap().is_empty());
    assert!(!destination.exists());
}

#[test]
fn runtime_geometry_first_frame_synchronizes_model_with_the_actual_buffer() {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 8))
        .expect("owned in-memory terminal");
    let mut model = Model::new(100);
    assert_eq!(model.size, (80, 24), "reproduce the initial model default");
    draw(&mut terminal, &mut model, &Keymap::new()).expect("first actual frame");
    assert_eq!(model.size, (40, 8));
    assert_eq!(
        terminal.backend().buffer().area,
        ratatui::layout::Rect::new(0, 0, 40, 8)
    );
}

#[test]
fn runtime_geometry_idle_tick_recovers_a_missed_resize_after_queued_input() {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 32))
        .expect("owned in-memory terminal");
    let mut model = Model::new(100);
    model.mouse_enabled = true;
    model.editor.set_text("SELECT 1;");
    model.editor.set_cursor(7);
    let draft = model.editor_submission(None);
    let keymap = Keymap::new();
    let (send, mut messages) = mpsc::unbounded_channel();
    draw(&mut terminal, &mut model, &keymap).unwrap();
    let initial_frame = terminal.get_frame().count();

    refresh_idle_frame(&mut terminal, &mut model, &keymap, &messages, false).unwrap();
    assert_eq!(terminal.get_frame().count(), initial_frame);

    terminal.backend_mut().resize(40, 8);
    send.send(Message::Action(crate::app::Action::Activate))
        .unwrap();
    refresh_idle_frame(&mut terminal, &mut model, &keymap, &messages, false).unwrap();
    assert_eq!(model.size, (120, 32));
    assert_eq!(terminal.get_frame().count(), initial_frame);
    assert!(matches!(
        messages.try_recv(),
        Ok(Message::Action(crate::app::Action::Activate))
    ));

    refresh_idle_frame(&mut terminal, &mut model, &keymap, &messages, false).unwrap();
    assert_eq!(model.size, (40, 8));
    assert_eq!(terminal.get_frame().count(), initial_frame + 1);
    let frame = layout::buffer_to_string(terminal.backend().buffer());
    assert!(frame.contains("[Menu]"), "{frame}");
    assert_eq!(model.editor_submission(None), draft);
    assert_eq!(model.editor.text(), "SELECT 1;");
    assert_eq!(model.editor.cursor(), 7);

    refresh_idle_frame(&mut terminal, &mut model, &keymap, &messages, true).unwrap();
    assert_eq!(terminal.get_frame().count(), initial_frame + 2);
}

#[test]
fn runtime_geometry_keeps_guided_arguments_until_the_restored_frame_is_painted() {
    use crate::app::Action;

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 8))
        .expect("owned in-memory terminal");
    let mut model = Model::new(100);
    model.editor.set_text(r"\watch 3;");
    let keymap = Keymap::new();
    draw(&mut terminal, &mut model, &keymap).expect("draw initial editor");
    reduce_terminal_input(
        &terminal,
        &mut model,
        Message::Action(Action::EditPsqlArguments),
    )
    .unwrap();
    reduce_terminal_input(&terminal, &mut model, Message::Action(Action::Insert('1'))).unwrap();
    reduce_terminal_input(&terminal, &mut model, Message::Pasted("7".into())).unwrap();
    let source = model.editor_submission(None);
    assert_eq!(model.editor.text(), r"\watch 3;");
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "17");
    draw(&mut terminal, &mut model, &keymap).expect("draw guided field");
    let field_frame = layout::buffer_to_string(terminal.backend().buffer());
    assert!(field_frame.contains("Edit arguments"), "{field_frame}");
    assert!(field_frame.contains("Value: 17"), "{field_frame}");

    terminal.backend_mut().resize(36, 7);
    for message in [
        Message::Action(Action::Insert('9')),
        Message::Pasted("8".into()),
        Message::Action(Action::Backspace),
        Message::Action(Action::Activate),
    ] {
        assert!(
            reduce_terminal_input(&terminal, &mut model, message)
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(model.size, (36, 7));
    assert_eq!(model.editor_submission(None), source);
    assert_eq!(model.editor.text(), r"\watch 3;");
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "17");
    draw(&mut terminal, &mut model, &keymap).expect("draw compact warning");
    let compact_frame = layout::buffer_to_string(terminal.backend().buffer());
    assert!(
        compact_frame.contains("Terminal too small"),
        "{compact_frame}"
    );
    assert!(!compact_frame.contains("Edit arguments"), "{compact_frame}");

    terminal.backend_mut().resize(40, 8);
    let effects =
        reduce_terminal_input(&terminal, &mut model, Message::Action(Action::Activate)).unwrap();
    assert!(effects.is_empty());
    assert_eq!(model.editor_submission(None), source);
    assert_eq!(model.editor.text(), r"\watch 3;");
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "17");
    draw(&mut terminal, &mut model, &keymap).expect("restore guided field");
    let restored_frame = layout::buffer_to_string(terminal.backend().buffer());
    assert!(
        restored_frame.contains("Edit arguments"),
        "{restored_frame}"
    );
    assert!(restored_frame.contains("Value: 17"), "{restored_frame}");
    assert!(restored_frame.contains("Apply"), "{restored_frame}");

    let effects =
        reduce_terminal_input(&terminal, &mut model, Message::Action(Action::Activate)).unwrap();
    assert!(effects.is_empty());
    assert_eq!(model.editor.text(), r"\watch 17;");
    assert_ne!(model.editor_submission(None), source);
    assert!(model.name_prompt.is_none());
}

#[test]
fn runtime_geometry_save_requires_a_painted_field_before_pointer_confirmation() {
    use crate::app::Action;
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use ratatui::layout::Rect;

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 8))
        .expect("owned in-memory terminal");
    let mut model = Model::new(100);
    model.mouse_enabled = true;
    model.editor.set_text("SELECT 1;");
    update(&mut model, Message::Action(Action::SaveQuery));
    reduce_terminal_input(&terminal, &mut model, Message::Pasted("ops/monthly".into())).unwrap();
    let keymap = Keymap::new();
    draw(&mut terminal, &mut model, &keymap).unwrap();
    let (save, _) = crate::ui::widgets::overlays::name_prompt_buttons(
        model.name_prompt.as_ref().unwrap(),
        &model.presentation,
        Rect::new(0, 0, 40, 8),
        model.mouse_enabled,
    )
    .unwrap();
    let click = Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column: save.x,
        row: save.y,
        modifiers: MouseModifiers::default(),
        observed_at: None,
    };

    terminal.backend_mut().resize(24, 2);
    assert!(
        reduce_terminal_input(&terminal, &mut model, Message::Pasted("hidden".into()))
            .unwrap()
            .is_empty()
    );
    assert_eq!(model.size, (24, 2));
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "ops/monthly");
    draw(&mut terminal, &mut model, &keymap).unwrap();
    let frame = layout::buffer_to_string(terminal.backend().buffer());
    assert!(!frame.contains("[Save]"), "{frame}");

    terminal.backend_mut().resize(40, 8);
    assert!(
        reduce_terminal_input(&terminal, &mut model, click.clone())
            .unwrap()
            .is_empty()
    );
    assert_eq!(model.size, (40, 8));
    draw(&mut terminal, &mut model, &keymap).unwrap();
    let frame = layout::buffer_to_string(terminal.backend().buffer());
    assert!(
        frame.contains("[Save]") && frame.contains("ops/monthly"),
        "{frame}"
    );
    assert!(matches!(
        reduce_terminal_input(&terminal, &mut model, click).unwrap().as_slice(),
        [Effect::SaveQuery { name, sql, .. }] if name == "ops/monthly" && sql == "SELECT 1;"
    ));
}

#[test]
fn runtime_geometry_save_waits_for_the_current_field_before_placing_the_caret() {
    use crate::app::Action;
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use ratatui::layout::Size;

    let mut model = Model::new(100);
    model.size = (40, 8);
    model.editor.set_text("SELECT 1;");
    model.mouse_enabled = true;
    update(&mut model, Message::Action(Action::SaveQuery));
    update(&mut model, Message::Pasted("ops/audt".into()));
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 8)).unwrap();
    draw(&mut terminal, &mut model, &Keymap::new()).unwrap();
    let screen = layout::buffer_to_string(terminal.backend().buffer());
    let (row, line) = screen
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("ops/audt"))
        .unwrap();
    let column = line[..line.find("ops/audt").unwrap()].chars().count() + "ops/aud".len();
    let click = Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column: u16::try_from(column).unwrap(),
        row: u16::try_from(row).unwrap(),
        modifiers: MouseModifiers::default(),
        observed_at: None,
    };
    for size in [Size::new(24, 2), Size::new(40, 8)] {
        assert!(
            reduce_input_with_size(&mut model, click.clone(), || Ok(size))
                .unwrap()
                .is_empty()
        );
        assert_eq!(model.name_prompt.as_ref().unwrap().field_caret(), 8);
    }

    draw(&mut terminal, &mut model, &Keymap::new()).unwrap();
    assert!(
        reduce_input_with_size(&mut model, click, || Ok(Size::new(40, 8)))
            .unwrap()
            .is_empty()
    );
    assert_eq!(model.name_prompt.as_ref().unwrap().field_caret(), 7);
    assert!(update(&mut model, Message::Action(Action::Insert('i'))).is_empty());
    assert_eq!(model.name_prompt.as_ref().unwrap().typed, "ops/audit");
    assert_eq!(model.editor.text(), "SELECT 1;");
}

#[test]
fn runtime_geometry_input_observes_backend_changes_without_a_resize_message() {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 8))
        .expect("owned in-memory terminal");
    let mut model = Model::new(100);
    assert!(
        reduce_terminal_input(
            &terminal,
            &mut model,
            Message::Action(crate::app::Action::FocusNext),
        )
        .unwrap()
        .is_empty()
    );
    assert_eq!(model.size, (40, 8));
    terminal.backend_mut().resize(60, 20);
    assert!(
        reduce_terminal_input(
            &terminal,
            &mut model,
            Message::Action(crate::app::Action::FocusNext),
        )
        .unwrap()
        .is_empty()
    );
    assert_eq!(model.size, (60, 20));
}

#[test]
fn runtime_geometry_stale_queued_resize_cannot_replace_current_backend_size() {
    let terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 8))
        .expect("owned in-memory terminal");
    let mut model = Model::new(100);
    assert!(
        reduce_terminal_input(&terminal, &mut model, Message::Resized(140, 50))
            .unwrap()
            .is_empty()
    );
    assert_eq!(model.size, (40, 8));
}

#[test]
fn runtime_geometry_size_failure_keeps_the_pending_statement_unsent() {
    let mut model = Model::new(100);
    model.pending_run = Some(crate::app::model::PendingRun {
        sql: "UPDATE synthetic_table SET value = 1;".into(),
        impact: crate::query::Impact::Write,
        typed: String::new(),
        required: String::new(),
        source: None,
    });
    let result = reduce_input_with_size(
        &mut model,
        Message::Action(crate::app::Action::Activate),
        || {
            Err(Diagnostic::new(
                DiagnosticKind::Internal,
                "size unavailable",
                "synthetic terminal",
            ))
        },
    );
    assert!(result.is_err());
    assert!(
        model.pending_run.is_some(),
        "admission must precede candidate mutation"
    );
    assert!(!model.phase.is_busy());
}

#[test]
fn runtime_geometry_recovery_actions_do_not_require_a_working_size_query() {
    for action in [
        crate::app::Action::Quit,
        crate::app::Action::Cancel,
        crate::app::Action::Dismiss,
    ] {
        let mut model = Model::new(100);
        model.pending_run = Some(crate::app::model::PendingRun {
            sql: "UPDATE synthetic_table SET value = 1;".into(),
            impact: crate::query::Impact::Write,
            typed: String::new(),
            required: String::new(),
            source: None,
        });
        let queried = std::cell::Cell::new(false);
        let effects = reduce_input_with_size(&mut model, Message::Action(action.clone()), || {
            queried.set(true);
            Err(Diagnostic::new(
                DiagnosticKind::Internal,
                "size unavailable",
                "synthetic terminal",
            ))
        })
        .expect("recovery must remain available");
        assert!(!queried.get());
        if action == crate::app::Action::Quit {
            assert!(matches!(effects.as_slice(), [Effect::Quit]));
            assert!(model.should_quit);
        } else {
            assert!(effects.is_empty());
            assert!(model.pending_run.is_none());
        }
    }
}

#[test]
fn manual_theme_runtime_action_does_not_query_geometry_or_reset_covered_offsets() {
    for help in [false, true] {
        let mut model = crate::app::Model::new(100);
        model.help_open = help;
        model.help_scroll = 9;
        model.layout_notice = Some(crate::app::model::LayoutNotice::SinglePane);
        let before = model.clone();
        let effects = reduce_input_with_size(
            &mut model,
            Message::Action(crate::app::Action::SwitchTheme),
            || panic!("theme cycling has no geometry prerequisite"),
        )
        .unwrap();
        assert!(effects.is_empty());
        if !help {
            assert_eq!(
                model.presentation.theme.selection(),
                crate::ui::theme::ThemeSelection::Paper
            );
            model.presentation.theme = before.presentation.theme.clone();
        }
        assert_eq!(format!("{model:?}"), format!("{before:?}"));
    }
}

#[test]
fn runtime_geometry_changed_input_cannot_accept_before_the_new_frame_is_painted() {
    for action in [crate::app::Action::Activate, crate::app::Action::RunBuffer] {
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 50))
            .expect("owned in-memory terminal");
        let mut model = Model::new(100);
        model.size = (40, 8);
        model.connection =
            crate::app::model::ConnectionState::Connected(Box::new(crate::postgres::SessionInfo {
                target: "sample@localhost:55432/example".into(),
                database: "example".into(),
                user: "sample".into(),
                server_version: "18.6".into(),
                backend_pid: "123".into(),
                search_path: "public".into(),
                read_only: false,
                tls: crate::postgres::TlsState::Disabled,
                environment: crate::connection::Environment::Local,
                statement_timeout: None,
                lock_timeout: None,
                idle_in_transaction_session_timeout: None,
            }));
        model.pending_plan = Some(crate::app::model::PendingPlan {
            sql: "SELECT 1;".into(),
            impact: crate::query::Impact::Read,
            typed: String::new(),
            required: String::new(),
        });
        let effects = reduce_terminal_input(&terminal, &mut model, Message::Action(action.clone()))
            .expect("observe fresh dimensions");
        assert!(
            effects.is_empty(),
            "a newly fitting review has not been painted yet"
        );
        assert!(model.pending_plan.is_some());
        assert_eq!(model.size, (140, 50));
        draw(&mut terminal, &mut model, &Keymap::new()).expect("paint fresh review");
        let effects = reduce_terminal_input(&terminal, &mut model, Message::Action(action))
            .expect("explicit confirmation after painting");
        assert!(matches!(effects.as_slice(), [Effect::Explain { .. }]));
    }
}

#[cfg(unix)]
fn wait_for_owned_signal_child(
    child: &mut std::process::Child,
) -> (std::process::ExitStatus, bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait().expect("poll only the owned signal child") {
            return (status, false);
        }
        if std::time::Instant::now() >= deadline {
            // It may have exited since try_wait; the unreaped owned child
            // cannot have its PID reused before the following wait.
            let _ = child.kill();
            let status = child.wait().expect("reap the owned signal child");
            return (status, true);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
#[test]
fn sigterm_is_registered_before_the_runtime_is_polled() {
    use std::io::{BufRead, Read, Write};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Command, Stdio};

    const CHILD: &str = "IGNATIUS_TEST_STARTUP_SIGNAL_CHILD";
    const READY: &str = "IGNATIUS_STARTUP_SIGNAL_READY";
    if std::env::var_os(CHILD).is_some() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("unpolled current-thread runtime");
        let (tx, mut rx) = mpsc::unbounded_channel();
        {
            let _entered = runtime.enter();
            let ((), termination) = prepare_terminal(&runtime, || Ok(()))
                .expect("synchronous production signal preparation");
            spawn_signal_watcher(tx, termination);
        }
        // Neither the watcher task nor the current-thread driver has run.
        writeln!(std::io::stdout(), "{READY}").expect("signal readiness marker");
        std::io::stdout()
            .flush()
            .expect("flush readiness before blocking");
        std::io::stdin()
            .read_exact(&mut [0_u8])
            .expect("parent permits the first driver poll");
        let message = runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(60), rx.recv())
                .await
                .expect("queued termination reaches the watcher")
                .expect("watcher emits a termination message")
        });
        assert_eq!(message, Message::TerminalTermination);
        return;
    }

    let mut child = Command::new(std::env::current_exe().expect("current libtest executable"))
        .args([
            "--exact",
            "cli::interactive::tests::sigterm_is_registered_before_the_runtime_is_polled",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn the one owned startup signal probe");
    let stdout = child.stdout.take().expect("child stdout");
    let stderr = child.stderr.take().expect("child stderr");
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let stdout_reader = std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stdout);
        let mut transcript = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).expect("read child stdout") == 0 {
                break;
            }
            transcript.push_str(&line);
            if line.contains(READY) {
                let _ = ready_tx.send(());
            }
        }
        transcript
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut transcript = String::new();
        std::io::BufReader::new(stderr)
            .read_to_string(&mut transcript)
            .expect("read child stderr");
        transcript
    });
    if let Err(error) = ready_rx.recv_timeout(Duration::from_secs(60)) {
        if child.try_wait().expect("poll owned child").is_none() {
            let _ = child.kill();
        }
        child.wait().expect("reap unready child");
        let stdout = stdout_reader.join().expect("join stdout reader");
        let stderr = stderr_reader.join().expect("join stderr reader");
        panic!("startup signal readiness failed: {error}; {stdout}; {stderr}");
    }
    let was_blocked = child
        .try_wait()
        .expect("poll owned child before signal")
        .is_none();
    let sent = was_blocked.then(|| {
        Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .output()
    });
    // The old implementation can already be dead, so retain its exit evidence.
    let _ = child.stdin.take().expect("child stdin").write_all(b"p");
    let (status, timed_out) = wait_for_owned_signal_child(&mut child);
    let stdout = stdout_reader.join().expect("join stdout reader");
    let stderr = stderr_reader.join().expect("join stderr reader");
    assert!(was_blocked, "child must wait for the first driver poll");
    assert!(
        sent.is_some_and(|result| result.is_ok_and(|output| output.status.success())),
        "SIGTERM must be sent successfully only to the owned child"
    );
    assert!(
        !timed_out,
        "owned child exceeded completion deadline; {stdout}; {stderr}"
    );
    assert!(
        status.success(),
        "SIGTERM before the first runtime poll must queue quit; status={status}, signal={:?}; {stdout}; {stderr}",
        status.signal()
    );
}

#[cfg(unix)]
#[test]
fn a_signal_registration_failure_never_acquires_the_terminal() {
    let acquired = std::cell::Cell::new(false);
    let error = register_then_acquire(
        || {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "synthetic signal registration denied",
            ))
        },
        || {
            acquired.set(true);
            Ok(())
        },
    )
    .expect_err("registration failure must refuse terminal acquisition");
    assert!(!acquired.get(), "no terminal mode may be taken");
    assert_eq!(error.kind, DiagnosticKind::Internal);
    assert_eq!(error.kind.exit_code(), ExitCode::Internal);
    assert_eq!(error.headline, "could not prepare signal handling");
    assert_eq!(error.attempted, "opening the interactive client");
    assert!(
        error
            .next_action
            .as_deref()
            .is_some_and(|action| action.contains("--plain"))
    );
}

#[test]
fn a_connection_switch_rejects_late_work_from_the_old_generation() {
    let generation = std::sync::atomic::AtomicU64::new(7);
    assert!(connection_generation_is_current(&generation, 7));

    generation.store(8, std::sync::atomic::Ordering::SeqCst);

    assert!(!connection_generation_is_current(&generation, 7));
    assert!(connection_generation_is_current(&generation, 8));
}

#[test]
fn a_worker_scope_is_current_only_for_its_own_request() {
    let generation = Arc::new(std::sync::atomic::AtomicU64::new(7));
    let scope = ConnectionScope {
        generation: Arc::clone(&generation),
        request: 7,
    };
    assert!(scope.is_current());

    generation.store(8, std::sync::atomic::Ordering::SeqCst);
    assert!(!scope.is_current());

    let next = ConnectionScope {
        generation,
        request: 8,
    };
    assert!(next.is_current());
}

#[test]
fn server_bound_results_carry_their_generation_into_the_envelope() {
    let wrapped = connection_message(7, Message::ConnectionLost);
    assert!(matches!(
        wrapped,
        Message::ForConnection { generation: 7, .. }
    ));
}

#[test]
fn queued_connection_failures_and_reloads_keep_their_source_generation() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    send_connection_message(
        &tx,
        7,
        Message::ConnectionFailed(Box::new(Diagnostic::new(
            DiagnosticKind::Config,
            "the selected profile does not exist",
            "resolving the selected connection",
        ))),
    );
    send_connection_message(&tx, 7, Message::Action(crate::app::Action::ReloadObjects));

    let failure = rx.try_recv().expect("queued profile failure");
    assert!(matches!(
        failure,
        Message::ForConnection { generation: 7, message }
            if matches!(*message, Message::ConnectionFailed(_))
    ));
    let reload = rx.try_recv().expect("queued initial catalogue reload");
    assert!(matches!(
        reload,
        Message::ForConnection { generation: 7, message }
            if matches!(*message, Message::Action(crate::app::Action::ReloadObjects))
    ));
    assert!(rx.try_recv().is_err(), "each outcome is queued once");
}

fn resolved_test_target(database: &str) -> Arc<ConnectionTarget> {
    Arc::new(
        crate::connection::resolve(
            Some(&format!("postgres://app@127.0.0.1/{database}")),
            &crate::connection::ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &Config::default().connection,
        )
        .expect("synthetic target resolves without connecting"),
    )
}

#[tokio::test]
async fn a_profile_resolver_waiting_for_the_target_lock_cannot_replace_a_new_target() {
    let generation = std::sync::atomic::AtomicU64::new(7);
    let slot = tokio::sync::RwLock::new(None);
    let mut held = slot.write().await;
    let mut installation = Box::pin(install_connection_target(
        &slot,
        resolved_test_target("obsolete"),
        &generation,
        7,
    ));

    // Poll the old resolver into the held lock before advancing the connection.
    // This makes the interleaving deterministic without sleeping or a database.
    std::future::poll_fn(|cx| {
        assert!(std::future::Future::poll(installation.as_mut(), cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    generation.store(8, std::sync::atomic::Ordering::SeqCst);
    let current = resolved_test_target("current");
    *held = Some(Arc::clone(&current));
    drop(held);

    assert!(!installation.await, "the old resolver is superseded");
    let installed = slot.read().await;
    assert!(
        Arc::ptr_eq(installed.as_ref().expect("current target"), &current),
        "a superseded resolver must not overwrite the current reconnect target"
    );
}

#[tokio::test]
async fn a_current_profile_resolver_installs_its_reconnect_target() {
    let generation = std::sync::atomic::AtomicU64::new(8);
    let slot = tokio::sync::RwLock::new(None);
    let target = resolved_test_target("current");

    assert!(install_connection_target(&slot, Arc::clone(&target), &generation, 8).await);
    let installed = slot.read().await;
    assert!(Arc::ptr_eq(
        installed.as_ref().expect("resolved target"),
        &target
    ));
}

/// Listening for Ctrl+C starts with the first look at the interruption. A random order
/// skips that look in about half of the rounds, so all of 64 pass only with a fixed one.
#[tokio::test]
async fn a_statement_that_is_done_at_once_still_starts_the_listening_for_ctrl_c() {
    for round in 0..64 {
        let listening = std::cell::Cell::new(false);
        let interrupted = std::future::poll_fn(|_| {
            listening.set(true);
            std::task::Poll::<()>::Pending
        });
        let result = run_until_interrupted(std::future::ready(round), interrupted, async || {
            panic!("nobody pressed Ctrl+C")
        })
        .await;
        assert_eq!(result, round);
        assert!(listening.get(), "round {round}: nobody listens for Ctrl+C");
    }
}

/// The statement ends only because the server was asked, and its own result comes back.
#[tokio::test]
async fn ctrl_c_asks_once_and_the_statement_still_gives_the_result() {
    let asked = std::cell::Cell::new(0);
    let mut looks = 0;
    let statement = std::future::poll_fn(|cx| {
        if asked.get() > 0 {
            return std::task::Poll::Ready("cancelled by the server");
        }
        cx.waker().wake_by_ref();
        std::task::Poll::Pending
    });
    let interrupted = std::future::poll_fn(|cx| {
        looks += 1;
        if looks == 3 {
            return std::task::Poll::Ready(());
        }
        cx.waker().wake_by_ref();
        std::task::Poll::Pending
    });
    let result = run_until_interrupted(statement, interrupted, async || {
        // Delivering the request takes a while.
        tokio::task::yield_now().await;
        asked.set(asked.get() + 1);
    })
    .await;
    assert_eq!(result, "cancelled by the server");
    assert_eq!(asked.get(), 1);
    assert_eq!(looks, 3);
}

/// A request that reaches the server before the statement stops nothing, and the
/// Ctrl+C is used up. The statement has to be on its way first.
#[tokio::test]
async fn ctrl_c_that_was_already_waiting_asks_after_the_statement_is_sent() {
    let events = std::cell::RefCell::new(Vec::new());
    let statement = async {
        events.borrow_mut().push("sent");
        while events.borrow().last() != Some(&"asked") {
            tokio::task::yield_now().await;
        }
        "cancelled by the server"
    };
    let result = run_until_interrupted(statement, std::future::ready(()), async || {
        events.borrow_mut().push("asked");
    })
    .await;
    assert_eq!(result, "cancelled by the server");
    assert_eq!(events.into_inner(), ["sent", "asked"]);
}

/// The server can hear a request between two statements that are sent for one. It then
/// stops nothing, and one press must still be enough.
#[tokio::test]
async fn a_request_that_stopped_nothing_is_made_again() {
    let asked = std::cell::Cell::new(0);
    let statement = async {
        while asked.get() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        "cancelled by the server"
    };
    let result = run_until_interrupted(statement, std::future::ready(()), async || {
        asked.set(asked.get() + 1);
    })
    .await;
    assert_eq!(result, "cancelled by the server");
    assert_eq!(asked.get(), 2);
}

#[tokio::test]
async fn without_ctrl_c_nothing_asks_the_server_to_cancel() {
    for looks in 0..8 {
        let statement = async {
            for _ in 0..looks {
                tokio::task::yield_now().await;
            }
            looks
        };
        let result = run_until_interrupted(statement, std::future::pending(), async || {
            panic!("nobody pressed Ctrl+C")
        })
        .await;
        assert_eq!(result, looks);
    }
}

#[test]
fn the_starter_buffer_is_useful_and_names_the_run_key() {
    let text = starter_query();
    assert!(text.contains("Ctrl+R"), "{text}");
    assert!(text.contains("SELECT"), "{text}");
    // It must be safe to run against anything, including production.
    assert!(!text.to_uppercase().contains("DROP"));
    assert!(!text.to_uppercase().contains("DELETE"));
    assert!(!text.to_uppercase().contains("UPDATE"));
    assert!(
        crate::query::split(text).len() == 1,
        "one statement, not a surprise batch"
    );
}

fn picked(profile: &str) -> ConnectionOptions {
    ConnectionOptions {
        profile: Some(profile.to_owned()),
        ..ConnectionOptions::default()
    }
}

#[tokio::test]
async fn a_picker_profile_is_resolved_by_the_existing_connection_boundary() {
    let config: Config = toml::from_str(
        "[profiles.orders-dev]\n\
         host = \"127.0.0.1\"\n\
         port = 55432\n\
         dbname = \"ignatius_demo\"\n\
         user = \"ignatius_test\"\n\
         sslmode = \"disable\"\n\
         environment = \"development\"\n\
         read-only = true\n",
    )
    .expect("profile config");

    let target = prepare_profile_target_in(&picked("orders-dev"), &config, &EnvSnapshot::default())
        .await
        .expect("resolve without opening a database");
    assert_eq!(
        target.safe_display(),
        "ignatius_test@127.0.0.1:55432/ignatius_demo"
    );
    assert_eq!(target.sslmode, crate::connection::SslMode::Disable);
    assert_eq!(
        target.environment,
        crate::connection::Environment::Development
    );
    assert!(target.read_only);
    assert!(target.password.is_none());
}

#[tokio::test]
async fn a_picker_unknown_profile_refuses_without_falling_back_to_defaults() {
    let config: Config =
        toml::from_str("[profiles.orders-dev]\nhost = \"127.0.0.1\"\n").expect("profile config");

    let error = prepare_profile_target_in(&picked("orders-prod"), &config, &EnvSnapshot::default())
        .await
        .expect_err("unknown selection must not silently use defaults");
    assert_eq!(error.kind, DiagnosticKind::Config);
    assert!(
        error
            .likely_cause
            .as_deref()
            .is_some_and(|cause| cause.contains("orders-dev")),
        "known profiles should be named: {error:?}"
    );
}

#[tokio::test]
async fn a_picker_cloud_route_keeps_the_existing_encryption_gate_before_provider_work() {
    let config: Config = toml::from_str(
        "[profiles.orders-local]\n\
         host = \"127.0.0.1\"\n\
         dbname = \"orders\"\n\
         sslmode = \"disable\"\n\
         auth = \"entra\"\n",
    )
    .expect("profile config");

    let error =
        prepare_profile_target_in(&picked("orders-local"), &config, &EnvSnapshot::default())
            .await
            .expect_err("cloud credentials may not cross an unencrypted route");
    assert!(
        error.headline.contains("encrypted") || error.headline.contains("TLS"),
        "the existing encryption gate should explain the refusal: {error:?}"
    );
    assert!(
        !format!("{error:?}").contains("az account"),
        "the provider command is not exposed by the refusal: {error:?}"
    );
}

/// What the picker connects with after a start with `target` and these flags: the
/// classification and whether the session is read-only.
async fn picked_after(
    target: Option<&str>,
    flags: ConnectionOptions,
    choice: Option<&str>,
) -> (String, bool) {
    let config: Config = toml::from_str(
        "[profiles.a]\nhost = \"db-a\"\ndbname = \"app\"\n\
         [profiles.b]\nhost = \"db-b\"\ndbname = \"app\"\nenvironment = \"staging\"\n\
         [profiles.same]\nhost = \"db-a\"\ndbname = \"app\"\nenvironment = \"test\"\n",
    )
    .expect("profile config");
    let env = EnvSnapshot::default();
    let (requested, args) =
        crate::cli::resolve_target_and_profile(target, &flags, &config).expect("the flags");
    let started = crate::connection::resolve(requested, &args, &env, &config.connection)
        .expect("the first target");
    let kept = KeptFlags::new(target, &flags, &started);
    let chosen = picked_options(choice.map(str::to_owned), Some(&kept), &config, &env);
    let target = prepare_profile_target_in(&chosen, &config, &env)
        .await
        .expect("the picked target");
    (target.environment.label(), target.read_only)
}

#[tokio::test]
async fn the_picker_keeps_the_flags_for_the_target_they_were_given_for() {
    use crate::connection::Environment;
    let flags = |profile: Option<&str>| ConnectionOptions {
        profile: profile.map(str::to_owned),
        environment: Some("production".into()),
        read_only: true,
        ..ConnectionOptions::default()
    };
    let production = (Environment::Production.label(), true);
    assert_eq!(
        picked_after(Some("@a"), flags(None), Some("a")).await,
        production
    );
    assert_eq!(
        picked_after(None, flags(Some("a")), Some("a")).await,
        production
    );
    assert_eq!(
        picked_after(Some("@b"), flags(None), Some("b")).await,
        production
    );
    assert_eq!(picked_after(None, flags(None), None).await, production);

    // Another choice speaks for itself.
    let staging = (Environment::Staging.label(), false);
    assert_eq!(
        picked_after(Some("@a"), flags(None), Some("b")).await,
        staging
    );
    let test = (Environment::Test.label(), false);
    assert_eq!(
        picked_after(Some("@a"), flags(None), Some("same")).await,
        test
    );
    let nothing = (Environment::Unclassified.label(), false);
    assert_eq!(picked_after(Some("@a"), flags(None), None).await, nothing);

    // So does the same choice where another flag led to another database.
    let elsewhere = ConnectionOptions {
        dbname: Some("other".into()),
        ..flags(None)
    };
    assert_eq!(
        picked_after(Some("@a"), elsewhere.clone(), Some("a")).await,
        nothing
    );
    assert_eq!(picked_after(None, elsewhere, None).await, nothing);
    let url = Some("postgres://db-c/app");
    assert_eq!(picked_after(url, flags(None), None).await, nothing);
}

#[test]
fn connecting_again_as_started_uses_the_same_address_and_flags() {
    use secrecy::ExposeSecret;
    let config: Config = toml::from_str("[profiles.a]\nhost = \"db-a\"\ndbname = \"app\"\n")
        .expect("profile config");
    let env = EnvSnapshot::default();
    let started_with = |target: Option<&str>, flags: &ConnectionOptions, env: &EnvSnapshot| {
        let (requested, args) =
            crate::cli::resolve_target_and_profile(target, flags, &config).expect("the flags");
        let started = crate::connection::resolve(requested, &args, env, &config.connection)
            .expect("the first target");
        (KeptFlags::new(target, flags, &started), started)
    };
    let flags = ConnectionOptions {
        environment: Some("production".into()),
        read_only: true,
        sslmode: Some("require".into()),
        statement_timeout: Some("7s".into()),
        search_path: Some("app".into()),
        ..ConnectionOptions::default()
    };
    for target in [
        Some("postgres://ada@db-c:6000/shop"),
        Some("host=db-c dbname=shop user=ada"),
        Some("@a"),
        None,
    ] {
        let (kept, started) = started_with(target, &flags, &env);
        assert_eq!(kept.names_no_server(), target.is_none(), "{target:?}");
        let again = kept.resolve_again(&config, &env).expect("the same target");
        assert_eq!(again.safe_display(), started.safe_display(), "{target:?}");
        assert_eq!(
            again.environment,
            crate::connection::Environment::Production
        );
        assert!(again.read_only);
        assert_eq!(again.sslmode, crate::connection::SslMode::Require);
        assert_eq!(again.statement_timeout, Some(Duration::from_secs(7)));
        assert_eq!(again.search_path, started.search_path);
        assert!(again.password.is_none(), "nothing supplied one: {target:?}");
    }

    // One in the address is still there, and is never shown.
    let (kept, started) = started_with(
        Some("postgres://ada:synthetic-pass@db-c/shop"),
        &ConnectionOptions::default(),
        &env,
    );
    let again = kept.resolve_again(&config, &env).expect("the same target");
    assert_eq!(
        again.password.as_ref().map(|it| it.expose_secret()),
        Some("synthetic-pass")
    );
    let shown = crate::app::connection_picker::StartedConnection::from_target(
        &started,
        &std::collections::BTreeMap::new(),
    );
    assert!(!format!("{shown:?} {}", shown.detail()).contains("synthetic-pass"));
}

#[test]
fn connecting_again_as_started_refuses_another_place() {
    let config = Config::default();
    let at = |host: &str| EnvSnapshot {
        values: std::collections::BTreeMap::from([("PGHOST".to_owned(), host.to_owned())]),
        ..EnvSnapshot::default()
    };
    let flags = ConnectionOptions {
        environment: Some("development".into()),
        ..ConnectionOptions::default()
    };
    let (requested, args) =
        crate::cli::resolve_target_and_profile(None, &flags, &config).expect("the flags");
    let started = crate::connection::resolve(requested, &args, &at("db-a"), &config.connection)
        .expect("the first target");
    let kept = KeptFlags::new(None, &flags, &started);
    assert!(kept.resolve_again(&config, &at("db-a")).is_ok());
    let refused = kept
        .resolve_again(&config, &at("db-b"))
        .expect_err("the classification was given for another server");
    assert!(refused.headline.contains("another server"), "{refused:?}");
}

/// A model holding two rows, as if a query had just returned them.
fn model_with_rows() -> Model {
    use crate::query::result::{Execution, ExecutionStatus, JobId, ResultSet, StatementResult};
    use crate::query::value::Cell;

    let mut set = ResultSet::new(vec!["name".into(), "note".into()], 100);
    set.push(vec![
        Cell::Text("alpha".into()),
        Cell::Text("has, a comma".into()),
    ]);
    set.push(vec![Cell::Text("beta".into()), Cell::Null]);

    let mut model = Model::new(100);
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(2),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    model
}

#[test]
fn what_is_written_is_what_the_pane_shows_and_it_is_valid_csv() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("rows.csv");
    let model = model_with_rows();

    let message = export_visible_rows(
        &model,
        path.to_str().expect("utf-8"),
        crate::app::model::ExportFormat::Csv,
    )
    .expect("writes");
    assert!(message.contains("2 row(s)"), "{message}");

    let written = std::fs::read_to_string(&path).expect("read");
    assert_eq!(
        written, "name,note\nalpha,\"has, a comma\"\nbeta,\n",
        "the header, a quoted field, and a NULL as nothing at all"
    );

    // A filter narrows the file exactly as it narrows the pane.
    let mut filtered = model_with_rows();
    filtered.result_filter = "beta".into();
    let second = dir.path().join("filtered.csv");
    export_visible_rows(
        &filtered,
        second.to_str().expect("utf-8"),
        crate::app::model::ExportFormat::Csv,
    )
    .expect("writes");
    assert_eq!(
        std::fs::read_to_string(&second).expect("read"),
        "name,note\nbeta,\n"
    );
}

#[test]
fn json_export_keeps_the_server_count_and_truncation_boundary() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("filtered.json");
    let mut model = model_with_rows();
    let set = model
        .last_execution
        .as_mut()
        .expect("execution")
        .statements
        .first_mut()
        .and_then(|statement| statement.result_set.as_mut())
        .expect("result");
    set.cap = 1;
    set.rows_seen = 3;
    model.result_filter = "beta".into();

    export_visible_rows(
        &model,
        path.to_str().expect("utf-8"),
        crate::app::model::ExportFormat::Json,
    )
    .expect("writes");

    let document: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("valid json");
    assert_eq!(document[0]["rows"].as_array().expect("rows").len(), 1);
    assert_eq!(document[0]["rows_seen"], 3);
    assert_eq!(document[0]["truncated"], true);
}

#[test]
fn writing_never_replaces_a_file_and_says_what_can_be_done_about_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("rows.csv");
    std::fs::write(&path, "precious").expect("write");

    let error = export_visible_rows(
        &model_with_rows(),
        path.to_str().expect("utf-8"),
        crate::app::model::ExportFormat::Csv,
    )
    .expect_err("must refuse");
    let action = error.next_action.expect("an action");
    assert!(
        !action.contains("--force"),
        "there are no flags to pass in here: {action}"
    );
    assert!(action.contains("choose another name"), "{action}");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        "precious",
        "and the file that was there is still there"
    );
}

#[test]
fn a_leading_tilde_means_home_rather_than_a_directory_called_tilde() {
    // There is no shell behind this prompt, so the expansion is ours to do.
    let expanded = expand_home("~/exports/rows.csv");
    assert!(!expanded.starts_with("~"), "{}", expanded.display());
    assert!(
        expanded.ends_with("exports/rows.csv"),
        "{}",
        expanded.display()
    );
    assert_eq!(
        expand_home("rows.csv"),
        std::path::PathBuf::from("rows.csv")
    );
    assert_eq!(
        expand_home("/tmp/rows.csv"),
        std::path::PathBuf::from("/tmp/rows.csv")
    );
    // The home of another user, which psql would look up, is not in ours.
    assert_eq!(
        expand_home("~bob/rows.csv"),
        std::path::PathBuf::from("~bob/rows.csv")
    );
}

#[test]
fn there_is_nothing_to_write_when_no_query_has_run() {
    let error = export_visible_rows(
        &Model::new(100),
        "rows.csv",
        crate::app::model::ExportFormat::Csv,
    )
    .expect_err("must refuse");
    assert!(error.next_action.is_some());
    assert!(!std::path::Path::new("rows.csv").exists());
}

#[tokio::test]
async fn probing_an_unreachable_host_fails_with_actions_and_skips_the_rest() {
    let config = Config::default();
    let target = crate::connection::resolve(
        // Port 1 on loopback is not a PostgreSQL server.
        Some("postgres://app@127.0.0.1:1/orders?connect_timeout=2"),
        &crate::connection::ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("resolve");

    let checks = probe_target(target, &config).await.expect("probe");
    let tcp = checks.iter().find(|c| c.name == "tcp").expect("tcp check");
    assert_eq!(tcp.status, CheckStatus::Fail);
    assert!(tcp.next_action.is_some(), "a failure must say what to do");

    let postgres = checks
        .iter()
        .find(|c| c.name == "postgres")
        .expect("postgres check");
    assert_eq!(
        postgres.status,
        CheckStatus::Skipped,
        "the same failure must not be reported twice"
    );
}

#[tokio::test]
async fn probing_reports_the_requested_guarantee_before_connecting() {
    let config = Config::default();
    let target = crate::connection::resolve(
        Some("postgres://app@127.0.0.1:1/orders?sslmode=require&connect_timeout=2"),
        &crate::connection::ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("resolve");

    let checks = probe_target(target, &config).await.expect("probe");
    let target_check = &checks[0];
    assert!(
        target_check.detail.contains("sslmode=require"),
        "{target_check:?}"
    );
    assert!(
        target_check.detail.contains("no identity check"),
        "the report must not let require pass for verification: {target_check:?}"
    );
}

#[test]
fn clipboard_runtime_writes_one_sequence_and_flushes_before_reporting_sent() {
    let payload = crate::clipboard::ClipboardPayload::try_new("hé".to_owned()).expect("fits");
    let expected = crate::clipboard::osc52_sequence(&payload);
    let message = {
        let mut writer = RecordingWriter::default();
        let message = copy_to_terminal(&mut writer, &payload);
        assert_eq!(writer.writes, 1);
        assert_eq!(writer.flushes, 1);
        assert_eq!(writer.output, expected.as_bytes());
        message
    };
    assert_eq!(
        message,
        Message::ClipboardSent {
            bytes: 3,
            characters: 2
        }
    );
}

#[test]
fn clipboard_runtime_failure_is_safe_and_actionable() {
    let payload =
        crate::clipboard::ClipboardPayload::try_new("sensitive".to_owned()).expect("fits");
    let message = copy_to_terminal(&mut FailingWriter, &payload);
    let Message::ClipboardFailed(diagnostic) = message else {
        panic!("expected a safe failure message");
    };
    assert!(
        diagnostic.next_action.as_deref().is_some_and(|action| {
            action.contains("terminal output") && action.contains("export")
        })
    );
    assert!(!format!("{diagnostic:?}").contains("sensitive"));
}

#[derive(Default)]
struct RecordingWriter {
    output: Vec<u8>,
    writes: usize,
    flushes: usize,
}

impl Write for RecordingWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.writes += 1;
        self.output.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.flushes += 1;
        Ok(())
    }
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("synthetic terminal failure"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("synthetic terminal flush failure"))
    }
}

fn notice_adapter_report() -> NoticeReport {
    use crate::query::result::{NoticeCount, NoticeCounts, NoticeScope};
    NoticeReport {
        scope: NoticeScope::Export,
        retained: Some(256),
        counts: NoticeCounts {
            omitted: NoticeCount::Exact(1),
            ..NoticeCounts::default()
        },
        ..NoticeReport::default()
    }
}

#[test]
fn notice_stream_report_survives_real_owned_rename_failure_and_each_stop() {
    for case in ["complete", "rename", "server", "sink"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rows.csv");
        let mut export = crate::query::export::Export::create(&path, false).unwrap();
        let mut writer = crate::cli::output::StreamWriter::new(crate::cli::output::OutputOptions {
            format: crate::cli::output::Format::Csv,
            ..crate::cli::output::OutputOptions::default()
        })
        .unwrap();
        write_export_event(
            &mut export,
            &mut writer,
            crate::postgres::StreamEvent::Columns(vec!["value".into()]),
        )
        .unwrap();
        write_export_event(
            &mut export,
            &mut writer,
            crate::postgres::StreamEvent::Row(vec![crate::query::Cell::Text("42".into())]),
        )
        .unwrap();
        let partial = export.partial_path().to_owned();
        if case == "rename" {
            std::fs::create_dir(&path).unwrap();
        }
        let value = match case {
            "server" => Err(crate::postgres::StreamStop::Server(Box::new(
                Diagnostic::new(
                    DiagnosticKind::Query,
                    "synthetic server failure",
                    "streaming",
                ),
            ))),
            "sink" => Err(crate::postgres::StreamStop::Sink(std::io::Error::from(
                std::io::ErrorKind::PermissionDenied,
            ))),
            _ => Ok(1),
        };
        let result = finish_stream_export(
            Reported {
                value,
                notice_report: notice_adapter_report(),
            },
            export,
            crate::query::export::Export::finish,
        );
        assert_eq!(
            result.notice_report,
            notice_adapter_report(),
            "{case} cannot discard stream accounting"
        );
        match (case, result.value) {
            ("complete", Ok(ExportOutcome::Completed(finished))) => {
                assert_eq!(finished.rows, 1);
                assert_eq!(std::fs::read_to_string(&path).unwrap(), "value\n42\n");
            }
            ("rename", Err(error)) => {
                assert_eq!(error.exit_code(), ExitCode::ExportInterrupted);
                assert_eq!(std::fs::read_to_string(&partial).unwrap(), "value\n42\n");
            }
            ("server" | "sink", Ok(ExportOutcome::Interrupted { abandoned, .. })) => {
                assert_eq!(abandoned.rows, 1);
                assert_eq!(
                    std::fs::read_to_string(&abandoned.partial).unwrap(),
                    "value\n42\n"
                );
            }
            _ => panic!("unexpected {case} outcome"),
        }
    }
}

#[test]
fn notice_doctor_warning_is_inside_existing_report_and_contains_only_client_facts() {
    let mut checks = vec![Check::ok("postgres", "synthetic positive connection")];
    add_notice_check(&mut checks, &notice_adapter_report());
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0].status, CheckStatus::Ok);
    assert_eq!(checks[1].name, "server notice retention");
    assert_eq!(checks[1].status, CheckStatus::Warn);
    assert_eq!(
        checks[1].next_action.as_deref(),
        Some("Review server logs separately if complete notice history is required.")
    );
    assert_eq!(
        checks[1].detail,
        notice_adapter_report().counts.lines().join(" ")
    );
    add_notice_check(&mut checks, &NoticeReport::default());
    assert_eq!(checks.len(), 2);
}

fn notice_runtime_fixture() -> Option<(tokio::runtime::Runtime, Session)> {
    runtime_fixture(true)
}

#[allow(clippy::print_stderr)]
fn fixture_target() -> Option<ConnectionTarget> {
    let Ok(uri) = std::env::var("IGNATIUS_TEST_PG_URI") else {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
        return None;
    };
    if uri.is_empty() {
        eprintln!("skipping: IGNATIUS_TEST_PG_URI is empty");
        return None;
    }
    Some(
        crate::connection::resolve(
            Some(&uri),
            &crate::connection::ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &Config::default().connection,
        )
        .unwrap(),
    )
}

fn runtime_fixture(read_only: bool) -> Option<(tokio::runtime::Runtime, Session)> {
    let mut target = fixture_target()?;
    target.read_only = read_only;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let opened = runtime
        .block_on(session::connect_reported(&target, Duration::from_secs(90)))
        .value
        .unwrap();
    let major = opened
        .info()
        .server_version
        .split('.')
        .next()
        .unwrap()
        .parse::<u16>()
        .expect("PostgreSQL version begins with a numeric major");
    assert!(
        (14..=18).contains(&major),
        "supported PostgreSQL fixture major"
    );
    if let Ok(expected) = std::env::var("IGNATIUS_PG_VERSION") {
        assert_eq!(
            major,
            expected
                .parse::<u16>()
                .expect("configured fixture major is numeric")
        );
    }
    notice_runtime_health(&runtime, &opened);
    Some((runtime, opened))
}
fn notice_runtime_health(runtime: &tokio::runtime::Runtime, session: &Session) {
    let result =
        runtime.block_on(session.execute("SELECT count(*) FROM public.orders", 1, JobId(9_900)));
    assert_eq!(result.status, ExecutionStatus::Succeeded);
    assert_eq!(
        result.statements[0].result_set.as_ref().unwrap().rows[0],
        vec![crate::query::Cell::Text("3".into())]
    );
}
fn notice_installed(session: Session) -> Arc<InstalledSession> {
    Arc::new(InstalledSession {
        session: Arc::new(session),
        session_id: crate::app::model::NoticeSessionId::new(),
        generation: 1,
        source: crate::app::model::NoticeSource::User,
        retired: std::sync::atomic::AtomicBool::new(false),
        catalogue_turn: tokio::sync::Mutex::default(),
    })
}

#[tokio::test]
async fn import_file_preview_distinguishes_read_errors_and_readable_zero_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.csv");
    for (contents, expected) in [
        (None, Err("Could not read import file")),
        (
            Some(&b"id\nsynthetic-private-row\xff"[..]),
            Err("valid UTF-8"),
        ),
        (Some(&b"id,note\n"[..]), Ok(&["id", "note"][..])),
        (Some(&b"\xEF\xBB\xBFid,note\n"[..]), Ok(&["id", "note"][..])),
        // COPY skips this line as the header, so it is the header here too.
        (Some(&b"\n"[..]), Ok(&[""][..])),
        (Some(&b""[..]), Ok(&[][..])),
    ] {
        if let Some(contents) = contents {
            std::fs::write(&path, contents).unwrap();
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        spawn_load_import_preview(
            tx,
            5,
            path.to_str().unwrap().to_owned(),
            "public".into(),
            "orders".into(),
            Arc::new(std::sync::atomic::AtomicU64::new(1)),
            1,
        );
        let Some(Message::ForConnection {
            generation: 1,
            message,
        }) = tokio::time::timeout(Duration::from_secs(60), rx.recv())
            .await
            .unwrap()
        else {
            panic!("expected a current-generation import preview");
        };
        let Message::ImportPreviewLoaded { request: 5, result } = *message else {
            panic!("expected the matching preview request");
        };
        match expected {
            Err(reason) => {
                let diagnostic = result.expect_err("an unreadable source must fail preview");
                assert!(diagnostic.headline.contains(reason), "{diagnostic:?}");
                assert!(!format!("{diagnostic:?}").contains("synthetic-private-row"));
            }
            Ok(headers) => {
                let preview = result.expect("a readable zero-row source still has a preview");
                assert_eq!(preview.headers, headers);
                assert!(preview.sample_rows.is_empty());
                assert_eq!(preview.estimated_rows, 0);
                assert_eq!(preview.column_mappings.len(), headers.len());
            }
        }
    }
}

#[test]
fn import_file_removed_after_preview_never_reaches_copy() {
    use crate::app::Action;
    use crate::app::model::{ConnectionState, ImportWizardState};

    let Some((runtime, opened)) = runtime_fixture(false) else {
        return;
    };
    let installed = notice_installed(opened);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.csv");
    runtime.block_on(async {
        let setup = installed
            .execute(
                "CREATE TEMP TABLE import_file_target (id integer); \
                 CREATE TEMP TABLE import_file_attempts (marker integer); \
                 CREATE FUNCTION pg_temp.track_import_file() RETURNS trigger \
                 LANGUAGE plpgsql AS $fn$ \
                 BEGIN INSERT INTO pg_temp.import_file_attempts VALUES (1); RETURN NULL; END; \
                 $fn$; \
                 CREATE TRIGGER track_import_file AFTER INSERT ON pg_temp.import_file_target \
                 FOR EACH STATEMENT EXECUTE FUNCTION pg_temp.track_import_file()",
                10,
                JobId(9_903),
            )
            .await;
        assert_eq!(setup.status, ExecutionStatus::Succeeded, "{setup:?}");
        let slot: SessionSlot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&installed))));
        let generation = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut model = Model::new(10);
        model.connection = ConnectionState::Connected(Box::new(installed.info().clone()));
        model.connection_generation = 1;
        update(
            &mut model,
            Message::NoticeSourceInstalled {
                source: installed.source,
                session_id: installed.session_id.clone(),
            },
        );
        let mut wizard = ImportWizardState::new("pg_temp".into(), "import_file_target".into());
        wizard.file_path = path.to_str().unwrap().to_owned();
        model.import_wizard = Some(wizard);

        for (contents, remove_after_preview, expected_attempts) in
            [(&b"id\n18\n"[..], true, "0"), (&b"id\n"[..], false, "1")]
        {
            std::fs::write(&path, contents).unwrap();
            let effects = update(&mut model, Message::Action(Action::Insert('r')));
            let [
                Effect::LoadImportPreview {
                    request,
                    file_path,
                    schema,
                    table,
                },
            ] = effects.as_slice()
            else {
                panic!("expected one import preview");
            };
            spawn_load_import_preview(
                tx.clone(),
                *request,
                file_path.clone(),
                schema.clone(),
                table.clone(),
                Arc::clone(&generation),
                1,
            );
            let preview = tokio::time::timeout(Duration::from_secs(60), rx.recv())
                .await
                .unwrap()
                .unwrap();
            update(&mut model, preview);
            let state = model.import_wizard.as_ref().expect("wizard still open");
            assert_eq!(state.preview.as_ref().unwrap().headers, ["id"]);
            if remove_after_preview {
                std::fs::remove_file(&path).unwrap();
            }
            update(&mut model, Message::Action(Action::Insert('3')));
            let effects = update(&mut model, Message::Action(Action::Activate));
            let [
                Effect::ExecuteImport {
                    connection,
                    request,
                    options,
                    data,
                },
            ] = effects.as_slice()
            else {
                panic!("expected one current import request");
            };
            spawn_execute_import(
                tx.clone(),
                Arc::clone(&slot),
                *request,
                options.clone(),
                data.clone(),
                Arc::clone(&generation),
                connection.clone(),
            );
            let completion = tokio::time::timeout(Duration::from_secs(60), rx.recv())
                .await
                .unwrap()
                .unwrap();
            update(&mut model, completion);
            assert!(model.import_in_flight.is_none());

            // COPY fires a statement trigger even when the input has zero rows.
            let attempts = installed
                .execute(
                    "SELECT count(*) FROM pg_temp.import_file_attempts",
                    1,
                    JobId(9_904),
                )
                .await;
            assert_eq!(attempts.status, ExecutionStatus::Succeeded);
            assert_eq!(
                attempts.statements[0].result_set.as_ref().unwrap().rows[0][0].raw(),
                Some(expected_attempts),
                "remove_after_preview={remove_after_preview}"
            );
            let state = model.import_wizard.as_ref().unwrap();
            if remove_after_preview {
                assert!(state.preview.is_none());
                assert!(state.result.is_none());
                assert!(
                    state
                        .error
                        .as_deref()
                        .unwrap()
                        .contains("No COPY was started")
                );
                update(&mut model, Message::Action(Action::Insert('3')));
                assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
            } else {
                assert!(state.error.is_none());
                let result = state.result.as_ref().unwrap();
                assert_eq!(result.rows_imported, 0);
                assert_eq!(result.bytes_processed, contents.len() as u64);
                assert_eq!(result.status, "Committed 0 rows");
            }
        }
    });
}

#[test]
fn notice_runtime_held_reader_defers_install_while_input_quit_and_ack_progress() {
    let Some((runtime, opened)) = notice_runtime_fixture() else {
        return;
    };
    let installed = notice_installed(opened);
    runtime.block_on(async {
        let slot: SessionSlot = Arc::new(tokio::sync::RwLock::new(None));
        let held = slot.read().await;
        let (acknowledged, mut ack) = tokio::sync::oneshot::channel();
        let mut model = Model::new(10);
        let install = SessionInstall {
            opened: Arc::clone(&installed),
            acknowledged,
        };
        let pending = try_session_install(install, &slot, &mut model, 1)
            .expect("held reader defers without awaiting");
        assert!(matches!(
            ack.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        let effects = update(&mut model, Message::Action(crate::app::Action::Quit));
        assert!(matches!(effects.as_slice(), [Effect::Quit]));
        assert!(model.should_quit);
        drop(pending);
        assert!(
            tokio::time::timeout(Duration::from_secs(60), &mut ack)
                .await
                .unwrap()
                .is_err(),
            "dropping pending install wakes owned ack waiter"
        );
        drop(held);
        let (acknowledged, ack) = tokio::sync::oneshot::channel();
        let mut model = Model::new(10);
        assert!(
            try_session_install(
                SessionInstall {
                    opened: Arc::clone(&installed),
                    acknowledged
                },
                &slot,
                &mut model,
                2
            )
            .is_none()
        );
        assert!(
            !ack.await.unwrap(),
            "stale install rejected before slot mutation"
        );
        assert!(slot.read().await.is_none());
        let (tx, mut rx) = mpsc::channel::<SessionInstall>(2);
        let (acknowledged, _) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: Arc::clone(&installed),
            acknowledged,
        })
        .await
        .unwrap();
        let (acknowledged, _) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: Arc::clone(&installed),
            acknowledged,
        })
        .await
        .unwrap();
        let (acknowledged, _) = tokio::sync::oneshot::channel();
        let send = tx.send(SessionInstall {
            opened: Arc::clone(&installed),
            acknowledged,
        });
        tokio::pin!(send);
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut send)
                .await
                .is_err(),
            "capacity stays bounded"
        );
        rx.close();
        assert!(
            tokio::time::timeout(Duration::from_secs(60), &mut send)
                .await
                .unwrap()
                .is_err(),
            "quit closes blocked sender"
        );
    });
    notice_runtime_health(&runtime, &installed.session);
}

#[test]
fn notice_runtime_physical_install_ahead_of_model_quit_and_profile_retirement_is_not_lost() {
    use crate::query::result::NoticeCount;
    for profile_switch in [false, true] {
        let Some((runtime, opened)) = notice_runtime_fixture() else {
            return;
        };
        let installed = notice_installed(opened);
        let result=runtime.block_on(installed.execute("DO $$ BEGIN FOR i IN 1..257 LOOP RAISE NOTICE 'synthetic retirement %',i; END LOOP; END $$; SELECT 42",1,JobId(9_901)));
        assert_eq!(result.status, ExecutionStatus::Succeeded);
        assert_eq!(result.notice_report.counts.omitted, NoticeCount::Exact(1));
        assert_eq!(
            result.statements[1].result_set.as_ref().unwrap().rows[0],
            vec![crate::query::Cell::Text("42".into())]
        );
        let slot: SessionSlot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&installed))));
        let metadata: SessionSlot = Arc::new(tokio::sync::RwLock::new(None));
        let mut model = Model::new(10);
        // The physical slot exists, but neither its install nor Connected fact
        // has been reduced yet. Retirement must synchronize it explicitly.
        if profile_switch {
            model.connection_profiles = crate::app::connection_picker::summaries(
                &std::collections::BTreeMap::from([(
                    "synthetic".into(),
                    crate::config::schema::Profile::default(),
                )]),
                &std::collections::BTreeMap::new(),
            );
            update(
                &mut model,
                Message::Action(crate::app::Action::OpenConnectionPicker),
            );
            let effects = update(&mut model, Message::Action(crate::app::Action::Activate));
            assert!(matches!(
                effects.as_slice(),
                [Effect::ConnectProfile { .. }]
            ));
            assert_eq!(model.connection_generation, 2);
        } else {
            assert!(matches!(
                update(&mut model, Message::Action(crate::app::Action::Quit)).as_slice(),
                [Effect::Quit]
            ));
        }
        runtime.block_on(retire_notice_sources(&mut model, &slot, &metadata));
        assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
        assert_eq!(model.notice_state.previous.omitted, NoticeCount::Exact(1));
        assert!(model.notice_state.sources[0].is_none());
        runtime.block_on(retire_notice_sources(&mut model, &slot, &metadata));
        assert_eq!(
            model.notice_state.pending.omitted,
            NoticeCount::Exact(1),
            "actual retirement is once per physical token"
        );
        update(
            &mut model,
            connection_message(
                1,
                Message::NoticeStatus {
                    source: installed.source,
                    session_id: installed.session_id.clone(),
                    checkpoint: installed.notice_checkpoint(),
                    latest: None,
                },
            ),
        );
        assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
        assert!(model.notice_state.sources[0].is_none());
        notice_runtime_health(&runtime, &installed.session);
    }
}

#[test]
fn notice_runtime_shared_physical_fallback_is_polled_once_and_old_generation_is_ignored() {
    use crate::query::result::NoticeCount;
    let Some((runtime, opened)) = notice_runtime_fixture() else {
        return;
    };
    let installed = notice_installed(opened);
    let result = runtime.block_on(installed.execute(
        "DO $$ BEGIN FOR i IN 1..257 LOOP RAISE NOTICE 'synthetic fallback %',i; END LOOP; END $$",
        1,
        JobId(9_902),
    ));
    assert_eq!(result.status, ExecutionStatus::Succeeded);
    let slot: SessionSlot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&installed))));
    let mut model = Model::new(10);
    runtime.block_on(poll_notice_sources(&mut model, &slot, &slot));
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
    runtime.block_on(poll_notice_sources(&mut model, &slot, &slot));
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
    model.connection_generation = 2;
    runtime.block_on(poll_notice_sources(&mut model, &slot, &slot));
    assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
    notice_runtime_health(&runtime, &installed.session);
}

#[test]
fn notice_runtime_pending_uninstalled_shutdown_keeps_known_loss_once_without_waiting() {
    use crate::query::result::NoticeCount;
    let Some((runtime, opened)) = notice_runtime_fixture() else {
        return;
    };
    let installed = notice_installed(opened);
    let result=runtime.block_on(installed.execute("DO $$ BEGIN FOR i IN 1..257 LOOP RAISE NOTICE 'synthetic pending %',i; END LOOP; END $$; SELECT 42",1,JobId(9_903)));
    assert_eq!(result.status, ExecutionStatus::Succeeded);
    assert_eq!(result.notice_report.counts.omitted, NoticeCount::Exact(1));
    runtime.block_on(async {
        let slot: SessionSlot = Arc::new(tokio::sync::RwLock::new(None));
        let held = slot.read().await;
        let (acknowledged, ack) = tokio::sync::oneshot::channel();
        let mut model = Model::new(10);
        let pending = try_session_install(
            SessionInstall {
                opened: Arc::clone(&installed),
                acknowledged,
            },
            &slot,
            &mut model,
            1,
        )
        .expect("held reader defers install");
        let (tx, mut receiver) = mpsc::channel(2);
        let (alias_acknowledged, alias_ack) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: Arc::clone(&installed),
            acknowledged: alias_acknowledged,
        })
        .await
        .unwrap();
        assert!(matches!(
            update(&mut model, Message::Action(crate::app::Action::Quit)).as_slice(),
            [Effect::Quit]
        ));
        shutdown_pending_installs(
            &mut model,
            &mut receiver,
            [Some(pending), None],
            [None, None],
            [None, None],
        );
        assert_eq!(
            model.notice_state.pending.omitted,
            NoticeCount::Exact(1),
            "locally observed uninstalled loss survives Quit"
        );
        assert_eq!(
            model.notice_state.previous.omitted,
            NoticeCount::Exact(1),
            "no current connection facts restored"
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), ack)
                .await
                .unwrap()
                .unwrap()
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), alias_ack)
                .await
                .unwrap()
                .unwrap()
        );
        assert!(model.should_quit);
        assert!(slot.read().await.is_none());
        drop(held);
    });
    runtime.block_on(async {
        // A differently wrapped alias must not re-add an already installed
        // physical Session, even if its opaque token is different.
        let alias = Arc::new(InstalledSession {
            session: Arc::clone(&installed.session),
            session_id: crate::app::model::NoticeSessionId::new(),
            generation: 1,
            source: crate::app::model::NoticeSource::Metadata,
            retired: std::sync::atomic::AtomicBool::new(false),
            catalogue_turn: tokio::sync::Mutex::default(),
        });
        let (tx, mut receiver) = mpsc::channel(2);
        let (acknowledged, ack) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: alias,
            acknowledged,
        })
        .await
        .unwrap();
        let mut model = Model::new(10);
        model.notice_state.pending.omitted = NoticeCount::Exact(1);
        model.notice_state.previous.omitted = NoticeCount::Exact(1);
        shutdown_pending_installs(
            &mut model,
            &mut receiver,
            [None, None],
            [Some(Arc::clone(&installed)), None],
            [None, None],
        );
        assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), ack)
                .await
                .unwrap()
                .unwrap()
        );
        let stale = Arc::new(InstalledSession {
            session: Arc::clone(&installed.session),
            session_id: crate::app::model::NoticeSessionId::new(),
            generation: 1,
            source: crate::app::model::NoticeSource::User,
            retired: std::sync::atomic::AtomicBool::new(false),
            catalogue_turn: tokio::sync::Mutex::default(),
        });
        let (tx, mut receiver) = mpsc::channel(2);
        let (acknowledged, ack) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: stale,
            acknowledged,
        })
        .await
        .unwrap();
        let mut model = Model::new(10);
        model.connection_generation = 2;
        shutdown_pending_installs(
            &mut model,
            &mut receiver,
            [None, None],
            [None, None],
            [None, None],
        );
        assert!(
            !model.notice_state.pending.needs_report(),
            "stale uninstalled work cannot become current loss"
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), ack)
                .await
                .unwrap()
                .unwrap()
        );
    });
    notice_runtime_health(&runtime, &installed.session);
}

#[test]
fn notice_runtime_replacing_deferred_open_transfers_observed_loss_once() {
    use crate::query::result::NoticeCount;
    let Some((runtime, opened)) = notice_runtime_fixture() else {
        return;
    };
    let old = notice_installed(opened);
    let Some((new_runtime, new_opened)) = notice_runtime_fixture() else {
        return;
    };
    let replacement = notice_installed(new_opened);
    let result=runtime.block_on(old.execute("DO $$ BEGIN FOR i IN 1..257 LOOP RAISE NOTICE 'synthetic replaced %',i; END LOOP; END $$; SELECT 42",1,JobId(9_910)));
    assert_eq!(result.status, ExecutionStatus::Succeeded);
    assert_eq!(result.notice_report.counts.omitted, NoticeCount::Exact(1));
    assert_eq!(
        result.statements[1].result_set.as_ref().unwrap().rows[0],
        vec![crate::query::Cell::Text("42".into())]
    );
    runtime.block_on(async {
        let slot: SessionSlot = Arc::new(tokio::sync::RwLock::new(None));
        let held = slot.read().await;
        let mut model = Model::new(10);
        let (acknowledged, old_ack) = tokio::sync::oneshot::channel();
        let old_pending = try_session_install(
            SessionInstall {
                opened: Arc::clone(&old),
                acknowledged,
            },
            &slot,
            &mut model,
            1,
        )
        .unwrap();
        let mut pending = [Some(old_pending), None];
        let mut remembered = [None, None];
        for (label, candidate) in [
            (
                "stale",
                Arc::new(InstalledSession {
                    session: Arc::clone(&replacement.session),
                    session_id: crate::app::model::NoticeSessionId::new(),
                    generation: 0,
                    source: old.source,
                    retired: std::sync::atomic::AtomicBool::new(false),
                    catalogue_turn: tokio::sync::Mutex::default(),
                }),
            ),
            (
                "opaque alias",
                Arc::new(InstalledSession {
                    session: Arc::clone(&replacement.session),
                    session_id: old.session_id.clone(),
                    generation: 1,
                    source: old.source,
                    retired: std::sync::atomic::AtomicBool::new(false),
                    catalogue_turn: tokio::sync::Mutex::default(),
                }),
            ),
            (
                "physical alias",
                Arc::new(InstalledSession {
                    session: Arc::clone(&old.session),
                    session_id: crate::app::model::NoticeSessionId::new(),
                    generation: 1,
                    source: old.source,
                    retired: std::sync::atomic::AtomicBool::new(false),
                    catalogue_turn: tokio::sync::Mutex::default(),
                }),
            ),
        ] {
            let (acknowledged, rejected) = tokio::sync::oneshot::channel();
            admit_pending_install(
                &mut pending,
                SessionInstall {
                    opened: candidate,
                    acknowledged,
                },
                &mut model,
                &[None, None],
                &mut remembered,
                1,
            );
            assert_eq!(
                pending[0].as_ref().unwrap().opened.session_id,
                old.session_id,
                "{label} preserves the existing owner"
            );
            assert!(
                !tokio::time::timeout(Duration::from_secs(60), rejected)
                    .await
                    .unwrap()
                    .unwrap(),
                "{label} is false-acknowledged"
            );
            assert!(
                !model.notice_state.pending.needs_report(),
                "{label} cannot retire or recount the original attempt"
            );
        }
        let (acknowledged, new_ack) = tokio::sync::oneshot::channel();
        admit_pending_install(
            &mut pending,
            SessionInstall {
                opened: Arc::clone(&replacement),
                acknowledged,
            },
            &mut model,
            &[None, None],
            &mut remembered,
            1,
        );
        assert_eq!(
            model.notice_state.pending.omitted,
            NoticeCount::Exact(1),
            "replaced current-generation opened session cannot lose known counts"
        );
        assert_eq!(model.notice_state.previous.omitted, NoticeCount::Exact(1));
        assert!(model.notice_state.sources.iter().all(Option::is_none));
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), old_ack)
                .await
                .unwrap()
                .unwrap()
        );
        assert_eq!(
            pending[0].as_ref().unwrap().opened.session_id,
            replacement.session_id
        );
        // A newly wrapped alias of the just-replaced physical session must not
        // displace the new owner or re-add the same previous debt.
        let alias = Arc::new(InstalledSession {
            session: Arc::clone(&old.session),
            session_id: crate::app::model::NoticeSessionId::new(),
            generation: 1,
            source: old.source,
            retired: std::sync::atomic::AtomicBool::new(false),
            catalogue_turn: tokio::sync::Mutex::default(),
        });
        let (acknowledged, alias_ack) = tokio::sync::oneshot::channel();
        admit_pending_install(
            &mut pending,
            SessionInstall {
                opened: alias,
                acknowledged,
            },
            &mut model,
            &[None, None],
            &mut remembered,
            1,
        );
        assert_eq!(
            pending[0].as_ref().unwrap().opened.session_id,
            replacement.session_id,
            "late physical alias cannot replace the distinct pending owner"
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), alias_ack)
                .await
                .unwrap()
                .unwrap()
        );
        assert_eq!(model.notice_state.previous.omitted, NoticeCount::Exact(1));
        let (tx, mut receiver) = mpsc::channel(2);
        let (acknowledged, queued_alias_ack) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: Arc::new(InstalledSession {
                session: Arc::clone(&old.session),
                session_id: crate::app::model::NoticeSessionId::new(),
                generation: 1,
                source: old.source,
                retired: std::sync::atomic::AtomicBool::new(false),
                catalogue_turn: tokio::sync::Mutex::default(),
            }),
            acknowledged,
        })
        .await
        .unwrap();
        assert!(matches!(
            update(&mut model, Message::Action(crate::app::Action::Quit)).as_slice(),
            [Effect::Quit]
        ));
        shutdown_pending_installs(&mut model, &mut receiver, pending, [None, None], remembered);
        assert_eq!(
            model.notice_state.previous.omitted,
            NoticeCount::Exact(1),
            "queued alias of replaced attempt is not counted again at Quit"
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), new_ack)
                .await
                .unwrap()
                .unwrap()
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), queued_alias_ack)
                .await
                .unwrap()
                .unwrap()
        );
        drop(held);
    });
    notice_runtime_health(&runtime, &old.session);
    notice_runtime_health(&new_runtime, &replacement.session);
}

#[test]
fn notice_runtime_profile_retirement_preserves_pending_loss_and_keeps_install_port_open() {
    use crate::query::result::NoticeCount;
    let Some((runtime, opened)) = notice_runtime_fixture() else {
        return;
    };
    let old = notice_installed(opened);
    let Some((new_runtime, new_opened)) = notice_runtime_fixture() else {
        return;
    };
    let new = Arc::new(InstalledSession {
        session: Arc::new(new_opened),
        session_id: crate::app::model::NoticeSessionId::new(),
        generation: 2,
        source: crate::app::model::NoticeSource::User,
        retired: std::sync::atomic::AtomicBool::new(false),
        catalogue_turn: tokio::sync::Mutex::default(),
    });
    let result=runtime.block_on(old.execute("DO $$ BEGIN FOR i IN 1..257 LOOP RAISE NOTICE 'synthetic profile pending %',i; END LOOP; END $$; SELECT 42",1,JobId(9_911)));
    assert_eq!(result.status, ExecutionStatus::Succeeded);
    assert_eq!(result.notice_report.counts.omitted, NoticeCount::Exact(1));
    assert_eq!(
        result.statements[1].result_set.as_ref().unwrap().rows[0],
        vec![crate::query::Cell::Text("42".into())]
    );
    runtime.block_on(async {
        let slot: SessionSlot = Arc::new(tokio::sync::RwLock::new(None));
        let metadata: SessionSlot = Arc::new(tokio::sync::RwLock::new(None));
        let held = slot.read().await;
        let mut model = Model::new(10);
        let (acknowledged, old_ack) = tokio::sync::oneshot::channel();
        let deferred = try_session_install(
            SessionInstall {
                opened: Arc::clone(&old),
                acknowledged,
            },
            &slot,
            &mut model,
            1,
        )
        .unwrap();
        let mut pending = [Some(deferred), None];
        let mut remembered = [None, None];
        let (tx, mut receiver) = mpsc::channel(2);
        let (acknowledged, queued_alias_ack) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: Arc::new(InstalledSession {
                session: Arc::clone(&old.session),
                session_id: crate::app::model::NoticeSessionId::new(),
                generation: 1,
                source: crate::app::model::NoticeSource::Metadata,
                retired: std::sync::atomic::AtomicBool::new(false),
                catalogue_turn: tokio::sync::Mutex::default(),
            }),
            acknowledged,
        })
        .await
        .unwrap();
        let (acknowledged, stale_ack) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: Arc::new(InstalledSession {
                session: Arc::clone(&new.session),
                session_id: crate::app::model::NoticeSessionId::new(),
                generation: 0,
                source: new.source,
                retired: std::sync::atomic::AtomicBool::new(false),
                catalogue_turn: tokio::sync::Mutex::default(),
            }),
            acknowledged,
        })
        .await
        .unwrap();
        model.connection_profiles = crate::app::connection_picker::summaries(
            &std::collections::BTreeMap::from([(
                "synthetic".into(),
                crate::config::schema::Profile::default(),
            )]),
            &std::collections::BTreeMap::new(),
        );
        update(
            &mut model,
            Message::Action(crate::app::Action::OpenConnectionPicker),
        );
        assert!(matches!(
            update(&mut model, Message::Action(crate::app::Action::Activate)).as_slice(),
            [Effect::ConnectProfile { .. }]
        ));
        assert_eq!(model.connection_generation, 2);
        retire_profile_notice_sources(
            &mut model,
            &slot,
            &metadata,
            &mut receiver,
            &mut pending,
            &mut remembered,
            1,
        )
        .await;
        assert_eq!(
            model.notice_state.pending.omitted,
            NoticeCount::Exact(1),
            "profile switch transfers locally held old-attempt counts before authority is retired"
        );
        assert_eq!(model.notice_state.previous.omitted, NoticeCount::Exact(1));
        assert!(pending.iter().all(Option::is_none));
        assert!(remembered.iter().all(Option::is_none));
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), queued_alias_ack)
                .await
                .unwrap()
                .unwrap(),
            "physical alias projected once"
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), stale_ack)
                .await
                .unwrap()
                .unwrap(),
            "stale attempt rejected"
        );
        assert_eq!(
            model.notice_state.retiring_generation, None,
            "old retirement authority ended"
        );
        assert!(
            !tokio::time::timeout(Duration::from_secs(60), old_ack)
                .await
                .unwrap()
                .unwrap()
        );
        update(
            &mut model,
            connection_message(
                1,
                Message::NoticeStatus {
                    source: old.source,
                    session_id: old.session_id.clone(),
                    checkpoint: old.notice_checkpoint(),
                    latest: None,
                },
            ),
        );
        assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
        update(
            &mut model,
            Message::NoticeUninstalledRetired {
                generation: 1,
                session_id: crate::app::model::NoticeSessionId::new(),
                counts: result.notice_report.counts,
            },
        );
        assert_eq!(
            model.notice_state.pending.omitted,
            NoticeCount::Exact(1),
            "finished authority rejects late old special reports too"
        );
        let (acknowledged, new_ack) = tokio::sync::oneshot::channel();
        tx.send(SessionInstall {
            opened: Arc::clone(&new),
            acknowledged,
        })
        .await
        .expect("profile retirement keeps bounded port open");
        let incoming = receiver.try_recv().unwrap();
        admit_pending_install(
            &mut pending,
            incoming,
            &mut model,
            &[None, None],
            &mut remembered,
            2,
        );
        drop(held);
        assert!(try_session_install(pending[0].take().unwrap(), &slot, &mut model, 2).is_none());
        assert!(
            tokio::time::timeout(Duration::from_secs(60), new_ack)
                .await
                .unwrap()
                .unwrap()
        );
        assert_eq!(
            slot.read().await.as_ref().unwrap().session_id,
            new.session_id
        );
        assert_eq!(model.notice_state.pending.omitted, NoticeCount::Exact(1));
    });
    notice_runtime_health(&runtime, &old.session);
    notice_runtime_health(&new_runtime, &new.session);
}

#[test]
fn unavailable_description_runtime_export_refuses_before_creating_any_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut model = model_with_rows();
    model.last_execution.as_mut().unwrap().statements[0].result_set =
        Some(crate::query::result::ResultSet::unavailable(3, 100));
    for format in [
        crate::app::model::ExportFormat::Csv,
        crate::app::model::ExportFormat::Json,
    ] {
        let path = dir.path().join(format!("{format:?}.out"));
        let result = export_visible_rows(&model, path.to_str().unwrap(), format);
        assert!(
            result.is_err(),
            "an unavailable description must not create a zero-row export"
        );
        assert_eq!(
            result.unwrap_err().headline,
            "Result data unavailable - retained-result limit reached"
        );
        assert!(!path.exists());
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn unavailable_description_runtime_copy_refuses_without_writer_activity() {
    let mut model = model_with_rows();
    model.last_execution.as_mut().unwrap().statements[0].result_set =
        Some(crate::query::result::ResultSet::unavailable(3, 100));
    let payload =
        crate::clipboard::ClipboardPayload::try_new("synthetic stale payload".into()).unwrap();
    let mut writer = RecordingWriter::default();
    assert_eq!(
        copy_retained_to_terminal(&mut writer, &model, &payload),
        Message::RetainedDataUnavailable
    );
    assert_eq!(
        (writer.writes, writer.flushes, writer.output.len()),
        (0, 0, 0)
    );
}

// ------------------------------------------------- motion cadence (063)

#[test]
fn a_ticker_starts_once_keeps_its_start_and_stops_when_its_animation_ends() {
    let (activity, observed) = tokio::sync::watch::channel(None);
    sync_ticker(&activity, false);
    assert!(
        observed.borrow().is_none(),
        "nothing to animate, nothing ticks"
    );
    sync_ticker(&activity, true);
    let started = *observed.borrow();
    assert!(started.is_some());
    sync_ticker(&activity, true);
    assert_eq!(
        *observed.borrow(),
        started,
        "a running ticker is not restarted"
    );
    sync_ticker(&activity, false);
    assert!(observed.borrow().is_none());
}

#[test]
fn a_transition_drives_the_motion_ticker_and_never_the_busy_one() {
    let mut model = crate::app::Model::new(100);
    model.presentation = crate::ui::layout::Presentation::new(
        crate::ui::theme::Theme::new(crate::config::ThemeChoice::Dark, true),
        crate::ui::Glyphs::new(crate::ui::GlyphTier::Unicode),
        false,
    );
    model.motion.enable();
    update(&mut model, Message::Action(crate::app::Action::SwitchTheme));
    let (busy, busy_observed) = tokio::sync::watch::channel(None);
    let (motion, motion_observed) = tokio::sync::watch::channel(None);
    sync_ticker(&busy, model.is_busy_animating());
    sync_ticker(&motion, model.is_in_motion());
    assert!(
        busy_observed.borrow().is_none(),
        "the 90 ms ticker, and the spinner, banner and mouse timing with it, stay asleep"
    );
    assert!(motion_observed.borrow().is_some());

    update(
        &mut model,
        Message::MotionFrame {
            elapsed: std::time::Duration::from_millis(400),
        },
    );
    sync_ticker(&busy, model.is_busy_animating());
    sync_ticker(&motion, model.is_in_motion());
    assert!(busy_observed.borrow().is_none());
    assert!(
        motion_observed.borrow().is_none(),
        "a settled client wakes nothing"
    );
}

/// A running motion ticker and the two ends the event loop holds.
struct MotionTicker {
    frames: mpsc::UnboundedReceiver<Message>,
    activity: tokio::sync::watch::Sender<Option<std::time::Instant>>,
    in_flight: Arc<std::sync::atomic::AtomicBool>,
}

impl MotionTicker {
    fn spawn() -> Self {
        let (tx, frames) = mpsc::unbounded_channel();
        let (activity, observed) = tokio::sync::watch::channel(None);
        let in_flight = Arc::new(std::sync::atomic::AtomicBool::new(false));
        spawn_motion_ticker(tx, observed, Arc::clone(&in_flight));
        Self {
            frames,
            activity,
            in_flight,
        }
    }

    /// Waits for the next motion frame and returns what it carried.
    async fn next(&mut self) -> std::time::Duration {
        let message = tokio::time::timeout(std::time::Duration::from_secs(60), self.frames.recv())
            .await
            .expect("a frame arrives")
            .expect("the channel is open");
        let Message::MotionFrame { elapsed } = message else {
            panic!("the motion ticker only sends motion frames");
        };
        elapsed
    }

    /// What the event loop does once a frame has been reduced and painted.
    fn painted(&self) {
        self.in_flight
            .store(false, std::sync::atomic::Ordering::Release);
    }

    /// Whether anything at all arrives within `window`.
    async fn quiet_for(&mut self, window: std::time::Duration) -> bool {
        tokio::time::timeout(window, self.frames.recv())
            .await
            .is_err()
    }
}

#[tokio::test]
async fn the_motion_ticker_sends_frames_only_while_something_moves() {
    use std::time::Duration;
    let mut ticker = MotionTicker::spawn();
    assert!(
        ticker.quiet_for(Duration::from_millis(120)).await,
        "an asleep ticker sends nothing"
    );

    sync_ticker(&ticker.activity, true);
    for _ in 0..3 {
        let elapsed = ticker.next().await;
        assert!(
            elapsed >= crate::ui::motion::FRAME_INTERVAL,
            "a frame never claims less time than it waited"
        );
        ticker.painted();
    }

    sync_ticker(&ticker.activity, false);
    tokio::time::sleep(crate::ui::motion::FRAME_INTERVAL * 3).await;
    while ticker.frames.try_recv().is_ok() {}
    ticker.painted();
    assert!(
        ticker.quiet_for(Duration::from_millis(150)).await,
        "a settled ticker goes back to sleep"
    );
}

#[tokio::test]
async fn a_slow_loop_holds_at_most_one_motion_frame_and_loses_no_time() {
    use std::time::Duration;
    let mut ticker = MotionTicker::spawn();
    sync_ticker(&ticker.activity, true);
    ticker.next().await;

    // The loop is still painting that frame. However long it takes, nothing
    // else is queued in front of the keys that arrive meanwhile.
    let slow_paint = Duration::from_millis(300);
    tokio::time::sleep(slow_paint).await;
    assert!(
        ticker.frames.try_recv().is_err(),
        "no second frame while the first is in flight"
    );

    ticker.painted();
    let elapsed = ticker.next().await;
    assert!(
        elapsed >= slow_paint,
        "the next frame carries all the time the slow paint took, not 33 ms: {elapsed:?}"
    );
    assert!(
        ticker.in_flight.load(std::sync::atomic::Ordering::Acquire),
        "and is itself in flight until painted"
    );
}

#[tokio::test]
async fn a_restarted_motion_ticker_never_reports_the_time_it_slept() {
    use std::time::Duration;
    let mut ticker = MotionTicker::spawn();
    sync_ticker(&ticker.activity, true);
    ticker.next().await;
    ticker.painted();

    sync_ticker(&ticker.activity, false);
    let asleep = Duration::from_millis(600);
    tokio::time::sleep(asleep).await;
    while ticker.frames.try_recv().is_ok() {}
    ticker.painted();

    let restarted = std::time::Instant::now();
    sync_ticker(&ticker.activity, true);
    let elapsed = ticker.next().await;
    assert!(
        elapsed <= restarted.elapsed(),
        "a fresh start measures from the restart, not from before the sleep: {elapsed:?}"
    );
}

#[test]
fn a_benchmark_report_is_sent_once_even_when_the_task_ends_without_one() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    drop(BenchReport {
        tx: Some(tx),
        request: 7,
        target: crate::app::message::BenchTarget::Baseline,
    });
    let Ok(Message::QueryBenchLoaded {
        request, result, ..
    }) = rx.try_recv()
    else {
        panic!("a dropped report still reports");
    };
    assert_eq!(request, 7);
    assert!(result.is_err(), "an unfinished run reports a failure");
    assert!(rx.try_recv().is_err(), "exactly one report");

    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut report = BenchReport {
        tx: Some(tx),
        request: 8,
        target: crate::app::message::BenchTarget::Candidate,
    };
    report.send(Err(crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Connection,
        "fixture",
        "fixture",
    )));
    drop(report);
    assert!(rx.try_recv().is_ok());
    assert!(
        rx.try_recv().is_err(),
        "a sent report is not repeated on drop"
    );
}

#[tokio::test]
async fn active_bench_cancel_slot_isolates_runs_and_ignores_stale_cleanup() {
    let slot: ActiveBenchCancel = Arc::new(std::sync::Mutex::new(None));
    let cancel_a = crate::postgres::BenchmarkCancelHandle::new();
    let cancel_b = crate::postgres::BenchmarkCancelHandle::new();

    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((1, cancel_a.clone()));
    let guard_a = BenchCancelSlotGuard {
        slot: Arc::clone(&slot),
        cancel: cancel_a.clone(),
    };

    // If run B replaced run A in the slot, dropping A's guard must not clear B.
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((1, cancel_b.clone()));
    drop(guard_a);
    let held = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert!(
        held.as_ref()
            .is_some_and(|(req, handle)| *req == 1 && handle.ptr_eq(&cancel_b))
    );

    // Dropping B's guard clears the active slot cleanly.
    drop(BenchCancelSlotGuard {
        slot: Arc::clone(&slot),
        cancel: cancel_b.clone(),
    });
    assert!(
        slot.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none()
    );
}

#[tokio::test]
async fn spawn_cancel_query_bench_marks_active_handle_cancelled_without_blocking() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let slot: ActiveBenchCancel = Arc::new(std::sync::Mutex::new(None));
    let cancel = crate::postgres::BenchmarkCancelHandle::new();
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((42, cancel.clone()));

    spawn_cancel_query_bench(tx, Arc::clone(&slot), 42, cancel.clone());
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(cancel.is_cancelled());
    assert!(rx.try_recv().is_err(), "successful cancel sends no error");
}

#[tokio::test]
async fn doctor_probe_target_displays_target_session_attrs_when_not_any() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing_socket = dir.path().join("missing-pg-socket");
    let config = Config::default();

    let mut target = crate::connection::resolve(
        Some(&format!(
            "host={} target_session_attrs=read-only",
            missing_socket.display()
        )),
        &crate::connection::ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("resolve");
    if crate::platform::supports_unix_sockets() {
        let checks = probe_target(target, &config).await.expect("probe");
        let attrs_check = checks
            .iter()
            .find(|c| c.name == "target_session_attrs")
            .expect("target_session_attrs check must appear when != Any");
        assert_eq!(attrs_check.status, CheckStatus::Ok);
        assert!(
            attrs_check.detail.contains("read-only"),
            "{}",
            attrs_check.detail
        );
    } else {
        target = crate::connection::resolve(
            Some("host=127.0.0.1 target_session_attrs=any"),
            &crate::connection::ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &config.connection,
        )
        .expect("resolve");
    }

    if crate::platform::supports_unix_sockets() {
        let any_target = crate::connection::resolve(
            Some(&format!("host={}", missing_socket.display())),
            &crate::connection::ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &config.connection,
        )
        .expect("resolve");
        let any_checks = probe_target(any_target, &config).await.expect("probe");
        assert!(
            !any_checks.iter().any(|c| c.name == "target_session_attrs"),
            "target_session_attrs check is omitted for Any"
        );
    }
    let _ = target;
}

#[tokio::test]
async fn doctor_probe_target_displays_configured_session_timeouts() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing_socket = dir.path().join("missing-pg-socket");
    let config = Config::default();

    let target = if crate::platform::supports_unix_sockets() {
        crate::connection::resolve(
            Some(&format!(
                "host={} statement_timeout=30s lock_timeout=500ms idle_in_transaction_session_timeout=2m",
                missing_socket.display()
            )),
            &crate::connection::ConnectionArgs::default(),
            &EnvSnapshot::default(),
            &config.connection,
        )
        .expect("resolve")
    } else {
        return;
    };

    let checks = probe_target(target, &config).await.expect("probe");
    let stmt = checks
        .iter()
        .find(|c| c.name == "statement_timeout")
        .expect("statement_timeout check");
    assert_eq!(stmt.status, CheckStatus::Ok);
    assert_eq!(stmt.detail, "30s");
    let lock = checks
        .iter()
        .find(|c| c.name == "lock_timeout")
        .expect("lock_timeout check");
    assert_eq!(lock.status, CheckStatus::Ok);
    assert_eq!(lock.detail, "500ms");
    let idle = checks
        .iter()
        .find(|c| c.name == "idle_in_transaction_session_timeout")
        .expect("idle_in_transaction_session_timeout check");
    assert_eq!(idle.status, CheckStatus::Ok);
    assert_eq!(idle.detail, "2m");
}

#[tokio::test]
async fn doctor_probe_target_lists_multi_host_endpoints_and_skips_when_all_unreachable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing_a = dir.path().join("missing-pg-a");
    let missing_b = dir.path().join("missing-pg-b");
    let config = Config::default();

    let uri = if crate::platform::supports_unix_sockets() {
        format!("host={},{}", missing_a.display(), missing_b.display())
    } else {
        let listener1 = std::net::TcpListener::bind("127.0.0.1:0").expect("bind 1");
        let port1 = listener1.local_addr().expect("addr 1").port();
        let listener2 = std::net::TcpListener::bind("127.0.0.1:0").expect("bind 2");
        let port2 = listener2.local_addr().expect("addr 2").port();
        drop(listener1);
        drop(listener2);
        format!("postgres://app@127.0.0.1:{port1},127.0.0.1:{port2}/orders")
    };

    let target = crate::connection::resolve(
        Some(&uri),
        &crate::connection::ConnectionArgs::default(),
        &EnvSnapshot::default(),
        &config.connection,
    )
    .expect("resolve multi-host");
    let checks = probe_target(target, &config).await.expect("probe");
    let endpoints_check = checks
        .iter()
        .find(|c| c.name == "endpoints")
        .expect("endpoints check must appear for multi-host target");
    assert_eq!(endpoints_check.status, CheckStatus::Ok);
    assert!(
        endpoints_check.detail.contains("2 candidates"),
        "{}",
        endpoints_check.detail
    );
    let postgres_check = checks
        .iter()
        .find(|c| c.name == "postgres")
        .expect("postgres check must be present");
    assert_eq!(postgres_check.status, CheckStatus::Skipped);
}

#[test]
fn a_routine_answer_is_sent_once_even_when_the_task_ends_without_one() {
    let answer = |tx| RoutineAnswer {
        tx: Some(tx),
        request: 7,
        message: |request, result| Message::RoutineExecuted { request, result },
    };
    let (tx, mut rx) = mpsc::unbounded_channel();
    drop(answer(tx));
    let Ok(Message::RoutineExecuted { request, result }) = rx.try_recv() else {
        panic!("a dropped answer still answers");
    };
    assert_eq!(request, 7);
    assert!(result.unwrap_err().headline.contains("outcome is unknown"));
    assert!(rx.try_recv().is_err(), "exactly one answer");

    let (tx, mut rx) = mpsc::unbounded_channel();
    answer(tx).send(Err(Diagnostic::new(
        DiagnosticKind::Query,
        "fixture",
        "fixture",
    )));
    let Ok(Message::RoutineExecuted { result, .. }) = rx.try_recv() else {
        panic!("the answer arrives");
    };
    assert_eq!(result.unwrap_err().headline, "fixture");
    assert!(rx.try_recv().is_err(), "a sent answer is not repeated");
}

/// The screen learns of a lost connection whoever used it last, and also when
/// nobody did. An answer that is still on its way comes first.
#[test]
fn a_lost_connection_reaches_the_model_without_any_message_about_it() {
    let Some(target) = fixture_target() else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let connect = async |target: &ConnectionTarget| {
            notice_installed(
                session::connect(target, Duration::from_secs(90))
                    .await
                    .unwrap(),
            )
        };
        let user = connect(&target).await;
        let tree = connect(&target.for_object_tree()).await;
        let session: SessionSlot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&user))));
        let metadata: SessionSlot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&tree))));
        let mut model = Model::new(100);
        model.connection_generation = 1;
        model.connection = crate::app::ConnectionState::Connected(Box::new(user.info().clone()));
        let lost =
            |model: &Model| matches!(model.connection, crate::app::ConnectionState::Lost { .. });

        // The object tree's own connection says nothing about the user's. Its slot is
        // emptied once, so that reads go to the session and a new one can follow.
        assert!(
            retire_ended_metadata(&mut model, &session, &metadata)
                .await
                .is_none(),
            "it is still there"
        );
        tree.disconnect();
        assert!(Arc::ptr_eq(&reader(&session, &metadata), &session));
        poll_notice_sources(&mut model, &session, &metadata).await;
        assert!(!lost(&model));
        assert_eq!(
            retire_ended_metadata(&mut model, &session, &metadata).await,
            Some(user.connected_endpoint().clone())
        );
        assert_eq!(
            model.metadata_link,
            crate::app::model::MetadataLink::Ended,
            "the screen says so"
        );
        assert!(metadata.read().await.is_none());
        assert!(
            retire_ended_metadata(&mut model, &session, &metadata)
                .await
                .is_none(),
            "once"
        );
        // A new one in its place reads nothing again, so the tree stays as it is.
        assert!(
            update(
                &mut model,
                Message::MetadataConnection(crate::app::model::MetadataLink::Dedicated)
            )
            .is_empty()
        );

        // The server ends the session, and the client only listens.
        let pid = &user.info().backend_pid;
        let other = connect(&target).await;
        let sql = format!("SELECT pg_terminate_backend({pid})");
        let ended = other.execute(&sql, 1, JobId(9_960)).await;
        assert_eq!(ended.status, ExecutionStatus::Succeeded, "{ended:?}");
        for _ in 0..200 {
            if user.is_closed() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let mut waiting = model.clone();
        waiting.phase = crate::app::QueryPhase::Running {
            job: JobId(1),
            statements: 1,
        };
        poll_notice_sources(&mut waiting, &session, &metadata).await;
        assert!(!lost(&waiting), "its answer says what was lost");
        waiting.phase = crate::app::QueryPhase::Idle;
        assert!(poll_notice_sources(&mut waiting, &session, &metadata).await);
        assert!(lost(&waiting));

        // A connection that has been replaced is not the one on screen.
        let mut switched = model.clone();
        switched.connection_generation = 2;
        poll_notice_sources(&mut switched, &session, &metadata).await;
        assert!(!lost(&switched));

        assert!(poll_notice_sources(&mut model, &session, &metadata).await);
        assert!(lost(&model));
        assert!(!note_lost_connection(&mut model, Some(&user)), "said once");

        // When both have ended, the person connects again, and that opens both.
        let tree = connect(&target.for_object_tree()).await;
        tree.disconnect();
        *metadata.write().await = Some(tree);
        assert!(
            retire_ended_metadata(&mut model, &session, &metadata)
                .await
                .is_none()
        );
    });
}

/// Drives the executor's own route with both workbench connections open: the
/// user's session, and the object tree's read-only one.
#[test]
fn a_routine_call_keeps_its_writes_only_with_rollback_off() {
    let Some(target) = fixture_target() else {
        return;
    };
    let schema = format!("routine_route_{}", std::process::id());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let connect = async |target: &ConnectionTarget| {
            notice_installed(
                session::connect(target, Duration::from_secs(90))
                    .await
                    .unwrap(),
            )
        };
        let user = connect(&target).await;
        let tree = connect(&target.for_object_tree()).await;
        let session: SessionSlot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&user))));
        let metadata: SessionSlot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&tree))));
        let sql = async |sql: &str| {
            let done = user.execute(sql, 10, JobId(9_950)).await;
            assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
            done.statements
                .last()
                .and_then(|statement| statement.result_set.as_ref())
                .and_then(|set| set.rows.first())
                .map(|row| row[0].clone())
        };
        sql(&format!(
            "CREATE SCHEMA {schema};
             CREATE TABLE {schema}.log (n int);
             CREATE PROCEDURE {schema}.record_write() LANGUAGE sql
                 AS 'INSERT INTO {schema}.log VALUES (1)';
             CREATE PROCEDURE {schema}.slow() LANGUAGE sql AS 'SELECT pg_sleep(120)';"
        ))
        .await;
        let written = async || sql(&format!("SELECT count(*) FROM {schema}.log")).await;
        let count = |n: &str| Some(crate::query::Cell::Text(n.into()));

        let routines = tree.discover_routines(Some(&schema), None).await.unwrap();
        let generation = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let start = |name: &str, rollback: bool, accepted_on: u64| {
            let routine = routines.iter().find(|r| r.name == name).unwrap().clone();
            let options = crate::routine::RoutineExecutionOptions {
                args: std::collections::BTreeMap::new(),
                rollback_savepoint: rollback,
                timeout_ms: None,
            };
            let (tx, mut rx) = mpsc::unbounded_channel();
            let cancellation = StatementCancellation::new();
            spawn_execute_routine(
                tx,
                routine_slot(&options, &session, &metadata),
                1,
                Box::new(crate::routine::RoutineCall { routine, options }),
                ConnectionScope {
                    generation: Arc::clone(&generation),
                    request: accepted_on,
                },
                cancellation.clone(),
            );
            (cancellation, async move {
                let answer = tokio::time::timeout(Duration::from_secs(60), rx.recv()).await;
                let Ok(Some(Message::RoutineExecuted { result, .. })) = answer else {
                    panic!("one answer in time, got {answer:?}");
                };
                *result
            })
        };

        let kept = start("record_write", false, 1).1.await.unwrap();
        assert!(!kept.rolled_back);
        assert_eq!(written().await, count("1"), "rollback off keeps the write");

        // Twice: a failure must not leave the shared session in a transaction
        // that refuses everything after it.
        for _ in 0..2 {
            let refused = start("record_write", true, 1).1.await.unwrap_err();
            assert!(
                refused.headline.contains("read-only transaction"),
                "{}",
                refused.headline
            );
        }
        assert_eq!(written().await, count("1"), "rollback on keeps nothing");

        // Accepted on a connection that has since been replaced.
        let stale = start("record_write", false, 2).1.await.unwrap_err();
        assert!(stale.headline.contains("nothing was sent"), "{stale:?}");
        assert_eq!(written().await, count("1"));

        let (cancellation, answer) = start("slow", false, 1);
        tokio::time::sleep(Duration::from_millis(300)).await;
        cancellation.request_cancel().await.unwrap();
        assert_eq!(answer.await.unwrap_err().kind, DiagnosticKind::Cancelled);

        sql(&format!("DROP SCHEMA {schema} CASCADE")).await;
    });
}

/// Types values with the keys a user presses, and runs the call the reducer
/// returns on the executor's own route.
#[test]
fn a_value_typed_in_the_routine_runner_reaches_the_routine() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let Some(target) = fixture_target() else {
        return;
    };
    let schema = format!("routine_args_{}", std::process::id());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let connect = |target: &ConnectionTarget| {
        let opened = runtime.block_on(session::connect(target, Duration::from_secs(90)));
        notice_installed(opened.unwrap())
    };
    let user = connect(&target);
    let tree = connect(&target.for_object_tree());
    let sql = |sql: &str| {
        let done = runtime.block_on(user.execute(sql, 10, JobId(9_960)));
        assert_eq!(done.status, ExecutionStatus::Succeeded, "{sql}: {done:?}");
        let set = done.statements.last()?.result_set.as_ref()?;
        match set.rows.first()?.first()? {
            crate::query::Cell::Text(text) => Some(text.clone()),
            other => panic!("text, got {other:?}"),
        }
    };
    let press = |model: &mut Model, code: KeyCode| {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        let action = Keymap::new().resolve(&key).expect("a key the screen takes");
        update(model, Message::Action(action))
    };
    let type_value = |model: &mut Model, value: &str| {
        let typed = value.chars().map(KeyCode::Char);
        for code in [KeyCode::Char('u'), KeyCode::Char('v')]
            .into_iter()
            .chain(typed)
            .chain([KeyCode::Enter])
        {
            assert!(
                press(model, code).is_empty(),
                "typing {value:?} sends nothing"
            );
        }
    };
    let slot = |held: &Arc<InstalledSession>| -> SessionSlot {
        Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(held))))
    };
    let (session_slot, metadata_slot) = (slot(&user), slot(&tree));
    let send = |model: &mut Model| {
        let effects = press(model, KeyCode::Char('r'));
        let Ok(
            [
                Effect::ExecuteRoutine {
                    request,
                    generation,
                    call,
                },
            ],
        ) = <[Effect; 1]>::try_from(effects)
        else {
            panic!("one routine call");
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let answer = runtime.block_on(async {
            spawn_execute_routine(
                tx,
                routine_slot(&call.options, &session_slot, &metadata_slot),
                request,
                call,
                ConnectionScope {
                    generation: Arc::new(std::sync::atomic::AtomicU64::new(generation)),
                    request: generation,
                },
                StatementCancellation::new(),
            );
            tokio::time::timeout(Duration::from_secs(60), rx.recv()).await
        });
        update(model, answer.expect("in time").expect("one answer"));
    };
    let run = |model: &mut Model| {
        send(model);
        let runner = model.routine_runner.as_ref().unwrap();
        assert_eq!(runner.status_message, None);
        runner.last_result.clone().expect("the call succeeded")
    };

    let scenario = || {
        sql(&format!(
            "CREATE SCHEMA {schema};
             CREATE TABLE {schema}.kept (note text, code text, n int, tags text[]);
             CREATE FUNCTION {schema}.twin(anycompatible) RETURNS text LANGUAGE sql
                 AS 'INSERT INTO {schema}.kept VALUES (''chosen'') RETURNING note';
             CREATE FUNCTION {schema}.twin(text) RETURNS text LANGUAGE sql
                 AS 'INSERT INTO {schema}.kept VALUES (''other'') RETURNING note';
             CREATE PROCEDURE {schema}.keep(note text, code character, n integer DEFAULT 5,
                 VARIADIC tags text[] DEFAULT '{{}}') LANGUAGE sql
                 AS 'INSERT INTO {schema}.kept VALUES (note, code, n, tags)';
             CREATE FUNCTION {schema}.show(note text) RETURNS TABLE (quoted text, plain text)
                 LANGUAGE sql AS 'SELECT quote_nullable(note), note';"
        ));
        let take = || {
            sql(&format!(
                "WITH gone AS (DELETE FROM {schema}.kept RETURNING *)
                 SELECT concat_ws(' ', quote_nullable(note), quote_nullable(code), n, tags) FROM gone"
            ))
        };
        let mut model = Model::new(100);
        model.connection_generation = 1;
        update(
            &mut model,
            Message::Connected(Box::new(user.info().clone())),
        );
        update(
            &mut model,
            Message::Action(crate::app::Action::RoutineRunner),
        );
        let routines = runtime.block_on(tree.discover_routines(Some(&schema), None));
        let request = model.routine_runner_request;
        update(
            &mut model,
            Message::RoutinesLoaded {
                request,
                result: Box::new(routines),
            },
        );

        // With rollback off, what the procedure stores is what was typed.
        press(&mut model, KeyCode::Char('2'));
        press(&mut model, KeyCode::Char('s'));
        run(&mut model);
        assert_eq!(take().as_deref(), Some("NULL NULL 5 {}"), "nothing was set");

        press(&mut model, KeyCode::Down);
        type_value(&mut model, "abc");
        press(&mut model, KeyCode::Down);
        type_value(&mut model, "-42");
        press(&mut model, KeyCode::Down);
        type_value(&mut model, "{x,y}");
        for _ in 0..3 {
            press(&mut model, KeyCode::Up);
        }
        let injection = format!("x'); DROP TABLE {schema}.kept; --");
        for (typed, stored) in [
            ("007", "'007'".to_owned()),
            ("", "''".to_owned()),
            ("NULL", "'NULL'".to_owned()),
            ("'tis ", "'''tis '".to_owned()),
            (r"a\b", r"E'a\\b'".to_owned()),
            (&injection, format!("'{}'", injection.replace('\'', "''"))),
        ] {
            type_value(&mut model, typed);
            run(&mut model);
            assert_eq!(
                take(),
                Some(format!("{stored} 'abc' -42 {{x,y}}")),
                "{typed:?}"
            );
        }
        press(&mut model, KeyCode::Char('n'));
        run(&mut model);
        assert_eq!(take().as_deref(), Some("NULL 'abc' -42 {x,y}"));

        // With rollback on, a function gets it on the read-only session.
        press(&mut model, KeyCode::Char('s'));
        press(&mut model, KeyCode::Char('1'));
        press(&mut model, KeyCode::Down);
        press(&mut model, KeyCode::Char('2'));
        type_value(&mut model, "007");
        assert!(run(&mut model).rolled_back);

        // What comes back is shown as it is, inside quotes that `NULL` lacks.
        for (typed, shown) in [
            (Some("007"), "ROW: ''007'' \u{2502} '007' "),
            (Some(""), "ROW: '''' \u{2502} '' "),
            (Some("NULL"), "ROW: ''NULL'' \u{2502} 'NULL' "),
            (None, "ROW: 'NULL' \u{2502} NULL "),
        ] {
            match typed {
                Some(value) => type_value(&mut model, value),
                None => assert!(press(&mut model, KeyCode::Char('n')).is_empty()),
            }
            run(&mut model);
            let frame = crate::ui::layout::render_to_string(
                &model,
                &Keymap::new(),
                &model.presentation,
                100,
                30,
            );
            assert!(frame.contains(shown), "{typed:?} {shown}\n{frame}");
        }

        // PostgreSQL would run the other `twin` for the one on screen, so
        // neither runs, on either session.
        press(&mut model, KeyCode::Char('1'));
        press(&mut model, KeyCode::Down);
        press(&mut model, KeyCode::Char('2'));
        type_value(&mut model, "x");
        for _ in 0..2 {
            send(&mut model);
            let runner = model.routine_runner.as_ref().unwrap();
            let status = runner.status_message.as_deref().expect("a reason");
            let reason = format!("would run {schema}.twin(text) instead of {schema}.twin(any");
            assert!(status.contains(&reason), "{status}");
            assert!(runner.last_result.is_none());
            assert_eq!(take(), None);
            press(&mut model, KeyCode::Char('s'));
        }
        press(&mut model, KeyCode::Char('s'));
        press(&mut model, KeyCode::Char('1'));
        press(&mut model, KeyCode::Down);
        press(&mut model, KeyCode::Char('2'));
        type_value(&mut model, "x");
        run(&mut model);
        assert_eq!(
            take().as_deref(),
            Some("'other' NULL"),
            "the one that was chosen"
        );
    };
    // The fixture is shared, so a failure must not leave the schema behind.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(scenario));
    sql(&format!("DROP SCHEMA IF EXISTS {schema} CASCADE"));
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

/// `c` and then `r` are two effects of the event loop. What `c` cleared has to be
/// gone before the loop comes to `r`, not once some task gets its turn.
#[test]
fn notice_that_c_cleared_is_gone_before_the_next_key_is_handled() {
    let Some((runtime, opened)) = runtime_fixture(false) else {
        return;
    };
    let installed = notice_installed(opened);
    let slot = Arc::new(tokio::sync::RwLock::new(Some(Arc::clone(&installed))));
    runtime.block_on(async {
        installed.listen_channel("events").await.unwrap();
        for payload in ["read", "arrived since"] {
            installed
                .notify_channel("events", Some(payload))
                .await
                .unwrap();
        }
        // The server delivers what is waiting before it answers this.
        assert_eq!(
            installed.listening_channels().await,
            Some(vec!["events".to_owned()])
        );
        assert_eq!(installed.notifications().await.received(), 2);

        forget_notifications(&slot, 1).await;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let generation = Arc::new(std::sync::atomic::AtomicU64::new(1));
        assert_eq!(installed.notifications().await.received(), 1);
        spawn_poll_notifications(tx, slot, 7, generation, 1);
        let Some(Message::ForConnection { message, .. }) = rx.recv().await else {
            panic!("the read is answered");
        };
        let Message::NotificationsPolled {
            request: 7,
            notifications,
            channels: Some(channels),
        } = *message
        else {
            panic!("{message:?}");
        };
        assert_eq!(notifications.events[0].payload, "arrived since");
        assert_eq!(notifications.received(), 1);
        assert_eq!(channels, ["events"]);
    });
}

/// A Ctrl+C between the partial file and the first row stops the statement and is
/// reported. It used to end the client there, which left the file without a word.
#[cfg(unix)]
#[allow(clippy::print_stderr)]
#[test]
fn ctrl_c_right_after_the_partial_file_is_made_is_an_interrupted_export() {
    use std::process::Command;

    const DESTINATION: &str = "IGNATIUS_EARLY_CTRL_C_EXPORT";
    const REPORTED: &str = "the export was interrupted";
    let Some(target) = fixture_target() else {
        return;
    };

    // The signal goes to a process of its own, because it ends one that is not listening.
    if let Some(destination) = std::env::var_os(DESTINATION) {
        let options = crate::cli::output::OutputOptions {
            format: crate::cli::output::Format::Csv,
            ..Default::default()
        };
        let ended = tokio::runtime::Runtime::new().expect("a runtime").block_on(
            export_once_with_reservation_reported(
                target,
                &Config::default(),
                "SELECT pg_sleep(60)".to_owned(),
                None,
                || {
                    let export = crate::query::export::Export::create(
                        std::path::Path::new(&destination),
                        false,
                    )?;
                    let sent = Command::new("kill")
                        .args(["-INT", &std::process::id().to_string()])
                        .status()
                        .expect("press Ctrl+C");
                    assert!(sent.success());
                    Ok(export)
                },
                crate::cli::output::StreamWriter::new(options).expect("CSV streams"),
            ),
        );
        match ended.value {
            Ok(ExportOutcome::Interrupted { reason, .. }) => {
                assert_eq!(reason.kind, DiagnosticKind::Cancelled, "{reason:?}");
                eprintln!("{REPORTED}");
            }
            other => panic!("not an interrupted export: {other:?}"),
        }
        return;
    }

    let directory = tempfile::tempdir().expect("a directory");
    let child = Command::new(std::env::current_exe().expect("this test"))
        .args([
            "--exact",
            "cli::interactive::tests::ctrl_c_right_after_the_partial_file_is_made_is_an_interrupted_export",
            "--nocapture",
        ])
        .env(DESTINATION, directory.path().join("rows.csv"))
        .output()
        .expect("run the export");
    let said = String::from_utf8_lossy(&child.stderr);
    assert!(child.status.success(), "{:?}: {said}", child.status);
    assert!(said.contains(REPORTED), "{said}");
}

/// A client that takes no key any more cannot even be told to quit.
#[test]
fn a_key_reader_that_ends_by_itself_is_heard_and_one_that_a_quit_ends_is_not() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watching = || InputWatch {
        tx: tx.clone(),
        stop: Arc::clone(&stop),
    };
    let watch = watching();
    assert!(
        std::thread::spawn(move || {
            let _watch = watch;
            panic!("synthetic fault in the key reader");
        })
        .join()
        .is_err()
    );
    assert!(matches!(rx.try_recv(), Ok(Message::InputStopped)));
    drop(watching());
    assert!(
        matches!(rx.try_recv(), Ok(Message::InputStopped)),
        "a terminal that gives an error leaves the client as deaf"
    );
    let watch = watching();
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    drop(watch);
    assert!(rx.try_recv().is_err(), "a quit ends the thread as well");
    for (kept, told) in [(true, "offers the text"), (false, "is lost")] {
        let next = input_stopped(kept).next_action.expect("what to do");
        assert!(next.contains(told), "{next}");
    }
}

/// A history that cannot be read looked empty, and one that cannot be written
/// looked complete.
#[tokio::test]
async fn a_history_that_cannot_be_used_is_said() {
    let folder = tempfile::tempdir().expect("a folder where the file should be");
    let history = crate::history::History::at(folder.path(), 10);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (error_tx, mut error_rx) = mpsc::unbounded_channel();
    let (work, worker) = spawn_history_worker(tx, error_tx);
    let entry = crate::history::Entry::now(
        "app@localhost/orders",
        "orders",
        "local",
        "SELECT 1",
        crate::history::Outcome::Succeeded,
        Duration::ZERO,
    );
    work.send(HistoryWork::Load(history.clone())).expect("load");
    work.send(HistoryWork::Record { history, entry })
        .expect("record");
    drop(work);
    worker.await.expect("the worker goes on");
    assert!(matches!(rx.try_recv(), Ok(Message::HistoryLoaded(entries)) if entries.is_empty()));
    let told = error_rx.try_recv().expect("the list is not simply empty");
    assert!(told.headline.starts_with("could not read "), "{told:?}");
    let Ok(Message::HistoryRecorded { entry, recorded }) = rx.try_recv() else {
        panic!("the record is answered");
    };
    assert!(entry.is_none());
    assert!(recorded.note().expect("a note").contains("not be written"));
}
