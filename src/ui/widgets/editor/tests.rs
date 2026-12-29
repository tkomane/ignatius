//! Focused tests for the editor completion popup and guidance placeholders.

use super::{render_completion, render_editor, render_recovery_capsule};
use crate::app::completion::CompletionMenu;
use crate::app::model::{ConnectionState, Model, RecoveryUnavailable};
use crate::config::ThemeChoice;
use crate::connection::Environment;
use crate::postgres::{SessionInfo, TlsState};
use crate::query::completion::{
    Candidate, CandidateKind, CatalogObjectKind, CompletionResult, CompletionScope,
};
use crate::ui::glyphs::{GlyphTier, Glyphs};
use crate::ui::keymap::Keymap;
use crate::ui::layout::{Presentation, buffer_to_string};
use crate::ui::theme::{ColorDepth, Theme, Token};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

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

fn presentation(depth: ColorDepth) -> Presentation {
    Presentation::new(
        Theme::new(ThemeChoice::Dark, depth != ColorDepth::None).with_depth(depth),
        Glyphs::new(GlyphTier::Unicode),
        false,
    )
}

fn test_completion_result() -> CompletionResult {
    CompletionResult {
        replacement: 0..3,
        prefix: "sel".into(),
        scope: CompletionScope::Keywords,
        candidates: vec![
            Candidate {
                qualified: false,
                label: "SELECT".into(),
                insert_text: "SELECT".into(),
                kind: CandidateKind::Keyword,
                schema: None,
                source: None,
                detail: None,
            },
            Candidate {
                qualified: false,
                label: "users".into(),
                insert_text: "users".into(),
                kind: CandidateKind::Object(CatalogObjectKind::Table),
                schema: Some("public".into()),
                source: None,
                detail: None,
            },
            Candidate {
                qualified: false,
                label: "now".into(),
                insert_text: "now()".into(),
                kind: CandidateKind::Object(CatalogObjectKind::Function),
                schema: Some("pg_catalog".into()),
                source: None,
                detail: Some("() -> timestamp".into()),
            },
            Candidate {
                qualified: false,
                label: "id".into(),
                insert_text: "id".into(),
                kind: CandidateKind::Column,
                schema: None,
                source: Some("users".into()),
                detail: Some("bigint".into()),
            },
            Candidate {
                qualified: false,
                label: "cte_data".into(),
                insert_text: "cte_data".into(),
                kind: CandidateKind::Cte,
                schema: None,
                source: None,
                detail: None,
            },
        ],
        matching_count: 5,
        total_count: 5,
    }
}

#[test]
fn completion_menu_renders_full_width_selection_and_kind_colored_candidates() {
    let mut model = Model::new(100);
    model.editor.set_text("SELECT 1;");
    model.editor.set_position(1, 4);
    model.completion.menu = Some(CompletionMenu::new(test_completion_result(), true));

    // 1. TrueColor: selection highlight spans full interior width; candidates use semantic colors.
    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 80, 25);
    let mut buf = Buffer::empty(area);
    render_editor(&model, &Keymap::new(), &pres, area, &mut buf);
    render_completion(&model, &pres, area, &mut buf);

    // Locate the completion popup box by searching for the "Complete" title in the top border
    let complete_pos = (0..area.height)
        .find_map(|y| {
            (0..area.width)
                .find(|&x| {
                    buf[(x, y)].symbol() == "C"
                        && (x + 7 < area.width)
                        && (0..8).map(|i| buf[(x + i, y)].symbol()).collect::<String>()
                            == "Complete"
                })
                .map(|x| (x, y))
        })
        .expect("Complete title found in buffer");

    let popup_y = complete_pos.1;
    let top_left_sym = pres.glyphs.borders(true).top_left;
    let top_right_sym = pres.glyphs.borders(true).top_right;
    let popup_left = (0..complete_pos.0)
        .rev()
        .find(|&x| buf[(x, popup_y)].symbol() == top_left_sym)
        .expect("popup top-left corner");
    let popup_right = (complete_pos.0..area.width)
        .find(|&x| buf[(x, popup_y)].symbol() == top_right_sym)
        .expect("popup top-right corner");

    let sel_bg = pres.theme.style(Token::Selection).bg.unwrap();
    let border_fg = pres.theme.color(Token::Border).unwrap();

    // Top hairline rule separates scope header on popup_y + 1 from candidate rows.
    assert_eq!(buf[(popup_left + 1, popup_y + 2)].symbol(), "\u{2500}");
    assert_eq!(buf[(popup_left + 1, popup_y + 2)].fg, border_fg);

    // Candidate 0 (SELECT, selected) is on row popup_y + 3
    let sel_y = popup_y + 3;
    for x in (popup_left + 1)..popup_right {
        assert_eq!(
            buf[(x, sel_y)].bg,
            sel_bg,
            "x={x} on selected candidate row must carry selection background"
        );
    }

    // Candidate 1 (users, Table, unselected) is on row popup_y + 4
    let table_y = popup_y + 4;
    let info_fg = pres.theme.color(Token::Info).unwrap();
    let muted_fg = pres.theme.color(Token::Muted).unwrap();

    // Find where "users" starts on this row
    let users_x = ((popup_left + 1)..popup_right)
        .find(|&x| {
            x + 5 <= popup_right
                && (0..5)
                    .map(|i| buf[(x + i, table_y)].symbol())
                    .collect::<String>()
                    == "users"
        })
        .expect("users label on candidate 1");

    assert_eq!(
        buf[(users_x, table_y)].fg,
        info_fg,
        "Table candidate prefix must use Token::Info foreground"
    );

    // Detail suffix for users ("table") must use Token::Muted
    let table_suffix_x = (users_x..popup_right)
        .find(|&x| {
            x + 5 <= popup_right
                && (0..5)
                    .map(|i| buf[(x + i, table_y)].symbol())
                    .collect::<String>()
                    == "table"
        })
        .expect("table suffix on candidate 1");
    assert_eq!(
        buf[(table_suffix_x, table_y)].fg,
        muted_fg,
        "detail suffix must use Token::Muted foreground"
    );

    // Candidate 2 (now, Function, unselected) is on row popup_y + 5 -> Token::SyntaxNumber
    let fn_y = popup_y + 5;
    let number_fg = pres.theme.color(Token::SyntaxNumber).unwrap();
    let now_x = ((popup_left + 1)..popup_right)
        .find(|&x| {
            x + 3 <= popup_right
                && (0..3)
                    .map(|i| buf[(x + i, fn_y)].symbol())
                    .collect::<String>()
                    == "now"
        })
        .expect("now label on candidate 2");
    assert_eq!(
        buf[(now_x, fn_y)].fg,
        number_fg,
        "Function candidate prefix must use Token::SyntaxNumber foreground"
    );

    // Candidate 3 (id, Column, unselected) is on row popup_y + 6 -> Token::Text
    let col_y = popup_y + 6;
    let text_fg = pres.theme.color(Token::Text).unwrap();
    let id_x = ((popup_left + 1)..popup_right)
        .find(|&x| {
            x + 2 <= popup_right
                && (0..2)
                    .map(|i| buf[(x + i, col_y)].symbol())
                    .collect::<String>()
                    == "id"
        })
        .expect("id label on candidate 3");
    assert_eq!(
        buf[(id_x, col_y)].fg,
        text_fg,
        "Column candidate prefix must use Token::Text foreground"
    );

    // Candidate 4 (cte_data, Cte, unselected) is on row popup_y + 7 -> Token::Focus
    let cte_y = popup_y + 7;
    let focus_fg = pres.theme.color(Token::Focus).unwrap();
    let cte_x = ((popup_left + 1)..popup_right)
        .find(|&x| {
            x + 8 <= popup_right
                && (0..8)
                    .map(|i| buf[(x + i, cte_y)].symbol())
                    .collect::<String>()
                    == "cte_data"
        })
        .expect("cte_data label on candidate 4");
    assert_eq!(
        buf[(cte_x, cte_y)].fg,
        focus_fg,
        "CTE candidate prefix must use Token::Focus foreground"
    );

    // Bottom hairline rule separates candidates from footer hints/count.
    assert_eq!(buf[(popup_left + 1, popup_y + 8)].symbol(), "\u{2500}");
    assert_eq!(buf[(popup_left + 1, popup_y + 8)].fg, border_fg);

    // 2. ColorDepth::Basic16 and ColorDepth::None leave selected background as Reset
    for depth in [ColorDepth::Basic16, ColorDepth::None] {
        let pres_uncolored = presentation(depth);
        let mut buf_uncolored = Buffer::empty(area);
        render_editor(
            &model,
            &Keymap::new(),
            &pres_uncolored,
            area,
            &mut buf_uncolored,
        );
        render_completion(&model, &pres_uncolored, area, &mut buf_uncolored);

        let cell_bg = buf_uncolored[(popup_right - 2, sel_y)].bg;
        assert_eq!(
            cell_bg,
            Color::Reset,
            "depth {depth:?} must not paint a selection background fill"
        );
    }
}

#[test]
fn empty_editor_placeholder_highlights_keycap_prefixes() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("");

    let keymap = Keymap::new();
    let run_key = crate::ui::widgets::action_key_label(&keymap, &crate::app::Action::RunBuffer);
    let palette_key =
        crate::ui::widgets::action_key_label(&keymap, &crate::app::Action::OpenPalette);

    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 80, 20);
    let mut buf = Buffer::empty(area);
    render_editor(&model, &keymap, &pres, area, &mut buf);

    let focus_color = pres.theme.color(Token::Focus).unwrap();
    let info_color = pres.theme.color(Token::Info).unwrap();
    let muted_color = pres.theme.color(Token::Muted).unwrap();

    // Check RunBuffer hint: format!("{run_key} Run the buffer once SQL is ready.")
    // "{run_key} " must have Token::Focus + BOLD
    let (run_x, run_y) = (0..area.height)
        .find_map(|y| {
            (0..area.width)
                .find(|&x| {
                    x as usize + run_key.len() <= area.width as usize
                        && (0..run_key.len())
                            .map(|i| buf[(x + i as u16, y)].symbol())
                            .collect::<String>()
                            == run_key
                })
                .map(|x| (x, y))
        })
        .expect("run_key text in buffer");

    assert_eq!(buf[(run_x, run_y)].fg, focus_color);
    assert!(buf[(run_x, run_y)].modifier.contains(Modifier::BOLD));

    // Description text "Run the buffer once SQL is ready." must have Token::Info
    let run_desc_x = run_x + run_key.len() as u16 + 1; // after "{run_key} "
    assert_eq!(buf[(run_desc_x, run_y)].fg, info_color);

    // Check OpenPalette hint: format!("{palette_key} Command palette answers what else is possible.")
    // "{palette_key} " must have Token::Focus + BOLD
    let (palette_x, palette_y) = (0..area.height)
        .find_map(|y| {
            (0..area.width)
                .find(|&x| {
                    x as usize + palette_key.len() <= area.width as usize
                        && (0..palette_key.len())
                            .map(|i| buf[(x + i as u16, y)].symbol())
                            .collect::<String>()
                            == palette_key
                })
                .map(|x| (x, y))
        })
        .expect("palette_key text in buffer");

    assert_eq!(buf[(palette_x, palette_y)].fg, focus_color);
    assert!(
        buf[(palette_x, palette_y)]
            .modifier
            .contains(Modifier::BOLD)
    );

    // Description text "Command palette answers what else is possible." must have Token::Muted
    let palette_desc_x = palette_x + palette_key.len() as u16 + 1; // after "{palette_key} "
    assert_eq!(buf[(palette_desc_x, palette_y)].fg, muted_color);
}

