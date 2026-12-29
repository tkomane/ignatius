use super::*;
use crate::app::setup::SetupSnapshot;
use crate::config::{ThemeChoice, ThemeSelection};
use crate::ui::Theme;
use crate::ui::layout::buffer_to_string;
use crate::ui::theme::ColorDepth;
use std::path::PathBuf;

fn sample_setup(first_run: bool) -> SetupState {
    let snapshot = SetupSnapshot {
        glyph_mode: GlyphMode::Auto,
        glyphs: Glyphs::new(GlyphTier::Unicode),
        theme_selection: ThemeSelection::Atelier,
        theme: Theme::new(ThemeChoice::Atelier, true),
        density: Density::Comfortable,
        mouse: true,
        reduced_motion: false,
    };
    SetupState::new(
        first_run,
        PathBuf::from("/tmp/ignatius-test/config.toml"),
        true,
        false,
        None,
        snapshot,
    )
}

#[test]
fn setup_renders_every_step_and_skipped_card_cleanly_at_all_depths_and_sizes() {
    let catalog = ValidatedThemes::resolve(ThemeSelection::Atelier, None).unwrap();
    let mut setup = sample_setup(true);

    for (width, height) in [(100u16, 30u16), (80, 24), (60, 20)] {
        let area = Rect::new(0, 0, width, height);
        for (depth, color, tier) in [
            (ColorDepth::TrueColor, true, GlyphTier::Nerd),
            (ColorDepth::Indexed256, true, GlyphTier::Unicode),
            (ColorDepth::Basic16, true, GlyphTier::Unicode),
            (ColorDepth::None, false, GlyphTier::Ascii),
        ] {
            let presentation = Presentation::new(
                Theme::new(ThemeChoice::Atelier, color).with_depth(depth),
                Glyphs::new(tier),
                false,
            );
            for step in SetupStep::ALL {
                setup.go_to_step(step);
                let mut buf = Buffer::empty(area);
                render_setup(
                    &setup,
                    &catalog,
                    &KeymapSnapshot::default(),
                    &presentation,
                    area,
                    &mut buf,
                );
                let text = buffer_to_string(&buf);
                assert!(
                    text.contains("Tune Ignatius"),
                    "missing header at {width}x{height} {depth:?} {step:?}: {text}"
                );
                assert!(!text.contains('\u{2014}'));
                assert!(!text.contains('\u{2013}'));
                if tier == GlyphTier::Ascii {
                    assert!(text.is_ascii(), "{width}x{height} {step:?}: {text}");
                }
            }

            let mut skipped = sample_setup(true);
            skipped.phase = SetupPhase::SkippedSaved {
                path: PathBuf::from("/tmp/ignatius-test/config.toml"),
                error: None,
            };
            let mut buf = Buffer::empty(area);
            render_setup(
                &skipped,
                &catalog,
                &KeymapSnapshot::default(),
                &presentation,
                area,
                &mut buf,
            );
            let text = buffer_to_string(&buf);
            assert!(text.contains("Ctrl+P"));
            assert!(text.contains("ignatius setup"));
            if tier == GlyphTier::Ascii {
                assert!(text.is_ascii(), "{text}");
            }
        }
    }
}

#[test]
fn qa_render_skipped_saved_pads_palette_keycap_chip() {
    let catalog = ValidatedThemes::resolve(ThemeSelection::Atelier, None).unwrap();
    let mut skipped = sample_setup(true);
    skipped.phase = SetupPhase::SkippedSaved {
        path: PathBuf::from("/tmp/ignatius-test/config.toml"),
        error: None,
    };
    let area = Rect::new(0, 0, 80, 24);
    let pres = Presentation::new(
        Theme::new(ThemeChoice::Atelier, true).with_depth(ColorDepth::TrueColor),
        Glyphs::new(GlyphTier::Unicode),
        false,
    );
    let mut buf = Buffer::empty(area);
    render_setup(
        &skipped,
        &catalog,
        &KeymapSnapshot::default(),
        &pres,
        area,
        &mut buf,
    );
    let expected = pres.theme.keycap(Token::Focus);

    let (key_x, key_y) = (0..area.height)
        .find_map(|y| {
            let row: String = (0..area.width).map(|x| buf[(x, y)].symbol()).collect();
            row.find("Later: Ctrl+P -> Tune preferences")
                .map(|pos| ((row[..pos].chars().count() + "Later: ".len()) as u16, y))
        })
        .expect("skipped palette key hint row");

    for pad_x in [key_x - 1, key_x + "Ctrl+P".len() as u16] {
        assert_eq!(buf[(pad_x, key_y)].symbol(), " ");
        assert_eq!(buf[(pad_x, key_y)].bg, expected.bg.expect("keycap bg"));
        assert_eq!(buf[(pad_x, key_y)].fg, expected.fg.expect("keycap fg"));
        assert_eq!(buf[(pad_x, key_y)].modifier, expected.add_modifier);
    }
    assert_eq!(buf[(key_x - 2, key_y)].symbol(), ":");
    assert_ne!(buf[(key_x - 2, key_y)].modifier, expected.add_modifier);
    let after = key_x + "Ctrl+P".len() as u16;
    assert_eq!(buf[(after + 1, key_y)].symbol(), "-");
    assert_ne!(buf[(after + 1, key_y)].modifier, expected.add_modifier);
}

