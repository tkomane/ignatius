use super::*;
use crate::app::model::{ConnectionState, Model};
use crate::config::ThemeChoice;
use crate::connection::Environment;
use crate::postgres::{SessionInfo, TlsState};
use crate::query::result::{Execution, ExecutionStatus, JobId, ResultSet, StatementResult};
use crate::query::value::Cell;
use crate::ui::glyphs::{GlyphTier, Glyphs};
use crate::ui::theme::Theme;
use std::time::Duration;

#[test]
fn density_compact_removes_only_the_empty_grid_toolbar_row() {
    use crate::config::Density;
    for typed in [false, true] {
        for notice in 0..=4 {
            let mut model = connected_model(Environment::Local);
            model.size = (120, 40);
            model.focus = Focus::Results;
            let rows: Vec<Vec<Cell>> = (0..60)
                .map(|n| vec![Cell::Text(format!("density-row-{n}"))])
                .collect();
            let borrowed: Vec<&[Cell]> = rows.iter().map(Vec::as_slice).collect();
            with_rows(&mut model, &["value"], &borrowed);
            model.result_grid.show_types = typed;
            model.last_execution.as_mut().unwrap().statements[0]
                .result_set
                .as_mut()
                .unwrap()
                .column_types = vec![Some("text".into())];
            match notice {
                1 => model.result_grid.note = Some("Keep this notice".into()),
                2 => model.cell_update_notice = Some("Keep this notice".into()),
                3 => model.refresh_notice = Some("Keep this notice".into()),
                4 => {
                    model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Sent {
                        bytes: 1,
                        characters: 1,
                    })
                }
                _ => {}
            }
            let comfortable =
                render_to_string(&model, &Keymap::new(), &model.presentation, 120, 40);
            let count = |text: &str| {
                text.lines()
                    .filter(|line| line.contains("density-row-"))
                    .count()
            };
            let before = count(&comfortable);
            model.presentation = model.presentation.clone().with_density(Density::Compact);
            let compact = render_to_string(&model, &Keymap::new(), &model.presentation, 120, 40);
            assert_eq!(
                count(&compact),
                before + usize::from(notice == 0),
                "{typed}, {notice}"
            );
            assert_eq!(results_page(&model), count(&compact));
            assert!(
                notice == 0
                    || compact.contains(if notice == 4 {
                        "Sent 1 bytes"
                    } else {
                        "Keep this notice"
                    })
            );
            let data_y = compact
                .lines()
                .position(|line| line.contains("density-row-0"))
                .unwrap() as u16;
            let x = pane_geometry(&model, Rect::new(0, 0, 120, 40))
                .results
                .unwrap()
                .x
                + 6;
            assert_eq!(
                crate::ui::widgets::region_at(&model, Rect::new(0, 0, 120, 40), x, data_y),
                Some(crate::ui::widgets::Region::ResultsCell { row: 0, column: 0 })
            );
        }
    }
}

#[test]
fn density_render_override_controls_grid_spacing_without_changing_model() {
    let mut model = connected_model(Environment::Local);
    model.size = (120, 40);
    let rows: Vec<Vec<Cell>> = (0..60)
        .map(|n| vec![Cell::Text(format!("density-row-{n}"))])
        .collect();
    with_rows(
        &mut model,
        &["value"],
        &rows.iter().map(Vec::as_slice).collect::<Vec<_>>(),
    );
    let explicit = model
        .presentation
        .clone()
        .with_density(crate::config::Density::Compact);
    let count = |text: String| {
        text.lines()
            .filter(|line| line.contains("density-row-"))
            .count()
    };
    assert_eq!(
        count(render_to_string(&model, &Keymap::new(), &explicit, 120, 40)),
        count(render_to_string(
            &model,
            &Keymap::new(),
            &model.presentation,
            120,
            40
        )) + 1
    );
}

#[test]
fn density_password_prefers_margin_but_keeps_mask_and_guidance_at_40x8() {
    use crate::app::model::PasswordPrompt;
    use crate::config::Density;
    let mut model = Model::new(100);
    let mut prompt = PasswordPrompt::new("demo", "Try again");
    for ch in "secret".chars() {
        prompt.push(ch);
    }
    model.password_prompt = Some(prompt);
    for density in [Density::Comfortable, Density::Compact] {
        let p = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii).with_density(density);
        let text = render_to_string(&model, &Keymap::new(), &p, 40, 8);
        assert!(text.contains("Password: ******"), "{text}");
        assert!(text.contains("Enter") && text.contains("Esc"), "{text}");
        assert!(!text.contains("secret"));
        let larger = render_to_string(&model, &Keymap::new(), &p, 40, 12);
        let line = larger
            .lines()
            .find(|line| line.contains("Password") && line.contains("Enter"))
            .unwrap();
        let name = line.find("Password").unwrap();
        let x = line[..name].rfind('+').expect("prompt border");
        assert_eq!(
            x,
            if density == Density::Comfortable {
                2
            } else {
                1
            }
        );
    }
}

#[test]
fn density_preserves_previously_visible_wrapped_password_and_confirmation_inputs() {
    use crate::config::Density;
    let mut password = Model::new(100);
    let mut prompt = crate::app::model::PasswordPrompt::new(
        "demo",
        "This synthetic reason is long enough to wrap over three short terminal lines now.",
    );
    for ch in "abc".chars() {
        prompt.push(ch);
    }
    password.password_prompt = Some(prompt);
    let mut confirmation = connected_model(Environment::Production);
    confirmation.pending_run = Some(crate::app::model::PendingRun {
        sql: "DELETE FROM things;".into(),
        impact: crate::query::Impact::Destructive,
        typed: "partial-only".into(),
        required: "orders".into(),
        source: None,
    });
    for density in [Density::Comfortable, Density::Compact] {
        let p = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii).with_density(density);
        let password_text = render_to_string(&password, &Keymap::new(), &p, 40, 10);
        let confirmation_text = render_to_string(&confirmation, &Keymap::new(), &p, 100, 12);
        assert_eq!(
            (
                password_text.contains("Password: ***"),
                confirmation_text.contains("partial-only")
            ),
            (true, true),
            "{density:?}: password\n{password_text}\nconfirmation\n{confirmation_text}"
        );
    }
}

fn density_overlay_models() -> Vec<(&'static str, Model)> {
    use crate::app::model::*;
    let mut base = connected_model(Environment::Local);
    with_rows(
        &mut base,
        &["id", "value"],
        &[&[Cell::Text("1".into()), Cell::Text("example".into())]],
    );
    base.selected_column = 1;
    let mut cases = Vec::new();
    let mut m = base.clone();
    let mut p = PasswordPrompt::new("demo", "Try again");
    for c in "secret-marker".chars() {
        p.push(c);
    }
    m.password_prompt = Some(p);
    cases.push(("password", m));
    let mut m = base.clone();
    let mut p = ParameterPrompt::new("SELECT :value;".into(), None, vec!["value".into()]);
    for c in "secret-marker".chars() {
        p.push(c);
    }
    m.parameter_prompt = Some(p);
    cases.push(("parameter", m));
    let mut m = base.clone();
    m.name_prompt = Some(NamePrompt::for_query("demo", m.editor_submission(None)));
    cases.push(("name", m));
    let mut m = base.clone();
    m.pending_run = Some(PendingRun {
        sql: "SELECT 1;".into(),
        impact: crate::query::Impact::Read,
        typed: String::new(),
        required: String::new(),
        source: None,
    });
    cases.push(("run confirmation", m));
    let mut m = base.clone();
    m.pending_plan = Some(PendingPlan {
        sql: "SELECT 1;".into(),
        impact: crate::query::Impact::Read,
        typed: String::new(),
        required: String::new(),
    });
    cases.push(("plan confirmation", m));
    let mut m = base.clone();
    m.pending_copy = Some(PendingCopy {
        result_job: JobId(1),
        source_row: 0,
        column: 1,
        bytes: 7,
        characters: 7,
    });
    cases.push(("copy confirmation", m));
    let mut m = base.clone();
    m.update_prompt = Some(UpdatePrompt::new(
        update_candidate(),
        update_source(),
        update_relation(),
    ));
    cases.push(("update input", m));
    let mut m = base.clone();
    m.pending_update = Some(PendingUpdate {
        candidate: update_candidate(),
        relation: update_relation(),
        plan: update_plan(),
    });
    cases.push(("update review", m));
    let mut m = base.clone();
    m.inspector = Some(crate::app::inspect::Inspector::new());
    cases.push(("inspector", m));
    let mut m = base.clone();
    m.definition = Some(Definition {
        pending: None,
        heading: "demo".into(),
        definition: None,
        error: None,
        scroll: 0,
        include_drop: false,
    });
    cases.push(("definition", m));
    let mut m = base.clone();
    m.palette = Some(crate::app::palette::Palette::new(vec![
        crate::app::palette::PaletteEntry {
            label: "Example command".into(),
            detail: "F1".into(),
            group: "Session",
            command: crate::app::palette::PaletteCommand::Run(crate::app::Action::ToggleHelp),
        },
    ]));
    cases.push(("palette", m));
    let mut m = base.clone();
    m.connection_details = true;
    cases.push(("connection details", m));
    let mut m = base.clone();
    m.help_open = true;
    cases.push(("help", m));
    let mut m = base.clone();
    m.prefix_pending = true;
    cases.push(("chords", m));
    let mut m = base;
    m.editor.set_text("SEL");
    m.completion.menu = Some(crate::app::completion::CompletionMenu::new(
        crate::query::completion::complete("SEL", 3, None),
        true,
    ));
    cases.push(("completion", m));
    cases
}

#[test]
fn density_every_overlay_family_respects_preferred_margin_and_tiny_bounds() {
    use crate::config::Density;
    for (name, mut model) in density_overlay_models() {
        for density in [Density::Comfortable, Density::Compact] {
            let p = rich().with_density(density);
            let area = Rect::new(0, 0, 80, 80);
            let buffer = rendered_buffer(&model, &p, 80, 80);
            let background = p.theme.surface(Token::SurfaceOverlay).bg.unwrap();
            let cells: Vec<(u16, u16)> = (1..area.height.saturating_sub(1))
                .flat_map(|y| (0..area.width).map(move |x| (x, y)))
                .filter(|(x, y)| buffer[(*x, *y)].bg == background)
                .collect();
            assert!(!cells.is_empty(), "{name}");
            let margin = p.spacing().overlay_margin;
            assert!(
                cells.iter().all(|(x, y)| *x >= margin
                    && *y >= margin
                    && *x < area.width - margin
                    && *y < area.height - margin),
                "{name}: {density:?}"
            );
            for (width, height) in [
                (0, 0),
                (1, 1),
                (7, 3),
                (39, 7),
                (40, 8),
                (120, 40),
                (200, 80),
            ] {
                model.size = (width, height);
                let text = render_to_string(&model, &Keymap::new(), &p, width, height);
                assert!(
                    !text.contains("secret-marker"),
                    "{name} leaked an input value"
                );
            }
        }
    }
}

#[test]
fn density_inspector_definition_and_palette_viewports_follow_the_same_boxes() {
    use crate::config::Density;
    for density in [Density::Comfortable, Density::Compact] {
        let p = rich().with_density(density);
        let size = (80, 24);
        let area = Rect::new(0, 0, size.0, size.1);
        let inspector = inspector_box(area, &p);
        let definition = definition_box(area, &p);
        assert_eq!(
            inspector_viewport(size, &p),
            (
                usize::from(inspector.width.saturating_sub(4)),
                usize::from(inspector.height.saturating_sub(5))
            )
        );
        assert_eq!(
            definition_viewport(size, &p),
            (
                usize::from(definition.width.saturating_sub(4)),
                usize::from(definition.height.saturating_sub(6))
            )
        );
        let mut model = density_overlay_models()
            .into_iter()
            .find(|(name, _)| *name == "palette")
            .unwrap()
            .1;
        model.presentation = p.clone();
        let palette = model.palette.as_ref().unwrap();
        let pane = crate::ui::widgets::palette::palette_box(palette, &p, area);
        let y = pane.y + 2;
        assert_eq!(
            crate::ui::widgets::region_at(&model, area, pane.x + 2, y),
            Some(crate::ui::widgets::Region::OverlayItem { index: 0 })
        );
    }
}

#[test]
fn density_grid_column_padding_and_meaning_are_stable_at_all_depths_and_themes() {
    use crate::config::Density;
    use crate::ui::theme::ColorDepth;
    for choice in [
        ThemeChoice::Dark,
        ThemeChoice::Light,
        ThemeChoice::HighContrast,
    ] {
        for depth in [
            ColorDepth::TrueColor,
            ColorDepth::Indexed256,
            ColorDepth::Basic16,
            ColorDepth::None,
        ] {
            let mut mappings = Vec::new();
            for density in [Density::Comfortable, Density::Compact] {
                let mut model = connected_model(Environment::Local);
                model.size = (120, 40);
                model.focus = Focus::Results;
                model.presentation = presentation_at_depth(
                    choice,
                    depth != ColorDepth::None,
                    GlyphTier::Ascii,
                    depth,
                )
                .with_density(density);
                with_rows(
                    &mut model,
                    &["id", "value"],
                    &[&[Cell::Text("1".into()), Cell::Text("density-row".into())]],
                );
                let text = render_to_string(&model, &Keymap::new(), &model.presentation, 120, 40);
                assert!(
                    text.contains("SELECT 1;")
                        && text.contains("density-row")
                        && text.contains("LOCAL"),
                    "{choice:?}, {depth:?}, {density:?}"
                );
                let y = text
                    .lines()
                    .position(|line| line.contains("density-row"))
                    .unwrap() as u16;
                mappings.push(
                    (0..120)
                        .map(|x| {
                            match crate::ui::widgets::region_at(
                                &model,
                                Rect::new(0, 0, 120, 40),
                                x,
                                y,
                            ) {
                                Some(crate::ui::widgets::Region::ResultsCell {
                                    column, ..
                                }) => Some(column),
                                _ => None,
                            }
                        })
                        .collect::<Vec<_>>(),
                );
            }
            assert_eq!(mappings[0], mappings[1]);
        }
    }
}

#[test]
fn split_geometry_clamps_effective_rectangles_without_changing_preferences() {
    let mut model = Model::new(100);
    model.splits.sidebar_cells = Some(60);
    model.splits.editor_rows = Some(35);
    let preferences = model.splits;
    for area in [Rect::new(7, 9, 80, 24), Rect::new(7, 9, 120, 40)] {
        let geometry = pane_geometry(&model, area);
        let objects = geometry.objects.unwrap();
        let editor = geometry.editor.unwrap();
        let results = geometry.results.unwrap();
        assert!((20..=60).contains(&objects.width));
        assert!(editor.width >= 30 && editor.height >= 3 && results.height >= 3);
        assert_eq!(editor.height + results.height, geometry.body.height);
        assert_eq!(objects.width + editor.width, geometry.body.width);
        assert_eq!(editor.x, objects.right());
        assert_eq!(results.y, editor.bottom());
        assert_eq!(geometry.header.y, area.y);
        assert_eq!(geometry.footer.bottom(), area.bottom());
        assert_eq!(model.splits, preferences);
    }
    let small = pane_geometry(&model, Rect::new(0, 0, 80, 24));
    assert_eq!(small.objects.unwrap().width, 50);
    assert_eq!(small.editor.unwrap().height, 19);
    let large = pane_geometry(&model, Rect::new(0, 0, 120, 40));
    assert_eq!(large.objects.unwrap().width, 60);
    assert_eq!(large.editor.unwrap().height, 35);
}

#[test]
fn split_geometry_is_safe_for_empty_small_and_large_rectangles() {
    let mut model = Model::new(100);
    model.splits.sidebar_cells = Some(u16::MAX);
    model.splits.editor_rows = Some(u16::MAX);
    for width in [0, 1, 39, 40, 79, 80, 120, u16::MAX] {
        for height in [0, 1, 7, 8, 23, 24, 40, u16::MAX] {
            let area = Rect::new(0, 0, width, height);
            let geometry = pane_geometry(&model, area);
            for pane in [geometry.objects, geometry.editor, geometry.results]
                .into_iter()
                .flatten()
            {
                assert!(area.contains(pane.as_position()));
                assert!(pane.right() <= area.right() && pane.bottom() <= area.bottom());
            }
            model.size = (width, height);
            assert!(
                editor_page(&model) >= 1 && results_page(&model) >= 1 && objects_page(&model) >= 1
            );
        }
    }
    for size in [(0, 0), (1, 1), (39, 7), (40, 8), (79, 23)] {
        model.size = size;
        let _ = render_to_string(&model, &Keymap::new(), &rich(), size.0, size.1);
    }
}

#[test]
fn split_zoom_rendered_buffers_keep_one_body_pane_and_current_key_hint() {
    use crate::app::{Action, Message, update};
    let mut model = connected_model(Environment::Local);
    model.size = (120, 40);
    let mut keys = std::collections::BTreeMap::new();
    keys.insert(
        "zoom-pane".into(),
        crate::config::schema::KeySpec::One("alt+f12".into()),
    );
    let keymap = Keymap::from_config(&keys).unwrap();
    for focus in [Focus::Editor, Focus::Results, Focus::Objects] {
        model.focus = focus;
        update(&mut model, Message::Action(Action::ZoomPane));
        let geometry = pane_geometry(&model, Rect::new(0, 0, 120, 40));
        assert_eq!(
            [geometry.objects, geometry.editor, geometry.results]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
            vec![geometry.body]
        );
        let text = render_to_string(&model, &keymap, &rich(), 120, 40);
        assert!(text.contains("(zoomed)"), "{text}");
        assert!(text.contains("Alt+F12 Zoom/restore"), "{text}");
        update(&mut model, Message::Action(Action::ZoomPane));
    }
}

#[test]
fn split_completion_popup_follows_the_visible_editor_caret() {
    let mut model = connected_model(Environment::Local);
    model.size = (120, 40);
    model
        .editor
        .set_text(format!("{}SEL", "-- line\n".repeat(29)));
    let result =
        crate::query::completion::complete(model.editor.text(), model.editor.cursor(), None);
    assert_eq!(result.candidates.len(), 1);
    model.completion.menu = Some(crate::app::completion::CompletionMenu::new(result, true));
    let popup_row = |model: &Model| {
        render_to_string(model, &Keymap::new(), &rich(), 120, 40)
            .lines()
            .position(|line| line.contains("Complete"))
            .expect("completion title")
    };
    assert_eq!(popup_row(&model), 15);
    model.splits.editor_rows = Some(19);
    assert_eq!(popup_row(&model), 19);
    model.splits.zoomed = true;
    assert_eq!(
        popup_row(&model),
        23,
        "preferred outer clearance puts the popup above the caret near the bottom"
    );
}

#[test]
fn split_minimum_compact_error_keeps_headline_source_and_hit_geometry() {
    use crate::ui::widgets::{Region, region_at};
    let mut model = connected_model(Environment::Local);
    model.size = (40, 8);
    model.editor.set_text("SELECT 1;");
    model.error = Some(crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Query,
        "Short error.",
        "a synthetic operation",
    ));
    let area = Rect::new(0, 0, 40, 8);
    for presentation in [
        rich(),
        presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
    ] {
        let text = render_to_string(&model, &Keymap::new(), &presentation, 40, 8);
        assert!(text.contains("Short error."), "{text}");
        assert!(text.contains("SELECT 1;"), "{text}");
    }
    let geometry = pane_geometry(&model, area);
    let diagnostic = geometry.results.unwrap();
    let editor = geometry.editor.unwrap();
    assert_eq!(diagnostic.height, 3);
    assert_eq!(editor.height, 3);
    assert_eq!(diagnostic.bottom(), editor.y);
    assert_eq!(
        region_at(&model, area, editor.x + 5, editor.y + 1),
        Some(Region::EditorText { line: 1, column: 1 })
    );
    assert_eq!(
        region_at(&model, area, diagnostic.x + 5, diagnostic.y + 1),
        None
    );
}

/// Keeps the two pre-existing tests that render a buffer colour-exact on
/// their original call shape: they choose a presentation explicitly rather
/// than reading the model's.
fn render(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    super::render_with(model, keymap, presentation, area, buf);
}

fn presentation(theme: ThemeChoice, color: bool, tier: GlyphTier) -> Presentation {
    Presentation::new(Theme::new(theme, color), Glyphs::new(tier), false)
}

fn presentation_at_depth(
    theme: ThemeChoice,
    color: bool,
    tier: GlyphTier,
    depth: crate::ui::theme::ColorDepth,
) -> Presentation {
    Presentation::new(
        Theme::new(theme, color).with_depth(depth),
        Glyphs::new(tier),
        false,
    )
}

/// Renders a frame to a buffer so tests can inspect cell styles, not just
/// the words.
fn rendered_buffer(model: &Model, presentation: &Presentation, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    render_with(model, &Keymap::new(), presentation, area, &mut buf);
    buf
}

/// The richest presentation: colour, icons, motion.
fn rich() -> Presentation {
    presentation(ThemeChoice::Dark, true, GlyphTier::Nerd)
}

fn session(environment: Environment, tls: TlsState) -> Box<SessionInfo> {
    Box::new(SessionInfo {
        target: "app@localhost:5432/orders".into(),
        database: "orders".into(),
        user: "app".into(),
        server_version: "18.6".into(),
        backend_pid: "42".into(),
        search_path: "public".into(),
        read_only: false,
        tls,
        environment,
        statement_timeout: None,
        lock_timeout: None,
        idle_in_transaction_session_timeout: None,
    })
}

fn connected_model(environment: Environment) -> Model {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session(environment, TlsState::Disabled));
    model.editor.set_text("SELECT 1;");
    model
}

#[test]
fn completion_menu_is_cursor_adjacent_and_readable_in_ascii_mode() {
    let mut model = connected_model(Environment::Local);
    model.completion.catalog = crate::app::completion::CatalogStatus::Ready {
        catalog: crate::query::completion::CompletionCatalog {
            objects: vec![crate::query::completion::CatalogObject {
                kind: crate::query::completion::CatalogObjectKind::Table,
                schema: "public".into(),
                name: "orders".into(),
                readable: true,
                detail: None,
            }],
            relations: Vec::new(),
            ..Default::default()
        },
        loaded_at: "2026-09-04 10:00:00 +02:00".into(),
    };
    model.editor.set_text("SELECT * FROM ord");
    crate::app::update::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Complete),
    );

    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        100,
        30,
    );
    assert!(text.contains("Complete"), "{text}");
    assert!(text.contains("orders"), "{text}");
    assert!(text.contains("table"), "{text}");
    assert!(text.contains("Enter Accept"), "{text}");
    assert!(
        text.is_ascii(),
        "ASCII mode must not need Unicode: {text:?}"
    );
}

#[test]
fn deferred_completion_shows_recovery_and_the_cached_choice_at_narrow_sizes() {
    use crate::app::completion::CatalogStatus;
    use crate::postgres::session::CatalogueDeferral;
    use crate::query::completion::{CatalogObject, CatalogObjectKind, CompletionCatalog};

    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let mut model = connected_model(Environment::Local);
    model.completion.catalog = CatalogStatus::Ready {
        catalog: CompletionCatalog {
            objects: vec![CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "public".into(),
                name: "orders".into(),
                readable: true,
                detail: None,
            }],
            relations: Vec::new(),
            ..CompletionCatalog::default()
        },
        loaded_at: "previous snapshot".into(),
    };
    model.completion.begin_loading();
    model.completion.defer(CatalogueDeferral::Transaction);
    model.editor.set_text("SELECT * FROM ord");

    for height in [8, 20] {
        model.size = (40, height);
        crate::app::update::update(
            &mut model,
            crate::app::Message::Action(crate::app::Action::Complete),
        );
        let text = render_to_string(&model, &Keymap::new(), &p, 40, height);
        assert!(text.contains("Catalogue deferred"), "{text}");
        assert!(text.contains("End transaction, then reload."), "{text}");
        assert!(text.contains("orders"), "{text}");
        if height == 20 {
            let result = &model
                .completion
                .menu
                .as_ref()
                .expect("completion menu")
                .result;
            let counts = format!(
                "{} of {} shown",
                result.candidates.len(),
                result.matching_count
            );
            assert!(text.contains(&counts), "{text}");
        }
    }
}

fn with_rows(model: &mut Model, columns: &[&str], rows: &[&[Cell]]) {
    let mut set = ResultSet::new(columns.iter().map(|c| (*c).to_owned()).collect(), 100);
    for row in rows {
        set.push((*row).to_vec());
    }
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(rows.len() as u64),
            elapsed: Duration::from_millis(87),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(90),
        error: None,

        transaction: crate::query::result::TransactionState::Autocommit,
    });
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

fn update_candidate() -> crate::app::model::UpdateCandidate {
    crate::app::model::UpdateCandidate {
        result_job: JobId(1),
        source_row: 0,
        result_column: 1,
        source_sql: "SELECT order_id, note FROM public.orders".into(),
    }
}

fn update_source() -> crate::query::UpdateSource {
    crate::query::parse_update_source(
        "SELECT order_id, note FROM public.orders",
        &["order_id".into(), "note".into()],
        1,
    )
    .expect("direct update source")
}

fn update_plan() -> crate::query::UpdatePlan {
    crate::query::plan_update(
        &update_source(),
        "public",
        "orders",
        &["order_id".into(), "note".into()],
        &[Cell::Text("7".into()), Cell::Text("old".into())],
        &[
            crate::query::UpdateColumn {
                name: "order_id".into(),
                primary_key: true,
            },
            crate::query::UpdateColumn {
                name: "note".into(),
                primary_key: false,
            },
        ],
        "new note",
    )
    .expect("update plan")
}

#[test]
fn cell_update_value_prompt_names_literal_semantics_and_review_boundary() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    model.last_sql = Some("SELECT order_id, note FROM public.orders".into());
    with_rows(
        &mut model,
        &["order_id", "note"],
        &[&[Cell::Text("7".into()), Cell::Text("old".into())]],
    );
    model.update_prompt = Some(crate::app::model::UpdatePrompt::new(
        update_candidate(),
        update_source(),
        update_relation(),
    ));
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("Edit result cell"), "{text}");
    assert!(text.contains("Replacement"), "{text}");
    assert!(text.contains("empty string"), "{text}");
    assert!(text.contains("literal text"), "{text}");
    assert!(text.contains("Nothing is sent"), "{text}");
}

#[test]
fn cell_update_review_shows_the_exact_bound_statement_and_no_send_claim() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    model.last_sql = Some("SELECT order_id, note FROM public.orders".into());
    with_rows(
        &mut model,
        &["order_id", "note"],
        &[&[Cell::Text("7".into()), Cell::Text("old".into())]],
    );
    let plan = update_plan();
    model.pending_update = Some(crate::app::model::PendingUpdate {
        candidate: update_candidate(),
        relation: update_relation(),
        plan,
    });
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("Review generated UPDATE"), "{text}");
    assert!(text.contains("Exact bound statement"), "{text}");
    assert!(text.contains("UPDATE \"public\".\"orders\""), "{text}");
    assert!(text.contains("new note"), "{text}");
    assert!(
        text.contains("verifies the observed cell value is still unchanged"),
        "{text}"
    );
    assert!(text.contains("Nothing has been sent yet"), "{text}");
    assert!(text.contains("will not be rerun automatically"), "{text}");
}

#[test]
fn the_full_layout_shows_connection_environment_tls_and_hints() {
    let model = connected_model(Environment::Local);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);

    assert!(text.contains("Ignatius"), "{text}");
    assert!(
        text.contains("[LOCAL]"),
        "environment must be a visible word"
    );
    assert!(text.contains("app@localhost:5432/orders"));
    assert!(
        !text.contains("TLS off"),
        "steady-state routine TLS is suppressed in the US8 quiet header"
    );
    assert!(text.contains("Editor"));
    assert!(text.contains("Results"));
    assert!(text.contains("Ready"));
    assert!(text.contains("Ctrl+R"), "the run key must be discoverable");
    assert!(
        text.contains("Ctrl+P"),
        "the command palette must be discoverable"
    );
}

#[test]
fn a_production_connection_is_unmistakable_without_colour_or_icons() {
    let model = connected_model(Environment::Production);
    let text = render_to_string(
        &model,
        &Keymap::new(),
        // The bare tier: no colour, no icons, no Unicode.
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        100,
        30,
    );
    assert!(text.contains("[PROD]"), "production marker missing: {text}");
}

#[test]
fn every_theme_colour_and_glyph_tier_renders_the_same_meaning() {
    let mut model = connected_model(Environment::Production);
    with_rows(&mut model, &["n"], &[&[Cell::Null]]);
    for theme in [
        ThemeChoice::Dark,
        ThemeChoice::Light,
        ThemeChoice::HighContrast,
    ] {
        for depth in [
            crate::ui::theme::ColorDepth::TrueColor,
            crate::ui::theme::ColorDepth::Indexed256,
            crate::ui::theme::ColorDepth::Basic16,
            crate::ui::theme::ColorDepth::None,
        ] {
            for tier in [GlyphTier::Ascii, GlyphTier::Unicode, GlyphTier::Nerd] {
                let color = depth != crate::ui::theme::ColorDepth::None;
                let text = render_to_string(
                    &model,
                    &Keymap::new(),
                    &presentation_at_depth(theme, color, tier, depth),
                    100,
                    30,
                );
                let context = format!("{theme:?}/{depth:?}/{tier:?}");
                assert!(text.contains("[PROD]"), "{context}");
                assert!(text.contains("[null]"), "{context}");
                assert!(text.contains("Ready"), "{context}");
                assert!(text.contains("Results"), "{context}");
            }
        }
    }
}