#[test]
fn multi_buffer_tab_bar_renders_status_capsule_and_tabs() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("SELECT 1;");
    model.sync_active_buffer_from_editor();

    // Create a second buffer
    model
        .buffers
        .new_buffer(Some("query-2.sql".into()), Some("SELECT 2;".into()));
    model.sync_editor_from_active_buffer();

    let keymap = Keymap::new();
    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 80, 20);
    let mut buf = Buffer::empty(area);

    render_editor(&model, &keymap, &pres, area, &mut buf);

    let rendered_text = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        rendered_text.contains(" Buffers 2/16 "),
        "Must render editorial Buffers 2/16 pill in TrueColor Unicode tab bar:\n{rendered_text}"
    );
    assert!(
        rendered_text.contains(" 2: query-2.sql "),
        "Must render active tab pill 2: query-2.sql without brackets in TrueColor Unicode:\n{rendered_text}"
    );
    assert!(
        !rendered_text.contains("[BUFFERS: 2/16]") && !rendered_text.contains("[2: query-2.sql]"),
        "TrueColor Unicode tab bar must use editorial pills instead of square brackets:\n{rendered_text}"
    );
    assert!(
        rendered_text.contains("1: buffer-1.sql"),
        "Must render inactive tab 1: buffer-1.sql:\n{rendered_text}"
    );
}

#[test]
fn split_mode_renders_separator_and_panes() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("SELECT 'left';");
    model.sync_active_buffer_from_editor();

    model
        .buffers
        .new_buffer(Some("right.sql".into()), Some("SELECT 'right';".into()));
    model.sync_editor_from_active_buffer();

    // Turn on vertical split mode
    model.buffers.split_mode = crate::buffer::EditorSplitMode::Vertical;
    model.buffers.secondary_idx = Some(0);

    let keymap = Keymap::new();
    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 80, 20);
    let mut buf = Buffer::empty(area);

    render_editor(&model, &keymap, &pres, area, &mut buf);

    let rendered_text = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        rendered_text.contains(" Split VERTICAL "),
        "Must render editorial split pill in TrueColor Unicode tab bar:\n{rendered_text}"
    );
    assert!(
        rendered_text.contains("│") || rendered_text.contains("|"),
        "Must render split vertical separator:\n{rendered_text}"
    );
}

fn recovery_model(buffer_count: usize) -> Model {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("SELECT 1;");
    model.sync_active_buffer_from_editor();
    for index in 2..=buffer_count {
        model
            .buffers
            .new_buffer(Some(format!("query-{index}.sql")), Some("SELECT 2;".into()));
    }
    for buffer in &mut model.buffers.buffers {
        buffer.file_path = None;
        buffer.editor.set_cursor(1);
        buffer.editor.insert(' ');
    }
    model.buffers.active_idx = 0;
    model.sync_editor_from_active_buffer();
    let journal =
        crate::recovery::RecoveryJournal::from_buffers(&model.buffers, "render-session", false);
    model.recovery_banner = Some(journal);
    model
}

fn rendered_rows(buf: &Buffer, area: Rect) -> Vec<String> {
    (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect()
}

#[test]
fn recovery_capsule_sits_above_the_tab_bar_with_ascii_wording_and_keys() {
    let model = recovery_model(2);
    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    render_editor(
        &model,
        &Keymap::new(),
        &presentation(ColorDepth::TrueColor),
        area,
        &mut buf,
    );

    let rows = rendered_rows(&buf, area);
    let capsule = rows
        .iter()
        .position(|row| row.contains("CRASH RECOVERY"))
        .expect("recovery capsule is rendered");
    assert!(
        rows[capsule].contains("[CRASH RECOVERY: 2 UNSAVED BUFFERS]"),
        "capsule names the buffer count: {}",
        rows[capsule]
    );
    assert!(
        rows[capsule].contains("Ctrl+K r") && rows[capsule].contains("Ctrl+K d"),
        "capsule advertises both contextual chords: {}",
        rows[capsule]
    );
    assert!(
        rows[capsule].contains("Restore") && rows[capsule].contains("Discard"),
        "capsule spells out both choices: {}",
        rows[capsule]
    );
    let capsule_row = &rows[capsule];
    let start = capsule_row
        .find("[CRASH RECOVERY")
        .expect("capsule opens with its label");
    let end = capsule_row
        .find("Discard")
        .expect("capsule ends with the discard word")
        + "Discard".len();
    assert!(
        capsule_row[start..end].is_ascii(),
        "the capsule is ASCII only: {capsule_row}"
    );
    let tab_bar = rows
        .iter()
        .position(|row| row.contains(" Buffers 2/16 "))
        .expect("the tab bar is still rendered");
    assert!(
        capsule < tab_bar,
        "the capsule sits above the buffer tab bar ({capsule} vs {tab_bar})"
    );
}

#[test]
fn recovery_capsule_reports_truncated_buffers_and_singular_counts() {
    let mut model = recovery_model(1);
    if let Some(journal) = model.recovery_banner.as_mut() {
        journal.buffers[0].truncated = true;
    }
    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    render_editor(
        &model,
        &Keymap::new(),
        &presentation(ColorDepth::TrueColor),
        area,
        &mut buf,
    );

    let text = rendered_rows(&buf, area).join("\n");
    assert!(
        text.contains("[CRASH RECOVERY: 1 UNSAVED BUFFER, 1 TRUNCATED]"),
        "single unsaved buffer and the truncation suffix: {text}"
    );
}

#[test]
fn recovery_capsule_uses_the_compact_form_in_a_narrow_pane() {
    let model = recovery_model(2);
    let area = Rect::new(0, 0, 24, 20);
    let mut buf = Buffer::empty(area);
    render_editor(
        &model,
        &Keymap::new(),
        &presentation(ColorDepth::TrueColor),
        area,
        &mut buf,
    );

    let text = rendered_rows(&buf, area).join("\n");
    assert!(
        text.contains("[RECOVERY: 2]"),
        "narrow panes get the compact capsule: {text}"
    );
    assert!(
        text.contains("^K r/d"),
        "the narrowest capsule keeps both letters without clipping a word: {text}"
    );
    assert!(
        !text.contains("CRASH RECOVERY"),
        "the wide capsule is not used below 24 columns: {text}"
    );
}

#[test]
fn recovery_capsule_keeps_both_words_at_a_typical_pane_width() {
    let model = recovery_model(2);
    let area = Rect::new(0, 0, 50, 1);
    let mut buf = Buffer::empty(area);
    render_recovery_capsule(&model, &presentation(ColorDepth::TrueColor), area, &mut buf);

    let text = rendered_rows(&buf, area).join("\n");
    assert!(
        text.contains("Restore") && text.contains("Discard"),
        "a 50-column pane keeps both choices readable: {text}"
    );
    assert!(
        !text.contains("[Ctrl+K r]"),
        "the full key hint is reserved for panes that can hold it: {text}"
    );
}

#[test]
fn recovery_capsule_calls_untouched_tabs_open_rather_than_unsaved() {
    use crate::buffer::BufferManager;

    let mut loaded = BufferManager::new();
    loaded.active_buffer_mut().editor.set_text("SELECT 1;");
    loaded.new_buffer(Some("query-2.sql".into()), Some("SELECT 2;".into()));
    let journal = crate::recovery::RecoveryJournal::from_buffers(&loaded, "loaded", false);

    let mut model = Model::new(100);
    model.recovery_banner = Some(journal);

    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    render_editor(
        &model,
        &Keymap::new(),
        &presentation(ColorDepth::TrueColor),
        area,
        &mut buf,
    );

    let text = rendered_rows(&buf, area).join("\n");
    assert!(
        text.contains("[CRASH RECOVERY: 2 OPEN BUFFERS]"),
        "loaded tabs that were never edited are open, not unsaved: {text}"
    );
}

#[test]
fn no_recovery_capsule_is_rendered_without_a_banner() {
    let mut model = recovery_model(2);
    model.recovery_banner = None;
    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    render_editor(
        &model,
        &Keymap::new(),
        &presentation(ColorDepth::TrueColor),
        area,
        &mut buf,
    );

    let text = rendered_rows(&buf, area).join("\n");
    assert!(
        !text.contains("CRASH RECOVERY"),
        "no banner means no capsule: {text}"
    );
}

#[test]
fn compact_workbench_shows_full_caret_and_unsaved_warning_above_the_draft() {
    use crate::app::model::Focus;
    use crate::diagnostics::{Diagnostic, DiagnosticKind};
    use crate::query::value::display_width;
    use crate::ui::layout::render;

    const DRAFT: &str = "SELECT 'private draft';";
    let mut model = Model::new(100);
    model.focus = Focus::Editor;
    model.editor.set_text(DRAFT);
    model.editor.set_position(1, 24);
    model.editor.restore_modified(true);
    model.sync_active_buffer_from_editor();
    model.error = Some(Diagnostic::new(
        DiagnosticKind::Connection,
        "connection refused",
        "connecting to PostgreSQL",
    ));
    let area = Rect::new(0, 0, 40, 8);
    let keymap = Keymap::new();
    for depth in [
        ColorDepth::TrueColor,
        ColorDepth::Indexed256,
        ColorDepth::Basic16,
        ColorDepth::None,
    ] {
        for tier in [GlyphTier::Ascii, GlyphTier::Unicode, GlyphTier::Nerd] {
            model.presentation = Presentation::new(
                Theme::new(ThemeChoice::Dark, depth != ColorDepth::None).with_depth(depth),
                Glyphs::new(tier),
                false,
            );
            let mut buf = Buffer::empty(area);
            render(&model, &keymap, area, &mut buf);
            let rows = rendered_rows(&buf, area);
            let title = &rows[4];
            assert!(title.contains("line 1, column 24 unsaved"), "{title}");
            assert!(rows[5].contains(DRAFT), "{}", rows.join("\n"));
            let start = title.find("unsaved").unwrap();
            let warning_x = display_width(&title[..start]) as u16;
            let warning = model.presentation.theme.pill(Token::Warning);
            let cell = &buf[(warning_x, 4)];
            if let Some(fg) = warning.fg {
                assert_eq!(cell.fg, fg);
            }
            if let Some(bg) = warning.bg {
                assert_eq!(cell.bg, bg);
            }
            assert!(cell.modifier.contains(warning.add_modifier));
        }
    }
}

#[test]
fn editor_title_keeps_the_long_dirty_badge_whole_at_its_width_boundary() {
    let mut model = Model::new(100);
    model.focus = crate::app::model::Focus::Editor;
    model.editor.set_text("x".repeat(23));
    model.editor.set_position(1, 24);
    model.editor.restore_modified(true);
    let presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(GlyphTier::Ascii),
        false,
    );
    let keymap = Keymap::new();
    for (width, expected) in [
        (41, "Editor  line 1, column 24 unsaved"),
        (42, "Editor line 1, column 24  [modified]"),
        (43, "Editor  line 1, column 24  [modified]"),
    ] {
        let area = Rect::new(0, 0, width, 3);
        let mut buf = Buffer::empty(area);
        render_editor(&model, &keymap, &presentation, area, &mut buf);
        let rows = rendered_rows(&buf, area);
        assert!(rows[0].contains(expected), "{width}: {}", rows[0]);
    }
}