fn ascii_presentation() -> Presentation {
    Presentation::new(
        Theme::new(ThemeChoice::Atelier, false).with_depth(ColorDepth::None),
        Glyphs::new(GlyphTier::Ascii),
        false,
    )
}

fn rendered(setup: &SetupState, presentation: &Presentation, area: Rect) -> String {
    rendered_with_keys(setup, &KeymapSnapshot::default(), presentation, area)
}

fn rendered_with_keys(
    setup: &SetupState,
    keys: &KeymapSnapshot,
    presentation: &Presentation,
    area: Rect,
) -> String {
    let catalog = ValidatedThemes::resolve(ThemeSelection::Atelier, None).unwrap();
    let mut buf = Buffer::empty(area);
    render_setup(setup, &catalog, keys, presentation, area, &mut buf);
    buffer_to_string(&buf)
}

#[test]
fn setup_uses_current_action_keys_and_keeps_literal_step_shortcuts() {
    use crate::config::schema::KeySpec;
    use crate::ui::Keymap;

    let bindings = [
        ("quit", "f12"),
        ("dismiss", "f10"),
        ("focus-next", "f8"),
        ("open-palette", "f11"),
    ]
    .into_iter()
    .map(|(action, key)| (action.to_owned(), KeySpec::One(key.to_owned())))
    .collect();
    let keys = Keymap::from_config(&bindings).unwrap().snapshot();
    let mut setup = sample_setup(true);
    let p = ascii_presentation();
    let area = Rect::new(0, 0, 100, 30);
    let tuning = rendered_with_keys(&setup, &keys, &p, area);
    for hint in [
        "F12 Quit",
        "F10 Write defaults",
        "Enter Next",
        "F8/1-4 Step",
    ] {
        assert!(tuning.contains(hint), "missing {hint}: {tuning}");
    }
    for default_key in ["Ctrl+Q", "Esc", "Tab/1-4"] {
        assert!(!tuning.contains(default_key), "{tuning}");
    }

    setup.go_to_step(SetupStep::Review);
    let review = rendered_with_keys(&setup, &keys, &p, area);
    assert!(review.contains("F10  Write defaults"), "{review}");
    assert!(review.contains("Enter  Save & launch"), "{review}");
    assert!(
        !review.contains("Save defaults"),
        "Step 4 must never contradict its Esc label: {review}"
    );
    let geom = compute_geometry(&setup, area, &p);
    let footer_line = review.lines().nth(usize::from(geom.footer_area.y)).unwrap();
    assert!(
        footer_line.contains("F8/1-4 Step") && footer_line.contains("Up/Down Select"),
        "Step 4 footer keeps non-duplicated navigation hints: {footer_line}"
    );
    for duplicated in ["F12 Quit", "F10", "Enter"] {
        assert!(
            !footer_line.contains(duplicated),
            "Step 4 footer must not duplicate action buttons or workbench quit ({duplicated}): {footer_line}"
        );
    }

    setup.phase = SetupPhase::SkippedSaved {
        path: setup.config_path.clone(),
        error: None,
    };
    let done = rendered_with_keys(&setup, &keys, &p, area);
    assert!(done.contains("F11 -> Tune preferences"), "{done}");
    assert!(done.contains("Enter / F10  Start working"), "{done}");
    assert!(!done.contains("Ctrl+P"), "{done}");
}

#[test]
fn pending_and_failed_default_writes_render_their_actual_state() {
    let p = ascii_presentation();
    let area = Rect::new(0, 0, 80, 24);
    let mut setup = sample_setup(true);
    setup.phase = SetupPhase::SkippedSaved {
        path: setup.config_path.clone(),
        error: None,
    };
    setup.saving = true;
    let pending = rendered(&setup, &p, area);
    assert!(pending.contains("Saving defaults..."));
    assert!(pending.contains("Ctrl+Q") && pending.is_ascii());
    for absent in [
        "Defaults saved",
        "Start working",
        "Re-open tuner",
        "ignatius setup",
    ] {
        assert!(!pending.contains(absent), "{pending}");
    }
    let geom = compute_geometry(&setup, area, &p);
    assert!(geom.done_btn.is_none() && geom.reopen_btn.is_none());
    assert!(!can_scroll(
        &setup,
        &p,
        area,
        geom.body_area.x,
        geom.body_area.y
    ));
    setup.phase = SetupPhase::SkippedSaved {
        path: setup.config_path.clone(),
        error: Some("Read-only directory".into()),
    };
    setup.saving = false;
    let failed = rendered(&setup, &p, area);
    assert!(failed.contains("Could not save defaults"));
    assert!(failed.contains("Read-only directory"));
    assert!(failed.contains("Re-open tuner") && failed.is_ascii());
    assert!(!failed.contains("Defaults saved"));
}