#[test]
fn every_cell_is_painted_at_depths_that_paint_surfaces() {
    let mut model = connected_model(Environment::Local);
    with_rows(&mut model, &["id"], &[&[Cell::Text("1".into())]]);

    for theme in [
        ThemeChoice::Dark,
        ThemeChoice::Light,
        ThemeChoice::HighContrast,
    ] {
        for depth in [
            crate::ui::theme::ColorDepth::TrueColor,
            crate::ui::theme::ColorDepth::Indexed256,
        ] {
            let presentation = presentation_at_depth(theme, true, GlyphTier::Nerd, depth);
            let buf = rendered_buffer(&model, &presentation, 100, 30);
            for y in 0..buf.area.height {
                for x in 0..buf.area.width {
                    let bg = buf[(x, y)].style().bg;
                    assert!(
                        matches!(bg, Some(colour) if colour != ratatui::style::Color::Reset),
                        "{theme:?}/{depth:?}: cell ({x},{y}) shows the terminal background: {bg:?}"
                    );
                }
            }
        }

        for depth in [
            crate::ui::theme::ColorDepth::Basic16,
            crate::ui::theme::ColorDepth::None,
        ] {
            let presentation = presentation_at_depth(theme, true, GlyphTier::Unicode, depth);
            let buf = rendered_buffer(&model, &presentation, 100, 30);
            for y in 0..buf.area.height {
                for x in 0..buf.area.width {
                    let bg = buf[(x, y)].style().bg;
                    assert!(
                        matches!(bg, None | Some(ratatui::style::Color::Reset)),
                        "{theme:?}/{depth:?}: cell ({x},{y}) paints a surface it must not: {bg:?}"
                    );
                }
            }
        }
    }

    // An overlay owns most of the frame and must still leave no cell on the
    // terminal's own background.
    model.help_open = true;
    let presentation = presentation_at_depth(
        ThemeChoice::Dark,
        true,
        GlyphTier::Nerd,
        crate::ui::theme::ColorDepth::TrueColor,
    );
    let buf = rendered_buffer(&model, &presentation, 100, 30);
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            let bg = buf[(x, y)].style().bg;
            assert!(
                matches!(bg, Some(colour) if colour != ratatui::style::Color::Reset),
                "help overlay: cell ({x},{y}) shows the terminal background: {bg:?}"
            );
        }
    }
}

#[test]
fn icons_decorate_words_rather_than_replacing_them() {
    let mut model = connected_model(Environment::Production);
    with_rows(&mut model, &["id"], &[&[Cell::Text("1".into())]]);
    let decorated = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    let bare = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, true, GlyphTier::Ascii),
        100,
        30,
    );

    for word in ["Ignatius", "[PROD]", "Editor", "Results", "Ready", "Ctrl+R"] {
        assert!(bare.contains(word), "{word} missing from the bare tier");
        assert!(
            decorated.contains(word),
            "{word} lost when icons were added"
        );
    }
}

#[test]
fn ascii_mode_emits_no_characters_outside_ascii() {
    let mut model = connected_model(Environment::Local);
    with_rows(
        &mut model,
        &["id", "note"],
        &[
            &[Cell::Text("1".into()), Cell::Text("first".into())],
            &[Cell::Text("2".into()), Cell::Null],
        ],
    );
    model.focus = Focus::Results;
    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, true, GlyphTier::Ascii),
        100,
        30,
    );
    assert!(
        text.is_ascii(),
        "non-ASCII reached ASCII mode: {:?}",
        text.chars().filter(|c| !c.is_ascii()).collect::<String>()
    );
}

#[test]
fn results_show_row_numbers_headers_values_and_a_count() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(
        &mut model,
        &["customer_id", "total"],
        &[
            &[Cell::Text("10482".into()), Cell::Text("1245.00".into())],
            &[Cell::Text("10483".into()), Cell::Null],
        ],
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);

    assert!(text.contains("customer_id"), "{text}");
    assert!(text.contains("10482"));
    assert!(text.contains("1245.00"));
    assert!(text.contains("2 rows"), "the row count must be visible");
    assert!(text.contains("87 ms"), "elapsed time must be visible");
    assert!(
        text.contains("[null]"),
        "NULL must be distinguishable: {text}"
    );

    // The row number is drawn in a gutter to the left of the first value.
    let grid_line = text
        .lines()
        .find(|l| l.contains("10482"))
        .expect("the first row is drawn");
    let number_at = grid_line.find(" 1 ").expect("row number drawn");
    let value_at = grid_line.find("10482").expect("value drawn");
    assert!(
        number_at < value_at,
        "the row number must precede the row: {grid_line:?}"
    );
}

#[test]
fn copy_confirmation_names_the_cell_and_size_without_rendering_the_value() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    model.clipboard_osc52 = true;
    with_rows(
        &mut model,
        &["id", "secret_note"],
        &[&[
            Cell::Text("1".into()),
            Cell::Text("sensitive-result".into()),
        ]],
    );
    model.selected_column = 1;
    crate::app::update::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::CopyValue),
    );

    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("Confirm copy"), "{text}");
    assert!(text.contains("Cell: row 1"), "{text}");
    assert!(text.contains("column 2 (secret_note)"), "{text}");
    assert!(text.contains("16 UTF-8 bytes, 16 characters"), "{text}");
    assert!(text.contains("terminal clipboard sequence"), "{text}");
    assert!(
        text.contains("never reads or clears the clipboard"),
        "{text}"
    );
    assert!(text.contains("acceptance is unconfirmed"), "{text}");
    assert!(text.contains("Enter/Ctrl+R to send once"), "{text}");
    assert!(
        !text.contains("sensitive-result"),
        "the confirmation must not display the raw value: {text}"
    );

    let ascii = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        120,
        34,
    );
    assert!(ascii.is_ascii(), "{ascii:?}");
    assert!(ascii.contains("Confirm copy"), "{ascii}");
    assert!(ascii.contains("16 UTF-8 bytes"), "{ascii}");
}

#[test]
fn clipboard_outcomes_are_visible_without_claiming_acceptance() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(
        &mut model,
        &["id", "value"],
        &[&[Cell::Text("1".into()), Cell::Text("ready".into())]],
    );
    for (notice, needle) in [
        (crate::app::model::ClipboardNotice::Disabled, "Copy is off"),
        (
            crate::app::model::ClipboardNotice::Null,
            "SQL NULL has no text value",
        ),
        (
            crate::app::model::ClipboardNotice::TooLarge { bytes: 2_000_000 },
            "over the 1 MiB copy limit",
        ),
        (
            crate::app::model::ClipboardNotice::OverLimit,
            "This copy is over the 1 MiB copy limit",
        ),
        (
            crate::app::model::ClipboardNotice::Stale,
            "selected result changed",
        ),
        (
            crate::app::model::ClipboardNotice::Sent {
                bytes: 5,
                characters: 5,
            },
            "clipboard acceptance is unconfirm",
        ),
    ] {
        model.clipboard_notice = Some(notice.clone());
        let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
        assert!(text.contains(needle), "{notice:?}: {text}");
    }
}

#[test]
fn format_outcomes_are_visible_in_the_editor_status_rail() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Editor;
    for (notice, needle) in [
        (
            crate::app::model::FormatNotice::Applied {
                before_lines: 1,
                after_lines: 4,
            },
            "Formatted SQL",
        ),
        (
            crate::app::model::FormatNotice::AlreadyFormatted,
            "already formatted",
        ),
        (crate::app::model::FormatNotice::Empty, "no SQL to format"),
        (
            crate::app::model::FormatNotice::Refused {
                message: "Format skipped: close the string literal and try again.".into(),
            },
            "Format skipped",
        ),
    ] {
        model.format_notice = Some(notice);
        for (presentation, width, height) in [
            (rich(), 120, 30),
            (
                presentation(ThemeChoice::Dark, true, GlyphTier::Unicode),
                60,
                20,
            ),
            (
                presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
                40,
                12,
            ),
            (
                Presentation::new(
                    Theme::new(ThemeChoice::HighContrast, false),
                    Glyphs::new(GlyphTier::Ascii),
                    true,
                ),
                40,
                12,
            ),
        ] {
            let text = render_to_string(&model, &Keymap::new(), &presentation, width, height);
            assert!(text.contains(needle), "{needle}: {text}");
            if width == 40 {
                assert!(
                    text.is_ascii(),
                    "ASCII format notice leaked glyphs: {text:?}"
                );
            }
        }
    }
}

#[test]
fn result_grid_shows_truthful_types_and_unavailable_metadata() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(
        &mut model,
        &["id", "label", "payload"],
        &[&[
            Cell::Text("7".into()),
            Cell::Text("ready".into()),
            Cell::Null,
        ]],
    );
    model.last_execution.as_mut().expect("execution").statements[0]
        .result_set
        .as_mut()
        .expect("result")
        .set_column_types(vec![Some("int4".into()), Some("text".into()), None]);

    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("int4"), "the available type is shown: {text}");
    assert!(text.contains("text"), "the second type is shown: {text}");
    assert!(
        text.contains("unavailable"),
        "missing metadata is named rather than inferred: {text}"
    );
    assert!(
        text.contains("types: partial"),
        "the state is explicit: {text}"
    );
}

#[test]
fn result_grid_wide_views_keep_source_identity_and_degrade_to_ascii() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(
        &mut model,
        &["id", "hidden", "name", "unused", "amount", "status"],
        &[
            &[
                Cell::Text("1".into()),
                Cell::Text("secret".into()),
                Cell::Text("Ada".into()),
                Cell::Text("discard".into()),
                Cell::Text("9007199254740993".into()),
                Cell::Text("ready".into()),
            ],
            &[
                Cell::Text("2".into()),
                Cell::Text("secret-2".into()),
                Cell::Text("Grace".into()),
                Cell::Text("discard-2".into()),
                Cell::Text("9007199254740992".into()),
            ],
        ],
    );
    model.last_execution.as_mut().expect("execution").statements[0]
        .result_set
        .as_mut()
        .expect("result")
        .set_column_types(vec![
            Some("int4".into()),
            None,
            Some("text".into()),
            None,
            Some("numeric".into()),
            Some("text".into()),
        ]);
    assert!(model.result_grid.toggle_column(1, 6));
    assert!(model.result_grid.toggle_column(3, 6));
    model.result_grid.freeze_first = true;
    model.selected_column = 5;

    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        180,
        24,
    );
    assert!(
        text.is_ascii(),
        "ASCII mode must be entirely ASCII: {text:?}"
    );
    assert!(
        text.contains("shown 4/6 columns"),
        "hidden count is visible: {text}"
    );
    assert!(
        text.contains("freeze first: on"),
        "freeze state is visible: {text}"
    );
    assert!(
        text.contains("Ctrl+K g"),
        "the control path is visible: {text}"
    );
    assert!(
        text.contains("status"),
        "the selected source column is reachable: {text}"
    );
    assert!(
        !text.contains("secret"),
        "a hidden source column was drawn: {text}"
    );
    assert!(
        !text.contains("discard"),
        "another hidden source column was drawn: {text}"
    );
    assert!(
        text.contains("[missing]"),
        "a short row is marked as missing rather than shifted: {text}"
    );

    let narrow = render_to_string(&model, &Keymap::new(), &rich(), 80, 24);
    assert!(
        narrow.contains("status"),
        "a narrow window still reaches the selected column: {narrow}"
    );
}

#[test]
fn hostile_type_labels_cannot_emit_terminal_controls() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(&mut model, &["\x1b[31mname"], &[&[Cell::Text("ok".into())]]);
    model.last_execution.as_mut().expect("execution").statements[0]
        .result_set
        .as_mut()
        .expect("result")
        .set_column_types(vec![Some("text\x1b[2J".into())]);
    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        100,
        24,
    );
    assert!(!text.contains('\x1b'), "terminal control reached the grid");
}

#[test]
fn minimum_results_keep_a_typed_row_and_match_pointer_and_page_geometry() {
    use crate::config::Density;
    use crate::ui::widgets::{Region, region_at};

    for density in [Density::Comfortable, Density::Compact] {
        let mut model = connected_model(Environment::Local);
        model.size = (40, 8);
        model.focus = Focus::Results;
        model.presentation =
            presentation(ThemeChoice::Dark, false, GlyphTier::Ascii).with_density(density);
        with_rows(
            &mut model,
            &["batch_prefix"],
            &[
                &[Cell::Text("271828".into())],
                &[Cell::Text("314159".into())],
            ],
        );
        model.last_execution.as_mut().unwrap().statements[0]
            .result_set
            .as_mut()
            .unwrap()
            .set_column_types(vec![Some("int4".into())]);

        let area = Rect::new(0, 0, 40, 8);
        let keymap = Keymap::new();
        let compact = render_to_string(&model, &keymap, &model.presentation, 40, 8);
        let lines: Vec<_> = compact.lines().collect();
        let header = lines
            .iter()
            .position(|line| line.contains("# batch_prefix"))
            .unwrap_or_else(|| panic!("missing column header: {compact}"))
            as u16;
        let data = lines
            .iter()
            .position(|line| line.contains("271828"))
            .unwrap_or_else(|| panic!("missing data row: {compact}")) as u16;
        assert!(compact.contains("int4"), "{compact}");
        assert!(!compact.contains("314159"), "{compact}");
        assert_eq!(results_page(&model), 1);
        assert_eq!(
            region_at(&model, area, 6, header),
            Some(Region::ResultsHeaderCell { column: 0 }),
        );
        assert_eq!(
            region_at(&model, area, 6, data),
            Some(Region::ResultsCell { row: 0, column: 0 }),
        );
        assert_eq!(
            region_at(&model, area, 38, data),
            Some(Region::ResultsScrollbar)
        );

        crate::app::update(
            &mut model,
            crate::app::Message::Action(crate::app::Action::MovePage(
                crate::app::message::Direction::Down,
            )),
        );
        let paged = render_to_string(&model, &keymap, &model.presentation, 40, 8);
        assert!(paged.contains("314159"), "{paged}");
        assert!(!paged.contains("271828"), "{paged}");
        assert_eq!(
            region_at(&model, area, 6, data),
            Some(Region::ResultsCell { row: 1, column: 0 }),
        );

        model.size = (120, 32);
        let wide = render_to_string(&model, &keymap, &model.presentation, 120, 32);
        for expected in ["1 column | types: available", "int4", "271828", "314159"] {
            assert!(wide.contains(expected), "missing {expected}: {wide}");
        }
    }
}

#[test]
fn minimum_results_show_the_completed_prefix_after_connection_loss() {
    let mut model = connected_model(Environment::Local);
    model.size = (40, 8);
    model.focus = Focus::Results;
    model.presentation = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    with_rows(
        &mut model,
        &["batch_prefix"],
        &[&[Cell::Text("271828".into())]],
    );
    let execution = model.last_execution.as_mut().unwrap();
    execution.status = ExecutionStatus::ConnectionLost;
    execution.transaction = crate::query::result::TransactionState::Unknown;
    execution.statements[0]
        .result_set
        .as_mut()
        .unwrap()
        .set_column_types(vec![Some("int4".into())]);
    let ConnectionState::Connected(info) = model.connection else {
        unreachable!("the fixture was connected");
    };
    model.connection = ConnectionState::Lost { info };
    model.transaction = crate::query::result::TransactionState::Unknown;

    let compact = render_to_string(&model, &Keymap::new(), &model.presentation, 40, 8);
    for expected in [
        "Connection lost",
        "Query outcome unknown",
        "Transaction state unknown",
        "batch_prefix",
        "271828",
    ] {
        assert!(compact.contains(expected), "missing {expected}: {compact}");
    }
}

#[test]
fn result_outcomes_keep_failure_cancellation_and_connection_loss_distinct() {
    for (status, expected) in [
        (ExecutionStatus::Failed, "Failed"),
        (ExecutionStatus::Cancelled, "Query cancelled by server"),
        (
            ExecutionStatus::ConnectionLost,
            "Connection lost - query outcome unknown",
        ),
    ] {
        let connection_lost = status == ExecutionStatus::ConnectionLost;
        let mut model = connected_model(Environment::Local);
        model.focus = Focus::Results;
        model.last_execution = Some(Execution {
            notice_report: crate::query::result::NoticeReport::default(),
            job: JobId(1),
            statements: Vec::new(),
            status,
            elapsed: Duration::from_millis(1),
            error: None,
            transaction: crate::query::result::TransactionState::Autocommit,
        });
        let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 24);
        assert!(text.contains(expected), "{expected} missing from {text}");
        if connection_lost {
            let ConnectionState::Connected(info) = model.connection else {
                unreachable!("the fixture was connected");
            };
            model.connection = ConnectionState::Lost { info };
            model.transaction = crate::query::result::TransactionState::Unknown;
            let ascii = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
            let compact = render_to_string(&model, &Keymap::new(), &ascii, 40, 8);
            for expected in [
                "Connection lost",
                "Query outcome unknown",
                "Transaction state unknown",
            ] {
                assert!(compact.contains(expected), "{expected}: {compact}");
            }
            assert!(!compact.contains("Ready|"), "{compact}");
        }
    }
}

#[test]
fn numeric_columns_are_right_aligned_and_text_columns_are_not() {
    let mut set = ResultSet::new(vec!["n".into(), "label".into()], 100);
    set.push(vec![Cell::Text("1".into()), Cell::Text("one".into())]);
    set.push(vec![Cell::Text("1000".into()), Cell::Text("a".into())]);
    assert_eq!(column_alignment(&set), vec![true, false]);

    let mut mixed = ResultSet::new(vec!["v".into()], 100);
    mixed.push(vec![Cell::Text("1".into())]);
    mixed.push(vec![Cell::Text("n/a".into())]);
    assert_eq!(column_alignment(&mixed), vec![false]);

    let mut nulls = ResultSet::new(vec!["v".into()], 100);
    nulls.push(vec![Cell::Null]);
    assert_eq!(
        column_alignment(&nulls),
        vec![false],
        "a column of NULLs has nothing to align"
    );
}

#[test]
fn a_long_result_scrolls_to_keep_the_selection_visible() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    let mut set = ResultSet::new(vec!["v".into()], 500);
    for i in 0..200 {
        set.push(vec![Cell::Text(format!("row-{i}"))]);
    }
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(200),
            elapsed: Duration::from_millis(5),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(6),
        error: None,

        transaction: crate::query::result::TransactionState::Autocommit,
    });

    let top = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(top.contains("row-0"), "the first row is visible at the top");

    model.selected_row = 150;
    let scrolled = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(
        scrolled.contains("row-150"),
        "the selected row must be visible"
    );
    assert!(!scrolled.contains("row-0 "), "the window moved with it");
}

#[test]
fn hostile_values_cannot_emit_escape_sequences_into_the_interface() {
    let mut model = connected_model(Environment::Local);
    with_rows(
        &mut model,
        &["note"],
        &[&[Cell::Text("\x1b[2Jgotcha".into())]],
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(!text.contains('\x1b'), "an escape reached the screen");

    let mut model = connected_model(Environment::Local);
    with_rows(&mut model, &["\x1b[31mname"], &[&[Cell::Text("x".into())]]);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(
        !text.contains('\x1b'),
        "an escape in a column name reached the screen"
    );
}

#[test]
fn the_editor_window_follows_the_cursor_through_a_long_buffer() {
    let mut model = connected_model(Environment::Local);
    let text = (1..=200)
        .map(|n| format!("-- line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    model.editor.set_text(text);

    // The cursor is at the end after loading, so the end is what is shown.
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("-- line 200"), "{text}");
    assert!(!text.contains("-- line 1\n"), "the top scrolled away");

    model.editor.move_buffer_start();
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("-- line 1"), "{text}");
    assert!(!text.contains("-- line 200"), "the window came back");

    // Line numbers keep counting from the buffer, not from the window.
    model.editor.move_buffer_end();
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("200"), "{text}");
    assert!(text.contains("-- line 200"), "{text}");
    assert!(
        !text.contains("199 -- line 200"),
        "numbers match their lines"
    );
}

#[test]
fn sql_is_coloured_by_what_it_is_and_the_text_is_unchanged() {
    let sql = "-- a note\nSELECT 42, 'x' FROM \"T\" WHERE id = $1;";
    let mut model = connected_model(Environment::Local);
    model.editor.set_text(sql);

    // Whatever the colouring does, the buffer reads exactly as typed.
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    for fragment in ["-- a note", "SELECT 42, 'x' FROM \"T\" WHERE id = $1;"] {
        assert!(text.contains(fragment), "{text}");
    }

    // And the colours are the ones the kinds ask for.
    let area = Rect::new(0, 0, 100, 30);
    let mut buf = Buffer::empty(area);
    render(&model, &Keymap::new(), &rich(), area, &mut buf);
    let theme = rich().theme;
    let colour_of = |needle: &str| -> ratatui::style::Color {
        let text = buffer_to_string(&buf);
        let line_index = text
            .lines()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle} is not on screen:\n{text}"));
        let line = text.lines().nth(line_index).expect("a line");
        // The line holds multi-byte glyphs, so the screen column is the
        // display width of what precedes the needle, not its byte offset.
        let byte = line.find(needle).expect("a column");
        let column = display_width(&line[..byte]);
        buf[(
            u16::try_from(column).unwrap_or(0),
            u16::try_from(line_index).unwrap_or(0),
        )]
            .fg
    };
    assert_eq!(
        colour_of("-- a note"),
        theme.rgb(Token::SyntaxComment).into()
    );
    assert_eq!(colour_of("42"), theme.rgb(Token::SyntaxNumber).into());
    assert_eq!(colour_of("\'x\'"), theme.rgb(Token::SyntaxLiteral).into());
    assert_eq!(colour_of("FROM"), theme.rgb(Token::SyntaxKeyword).into());
    assert_eq!(
        colour_of("$1"),
        theme.rgb(Token::SyntaxIdentifier).into(),
        "a placeholder is not a number"
    );
}

#[test]
fn the_statement_the_run_key_would_send_is_marked_in_the_gutter() {
    let mut model = connected_model(Environment::Local);
    model.editor.set_text("SELECT 1;\nSELECT 2;");
    model.editor.move_buffer_start();

    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    let marked: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("\u{258e}SELECT"))
        .collect();
    assert_eq!(marked.len(), 1, "one statement is marked: {text}");
    assert!(marked[0].contains("SELECT 1"), "{:?}", marked[0]);

    // Moving the cursor moves the mark, because the mark is the answer to
    // "what would Ctrl+T run".
    model.editor.move_buffer_end();
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    let marked: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("\u{258e}SELECT"))
        .collect();
    assert_eq!(marked.len(), 1);
    assert!(marked[0].contains("SELECT 2"), "{:?}", marked[0]);

    // In ASCII the mark is still there, in ASCII.
    let ascii = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        100,
        30,
    );
    assert!(ascii.contains("|SELECT 2"), "{ascii}");
    assert!(
        ascii.is_ascii(),
        "the ASCII tier emitted something that is not ASCII"
    );
}

#[test]
fn a_definition_is_shown_as_sql_with_where_it_came_from() {
    let mut model = connected_model(Environment::Local);
    model.definition = Some(crate::app::model::Definition {
        pending: None,
        heading: "table \"public\".\"orders\"".to_owned(),
        definition: Some(crate::postgres::metadata::Definition {
            kind: crate::postgres::ObjectKind::Table,
            schema: "public".into(),
            name: "orders".into(),
            source: crate::postgres::metadata::DefinitionSource::Assembled,
            text: "CREATE TABLE \"public\".\"orders\" (\n    \"id\" bigint NOT NULL\n);".to_owned(),
            drop_statement: String::new(),
        }),
        error: None,
        scroll: 0,
        include_drop: false,
    });

    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("CREATE TABLE"), "{text}");
    assert!(text.contains("bigint NOT NULL"), "{text}");
    assert!(
        text.contains("not a script that recreates it")
            || text.contains("Assembled from the catalogue"),
        "where the text came from must be stated: {text}"
    );
    assert!(text.contains("Esc Close"), "{text}");

    // It is coloured the way the editor colours SQL, from the same lexer.
    let area = Rect::new(0, 0, 120, 34);
    let mut buf = Buffer::empty(area);
    render(&model, &Keymap::new(), &rich(), area, &mut buf);
    let screen = buffer_to_string(&buf);
    let row = screen
        .lines()
        .position(|line| line.contains("CREATE TABLE"))
        .expect("a line");
    let line = screen.lines().nth(row).expect("a line");
    let column = display_width(&line[..line.find("CREATE").expect("a column")]);
    assert_eq!(
        buf[(
            u16::try_from(column).unwrap_or(0),
            u16::try_from(row).unwrap_or(0)
        )]
            .fg,
        rich().theme.rgb(Token::SyntaxKeyword).into()
    );
}

#[test]
fn a_definition_says_it_is_loading_and_says_when_it_failed() {
    let mut model = connected_model(Environment::Local);
    model.definition = Some(crate::app::model::Definition {
        pending: Some(crate::app::tree::RequestId(1)),
        heading: "view \"public\".\"recent_orders\"".to_owned(),
        definition: None,
        error: None,
        scroll: 0,
        include_drop: false,
    });
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("Reading the catalogue"), "{text}");
    assert!(text.contains("recent_orders"), "the title names it: {text}");

    model.definition = Some(crate::app::model::Definition {
        pending: None,
        heading: "table \"public\".\"orders\"".to_owned(),
        definition: None,
        error: Some("permission denied for table orders".to_owned()),
        scroll: 0,
        include_drop: false,
    });
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("permission denied"), "{text}");
}

#[test]
fn a_long_definition_scrolls_and_says_where_it_is() {
    let mut model = connected_model(Environment::Local);
    let body = (1..=80)
        .map(|n| format!("    \"column_{n}\" text"))
        .collect::<Vec<_>>()
        .join("\n");
    model.definition = Some(crate::app::model::Definition {
        pending: None,
        heading: "table \"public\".\"wide\"".to_owned(),
        definition: Some(crate::postgres::metadata::Definition {
            kind: crate::postgres::ObjectKind::Table,
            schema: "public".into(),
            name: "wide".into(),
            source: crate::postgres::metadata::DefinitionSource::Assembled,
            text: body,
            drop_statement: String::new(),
        }),
        error: None,
        scroll: 10,
        include_drop: false,
    });
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("column_11"), "the window moved: {text}");
    assert!(!text.contains("column_1 "), "{text}");
    assert!(text.contains("of 80 lines"), "{text}");
}

#[test]
fn the_save_prompt_shows_the_name_and_says_what_the_file_will_be() {
    let mut model = connected_model(Environment::Local);
    model.name_prompt = Some(crate::app::model::NamePrompt::for_query(
        "monthly-revenue",
        model.editor_submission(None),
    ));
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("monthly-revenue"), "{text}");
    assert!(text.contains("[Enter] Save"), "{text}");
    assert!(text.contains("[Esc] Cancel"), "{text}");
    assert!(
        text.contains("name or collection/name (.sql)"),
        "what it becomes is stated: {text}"
    );
}

#[test]
fn the_password_prompt_shows_a_count_and_never_a_character() {
    let mut model = connected_model(Environment::Local);
    let mut prompt = crate::app::model::PasswordPrompt::new(
        "app@db.example.net:5432/orders",
        "the server requires a password for role \"app\"",
    );
    for ch in "hunter2".chars() {
        prompt.push(ch);
    }
    model.password_prompt = Some(prompt);

    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("requires a password"), "{text}");
    assert!(
        text.contains("db.example.net"),
        "the target is named: {text}"
    );
    assert!(text.contains("Enter to try again"), "{text}");
    assert!(text.contains("kept nowhere"), "{text}");
    assert!(
        !text.contains("hunter"),
        "the characters must never reach the screen: {text}"
    );
    assert!(
        text.contains("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}"),
        "seven characters, seven dots: {text}"
    );

    // In ASCII the mask is still a mask.
    let ascii = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        100,
        30,
    );
    assert!(ascii.contains("*******"), "{ascii}");
    assert!(!ascii.contains("hunter"));
}