#[test]
fn compact_editor_title_preserves_clean_caret_and_abbreviates_long_dirty_coordinates() {
    let mut model = Model::new(100);
    model.focus = crate::app::model::Focus::Editor;
    model.buffers.new_buffer(None, None);
    let presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(GlyphTier::Ascii),
        false,
    );
    let area = Rect::new(0, 0, 40, 3);
    let keymap = Keymap::new();

    let mut clean = Buffer::empty(area);
    render_editor(&model, &keymap, &presentation, area, &mut clean);
    let rows = rendered_rows(&clean, area);
    assert!(rows[0].contains("Editor  line 1, column 1"), "{}", rows[0]);
    assert!(!rows[0].contains("[BUFF"), "{}", rows[0]);
    assert!(!rows[0].contains("unsaved"), "{}", rows[0]);

    model
        .editor
        .set_text(format!("{}{}", "\n".repeat(119), "x".repeat(125)));
    model.editor.set_position(120, 126);
    model.editor.restore_modified(true);
    let mut dirty = Buffer::empty(area);
    render_editor(&model, &keymap, &presentation, area, &mut dirty);
    let rows = rendered_rows(&dirty, area);
    assert!(rows[0].contains("Editor  L120 C126 unsaved"), "{}", rows[0]);
    assert!(!rows[0].contains("[BUFF"), "{}", rows[0]);
}

#[test]
fn a_workbench_without_a_recovery_slot_warns_without_taking_an_editor_row() {
    use crate::diagnostics::{Diagnostic, DiagnosticKind};
    use crate::ui::layout::render_to_string;

    let mut model = Model::new(100);
    model.editor.set_text("SELECT 'local draft';");
    model.editor.restore_modified(true);
    model.sync_active_buffer_from_editor();
    model.error = Some(Diagnostic::new(
        DiagnosticKind::Connection,
        "connection refused",
        "connecting to PostgreSQL",
    ));
    let keymap = Keymap::new();
    for depth in [
        ColorDepth::TrueColor,
        ColorDepth::Indexed256,
        ColorDepth::Basic16,
        ColorDepth::None,
    ] {
        for tier in [GlyphTier::Ascii, GlyphTier::Unicode] {
            let presentation = Presentation::new(
                Theme::new(ThemeChoice::Dark, depth != ColorDepth::None).with_depth(depth),
                Glyphs::new(tier),
                false,
            );
            model.recovery_unavailable = None;
            let ordinary = render_to_string(&model, &keymap, &presentation, 40, 8);
            assert!(!ordinary.contains("No recovery"), "{ordinary}");
            model.recovery_unavailable = Some(RecoveryUnavailable::SlotBusy);
            let compact = render_to_string(&model, &keymap, &presentation, 40, 8);
            assert!(compact.contains("No recovery - save SQL"), "{compact}");
            assert!(compact.contains("SELECT 'local draft';"), "{compact}");
            assert!(!compact.contains("CRASH RECOVERY"), "{compact}");

            let wide = render_to_string(&model, &keymap, &presentation, 160, 30);
            assert!(
                wide.contains(
                    "Recovery in use - save drafts or reopen with a different IGNATIUS_DATA_DIR"
                ),
                "{wide}"
            );
            assert!(wide.contains("[modified]"), "{wide}");
            model.recovery_unavailable = Some(RecoveryUnavailable::Storage);
            let storage = render_to_string(&model, &keymap, &presentation, 160, 30);
            assert!(
                storage.contains("Recovery unavailable - save drafts"),
                "{storage}"
            );
            assert!(!storage.contains("Recovery in use"), "{storage}");
        }
    }
}

#[test]
fn recovery_capsule_uses_warning_capsule_for_unsaved_and_focus_pill_for_open() {
    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 100, 1);

    // Unsaved buffers use theme.capsule(Token::Warning) without trailing space bleed.
    let unsaved_model = recovery_model(2);
    let mut unsaved_buf = Buffer::empty(area);
    render_recovery_capsule(&unsaved_model, &pres, area, &mut unsaved_buf);
    let row = rendered_rows(&unsaved_buf, area).pop().unwrap();
    let label = "[CRASH RECOVERY: 2 UNSAVED BUFFERS]";
    let start = row.find(label).unwrap();
    let after = start + label.len();
    let warn_style = pres.theme.capsule(Token::Warning);
    assert_eq!(unsaved_buf[(start as u16, 0)].fg, warn_style.fg.unwrap());
    assert_eq!(unsaved_buf[(start as u16, 0)].bg, warn_style.bg.unwrap());
    assert!(
        unsaved_buf[(start as u16, 0)]
            .modifier
            .contains(Modifier::BOLD)
    );
    assert_eq!(
        unsaved_buf[(after as u16, 0)].bg,
        Color::Reset,
        "trailing space after capsule must not carry capsule background"
    );

    // Untouched open buffers use theme.pill(Token::Focus).
    let mut loaded = crate::buffer::BufferManager::new();
    loaded.active_buffer_mut().editor.set_text("SELECT 1;");
    let journal = crate::recovery::RecoveryJournal::from_buffers(&loaded, "loaded", false);
    let mut open_model = Model::new(100);
    open_model.recovery_banner = Some(journal);
    let mut open_buf = Buffer::empty(area);
    render_recovery_capsule(&open_model, &pres, area, &mut open_buf);
    let open_row = rendered_rows(&open_buf, area).pop().unwrap();
    let open_start = open_row.find("[CRASH RECOVERY: 1 OPEN BUFFER]").unwrap();
    let focus_pill = pres.theme.pill(Token::Focus);
    assert_eq!(open_buf[(open_start as u16, 0)].fg, focus_pill.fg.unwrap());
    assert_eq!(open_buf[(open_start as u16, 0)].bg, focus_pill.bg.unwrap());
    assert!(
        open_buf[(open_start as u16, 0)]
            .modifier
            .contains(Modifier::BOLD)
    );
}

#[test]
fn sixteen_tab_narrow_bar_keeps_active_tab_and_new_tab_button_visible() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("SELECT 1;");
    model.sync_active_buffer_from_editor();
    for i in 2..=crate::buffer::MAX_EDITOR_BUFFERS {
        model
            .buffers
            .new_buffer(Some(format!("q-{i}.sql")), Some(format!("SELECT {i};")));
    }
    model.buffers.active_idx = crate::buffer::MAX_EDITOR_BUFFERS - 1;
    model.sync_editor_from_active_buffer();

    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 56, 20);
    let mut buf = Buffer::empty(area);
    render_editor(&model, &Keymap::new(), &pres, area, &mut buf);

    let rows = rendered_rows(&buf, area);
    let border_row = &rows[0];
    assert!(
        !border_row.contains("[BUFFERS: 16/16]"),
        "border title must not duplicate tab bar [BUFFERS: 16/16]: {border_row}"
    );
    let tab_row = rows
        .iter()
        .find(|r| r.contains(" Buffers 16/16 "))
        .expect("tab bar row present");
    assert!(
        tab_row.contains("< "),
        "left overflow marker must appear when active_idx is near the end: {tab_row}"
    );
    assert!(
        tab_row.contains(" 16: q-16.sql "),
        "active tab near end must remain visible: {tab_row}"
    );
    assert!(
        tab_row.contains(" + "),
        "new-tab pill indicator must remain visible without clipping: {tab_row}"
    );
}

#[test]
fn split_secondary_pane_renders_badge_when_buffer_has_sql_text() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("SELECT 'alpha';");
    model.sync_active_buffer_from_editor();

    model
        .buffers
        .new_buffer(Some("right.sql".into()), Some("SELECT 'beta';".into()));
    model.sync_editor_from_active_buffer();
    model.buffers.secondary_idx = Some(0);

    let pres = presentation(ColorDepth::TrueColor);
    for split_mode in [
        crate::buffer::EditorSplitMode::Vertical,
        crate::buffer::EditorSplitMode::Horizontal,
    ] {
        model.buffers.split_mode = split_mode;
        let area = Rect::new(0, 0, 80, 20);
        let mut buf = Buffer::empty(area);
        render_editor(&model, &Keymap::new(), &pres, area, &mut buf);

        let text = rendered_rows(&buf, area).join("\n");
        assert!(
            text.contains("[SPLIT 1: buffer-1.sql]"),
            "non-empty secondary pane in {split_mode:?} split must show split badge:\n{text}"
        );
        assert!(
            text.contains("SELECT 'alpha';"),
            "non-empty secondary SQL text must remain visible:\n{text}"
        );
    }
}

#[test]
fn editor_split_header_vertical_gutter_rule_and_completion_ascii_parity() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.focus = crate::app::model::Focus::Editor;
    model.editor.set_text("SELECT 1;\nSELECT 2;");
    model.editor.set_position(1, 1);
    model.completion.menu = Some(CompletionMenu::new(test_completion_result(), true));

    let area = Rect::new(0, 0, 80, 20);
    let unicode = presentation(ColorDepth::TrueColor);
    let mut ubuf = Buffer::empty(area);
    render_editor(&model, &Keymap::new(), &unicode, area, &mut ubuf);
    render_completion(&model, &unicode, area, &mut ubuf);

    let rows = rendered_rows(&ubuf, area);
    assert!(
        rows[0].contains('\u{258d}'),
        "focus accent leader missing: {}",
        rows[0]
    );
    assert!(rows[0].contains("Editor"), "{}", rows[0]);
    assert!(rows[0].contains("line 1, column 1"), "{}", rows[0]);
    assert_eq!(ubuf[(2, 1)].fg, unicode.theme.color(Token::Focus).unwrap());
    assert_eq!(
        ubuf[(2, 2)].fg,
        unicode.theme.color(Token::Muted).unwrap(),
        "inactive line number must use Token::Muted"
    );
    assert_eq!(ubuf[(4, 2)].symbol(), "\u{2502}");
    assert_eq!(ubuf[(4, 2)].fg, unicode.theme.color(Token::Border).unwrap());

    for depth in [ColorDepth::Basic16, ColorDepth::None] {
        let ascii = Presentation::new(
            Theme::new(ThemeChoice::Dark, depth != ColorDepth::None).with_depth(depth),
            Glyphs::new(GlyphTier::Ascii),
            false,
        );
        let mut abuf = Buffer::empty(area);
        render_editor(&model, &Keymap::new(), &ascii, area, &mut abuf);
        render_completion(&model, &ascii, area, &mut abuf);
        let arows = rendered_rows(&abuf, area);
        let joined = arows.join("\n");
        assert!(joined.is_ascii(), "{depth:?}: {joined:?}");
        assert!(arows[0].contains("> Editor"), "{}", arows[0]);
        assert_eq!(abuf[(4, 2)].symbol(), "|");
        assert_eq!(abuf[(4, 2)].bg, Color::Reset);
        assert!(
            joined.contains("----"),
            "ASCII completion rules must use dashes: {joined}"
        );
    }
}