#[test]
fn review_discloses_the_entire_path_and_patch_before_exposing_save() {
    let p = ascii_presentation();
    let mut setup = sample_setup(true);
    setup.config_path = "/tmp/config.toml".into();
    setup.go_to_step(SetupStep::Review);
    let exact = Rect::new(0, 0, 40, 14);
    let too_short = Rect::new(0, 0, 40, 13);
    assert!(review_can_save(&setup, &p, exact));
    assert!(!review_can_save(&setup, &p, too_short));
    let review = rendered(&setup, &p, exact);
    assert!(review.contains("File: /tmp/config.toml"));
    for line in setup.toml_preview() {
        assert!(review.contains(&line), "{review}");
    }
    let geom = compute_geometry(&setup, exact, &p);
    let (_, save_rect) = geom.rows[0];
    assert_eq!(
        hit_test(&setup, &p, exact, save_rect.x, save_rect.y),
        SetupHit::OptionRow(0)
    );
    assert!(
        review
            .lines()
            .nth(usize::from(save_rect.y))
            .unwrap()
            .contains(" Save ")
    );
    let short = rendered(&setup, &p, too_short);
    assert!(short.contains("Resize to review and save."));
    assert!(compute_geometry(&setup, too_short, &p).rows.is_empty());

    setup.config_path = "/tmp/a-long-collection-directory/another-folder/config.toml".into();
    assert!(!review_can_save(&setup, &p, exact));
    let taller = Rect::new(0, 0, 40, 18);
    let geom = compute_geometry(&setup, taller, &p);
    assert!(review_can_save(&setup, &p, taller));
    let text = rendered(&setup, &p, taller);
    for (index, row) in geom.review_lines.iter().enumerate() {
        assert!(
            text.lines()
                .nth(usize::from(geom.body_area.y) + index)
                .unwrap()
                .contains(row),
            "{text}"
        );
    }
    setup.saving = true;
    assert!(!review_can_save(&setup, &p, taller));
    assert!(rendered(&setup, &p, taller).contains("Saving preferences..."));
}

#[test]
fn hidden_pending_and_outside_cells_do_not_navigate_the_tuner() {
    let p = ascii_presentation();
    let mut setup = sample_setup(true);
    for area in [Rect::new(0, 0, 39, 24), Rect::new(0, 0, 80, 7)] {
        assert!(!rendered(&setup, &p, area).contains("Tune Ignatius"));
        let geom = compute_geometry(&setup, area, &p);
        assert_eq!(
            hit_test(&setup, &p, area, geom.tabs_area.x, geom.tabs_area.y),
            SetupHit::Consume
        );
        assert!(!can_scroll(
            &setup,
            &p,
            area,
            geom.body_area.x,
            geom.body_area.y
        ));
    }
    let area = Rect::new(0, 0, 40, 20);
    let geom = compute_geometry(&setup, area, &p);
    for (step, rect) in geom.step_pills {
        assert_eq!(
            hit_test(&setup, &p, area, rect.x, rect.y),
            SetupHit::StepTab(step)
        );
    }
    assert!(can_scroll(
        &setup,
        &p,
        area,
        geom.body_area.x,
        geom.body_area.y
    ));
    for rect in [geom.tabs_area, geom.footer_area, geom.box_area] {
        assert!(!can_scroll(&setup, &p, area, rect.x, rect.y));
    }
    setup.saving = true;
    assert!(!can_scroll(
        &setup,
        &p,
        area,
        geom.body_area.x,
        geom.body_area.y
    ));
    for (_, rect) in geom.step_pills {
        assert_eq!(
            hit_test(&setup, &p, area, rect.x, rect.y),
            SetupHit::Consume
        );
    }
    for (_, rect) in geom.rows {
        assert_eq!(
            hit_test(&setup, &p, area, rect.x, rect.y),
            SetupHit::Consume
        );
    }
}

#[test]
fn hit_test_matches_rendered_step_tabs_and_rows() {
    let catalog = ValidatedThemes::resolve(ThemeSelection::Atelier, None).unwrap();
    let setup = sample_setup(true);
    let area = Rect::new(0, 0, 100, 30);
    let presentation = Presentation::new(
        Theme::new(ThemeChoice::Atelier, true),
        Glyphs::new(GlyphTier::Unicode),
        false,
    );
    let mut buf = Buffer::empty(area);
    render_setup(
        &setup,
        &catalog,
        &KeymapSnapshot::default(),
        &presentation,
        area,
        &mut buf,
    );

    let geom = compute_geometry(&setup, area, &presentation);
    for (step, rect) in geom.step_pills {
        assert_eq!(
            hit_test(&setup, &presentation, area, rect.x, rect.y),
            SetupHit::StepTab(step)
        );
    }
    for (idx, rect) in geom.rows {
        assert_eq!(
            hit_test(&setup, &presentation, area, rect.x, rect.y),
            SetupHit::OptionRow(idx)
        );
    }
    assert_eq!(
        hit_test(&setup, &presentation, area, 0, 0),
        SetupHit::Consume
    );
}