#[test]
fn the_password_promise_is_whole_beside_a_long_reason() {
    let mut model = connected_model(Environment::Local);
    for reason in [
        "the server asked",
        "the server requires a password and none was given for role \"reporting_reader\"",
        "password authentication failed for user \"a_role_with_a_rather_long_name_for_reports\" \
         on a server that says a little more about it than most do",
    ] {
        let target = "reporting_reader@database-primary.internal.example.net:5432/orders_archive";
        let mut prompt = crate::app::model::PasswordPrompt::new(target, reason);
        for ch in "hunter2".chars() {
            prompt.push(ch);
        }
        model.password_prompt = Some(prompt);
        for presentation in [
            rich(),
            presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        ] {
            for (width, height) in [(80, 24), (120, 36)] {
                let frame = render_to_string(&model, &Keymap::new(), &presentation, width, height);
                let words = boxed_words(&frame, "Password");
                for whole in [
                    reason,
                    target,
                    "It is used for this connection and kept nowhere: not in the \
                     configuration file, not in the history, not on disk.",
                ] {
                    // A name wider than the box breaks inside, so spaces do not count.
                    let squeeze = |text: &str| text.replace(' ', "");
                    assert!(
                        squeeze(&words).contains(&squeeze(whole)),
                        "{width}x{height} cuts {whole:?}:\n{frame}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_parameter_prompt_shows_progress_literal_semantics_and_only_a_mask() {
    let mut model = connected_model(Environment::Local);
    let mut prompt = crate::app::model::ParameterPrompt::new(
        "SELECT :customer_id;".into(),
        None,
        vec!["customer_id".into(), "status".into()],
    );
    for character in "secret-marker".chars() {
        prompt.push(character);
    }
    model.parameter_prompt = Some(prompt);

    let text = render_to_string(&model, &Keymap::new(), &rich(), 110, 30);
    assert!(text.contains("Parameter 1 of 2: :customer_id"), "{text}");
    assert!(text.contains("literal text data"), "{text}");
    assert!(text.contains("text is valid"), "{text}");
    assert!(text.contains("Enter/Ctrl+R to accept"), "{text}");
    assert!(
        !text.contains("secret-marker"),
        "the value was rendered: {text}"
    );
    assert!(
        text.contains("•••••••••••••") || text.contains("*************"),
        "the value is represented only by a mask: {text}"
    );
}

#[test]
fn the_header_says_when_the_tree_could_not_get_its_own_connection() {
    let mut model = connected_model(Environment::Local);
    // The normal case needs no announcement.
    for link in [
        crate::app::model::MetadataLink::Dedicated,
        crate::app::model::MetadataLink::Opening,
    ] {
        model.metadata_link = link;
        let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 30);
        assert!(!text.contains("objects:"), "{text}");
    }

    // Falling back to a shared connection explains why the tree can wait
    // behind a long query, so it is said.
    model.metadata_link =
        crate::app::model::MetadataLink::Unavailable("too many connections".to_owned());
    let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 30);
    assert!(text.contains("[objects: shared connection"), "{text}");
}

#[test]
fn shared_tree_connection_and_history_notices_are_both_visible() {
    let mut model = connected_model(Environment::Local);
    model.metadata_link =
        crate::app::model::MetadataLink::Unavailable("too many connections".to_owned());

    for presentation in [
        rich(),
        presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
    ] {
        model.history_disabled = true;
        let text = render_to_string(&model, &Keymap::new(), &presentation, 160, 30);
        assert!(text.contains("[history off]"), "{text}");
        assert!(text.contains("[objects: shared connection"), "{text}");

        model.history_disabled = false;
        model.history_paused = true;
        let text = render_to_string(&model, &Keymap::new(), &presentation, 160, 30);
        assert!(text.contains("[history off]"), "{text}");
        assert!(text.contains("[objects: shared connection"), "{text}");

        model.history_paused = false;
        model.history_note = Some("Not added to history: this statement mentions a credential.");
        let text = render_to_string(&model, &Keymap::new(), &presentation, 160, 30);
        assert!(text.contains("[not in history]"), "{text}");
        assert!(text.contains("[objects: shared connection"), "{text}");
        model.history_note = None;
    }
}

#[test]
fn a_session_that_keeps_no_record_says_so_in_the_header() {
    let mut model = connected_model(Environment::Local);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(
        !text.contains("history off"),
        "an ordinary session says nothing about it"
    );

    // A statement the history refused is said out loud too, in the same
    // place, and only until the next one is kept.
    model.history_note = Some("Not added to history: this statement mentions a credential.");
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("[not in history]"), "{text}");
    model.history_note = None;

    model.history_paused = true;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("[history off]"), "{text}");

    // And in the bare tier, where there is no icon to carry it.
    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        120,
        30,
    );
    assert!(text.contains("[history off]"), "{text}");
}

#[test]
fn the_history_search_says_what_it_is_and_how_to_leave_it() {
    let mut model = connected_model(Environment::Local);
    model.palette = Some(crate::app::palette::Palette::over_history(vec![
        crate::app::palette::PaletteEntry {
            label: "SELECT count(*) FROM orders".to_owned(),
            detail: "2026-08-16 09:12:03  orders  ok".to_owned(),
            group: "History",
            command: crate::app::palette::PaletteCommand::Insert("SELECT 1".to_owned()),
        },
    ]));
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("History"), "{text}");
    assert!(text.contains("Esc to cancel"), "{text}");
    assert!(text.contains("SELECT count(*) FROM orders"), "{text}");
    assert!(text.contains("orders  ok"), "the outcome is shown: {text}");
    assert!(
        text.contains("mention a credential are never recorded"),
        "the rule is stated where someone looks for a missing statement: {text}"
    );
}

#[test]
fn the_command_palette_names_context_and_recovers_from_no_matches() {
    let mut model = connected_model(Environment::Local);
    model.palette = Some(crate::app::palette::Palette::over_commands(
        vec![crate::app::palette::PaletteEntry {
            label: "Run the whole buffer".to_owned(),
            detail: "Ctrl+R".to_owned(),
            group: "Editor",
            command: crate::app::palette::PaletteCommand::Run(crate::app::Action::RunBuffer),
        }],
        "Focus: Editor.",
    ));
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Command palette"), "{text}");
    assert!(text.contains("Type to search"), "{text}");
    assert!(text.contains("Editor"), "{text}");
    assert!(text.contains("Run the whole buffer"), "{text}");

    model.palette.as_mut().expect("open").query = "does-not-exist".into();
    let ascii = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        80,
        24,
    );
    assert!(ascii.contains("No commands match."), "{ascii}");
    assert!(ascii.contains("Esc Close"), "{ascii}");
    assert!(ascii.is_ascii(), "{ascii:?}");
}

#[test]
fn a_screenful_is_what_the_pane_can_actually_show() {
    // The reducer moves by these numbers, so they have to match the panes
    // the renderer draws rather than being a guess.
    let mut model = connected_model(Environment::Local);
    model.size = (100, 30);
    with_rows(&mut model, &["value"], &[&[Cell::Text("x".into())]]);
    let editor = editor_page(&model);
    let results = results_page(&model);
    assert!(editor >= 8, "a 30-row terminal shows a real page: {editor}");
    assert!(results >= 8, "{results}");
    model.size = (100, 40);
    assert!(
        editor_page(&model) > editor,
        "a taller terminal pages further"
    );
    for size in [(0, 0), (1, 1), (40, 8), (80, 24)] {
        model.size = size;
        assert!(editor_page(&model) >= 1, "{size:?}");
        assert!(results_page(&model) >= 1, "{size:?}");
    }
}

#[test]
fn a_filtered_grid_shows_the_matches_and_says_what_it_searched() {
    let mut model = connected_model(Environment::Local);
    with_rows(
        &mut model,
        &["name"],
        &[
            &[Cell::Text("alpha".into())],
            &[Cell::Text("beta".into())],
            &[Cell::Text("gamma".into())],
        ],
    );
    model.focus = Focus::Results;
    model.result_filter = "ta".into();

    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("beta"), "{text}");
    assert!(!text.contains("alpha"), "a row that does not match is gone");
    assert!(text.contains("matching 1 of 3 rows"), "{text}");
    assert!(
        text.contains(" 2 ") || text.contains("2 beta"),
        "the gutter keeps the row's own number: {text}"
    );

    // A filter matching nothing says so and says how to leave.
    model.result_filter = "nothing".into();
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("No retained row contains"), "{text}");
    assert!(text.contains("Esc clears the filter"), "{text}");
}

#[test]
fn a_filter_over_a_truncated_result_never_implies_it_searched_everything() {
    let mut model = connected_model(Environment::Local);
    with_rows(
        &mut model,
        &["name"],
        &[&[Cell::Text("alpha".into())], &[Cell::Text("beta".into())]],
    );
    if let Some(execution) = model.last_execution.as_mut()
        && let Some(set) = execution.statements[0].result_set.as_mut()
    {
        set.rows_seen = 200_000;
        set.cap = 2;
    }
    model.result_filter = "a".into();

    let text = render_to_string(&model, &Keymap::new(), &rich(), 160, 30);
    assert!(text.contains("retained rows"), "{text}");
    assert!(text.contains("200000 returned"), "{text}");
}

#[test]
fn the_expanded_view_lays_one_row_down_the_screen() {
    let mut model = connected_model(Environment::Local);
    let columns: Vec<String> = (0..12).map(|i| format!("column_{i}")).collect();
    let names: Vec<&str> = columns.iter().map(String::as_str).collect();
    let row: Vec<Cell> = (0..12).map(|i| Cell::Text(format!("value-{i}"))).collect();
    with_rows(&mut model, &names, &[&row]);
    model.expanded_row = true;

    // Eighty columns cannot hold twelve columns across. Down the screen it
    // fits, which is the entire point.
    let text = render_to_string(&model, &Keymap::new(), &rich(), 80, 30);
    for i in 0..12 {
        assert!(text.contains(&format!("column_{i}")), "{text}");
        assert!(text.contains(&format!("value-{i}")), "{text}");
    }
    assert!(text.contains("Row 1 of 1"), "{text}");

    // With no rows it says so rather than drawing an empty frame.
    let mut empty = connected_model(Environment::Local);
    with_rows(&mut empty, &["id"], &[]);
    empty.expanded_row = true;
    let text = render_to_string(&empty, &Keymap::new(), &rich(), 80, 30);
    assert!(text.contains("no row to expand"), "{text}");
}

#[test]
fn the_inspector_shows_the_whole_value_and_says_where_it_is_in_it() {
    let mut model = connected_model(Environment::Local);
    let long = (0..40)
        .map(|i| format!("line-{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    with_rows(&mut model, &["document"], &[&[Cell::Text(long)]]);
    model.focus = Focus::Results;
    model.inspector = Some(crate::app::inspect::Inspector::new());

    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("document"), "the column is named: {text}");
    assert!(text.contains("row 1 of 1, column 1 of 1"), "{text}");
    assert!(text.contains("line-0"), "{text}");
    assert!(
        text.contains("of 40 wrapped lines"),
        "a value that does not fit says how much is left: {text}"
    );
    assert!(text.contains("Esc closes"), "the way out is stated");
}

#[test]
fn the_inspector_tells_null_an_empty_string_and_the_text_null_apart() {
    // The grid can only show a marker for two of these. This is where the
    // difference is stated in words.
    for (cell, expected) in [
        (Cell::Null, "SQL NULL"),
        (Cell::Text(String::new()), "empty string, 0 characters"),
        (Cell::Text("NULL".into()), "text, 4 characters"),
    ] {
        let mut model = connected_model(Environment::Local);
        with_rows(&mut model, &["value"], &[&[cell]]);
        model.focus = Focus::Results;
        model.inspector = Some(crate::app::inspect::Inspector::new());
        let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
        assert!(text.contains(expected), "expected {expected} in {text}");
    }
}

#[test]
fn neither_view_lets_a_hostile_value_reach_the_terminal() {
    let hostile = Cell::Text("\x1b[2J\x1b[Hgotcha\u{202e}reversed".into());
    let wide = Cell::Text("日本語のとても長い値です".repeat(20));

    for cell in [hostile, wide] {
        for expanded in [true, false] {
            let mut model = connected_model(Environment::Local);
            with_rows(
                &mut model,
                &["\x1b[31mname"],
                &[std::slice::from_ref(&cell)],
            );
            model.focus = Focus::Results;
            model.expanded_row = expanded;
            model.inspector = Some(crate::app::inspect::Inspector::new());
            let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
            assert!(!text.contains('\x1b'), "an escape reached the screen");
            assert!(!text.contains('\u{202e}'), "a bidi override survived");
        }
    }
}

#[test]
fn a_running_query_shows_motion_a_word_and_an_honest_elapsed_time() {
    let mut model = connected_model(Environment::Local);
    model.phase = QueryPhase::Running {
        job: JobId(1),
        statements: 1,
    };
    model.running_for = Some(Duration::from_millis(2400));
    model.frame = 3;

    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Running"), "the state is a word: {text}");
    assert!(text.contains("2.4 s"), "the elapsed time is shown: {text}");
    assert!(
        text.contains("Ctrl+C asks the server to cancel."),
        "the way out is offered"
    );

    model.frame = 4;
    let next = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert_ne!(text, next, "the indicator did not advance between frames");
}

#[test]
fn a_retained_result_refresh_is_visible_and_ascii_safe_while_in_flight() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(&mut model, &["value"], &[&[Cell::Text("old".into())]]);
    model.last_sql = Some("SELECT value FROM public.orders;".into());
    model.phase = QueryPhase::Running {
        job: JobId(2),
        statements: 1,
    };
    model.running_refresh = true;
    model.refresh_notice = Some(
        "Refreshing the retained result; the editor is unchanged and nothing is sent until any parameters are entered.".into(),
    );

    let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 30);
    assert!(text.contains("Refreshing retained result"), "{text}");
    assert!(text.contains("editor is unchanged"), "{text}");

    let mut idle = model.clone();
    idle.phase = QueryPhase::Idle;
    idle.running_refresh = false;
    let idle_text = render_to_string(&idle, &Keymap::new(), &rich(), 140, 30);
    assert!(idle_text.contains("F6 Refresh"), "{idle_text}");

    let ascii = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        140,
        30,
    );
    assert!(
        ascii.is_ascii(),
        "refresh state leaked a non-ASCII glyph: {ascii:?}"
    );
    assert!(ascii.contains("Refreshing retained result"), "{ascii}");
}

#[test]
fn a_refused_retained_result_refresh_is_visible_in_a_narrow_ascii_layout() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(&mut model, &["value"], &[&[Cell::Text("old".into())]]);
    model.refresh_notice = Some(
        "Retained result refresh was refused: this source contains multiple statements.".into(),
    );

    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        60,
        24,
    );
    assert!(text.contains("refresh"), "refusal is visible: {text}");
    assert!(
        text.is_ascii(),
        "narrow refusal emitted non-ASCII: {text:?}"
    );
    assert!(!text.contains('\x1b'), "refusal emitted terminal controls");
}

#[test]
fn reduced_motion_replaces_animation_with_the_same_words() {
    let mut model = connected_model(Environment::Local);
    model.phase = QueryPhase::Running {
        job: JobId(1),
        statements: 1,
    };
    model.running_for = Some(Duration::from_millis(1000));

    let still = Presentation::new(
        Theme::new(ThemeChoice::Dark, true),
        Glyphs::new(GlyphTier::Nerd),
        true,
    );
    let first = render_to_string(&model, &Keymap::new(), &still, 100, 30);
    let mut later = model.clone();
    later.frame = 99;
    let second = render_to_string(&later, &Keymap::new(), &still, 100, 30);

    assert_eq!(first, second, "reduced motion must not animate");
    assert!(first.contains("Running"), "the state is still stated");
    assert!(first.contains("1.0 s"), "the elapsed time is still shown");
}

#[test]
fn compact_running_cancel_uses_the_footer_or_the_pane_border() {
    use crate::app::{Action, Effect, Message, update};
    use crate::config::schema::KeySpec;
    use crate::query::result::TransactionState;

    let mut model = connected_model(Environment::Staging);
    model.size = (40, 8);
    let ConnectionState::Connected(info) = &mut model.connection else {
        unreachable!("the fixture is connected");
    };
    info.search_path = "\"$user\", public".into();
    info.read_only = true;

    let job = JobId(7);
    model.phase = QueryPhase::Running { job, statements: 1 };
    model.running_for = Some(Duration::from_millis(2400));
    let keymap = Keymap::from_config(&std::collections::BTreeMap::from([(
        "cancel".into(),
        KeySpec::Many(vec!["ctrl+alt+shift+backspace".into(), "f2".into()]),
    )]))
    .expect("distinct configured Cancel shortcuts");
    let ascii = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);

    let running = render_to_string(&model, &keymap, &ascii, 40, 8);
    let footer = running.lines().last().unwrap();
    for expected in ["Running", "2.4 s", "Autocommit", "F2 Cancel"] {
        assert!(footer.contains(expected), "{expected}: {running}");
    }
    assert!(!footer.contains("\"$user\""), "{running}");
    assert!(!running.contains("Ctrl+Alt+Shift"), "{running}");
    assert_eq!(running.matches("F2 Cancel").count(), 1, "{running}");

    let hints = [
        "F2 Cancel",
        "[F2] Cancel",
        "Ctrl+Alt+Shift+Backspace Cancel",
        "[Ctrl+Alt+Shift+Backspace] Cancel",
    ];
    let count_cancel_hints = |text: &str| {
        hints
            .iter()
            .map(|hint| text.matches(*hint).count())
            .sum::<usize>()
    };

    model.transaction = TransactionState::Open;
    model.running_for = Some(Duration::from_millis(1_234_500));
    let fallback = render_to_string(&model, &keymap, &ascii, 40, 8);
    let mut rows = fallback.lines();
    let footer = rows.next_back().unwrap();
    let pane_border = rows.next_back().unwrap();
    for expected in ["Running", "1234.5 s", "In transaction"] {
        assert!(footer.contains(expected), "{expected}: {fallback}");
    }
    assert_eq!(count_cancel_hints(footer), 0, "{fallback}");
    assert_eq!(count_cancel_hints(pane_border), 1, "{fallback}");
    assert_eq!(count_cancel_hints(&fallback), 1, "{fallback}");
    let header = fallback.lines().next().unwrap();
    for expected in ["[STAGING]", "[READ ONLY]", "[TX ACTIVE]"] {
        assert!(header.contains(expected), "{expected}: {fallback}");
    }
    assert!(fallback.contains("SELECT 1;"), "{fallback}");

    model.layout_notice = Some(LayoutNotice::SinglePane);
    let with_notice = render_to_string(&model, &keymap, &ascii, 40, 8);
    let pane_border = with_notice.lines().rev().nth(1).unwrap();
    assert!(
        pane_border.contains("Already single-pane."),
        "{with_notice}"
    );
    assert!(pane_border.contains("F2 Cancel"), "{with_notice}");
    assert_eq!(count_cancel_hints(&with_notice), 1, "{with_notice}");
    let long_key = Keymap::from_config(&std::collections::BTreeMap::from([(
        "cancel".into(),
        KeySpec::One("ctrl+alt+shift+backspace".into()),
    )]))
    .expect("the long Cancel alias is usable on its own");
    for notice in [LayoutNotice::SinglePane, LayoutNotice::SafetyDetails] {
        model.layout_notice = Some(notice);
        let both = render_to_string(&model, &long_key, &ascii, 40, 8);
        let rows: Vec<_> = both.lines().collect();
        assert!(
            rows[1].contains("Ctrl+Alt+Shift+Backspace Cancel"),
            "{both}"
        );
        assert!(rows[6].contains(notice.wordings()[1]), "{both}");
        assert!(rows[0].contains("[TX ACTIVE]"), "{both}");
        assert!(both.contains("SELECT 1;"), "{both}");
        assert_eq!(count_cancel_hints(&both), 1, "{both}");
    }
    model.layout_notice = None;

    model.prefix_pending = true;
    let prefix = render_to_string(&model, &keymap, &ascii, 40, 8);
    assert_eq!(count_cancel_hints(&prefix), 0, "{prefix}");
    model.prefix_pending = false;

    let no_cancel_key = Keymap::from_config(&std::collections::BTreeMap::from([(
        "cancel".into(),
        KeySpec::Many(Vec::new()),
    )]))
    .expect("Cancel can be left without a direct key");
    let unbound = render_to_string(&model, &no_cancel_key, &ascii, 40, 8);
    assert!(!unbound.contains(" Cancel"), "{unbound}");

    assert_eq!(
        update(&mut model, Message::Action(Action::Cancel)),
        vec![Effect::Cancel { job }]
    );
    assert_eq!(model.phase, QueryPhase::CancellationRequested { job });
    for width in [40, 120] {
        let pending = render_to_string(&model, &keymap, &ascii, width, 8);
        assert!(
            pending
                .lines()
                .last()
                .unwrap()
                .contains("Cancellation requested"),
            "{pending}"
        );
        assert_eq!(count_cancel_hints(&pending), 0, "{pending}");
        assert!(!pending.contains("Query cancelled by server"), "{pending}");
    }
    assert!(update(&mut model, Message::Action(Action::Cancel)).is_empty());
    assert_eq!(model.phase, QueryPhase::CancellationRequested { job });
}

#[test]
fn cancellation_is_worded_as_requested_until_the_server_answers() {
    let mut model = connected_model(Environment::Local);
    model.phase = QueryPhase::CancellationRequested { job: JobId(1) };
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Cancellation requested"), "{text}");
    assert!(!text.contains("Query cancelled by server"));
    assert!(
        text.contains("It may still be running"),
        "the uncertainty is stated: {text}"
    );
}

#[test]
fn server_confirmed_cancellation_keeps_status_and_diagnostics_visible() {
    use crate::app::{Message, update};
    use crate::diagnostics::{Diagnostic, DiagnosticKind};
    use crate::query::result::TransactionState;

    let mut model = connected_model(Environment::Local);
    let job = JobId(1);
    model.phase = QueryPhase::CancellationRequested { job };
    let keymap = Keymap::new();
    let ascii = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let delivery_error = Diagnostic::new(
        DiagnosticKind::Connection,
        "could not send the cancellation request",
        "sending a cancellation request",
    );
    update(&mut model, Message::CancellationDelivered(job));
    let pending = render_to_string(&model, &keymap, &ascii, 100, 30);
    assert!(pending.contains("Cancellation requested"));
    assert!(!pending.contains("Query cancelled by server"));
    update(
        &mut model,
        Message::CancellationFailed {
            job: JobId(0),
            diagnostic: Box::new(delivery_error.clone()),
        },
    );
    assert!(model.error.is_none());

    update(
        &mut model,
        Message::ExecutionFinished(Box::new(Execution {
            notice_report: crate::query::result::NoticeReport::default(),
            job,
            statements: Vec::new(),
            status: ExecutionStatus::Cancelled,
            elapsed: Duration::from_millis(20),
            error: Some(
                Diagnostic::new(
                    DiagnosticKind::Cancelled,
                    "canceling statement due to user request",
                    "running statement 1",
                )
                .likely_cause("the statement was cancelled")
                .next_action("nothing was retried; run it again when ready")
                .technical("SQLSTATE", "57014"),
            ),
            transaction: TransactionState::Autocommit,
        })),
    );
    update(
        &mut model,
        Message::CancellationFailed {
            job,
            diagnostic: Box::new(delivery_error),
        },
    );

    let text = render_to_string(&model, &keymap, &ascii, 100, 30);
    assert!(
        text.lines()
            .last()
            .unwrap()
            .contains("Query cancelled by server | Autocommit"),
        "{text}"
    );
    assert!(text.contains("canceling statement due to user request"));
    assert!(!text.contains("could not send the cancellation request"));
    assert!(!text.contains("57014"));
    model.error_expanded = true;
    let text = render_to_string(&model, &keymap, &ascii, 100, 30);
    assert!(text.contains("57014"));

    model.transaction = TransactionState::Failed;
    model.focus = Focus::Results;
    let narrow = render_to_string(&model, &keymap, &ascii, 40, 8);
    assert!(
        narrow
            .lines()
            .last()
            .unwrap()
            .contains("Cancelled|Transaction failed"),
        "{narrow}"
    );
    assert!(narrow.contains("ROLLBACK"), "{narrow}");
}

#[test]
fn a_previous_cancelled_result_does_not_confirm_the_next_cancellation() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: Vec::new(),
        status: ExecutionStatus::Cancelled,
        elapsed: Duration::from_millis(20),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    model.phase = QueryPhase::CancellationRequested { job: JobId(2) };
    let keymap = Keymap::new();
    let text = render_to_string(&model, &keymap, &rich(), 100, 30);
    assert!(text.contains("Cancellation requested"), "{text}");
    assert!(text.contains("It may still be running"), "{text}");
    assert!(!text.contains("Query cancelled by server"), "{text}");

    with_rows(
        &mut model,
        &["value"],
        &[&[Cell::Text("previous row".into())]],
    );
    model.last_execution.as_mut().unwrap().status = ExecutionStatus::Cancelled;
    let text = render_to_string(&model, &keymap, &rich(), 100, 30);
    assert!(text.contains("Cancellation requested"), "{text}");
    assert!(text.contains("Previous result"), "{text}");
    assert!(text.contains("previous row"), "{text}");
    assert!(!text.contains("Query cancelled by server"), "{text}");
}

#[test]
fn only_a_confirmed_query_changes_the_footer_cancellation_status() {
    use crate::diagnostics::{Diagnostic, DiagnosticKind};

    let mut model = connected_model(Environment::Local);
    model.error = Some(Diagnostic::new(
        DiagnosticKind::Cancelled,
        "the local operation exceeded its deadline",
        "waiting on a local operation",
    ));
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("the local operation exceeded its deadline"));
    assert!(!text.contains("Query cancelled by server"));

    model.error = Some(
        Diagnostic::new(
            DiagnosticKind::Cancelled,
            "the server cancelled catalogue loading",
            "loading the catalogue",
        )
        .technical("SQLSTATE", "57014"),
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("the server cancelled catalogue loading"));
    assert!(!text.contains("Query cancelled by server"));
}

#[test]
fn the_editor_shows_line_numbers_and_a_visible_cursor() {
    let mut model = connected_model(Environment::Local);
    model.editor.set_text("SELECT 1\nFROM orders");
    model.focus = Focus::Editor;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("SELECT 1"), "{text}");
    assert!(text.contains("FROM orders"));
    let numbered = text
        .lines()
        .find(|l| l.contains("SELECT 1"))
        .expect("first line drawn");
    assert!(
        numbered.contains('1'),
        "line numbers are drawn: {numbered:?}"
    );
}

#[test]
fn an_unfocused_editor_still_shows_its_text() {
    // The pane loses its focus styling, not its contents. A differential
    // redraw can make this look otherwise on screen, so it is pinned here.
    let mut model = connected_model(Environment::Local);
    model
        .editor
        .set_text("-- a comment\nSELECT current_database(), current_user;");
    model.focus = Focus::Results;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(
        text.contains("SELECT current_database"),
        "an unfocused editor lost its text:\n{text}"
    );
    assert!(text.contains("-- a comment"));
}

#[test]
fn an_empty_state_says_what_to_do_next() {
    let model = connected_model(Environment::Local);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("No query has run yet"), "{text}");
    assert!(
        text.contains("Ctrl+R"),
        "the empty state names the key to press"
    );
}

#[test]
fn a_fresh_frame_names_connection_state_and_a_safe_next_action() {
    let disconnected = Model::new(100);
    let text = render_to_string(&disconnected, &Keymap::new(), &rich(), 80, 24);
    assert!(text.contains("Connection required"), "{text}");
    assert!(text.contains("Connect before running SQL"), "{text}");
    assert!(text.contains("Command palette"), "{text}");
    assert!(!text.contains("Run the buffer once SQL is ready"), "{text}");

    let mut connected = connected_model(Environment::Local);
    connected.editor.set_text("");
    let text = render_to_string(&connected, &Keymap::new(), &rich(), 80, 24);
    assert!(text.contains("Start here"), "{text}");
    assert!(text.contains("Type SQL in this editor"), "{text}");
    assert!(text.contains("Run the buffer once SQL is ready"), "{text}");
    assert!(text.contains("Command palette"), "{text}");
}

#[test]
fn the_footer_changes_with_focus_and_uses_configured_keys() {
    let mut keys = std::collections::BTreeMap::new();
    keys.insert(
        "run-buffer".to_owned(),
        crate::config::schema::KeySpec::One("f2".to_owned()),
    );
    let keymap = Keymap::from_config(&keys).expect("valid configured keymap");
    let mut model = connected_model(Environment::Local);
    let editor = render_to_string(&model, &keymap, &rich(), 140, 30);
    assert!(editor.contains("F2 Run"), "{editor}");
    assert!(editor.contains("Palette"), "{editor}");

    model.focus = Focus::Results;
    with_rows(&mut model, &["id"], &[&[Cell::Text("1".into())]]);
    let results = render_to_string(&model, &keymap, &rich(), 140, 30);
    assert!(results.contains("Inspect"), "{results}");
    assert!(results.contains("Filter"), "{results}");
    assert!(results.contains("Grid controls"), "{results}");
    assert!(
        !results.contains("F2 Run"),
        "editor-only run hint leaked: {results}"
    );
    let hint_count = ["Inspect", "Filter", "Grid controls", "Focus"]
        .iter()
        .filter(|label| results.contains(**label))
        .count();
    assert!(hint_count <= crate::app::discovery::MAX_CONTEXTUAL_HINTS);
}

#[test]
fn empty_and_filtered_results_keep_distinct_recovery_words() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    with_rows(&mut model, &["id"], &[]);
    let empty = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(empty.contains("No rows returned"), "{empty}");
    assert!(!empty.contains("No query has run yet"), "{empty}");

    with_rows(&mut model, &["id"], &[&[Cell::Text("one".into())]]);
    model.result_filter = "missing".into();
    let filtered = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(filtered.contains("No retained row contains"), "{filtered}");
    assert!(filtered.contains("Esc clears the filter"), "{filtered}");

    let mut keys = std::collections::BTreeMap::new();
    keys.insert(
        "dismiss".to_owned(),
        crate::config::schema::KeySpec::One("f8".to_owned()),
    );
    let configured = Keymap::from_config(&keys).expect("valid configured keymap");
    let filtered = render_to_string(&model, &configured, &rich(), 120, 30);
    assert!(filtered.contains("F8 clears the filter"), "{filtered}");
}