#[test]
fn completion_displays_kind_icons_and_empty_editor_renders_editorial_keycaps() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("SELECT ");
    model.completion.menu = Some(CompletionMenu::new(test_completion_result(), true));

    let nerd = Presentation::new(
        Theme::new(ThemeChoice::Atelier, true).with_depth(ColorDepth::TrueColor),
        Glyphs::new(GlyphTier::Nerd),
        false,
    );
    let area = Rect::new(0, 0, 88, 22);
    let mut cbuf = Buffer::empty(area);
    render_editor(&model, &Keymap::new(), &nerd, area, &mut cbuf);
    render_completion(&model, &nerd, area, &mut cbuf);
    let ctext = buffer_to_string(&cbuf);

    let table_icon = nerd.icon(crate::ui::glyphs::Icon::Table);
    let fn_icon = nerd.icon(crate::ui::glyphs::Icon::Function);
    let col_icon = nerd.icon(crate::ui::glyphs::Icon::Column);
    assert!(
        ctext.contains(&format!("{table_icon}users")),
        "missing table kind icon in completion menu:\n{ctext}"
    );
    assert!(
        ctext.contains(&format!("{fn_icon}now")),
        "missing function kind icon in completion menu:\n{ctext}"
    );
    assert!(
        ctext.contains(&format!("{col_icon}id")),
        "missing column kind icon in completion menu:\n{ctext}"
    );

    let mut empty_model = Model::new(100);
    empty_model.connection = ConnectionState::Connected(session());
    let mut ebuf = Buffer::empty(area);
    render_editor(&empty_model, &Keymap::new(), &nerd, area, &mut ebuf);
    let etext = buffer_to_string(&ebuf);
    assert!(
        etext.contains("\u{2500}\u{2500}\u{2500}\u{2500}"),
        "{etext}"
    );

    let run_pos = (0..area.height)
        .find_map(|y| {
            let line: String = (0..area.width).map(|x| ebuf[(x, y)].symbol()).collect();
            line.find("Ctrl+R").map(|x| (x as u16, y))
        })
        .expect("Ctrl+R starter keycap");
    assert_eq!(
        ebuf[run_pos].bg,
        nerd.theme.surface(Token::SurfaceOverlay).bg.unwrap(),
        "empty editor starter keycap must elevate onto SurfaceOverlay"
    );

    let ascii = Presentation::new(
        Theme::new(ThemeChoice::Dark, false).with_depth(ColorDepth::None),
        Glyphs::new(GlyphTier::Ascii),
        false,
    );
    let mut abuf = Buffer::empty(area);
    render_editor(&empty_model, &Keymap::new(), &ascii, area, &mut abuf);
    let atext = buffer_to_string(&abuf);
    assert!(atext.is_ascii(), "{atext:?}");
    assert!(atext.contains("Start here"), "{atext}");
    assert!(
        atext.contains("Ctrl+R Run the buffer once SQL is ready."),
        "{atext}"
    );
}

#[test]
fn a_keyword_candidate_never_wears_the_primary_key_icon() {
    use crate::ui::glyphs::Icon;
    for tier in [GlyphTier::Unicode, GlyphTier::Nerd] {
        let glyphs = Glyphs::new(tier);
        let keyword = glyphs.icon(super::candidate_kind_icon(CandidateKind::Keyword));
        assert_ne!(keyword, glyphs.icon(Icon::KeyColumn), "{tier:?}");
        assert_eq!(keyword, glyphs.icon(Icon::Keyword), "{tier:?}");
    }
}

fn completion_frame(presentation: &Presentation, area: Rect) -> Buffer {
    let mut model = Model::new(100);
    model.editor.set_text("SELECT 1;");
    model.editor.set_position(1, 4);
    model.completion.menu = Some(CompletionMenu::new(test_completion_result(), true));
    let mut buf = Buffer::empty(area);
    render_editor(&model, &Keymap::new(), presentation, area, &mut buf);
    render_completion(&model, presentation, area, &mut buf);
    buf
}

#[test]
fn the_completion_counts_read_in_the_order_they_narrow() {
    let text = buffer_to_string(&completion_frame(
        &presentation(ColorDepth::TrueColor),
        Rect::new(0, 0, 80, 25),
    ));
    assert!(text.contains("5 of 5 shown, 5 in scope"), "{text}");
    assert!(!text.contains("Showing"), "{text}");
    assert!(!text.contains("avail"), "{text}");
}

#[test]
fn the_completion_keys_are_keycaps_from_the_keymap() {
    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 80, 25);
    let buf = completion_frame(&pres, area);
    let text = buffer_to_string(&buf);
    let (y, row) = text
        .lines()
        .enumerate()
        .find(|(_, row)| row.contains("Enter Accept"))
        .unwrap_or_else(|| panic!("no key row: {text}"));
    assert!(
        row.contains("Enter Accept \u{00b7}  Esc Cancel \u{00b7}  Up/Down Move"),
        "{row}"
    );
    let keycap = pres.theme.recessed_pill(Token::Focus);
    let enter_x = row[..row.find("Enter").expect("Enter")].chars().count() as u16;
    let cell = &buf[(enter_x, y as u16)];
    assert_eq!(
        Some(cell.bg),
        keycap.bg,
        "the key sits on a recessed keycap"
    );
    assert_eq!(Some(cell.fg), keycap.fg);
    let label_x = row[..row.find("Accept").expect("label")].chars().count() as u16;
    assert_eq!(
        Some(buf[(label_x, y as u16)].fg),
        pres.theme.style(Token::Text).fg,
        "labels are primary text"
    );
}

#[test]
fn a_narrow_completion_key_row_drops_whole_pairs() {
    for width in 28..=45usize {
        let line = super::completion_key_row(
            &Model::new(10),
            &presentation(ColorDepth::None),
            width,
            true,
        );
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(text.chars().count() <= width, "{width}: {text:?}");
        for pair in [" Enter Accept", " Esc Cancel", " Up/Down Move"] {
            let key = pair.split_whitespace().next().expect("key");
            assert_eq!(text.contains(key), text.contains(pair), "{width}: {text:?}");
        }
    }
}

#[test]
fn compact_psql_completion_keeps_its_candidate_and_matching_keys_visible() {
    let area = Rect::new(0, 0, 40, 8);
    for depth in [
        ColorDepth::TrueColor,
        ColorDepth::Indexed256,
        ColorDepth::Basic16,
        ColorDepth::None,
    ] {
        for tier in [GlyphTier::Unicode, GlyphTier::Ascii] {
            let presentation = Presentation::new(
                Theme::new(ThemeChoice::Dark, depth != ColorDepth::None).with_depth(depth),
                Glyphs::new(tier),
                false,
            );
            let mut model = Model::new(100);
            model.size = (40, 8);
            model.focus = crate::app::Focus::Editor;
            model
                .completion
                .defer(crate::postgres::session::CatalogueDeferral::Busy);
            for (input, expected, key) in [
                (r"\dt", r"\dt", "Enter Accept"),
                (r"\invalid", "No matching psql commands.", "Esc Cancel"),
            ] {
                model.editor.set_text(input);
                let result = model.completion.candidates_at(input, model.editor.cursor());
                model.completion.menu = Some(CompletionMenu::new(result, true));
                let popup = super::completion_layout(
                    &model,
                    model.completion.menu.as_ref().unwrap(),
                    &presentation,
                    area,
                )
                .unwrap()
                .popup;
                assert_eq!((popup.x, popup.width), (area.x, area.width));
                let mut frame = Buffer::empty(area);
                render_completion(&model, &presentation, area, &mut frame);
                let text = buffer_to_string(&frame);
                for needle in ["Complete", "psql commands", expected, key] {
                    assert!(text.contains(needle), "missing {needle:?}: {text}");
                }
                assert!(!text.contains("Catalogue deferred"), "{text}");
                if input == r"\invalid" {
                    assert!(!text.contains("Enter Accept"), "{text}");
                }
            }
        }
    }
}

#[test]
fn matching_delimiter_highlights_when_active_and_focused_only() {
    let mut model = Model::new(10);
    model.focus = crate::app::model::Focus::Editor;
    let sql = "SELECT (1 + 2), '(3)'";
    model.editor.set_text(sql);
    let pres = presentation(ColorDepth::TrueColor);
    let keymap = crate::ui::keymap::Keymap::new();
    let area = Rect::new(0, 0, 60, 8);
    let expected = pres
        .theme
        .style(Token::Focus)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);

    // Cursor directly on '(' at offset 7: partner ')' at offset 13 gets Focus+Bold+Underlined,
    // while active '(' keeps caret Selection style.
    model.editor.set_cursor(7);
    let mut on_open = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut on_open);
    let line_y = (1..area.height - 1)
        .find(|&y| {
            (1..area.width - 1)
                .map(|x| on_open[(x, y)].symbol())
                .collect::<String>()
                .contains("SELECT")
        })
        .expect("SQL row");
    let open_x = (1..area.width - 1)
        .find(|&x| on_open[(x, line_y)].symbol() == "(")
        .expect("open paren");
    let close_x = (open_x + 1..area.width - 1)
        .find(|&x| on_open[(x, line_y)].symbol() == ")")
        .expect("close paren");
    assert_eq!(Some(on_open[(close_x, line_y)].fg), expected.fg);
    assert!(
        on_open[(close_x, line_y)]
            .modifier
            .contains(Modifier::BOLD | Modifier::UNDERLINED)
    );
    assert_ne!(
        on_open[(open_x, line_y)].modifier & Modifier::UNDERLINED,
        Modifier::UNDERLINED,
        "caret Selection takes precedence on the cursor cell itself"
    );

    // Cursor directly after ')' at offset 14: both '(' and ')' get delimiter highlighting.
    model.editor.set_cursor(14);
    let mut after_close = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut after_close);
    for x in [open_x, close_x] {
        assert_eq!(Some(after_close[(x, line_y)].fg), expected.fg);
        assert!(
            after_close[(x, line_y)]
                .modifier
                .contains(Modifier::BOLD | Modifier::UNDERLINED)
        );
    }

    // Delimiters inside SQL string literals never highlight.
    model.editor.set_cursor(17);
    let mut in_string = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut in_string);
    assert!(
        (1..area.width - 1).all(|x| !in_string[(x, line_y)]
            .modifier
            .contains(Modifier::UNDERLINED)),
        "string literal brackets must not highlight"
    );

    // Unfocused editor never highlights matching delimiters.
    model.editor.set_cursor(14);
    model.focus = crate::app::model::Focus::Results;
    let mut unfocused = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut unfocused);
    assert!(
        (1..area.width - 1).all(|x| !unfocused[(x, line_y)]
            .modifier
            .contains(Modifier::UNDERLINED)),
        "unfocused editor must not highlight brackets"
    );
}

#[test]
fn matching_delimiter_respects_an_offscreen_dollar_quote_after_replacement() {
    let mut model = Model::new(10);
    model.focus = crate::app::model::Focus::Editor;
    let quoted = format!("SELECT $body$\n{}(1)$body$;", "\n".repeat(12));
    let cursor = quoted.find('(').unwrap();
    let plain = quoted.replace("$body$", "      ");
    let pres = presentation(ColorDepth::TrueColor);
    let keymap = crate::ui::keymap::Keymap::new();
    let area = Rect::new(0, 0, 60, 8);

    for (sql, matched) in [(quoted, false), (plain, true)] {
        model.editor.set_text(sql);
        model.editor.set_cursor(cursor);
        let mut frame = Buffer::empty(area);
        super::render_editor(&model, &keymap, &pres, area, &mut frame);
        assert!(
            !rendered_rows(&frame, area)
                .iter()
                .any(|row| row.contains("SELECT"))
        );
        let partner = frame
            .content()
            .iter()
            .find(|cell| cell.symbol() == ")")
            .expect("visible closing parenthesis");
        assert_eq!(partner.modifier.contains(Modifier::UNDERLINED), matched);
    }
}