#[test]
fn an_error_shows_headline_cause_and_next_action_before_technical_detail() {
    let mut model = connected_model(Environment::Local);
    model.error = Some(
        crate::diagnostics::Diagnostic::new(
            crate::diagnostics::DiagnosticKind::Query,
            "relation \"orders\" does not exist",
            "running statement 1",
        )
        .likely_cause("the relation is not visible under the current search_path")
        .next_action("qualify it with a schema")
        .technical("SQLSTATE", "42P01"),
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);

    assert!(text.contains("Query error"), "{text}");
    assert!(text.contains("does not exist"));
    assert!(text.contains("Likely cause"));
    assert!(text.contains("Next:"));
    assert!(!text.contains("42P01"), "technical detail starts collapsed");
    assert!(text.contains("Ctrl+D to expand"));

    model.error_expanded = true;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("42P01"), "expanding reveals SQLSTATE");
}

#[test]
fn a_mapped_error_marks_the_editor_line_and_keeps_the_source_visible() {
    let mut model = connected_model(Environment::Local);
    let sql = "SELECT 1;\nSELECT café FROM orders WHERE id = 0;";
    model.editor.set_text(sql);
    model.error = Some(
        crate::diagnostics::Diagnostic::new(
            crate::diagnostics::DiagnosticKind::Query,
            "syntax error at or near orders",
            "running statement 2",
        )
        .in_statement(2)
        .at_position(19),
    );
    model.error_location = crate::query::error_location::locate(
        sql,
        None,
        2,
        crate::diagnostics::SqlPosition { character: 19 },
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 32);
    assert!(
        text.contains("Location: statement 2, line 2, column 19"),
        "{text}"
    );
    assert!(text.contains("SELECT café FROM orders"), "{text}");
    assert!(
        text.lines()
            .any(|line| line.contains("!") && line.contains("SELECT café")),
        "the error line has an explicit ASCII marker: {text}"
    );

    let compact = render_to_string(&model, &Keymap::new(), &rich(), 80, 20);
    assert!(compact.contains("syntax error"), "{compact}");
    assert!(
        compact.contains("SELECT café"),
        "compact mode hid the editor: {compact}"
    );
}

#[test]
fn object_context_is_quoted_and_catalogue_claims_are_bounded_by_a_match() {
    let mut model = connected_model(Environment::Local);
    model.error = Some(
        crate::diagnostics::Diagnostic::new(
            crate::diagnostics::DiagnosticKind::Query,
            "duplicate key value violates unique constraint",
            "running statement 1",
        )
        .in_statement(1)
        .object_context(
            crate::diagnostics::ObjectContext::from_server_fields(
                Some("public"),
                Some("orders"),
                Some("order_id"),
                Some("orders_pkey"),
            )
            .expect("object context"),
        ),
    );
    model.completion.catalog = crate::app::completion::CatalogStatus::Ready {
        catalog: crate::query::completion::CompletionCatalog {
            objects: Vec::new(),
            relations: vec![crate::query::completion::CatalogRelation {
                schema: "public".into(),
                name: "orders".into(),
                columns: vec![crate::query::completion::CatalogColumn {
                    name: "order_id".into(),
                    data_type: "bigint".into(),
                }],
            }],
            ..Default::default()
        },
        loaded_at: "2026-09-04 12:00:00 +02:00".into(),
    };
    let matched = render_to_string(&model, &Keymap::new(), &rich(), 140, 40);
    assert!(
        matched.contains(
            "Object context: relation \"public\".\"orders\", column \"order_id\", constraint \"orders_pkey\""
        ),
        "{matched}"
    );
    assert!(
        matched.contains("Catalogue: matched relation and column \"order_id\"; type bigint"),
        "{matched}"
    );

    model.completion.catalog = crate::app::completion::CatalogStatus::Unavailable {
        message: "permission denied".into(),
    };
    let unavailable = render_to_string(&model, &Keymap::new(), &rich(), 140, 40);
    assert!(
        unavailable.contains("Catalogue: Schema snapshot unavailable"),
        "{unavailable}"
    );
    assert!(
        unavailable.contains("catalogue-derived claim"),
        "{unavailable}"
    );
}

// -------------------------------------------------------- object tree

fn with_tree(model: &mut Model) {
    use crate::postgres::{ObjectKind, SchemaSummary};
    let mut counts = std::collections::BTreeMap::new();
    counts.insert(ObjectKind::Table, 2);
    counts.insert(ObjectKind::View, 1);
    model.tree.set_schemas(vec![
        SchemaSummary {
            name: "public".into(),
            usable: true,
            counts,
        },
        SchemaSummary {
            name: "locked".into(),
            usable: false,
            counts: std::collections::BTreeMap::new(),
        },
    ]);
    model.tree.expand_schema(&[0]);
}

#[test]
fn the_object_tree_shows_schemas_groups_and_their_counts() {
    let mut model = connected_model(Environment::Local);
    with_tree(&mut model);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);

    assert!(text.contains("public"), "{text}");
    assert!(
        text.contains("locked"),
        "a schema without permission is still listed"
    );
    assert!(
        text.contains("no permission"),
        "and says why it cannot be opened"
    );
    // The group label carries the kind and the count in words, so the tree
    // is readable with no icons at all.
    assert!(text.contains("tables (2)"), "{text}");
    assert!(text.contains("views (1)"), "{text}");
}

#[test]
fn the_tree_reads_correctly_in_every_glyph_tier() {
    let mut model = connected_model(Environment::Local);
    with_tree(&mut model);
    for tier in [GlyphTier::Ascii, GlyphTier::Unicode, GlyphTier::Nerd] {
        for color in [true, false] {
            let text = render_to_string(
                &model,
                &Keymap::new(),
                &presentation(ThemeChoice::Dark, color, tier),
                120,
                30,
            );
            let context = format!("{tier:?}/colour={color}");
            assert!(text.contains("public"), "{context}");
            assert!(text.contains("tables (2)"), "{context}");
            assert!(text.contains("no permission"), "{context}");
        }
    }
}

#[test]
fn an_open_node_is_distinguishable_from_a_closed_one_without_colour() {
    let mut model = connected_model(Environment::Local);
    with_tree(&mut model);
    let plain = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);

    let opened = render_to_string(&model, &Keymap::new(), &plain, 120, 30);
    model.tree.roots[0].expanded = false;
    let closed = render_to_string(&model, &Keymap::new(), &plain, 120, 30);
    assert_ne!(opened, closed, "the chevron must change with the state");
    assert!(opened.contains('v'), "an open node is marked");
    assert!(closed.contains('>'), "a closed node is marked");
}

#[test]
fn the_tree_title_is_a_breadcrumb_to_the_selected_object() {
    let mut model = connected_model(Environment::Local);
    with_tree(&mut model);
    model.tree.selected = 1; // tables (2)
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(
        text.contains("public") && text.contains("tables (2)"),
        "the path to the selection is in the title: {text}"
    );
}

#[test]
fn hiding_the_tree_gives_its_width_back_to_the_editor() {
    let mut model = connected_model(Environment::Local);
    with_tree(&mut model);
    let shown = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(shown.contains("tables (2)"));

    model.sidebar_visible = false;
    let hidden = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(!hidden.contains("tables (2)"), "the tree is gone");
    assert!(hidden.contains("Editor"), "and the editor is still there");
}

#[test]
fn a_filtered_tree_shows_the_filter_and_says_when_nothing_matches() {
    let mut model = connected_model(Environment::Local);
    with_tree(&mut model);
    model.tree.filtering = true;
    model.tree.filter = "zzz".into();
    let render = |model: &Model| render_to_string(model, &Keymap::new(), &rich(), 120, 30);

    // Nobody has read the groups, so it does not say that there is no such object.
    let unread = model.tree.filter_gaps().unread;
    assert!(unread > 1);
    let text = render(&model);
    assert!(text.contains("zzz"), "the filter text is visible: {text}");
    assert!(text.contains("No match in what was read."), "{text}");
    assert!(
        text.contains(&format!("Did not look in {unread} groups.")),
        "{text}"
    );
    model.tree.filter = "tables".into();
    assert!(render(&model).contains(&format!("{unread} unread")));
    model.tree.filter = "zzz".into();

    let loads = model.tree.load_for_filter();
    assert_eq!(loads.len(), unread);
    let text = render(&model);
    assert!(text.contains("No match so far."), "{text}");
    assert!(
        text.contains(&format!("Still reading {unread} groups.")),
        "{text}"
    );
    for (request, path, _) in loads {
        assert!(model.tree.apply(
            request,
            &path,
            crate::app::tree::MetadataPayload::Objects(Vec::new())
        ));
    }
    let text = render(&model);
    assert!(text.contains("No object matches this filter."), "{text}");
    assert!(text.contains("Searched \"zzz\"."), "{text}");

    // A statement since then can have made one.
    model.tree.note_possible_change();
    for (request, path, _) in model.tree.load_for_filter() {
        let nothing = crate::app::tree::MetadataPayload::Objects(Vec::new());
        assert!(model.tree.apply(request, &path, nothing));
    }
    let text = render(&model);
    assert!(text.contains("No match in what was read."), "{text}");
    assert!(text.contains("Ctrl+K r Reload the tree."), "{text}");
}

#[test]
fn the_tree_says_it_is_reading_the_catalogue_while_it_loads() {
    let mut model = connected_model(Environment::Local);
    model.tree.begin_loading();
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("Reading the catalogue"), "{text}");
}

#[test]
fn a_tree_that_cannot_load_explains_itself_and_offers_a_way_forward() {
    let mut model = connected_model(Environment::Local);
    model.tree.set_error(
        crate::diagnostics::Diagnostic::new(
            crate::diagnostics::DiagnosticKind::Connection,
            "the connection closed",
            "reading the catalogue",
        )
        .next_action("reconnect and try again"),
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("the connection closed"), "{text}");
    assert!(text.contains("reconnect and try again"), "{text}");
}

#[test]
fn hostile_object_names_cannot_emit_escape_sequences_from_the_tree() {
    use crate::postgres::{ObjectKind, ObjectSummary, SchemaSummary};
    let mut model = connected_model(Environment::Local);
    let mut counts = std::collections::BTreeMap::new();
    counts.insert(ObjectKind::Table, 1);
    model.tree.set_schemas(vec![SchemaSummary {
        name: "\x1b[2Jpublic".into(),
        usable: true,
        counts,
    }]);
    model.tree.expand_schema(&[0]);
    model.tree.selected = 1;
    let (request, path, _) = model.tree.expand_selected().expect("load");
    model.tree.apply(
        request,
        &path,
        crate::app::tree::MetadataPayload::Objects(vec![ObjectSummary {
            kind: ObjectKind::Table,
            schema: "public".into(),
            name: "\x1b[31mgotcha".into(),
            readable: true,
            detail: None,
        }]),
    );

    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(
        !text.contains('\x1b'),
        "an escape in an object name reached the screen"
    );
}

// ----------------------------------------------------------- palette

#[test]
fn the_palette_shows_the_query_the_matches_and_how_to_leave() {
    let mut model = connected_model(Environment::Local);
    model.palette = Some(crate::app::palette::Palette::new(vec![
        crate::app::palette::PaletteEntry {
            label: "Run the whole buffer".into(),
            detail: "Ctrl+R".into(),
            group: "Command",
            command: crate::app::palette::PaletteCommand::Run(
                crate::app::message::Action::RunBuffer,
            ),
        },
        crate::app::palette::PaletteEntry {
            label: "orders".into(),
            detail: "table \"public\".\"orders\"".into(),
            group: "Object",
            command: crate::app::palette::PaletteCommand::Insert("\"public\".\"orders\"".into()),
        },
    ]));

    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("Go to"), "{text}");
    assert!(text.contains("Esc to cancel"), "{text}");
    assert!(text.contains("Run the whole buffer"), "{text}");
    assert!(text.contains("orders"), "{text}");
    assert!(
        text.contains("Command"),
        "entries say which group they are in"
    );
    assert!(text.contains("2 matches"), "the count is visible: {text}");
}

#[test]
fn the_palette_says_when_nothing_matches_rather_than_going_blank() {
    let mut model = connected_model(Environment::Local);
    let mut palette = crate::app::palette::Palette::new(vec![crate::app::palette::PaletteEntry {
        label: "orders".into(),
        detail: String::new(),
        group: "Object",
        command: crate::app::palette::PaletteCommand::Insert("orders".into()),
    }]);
    palette.query = "zzzz".into();
    model.palette = Some(palette);

    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("Nothing matches that."), "{text}");
    assert!(text.contains("0 matches"), "{text}");
}

#[test]
fn the_connection_picker_names_the_default_profile_and_secret_boundary() {
    let mut model = connected_model(Environment::Local);
    model.palette = Some(crate::app::palette::Palette::over_connections(vec![
        crate::app::palette::PaletteEntry {
            label: "Use default connection settings".into(),
            detail: "ordinary resolution; no profile selected".into(),
            group: "Default",
            command: crate::app::palette::PaletteCommand::ConnectProfile(None),
        },
        crate::app::palette::PaletteEntry {
            label: "orders-prod".into(),
            detail: "db.example.net:5432 | orders | role app | read-only".into(),
            group: "Profiles",
            command: crate::app::palette::PaletteCommand::ConnectProfile(Some(
                "orders-prod".into(),
            )),
        },
    ]));

    let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 34);
    for expected in [
        "Connection picker",
        "Use default connection settings",
        "ordinary resolution",
        "orders-prod",
        "Profiles",
        "passwords",
        "provider tokens",
        "Enter to connect",
    ] {
        assert!(text.contains(expected), "{expected:?} missing:\n{text}");
    }

    if let Some(palette) = model.palette.as_mut() {
        palette.move_selection(1);
    }
    let second_selected = render_to_string(&model, &Keymap::new(), &rich(), 140, 34);
    assert!(
        second_selected.contains("read-only"),
        "selected profile preview must include its detail:\n{second_selected}"
    );

    let plain = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::HighContrast, false, GlyphTier::Ascii),
        140,
        34,
    );
    assert!(plain.contains("Connection picker"), "{plain}");
    assert!(plain.is_ascii(), "picker ASCII mode emitted non-ASCII");

    let compact = render_to_string(&model, &Keymap::new(), &rich(), 80, 24);
    assert!(compact.contains("Connection picker"), "{compact}");
    let no_colour = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Unicode),
        100,
        24,
    );
    assert!(no_colour.contains("read-only"), "{no_colour}");
    let reduced = Presentation::new(
        Theme::new(ThemeChoice::Dark, true),
        Glyphs::new(GlyphTier::Unicode),
        true,
    );
    let reduced_text = render_to_string(&model, &Keymap::new(), &reduced, 100, 24);
    assert!(reduced_text.contains("Connection picker"), "{reduced_text}");
}

#[test]
fn the_export_palette_names_shapes_and_retained_row_scope() {
    let mut model = connected_model(Environment::Local);
    model.palette = Some(crate::app::palette::Palette::over_export_formats(
        [
            crate::app::model::ExportFormat::Csv,
            crate::app::model::ExportFormat::Tsv,
            crate::app::model::ExportFormat::Json,
            crate::app::model::ExportFormat::Ndjson,
            crate::app::model::ExportFormat::Markdown,
            crate::app::model::ExportFormat::Html,
            crate::app::model::ExportFormat::Parquet,
        ]
        .into_iter()
        .map(|format| crate::app::palette::PaletteEntry {
            label: format.label().to_owned(),
            detail: format!("{}; {}", format.description(), format.extension()),
            group: "Formats",
            command: crate::app::palette::PaletteCommand::ChooseExportFormat(format),
        })
        .collect(),
        "3 row(s) ready: retained rows on screen only; choose a shape before naming the destination.",
    ));

    let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 34);
    for expected in [
        "Export format",
        "retained rows on screen",
        "CSV",
        "TSV",
        "JSON",
        "NDJSON",
        "Markdown",
        "HTML",
        "Parquet",
        "Enter to choose",
    ] {
        assert!(text.contains(expected), "{expected:?} missing:\n{text}");
    }

    let compact = render_to_string(&model, &Keymap::new(), &rich(), 80, 24);
    assert!(compact.contains("Export format"), "{compact}");
    let plain = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::HighContrast, false, GlyphTier::Ascii),
        100,
        24,
    );
    assert!(
        plain.is_ascii(),
        "export palette emitted non-ASCII: {plain}"
    );
    assert!(plain.contains("retained rows on screen"), "{plain}");
    let reduced = Presentation::new(
        Theme::new(ThemeChoice::Dark, true),
        Glyphs::new(GlyphTier::Unicode),
        true,
    );
    let reduced_text = render_to_string(&model, &Keymap::new(), &reduced, 100, 24);
    assert!(reduced_text.contains("Export format"), "{reduced_text}");
}

#[test]
fn connection_details_explain_identity_transport_and_posture_without_secrets() {
    let mut model = connected_model(Environment::Production);
    model.credential_presentation =
        crate::connection::cloud::presentation_registry(&std::collections::BTreeMap::new())
            .remove("entra");
    model.connection_details = true;

    let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 34);
    for expected in [
        "Connection details",
        "Target",
        "Database",
        "Role",
        "PROD",
        "read-write",
        "Microsoft Entra ID",
        "az account get-access-token",
        "TLS required",
        "token is not shown, stored, logged, or written",
        "Esc closes",
    ] {
        assert!(text.contains(expected), "{expected:?} missing:\n{text}");
    }
    assert!(
        !text.contains("access-token --resource"),
        "raw arguments leaked"
    );

    // The same facts survive the bare, no-colour presentation.
    let plain = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::HighContrast, false, GlyphTier::Ascii),
        140,
        34,
    );
    for expected in ["Microsoft Entra ID", "TLS required", "read-write"] {
        assert!(plain.contains(expected), "{expected:?} missing:\n{plain}");
    }
    assert!(
        plain.is_ascii(),
        "ASCII presentation emitted non-ASCII text"
    );
}

/// A short terminal cannot hold every fact at once, but shows each one.
#[test]
fn connection_details_scroll_to_their_last_fact() {
    use crate::app::message::{Action, Direction, Message};

    for size in [(80, 24), (60, 16)] {
        let mut model = connected_model(Environment::Production);
        model.connection_details = true;
        model.size = size;
        let draw = |model: &Model| render_to_string(model, &Keymap::new(), &rich(), size.0, size.1);
        let press = |model: &mut Model, action: Action| {
            let effects = crate::app::update(model, Message::Action(action));
            assert!(effects.is_empty() && model.connection_details);
        };

        let first = draw(&model);
        assert!(first.contains("Rows 1-"), "{first}");
        assert!(!first.contains("Password routes"), "{first}");
        press(&mut model, Action::Move(Direction::Down));
        assert!(draw(&model).contains("Rows 2-"), "{}", draw(&model));

        let mut seen = first;
        for _ in 0..80 {
            press(&mut model, Action::Move(Direction::Down));
            seen.push_str(&draw(&model));
        }
        for fact in ["Target", "TLS", "Guarantee", "Password routes", "closes."] {
            assert!(seen.contains(fact), "{fact:?} never shown at {size:?}");
        }
        // The last row is on screen, and one step up already moves.
        let end = draw(&model);
        assert!(end.contains("closes."), "{end}");
        press(&mut model, Action::Move(Direction::Up));
        assert_ne!(draw(&model), end);
        press(&mut model, Action::MoveBufferStart);
        assert!(draw(&model).contains("Rows 1-"));
    }
    let mut model = connected_model(Environment::Local);
    model.connection_details = true;
    let whole = render_to_string(&model, &Keymap::new(), &rich(), 140, 60);
    assert!(!whole.contains("Rows 1-"), "{whole}");
}

#[test]
fn connection_details_name_the_key_exchange_group_only_when_it_was_read() {
    use crate::postgres::KeyExchange;
    use rustls::NamedGroup;

    let render = |key_exchange: KeyExchange| {
        let mut model = Model::new(100);
        model.connection = ConnectionState::Connected(session(
            Environment::Production,
            TlsState::Active {
                version: "TLSv1.3".into(),
                cipher: "TLS_AES_256_GCM_SHA384".into(),
                mode: crate::connection::SslMode::VerifyFull,
                key_exchange,
            },
        ));
        model.connection_details = true;
        // Long rows wrap between words inside the panel border, so compare the
        // words and not the line breaks or the border.
        render_to_string(&model, &Keymap::new(), &rich(), 140, 34)
            .replace(
                ['\u{2503}', '\u{250f}', '\u{2513}', '\u{2517}', '\u{251b}'],
                " ",
            )
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };

    let hybrid = render(KeyExchange::Negotiated(NamedGroup::X25519MLKEM768));
    assert!(
        hybrid.contains("TLS TLSv1.3 verify-full X25519MLKEM768"),
        "{hybrid}"
    );
    assert!(
        hybrid.contains("X25519MLKEM768 is post-quantum"),
        "{hybrid}"
    );

    let classical = render(KeyExchange::Negotiated(NamedGroup::X25519));
    assert!(
        classical.contains("TLS TLSv1.3 verify-full X25519"),
        "{classical}"
    );
    assert!(
        classical.contains("X25519 is classical, not post-quantum"),
        "{classical}"
    );
    assert!(!classical.contains("MLKEM768"), "{classical}");

    let unread = render(KeyExchange::Unknown);
    assert!(
        unread.contains("not read back for this session"),
        "{unread}"
    );
    assert!(
        unread.contains("not claimed to be post-quantum"),
        "{unread}"
    );
    assert!(!unread.contains("MLKEM768"), "{unread}");
    assert!(!unread.contains("is post-quantum"), "{unread}");
}

#[test]
fn connection_details_never_guess_a_cloud_identity_for_password_sessions() {
    let mut model = connected_model(Environment::Local);
    model.connection_details = true;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 34);
    assert!(text.contains("No cloud token was requested"), "{text}");
    assert!(
        text.contains(".pgpass"),
        "supported password routes are stated"
    );
    assert!(!text.contains("Microsoft Entra"), "identity was invented");
}

#[test]
fn connection_details_sanitise_custom_provider_display_text() {
    let mut model = connected_model(Environment::Local);
    model.credential_provider = Some("corp\x1b[31m".into());
    model.credential_presentation = Some(
        crate::connection::cloud::Provider {
            name: "corp\x1b[31m".into(),
            command: vec!["token\x1b[2J".into(), "--secret".into()],
            extract: crate::connection::cloud::Extract::Raw,
            timeout: std::time::Duration::from_secs(60),
            remedy: "run corp login".into(),
        }
        .presentation(),
    );
    model.connection_details = true;
    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        140,
        34,
    );
    assert!(
        !text.contains('\x1b'),
        "escape reached the rendered terminal"
    );
    assert!(
        text.contains("\\x1B[31m"),
        "sanitised provider name is visible"
    );
    assert!(!text.contains("--secret"), "provider arguments leaked");
}

#[test]
fn connection_details_surface_configured_session_timeouts() {
    let mut model = connected_model(Environment::Production);
    if let ConnectionState::Connected(info) = &mut model.connection {
        info.statement_timeout = Some(Duration::from_secs(30));
        info.lock_timeout = Some(Duration::from_millis(500));
        info.idle_in_transaction_session_timeout = Some(Duration::from_secs(120));
    }
    model.connection_details = true;

    let text = render_to_string(&model, &Keymap::new(), &rich(), 140, 36);
    assert!(text.contains("Statement timeout"), "{text}");
    assert!(text.contains("30s"), "{text}");
    assert!(text.contains("Lock timeout"), "{text}");
    assert!(text.contains("500ms"), "{text}");
    assert!(text.contains("Idle-in-tx timeout"), "{text}");
    assert!(text.contains("2m"), "{text}");
    assert!(text.contains("Search path"), "{text}");
}

// ------------------------------------------------------------ chords

#[test]
fn a_pending_chord_lists_every_key_that_could_follow_it() {
    let mut model = connected_model(Environment::Local);
    model.prefix_pending = true;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);

    assert!(
        text.contains("Ctrl+K"),
        "the popup names the prefix: {text}"
    );
    for (key, _, description) in crate::ui::keymap::CHORDS {
        let label = crate::ui::keymap::chord_key_label(*key);
        assert!(
            text.contains(&format!(" {label} ")),
            "key {key} is missing from {text}"
        );
        let prefix: String = description.chars().take(24).collect();
        assert!(
            text.contains(*description) || (text.contains(&prefix) && text.contains('\u{2026}')),
            "{key} ({description}) is missing or clipped unexpectedly in 120x30:\n{text}"
        );
    }

    // On a wider terminal that fits 3 full columns, every description appears untruncated.
    let wide = render_to_string(&model, &Keymap::new(), &rich(), 174, 30);
    for (key, _, description) in crate::ui::keymap::CHORDS {
        assert!(wide.contains(*description), "{key} is missing from {wide}");
    }
}

#[test]
fn compact_ascii_prefix_card_names_space_and_respects_an_explicit_space_binding() {
    use crate::config::schema::KeySpec;
    let mut model = connected_model(Environment::Local);
    model.prefix_pending = true;
    let pres = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let mut keys =
        std::collections::BTreeMap::from([("begin-prefix".into(), KeySpec::One("alt+k".into()))]);
    for space_bound in [false, true] {
        if space_bound {
            keys.insert("focus-next".into(), KeySpec::One("space".into()));
        }
        let keymap = Keymap::from_config(&keys).unwrap();
        model.keymap_snapshot = keymap.snapshot();
        let text = render_to_string(&model, &keymap, &pres, 40, 8);
        assert!(text.contains("Alt+K then"), "{text}");
        assert_eq!(
            text.contains("Space  Show schema completion"),
            !space_bound,
            "{text}"
        );
    }
}

#[test]
fn chord_menu_renders_three_balanced_columns_in_unicode_and_ascii() {
    let mut model = connected_model(Environment::Local);
    model.prefix_pending = true;
    let keymap = Keymap::new();

    for (tier, divider, marker) in [
        (GlyphTier::Unicode, "\u{2502}", "\u{2026}"),
        (GlyphTier::Ascii, "|", "..."),
    ] {
        for (w, h) in [(120u16, 30u16), (114u16, 26u16)] {
            let pres = presentation(ThemeChoice::Dark, true, tier);
            let buf = rendered_buffer(&model, &pres, w, h);
            let text = buffer_to_string(&buf);

            assert!(text.contains("Ctrl+K then"), "{tier:?} {w}x{h}: {text}");
            if tier == GlyphTier::Ascii {
                assert!(
                    text.is_ascii(),
                    "ASCII chord menu emitted non-ASCII at {w}x{h}:\n{text}"
                );
            }

            // At least one row has 2 column dividers (meaning 3 columns).
            let has_three_columns = (0..h).any(|y| {
                let row: String = (0..w).map(|x| buf[(x, y)].symbol()).collect();
                row.matches(divider).count() >= 2
            });
            assert!(
                has_three_columns,
                "{tier:?} at {w}x{h} must render 3 columns with '{divider}' dividers:\n{text}"
            );

            // Every chord key and recognizable description (or bounded ellipsis) appears cleanly.
            for (key, _, description) in crate::ui::keymap::CHORDS {
                let label = crate::ui::keymap::chord_key_label(*key);
                assert!(
                    text.contains(&format!(" {label} ")),
                    "{tier:?} {w}x{h}: key {key} missing:\n{text}"
                );
                let prefix: String = description.chars().take(20).collect();
                assert!(
                    text.contains(*description)
                        || (text.contains(&prefix) && text.contains(marker)),
                    "{tier:?} {w}x{h}: description for {key} missing:\n{text}"
                );
            }
        }
    }
    let _ = keymap;
}

#[test]
fn a_failed_transaction_takes_over_the_results_and_names_the_way_out() {
    let mut model = connected_model(Environment::Local);
    with_rows(&mut model, &["n"], &[&[Cell::Text("1".into())]]);
    model.transaction = crate::query::result::TransactionState::Failed;

    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Transaction failed"), "{text}");
    assert!(text.contains("ROLLBACK"), "the way out is named: {text}");
}

#[test]
fn a_failed_transaction_with_an_error_still_shows_recovery_in_the_results() {
    let mut model = connected_model(Environment::Local);
    with_rows(&mut model, &["n"], &[&[Cell::Text("1".into())]]);
    model.transaction = crate::query::result::TransactionState::Failed;
    model.error = Some(
        crate::diagnostics::Diagnostic::new(
            crate::diagnostics::DiagnosticKind::Query,
            "current transaction is aborted",
            "running statement 1",
        )
        .likely_cause("an earlier statement failed")
        .next_action("roll back the transaction"),
    );

    for (width, height) in [(100, 30), (60, 20)] {
        let text = render_to_string(&model, &Keymap::new(), &rich(), width, height);
        assert!(
            text.contains("Transaction failed"),
            "{width}x{height}: {text}"
        );
        assert!(
            text.contains("current transaction is aborted"),
            "the original diagnostic remains visible at {width}x{height}: {text}"
        );
        assert!(
            text.contains("ROLLBACK"),
            "the recovery instruction is visible at {width}x{height}: {text}"
        );
    }
}

#[test]
fn the_transaction_state_is_always_in_the_status_line() {
    let mut model = connected_model(Environment::Local);
    for (state, expected) in [
        (
            crate::query::result::TransactionState::Autocommit,
            "Autocommit",
        ),
        (
            crate::query::result::TransactionState::Open,
            "In transaction",
        ),
        (
            crate::query::result::TransactionState::Failed,
            "Transaction failed",
        ),
        (
            crate::query::result::TransactionState::Unknown,
            "Transaction state unknown",
        ),
    ] {
        model.transaction = state;
        let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
        assert!(
            text.contains(expected),
            "{state:?} missing from the status line"
        );
    }
}

#[test]
fn a_write_to_production_asks_before_it_runs() {
    let mut model = connected_model(Environment::Production);
    model.pending_run = Some(crate::app::model::PendingRun {
        sql: "DELETE FROM orders WHERE created_at < now()".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: "orders".into(),
        source: None,
    });

    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Confirm"), "{text}");
    assert!(
        text.contains("[PROD]"),
        "the classification is on the prompt"
    );
    assert!(
        text.contains("destroys data"),
        "it says what the statement does"
    );
    assert!(
        text.contains("DELETE FROM orders"),
        "and shows the statement"
    );
    assert!(
        text.contains("Type the database name"),
        "a destructive statement is worth typing for: {text}"
    );
    assert!(
        text.contains("Database permissions are the real control"),
        "the prompt must not overstate its own certainty"
    );
}

#[test]
fn a_lesser_change_asks_without_making_anyone_type() {
    let mut model = connected_model(Environment::Production);
    model.pending_run = Some(crate::app::model::PendingRun {
        sql: "UPDATE orders SET total = 0".into(),
        impact: crate::query::Impact::Write,
        typed: String::new(),
        required: "orders".into(),
        source: None,
    });
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Enter/Ctrl+R to run it"), "{text}");
    assert!(
        !text.contains("Type the database name"),
        "typing a word for every write would train people to type it"
    );
}

fn plan_model(analyzed: bool) -> Model {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    model.plan.ready(
        crate::query::PlanDocument::parse(
            r#"[{"Plan":{"Node Type":"Nested Loop","Startup Cost":0.1,"Total Cost":18.4,"Plan Rows":4,"Actual Rows":40,"Actual Total Time":12.0,"Actual Loops":2,"Plans":[{"Node Type":"Seq Scan","Relation Name":"orders","Startup Cost":0,"Total Cost":24,"Plan Rows":100,"Actual Rows":1000,"Actual Total Time":7.0,"Actual Loops":2,"Filter":"owner = 'demo'"},{"Node Type":"Index Scan","Relation Name":"items","Index Name":"items_order_idx","Plan Rows":4,"Actual Rows":4,"Actual Total Time":1.0,"Actual Loops":2}]},"Planning Time":0.3,"Execution Time":25.7}]"#,
            analyzed,
        )
        .expect("plan fixture"),
    );
    model
}

#[test]
fn a_plain_plan_is_a_readable_tree_with_estimate_only_wording() {
    let model = plan_model(false);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("EXPLAIN"), "{text}");
    assert!(text.contains("Nested Loop"), "{text}");
    assert!(text.contains("Seq Scan orders"), "{text}");
    assert!(text.contains("est rows"), "{text}");
    assert!(text.contains("cost units"), "{text}");
    assert!(
        text.contains("not measured"),
        "plain plans do not imply timing"
    );
    assert!(
        text.contains("Hotspot Seq Scan") && text.contains("[attention: estimated cost]"),
        "{text}"
    );
}

#[test]
fn an_analyzed_plan_names_observed_metrics_loops_and_mismatch_basis() {
    let model = plan_model(true);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("EXPLAIN ANALYZE"), "{text}");
    assert!(text.contains("actual rows"), "{text}");
    assert!(text.contains("time"), "{text}");
    assert!(text.contains("loops"), "{text}");
    assert!(text.contains("Estimate mismatch"), "{text}");
    assert!(text.contains("measured time"), "{text}");
    assert!(text.contains("25.70 ms"), "{text}");
}

#[test]
fn plan_metrics_keep_width_and_startup_time_distinct_from_cost() {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    model.sidebar_visible = false;
    let document = crate::query::PlanDocument::parse(
        r#"[{"Plan":{"Node Type":"Result","Startup Cost":0.1,"Total Cost":2.5,"Plan Rows":3,"Plan Width":32,"Actual Startup Time":0.25,"Actual Total Time":1.5,"Actual Rows":3,"Actual Loops":2}}]"#,
        true,
    )
    .expect("plan fixture");
    let metrics = plan_metrics(&document.root, true);
    model.plan.ready(document);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 34);
    assert!(text.contains("width 32"), "{text}");
    assert!(text.contains("actual startup 0.25 ms"), "{text}");
    assert!(text.contains("actual total 1.50 ms/loop"), "{text}");
    assert!(metrics.contains("cost 0.10..2.50 cost units"), "{metrics}");
}

#[test]
fn plan_text_survives_narrow_ascii_and_hostile_server_fields() {
    let mut model = plan_model(false);
    model.plan.ready(
        crate::query::PlanDocument::parse(
            r#"[{"Plan":{"Node Type":"Seq\nScan\u001b[31m","Relation Name":"orders","Filter":"password=hunter2-not-a-real-password"}}]"#,
            false,
        )
        .expect("hostile plan fixture"),
    );
    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        60,
        20,
    );
    assert!(
        text.contains("Seq\\nScan"),
        "control text is escaped: {text}"
    );
    assert!(
        text.contains("[redacted]"),
        "secret-shaped text is redacted: {text}"
    );
    for line in text.lines() {
        assert!(
            display_width(line.trim_end()) <= 60,
            "line overflowed: {line:?}"
        );
    }
}

#[test]
fn analyze_confirmation_states_execution_and_side_effects_before_enter() {
    let mut model = connected_model(Environment::Local);
    model.pending_plan = Some(crate::app::model::PendingPlan {
        sql: "SELECT do_work()".into(),
        impact: crate::query::Impact::Read,
        typed: String::new(),
        required: String::new(),
    });
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("will execute the statement"), "{text}");
    assert!(text.contains("Side effects are possible"), "{text}");
    assert!(text.contains("not automatically roll it back"), "{text}");
    assert!(text.contains("Enter/Ctrl+R to execute once"), "{text}");
}

#[test]
fn the_layout_is_chosen_from_the_available_space() {
    assert_eq!(layout_mode(Rect::new(0, 0, 120, 40)), LayoutMode::Full);
    assert_eq!(layout_mode(Rect::new(0, 0, 80, 24)), LayoutMode::Full);
    assert_eq!(layout_mode(Rect::new(0, 0, 60, 20)), LayoutMode::Compact);
    assert_eq!(layout_mode(Rect::new(0, 0, 30, 20)), LayoutMode::TooSmall);
    assert_eq!(layout_mode(Rect::new(0, 0, 100, 5)), LayoutMode::TooSmall);
}

#[test]
fn a_narrow_terminal_gets_one_pane_not_a_clipped_layout() {
    let mut model = connected_model(Environment::Production);
    model.focus = Focus::Editor;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 60, 20);

    assert!(text.contains("Editor"), "{text}");
    assert!(
        !text.contains("Results"),
        "the unfocused pane is dropped, not squeezed"
    );
    assert!(text.contains("[PROD]"), "the production marker survives");
    for line in text.lines() {
        assert!(
            display_width(line.trim_end()) <= 60,
            "line overflowed: {line:?}"
        );
    }
}

#[test]
fn a_tiny_terminal_explains_itself_and_offers_a_way_out() {
    let model = connected_model(Environment::Local);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 30, 6);
    assert!(text.contains("Terminal too small"), "{text}");
    assert!(text.contains("40x8"), "the usable minimum is stated");
    assert!(text.contains("30x6"), "the current size is stated");
    assert!(
        text.contains("ignatius query"),
        "a line-oriented route is offered"
    );
}

#[test]
fn a_stale_pending_chord_cannot_cover_the_too_small_warning() {
    let mut model = connected_model(Environment::Local);
    model.prefix_pending = true;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 30, 6);

    assert!(text.contains("Terminal too small"), "{text}");
    assert!(text.contains("Now 30x6, need 40x8"), "{text}");
    assert!(text.contains("Run: ignatius query"), "{text}");
    assert!(
        !text.contains("then"),
        "the hidden chord must not paint over warning: {text}"
    );
}

#[test]
fn the_smallest_header_keeps_safety_labels_and_a_painted_palette_control() {
    use crate::query::result::TransactionState;
    use crate::ui::widgets::{Region, region_at};

    let mut model = Model::new(100);
    let mut info = session(Environment::Staging, TlsState::Disabled);
    info.read_only = true;
    model.connection = ConnectionState::Connected(info);
    model.transaction = TransactionState::Failed;
    model.size = (40, 8);
    model.presentation = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let area = Rect::new(0, 0, 40, 8);
    let keymap = Keymap::new();

    let text = render_to_string(&model, &keymap, &model.presentation, 40, 8);
    assert_eq!(
        text.lines().next().unwrap(),
        "[STAGING] [READ ONLY] [TX FAILED] [Menu]"
    );
    assert_eq!(region_at(&model, area, 33, 0), Some(Region::Header));
    for column in 34..40 {
        assert_eq!(
            region_at(&model, area, column, 0),
            Some(Region::PaletteOpen)
        );
    }

    model.mouse_enabled = false;
    let text = render_to_string(&model, &keymap, &model.presentation, 40, 8);
    let header = text.lines().next().unwrap();
    for label in ["[STAGING]", "[READ ONLY]", "[TX FAILED]"] {
        assert!(header.contains(label), "{header}");
    }
    assert!(!header.contains("[Menu]"), "{header}");
    assert_eq!(region_at(&model, area, 39, 0), Some(Region::Header));
}

#[test]
fn help_end_reaches_the_last_chord_in_the_actual_buffer() {
    let mut model = connected_model(Environment::Local);
    model.size = (120, 30);
    let keymap = Keymap::new();
    model.keymap_snapshot = keymap.snapshot();
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::ToggleHelp),
    );
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::MoveBufferEnd),
    );
    let text = render_to_string(&model, &keymap, &rich(), 120, 30);
    let (last, _, description) = crate::ui::keymap::CHORDS.last().unwrap();
    assert!(
        text.contains(&format!("Ctrl+K {last}")),
        "the final chord is reachable: {text}"
    );
    assert!(
        text.contains(description),
        "the final description is reachable: {text}"
    );
    assert!(text.contains("Esc to close"));
}

#[test]
fn help_opened_from_an_inspector_is_drawn_above_it_and_returns_to_it() {
    let mut model = connected_model(Environment::Local);
    with_rows(
        &mut model,
        &["value"],
        &[&[Cell::Text("synthetic-inspector-value".into())]],
    );
    model.focus = Focus::Results;
    let keymap = Keymap::new();
    model.keymap_snapshot = keymap.snapshot();
    model.size = (100, 30);
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::ToggleInspector),
    );
    assert!(model.inspector.is_some());
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::ToggleHelp),
    );
    assert!(model.help_open);
    let area = Rect::new(0, 0, 100, 30);
    let view = crate::ui::help::build(&model, &model.presentation, area);
    let mut actual = Buffer::empty(area);
    crate::ui::layout::render(&model, &keymap, area, &mut actual);
    let mut help_only = model.clone();
    help_only.inspector = None;
    let mut expected = Buffer::empty(area);
    crate::ui::layout::render(&help_only, &keymap, area, &mut expected);
    for y in view.outer.y..view.outer.bottom() {
        for x in view.outer.x..view.outer.right() {
            assert_eq!(actual[(x, y)], expected[(x, y)]);
        }
    }
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Activate),
    );
    assert!(!model.help_open && model.inspector.is_some());
}

#[test]
fn help_lists_every_binding_and_how_to_close_it() {
    let mut model = connected_model(Environment::Local);
    model.help_open = true;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Help"), "{text}");
    assert!(text.contains("Esc to close"));
    assert!(text.contains("Run the whole buffer"));
    assert!(text.contains("Cancel the running statement"));
}

#[test]
fn wide_characters_do_not_overflow_the_line() {
    let mut model = connected_model(Environment::Local);
    with_rows(
        &mut model,
        &["\u{540d}\u{524d}"],
        &[&[Cell::Text(
            "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{30c6}\u{30ad}\u{30b9}\u{30c8}".into(),
        )]],
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 80, 24);
    for line in text.lines() {
        assert!(
            display_width(line.trim_end()) <= 80,
            "line is {} cells: {line:?}",
            display_width(line.trim_end())
        );
    }
}

#[test]
fn a_disconnected_model_still_renders_without_panicking() {
    let model = Model::new(100);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 100, 30);
    assert!(text.contains("Not connected"), "{text}");
    assert!(text.contains("[UNCLASSIFIED]"));
}

#[test]
fn every_size_renders_without_panicking() {
    // Resize storms and odd geometries must not be able to crash the client.
    let mut model = connected_model(Environment::Production);
    with_rows(
        &mut model,
        &["a", "b", "c"],
        &[&[Cell::Text("1".into()), Cell::Null, Cell::Text("x".into())]],
    );
    model.help_open = true;
    model.phase = QueryPhase::Running {
        job: JobId(1),
        statements: 1,
    };
    for width in [1u16, 2, 8, 39, 40, 41, 79, 80, 81, 200] {
        for height in [1u16, 2, 7, 8, 9, 23, 24, 25, 60] {
            let _ = render_to_string(&model, &Keymap::new(), &rich(), width, height);
        }
    }
}

#[test]
fn notice_pending_badge_is_global_through_zoom_plan_and_ascii() {
    use crate::query::result::{NoticeCount, NoticeCounts};
    for size in [(40, 8), (100, 30)] {
        for focus in [Focus::Editor, Focus::Objects, Focus::Results] {
            let mut model = connected_model(Environment::Local);
            model.size = size;
            model.focus = focus;
            model.splits.zoomed = true;
            model.presentation = Presentation::new(
                Theme::new(ThemeChoice::Dark, false),
                Glyphs::new(GlyphTier::Ascii),
                true,
            );
            model.notice_state.pending = NoticeCounts {
                omitted: NoticeCount::Exact(4),
                shortened: NoticeCount::Exact(1),
                ..NoticeCounts::default()
            };
            let text =
                render_to_string(&model, &Keymap::new(), &model.presentation, size.0, size.1);
            assert!(
                text.contains("Notices: O4 S1") || text.contains("Notices: 4 omitted, 1 shortened"),
                "global client badge missing: {text}"
            );
            assert!(
                text.contains(model.transaction.label()),
                "query/transaction facts remain"
            );
        }
    }
}

#[test]
fn notice_pending_defers_under_help_and_each_review_without_changing_required_geometry() {
    use crate::query::result::{NoticeCount, NoticeCounts};
    let mut model = connected_model(Environment::Local);
    model.size = (40, 8);
    model.notice_state.pending = NoticeCounts {
        omitted: NoticeCount::Exact(4),
        ..NoticeCounts::default()
    };
    model.help_open = true;
    let help = render_to_string(&model, &Keymap::new(), &model.presentation, 40, 8);
    assert!(!help.contains("Notices: O4"));
    assert!(model.notice_state.pending.needs_report());
    model.help_open = false;
    let ordinary = render_to_string(&model, &Keymap::new(), &model.presentation, 40, 8);
    assert!(ordinary.contains("Notices: O4") || ordinary.contains("Notices: 4 omitted"));
    // The shared review builder receives the unchanged whole frame; no global
    // notice row is reserved from protected input/body/commands.
    let before = crate::ui::layout::pane_geometry(&model, Rect::new(0, 0, 40, 8));
    model.notice_state.pending = NoticeCounts::default();
    let after = crate::ui::layout::pane_geometry(&model, Rect::new(0, 0, 40, 8));
    assert_eq!(before.body, after.body);
}

#[test]
fn retained_result_later_loss_is_visible_with_complete_first_set() {
    let mut model = connected_model(Environment::Local);
    with_rows(&mut model, &["first"], &[&[Cell::Text("healthy".into())]]);
    let mut execution = model.last_execution.take().unwrap();
    let mut later = ResultSet::new(vec!["later".into()], 1);
    later.push(vec![Cell::Text("retained".into())]);
    later.push(vec![Cell::Text("received but dropped".into())]);
    execution.statements.push(StatementResult {
        result_set: Some(later),
        rows_affected: Some(2),
        elapsed: Duration::ZERO,
        notices: Vec::new(),
    });
    model.phase = QueryPhase::Running {
        job: execution.job,
        statements: 2,
    };
    crate::app::update(
        &mut model,
        crate::app::Message::ExecutionFinished(Box::new(execution)),
    );
    assert_eq!(
        model.visible_result().unwrap().rows[0][0],
        Cell::Text("healthy".into())
    );
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(
        text.contains("Data limited in 1 result set(s)"),
        "later-set loss was hidden by a complete first set: {text}"
    );
}

fn retained_loss_model(unavailable: bool) -> Model {
    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Results;
    let rows: Vec<Vec<Cell>> = (0..60)
        .map(|n| vec![Cell::Text(format!("bound-row-{n}"))])
        .collect();
    with_rows(
        &mut model,
        &["value"],
        &rows.iter().map(Vec::as_slice).collect::<Vec<_>>(),
    );
    let mut execution = model.last_execution.take().unwrap();
    if unavailable {
        let mut set = ResultSet::unavailable(3, 100);
        set.rows_seen = 7;
        execution.statements[0].result_set = Some(set);
    } else {
        let mut set = ResultSet::new(vec!["later".into()], 0);
        set.push(vec![Cell::Text("dropped".into())]);
        execution.statements.push(StatementResult {
            result_set: Some(set),
            rows_affected: Some(1),
            elapsed: Duration::ZERO,
            notices: Vec::new(),
        });
    }
    model.phase = QueryPhase::Running {
        job: execution.job,
        statements: 2,
    };
    crate::app::update(
        &mut model,
        crate::app::Message::ExecutionFinished(Box::new(execution)),
    );
    model
}

#[test]
fn retained_result_unavailable_is_truthful_at_minimum_and_enlarged_in_all_presentations() {
    use crate::config::Density;
    use crate::ui::theme::ColorDepth;
    for density in [Density::Comfortable, Density::Compact] {
        for theme in [
            ThemeChoice::Dark,
            ThemeChoice::Light,
            ThemeChoice::HighContrast,
        ] {
            for (depth, tier) in [
                (ColorDepth::TrueColor, GlyphTier::Unicode),
                (ColorDepth::None, GlyphTier::Ascii),
            ] {
                for (width, height) in [(40, 8), (79, 24), (120, 30), (20, 4), (0, 0)] {
                    let mut model = retained_loss_model(true);
                    model.size = (width, height);
                    model.presentation = Presentation::new(
                        Theme::new(theme, true).with_depth(depth),
                        Glyphs::new(tier),
                        false,
                    )
                    .with_density(density);
                    for zoomed in [false, true] {
                        model.splits.zoomed = zoomed;
                        let text = render_to_string(
                            &model,
                            &Keymap::new(),
                            &model.presentation,
                            width,
                            height,
                        );
                        if width >= 40 && height >= 8 {
                            assert!(
                                text.contains("Result data unavailable"),
                                "{width}x{height}: {text}"
                            );
                            assert!(text.contains("3 source columns; 7 received rows"), "{text}");
                            assert!(text.contains("Data limited in 1 result set(s)"), "{text}");
                            assert!(
                                !text.contains("No rows returned") && !text.contains("No result"),
                                "{text}"
                            );
                            if width >= 120 {
                                assert!(
                                    text.contains("For a future complete streaming export"),
                                    "{text}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn minimum_results_keep_retention_warnings_and_active_notices() {
    let mut model = retained_loss_model(false);
    model.size = (40, 8);
    model.presentation = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let keymap = Keymap::new();
    let warning = "Data limited in 1 result set(s)";
    let notice = "Keep this grid notice";

    let compact = render_to_string(&model, &keymap, &model.presentation, 40, 8);
    assert!(compact.contains(warning), "{compact}");
    assert!(compact.contains("bound-row-0"), "{compact}");

    model.result_grid.note = Some(notice.into());
    let crowded = render_to_string(&model, &keymap, &model.presentation, 40, 8);
    assert!(crowded.contains(warning), "{crowded}");
    assert!(crowded.contains(notice), "{crowded}");

    model.retained_data_loss = Default::default();
    let notice_only = render_to_string(&model, &keymap, &model.presentation, 40, 8);
    assert!(notice_only.contains(notice), "{notice_only}");
    assert!(notice_only.contains("bound-row-0"), "{notice_only}");
}

#[test]
fn retained_result_warning_paging_and_hit_geometry_agree_in_both_densities() {
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        let mut model = retained_loss_model(false);
        model.size = (120, 40);
        model.presentation = rich().with_density(density);
        let text = render_to_string(&model, &Keymap::new(), &model.presentation, 120, 40);
        assert!(text.contains("Data limited in 1 result set(s)"));
        assert!(text.contains("First: result set 2, row cap"), "{text}");
        let count = text
            .lines()
            .filter(|line| line.contains("bound-row-"))
            .count();
        assert_eq!(results_page(&model), count);
        let data_y = text
            .lines()
            .position(|line| line.contains("bound-row-0"))
            .unwrap() as u16;
        let pane = pane_geometry(&model, Rect::new(0, 0, 120, 40))
            .results
            .unwrap();
        assert_eq!(
            crate::ui::widgets::region_at(&model, Rect::new(0, 0, 120, 40), pane.x + 6, data_y),
            Some(crate::ui::widgets::Region::ResultsCell { row: 0, column: 0 })
        );
        crate::app::update(
            &mut model,
            crate::app::Message::Action(crate::app::Action::MovePage(
                crate::app::message::Direction::Down,
            )),
        );
        assert_eq!(model.selected_row, count);
    }
}

#[test]
fn retained_result_footer_survives_zoom_and_plan_without_losing_pending_notice_facts() {
    let mut model = retained_loss_model(false);
    model.size = (120, 30);
    model.notice_state.pending.omitted = crate::query::result::NoticeCount::Exact(4);
    let loss = model.retained_data_loss;
    for focus in [Focus::Editor, Focus::Objects, Focus::Results] {
        model.focus = focus;
        model.splits.zoomed = true;
        let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
        assert!(text.contains("Limited sets: 1"), "{text}");
        assert!(text.contains("Notices: 4 omitted"), "{text}");
    }
    model.plan = crate::app::plan::PlanView::loading(JobId(8), false);
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(text.contains("Limited sets: 1"), "{text}");
    model.plan.clear();
    model.focus = Focus::Results;
    assert!(
        render_to_string(&model, &Keymap::new(), &rich(), 120, 30)
            .contains("Data limited in 1 result set(s)")
    );
    assert_eq!(model.retained_data_loss, loss);
    assert_eq!(
        model.notice_state.pending.omitted,
        crate::query::result::NoticeCount::Exact(4)
    );
}

#[test]
fn compact_objects_show_insert_limit_alongside_retained_result_warning() {
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        let mut model = connected_model(Environment::Local);
        model.size = (40, 8);
        model.focus = Focus::Objects;
        model.splits.zoomed = true;
        model.insert_template_notice = Some("65 values, max 64".into());
        model.retained_data_loss.limited_sets = 1;
        let presentation =
            presentation(ThemeChoice::Dark, false, GlyphTier::Ascii).with_density(density);
        let text = render_to_string(&model, &Keymap::new(), &presentation, 40, 8);
        assert!(
            text.lines()
                .any(|line| { line.contains("65 values, max 64") && line.contains("[focused]") }),
            "{text}"
        );
        assert!(
            text.lines().last().unwrap().contains("Limited sets: 1"),
            "{text}"
        );
        assert_eq!(text.matches("65 values, max 64").count(), 1);
    }
}

#[test]
fn compact_insert_limit_uses_footer_when_a_query_error_owns_the_body() {
    let mut model = connected_model(Environment::Local);
    model.size = (40, 8);
    model.focus = Focus::Objects;
    model.insert_template_notice = Some("65 values, max 64".into());
    model.error = Some(crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Query,
        "synthetic query error",
        "running a query",
    ));
    let presentation = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let text = render_to_string(&model, &Keymap::new(), &presentation, 40, 8);
    assert!(text.contains("synthetic query error"), "{text}");
    assert!(
        text.lines().last().unwrap().contains("65 values, max 64"),
        "{text}"
    );
}

#[test]
fn retention_edge_unavailable_large_counts_are_whole_or_deferred_at_40x8() {
    use crate::query::result::NoticeCount;
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        let mut model = retained_loss_model(true);
        let mut execution = model.last_execution.take().unwrap();
        let mut set = ResultSet::unavailable(usize::MAX, 100);
        set.rows_seen = u64::MAX;
        execution.statements[0].result_set = Some(set);
        model.phase = QueryPhase::Running {
            job: execution.job,
            statements: 1,
        };
        crate::app::update(
            &mut model,
            crate::app::Message::ExecutionFinished(Box::new(execution)),
        );
        model.size = (40, 8);
        model.presentation =
            presentation(ThemeChoice::Dark, false, GlyphTier::Ascii).with_density(density);
        model.notice_state.pending.omitted = NoticeCount::AtLeast(u64::MAX);
        // Fixed cache counts can be large without constructing an enormous control vector.
        model.retained_data_loss.limited_sets = usize::MAX;
        let text = render_to_string(&model, &Keymap::new(), &model.presentation, 40, 8);
        assert!(text.contains("Data limited in"), "{text}");
        // A word may wrap across rows; the numeric token must stay complete.
        let body = text
            .lines()
            .map(|line| line.trim_matches(['|', ' ']))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            body.contains(&format!("Data limited in {} result set(s)", usize::MAX)),
            "{text}"
        );
        if text.contains("source columns") {
            assert!(
                text.contains(&usize::MAX.to_string()) && text.contains("received rows"),
                "{text}"
            );
        }
        assert_eq!(
            model.notice_state.pending.omitted,
            NoticeCount::AtLeast(u64::MAX)
        );
        assert_eq!(model.visible_result().unwrap().rows_seen, u64::MAX);
    }
}

#[test]
fn retention_edge_expanded_zero_prefix_names_retained_loss_instead_of_server_zero() {
    let mut model = retained_loss_model(false);
    let mut execution = model.last_execution.take().unwrap();
    let mut set = ResultSet::new(vec!["value".into()], 100);
    set.retention = crate::query::result::ResultRetention::DataLimit;
    set.rows_seen = 3;
    execution.statements[0].result_set = Some(set);
    model.phase = QueryPhase::Running {
        job: execution.job,
        statements: 2,
    };
    crate::app::update(
        &mut model,
        crate::app::Message::ExecutionFinished(Box::new(execution)),
    );
    model.expanded_row = true;
    model.focus = Focus::Results;
    let text = render_to_string(&model, &Keymap::new(), &rich(), 120, 30);
    assert!(
        text.contains("No retained row to expand; PostgreSQL delivered 3 rows."),
        "{text}"
    );
    assert!(!text.contains("No rows, so"));
}

#[test]
fn retention_edge_unavailable_caption_defers_metadata_to_complete_body_facts() {
    let mut model = retained_loss_model(true);
    let mut execution = model.last_execution.take().unwrap();
    execution.statements[0].result_set = Some(ResultSet::unavailable(usize::MAX, 100));
    execution.statements[0]
        .result_set
        .as_mut()
        .unwrap()
        .rows_seen = u64::MAX;
    model.phase = QueryPhase::Running {
        job: execution.job,
        statements: 1,
    };
    crate::app::update(
        &mut model,
        crate::app::Message::ExecutionFinished(Box::new(execution)),
    );
    let text = render_to_string(
        &model,
        &Keymap::new(),
        &presentation(ThemeChoice::Dark, false, GlyphTier::Ascii),
        120,
        30,
    );
    let caption = text
        .lines()
        .find(|line| line.contains("Results") && line.contains("Completed"))
        .unwrap();
    assert!(
        !caption.chars().any(|c| c.is_ascii_digit()),
        "metadata in an ellipsised caption can invent a smaller count: {caption}"
    );
    assert!(text.contains(&format!(
        "{} source columns; {} received rows",
        usize::MAX,
        u64::MAX
    )));
}

#[test]
fn retention_edge_known_prefix_captions_and_grid_never_clip_received_numerals() {
    for reason in [
        crate::query::result::ResultRetention::RowCap,
        crate::query::result::ResultRetention::DataLimit,
    ] {
        for filtered in [false, true] {
            for (width, height) in [(40, 8), (50, 20), (79, 24), (120, 30)] {
                let mut model = retained_loss_model(false);
                let mut execution = model.last_execution.take().unwrap();
                let set = execution.statements[0].result_set.as_mut().unwrap();
                set.rows_seen = u64::MAX;
                set.retention = reason;
                model.phase = QueryPhase::Running {
                    job: execution.job,
                    statements: 2,
                };
                crate::app::update(
                    &mut model,
                    crate::app::Message::ExecutionFinished(Box::new(execution)),
                );
                model.size = (width, height);
                if filtered {
                    model.result_filter = "bound".into();
                }
                let p = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
                let text = render_to_string(&model, &Keymap::new(), &p, width, height);
                let caption = text
                    .lines()
                    .find(|line| line.contains("Results") && line.contains("Completed"))
                    .unwrap();
                assert!(
                    !caption.chars().any(|c| c.is_ascii_digit()),
                    "limited caption must defer numeric metadata: {caption}"
                );
                if let Some(line) = text.lines().find(|line| line.contains("rows 1-")) {
                    assert!(
                        line.contains("18,446,744,073,709,551,615 returned"),
                        "incomplete received fact: {line}"
                    );
                }
                assert!(text.contains("Data limited in 2 result set(s)"), "{text}");
            }
        }
    }
}

#[test]
fn retention_inner_minimum_split_shows_complete_limited_cue_or_whole_summary() {
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        for inner_rows in [1, 2] {
            let mut model = retained_loss_model(false);
            model.size = (80, 24);
            model.splits.sidebar_cells = Some(60);
            model.splits.editor_rows = Some(if inner_rows == 1 { u16::MAX } else { 18 });
            model.presentation =
                presentation(ThemeChoice::Dark, false, GlyphTier::Ascii).with_density(density);
            model.notice_state.pending.omitted = crate::query::result::NoticeCount::Exact(4);
            let before = model.retained_data_loss;
            let geometry = pane_geometry(&model, Rect::new(0, 0, 80, 24));
            assert_eq!(geometry.results.unwrap().height, inner_rows + 2);
            assert_eq!(geometry.results.unwrap().width, 30);
            let text = render_to_string(&model, &Keymap::new(), &model.presentation, 80, 24);
            if inner_rows == 1 {
                assert!(text.contains("Data limited; enlarge view"), "{text}");
            } else {
                let rows = text
                    .lines()
                    .filter(|line| line.contains("Data limited in") || line.contains("set(s)"))
                    .map(|line| line.trim_matches(['|', ' ']))
                    .collect::<Vec<_>>()
                    .join(" ");
                assert!(rows.contains("Data limited in 1 result set(s)"), "{text}");
            }
            assert!(text.contains("Ready | Autocommit"), "{text}");
            assert!(text.contains("Limited sets: 1"), "{text}");
            assert_eq!(model.retained_data_loss, before);
            assert_eq!(
                model.notice_state.pending.omitted,
                crate::query::result::NoticeCount::Exact(4)
            );
        }
    }
}

#[test]
fn retention_inner_minimum_unavailable_view_defers_counts_without_partial_fact() {
    for density in [
        crate::config::Density::Comfortable,
        crate::config::Density::Compact,
    ] {
        for inner_rows in [1, 2] {
            let mut model = retained_loss_model(true);
            model.size = (80, 24);
            model.splits.sidebar_cells = Some(60);
            model.splits.editor_rows = Some(if inner_rows == 1 { u16::MAX } else { 18 });
            model.presentation =
                presentation(ThemeChoice::Dark, false, GlyphTier::Ascii).with_density(density);
            let before = model.retained_data_loss;
            assert_eq!(
                pane_geometry(&model, Rect::new(0, 0, 80, 24))
                    .results
                    .unwrap()
                    .height,
                inner_rows + 2
            );
            let text = render_to_string(&model, &Keymap::new(), &model.presentation, 80, 24);
            assert!(text.contains("Data unavailable; enlarge"), "{text}");
            assert!(
                !text.contains("source columns") && !text.contains("received rows"),
                "{text}"
            );
            assert_eq!(model.retained_data_loss, before);
            assert_eq!(model.visible_result().unwrap().rows_seen, 7);
            assert!(text.contains("Ready | Autocommit"), "{text}");
        }
    }
}

// ------------------------------------------------- theme curtain (063)

const CURTAIN_WIDTH: u16 = 120;
const CURTAIN_HEIGHT: u16 = 40;

/// A production connection, so the header carries `[PROD]`, presented the way
/// the interactive runtime presents it, with a custom theme in the catalogue so
/// the whole cycle can be walked.
fn curtain_model(depth: crate::ui::theme::ColorDepth) -> Model {
    use crate::ui::theme::{ThemeDefinition, ThemeSelection, ValidatedThemes};
    let mut model = connected_model(Environment::Production);
    model.size = (CURTAIN_WIDTH, CURTAIN_HEIGHT);
    let definition = ThemeDefinition::new(ThemeChoice::Paper);
    model.theme_catalog = ValidatedThemes::resolve(ThemeSelection::Custom, Some(&definition))
        .expect("inherited custom is validated");
    model.presentation = presentation_at_depth(ThemeChoice::Dark, true, GlyphTier::Unicode, depth);
    with_rows(
        &mut model,
        &["id", "note"],
        &[&[Cell::Text("1".into()), Cell::Null]],
    );
    model.motion.enable();
    model
}

/// Switches theme through the reducer, exactly as the key does.
fn switch_theme(model: &mut Model) {
    crate::app::update(
        model,
        crate::app::Message::Action(crate::app::Action::SwitchTheme),
    );
}

/// Draws a frame at the model's size through the runtime's entry point,
/// curtain included.
fn live_frame(model: &Model) -> Buffer {
    let (width, height) = model.size;
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    super::render(model, &Keymap::new(), area, &mut buf);
    buf
}

/// The same model drawn in a chosen theme with no curtain at all.
fn still_frame(model: &Model, theme: &Theme) -> Buffer {
    let presentation = Presentation {
        theme: theme.clone(),
        ..model.presentation.clone()
    };
    let (width, height) = model.size;
    rendered_buffer(model, &presentation, width, height)
}

/// A model `elapsed` into its curtain.
fn at(model: &Model, elapsed: Duration) -> Model {
    let mut later = model.clone();
    later.motion.advance(elapsed);
    later
}

fn same_paint(a: &ratatui::buffer::Cell, b: &ratatui::buffer::Cell) -> bool {
    a.fg == b.fg
        && a.bg == b.bg
        && a.modifier == b.modifier
        && a.underline_color == b.underline_color
}

fn curtain_steps() -> impl Iterator<Item = Duration> {
    (0..=10).map(|step| Duration::from_millis(step * 32))
}

/// The layouts the curtain is checked in: the full workbench, the compact
/// single-pane layout, and the full workbench under an ordinary dashboard
/// overlay that leaves the theme key working.
fn curtain_layouts(depth: crate::ui::theme::ColorDepth) -> [(&'static str, Model); 3] {
    let full = curtain_model(depth);
    let mut compact = curtain_model(depth);
    compact.size = (70, 20);
    assert_eq!(
        layout_mode(Rect::new(0, 0, 70, 20)),
        LayoutMode::Compact,
        "the compact case really is compact"
    );
    let mut overlay = curtain_model(depth);
    overlay.query_performance = Some(crate::app::model::QueryPerformanceState::default());
    let theme = &full.presentation.theme;
    assert_ne!(
        still_frame(&overlay, theme),
        still_frame(&full, theme),
        "the overlay case really draws an overlay"
    );
    [("full", full), ("compact", compact), ("overlay", overlay)]
}

#[test]
fn curtain_old_and_new_frames_carry_identical_text_across_the_whole_cycle() {
    use crate::ui::theme::ColorDepth;
    for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
        for (layout, mut model) in curtain_layouts(depth) {
            for _ in 0..8 {
                switch_theme(&mut model);
                let outgoing = model
                    .motion()
                    .theme_curtain()
                    .unwrap_or_else(|| panic!("{layout}: the curtain runs"))
                    .0
                    .clone();
                // The curtain only exchanges colours, so it is honest only if
                // both themes draw exactly the same text for the same model.
                let old = still_frame(&model, &outgoing);
                let new = still_frame(&model, &model.presentation.theme);
                for (index, (before, after)) in old.content.iter().zip(&new.content).enumerate() {
                    assert_eq!(
                        before.symbol(),
                        after.symbol(),
                        "{layout} {depth:?} {:?} to {:?}, cell {index}",
                        outgoing.selection(),
                        model.presentation.theme.selection()
                    );
                }
                for elapsed in curtain_steps() {
                    let frame = live_frame(&at(&model, elapsed));
                    for (cell, after) in frame.content.iter().zip(&new.content) {
                        assert_eq!(cell.symbol(), after.symbol(), "{layout} at {elapsed:?}");
                    }
                }
                model.motion.settle();
            }
        }
    }
}

#[test]
fn curtain_paints_every_cell_wholly_in_one_theme_behind_a_hard_left_to_right_edge() {
    use crate::ui::theme::ColorDepth;
    for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
        for (layout, mut model) in curtain_layouts(depth) {
            let (width, height) = model.size;
            for _ in 0..8 {
                switch_theme(&mut model);
                let outgoing = model.motion().theme_curtain().unwrap().0.clone();
                let old = still_frame(&model, &outgoing);
                let new = still_frame(&model, &model.presentation.theme);
                let mut previous_front = 0;
                for elapsed in curtain_steps() {
                    let moment = at(&model, elapsed);
                    let frame = live_frame(&moment);
                    let progress = moment.motion().theme_curtain().map_or(1.0, |(_, p)| p);
                    let front = (0..width)
                        .filter(|column| {
                            crate::ui::motion::curtain_shows_incoming(*column, width, progress)
                        })
                        .count() as u16;
                    assert!(
                        front >= previous_front,
                        "{layout}: the edge only moves right"
                    );
                    previous_front = front;
                    let incoming_focus = model
                        .presentation
                        .theme
                        .color(Token::Focus)
                        .expect("focus color");
                    for row in 1..height - 1 {
                        for column in 0..width {
                            let cell = &frame[(column, row)];
                            let expected = if column < front { &new } else { &old };
                            let is_seam = depth == ColorDepth::TrueColor
                                && front > 0
                                && front < width
                                && column == front - 1
                                && !cell.symbol().trim().is_empty();
                            if is_seam {
                                let exp = &expected[(column, row)];
                                assert_eq!(cell.fg, incoming_focus);
                                assert_eq!(cell.bg, exp.bg);
                                assert_eq!(cell.modifier, exp.modifier);
                                assert_eq!(cell.underline_color, exp.underline_color);
                            } else {
                                assert!(
                                    same_paint(cell, &expected[(column, row)]),
                                    "{layout} {depth:?} at {elapsed:?}: ({column}, {row}) is not wholly in one theme"
                                );
                            }
                        }
                    }
                }
                model.motion.settle();
            }
        }
    }
}

#[test]
fn curtain_rails_take_the_new_theme_in_the_first_frame() {
    use crate::ui::theme::ColorDepth;
    for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
        for (layout, mut model) in curtain_layouts(depth) {
            let (width, height) = model.size;
            switch_theme(&mut model);
            let outgoing = model.motion().theme_curtain().unwrap().0.clone();
            let first = live_frame(&model);
            let new = still_frame(&model, &model.presentation.theme);
            let old = still_frame(&model, &outgoing);
            let header: String = (0..width)
                .map(|column| first[(column, 0)].symbol())
                .collect();
            assert!(
                header.contains("PROD"),
                "{layout}: the header carries the badge"
            );
            for column in 0..width {
                for row in [0, height - 1] {
                    assert!(
                        same_paint(&first[(column, row)], &new[(column, row)]),
                        "{layout} {depth:?}: rail cell ({column}, {row}) is not yet in the new theme"
                    );
                }
                for row in 1..height - 1 {
                    assert!(
                        same_paint(&first[(column, row)], &old[(column, row)]),
                        "{layout} {depth:?}: the body starts wholly in the old theme"
                    );
                }
            }
            assert_ne!(old, new, "{layout}: the two themes really differ");
        }
    }
}