#[test]
fn format_ripple_waves_only_active_gutter_ink_and_respects_gates() {
    use std::time::Duration;

    let mut model = Model::new(10);
    model.focus = crate::app::model::Focus::Editor;
    model
        .editor
        .set_text("SELECT\n  a,\n  b,\n  c,\n  d,\n  e;");
    let pres = Presentation::new(
        Theme::new(ThemeChoice::Dark, true),
        Glyphs::new(GlyphTier::Unicode),
        false,
    );
    let keymap = crate::ui::keymap::Keymap::new();
    let area = Rect::new(0, 0, 50, 10);

    let mut resting = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut resting);

    model.motion.enable();
    model.motion.begin_format_ripple();
    let mut at_zero = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut at_zero);

    let gutter_x = (1..area.width - 1)
        .find(|&x| resting[(x, 1)].symbol() == "\u{258e}")
        .expect("statement bar gutter");
    assert_eq!(
        Some(at_zero[(gutter_x, 1)].fg),
        pres.theme.color(Token::Success)
    );
    assert_eq!(
        at_zero[(gutter_x, 5)].fg,
        resting[(gutter_x, 5)].fg,
        "wave starts at row 0 before reaching lower rows"
    );

    model.motion.advance(Duration::from_millis(120));
    let mut at_mid = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut at_mid);
    assert_ne!(
        at_mid[(gutter_x, 3)].fg,
        resting[(gutter_x, 3)].fg,
        "mid-ripple wave reaches intermediate gutter rows"
    );

    for frame in [&at_zero, &at_mid] {
        assert_eq!(buffer_to_string(frame), buffer_to_string(&resting));
        for y in 0..area.height {
            for x in 0..area.width {
                assert_eq!(frame[(x, y)].bg, resting[(x, y)].bg);
                if x != gutter_x {
                    assert_eq!(frame[(x, y)].fg, resting[(x, y)].fg);
                }
            }
        }
    }

    model.motion.advance(Duration::from_millis(300));
    let mut settled = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut settled);
    assert_eq!(settled, resting, "settled ripple matches resting frame");
}

#[test]
fn tab_bar_badges_and_split_dividers_follow_token_hierarchy() {
    let mut model = Model::new(10);
    model.focus = crate::app::model::Focus::Editor;
    model.buffers.active_editor_mut().set_text("SELECT 1;");
    model
        .buffers
        .new_buffer(Some("query_two".to_owned()), Some("SELECT 2;".to_owned()));
    model.buffers.cycle_split_mode();
    let pres = Presentation::new(
        Theme::new(ThemeChoice::Dark, true),
        Glyphs::new(GlyphTier::Unicode),
        false,
    );
    let keymap = crate::ui::keymap::Keymap::new();
    let area = Rect::new(0, 0, 100, 14);

    let mut vertical = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut vertical);
    let check_style = |cell: &ratatui::buffer::Cell, expected: ratatui::style::Style| {
        if let Some(fg) = expected.fg {
            assert_eq!(cell.fg, fg);
        }
        if let Some(bg) = expected.bg {
            assert_eq!(cell.bg, bg);
        }
        assert_eq!(cell.modifier, expected.add_modifier);
    };

    let v_text = buffer_to_string(&vertical);
    let tab_y = v_text
        .lines()
        .position(|line| line.contains("Buffers 2/16"))
        .expect("tab bar row") as u16;
    let buffers_x = (0..area.width)
        .find(|&x| vertical[(x, tab_y)].symbol() == "B")
        .expect("Buffers pill start");
    check_style(
        &vertical[(buffers_x, tab_y)],
        pres.theme.recessed_pill(Token::Muted),
    );
    let secondary_x = v_text
        .lines()
        .nth(usize::from(tab_y))
        .and_then(|line| {
            line.find("buffer-1.sql")
                .map(|byte_idx| line[..byte_idx].chars().count())
        })
        .expect("secondary buffer title column") as u16;
    check_style(
        &vertical[(secondary_x, tab_y)],
        pres.theme.recessed_pill(Token::Info),
    );
    let active_x = v_text
        .lines()
        .nth(usize::from(tab_y))
        .and_then(|line| {
            line.find("query_two")
                .map(|byte_idx| line[..byte_idx].chars().count())
        })
        .expect("active buffer title column") as u16;
    check_style(
        &vertical[(active_x, tab_y)],
        pres.theme.active_tab(Token::Focus),
    );

    // Vertical split divider uses Token::Border, not Token::Muted.
    let v_div_x = (2..area.width - 2)
        .find(|&x| (tab_y + 2..area.height - 2).all(|y| vertical[(x, y)].symbol() == "\u{2502}"))
        .expect("vertical split divider");
    check_style(
        &vertical[(v_div_x, tab_y + 3)],
        pres.theme.style(Token::Border),
    );

    // Horizontal split divider also uses Token::Border.
    model.buffers.cycle_split_mode();
    let mut horizontal = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut horizontal);
    let h_div_y = (tab_y + 2..area.height - 2)
        .find(|&y| (2..area.width - 2).all(|x| horizontal[(x, y)].symbol() == "\u{2500}"))
        .expect("horizontal split divider");
    check_style(&horizontal[(10, h_div_y)], pres.theme.style(Token::Border));
}

#[test]
fn editor_title_shows_line_count_modified_pill_focus_pulse_and_tab_glide() {
    use std::time::Duration;

    let mut model = Model::new(10);
    model.focus = crate::app::model::Focus::Editor;
    model.editor.set_text("SELECT 1;\nSELECT 2;\nSELECT 3;");
    model.editor.set_position(2, 4);
    model
        .buffers
        .active_editor_mut()
        .set_text("SELECT 1;\nSELECT 2;\nSELECT 3;");
    model.buffers.new_buffer(
        Some("two.sql".to_owned()),
        Some("SELECT 1;\nSELECT 2;\nSELECT 3;".to_owned()),
    );
    model.editor.restore_modified(true);

    let pres = Presentation::new(
        Theme::new(ThemeChoice::Dark, true),
        Glyphs::new(GlyphTier::Unicode),
        false,
    );
    let keymap = crate::ui::keymap::Keymap::new();
    let area = Rect::new(0, 0, 90, 12);

    let mut resting = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut resting);
    let top_row: String = (0..area.width).map(|x| resting[(x, 0)].symbol()).collect();
    assert!(
        top_row.contains("Editor  line 2, column 4 \u{00b7} 3 lines  [modified]  [focused]"),
        "{top_row}"
    );
    let mod_x = top_row[..top_row.find("[modified]").expect("modified pill")]
        .chars()
        .count() as u16;
    let mod_pill = pres.theme.pill(Token::Warning);
    assert_eq!(Some(resting[(mod_x, 0)].fg), mod_pill.fg);
    assert_eq!(Some(resting[(mod_x, 0)].bg), mod_pill.bg);

    model.motion.enable();
    model.motion.begin_focus_pulse();
    model.motion.begin_tab_glide();
    let mut at_zero = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut at_zero);

    let info_fg = pres.theme.color(Token::Info);
    assert_eq!(
        Some(at_zero[(0, 0)].fg),
        info_fg,
        "focused border starts in Info ink on FocusPulse"
    );
    let tab_y = buffer_to_string(&at_zero)
        .lines()
        .position(|line| line.contains("two.sql"))
        .expect("tab bar row") as u16;
    let tab_row: String = (0..area.width)
        .map(|x| at_zero[(x, tab_y)].symbol())
        .collect();
    let tab_x = tab_row[..tab_row.find("two.sql").expect("active tab")]
        .chars()
        .count() as u16;
    assert_eq!(
        Some(at_zero[(tab_x, tab_y)].fg),
        info_fg,
        "active tab pill starts in Info ink on TabGlide"
    );
    assert_eq!(
        Some(at_zero[(tab_x, tab_y)].bg),
        pres.theme.active_tab(Token::Focus).bg,
        "active tab keeps SurfaceAlt pill fill"
    );

    model.motion.advance(Duration::from_millis(300));
    let mut settled = Buffer::empty(area);
    super::render_editor(&model, &keymap, &pres, area, &mut settled);
    assert_eq!(settled, resting, "settled frame matches resting frame");
}

#[test]
fn editor_save_default_uses_only_the_border_and_keeps_the_tab_title() {
    const NAME: &str = "ops/monthly_reconciliation_with_long_collection_report_name";
    let mut model = Model::new(10);
    model.focus = crate::app::model::Focus::Editor;
    model
        .buffers
        .new_buffer(Some("local-draft.sql".into()), Some("SELECT 1;".into()));
    model.buffers.active_buffer_mut().file_path = Some("local-draft.sql".into());
    model.sync_editor_from_active_buffer();
    model.editor.set_position(1, 4);

    let presentation = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(GlyphTier::Ascii),
        false,
    );
    let keymap = Keymap::new();
    let full = format!("Save default {NAME}");
    for (width, height, expected) in [(40, 3, "Save default set"), (90, 12, full.as_str())] {
        let area = Rect::new(0, 0, width, height);
        let mut baseline = Buffer::empty(area);
        render_editor(&model, &keymap, &presentation, area, &mut baseline);
        model.buffers.active_buffer_mut().saved_query_name = Some(NAME.into());

        let mut frame = Buffer::empty(area);
        render_editor(&model, &keymap, &presentation, area, &mut frame);
        let rows = rendered_rows(&frame, area);
        assert!(rows.last().unwrap().contains(expected), "{rows:?}");
        assert!(rows.last().unwrap().starts_with('+') && rows.last().unwrap().ends_with('+'));
        for y in 0..height - 1 {
            for x in 0..width {
                assert_eq!(frame[(x, y)], baseline[(x, y)], "cell {x},{y}");
            }
        }
        if width == 90 {
            assert!(
                rows.iter().any(|row| row.contains("local-draft.sql")),
                "{rows:?}"
            );
        } else {
            assert!(!rows.last().unwrap().contains("ops/"), "{rows:?}");
        }

        model.buffers.active_buffer_mut().saved_query_name = None;
    }
}

#[test]
fn editor_save_default_yields_to_running_actions_and_layout_notices() {
    use crate::app::model::{LayoutNotice, QueryPhase};
    use crate::query::result::JobId;

    let mut model = Model::new(10);
    model.buffers.active_buffer_mut().saved_query_name = Some("ops/monthly".into());
    let presentation = presentation(ColorDepth::None);
    let keymap = Keymap::new();
    let area = Rect::new(0, 0, 40, 6);
    for (phase, notice, visible) in [
        (QueryPhase::Idle, None, true),
        (QueryPhase::Idle, Some(LayoutNotice::SinglePane), false),
        (
            QueryPhase::Running {
                job: JobId(1),
                statements: 1,
            },
            None,
            false,
        ),
        (
            QueryPhase::CancellationRequested { job: JobId(1) },
            None,
            false,
        ),
    ] {
        model.phase = phase;
        model.layout_notice = notice;
        let mut frame = Buffer::empty(area);
        render_editor(&model, &keymap, &presentation, area, &mut frame);
        let frame = buffer_to_string(&frame);
        assert_eq!(
            frame.contains("Save default ops/monthly"),
            visible,
            "{frame}"
        );
    }
}