#[test]
fn curtain_shows_the_new_theme_immediately_at_16_colours_and_without_colour() {
    use crate::config::ThemeChoice;
    use crate::ui::theme::ColorDepth;
    for (depth, color) in [
        (ColorDepth::Basic16, true),
        (ColorDepth::None, true),
        (ColorDepth::TrueColor, false),
    ] {
        let mut model = curtain_model(depth);
        model.presentation.theme.color = color;
        switch_theme(&mut model);
        assert!(
            !model.is_in_motion(),
            "{depth:?} {color}: the reducer starts nothing"
        );
        // Even a curtain placed by hand is drawn as its final frame.
        model
            .motion
            .begin_theme_curtain(Theme::new(ThemeChoice::Dark, color).with_depth(depth));
        let expected = still_frame(&model, &model.presentation.theme);
        for elapsed in curtain_steps() {
            assert_eq!(
                live_frame(&at(&model, elapsed)),
                expected,
                "{depth:?} {color}"
            );
        }
    }
}

#[test]
fn reduced_motion_frames_are_byte_identical_at_two_motion_times() {
    use crate::ui::theme::ColorDepth;
    for (model_flag, presentation_flag) in [(true, false), (false, true)] {
        let mut model = curtain_model(ColorDepth::TrueColor);
        model.reduced_motion = model_flag;
        model.presentation.reduced_motion = presentation_flag;
        switch_theme(&mut model);
        assert!(!model.is_in_motion());
        let early = live_frame(&model);
        let later = live_frame(&at(&model, Duration::from_millis(160)));
        assert_eq!(early, later);
        assert_eq!(early, still_frame(&model, &model.presentation.theme));

        // A curtain placed by hand is still not drawn under reduced motion.
        model
            .motion
            .begin_theme_curtain(Theme::new(ThemeChoice::Dark, true));
        let early = live_frame(&model);
        let later = live_frame(&at(&model, Duration::from_millis(160)));
        assert_eq!(early, later);
        assert_eq!(early, still_frame(&model, &model.presentation.theme));
    }
}

#[test]
fn curtain_settles_to_exactly_the_plain_new_theme_render() {
    use crate::ui::theme::ColorDepth;
    for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
        let mut model = curtain_model(depth);
        switch_theme(&mut model);
        let mut settled = model.clone();
        let mut left = Duration::from_millis(330);
        while !left.is_zero() {
            let step = left.min(crate::ui::motion::FRAME_INTERVAL);
            crate::app::update(
                &mut settled,
                crate::app::Message::MotionFrame { elapsed: step },
            );
            left -= step;
        }
        assert!(!settled.is_in_motion());
        let plain = still_frame(&model, &model.presentation.theme);
        assert_eq!(live_frame(&settled), plain, "{depth:?}");
        let mut fresh = model.clone();
        fresh.motion = crate::ui::motion::Motion::default();
        assert_eq!(live_frame(&fresh), plain, "{depth:?}");
    }
}

#[test]
fn freshly_built_models_render_settled() {
    let mut model = connected_model(Environment::Production);
    model.presentation = rich();
    model.size = (CURTAIN_WIDTH, CURTAIN_HEIGHT);
    assert_eq!(
        live_frame(&model),
        rendered_buffer(&model, &model.presentation, CURTAIN_WIDTH, CURTAIN_HEIGHT)
    );
    assert!(!model.is_animating());
}

// ------------------------------------------ static background recession (063)

const RECEDE_WIDTH: u16 = 120;
const RECEDE_HEIGHT: u16 = 36;

const BUILT_IN_THEMES: [ThemeChoice; 7] = [
    ThemeChoice::Dark,
    ThemeChoice::Light,
    ThemeChoice::HighContrast,
    ThemeChoice::FieldIndustrial,
    ThemeChoice::Material,
    ThemeChoice::Atelier,
    ThemeChoice::Paper,
];

/// A production workbench with a focused, selected result row, so the frame
/// behind an overlay carries a `Selection` fill and the `[PROD]` capsule.
fn recede_model(presentation: Presentation) -> Model {
    let mut model = connected_model(Environment::Production);
    model.size = (RECEDE_WIDTH, RECEDE_HEIGHT);
    model.presentation = presentation;
    model.focus = Focus::Results;
    model
        .editor
        .set_text("-- why\nSELECT id, note FROM orders;");
    with_rows(
        &mut model,
        &["id", "note"],
        &[
            &[Cell::Text("1".into()), Cell::Null],
            &[Cell::Text("2".into()), Cell::Text("ok".into())],
        ],
    );
    model
}

fn open_palette(model: &mut Model) {
    crate::app::update(
        model,
        crate::app::Message::Action(crate::app::Action::OpenPalette),
    );
    assert!(model.palette.is_some());
}

#[test]
fn compact_commands_preserve_workbench_rails_above_help_and_notice_details() {
    use crate::app::model::NoticeDetails;
    use crate::app::{Action, Message, update};
    use crate::ui::widgets::{Region, palette::palette_box, region_at};

    let area = Rect::new(3, 5, 40, 8);
    let keymap = Keymap::new();
    let presentation = presentation(ThemeChoice::Dark, true, GlyphTier::Unicode);
    for (help_open, notices_open) in [(false, false), (true, false), (false, true)] {
        let mut model = connected_model(Environment::Production);
        model.size = (area.width, area.height);
        model.presentation = presentation.clone();
        model.connection = ConnectionState::Connected(Box::new(SessionInfo {
            read_only: true,
            ..*session(Environment::Production, TlsState::Disabled)
        }));
        if help_open {
            update(&mut model, Message::Action(Action::ToggleHelp));
            model.help_scroll = 2;
        }
        if notices_open {
            model.notice_details = Some(NoticeDetails {
                snapshot: model.notice_state.snapshot(),
                scroll: 3,
            });
        }
        open_palette(&mut model);
        let palette = model.palette.as_mut().unwrap();
        palette.query = "prepare psql command".into();

        let mut workbench = Buffer::empty(area);
        let keys = render_workbench(&model, &keymap, &presentation, area, &mut workbench);
        assert!(keys.close);
        let mut frame = Buffer::empty(area);
        render_with(&model, &keymap, &presentation, area, &mut frame);
        let geometry = pane_geometry(&model, area);
        for rail in [geometry.header, geometry.footer] {
            for x in rail.left()..rail.right() {
                assert_eq!(frame[(x, rail.y)], workbench[(x, rail.y)]);
                assert_eq!(region_at(&model, area, x, rail.y), None);
            }
        }
        let text = buffer_to_string(&frame);
        let header = text.lines().next().unwrap();
        assert!(
            header.contains("[PROD]") && header.contains("[READ ONLY]"),
            "{text}"
        );

        let frame_rect = palette_box(model.palette.as_ref().unwrap(), &presentation, area);
        assert_eq!(frame_rect.intersection(geometry.body), frame_rect);
        let match_row = text
            .lines()
            .position(|line| line.contains("Prepare psql command"))
            .unwrap() as u16
            + area.y;
        assert_eq!(
            region_at(&model, area, frame_rect.x + 1, match_row),
            Some(Region::OverlayItem { index: 0 }),
            "{text}"
        );
        assert_eq!(
            region_at(&model, area, frame_rect.right() - 3, frame_rect.top()),
            Some(Region::PaletteDismiss),
            "{text}"
        );

        update(&mut model, Message::Action(Action::Dismiss));
        assert!(model.palette.is_none());
        assert_eq!(model.help_open, help_open);
        assert_eq!(model.help_scroll, if help_open { 2 } else { 0 });
        assert_eq!(
            model.notice_details.as_ref().map(|detail| detail.scroll),
            notices_open.then_some(3)
        );
        assert_eq!(model.editor.text(), "SELECT 1;");
    }
}

#[test]
fn compact_prepare_keeps_stage_and_close_when_a_layout_notice_owns_the_footer() {
    use crate::app::{Action, Message, update};
    use crate::config::schema::KeySpec;
    use crate::ui::widgets::palette::palette_box;
    use ratatui::buffer::CellWidth;

    let mut model = connected_model(Environment::Local);
    let area = Rect::new(0, 0, 40, 8);
    model.size = (area.width, area.height);
    let ascii = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    update(&mut model, Message::Action(Action::PreparePsqlCommand));
    model.layout_notice = Some(LayoutNotice::SinglePane);
    let frame = palette_box(model.palette.as_ref().unwrap(), &ascii, area);

    for (mouse, binding) in [
        (false, KeySpec::One("ctrl+e".into())),
        (true, KeySpec::Many(Vec::new())),
    ] {
        model.mouse_enabled = mouse;
        let keymap = Keymap::from_config(&std::collections::BTreeMap::from([(
            "dismiss".into(),
            binding,
        )]))
        .unwrap();
        let text = render_to_string(&model, &keymap, &ascii, area.width, area.height);
        let rows: Vec<_> = text.lines().collect();
        let title = rows[usize::from(frame.y)];
        let border = rows[usize::from(frame.bottom() - 1)];
        let footer = rows.last().unwrap();
        assert!(
            footer.contains("Ready|Autocommit Already single-pane."),
            "{text}"
        );
        assert!(text.contains(r"Append \watch to current tab"), "{text}");
        assert!(text.contains("[Enter] Stage"), "{text}");
        assert_eq!(text.matches("Close").count(), 1, "{text}");
        if mouse {
            assert!(title.contains("[Close]"), "{text}");
        } else {
            assert!(border.contains("[Ctrl+E] Close"), "{text}");
        }
    }

    model.mouse_enabled = false;
    let keymap = Keymap::from_config(&std::collections::BTreeMap::from([(
        "dismiss".into(),
        KeySpec::One("ctrl+\u{ff9e}".into()),
    )]))
    .unwrap();
    let mut buf = Buffer::empty(area);
    render_with(&model, &keymap, &ascii, area, &mut buf);
    let mut border = String::new();
    let mut x = frame.x;
    while x < frame.right() {
        let cell = &buf[(x, frame.bottom() - 1)];
        border.push_str(cell.symbol());
        x += cell.cell_width().max(1);
    }
    assert!(border.contains("[Ctrl+\u{ff9e}] Close"), "{border}");
}

#[test]
fn compact_commands_show_complete_missing_keys_with_a_match_or_empty_state() {
    use crate::config::schema::KeySpec;
    use crate::query::result::TransactionState;

    let mut model = connected_model(Environment::Local);
    model.size = (40, 8);
    model.mouse_enabled = false;
    model.transaction = TransactionState::Unknown;
    open_palette(&mut model);
    let keymap = Keymap::from_config(&std::collections::BTreeMap::from([(
        "dismiss".into(),
        KeySpec::One("ctrl+alt+shift+backspace".into()),
    )]))
    .unwrap();
    let presentation = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let close = "[Ctrl+Alt+Shift+Backspace] Close";

    model.palette.as_mut().unwrap().query = "prepare psql command".into();
    let matched = render_to_string(&model, &keymap, &presentation, 40, 8);
    let lines: Vec<_> = matched.lines().collect();
    let choose_row = lines
        .iter()
        .position(|line| line.contains("[Enter] Choose"))
        .unwrap();
    let match_row = lines
        .iter()
        .position(|line| line.contains("Prepare psql command"))
        .unwrap();
    let close_row = lines.iter().position(|line| line.contains(close)).unwrap();
    assert!(choose_row < match_row && match_row < close_row, "{matched}");
    assert!(matched.contains("prepare psql command"), "{matched}");
    assert!(
        lines.last().unwrap().contains("Transaction state unknown"),
        "{matched}"
    );
    assert_eq!(matched.matches(close).count(), 1, "{matched}");
    assert!(!matched.contains("Esc closes"), "{matched}");

    model.palette.as_mut().unwrap().query = "unmatched-word-876543".into();
    let empty = render_to_string(&model, &keymap, &presentation, 40, 8);
    assert!(empty.contains("No commands match."), "{empty}");
    assert!(
        empty.contains(close) && !empty.contains("Choose"),
        "{empty}"
    );
}

/// The same frame with the overlay drawn but nothing receded.
fn unreceded(model: &Model) -> Buffer {
    let area = Rect::new(0, 0, RECEDE_WIDTH, RECEDE_HEIGHT);
    let mut buf = Buffer::empty(area);
    let keymap = Keymap::new();
    let palette_keys = super::render_workbench(model, &keymap, &model.presentation, area, &mut buf);
    super::render_overlays(
        model,
        &keymap,
        &model.presentation,
        area,
        palette_keys,
        &mut buf,
    );
    buf
}

fn receded(model: &Model) -> Buffer {
    rendered_buffer(model, &model.presentation, RECEDE_WIDTH, RECEDE_HEIGHT)
}

fn in_rect(rect: Rect, column: u16, row: u16) -> bool {
    column >= rect.left() && column < rect.right() && row >= rect.top() && row < rect.bottom()
}

#[test]
fn blocking_overlays_recede_pane_bodies_to_border_ink_in_every_theme() {
    use crate::ui::theme::{ColorDepth, Token};
    use ratatui::style::Modifier;
    let area = Rect::new(0, 0, RECEDE_WIDTH, RECEDE_HEIGHT);
    for choice in BUILT_IN_THEMES {
        for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
            let mut model = recede_model(presentation_at_depth(
                choice,
                true,
                GlyphTier::Unicode,
                depth,
            ));
            open_palette(&mut model);
            let theme = &model.presentation.theme;
            let recession = theme.recession().expect("surfaces are painted");
            assert_eq!(Some(recession.ink), theme.color(Token::Border));
            let palette = crate::ui::widgets::palette::palette_box(
                model.palette.as_ref().unwrap(),
                &model.presentation,
                area,
            );
            let geometry = pane_geometry(&model, area);
            let before = unreceded(&model);
            let after = receded(&model);
            let mut receded_selection = 0;
            for row in 0..RECEDE_HEIGHT {
                for column in 0..RECEDE_WIDTH {
                    let (old, new) = (&before[(column, row)], &after[(column, row)]);
                    let at = format!("{choice:?} {depth:?} ({column}, {row})");
                    assert_eq!(old.symbol(), new.symbol(), "{at}: symbols never change");
                    let rail = in_rect(geometry.header, column, row)
                        || in_rect(geometry.footer, column, row);
                    if rail || in_rect(palette, column, row) {
                        assert_eq!(old, new, "{at}: rails and the overlay never recede");
                        continue;
                    }
                    assert_eq!(new.fg, recession.ink, "{at}: receded ink");
                    if old.bg == recession.selection {
                        assert_eq!(new.bg, recession.selection_rest, "{at}");
                        receded_selection += 1;
                    } else {
                        assert_eq!(new.bg, old.bg, "{at}: no new surface tier");
                    }
                    assert_eq!(new.modifier, old.modifier - Modifier::DIM, "{at}");
                }
            }
            assert!(
                receded_selection > 0,
                "{choice:?} {depth:?}: the selected row is behind the overlay"
            );
        }
    }
}

#[test]
fn recession_keeps_the_header_badges_in_every_layout_mode() {
    use crate::ui::theme::{ColorDepth, Token};
    for (width, height, zoomed) in [(120, 36, false), (120, 36, true), (64, 20, false)] {
        let mut model = recede_model(presentation_at_depth(
            ThemeChoice::Dark,
            true,
            GlyphTier::Unicode,
            ColorDepth::TrueColor,
        ));
        model.connection = ConnectionState::Connected(Box::new(SessionInfo {
            read_only: true,
            ..*session(Environment::Production, TlsState::Disabled)
        }));
        model.size = (width, height);
        model.splits.zoomed = zoomed;
        model.help_open = true;
        let area = Rect::new(0, 0, width, height);
        let mut plain = Buffer::empty(area);
        let palette_keys = super::render_workbench(
            &model,
            &Keymap::new(),
            &model.presentation,
            area,
            &mut plain,
        );
        super::render_overlays(
            &model,
            &Keymap::new(),
            &model.presentation,
            area,
            palette_keys,
            &mut plain,
        );
        let frame = rendered_buffer(&model, &model.presentation, width, height);
        assert_ne!(frame, plain, "{width}x{height}: the body receded");
        let geometry = pane_geometry(&model, area);
        let label = format!("{width}x{height} zoomed={zoomed}");
        for rail in [geometry.header, geometry.footer] {
            assert_eq!(rail.height, 1, "{label}");
            for column in rail.left()..rail.right() {
                assert_eq!(
                    frame[(column, rail.y)],
                    plain[(column, rail.y)],
                    "{label}: rail cell ({column}, {})",
                    rail.y
                );
            }
        }
        let header: String = (0..width)
            .map(|column| frame[(column, 0)].symbol())
            .collect();
        for badge in ["[PROD]", "[READ ONLY]"] {
            assert!(header.contains(badge), "{label}: {badge} in {header}");
        }
        let x = header[..header.find("[PROD]").unwrap()].chars().count() as u16;
        let capsule = model
            .presentation
            .theme
            .capsule(Token::EnvironmentProduction);
        assert_eq!(Some(frame[(x, 0)].fg), capsule.fg, "{label}");
        assert_eq!(Some(frame[(x, 0)].bg), capsule.bg, "{label}");
    }
}

#[test]
fn nothing_recedes_without_painted_surfaces_or_a_blocking_overlay() {
    use crate::ui::theme::ColorDepth;
    for (depth, color, tier) in [
        (ColorDepth::Basic16, true, GlyphTier::Unicode),
        (ColorDepth::None, true, GlyphTier::Unicode),
        (ColorDepth::TrueColor, false, GlyphTier::Unicode),
        (ColorDepth::Basic16, true, GlyphTier::Ascii),
        (ColorDepth::TrueColor, true, GlyphTier::Ascii),
        (ColorDepth::Indexed256, true, GlyphTier::Ascii),
    ] {
        let mut model = recede_model(presentation_at_depth(ThemeChoice::Dark, color, tier, depth));
        if tier != GlyphTier::Ascii {
            assert!(model.presentation.theme.recession().is_none());
        }
        open_palette(&mut model);
        assert_eq!(
            receded(&model),
            unreceded(&model),
            "{depth:?} {color} {tier:?}"
        );
    }

    // No overlay at all: the workbench is drawn at full strength.
    let model = recede_model(rich());
    assert!(!super::workbench_recedes(&model));
    assert_eq!(receded(&model), unreceded(&model));
}

#[test]
fn the_completion_popup_never_recedes_the_editor_it_annotates() {
    let mut model = recede_model(rich());
    model.focus = Focus::Editor;
    model.completion.catalog = crate::app::completion::CatalogStatus::Ready {
        catalog: crate::query::completion::CompletionCatalog {
            objects: vec![crate::query::completion::CatalogObject {
                kind: crate::query::completion::CatalogObjectKind::Table,
                schema: "public".into(),
                name: "orders".into(),
                readable: true,
                detail: None,
            }],
            relations: Vec::new(),
            ..Default::default()
        },
        loaded_at: "2026-11-23 10:00:00 +02:00".into(),
    };
    model.editor.set_text("SELECT * FROM ord");
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Complete),
    );
    assert!(model.completion.menu.is_some());
    assert!(crate::ui::widgets::overlay_blocks_panes(&model));
    assert!(!super::workbench_recedes(&model));
    assert_eq!(receded(&model), unreceded(&model));
}