#[test]
fn pinned_tab_marker_renders_and_hit_testing_matches_rendered_columns() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.buffers.toggle_pin_active();
    model.buffers.rename_active("pinned-main");
    model
        .buffers
        .new_buffer(Some("second.sql".into()), Some("SELECT 2;".into()));
    model
        .buffers
        .new_buffer(Some("third.sql".into()), Some("SELECT 3;".into()));
    model.buffers.toggle_pin_active();
    model.buffers.switch_to(1);
    model.sync_editor_from_active_buffer();

    let keymap = Keymap::new();
    for (tier, expected_pin) in [
        (GlyphTier::Unicode, "\u{25c6} "),
        (GlyphTier::Ascii, "[P] "),
    ] {
        let pres = Presentation::new(
            Theme::new(ThemeChoice::Dark, true).with_depth(ColorDepth::TrueColor),
            Glyphs::new(tier),
            false,
        );
        model.presentation = crate::app::model::Presentation {
            density: pres.density,
            theme: pres.theme.clone(),
            glyphs: pres.glyphs,
            reduced_motion: false,
            color_depth: ColorDepth::TrueColor,
        };
        let area = Rect::new(0, 0, 100, 14);
        let mut buf = Buffer::empty(area);
        render_editor(&model, &keymap, &pres, area, &mut buf);

        let editorial = tier != GlyphTier::Ascii;
        let expected_buffers = if editorial {
            " Buffers 3/16 "
        } else {
            "[BUFFERS: 3/16]"
        };
        let expected_active = if editorial {
            " 2: second.sql "
        } else {
            "[2: second.sql]"
        };
        let expected_plus = if editorial { " + " } else { "[+]" };

        let rows = rendered_rows(&buf, area);
        let tab_y = rows
            .iter()
            .position(|r| r.contains(expected_buffers))
            .expect("tab bar row") as u16;
        let tab_row = &rows[usize::from(tab_y)];
        assert!(
            tab_row.contains(&format!("{expected_pin}1: pinned-main")),
            "{tier:?} inactive pinned tab missing:\n{tab_row}"
        );
        assert!(
            tab_row.contains(expected_active),
            "{tier:?} active unpinned tab missing:\n{tab_row}"
        );
        assert!(
            tab_row.contains(&format!("{expected_pin}3: third.sql")),
            "{tier:?} inactive pinned tab 3 missing:\n{tab_row}"
        );

        let bar_rect = Rect::new(area.x + 1, tab_y, area.width - 2, 1);
        let tab1_col = tab_row[..tab_row.find("1: pinned-main").unwrap()]
            .chars()
            .count() as u16;
        let tab2_col = tab_row[..tab_row.find("2: second.sql").unwrap()]
            .chars()
            .count() as u16;
        let tab3_col = tab_row[..tab_row.find("3: third.sql").unwrap()]
            .chars()
            .count() as u16;
        let plus_col = tab_row[..tab_row.find(expected_plus).unwrap()]
            .chars()
            .count() as u16;

        assert_eq!(
            super::tab_bar_hit(&model, &pres, bar_rect, tab1_col),
            Some(crate::ui::widgets::Region::EditorTab { index: 0 })
        );
        assert_eq!(
            super::tab_bar_hit(&model, &pres, bar_rect, tab2_col),
            Some(crate::ui::widgets::Region::EditorTab { index: 1 })
        );
        assert_eq!(
            super::tab_bar_hit(&model, &pres, bar_rect, tab3_col),
            Some(crate::ui::widgets::Region::EditorTab { index: 2 })
        );
        assert_eq!(
            super::tab_bar_hit(&model, &pres, bar_rect, plus_col),
            Some(crate::ui::widgets::Region::NewEditorTab)
        );
    }
}

#[test]
fn editor_highlights_active_and_inactive_find_matches_after_crlf() {
    let mut model = Model::new(100);
    model.focus = crate::app::model::Focus::Editor;
    model.editor.set_text("-- café\r\nSELECT foo, foo FROM t;");
    model.editor.set_cursor(0);
    model.find_replace = Some(crate::app::model::FindReplaceState {
        query: "foo".to_owned(),
        replacement: String::new(),
        active_field: crate::app::model::FindReplaceField::Find,
        show_replace: false,
        case_sensitive: true,
        active_match: 1,
    });

    let keymap = Keymap::new();
    let area = Rect::new(0, 0, 80, 10);
    let pres = presentation(ColorDepth::TrueColor);
    let mut buf = Buffer::empty(area);
    render_editor(&model, &keymap, &pres, area, &mut buf);

    let line_y = (0..area.height)
        .find(|&y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
                .contains("SELECT foo, foo")
        })
        .expect("sql row");
    let row_str: String = (0..area.width).map(|x| buf[(x, line_y)].symbol()).collect();
    let first_byte = row_str.find("foo").expect("first foo");
    let first_foo_x = row_str[..first_byte].chars().count() as u16;
    let second_byte = first_byte + 3 + row_str[first_byte + 3..].find("foo").expect("second foo");
    let second_foo_x = row_str[..second_byte].chars().count() as u16;

    // Inactive match uses Token::Focus + BOLD + UNDERLINED.
    let focus_fg = pres.theme.color(Token::Focus).unwrap();
    assert_eq!(buf[(first_foo_x, line_y)].fg, focus_fg);
    assert!(
        buf[(first_foo_x, line_y)]
            .modifier
            .contains(Modifier::UNDERLINED)
    );

    // Active match uses Token::Selection background.
    let sel_bg = pres.theme.style(Token::Selection).bg.unwrap();
    assert_eq!(buf[(second_foo_x, line_y)].bg, sel_bg);

    // Basic16 falls back to REVERSED for active match without painted bg.
    let basic_pres = presentation(ColorDepth::Basic16);
    let mut basic_buf = Buffer::empty(area);
    render_editor(&model, &keymap, &basic_pres, area, &mut basic_buf);
    assert_eq!(basic_buf[(second_foo_x, line_y)].bg, Color::Reset);
    assert!(
        basic_buf[(second_foo_x, line_y)]
            .modifier
            .contains(Modifier::REVERSED)
    );
}

#[test]
fn completion_popup_scrolls_and_avoids_covering_caret_on_short_terminal() {
    let mut model = Model::new(20);
    model.size = (80, 14);
    model.focus = crate::app::model::Focus::Editor;
    // Put caret near the vertical middle (row 6 of 14-row terminal).
    model
        .editor
        .set_text("SELECT 1\nSELECT 2\nSELECT 3\nSELECT 4\nSELECT ");
    model.editor.move_buffer_end();

    let candidates: Vec<Candidate> = (0..25)
        .map(|i| Candidate {
            qualified: false,
            label: format!("table_{i:02}"),
            insert_text: format!("table_{i:02}"),
            kind: CandidateKind::Object(CatalogObjectKind::Table),
            detail: Some("public".into()),
            schema: Some("public".into()),
            source: None,
        })
        .collect();
    let end = model.editor.text().len();
    let result = CompletionResult {
        replacement: end..end,
        prefix: String::new(),
        scope: CompletionScope::Relations,
        total_count: candidates.len(),
        matching_count: candidates.len(),
        candidates,
    };
    let mut menu = CompletionMenu::new(result, false);
    menu.selected = 22;
    model.completion.menu = Some(menu);

    let pres = presentation(ColorDepth::TrueColor);
    let area = Rect::new(0, 0, 80, 14);
    let mut buf = Buffer::empty(area);
    render_editor(&model, &Keymap::default(), &pres, area, &mut buf);
    render_completion(&model, &pres, area, &mut buf);

    let text = buffer_to_string(&buf);
    assert!(
        text.contains("table_22"),
        "selected candidate past bottom must scroll into popup:\n{text}"
    );
}