#[test]
fn every_blocking_overlay_recedes_including_safety_prompts() {
    let mut cases: Vec<(&str, Model)> = Vec::new();
    let base = recede_model(rich());
    let mut help = base.clone();
    help.help_open = true;
    cases.push(("help", help));
    let mut bench = base.clone();
    bench.query_bench = Some(crate::app::model::QueryBenchState::default());
    cases.push(("bench", bench));
    let mut confirm = base.clone();
    confirm.pending_run = Some(crate::app::model::PendingRun {
        sql: "DELETE FROM orders".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: "orders".into(),
        source: None,
    });
    cases.push(("typed confirmation", confirm));

    // Connection details paints its own full-screen backdrop over the whole
    // frame, so there is nothing left behind it to recede.
    let mut details = base;
    details.connection_details = true;
    assert!(super::workbench_recedes(&details));
    assert_eq!(receded(&details), unreceded(&details));

    for (name, model) in cases {
        assert!(super::workbench_recedes(&model), "{name}");
        let after = receded(&model);
        let before = unreceded(&model);
        let ink = model.presentation.theme.recession().unwrap().ink;
        let changed = after
            .content
            .iter()
            .zip(before.content.iter())
            .filter(|(new, old)| new != old)
            .collect::<Vec<_>>();
        assert!(!changed.is_empty(), "{name}: something receded");
        assert!(
            changed
                .iter()
                .all(|(new, old)| new.fg == ink && new.symbol() == old.symbol()),
            "{name}: only ink changes"
        );
    }
}

#[test]
fn curtain_and_recession_compose_cell_for_cell() {
    use crate::ui::theme::ColorDepth;
    for depth in [ColorDepth::TrueColor, ColorDepth::Indexed256] {
        let mut model = curtain_model(depth);
        switch_theme(&mut model);
        model.help_open = true;
        let outgoing = model.motion().theme_curtain().unwrap().0.clone();
        let old = still_frame(&model, &outgoing);
        let new = still_frame(&model, &model.presentation.theme);
        let old_ink = outgoing.recession().unwrap().ink;
        let new_ink = model.presentation.theme.recession().unwrap().ink;
        assert_ne!(old_ink, new_ink, "the two inks really differ");
        for elapsed in curtain_steps() {
            let moment = at(&model, elapsed);
            let frame = live_frame(&moment);
            let progress = moment.motion().theme_curtain().map_or(1.0, |(_, p)| p);
            let front = (0..CURTAIN_WIDTH)
                .filter(|column| {
                    crate::ui::motion::curtain_shows_incoming(*column, CURTAIN_WIDTH, progress)
                })
                .count() as u16;
            let incoming_focus = model
                .presentation
                .theme
                .color(Token::Focus)
                .expect("focus color");
            for row in 1..CURTAIN_HEIGHT - 1 {
                for column in 0..CURTAIN_WIDTH {
                    let incoming =
                        crate::ui::motion::curtain_shows_incoming(column, CURTAIN_WIDTH, progress);
                    let expected = if incoming { &new } else { &old };
                    let is_seam = depth == ColorDepth::TrueColor
                        && front > 0
                        && front < CURTAIN_WIDTH
                        && column == front - 1
                        && !frame[(column, row)].symbol().trim().is_empty();
                    if is_seam {
                        let cell = &frame[(column, row)];
                        let exp = &expected[(column, row)];
                        assert_eq!(cell.fg, incoming_focus);
                        assert_eq!(cell.bg, exp.bg);
                        assert_eq!(cell.modifier, exp.modifier);
                    } else {
                        assert!(
                            same_paint(&frame[(column, row)], &expected[(column, row)]),
                            "{depth:?} at {elapsed:?}: ({column}, {row})"
                        );
                    }
                }
            }
            // Behind the overlay, the left edge of the body is receded in
            // whichever theme the curtain has reached there.
            let edge = &frame[(0, 1)];
            assert!(
                edge.fg == old_ink
                    || edge.fg == new_ink
                    || (depth == ColorDepth::TrueColor && front == 1 && edge.fg == incoming_focus),
                "{depth:?} {elapsed:?}"
            );
            for column in 0..CURTAIN_WIDTH {
                assert!(
                    same_paint(&frame[(column, 0)], &new[(column, 0)]),
                    "{depth:?}: the header is wholly in the new theme"
                );
            }
        }
    }
}

#[test]
fn no_overlay_cell_is_ever_receded() {
    let area = Rect::new(0, 0, RECEDE_WIDTH, RECEDE_HEIGHT);
    for (name, mut model) in density_overlay_models() {
        model.presentation = rich();
        model.size = (RECEDE_WIDTH, RECEDE_HEIGHT);
        let mut workbench = Buffer::empty(area);
        super::render_workbench(
            &model,
            &Keymap::new(),
            &model.presentation,
            area,
            &mut workbench,
        );
        let plain = unreceded(&model);
        let frame = receded(&model);
        if name == "completion" {
            assert_eq!(frame, plain, "completion recedes nothing");
            continue;
        }
        assert!(super::workbench_recedes(&model), "{name}");
        let mut overlay_cells = 0;
        for (index, ((under, drawn), shown)) in workbench
            .content
            .iter()
            .zip(plain.content.iter())
            .zip(frame.content.iter())
            .enumerate()
        {
            if under != drawn {
                overlay_cells += 1;
                assert_eq!(shown, drawn, "{name}: overlay cell {index} changed");
            }
        }
        assert!(overlay_cells > 0, "{name}: the overlay drew something");
    }
}

#[test]
fn curtain_paints_luminous_focus_seam_only_at_truecolour() {
    use crate::ui::theme::ColorDepth;

    for depth in [
        ColorDepth::TrueColor,
        ColorDepth::Indexed256,
        ColorDepth::Basic16,
        ColorDepth::None,
    ] {
        let mut model = curtain_model(depth);
        let (width, height) = model.size;
        switch_theme(&mut model);
        if depth == ColorDepth::Basic16 || depth == ColorDepth::None {
            model
                .motion
                .begin_theme_curtain(Theme::new(ThemeChoice::Dark, true).with_depth(depth));
        }
        let mid = at(&model, Duration::from_millis(120));
        let progress = mid.motion().theme_curtain().map_or(1.0, |(_, p)| p);
        let front = (0..width)
            .filter(|column| crate::ui::motion::curtain_shows_incoming(*column, width, progress))
            .count() as u16;
        assert!(front > 0 && front < width, "mid-sweep front {front}");

        let frame = live_frame(&mid);
        let new = still_frame(&model, &model.presentation.theme);
        assert_eq!(
            buffer_to_string(&frame),
            buffer_to_string(&new),
            "{depth:?}: symbols stay 100% identical"
        );
        for column in 0..width {
            for row in [0, height - 1] {
                assert!(
                    same_paint(&frame[(column, row)], &new[(column, row)]),
                    "{depth:?}: header/footer rail untouched at ({column}, {row})"
                );
            }
        }

        let seam_x = front - 1;
        if depth == ColorDepth::TrueColor {
            let incoming_focus = model
                .presentation
                .theme
                .color(Token::Focus)
                .expect("focus color");
            let mut saw_non_space = false;
            for row in 1..height - 1 {
                let cell = &frame[(seam_x, row)];
                let exp = &new[(seam_x, row)];
                if cell.symbol().trim().is_empty() {
                    assert!(
                        same_paint(cell, exp),
                        "space cell ({seam_x}, {row}) stays untouched"
                    );
                } else {
                    saw_non_space = true;
                    assert_eq!(cell.fg, incoming_focus);
                    assert_eq!(cell.bg, exp.bg);
                }
            }
            assert!(saw_non_space, "seam column covers border/rule/text cells");
        } else {
            for row in 1..height - 1 {
                assert!(
                    same_paint(&frame[(seam_x, row)], &new[(seam_x, row)]),
                    "{depth:?}: no seam glow outside truecolour at ({seam_x}, {row})"
                );
            }
        }
    }
}

#[test]
fn floating_modals_paint_architectural_shadow_clamped_inside_body_and_never_on_rails() {
    use crate::config::Density;
    use crate::ui::theme::{ColorDepth, Token};
    use ratatui::style::Color;

    let area = Rect::new(0, 0, RECEDE_WIDTH, RECEDE_HEIGHT);
    let mut model = recede_model(presentation_at_depth(
        ThemeChoice::Atelier,
        true,
        GlyphTier::Unicode,
        ColorDepth::TrueColor,
    ));
    model.help_open = true;

    let help_box = crate::ui::help::build(&model, &model.presentation, area).outer;
    let body = super::curtain_body(&model, area);
    let surface_bg = model.presentation.theme.surface(Token::Surface).bg.unwrap();
    let frame = rendered_buffer(&model, &model.presentation, RECEDE_WIDTH, RECEDE_HEIGHT);

    // Right shadow column: x = box.right(), y = box.y+1..=box.bottom()
    let right_x = help_box.right();
    assert!(right_x < body.right());
    for y in (help_box.y + 1)..=help_box.bottom() {
        assert_eq!(
            frame[(right_x, y)].bg,
            surface_bg,
            "right shadow at ({right_x}, {y}) must use darkened Surface bg"
        );
    }

    // Bottom shadow row: y = box.bottom(), x = box.x+1..=box.right()
    let bottom_y = help_box.bottom();
    assert!(bottom_y < body.bottom());
    for x in (help_box.x + 1)..=help_box.right() {
        assert_eq!(
            frame[(x, bottom_y)].bg,
            surface_bg,
            "bottom shadow at ({x}, {bottom_y}) must use darkened Surface bg"
        );
    }

    // Top-right corner at box.y is NOT shadowed (offset by +1).
    assert_ne!(frame[(right_x, help_box.y)].bg, surface_bg);
    // Bottom-left corner at box.x is NOT shadowed (offset by +1).
    assert_ne!(frame[(help_box.x, bottom_y)].bg, surface_bg);

    // Even when a bottom-anchored overlay touches the footer edge in Compact mode,
    // header and footer rails are NEVER touched by the shadow.
    let mut chords_model = recede_model(
        presentation_at_depth(
            ThemeChoice::Dark,
            true,
            GlyphTier::Unicode,
            ColorDepth::TrueColor,
        )
        .with_density(Density::Compact),
    );
    chords_model.size = (100, 34);
    chords_model.prefix_pending = true;
    let compact_area = Rect::new(0, 0, 100, 34);
    let geometry = pane_geometry(&chords_model, compact_area);
    let compact_frame = rendered_buffer(&chords_model, &chords_model.presentation, 100, 34);
    let mut workbench_only = Buffer::empty(compact_area);
    super::render_workbench(
        &chords_model,
        &Keymap::new(),
        &chords_model.presentation,
        compact_area,
        &mut workbench_only,
    );
    for x in 0..100 {
        assert_eq!(
            compact_frame[(x, geometry.header.y)],
            workbench_only[(x, geometry.header.y)],
            "header rail cell ({x}, {}) must never receive shadow",
            geometry.header.y
        );
        assert_eq!(
            compact_frame[(x, geometry.footer.y)],
            workbench_only[(x, geometry.footer.y)],
            "footer rail cell ({x}, {}) must never receive shadow",
            geometry.footer.y
        );
    }

    // ASCII, Basic16, None, and colour-off omit the shadow cleanly.
    for (depth, color, tier) in [
        (ColorDepth::TrueColor, true, GlyphTier::Ascii),
        (ColorDepth::Basic16, true, GlyphTier::Unicode),
        (ColorDepth::None, true, GlyphTier::Unicode),
        (ColorDepth::TrueColor, false, GlyphTier::Unicode),
    ] {
        let mut plain = model.clone();
        plain.presentation = presentation_at_depth(ThemeChoice::Atelier, color, tier, depth);
        let plain_buf = rendered_buffer(&plain, &plain.presentation, RECEDE_WIDTH, RECEDE_HEIGHT);
        if depth == ColorDepth::Basic16 || depth == ColorDepth::None || !color {
            assert!(plain_buf.content.iter().all(|c| c.bg == Color::Reset));
        } else {
            let pane_bg = plain
                .presentation
                .theme
                .surface(Token::SurfacePane)
                .bg
                .unwrap();
            assert_eq!(plain_buf[(right_x, help_box.y + 1)].bg, pane_bg);
        }
    }
}

#[test]
fn header_shows_elevated_isolation_badge_and_connection_details_surface_backend_and_isolation() {
    use crate::query::result::TransactionState;
    use crate::query::tx::IsolationLevel;

    let mut model = connected_model(Environment::Local);
    if let ConnectionState::Connected(info) = &mut model.connection {
        info.backend_pid = "4242".to_owned();
        info.server_version = "PostgreSQL 18.7".to_owned();
    }
    model.session_isolation = Some(IsolationLevel::RepeatableRead);
    model.transaction = TransactionState::Open;
    model.savepoints = vec!["sp1".to_owned()];

    // Default ReadCommitted stays quiet in header; elevated Serializable surfaces [iso: SER].
    model.active_tx_isolation = Some(IsolationLevel::ReadCommitted);
    let quiet_header = render_to_string(&model, &Keymap::new(), &rich(), 140, 34);
    assert!(!quiet_header.contains("[iso:"), "{quiet_header}");

    model.active_tx_isolation = Some(IsolationLevel::Serializable);
    let elevated_header = render_to_string(&model, &Keymap::new(), &rich(), 140, 34);
    assert!(elevated_header.contains("[iso: SER]"), "{elevated_header}");
    assert!(elevated_header.contains("[sp: 1]"), "{elevated_header}");

    model.session_timezone = Some("America/New_York".to_owned());
    model.session_application_name = Some("ignatius-ops".to_owned());
    model.session_role = Some("readonly_analyst".to_owned());
    model.session_work_mem = Some("64MB".to_owned());
    model.session_maintenance_work_mem = Some("256MB".to_owned());
    model.session_effective_cache_size = Some("4GB".to_owned());
    model.session_jit = Some("off".to_owned());
    model.session_enable_seqscan = Some("off".to_owned());
    model.session_enable_indexscan = Some("off".to_owned());
    model.session_enable_indexonlyscan = Some("off".to_owned());
    model.session_enable_bitmapscan = Some("off".to_owned());
    model.session_enable_sort = Some("off".to_owned());
    model.session_enable_hashagg = Some("off".to_owned());
    model.session_enable_hashjoin = Some("off".to_owned());
    model.session_enable_nestloop = Some("off".to_owned());
    model.session_enable_mergejoin = Some("off".to_owned());
    model.session_parallel_workers = Some("0".to_owned());
    model.session_random_page_cost = Some("1.1".to_owned());
    model.session_seq_page_cost = Some("0.5".to_owned());
    model.session_enable_material = Some("off".to_owned());
    model.session_enable_memoize = Some("off".to_owned());
    model.session_enable_incremental_sort = Some("off".to_owned());
    model.session_join_collapse_limit = Some("1".to_owned());
    model.session_enable_gathermerge = Some("off".to_owned());
    model.session_enable_parallel_hash = Some("off".to_owned());
    model.session_enable_partition_pruning = Some("off".to_owned());
    model.session_from_collapse_limit = Some("2".to_owned());
    model.session_enable_parallel_append = Some("off".to_owned());
    model.session_enable_partitionwise_join = Some("on".to_owned());
    model.session_enable_partitionwise_aggregate = Some("on".to_owned());
    model.session_geqo_threshold = Some("6".to_owned());
    model.session_enable_tidscan = Some("off".to_owned());
    model.session_enable_async_append = Some("off".to_owned());
    model.session_geqo = Some("off".to_owned());
    model.session_default_statistics_target = Some("250".to_owned());
    model.session_plan_cache_mode = Some("force_custom_plan".to_owned());
    model.session_constraint_exclusion = Some("on".to_owned());
    model.session_parallel_leader_participation = Some("off".to_owned());
    model.session_hash_mem_multiplier = Some("4.5".to_owned());
    model.session_cpu_tuple_cost = Some("0.05".to_owned());
    model.session_parallel_setup_cost = Some("250".to_owned());
    model.session_parallel_tuple_cost = Some("0.25".to_owned());
    model.session_jit_above_cost = Some("-1".to_owned());
    model.session_cpu_index_tuple_cost = Some("0.02".to_owned());
    model.session_cpu_operator_cost = Some("0.01".to_owned());
    model.session_jit_inline_above_cost = Some("250000".to_owned());
    model.session_jit_optimize_above_cost = Some("750000".to_owned());
    model.session_min_parallel_table_scan_size = Some("1MB".to_owned());
    model.session_min_parallel_index_scan_size = Some("64kB".to_owned());
    model.session_cursor_tuple_fraction = Some("0.5".to_owned());
    model.session_geqo_effort = Some("8".to_owned());
    model.session_jit_expressions = Some("off".to_owned());
    model.session_jit_tuple_deforming = Some("off".to_owned());
    model.session_geqo_selection_bias = Some("1.75".to_owned());
    model.session_geqo_seed = Some("0.25".to_owned());
    model.session_synchronous_commit = Some("local".to_owned());
    model.session_bytea_output = Some("escape".to_owned());
    model.session_intervalstyle = Some("iso_8601".to_owned());
    model.session_extra_float_digits = Some("-2".to_owned());
    model.session_client_min_messages = Some("warning".to_owned());
    model.session_quote_all_identifiers = Some("on".to_owned());
    model.session_check_function_bodies = Some("off".to_owned());
    model.session_row_security = Some("off".to_owned());
    model.session_datestyle = Some("ISO, DMY".to_owned());
    model.session_parallel_maintenance_workers = Some("713".to_owned());
    model.session_effective_io_concurrency = Some("977".to_owned());
    model.session_vacuum_cost_delay = Some("37ms".to_owned());
    model.connection_details = true;
    let details = render_to_string(&model, &Keymap::new(), &rich(), 140, 100);
    for expected in [
        "Backend",
        "PID 4242 (PostgreSQL 18.7)",
        "Time zone",
        "America/New_York",
        "App name",
        "ignatius-ops",
        "Effective role",
        "readonly_analyst",
        "work_mem",
        "64MB",
        "Maint work_mem",
        "256MB",
        "Effective cache",
        "4GB",
        "JIT",
        "Seq scan",
        "Index scan",
        "Index-only scan",
        "Bitmap scan",
        "Sort",
        "Hash agg",
        "Hash join",
        "Nested loop",
        "Merge join",
        "Parallel workers",
        "Random page cost",
        "1.1",
        "Seq page cost",
        "0.5",
        "Materialize",
        "Memoize",
        "Incremental sort",
        "Gather merge",
        "Parallel hash",
        "Partition pruning",
        "Parallel append",
        "TID scan",
        "Async append",
        "GEQO",
        "Partitionwise join",
        "Partitionwise agg",
        "Join collapse",
        "1",
        "From collapse",
        "2",
        "GEQO threshold",
        "6",
        "Stats target",
        "250",
        "Plan cache mode",
        "force_custom_plan",
        "Constraint excl",
        "Parallel leader",
        "Hash mem mult",
        "4.5",
        "CPU tuple cost",
        "0.05",
        "Par setup cost",
        "Par tuple cost",
        "0.25",
        "JIT above cost",
        "-1",
        "CPU idx cost",
        "0.02",
        "CPU op cost",
        "0.01",
        "JIT inline cost",
        "250000",
        "JIT opt cost",
        "750000",
        "Min par table",
        "1MB",
        "Min par index",
        "64kB",
        "Cursor fraction",
        "0.5",
        "GEQO effort",
        "8",
        "JIT exprs",
        "JIT deform",
        "GEQO bias",
        "1.75",
        "GEQO seed",
        "0.25",
        "Sync commit",
        "local",
        "Bytea output",
        "escape",
        "Interval style",
        "iso_8601",
        "Float digits",
        "-2",
        "Client msgs",
        "warning",
        "Quote idents",
        "Check fn bodies",
        "Row security",
        "Date style",
        "ISO, DMY",
        "Par maint workers",
        "713",
        "IO concurrency",
        "977",
        "Vacuum delay",
        "37ms",
        "off",
        "on",
        "0",
        "Transaction",
        "In transaction (1 savepoint)",
        "Isolation",
        "Serializable (active transaction)",
        "Esc closes",
    ] {
        assert!(
            details.contains(expected),
            "{expected:?} missing:\n{details}"
        );
    }
}

#[test]
fn the_production_review_says_when_only_the_string_setting_makes_it_destructive() {
    let mut model = connected_model(Environment::Production);
    model.pending_run = Some(crate::app::model::PendingRun {
        sql: r"SELECT '\''; DELETE FROM t; --'".into(),
        impact: crate::query::Impact::Destructive,
        typed: String::new(),
        required: "orders".into(),
        source: None,
    });
    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
    let shown = render_to_string(&model, &Keymap::new(), &p, 120, 30);
    assert!(shown.contains("This statement destroys data."), "{shown}");
    assert!(shown.contains("standard_conforming_strings"), "{shown}");
}

/// A model for every state in which a command after `Ctrl+K` can lack what it needs.
fn states_that_refuse_chords() -> Vec<(&'static str, Model)> {
    use crate::app::model::QueryPhase;

    let ready = || connected_model(Environment::Local);
    let empty = || {
        let mut model = ready();
        model.editor.set_text("");
        model
    };
    let mut disconnected = Model::new(100);
    disconnected.editor.set_text("SELECT 1;");
    let mut history_off = ready();
    history_off.history_disabled = true;
    let mut failed_transaction = ready();
    failed_transaction.transaction = crate::query::result::TransactionState::Failed;
    let mut explain = ready();
    explain.editor.set_text("EXPLAIN SELECT 1;");
    let mut rows_elsewhere = ready();
    with_rows(
        &mut rows_elsewhere,
        &["value"],
        &[&[Cell::Text("7".into())]],
    );

    let mut buffers = ready();
    buffers.buffers.new_buffer(None, None);
    let mut buffers_behind_results = buffers.clone();
    buffers_behind_results.focus = Focus::Results;
    let mut states = vec![
        ("disconnected", disconnected),
        ("two buffers", buffers),
        ("two buffers", buffers_behind_results),
        ("history off", history_off),
        ("failed transaction", failed_transaction),
        ("an EXPLAIN in the editor", explain),
        ("rows, but focus elsewhere", rows_elsewhere),
    ];
    for focus in [Focus::Editor, Focus::Objects, Focus::Results] {
        let mut blank = empty();
        blank.focus = focus;
        states.push(("nothing to work on", blank));
        let mut running = ready();
        running.focus = focus;
        running.phase = QueryPhase::Running {
            job: JobId(1),
            statements: 1,
        };
        states.push(("a query runs", running));
    }
    states
}

/// `Ctrl+K d` with nothing selected used to do nothing and say nothing, and so did
/// more than 40 of the 59 keys in one state or another. This presses every one.
#[test]
fn no_chord_leaves_the_screen_as_it_was() {
    use crate::app::update::update;
    use crate::app::{Action, Message};

    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Unicode);
    let mut silent = Vec::new();
    for (width, height, zoomed) in [
        (80, 24, false),
        (80, 24, true),
        (60, 20, false),
        (120, 40, false),
    ] {
        for (name, mut state) in states_that_refuse_chords() {
            state.size = (width, height);
            state.splits.zoomed = zoomed;
            state.sidebar_visible = true;
            let screen = |model: &Model| render_to_string(model, &Keymap::new(), &p, width, height);
            let before = screen(&state);
            for (key, action, _) in crate::ui::keymap::CHORDS {
                let mut model = state.clone();
                update(&mut model, Message::Action(Action::BeginPrefix));
                let effects = update(&mut model, Message::Action(Action::Insert(*key)));
                if effects.is_empty() && screen(&model) == before {
                    silent.push(format!(
                        "Ctrl+K {key} ({action:?}), {name}, focus {:?}, {width}x{height}, zoomed {zoomed}",
                        state.focus
                    ));
                }
            }
        }
    }
    assert!(silent.is_empty(), "say nothing:\n{}", silent.join("\n"));
}

#[test]
fn a_refused_chord_names_what_it_needs_at_80x24() {
    use crate::app::message::Direction;
    use crate::app::update::update;
    use crate::app::{Action, Message};

    for (key, reason) in [
        ('d', "Select an object in the tree first."),
        ('y', "Select an object in the tree first."),
        ('n', "Add a named profile to config.toml first."),
        (':', "No psql \\watch loop is running."),
    ] {
        let mut model = connected_model(Environment::Local);
        model.size = (80, 24);
        update(&mut model, Message::Action(Action::BeginPrefix));
        assert!(update(&mut model, Message::Action(Action::Insert(key))).is_empty());
        let p = presentation(ThemeChoice::Dark, false, GlyphTier::Ascii);
        let text = render_to_string(&model, &Keymap::new(), &p, 80, 24);
        assert!(text.contains(reason), "Ctrl+K {key}\n{text}");

        // The next key takes the words away again.
        update(&mut model, Message::Action(Action::Move(Direction::Right)));
        assert_eq!(model.buffer_notice, None, "Ctrl+K {key}");
    }
}

#[test]
fn the_chord_guide_counts_its_rows_and_scrolls_to_every_key() {
    use crate::app::message::Direction;
    use crate::app::update::update;
    use crate::app::{Action, Message};

    for (width, height, tier) in [
        (80, 24, GlyphTier::Unicode),
        (80, 24, GlyphTier::Ascii),
        (100, 24, GlyphTier::Unicode),
        (42, 12, GlyphTier::Unicode),
        (40, 8, GlyphTier::Ascii),
    ] {
        let p = presentation(ThemeChoice::Dark, false, tier);
        let mut model = connected_model(Environment::Local);
        model.presentation = p.clone();
        model.size = (width, height);
        let screen = |model: &Model| render_to_string(model, &Keymap::new(), &p, width, height);

        update(&mut model, Message::Action(Action::BeginPrefix));
        let top = screen(&model);
        assert!(top.contains("Rows 1-"), "{width}x{height}\n{top}");
        if width >= 80 {
            assert!(top.contains("Up/Down for more keys"), "{top}");
        }

        let mut seen = top.clone();
        let mut previous = String::new();
        while screen(&model) != previous {
            previous = screen(&model);
            assert!(update(&mut model, Message::Action(Action::Move(Direction::Down))).is_empty());
            assert!(model.prefix_pending, "scrolling keeps the guide open");
            seen.push_str(&screen(&model));
        }
        for (_, _, description) in crate::ui::keymap::CHORDS {
            // A narrow guide shortens a description at its end.
            let start: String = description.chars().take(14).collect();
            assert!(seen.contains(&start), "{width}x{height}: {description}");
        }

        update(&mut model, Message::Action(Action::MoveLineStart));
        assert_eq!(screen(&model), top, "Home returns to the first row");
        update(
            &mut model,
            Message::Action(Action::MovePage(Direction::Down)),
        );
        assert_ne!(screen(&model), top);

        // A key works from anywhere in the guide, and the next guide starts at its top.
        update(&mut model, Message::Action(Action::Insert('=')));
        assert_eq!(model.buffers.count(), 2);
        update(&mut model, Message::Action(Action::BeginPrefix));
        assert!(screen(&model).contains("Rows 1-"));
        update(&mut model, Message::Action(Action::Dismiss));
        assert!(!model.prefix_pending);
    }
}

#[test]
fn a_chord_guide_that_fits_counts_nothing() {
    use crate::app::update::update;
    use crate::app::{Action, Message};

    let mut model = connected_model(Environment::Local);
    model.size = (120, 70);
    update(&mut model, Message::Action(Action::BeginPrefix));
    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Unicode);
    let text = render_to_string(&model, &Keymap::new(), &p, 120, 70);
    assert!(text.contains("Rename the active buffer"), "{text}");
    assert!(!text.contains("Rows 1-"), "{text}");
}

/// The keys that run SQL refuse in the same states.
#[test]
fn a_key_that_does_not_run_sql_says_why() {
    use crate::app::update::update;
    use crate::app::{Action, Message};

    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Unicode);
    for (name, mut state) in states_that_refuse_chords() {
        state.size = (80, 24);
        let screen = |model: &Model| render_to_string(model, &Keymap::new(), &p, 80, 24);
        let before = screen(&state);
        for action in [
            Action::RunBuffer,
            Action::RunStatement,
            Action::RefreshResult,
        ] {
            let mut model = state.clone();
            let effects = update(&mut model, Message::Action(action.clone()));
            assert!(
                !effects.is_empty() || screen(&model) != before,
                "{action:?}, {name}, focus {:?}",
                state.focus
            );
        }
    }
}

#[test]
fn a_width_key_that_cannot_change_the_column_says_why() {
    use crate::app::update::update;
    use crate::app::{Action, Message};

    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Unicode);
    let screen = |model: &Model| render_to_string(model, &Keymap::new(), &p, 80, 24);
    let mut table = connected_model(Environment::Local);
    with_rows(&mut table, &["id"], &[&[Cell::Text("1".into())]]);
    table.size = (80, 24);
    table.focus = Focus::Results;
    let column = crate::app::grid::MAX_COLUMN_WIDTH;
    for (action, reason) in [
        (Action::NarrowColumn, "This column is as narrow as it gets."),
        (Action::WidenColumn, "This column is as wide as it gets."),
    ] {
        let mut model = table.clone();
        for _ in 0..column {
            update(&mut model, Message::Action(action.clone()));
        }
        assert!(screen(&model).contains(reason), "{}", screen(&model));

        let mut expanded = table.clone();
        expanded.expanded_row = true;
        update(&mut expanded, Message::Action(action));
        assert!(screen(&expanded).contains("Show the rows as a table first."));
        assert_eq!(expanded.result_grid, table.result_grid);
    }
}

#[test]
fn a_size_key_and_a_copy_answer_in_the_smallest_results_pane() {
    use crate::app::update::update;
    use crate::app::{Action, Message};

    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Unicode);
    let screen = |model: &Model| render_to_string(model, &Keymap::new(), &p, 80, 24);
    let mut model = connected_model(Environment::Local);
    with_rows(&mut model, &["id"], &[&[Cell::Text("1".into())]]);
    model.size = (80, 24);
    model.focus = Focus::Editor;
    for _ in 0..24 {
        let before = screen(&model);
        update(&mut model, Message::Action(Action::GrowPane));
        assert!(screen(&model) != before || screen(&model).contains("as large as it gets"));
        for action in [Action::CopyValue, Action::OpenResultControls] {
            let mut asked = model.clone();
            let before = screen(&asked);
            update(&mut asked, Message::Action(action.clone()));
            assert_ne!(screen(&asked), before, "{action:?}");
        }
    }
    assert!(screen(&model).contains("The editor is as large as it gets."));
    for _ in 0..24 {
        update(&mut model, Message::Action(Action::ShrinkPane));
    }
    assert!(screen(&model).contains("The editor is as small as it gets."));
}

/// An open screen keeps the keys that are not its own, and has to say so.
#[test]
fn a_chord_that_an_open_screen_keeps_says_to_close_it() {
    use crate::app::update::update;
    use crate::app::{Action, Message};

    let p = presentation(ThemeChoice::Dark, false, GlyphTier::Unicode);
    let screen = |model: &Model| render_to_string(model, &Keymap::new(), &p, 80, 24);
    let press = |model: &mut Model, key: char| {
        update(model, Message::Action(Action::BeginPrefix));
        update(model, Message::Action(Action::Insert(key)))
    };
    let mut silent = Vec::new();
    for owner in "mjtk(>%^&*)|+;!#@_/'\"?h".chars() {
        let mut open = connected_model(Environment::Local);
        open.size = (80, 24);
        if owner == '_' {
            // The data browser opens the selected table.
            open.tree.roots = vec![crate::app::tree::Node::new(
                crate::app::tree::NodeKind::Object(crate::postgres::ObjectSummary {
                    kind: crate::postgres::ObjectKind::Table,
                    schema: "public".into(),
                    name: "orders".into(),
                    readable: true,
                    detail: None,
                }),
            )];
        }
        press(&mut open, owner);
        let before = screen(&open);
        for (key, _, _) in crate::ui::keymap::CHORDS {
            let mut model = open.clone();
            if press(&mut model, *key).is_empty() && screen(&model) == before {
                silent.push(format!("Ctrl+K {owner}, then Ctrl+K {key}"));
            }
        }
    }
    assert!(silent.is_empty(), "say nothing:\n{}", silent.join("\n"));

    let mut activity = connected_model(Environment::Local);
    activity.size = (80, 24);
    press(&mut activity, 'j');
    press(&mut activity, 'd');
    assert!(screen(&activity).contains("Close the open screen first."));
    press(&mut activity, 'j');
    assert!(activity.server_activity.is_none());
    assert_eq!(activity.buffer_notice, None, "its own key still closes it");
}

#[test]
fn the_status_bar_and_the_palette_lead_with_the_format_key_that_works_everywhere() {
    use crate::app::{Message, update};

    let mut model = connected_model(Environment::Local);
    model.focus = Focus::Editor;
    model.editor.set_text("select 1;");
    let frame =
        |model: &Model| render_to_string(model, &Keymap::new(), &model.presentation, 120, 36);

    let text = frame(&model);
    let rail = text.lines().last().expect("a status bar");
    assert!(rail.contains("Ctrl+K q Format"), "{rail}");
    assert!(!text.contains("Ctrl+Shift+F"), "{text}");

    model.keymap_snapshot = Keymap::new().snapshot();
    for (search, label, keys) in [
        (
            "format the sql",
            "Format the SQL buffer",
            "Ctrl+K q / Ctrl+Shift+F",
        ),
        (
            "duplicate the cur",
            "Duplicate the current line",
            "Ctrl+Shift+D",
        ),
    ] {
        let mut model = model.clone();
        update(&mut model, Message::Action(Action::OpenPalette));
        for ch in search.chars() {
            update(&mut model, Message::Action(Action::Insert(ch)));
        }
        let text = frame(&model);
        assert!(text.contains(label), "{text}");
        assert!(text.contains(keys), "{text}");
        assert!(!text.contains("enhanced terminal"), "{text}");
    }
}

/// The words inside the bordered box with this title, joined across its rows.
pub(crate) fn boxed_words(frame: &str, title: &str) -> String {
    let rows: Vec<Vec<char>> = frame.lines().map(|row| row.chars().collect()).collect();
    let (top, row) = rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.iter().collect::<String>().contains(title))
        .expect("the box is on screen");
    let text: String = row.iter().collect();
    let at = text[..text.find(title).unwrap_or(0)].chars().count();
    let left = (0..at)
        .rev()
        .find(|&x| "\u{256d}\u{250c}\u{250f}+".contains(row[x]))
        .expect("a top left corner");
    let right = (at..row.len())
        .find(|&x| "\u{256e}\u{2510}\u{2513}+".contains(row[x]))
        .expect("a top right corner");
    rows[top + 1..]
        .iter()
        .take_while(|row| !"\u{2570}\u{2514}\u{2517}+".contains(row[left]))
        .map(|row| row[left + 1..right].iter().collect::<String>())
        .flat_map(|row| {
            row.split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn connecting_banner_hides_waiting_prose_only_when_banner_renders() {
    use crate::app::model::{ConnectingStep, ConnectionState};

    let mut model = Model::new(100);
    model.connection = ConnectionState::Connecting {
        step: ConnectingStep::ServerHandshake,
        target: "localhost:5432/postgres".into(),
    };
    model.reduced_motion = true;
    let pres = presentation(ThemeChoice::Dark, false, GlyphTier::Unicode);
    let keymap = Keymap::new();

    // Standard terminal: banner renders, waiting prose is suppressed, Results frame stays.
    let standard = render_to_string(&model, &keymap, &pres, 80, 24);
    assert!(standard.contains("Results"), "{standard}");
    assert!(
        standard.contains("Connecting to localhost:5432/postgres"),
        "{standard}"
    );
    assert!(
        !standard.contains("Waiting for the connection."),
        "{standard}"
    );
    assert!(
        !standard.contains("Results will appear here after a query finishes."),
        "{standard}"
    );

    // Narrow usable terminal (40 wide -> inner_banner.width == 38 < TOO_SMALL_WIDTH):
    // waiting prose remains visible on the Results pane because the banner will not render.
    let mut narrow_model = model.clone();
    narrow_model.focus = Focus::Results;
    let narrow = render_to_string(&narrow_model, &keymap, &pres, 40, 24);
    assert!(narrow.contains("Waiting for the connection."), "{narrow}");

    // Wide-but-short terminal (inner_banner.height < TOO_SMALL_HEIGHT): waiting prose remains visible.
    let short = render_to_string(&narrow_model, &keymap, &pres, 80, 10);
    assert!(short.contains("Waiting for the connection."), "{short}");
}

#[test]
fn overlay_renderers_return_exact_shadow_rects_without_buffer_clone() {
    use crate::app::model::{QueryPhase, QuitQuestion, SchemaSnapshotState, ServerActivityState};
    use crate::app::setup::{SetupSnapshot, SetupState};
    use crate::app::{Message, update::update};
    use crate::config::{Density, GlyphMode, ThemeSelection};
    use crate::query::result::JobId;
    use crate::ui::Glyphs;
    use crate::ui::theme::{ColorDepth, Theme, Token};
    use ratatui::style::Color;
    use std::path::PathBuf;

    let (width, height) = (120u16, 36u16);
    let area = Rect::new(0, 0, width, height);
    let keymap = Keymap::new();
    let rich_pres = presentation_at_depth(
        ThemeChoice::Atelier,
        true,
        GlyphTier::Unicode,
        ColorDepth::TrueColor,
    );
    let surface_bg = rich_pres.theme.surface(Token::Surface).bg.unwrap();

    let assert_exact_shadow = |label: &str, model: &Model, box_area: Rect| {
        let body = super::curtain_body(model, area);
        assert!(
            box_area.width < area.width || box_area.height < area.height,
            "{label}: expected floating modal box, got full area {box_area:?}"
        );
        let frame = rendered_buffer(model, &rich_pres, width, height);
        let right_x = box_area.right();
        if right_x > body.left() && right_x < body.right() {
            let y_start = box_area.y.saturating_add(1).max(body.top());
            let y_end = box_area.bottom().saturating_add(1).min(body.bottom());
            for y in y_start..y_end {
                assert_eq!(
                    frame[(right_x, y)].bg,
                    surface_bg,
                    "{label}: right shadow missing at ({right_x}, {y}) for box {box_area:?}"
                );
            }
            if box_area.y >= body.top() && box_area.y < body.bottom() {
                assert_ne!(
                    frame[(right_x, box_area.y)].bg,
                    surface_bg,
                    "{label}: top-right corner ({right_x}, {}) must not be shadowed",
                    box_area.y
                );
            }
        }
        let bottom_y = box_area.bottom();
        if bottom_y > body.top() && bottom_y < body.bottom() {
            let x_start = box_area.x.saturating_add(1).max(body.left());
            let x_end = box_area.right().saturating_add(1).min(body.right());
            for x in x_start..x_end {
                assert_eq!(
                    frame[(x, bottom_y)].bg,
                    surface_bg,
                    "{label}: bottom shadow missing at ({x}, {bottom_y}) for box {box_area:?}"
                );
            }
            if box_area.x >= body.left() && box_area.x < body.right() {
                assert_ne!(
                    frame[(box_area.x, bottom_y)].bg,
                    surface_bg,
                    "{label}: bottom-left corner ({}, {bottom_y}) must not be shadowed",
                    box_area.x
                );
            }
        }
    };

    let base_model = || {
        let mut model = recede_model(rich_pres.clone());
        model.size = (width, height);
        model
    };

    // 1. Command palette
    let mut palette_model = base_model();
    update(&mut palette_model, Message::Action(Action::OpenPalette));
    let mut scratch = Buffer::empty(area);
    let palette_box = crate::ui::widgets::render_palette(
        palette_model.palette.as_ref().unwrap(),
        &palette_model,
        &keymap,
        &rich_pres,
        area,
        crate::ui::widgets::footer::PaletteFooterKeys::default(),
        &mut scratch,
    )
    .expect("palette returns Some(Rect)");
    assert_exact_shadow("palette", &palette_model, palette_box);

    // 2. Connection details (fills backdrop with stripe, modal box uses SurfaceOverlay)
    let mut conn_model = base_model();
    conn_model.connection_details = true;
    let mut scratch = Buffer::empty(area);
    let conn_box = crate::ui::widgets::render_connection_details(
        &conn_model,
        &keymap,
        &rich_pres,
        area,
        &mut scratch,
    )
    .expect("connection_details returns Some(Rect)");
    assert_exact_shadow("connection_details", &conn_model, conn_box);

    // 3. Setup tuner
    let mut setup_model = base_model();
    setup_model.setup = Some(SetupState::new(
        false,
        PathBuf::from("/tmp/ignatius-test/config.toml"),
        true,
        false,
        None,
        SetupSnapshot {
            glyph_mode: GlyphMode::Auto,
            glyphs: Glyphs::new(GlyphTier::Unicode),
            theme_selection: ThemeSelection::Atelier,
            theme: Theme::new(ThemeChoice::Atelier, true),
            density: Density::Comfortable,
            mouse: true,
            reduced_motion: false,
        },
    ));
    let mut scratch = Buffer::empty(area);
    let setup_box = crate::ui::widgets::render_setup(
        setup_model.setup.as_ref().unwrap(),
        &setup_model.theme_catalog,
        &setup_model.keymap_snapshot,
        &rich_pres,
        area,
        &mut scratch,
    )
    .expect("setup returns Some(Rect)");
    assert_exact_shadow("setup", &setup_model, setup_box);

    // 4. Server activity
    let mut activity_model = base_model();
    activity_model.server_activity = Some(ServerActivityState::default());
    let mut scratch = Buffer::empty(area);
    let activity_box = crate::ui::widgets::render_server_activity(
        activity_model.server_activity.as_ref().unwrap(),
        &rich_pres,
        area,
        &mut scratch,
    )
    .expect("server_activity returns Some(Rect)");
    assert_exact_shadow("server_activity", &activity_model, activity_box);

    // 5. Schema snapshot (fitted modal via ModalFit)
    let mut snapshot_model = base_model();
    snapshot_model.schema_snapshot = Some(SchemaSnapshotState::default());
    let mut scratch = Buffer::empty(area);
    let snapshot_box = crate::ui::widgets::render_schema_snapshot(
        snapshot_model.schema_snapshot.as_ref().unwrap(),
        &rich_pres,
        area,
        &mut scratch,
    )
    .expect("schema_snapshot returns Some(Rect)");
    assert_exact_shadow("schema_snapshot", &snapshot_model, snapshot_box);

    // 6. Quit question
    let mut quit_model = base_model();
    quit_model.phase = QueryPhase::Running {
        job: JobId(1),
        statements: 1,
    };
    quit_model.quit_question = QuitQuestion::Asked;
    let stakes = quit_model.quit_stakes().expect("unfinished work");
    let mut scratch = Buffer::empty(area);
    let quit_box = crate::ui::widgets::overlays::render_quit_question(
        stakes,
        &keymap,
        &rich_pres,
        area,
        &mut scratch,
    )
    .expect("quit_question returns Some(Rect)");
    assert_exact_shadow("quit_question", &quit_model, quit_box);

    // 7. Stacked Help + Commands palette (palette_rails preserved verbatim)
    let mut stacked_model = base_model();
    stacked_model.help_open = true;
    update(&mut stacked_model, Message::Action(Action::OpenPalette));
    let mut workbench_only = Buffer::empty(area);
    super::render_workbench(
        &stacked_model,
        &keymap,
        &rich_pres,
        area,
        &mut workbench_only,
    );
    let stacked_frame = rendered_buffer(&stacked_model, &rich_pres, width, height);
    let geometry = pane_geometry(&stacked_model, area);
    for x in 0..width {
        assert_eq!(
            stacked_frame[(x, geometry.header.y)],
            workbench_only[(x, geometry.header.y)],
            "stacked help+palette must preserve header rail cell ({x}, {})",
            geometry.header.y
        );
        assert_eq!(
            stacked_frame[(x, geometry.footer.y)],
            workbench_only[(x, geometry.footer.y)],
            "stacked help+palette must preserve footer rail cell ({x}, {})",
            geometry.footer.y
        );
    }
    let mut scratch = Buffer::empty(area);
    let stacked_palette_box = crate::ui::widgets::render_palette(
        stacked_model.palette.as_ref().unwrap(),
        &stacked_model,
        &keymap,
        &rich_pres,
        area,
        crate::ui::widgets::footer::PaletteFooterKeys::default(),
        &mut scratch,
    )
    .expect("stacked palette returns Some(Rect)");
    assert_exact_shadow("stacked help+palette", &stacked_model, stacked_palette_box);

    // 8. Basic16, None, and ASCII paint no drop shadow.
    for (depth, color, tier) in [
        (ColorDepth::Basic16, true, GlyphTier::Unicode),
        (ColorDepth::None, false, GlyphTier::Unicode),
        (ColorDepth::TrueColor, true, GlyphTier::Ascii),
    ] {
        let pres = presentation_at_depth(ThemeChoice::Atelier, color, tier, depth);
        let mut plain = palette_model.clone();
        plain.presentation = pres.clone();
        let buf = rendered_buffer(&plain, &pres, width, height);
        if depth != ColorDepth::TrueColor {
            assert!(
                buf.content.iter().all(|cell| cell.bg == Color::Reset),
                "{depth:?} must not paint any surface or shadow"
            );
        } else {
            let mut scratch = Buffer::empty(area);
            let ascii_box = crate::ui::widgets::render_palette(
                plain.palette.as_ref().unwrap(),
                &plain,
                &keymap,
                &pres,
                area,
                crate::ui::widgets::footer::PaletteFooterKeys::default(),
                &mut scratch,
            )
            .expect("ascii palette returns Some(Rect)");
            let pane_bg = pres.theme.surface(Token::SurfacePane).bg.unwrap();
            assert_eq!(
                buf[(ascii_box.right(), ascii_box.y + 1)].bg,
                pane_bg,
                "ASCII mode must omit right drop shadow"
            );
        }
    }
}

#[test]
fn qa_overlay_shadow_rects_cover_inspector_help_notices_chords_password_review_and_boundaries() {
    use crate::app::inspect::Inspector;
    use crate::app::model::{NoticeDetails, PasswordPrompt, PendingRun};
    use crate::app::{Message, update::update};
    use crate::query::result::{Execution, ExecutionStatus, JobId, ResultSet, StatementResult};
    use crate::query::value::Cell;
    use crate::ui::theme::{ColorDepth, Token};
    use ratatui::style::Color;
    use std::time::Duration;

    let (width, height) = (120u16, 36u16);
    let area = Rect::new(0, 0, width, height);
    let keymap = Keymap::new();
    let rich_pres = presentation_at_depth(
        ThemeChoice::Atelier,
        true,
        GlyphTier::Unicode,
        ColorDepth::TrueColor,
    );

    let assert_exact_shadow = |label: &str, model: &Model, pres: &Presentation, box_area: Rect| {
        let body = super::curtain_body(model, area);
        let expected_shadow = pres.theme.surface(Token::Surface).bg.unwrap();
        let frame = rendered_buffer(model, pres, width, height);
        let right_x = box_area.right();
        if right_x > body.left() && right_x < body.right() {
            for y in box_area.y.saturating_add(1).max(body.top())
                ..box_area.bottom().saturating_add(1).min(body.bottom())
            {
                assert_eq!(
                    frame[(right_x, y)].bg,
                    expected_shadow,
                    "{label}: right shadow missing at ({right_x}, {y}) for {box_area:?}"
                );
            }
        }
        let bottom_y = box_area.bottom();
        if bottom_y > body.top() && bottom_y < body.bottom() {
            for x in box_area.x.saturating_add(1).max(body.left())
                ..box_area.right().saturating_add(1).min(body.right())
            {
                assert_eq!(
                    frame[(x, bottom_y)].bg,
                    expected_shadow,
                    "{label}: bottom shadow missing at ({x}, {bottom_y}) for {box_area:?}"
                );
            }
        }
    };

    let base_model = || {
        let mut model = Model::new(50);
        model.size = (width, height);
        model.presentation = rich_pres.clone();
        model
    };

    // 1. Inspector hidden/early-return paints zero cells and zero phantom shadow in render_overlays.
    let mut phantom = base_model();
    phantom.inspector = Some(Inspector::new());
    let mut overlay_buf = Buffer::empty(area);
    super::render_overlays(
        &phantom,
        &keymap,
        &rich_pres,
        area,
        crate::ui::widgets::footer::PaletteFooterKeys::default(),
        &mut overlay_buf,
    );
    assert_eq!(
        super::inspector_overlay_rect(&phantom, &rich_pres, area),
        None
    );
    assert_eq!(overlay_buf, Buffer::empty(area));

    // 2. Inspector with a real cell draws exact shadow matching inspector_box.
    let mut inspector_model = base_model();
    let mut set = ResultSet::new(vec!["note".to_owned()], 10);
    set.push(vec![Cell::Text("hello world".to_owned())]);
    inspector_model.last_execution = Some(Execution {
        notice_report: crate::query::result::NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(1),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
    });
    inspector_model.inspector = Some(Inspector::new());
    let inspector_box =
        super::inspector_overlay_rect(&inspector_model, &rich_pres, area).expect("inspector rect");
    assert_exact_shadow("inspector", &inspector_model, &rich_pres, inspector_box);

    // 3. Help overlay.
    let mut help_model = base_model();
    help_model.help_open = true;
    let mut scratch = Buffer::empty(area);
    let help_box = crate::ui::widgets::render_help(&help_model, &rich_pres, area, &mut scratch)
        .expect("help rect");
    assert_exact_shadow("help", &help_model, &rich_pres, help_box);

    // 4. Notices overlay.
    let mut notice_model = base_model();
    notice_model.notice_details = Some(NoticeDetails {
        snapshot: notice_model.notice_state.snapshot(),
        scroll: 0,
    });
    let mut scratch = Buffer::empty(area);
    let notice_box = crate::ui::notices::render(&notice_model, &rich_pres, area, &mut scratch)
        .expect("notices rect");
    assert_exact_shadow("notices", &notice_model, &rich_pres, notice_box);

    // 5. Chords overlay.
    let mut chords_model = base_model();
    chords_model.prefix_pending = true;
    let mut scratch = Buffer::empty(area);
    let chords_box = crate::ui::widgets::render_chords(&keymap, &rich_pres, 0, area, &mut scratch)
        .expect("chords rect");
    assert_exact_shadow("chords", &chords_model, &rich_pres, chords_box);

    // 6. Password prompt.
    let mut pw_model = base_model();
    pw_model.password_prompt = Some(PasswordPrompt::new("demo", "Enter password"));
    let mut scratch = Buffer::empty(area);
    let pw_box = crate::ui::widgets::render_password_prompt(
        pw_model.password_prompt.as_ref().unwrap(),
        &rich_pres,
        area,
        &mut scratch,
    )
    .expect("password prompt rect");
    assert_exact_shadow("password_prompt", &pw_model, &rich_pres, pw_box);

    // 7. Sending review / confirmation.
    let mut review_model = base_model();
    review_model.pending_run = Some(PendingRun {
        sql: "DELETE FROM orders WHERE id = 1".to_owned(),
        impact: crate::query::Impact::Write,
        typed: String::new(),
        required: String::new(),
        source: None,
    });
    let mut scratch = Buffer::empty(area);
    let review_box =
        crate::ui::widgets::render_confirmation(&review_model, &rich_pres, area, &mut scratch)
            .expect("confirmation rect");
    assert_exact_shadow("confirmation", &review_model, &rich_pres, review_box);

    // 8. Indexed256 palette paints exact indexed shadow.
    let pres_256 = presentation_at_depth(
        ThemeChoice::Atelier,
        true,
        GlyphTier::Unicode,
        ColorDepth::Indexed256,
    );
    let mut pal_256 = base_model();
    pal_256.presentation = pres_256.clone();
    update(&mut pal_256, Message::Action(Action::OpenPalette));
    let mut scratch = Buffer::empty(area);
    let pal_box = crate::ui::widgets::render_palette(
        pal_256.palette.as_ref().unwrap(),
        &pal_256,
        &keymap,
        &pres_256,
        area,
        crate::ui::widgets::footer::PaletteFooterKeys::default(),
        &mut scratch,
    )
    .expect("palette 256 rect");
    let expected_256 = pres_256.theme.surface(Token::Surface).bg.unwrap();
    assert!(matches!(expected_256, Color::Indexed(_)));
    assert_exact_shadow("palette_256", &pal_256, &pres_256, pal_box);

    // 9. TooSmall returns None for palette, setup, connection_details, and inspector.
    let tiny = Rect::new(0, 0, 20, 6);
    assert_eq!(super::layout_mode(tiny), super::LayoutMode::TooSmall);
    let mut tiny_buf = Buffer::empty(tiny);
    assert_eq!(
        crate::ui::widgets::render_palette(
            pal_256.palette.as_ref().unwrap(),
            &pal_256,
            &keymap,
            &rich_pres,
            tiny,
            crate::ui::widgets::footer::PaletteFooterKeys::default(),
            &mut tiny_buf,
        ),
        None
    );
    assert_eq!(
        crate::ui::widgets::render_connection_details(
            &pal_256,
            &keymap,
            &rich_pres,
            tiny,
            &mut tiny_buf,
        ),
        None
    );
    assert_eq!(
        super::inspector_overlay_rect(&inspector_model, &rich_pres, tiny),
        Some(Rect::new(2, 0, 16, 6))
    );
    assert_eq!(
        super::inspector_overlay_rect(&inspector_model, &rich_pres, Rect::new(0, 0, 7, 3)),
        None
    );
    // At TooSmall, render_overlays sets shadow_body = None so no drop shadow is painted.
    let mut tiny_inspector = Buffer::empty(tiny);
    super::render_overlays(
        &inspector_model,
        &keymap,
        &rich_pres,
        tiny,
        crate::ui::widgets::footer::PaletteFooterKeys::default(),
        &mut tiny_inspector,
    );
    let surface_bg = rich_pres.theme.surface(Token::Surface).bg.unwrap();
    assert_ne!(tiny_inspector[(18, 1)].bg, surface_bg);
}

/// Compares the frame of a model that has lived with that of a copy, which keeps nothing
/// of what was worked out for earlier frames.
fn assert_draws_nothing_stale(step: &str, model: &Model) {
    use crate::ui::theme::ColorDepth;

    for (width, height, theme, tier, depth) in [
        (40, 8, ThemeChoice::Dark, GlyphTier::Ascii, ColorDepth::None),
        (
            120,
            40,
            ThemeChoice::Light,
            GlyphTier::Unicode,
            ColorDepth::TrueColor,
        ),
        (
            120,
            40,
            ThemeChoice::Dark,
            GlyphTier::Nerd,
            ColorDepth::Basic16,
        ),
    ] {
        let presentation = presentation_at_depth(theme, depth != ColorDepth::None, tier, depth);
        assert_eq!(
            rendered_buffer(model, &presentation, width, height),
            rendered_buffer(&model.clone(), &presentation, width, height),
            "{step} at {width}x{height}"
        );
    }
}

fn act_and_check(model: &mut Model, action: crate::app::Action) {
    let step = format!("{action:?}");
    crate::app::update(model, crate::app::Message::Action(action));
    assert_draws_nothing_stale(&step, model);
}

#[test]
fn a_result_frame_shows_nothing_of_an_earlier_one() {
    use crate::app::message::{Action, Direction};

    let text = |value: &str| Cell::Text(value.to_owned());
    let mut model = connected_model(Environment::Local);
    model.reduced_motion = true;
    model.size = (120, 40);
    let columns = ["id", "price", "took"];
    let show = |model: &mut Model, price: &str, took: Cell, kind: Option<&str>| {
        with_rows(
            model,
            &columns,
            &[
                &[text("1"), text("$9.00"), text("1 day")],
                &[text("2"), text(price), took],
                &[text("10"), text("-$20.00"), text("23:00:00")],
            ],
        );
        let set = model.last_execution.as_mut().unwrap().statements[0]
            .result_set
            .as_mut()
            .unwrap();
        set.column_types = vec![Some("integer".into()), kind.map(str::to_owned), None];
    };
    show(&mut model, "$100.00", Cell::Null, Some("money"));
    model
        .result_grid
        .reset_for_result(&columns.map(str::to_owned));
    model.focus = Focus::Results;
    for action in [
        Action::Move(Direction::Down),
        Action::Move(Direction::Right),
        Action::SortResultColumn,
        Action::SortResultColumn,
        Action::WidenColumn,
        Action::StartFilter,
        Action::Insert('0'),
        Action::Insert('0'),
        Action::Backspace,
        Action::Activate,
        Action::PinResultSnapshot,
        Action::ToggleExpandedRow,
        Action::ToggleExpandedRow,
    ] {
        act_and_check(&mut model, action);
    }
    // The same shape, as a refresh or a watch brings it, with other values and types.
    for (price, took, kind) in [
        ("$7.00", text("3 days"), Some("money")),
        ("a much longer value than before", Cell::Null, Some("text")),
        ("$8.00", text("x"), None),
        ("$8.00", text("x"), Some("money")),
    ] {
        show(&mut model, price, took, kind);
        assert_draws_nothing_stale(price, &model);
        for action in [
            Action::CompareResultSnapshot,
            Action::Dismiss,
            Action::HideResultColumn,
            Action::ShowAllResultColumns,
            Action::ClearResultFilter,
            Action::Move(Direction::Right),
        ] {
            act_and_check(&mut model, action);
        }
    }
}

#[test]
fn an_editor_frame_shows_nothing_of_an_earlier_one() {
    use crate::app::message::{Action, Direction};

    let mut model = connected_model(Environment::Local);
    model.reduced_motion = true;
    model.size = (120, 40);
    model.focus = Focus::Editor;
    for action in [
        Action::Insert('\''),
        Action::Backspace,
        Action::Activate,
        Action::Insert('('),
        Action::Insert(')'),
        Action::Move(Direction::Left),
        Action::Move(Direction::Up),
        Action::Undo,
        Action::Redo,
        Action::ToggleLineComment,
        Action::DuplicateLine,
        Action::ToggleEditorSplit,
        Action::NewEditorBuffer,
        Action::Insert('"'),
        Action::PrevEditorBuffer,
        Action::Insert(';'),
        Action::NextEditorBuffer,
        Action::ToggleEditorSplit,
        Action::DuplicateEditorBuffer,
        Action::Insert('x'),
        Action::CloseEditorBuffer,
        Action::Undo,
    ] {
        act_and_check(&mut model, action);
    }
    let mut lost = connected_model(Environment::Local);
    lost.editor.set_text("SELECT 'recovered'; -- one\nSELECT 2");
    lost.sync_active_buffer_from_editor();
    model.recovery_banner = Some(crate::recovery::RecoveryJournal::from_buffers(
        &lost.buffers,
        "lost",
        false,
    ));
    act_and_check(&mut model, Action::RestoreSession);
    act_and_check(&mut model, Action::NextEditorBuffer);
}