#[test]
fn compact_ascii_completion_keeps_join_sources_distinguishable() {
    let mut model = Model::new(20);
    model.size = (40, 20);
    model.focus = crate::app::model::Focus::Editor;
    model.editor.set_text("SELECT sh");
    model.editor.move_buffer_end();

    let candidates = ["left_side", "right_side"]
        .into_iter()
        .map(|source| Candidate {
            label: "shared_id".into(),
            insert_text: format!(r#""{source}"."shared_id""#),
            qualified: true,
            kind: CandidateKind::Column,
            schema: Some("schema_name_that_would_hide_the_source".into()),
            source: Some(source.into()),
            detail: Some("integer".into()),
        })
        .collect();
    let mut menu = CompletionMenu::new(
        CompletionResult {
            replacement: 7..9,
            prefix: "sh".into(),
            scope: CompletionScope::Columns,
            candidates,
            matching_count: 2,
            total_count: 2,
        },
        true,
    );
    menu.move_selection(1);
    model.completion.menu = Some(menu);

    let pres = Presentation::new(
        Theme::new(ThemeChoice::Dark, false),
        Glyphs::new(GlyphTier::Ascii),
        true,
    );
    let area = Rect::new(0, 0, 40, 20);
    let mut buf = Buffer::empty(area);
    render_completion(&model, &pres, area, &mut buf);

    let text = buffer_to_string(&buf);
    assert!(text.contains(r#""left_side"."shared_id""#), "{text}");
    assert!(text.contains(r#"> "right_side"."shared_id""#), "{text}");
}

#[test]
fn error_gutter_separates_bang_from_sql_without_shifting_text_columns() {
    let mut model = Model::new(100);
    model.focus = crate::app::model::Focus::Editor;
    model
        .editor
        .set_text("SELECT broken FROM orders;\nSELECT 2;");
    model.error_location = Some(crate::query::error_location::ErrorLocation {
        cursor: 7,
        token: Some(7..13),
        line: 1,
        column: 8,
        character: 8,
        statement_number: 1,
    });
    let area = Rect::new(0, 0, 60, 8);
    let keymap = Keymap::new();

    for (tier, color, depth) in [
        (GlyphTier::Unicode, true, ColorDepth::TrueColor),
        (GlyphTier::Ascii, false, ColorDepth::None),
    ] {
        let pres = Presentation::new(
            Theme::new(ThemeChoice::Dark, color).with_depth(depth),
            Glyphs::new(tier),
            false,
        );
        let mut buf = Buffer::empty(area);
        render_editor(&model, &keymap, &pres, area, &mut buf);
        let rows = rendered_rows(&buf, area);
        assert!(
            rows[1].contains(" 1! SELECT broken"),
            "error gutter must separate `!` from SQL ({tier:?}): {}",
            rows[1]
        );
        assert!(
            !rows[1].contains("!SELECT"),
            "error `!` must never collide with SQL ({tier:?}): {}",
            rows[1]
        );
        // Column 5 (border 1 + gutter 2 + 2) is 'S' on BOTH error line 1 and normal line 2.
        assert_eq!(buf[(5, 1)].symbol(), "S");
        assert_eq!(buf[(5, 2)].symbol(), "S");
        assert_eq!(buf[(3, 1)].symbol(), "!");
        assert_eq!(buf[(4, 1)].symbol(), " ");
        assert!(buf[(3, 1)].modifier.contains(Modifier::BOLD));
    }
}

#[test]
fn tab_bar_preserves_brackets_in_ascii_no_color_basic16_and_high_contrast() {
    let mut model = Model::new(100);
    model.connection = ConnectionState::Connected(session());
    model.editor.set_text("SELECT 1;");
    model.sync_active_buffer_from_editor();
    model
        .buffers
        .new_buffer(Some("orders.sql".into()), Some("SELECT 2;".into()));
    model.sync_editor_from_active_buffer();
    let keymap = Keymap::new();
    let area = Rect::new(0, 0, 80, 12);

    for (choice, color, depth, tier) in [
        (ThemeChoice::Dark, false, ColorDepth::None, GlyphTier::Ascii),
        (
            ThemeChoice::Dark,
            true,
            ColorDepth::Basic16,
            GlyphTier::Unicode,
        ),
        (
            ThemeChoice::Dark,
            false,
            ColorDepth::None,
            GlyphTier::Unicode,
        ),
        (
            ThemeChoice::HighContrast,
            true,
            ColorDepth::TrueColor,
            GlyphTier::Unicode,
        ),
    ] {
        let pres = Presentation::new(
            Theme::new(choice, color).with_depth(depth),
            Glyphs::new(tier),
            false,
        );
        let mut buf = Buffer::empty(area);
        render_editor(&model, &keymap, &pres, area, &mut buf);
        let text = buffer_to_string(&buf);
        assert!(
            text.contains("[BUFFERS: 2/16]")
                && text.contains("[2: orders.sql]")
                && text.contains("[+]"),
            "degraded/high-contrast tab bar must retain bracket delimiters ({choice:?}/{depth:?}/{tier:?}):\n{text}"
        );
    }
}

#[test]
fn completion_footer_uses_concise_catalog_freshness_without_truncating_year() {
    let mut model = Model::new(100);
    model.size = (80, 24);
    model.focus = crate::app::model::Focus::Editor;
    model.editor.set_text("SELECT * FROM ");
    model.editor.move_buffer_end();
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
            truncated: false,
        },
        loaded_at: "2026-12-28 09:45:12 +00:00".into(),
    };
    let result = model
        .completion
        .candidates_at(model.editor.text(), model.editor.cursor());
    model.completion.menu = Some(CompletionMenu::new(result, true));

    let area = Rect::new(0, 0, 80, 24);
    let pres = presentation(ColorDepth::TrueColor);
    let mut buf = Buffer::empty(area);
    render_completion(&model, &pres, area, &mut buf);
    let text = buffer_to_string(&buf);
    assert!(
        text.contains("snapshot 09:45"),
        "expected concise HH:MM freshness in completion footer:\n{text}"
    );
    assert!(
        !text.contains("at 2..."),
        "completion footer must never truncate ISO year:\n{text}"
    );

    assert_eq!(
        super::compact_catalog_freshness(&crate::app::completion::CatalogStatus::Ready {
            catalog: crate::query::completion::CompletionCatalog::default(),
            loaded_at: "just now".into(),
        }),
        "snapshot ready"
    );
    assert_eq!(
        super::compact_catalog_freshness(&crate::app::completion::CatalogStatus::NotLoaded),
        "snapshot not loaded"
    );
    assert_eq!(
        super::compact_catalog_freshness(&crate::app::completion::CatalogStatus::Loading {
            request: 1,
            previous: None,
        }),
        "loading snapshot"
    );
}

#[test]
fn the_completion_list_says_that_its_snapshot_was_cut() {
    for width in [40, 60, 80, 120] {
        let mut model = Model::new(100);
        model.size = (width, 24);
        model.focus = crate::app::model::Focus::Editor;
        model.editor.set_text("SELECT * FROM ");
        model.editor.move_buffer_end();
        let shown = |model: &mut Model, truncated: bool| {
            model.completion.catalog = crate::app::completion::CatalogStatus::Ready {
                catalog: crate::query::completion::CompletionCatalog {
                    objects: vec![crate::query::completion::CatalogObject {
                        kind: crate::query::completion::CatalogObjectKind::Table,
                        schema: "public".into(),
                        name: "orders".into(),
                        readable: true,
                        detail: None,
                    }],
                    truncated,
                    ..Default::default()
                },
                loaded_at: "2026-12-28 09:45:12 +00:00".into(),
            };
            let result = model
                .completion
                .candidates_at(model.editor.text(), model.editor.cursor());
            model.completion.menu = Some(CompletionMenu::new(result, true));
            let area = Rect::new(0, 0, width, 24);
            let mut buf = Buffer::empty(area);
            render_completion(model, &presentation(ColorDepth::TrueColor), area, &mut buf);
            buffer_to_string(&buf)
        };
        let whole = shown(&mut model, false);
        assert!(!whole.contains("partial"), "{width}\n{whole}");
        let cut = shown(&mut model, true);
        assert!(cut.contains("partial snapshot"), "{width}\n{cut}");

        // A reload over the cut snapshot still offers its names.
        for deferred in [false, true] {
            let previous = std::mem::take(&mut model.completion.catalog).into_snapshot();
            model.completion.catalog = if deferred {
                crate::app::completion::CatalogStatus::Deferred {
                    reason: crate::postgres::session::CatalogueDeferral::Busy,
                    previous,
                }
            } else {
                crate::app::completion::CatalogStatus::Loading {
                    request: 2,
                    previous,
                }
            };
            let area = Rect::new(0, 0, width, 24);
            let mut buf = Buffer::empty(area);
            render_completion(&model, &presentation(ColorDepth::TrueColor), area, &mut buf);
            let text = buffer_to_string(&buf);
            let line = text
                .lines()
                .find_map(|line| line.split_once("partial snapshot 09:45"))
                .unwrap_or_else(|| panic!("{width}\n{text}"));
            assert!(!line.0.contains("shown"), "{width}\n{text}");
            assert_eq!(line.1.starts_with(", reloading"), !deferred, "{text}");
        }
    }
}

fn editor_click_model(text: &str, size: (u16, u16)) -> Model {
    let mut model = Model::new(100);
    model.size = size;
    model.focus = crate::app::model::Focus::Editor;
    model.sidebar_visible = false;
    model.editor.set_text(text);
    model.sync_active_buffer_from_editor();
    model
}

fn editor_mouse(model: &mut Model, kind: crate::app::message::MouseKind, x: u16, y: u16) {
    crate::app::update(
        model,
        crate::app::Message::Mouse {
            kind,
            column: x,
            row: y,
            modifiers: crate::app::message::MouseModifiers::default(),
            observed_at: None,
        },
    );
}

fn editor_click(model: &mut Model, x: u16, y: u16) {
    editor_mouse(
        model,
        crate::app::message::MouseKind::Down(crate::app::message::MouseButton::Left),
        x,
        y,
    );
    editor_mouse(
        model,
        crate::app::message::MouseKind::Up(crate::app::message::MouseButton::Left),
        x,
        y,
    );
}

fn editor_screen_lines(model: &Model) -> Vec<String> {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let mut buf = Buffer::empty(area);
    crate::ui::layout::render(model, &Keymap::new(), area, &mut buf);
    rendered_rows(&buf, area)
}

fn editor_text_rect(model: &Model) -> Rect {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let pane = crate::ui::layout::pane_geometry(model, area)
        .editor
        .expect("editor pane");
    super::primary_text_area(model, pane)
}

fn editor_visible_row_range(model: &Model) -> std::ops::Range<usize> {
    let rect = editor_text_rect(model);
    let height = usize::from(rect.height);
    let offset = model.editor.scroll_row(model.editor.line_count(), height);
    offset..offset + height.min(model.editor.line_count().saturating_sub(offset))
}

fn editor_col_offset(model: &Model) -> usize {
    let rect = editor_text_rect(model);
    let gutter = model.editor.line_count().to_string().len().max(2);
    let capacity = usize::from(rect.width).saturating_sub(gutter + 2);
    super::view::viewport(&model.editor, capacity).offset
}

#[test]
fn clicking_every_visible_row_and_column_in_scrolled_editor_keeps_viewport_still() {
    let lines: Vec<String> = (1..=45)
        .map(|n| {
            format!(
                "SELECT 'row_{n:02}' AS col_a, 'abcdefghijklmnopqrstuvwxyz_0123456789_{n:02}' AS col_b, 'tail_{n:02}';"
            )
        })
        .collect();
    let mut model = editor_click_model(&lines.join("\n"), (80, 26));
    // Scroll down to line 35 and right near the end of that wide line.
    model.editor.set_position(35, lines[34].len() + 1);
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let rect = editor_text_rect(&model);
    let gutter = model.editor.line_count().to_string().len().max(2);
    let text_x = rect.x + u16::try_from(gutter + 2).unwrap();
    let before_rows = editor_visible_row_range(&model);
    let before_col = editor_col_offset(&model);
    let before_screen = editor_screen_lines(&model);
    assert!(before_rows.start > 0, "editor must be scrolled down");
    assert!(before_col > 0, "editor must be scrolled right");

    let text_cols = (text_x..rect.right()).step_by(5).collect::<Vec<_>>();
    assert!(text_cols.len() > 5);
    for y in rect.y..rect.bottom() {
        for &x in &text_cols {
            let expected = crate::ui::widgets::region_at(&model, area, x, y);
            let Some(crate::ui::widgets::Region::EditorText {
                line: exp_line,
                column: exp_col,
            }) = expected
            else {
                panic!("expected EditorText at ({x}, {y}), got {expected:?}");
            };
            let mut clicked = model.clone();
            editor_click(&mut clicked, x, y);
            assert_eq!(
                clicked.editor.position(),
                (exp_line, exp_col),
                "caret missed ({x}, {y})"
            );
            assert_eq!(
                editor_visible_row_range(&clicked),
                before_rows,
                "click at ({x}, {y}) moved vertical scroll"
            );
            assert_eq!(
                editor_col_offset(&clicked),
                before_col,
                "click at ({x}, {y}) moved horizontal scroll"
            );
            // Only the caret highlight, statement marker and title coordinates may change;
            // every line number and visible SQL slice stays at the exact same coordinates.
            let after_screen = editor_screen_lines(&clicked);
            let num_end = usize::from(rect.x) + gutter + 1;
            let text_start = usize::from(text_x);
            let text_end = usize::from(rect.right());
            for row in rect.y..rect.bottom() {
                let row_idx = usize::from(row);
                let before_chars: Vec<char> = before_screen[row_idx].chars().collect();
                let after_chars: Vec<char> = after_screen[row_idx].chars().collect();
                assert_eq!(
                    &after_chars[usize::from(rect.x)..num_end],
                    &before_chars[usize::from(rect.x)..num_end],
                    "click at ({x}, {y}) changed line number on screen row {row}"
                );
                assert_eq!(
                    &after_chars[text_start..text_end],
                    &before_chars[text_start..text_end],
                    "click at ({x}, {y}) changed visible SQL on screen row {row}"
                );
            }
        }
    }
}

#[test]
fn clicking_outside_text_below_last_line_and_past_eol_behaves_sensibly() {
    // Part A: below last line focuses editor without moving caret or scrolling.
    let short_buf = "SELECT 1;\nSELECT 2;\nSELECT 3;";
    let mut model = editor_click_model(short_buf, (80, 26));
    model.editor.set_position(2, 5);
    model.focus = crate::app::model::Focus::Results;
    let rect = editor_text_rect(&model);
    let below_y = rect.y + 4;
    assert!(below_y < rect.bottom());
    editor_click(&mut model, rect.x + 6, below_y);
    assert_eq!(model.focus, crate::app::model::Focus::Editor);
    assert_eq!(model.editor.position(), (2, 5));
    assert_eq!(editor_visible_row_range(&model).start, 0);

    // Part B: past EOL on a shorter line whose end IS visible keeps both scrolls still.
    let mut lines: Vec<String> = (1..=30)
        .map(|n| format!("SELECT 'line_{n:02}_{}';", "x".repeat(80)))
        .collect();
    let target_line = 25;
    // With capacity ~50..60 on an 80-col pane, line 30 (~99 chars) scrolls right to ~40.
    // Give line 25 a length strictly past the left edge (~70 chars) yet shorter than line 30.
    lines[target_line - 1] = format!("SELECT '{}';", "m".repeat(60));
    lines[target_line - 2] = "SELECT 1;".to_owned();
    let mut model = editor_click_model(&lines.join("\n"), (80, 26));
    model.editor.set_position(30, lines[29].len() + 1);
    let rect = editor_text_rect(&model);
    let before_rows = editor_visible_row_range(&model);
    let before_col = editor_col_offset(&model);
    assert!(before_col > 20 && before_col < lines[target_line - 1].len());

    let y_medium = rect.y + u16::try_from(target_line - 1 - before_rows.start).unwrap();
    let past_eol_x = rect.right() - 2;
    editor_click(&mut model, past_eol_x, y_medium);
    assert_eq!(
        model.editor.position(),
        (target_line, lines[target_line - 1].len() + 1)
    );
    assert_eq!(editor_visible_row_range(&model), before_rows);
    assert_eq!(editor_col_offset(&model), before_col);

    // Part C: past EOL on a short line whose end is strictly left of offset releases
    // horizontal hold so the line is readable, while keeping vertical scroll still.
    let short_line = target_line - 1;
    let y_short = rect.y + u16::try_from(short_line - 1 - before_rows.start).unwrap();
    editor_click(&mut model, past_eol_x, y_short);
    assert_eq!(
        model.editor.position(),
        (short_line, lines[short_line - 1].len() + 1)
    );
    assert_eq!(editor_visible_row_range(&model), before_rows);
    assert_eq!(editor_col_offset(&model), 0);
}

#[test]
fn tab_switch_and_set_text_keep_or_reset_editor_viewport_holds() {
    let long_lines: Vec<String> = (1..=40)
        .map(|n| format!("SELECT {n:02}, '{}';", "a".repeat(90)))
        .collect();
    let mut model = editor_click_model(&long_lines.join("\n"), (80, 26));
    model.editor.set_position(38, long_lines[37].len() + 1);
    let rect = editor_text_rect(&model);
    let gutter = model.editor.line_count().to_string().len().max(2);
    let before_rows = editor_visible_row_range(&model);
    let before_col = editor_col_offset(&model);
    let click_x = rect.x + u16::try_from(gutter + 4).unwrap();
    let click_y = rect.y + 2;
    editor_click(&mut model, click_x, click_y);
    assert_eq!(editor_visible_row_range(&model), before_rows);
    assert_eq!(editor_col_offset(&model), before_col);

    // Switch to a second tab and back: Tab 1 keeps its pinned viewport.
    model.sync_active_buffer_from_editor();
    model
        .buffers
        .new_buffer(Some("two.sql".into()), Some("SELECT 2;".into()));
    model.sync_editor_from_active_buffer();
    assert_eq!(editor_visible_row_range(&model).start, 0);
    assert_eq!(editor_col_offset(&model), 0);

    model.buffers.switch_to(0);
    model.sync_editor_from_active_buffer();
    let tab_rows = editor_visible_row_range(&model);
    assert_eq!(editor_col_offset(&model), before_col);
    assert_ne!(tab_rows.start, 0);

    // Replacing text resets both holds.
    model.editor.set_text("SELECT 1;");
    assert_eq!(
        model.editor.window,
        crate::app::list_window::ListWindow::default()
    );
    assert_eq!(model.editor.held_column, None);
}

#[test]
fn mixed_editor_clicks_keys_wheel_and_resizes_keep_caret_visible() {
    use crate::app::{Action, Direction, Message, update};
    let count = 50usize;
    let lines: Vec<String> = (1..=count)
        .map(|n| format!("SELECT {n:02}, '{}';", "w".repeat(40 + (n % 5) * 18)))
        .collect();
    let mut model = editor_click_model(&lines.join("\n"), (80, 26));
    let mut seed = 19_u64;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below
    };

    for step in 0..400 {
        let before_rows = editor_visible_row_range(&model);
        let before_col = editor_col_offset(&model);
        let before_line = model.editor.position().0;
        let rect = editor_text_rect(&model);
        let gutter = model.editor.line_count().to_string().len().max(2);
        let text_x = rect.x + u16::try_from(gutter + 2).unwrap();
        let (is_horiz_arrow, allowed_row, allowed_col) = match random(14) {
            0..=2 => {
                let x = text_x + u16::try_from(random(usize::from(rect.right() - text_x))).unwrap();
                let y = rect.y + u16::try_from(random(usize::from(rect.height))).unwrap();
                let old_line = model.editor.position().0;
                editor_click(&mut model, x, y);
                let line_len = model.editor.line_text(model.editor.position().0).len();
                let col_limit = if line_len < before_col && model.editor.position().0 != old_line {
                    usize::MAX
                } else {
                    0
                };
                (false, 0, col_limit)
            }
            3 => {
                update(&mut model, Message::Action(Action::Move(Direction::Down)));
                (false, 1, usize::MAX)
            }
            4 => {
                update(&mut model, Message::Action(Action::Move(Direction::Up)));
                (false, 1, usize::MAX)
            }
            5 => {
                update(&mut model, Message::Action(Action::Move(Direction::Left)));
                (true, 1, 1)
            }
            6 => {
                update(&mut model, Message::Action(Action::Move(Direction::Right)));
                (true, 1, 1)
            }
            7 => {
                editor_mouse(
                    &mut model,
                    crate::app::message::MouseKind::ScrollDown,
                    text_x,
                    rect.y,
                );
                (false, 3, usize::MAX)
            }
            8 => {
                editor_mouse(
                    &mut model,
                    crate::app::message::MouseKind::ScrollUp,
                    text_x,
                    rect.y,
                );
                (false, 3, usize::MAX)
            }
            9 => {
                let dir = [Direction::Up, Direction::Down][random(2)];
                update(&mut model, Message::Action(Action::MovePage(dir)));
                (false, usize::from(rect.height), usize::MAX)
            }
            10 => {
                let act = [Action::MoveBufferStart, Action::MoveBufferEnd][random(2)].clone();
                update(&mut model, Message::Action(act));
                (false, count, usize::MAX)
            }
            11 => {
                let act = [Action::MoveLineStart, Action::MoveLineEnd][random(2)].clone();
                update(&mut model, Message::Action(act));
                (false, 0, usize::MAX)
            }
            12 => {
                let target = 1 + random(count);
                model.editor.jump_to_line(target);
                (false, count, usize::MAX)
            }
            _ => {
                let width = 60 + u16::try_from(random(50)).unwrap();
                let height = 18 + u16::try_from(random(18)).unwrap();
                update(&mut model, Message::Resized(width, height));
                (false, count, usize::MAX)
            }
        };

        let after_rows = editor_visible_row_range(&model);
        let after_col = editor_col_offset(&model);
        let after_rect = editor_text_rect(&model);
        let capacity = usize::from(after_rect.width).saturating_sub(gutter + 2);
        let (caret_line, _) = model.editor.position();
        let allowed_col = if is_horiz_arrow && caret_line != before_line {
            usize::MAX
        } else {
            allowed_col
        };
        let allowed_row = if is_horiz_arrow && caret_line == before_line {
            0
        } else {
            allowed_row
        };
        assert!(
            after_rows.contains(&(caret_line - 1)),
            "step {step}: line {caret_line} not in {after_rows:?}"
        );
        let vp = super::view::viewport(&model.editor, capacity);
        assert!(
            vp.caret_cell < capacity,
            "step {step}: caret_cell {} >= capacity {capacity}",
            vp.caret_cell
        );
        assert!(
            after_rows.start.abs_diff(before_rows.start) <= allowed_row,
            "step {step}: rows jumped from {before_rows:?} to {after_rows:?} (allowed {allowed_row})"
        );
        assert!(
            after_col.abs_diff(before_col) <= allowed_col,
            "step {step}: col jumped from {before_col} to {after_col} (allowed {allowed_col})"
        );
        assert!(
            after_rows.start == 0 || after_rows.len() == usize::from(after_rect.height).min(count),
            "step {step}: trailing blank rows in {after_rows:?}"
        );
    }
}

#[test]
fn typing_enter_and_arrows_after_click_scroll_normally_when_reaching_edge() {
    let lines: Vec<String> = (1..=30)
        .map(|n| format!("SELECT {n:02}, '{}';", "z".repeat(80)))
        .collect();
    let mut model = editor_click_model(&lines.join("\n"), (80, 22));
    model.editor.set_position(25, lines[24].len() + 1);
    let rect = editor_text_rect(&model);
    let gutter = model.editor.line_count().to_string().len().max(2);
    let before_rows = editor_visible_row_range(&model);
    let before_col = editor_col_offset(&model);
    assert!(before_rows.start > 0 && before_col > 0);

    // Click inside the visible middle (row 2 from top, cell 4 from left).
    editor_click(
        &mut model,
        rect.x + u16::try_from(gutter + 6).unwrap(),
        rect.y + 2,
    );
    assert_eq!(editor_visible_row_range(&model), before_rows);
    assert_eq!(editor_col_offset(&model), before_col);

    // Typing a character inserts without shifting the viewport.
    let before_pos = model.editor.position();
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Insert('Q')),
    );
    assert_eq!(model.editor.position(), (before_pos.0, before_pos.1 + 1));
    assert_eq!(editor_visible_row_range(&model), before_rows);
    assert_eq!(editor_col_offset(&model), before_col);

    // Enter splits the line without jumping vertically.
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Activate),
    );
    assert_eq!(model.editor.position().0, before_pos.0 + 1);
    assert_eq!(editor_visible_row_range(&model), before_rows);

    // Pressing Up past the top edge scrolls up to reveal the caret.
    for _ in 0..usize::from(rect.height) {
        crate::app::update(
            &mut model,
            crate::app::Message::Action(crate::app::Action::Move(crate::app::Direction::Up)),
        );
    }
    let after_up = editor_visible_row_range(&model);
    assert!(after_up.start < before_rows.start);
    assert!(after_up.contains(&(model.editor.position().0 - 1)));
}

#[test]
fn qa_crlf_undo_redo_and_split_drag_keep_editor_viewport_valid() {
    let text = (1..=40)
        .map(|i| format!("SELECT {i}, '{}';\r\n", "x".repeat(90)))
        .collect::<String>();
    let mut model = editor_click_model(&text, (80, 24));
    // Scroll down and right to the last line end.
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::MoveBufferEnd),
    );
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Move(crate::app::Direction::Up)),
    );
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::MoveLineEnd),
    );
    let rect = editor_text_rect(&model);
    let before_rows = editor_visible_row_range(&model);
    let before_col = editor_col_offset(&model);
    assert!(before_rows.start > 0);
    assert!(before_col > 0);

    // Click inside visible CRLF text keeps viewport still.
    editor_click(&mut model, rect.x + 2, rect.y + 1);
    assert_eq!(editor_visible_row_range(&model), before_rows);
    assert_eq!(editor_col_offset(&model), before_col);

    // Edit, undo, redo all keep the caret inside the visible window.
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Insert('Z')),
    );
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Undo),
    );
    let undo_rows = editor_visible_row_range(&model);
    assert!(undo_rows.contains(&(model.editor.position().0 - 1)));
    crate::app::update(
        &mut model,
        crate::app::Message::Action(crate::app::Action::Redo),
    );
    let redo_rows = editor_visible_row_range(&model);
    assert!(redo_rows.contains(&(model.editor.position().0 - 1)));

    // Shrinking the editor via vertical resize clears horizontal hold and keeps caret visible.
    crate::app::update(&mut model, crate::app::Message::Resized(60, 20));
    assert_eq!(model.editor.held_column, None);
    let resized_rows = editor_visible_row_range(&model);
    assert!(resized_rows.contains(&(model.editor.position().0 - 1)));

    // Horizontal split drag that shortens editor height still keeps caret visible.
    let geom = crate::ui::layout::pane_geometry(&model, Rect::new(0, 0, 60, 20));
    if let Some(editor_pane) = geom.editor {
        let border_y = editor_pane.bottom().saturating_sub(1);
        let border_x = editor_pane.x + 2;
        editor_mouse(
            &mut model,
            crate::app::message::MouseKind::Down(crate::app::message::MouseButton::Left),
            border_x,
            border_y,
        );
        editor_mouse(
            &mut model,
            crate::app::message::MouseKind::Drag(crate::app::message::MouseButton::Left),
            border_x,
            border_y.saturating_sub(3),
        );
        editor_mouse(
            &mut model,
            crate::app::message::MouseKind::Up(crate::app::message::MouseButton::Left),
            border_x,
            border_y.saturating_sub(3),
        );
        let dragged_rows = editor_visible_row_range(&model);
        assert!(dragged_rows.contains(&(model.editor.position().0 - 1)));
    }
}
