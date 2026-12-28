use super::{hairline_rule, highlighted_sql_spans, overlay_block_line};
use crate::app::discovery::KeymapSnapshot;
use crate::app::message::Action;
use crate::app::setup::{
    FontInstallStatus, SetupPhase, SetupState, SetupStep, density_label, glyph_mode_label,
    theme_selection_description, theme_selection_label,
};
use crate::config::{Density, GlyphMode};
use crate::query::value::{display_width, sanitize_for_display, truncate_to_width, wrap_to_width};
use crate::ui::glyphs::{GlyphTier, Glyphs, Icon};
use crate::ui::layout::{LayoutMode, OverlayAnchor, Presentation, layout_mode, overlay_box};
use crate::ui::theme::{Token, ValidatedThemes};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Widget, Wrap};

/// Interactive mouse target inside the Studio Preference Tuner overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetupHit {
    /// Step progress pill in the top rail.
    StepTab(SetupStep),
    /// Interactive option/button row on the active step.
    OptionRow(usize),
    /// Primary dismissal button on the skip-confirmation card.
    DoneSkipped,
    /// Re-open tuner button on the skip-confirmation card.
    ReopenTuner,
    /// Click inside modal background or outside modal box (swallowed cleanly).
    Consume,
}

#[derive(Debug, Clone)]
struct SetupGeometry {
    box_area: Rect,
    tabs_area: Rect,
    body_area: Rect,
    footer_area: Rect,
    step_pills: [(SetupStep, Rect); 4],
    rows: Vec<(usize, Rect)>,
    review_lines: Vec<String>,
    done_btn: Option<Rect>,
    reopen_btn: Option<Rect>,
}

struct SetupKeys {
    activate: Option<String>,
    dismiss: Option<String>,
    quit: Option<String>,
    steps: String,
    done: String,
    palette: String,
}

impl SetupKeys {
    fn new(snapshot: &KeymapSnapshot) -> Self {
        let fallback;
        let snapshot = if snapshot.is_empty() {
            fallback = crate::ui::Keymap::new().snapshot();
            &fallback
        } else {
            snapshot
        };
        let key = |action| {
            snapshot
                .bindings
                .iter()
                .find(|binding| binding.action == action)
                .map(|binding| sanitize_for_display(&binding.key))
        };
        let activate = key(Action::Activate);
        let dismiss = key(Action::Dismiss);
        let done = [activate.as_deref(), dismiss.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" / ");
        Self {
            activate,
            dismiss,
            quit: key(Action::Quit),
            steps: key(Action::FocusNext).map_or_else(|| "1-4".into(), |key| format!("{key}/1-4")),
            done,
            palette: key(Action::OpenPalette).unwrap_or_else(|| "Command Palette".into()),
        }
    }
}

fn in_rect(rect: Rect, column: u16, row: u16) -> bool {
    rect.width > 0
        && rect.height > 0
        && column >= rect.x
        && column < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

fn trunc(text: &str, max_width: usize, presentation: &Presentation) -> String {
    truncate_to_width(text, max_width, !presentation.glyphs.is_ascii())
}

fn step_pill_label(step: SetupStep, width: u16) -> String {
    if width < 45 {
        let label = if step == SetupStep::Ergonomics {
            "Input"
        } else {
            step.label()
        };
        format!("{} {label}", step.index() + 1)
    } else {
        format!(" {} {} ", step.index() + 1, step.label())
    }
}

fn compute_geometry(setup: &SetupState, area: Rect, presentation: &Presentation) -> SetupGeometry {
    let mut box_area = overlay_box(area, presentation, (78, 22), 6, OverlayAnchor::Center);
    let mut review_lines = Vec::new();
    if matches!(
        setup.phase,
        SetupPhase::Tuning {
            step: SetupStep::Review,
            ..
        }
    ) {
        let width = usize::from(box_area.width.saturating_sub(4));
        let path = sanitize_for_display(&setup.config_path.display().to_string());
        review_lines = wrap_to_width(&format!("File: {path}"), width);
        review_lines.extend(setup.toml_preview());
        // Reserve borders, tabs, rules, footer and one action row. Give up
        // outer margins before hiding a disclosure on a compact terminal.
        let required = u16::try_from(review_lines.len() + usize::from(setup.save_error.is_some()))
            .unwrap_or(u16::MAX)
            .saturating_add(7);
        box_area = overlay_box(
            area,
            presentation,
            (78, 22.max(required)),
            required,
            OverlayAnchor::Center,
        );
    }
    let inner = Rect {
        x: box_area.x.saturating_add(1),
        y: box_area.y.saturating_add(1),
        width: box_area.width.saturating_sub(2),
        height: box_area.height.saturating_sub(2),
    };
    let h_pad = u16::from(inner.width >= 10);
    let content = Rect {
        x: inner.x.saturating_add(h_pad),
        y: inner.y,
        width: inner.width.saturating_sub(h_pad.saturating_mul(2)),
        height: inner.height,
    };

    let tabs_area = Rect::new(content.x, content.y, content.width, content.height.min(1));
    let mut pill_x = tabs_area.x;
    let empty_pill = (SetupStep::Icons, Rect::default());
    let mut step_pills = [empty_pill; 4];
    for (idx, step) in SetupStep::ALL.into_iter().enumerate() {
        let label = step_pill_label(step, tabs_area.width);
        let w = u16::try_from(display_width(&label)).unwrap_or(10);
        let avail = tabs_area.right().saturating_sub(pill_x);
        let clamped_w = w.min(avail);
        step_pills[idx] = (
            step,
            Rect::new(pill_x, tabs_area.y, clamped_w, tabs_area.height),
        );
        pill_x = pill_x.saturating_add(clamped_w).saturating_add(1);
    }

    let (body_area, footer_area) = if content.height >= 5 {
        let body_y = content.y.saturating_add(2);
        let footer_y = content.bottom().saturating_sub(1);
        let body_h = footer_y.saturating_sub(body_y).saturating_sub(1);
        (
            Rect::new(content.x, body_y, content.width, body_h),
            Rect::new(content.x, footer_y, content.width, 1),
        )
    } else if content.height >= 2 {
        (
            Rect::new(
                content.x,
                content.y.saturating_add(1),
                content.width,
                content.height.saturating_sub(2),
            ),
            Rect::new(
                content.x,
                content.bottom().saturating_sub(1),
                content.width,
                1,
            ),
        )
    } else {
        (content, Rect::default())
    };

    let mut rows = Vec::new();
    let mut done_btn = None;
    let mut reopen_btn = None;

    match &setup.phase {
        SetupPhase::Tuning { step, row } if *step != SetupStep::Review && body_area.height < 5 => {
            // Keep the selected option reachable when the viewport fits only
            // one or two rows. Every visible row has the same mouse target.
            let visible = usize::from(body_area.height);
            let first = row.saturating_add(1).saturating_sub(visible);
            for (offset, index) in (first..setup.row_count(*step)).take(visible).enumerate() {
                rows.push((
                    index,
                    Rect::new(body_area.x, body_area.y + offset as u16, body_area.width, 1),
                ));
            }
        }
        SetupPhase::Tuning { step, row } => match step {
            SetupStep::Icons => {
                let specimen_rows: u16 = if body_area.height >= 11 {
                    4
                } else if body_area.height >= 8 {
                    2
                } else {
                    0
                };
                let opt_y = body_area.y.saturating_add(specimen_rows);
                for idx in 0..3 {
                    let y = opt_y.saturating_add(u16::try_from(idx).unwrap_or(0));
                    if y < body_area.bottom() {
                        rows.push((idx, Rect::new(body_area.x, y, body_area.width, 1)));
                    }
                }
                let btn_y = opt_y.saturating_add(4);
                if btn_y < body_area.bottom() {
                    rows.push((3, Rect::new(body_area.x, btn_y, body_area.width, 1)));
                }
            }
            SetupStep::Theme => {
                let list_width = if body_area.width >= 60 {
                    26
                } else {
                    body_area.width
                };
                let visible_rows = usize::from(body_area.height.saturating_sub(1)).max(1);
                let total = setup.theme_options().len();
                let scroll_offset = row.saturating_add(1).saturating_sub(visible_rows);
                let list_y = body_area.y.saturating_add(1);
                for screen_idx in 0..visible_rows {
                    let opt_idx = scroll_offset + screen_idx;
                    if opt_idx >= total {
                        break;
                    }
                    let y = list_y.saturating_add(u16::try_from(screen_idx).unwrap_or(0));
                    if y < body_area.bottom() {
                        rows.push((opt_idx, Rect::new(body_area.x, y, list_width, 1)));
                    }
                }
            }
            SetupStep::Ergonomics => {
                let stride: u16 = if body_area.height >= 10 { 3 } else { 1 };
                let start_y = body_area
                    .y
                    .saturating_add(u16::from(body_area.height >= 11));
                for idx in 0..3 {
                    let y = start_y
                        .saturating_add(u16::try_from(idx).unwrap_or(0).saturating_mul(stride));
                    if y < body_area.bottom() {
                        let row_h = if stride >= 3 { 2 } else { 1 }
                            .min(body_area.bottom().saturating_sub(y));
                        rows.push((idx, Rect::new(body_area.x, y, body_area.width, row_h)));
                    }
                }
            }
            SetupStep::Review => {
                let cta_y = body_area.bottom().saturating_sub(1);
                let required_rows =
                    review_lines.len() + usize::from(setup.save_error.is_some()) + 1;
                if !setup.saving
                    && required_rows <= usize::from(body_area.height)
                    && review_lines
                        .iter()
                        .all(|line| display_width(line) <= usize::from(body_area.width))
                {
                    let save_w = if body_area.width < 52 { 10 } else { 22 };
                    let skip_x = body_area.x.saturating_add(save_w).saturating_add(2);
                    let skip_w = body_area.right().saturating_sub(skip_x);
                    rows.push((0, Rect::new(body_area.x, cta_y, save_w, 1)));
                    if skip_w > 0 {
                        rows.push((1, Rect::new(skip_x, cta_y, skip_w, 1)));
                    }
                }
            }
        },
        SetupPhase::SkippedSaved { .. } => {
            if !setup.saving && body_area.height >= 2 {
                let cta_y = body_area.bottom().saturating_sub(1);
                let done_w = if body_area.width < 52 { 13 } else { 27 };
                let reopen_x = body_area.x.saturating_add(done_w).saturating_add(2);
                let reopen_w = body_area.right().saturating_sub(reopen_x);
                done_btn = Some(Rect::new(body_area.x, cta_y, done_w, 1));
                if reopen_w > 0 {
                    reopen_btn = Some(Rect::new(reopen_x, cta_y, reopen_w, 1));
                }
            }
        }
    }

    SetupGeometry {
        box_area,
        tabs_area,
        body_area,
        footer_area,
        step_pills,
        rows,
        review_lines,
        done_btn,
        reopen_btn,
    }
}

/// True when the Review step can show the complete destination and patch above Save.
#[must_use]
pub(crate) fn review_can_save(setup: &SetupState, presentation: &Presentation, area: Rect) -> bool {
    layout_mode(area) != LayoutMode::TooSmall
        && matches!(
            setup.phase,
            SetupPhase::Tuning {
                step: SetupStep::Review,
                ..
            }
        )
        && compute_geometry(setup, area, presentation)
            .rows
            .iter()
            .any(|(row, _)| *row == 0)
}

/// The wheel moves a tuning selection only inside the visible tuning body.
#[must_use]
pub(crate) fn can_scroll(
    setup: &SetupState,
    presentation: &Presentation,
    area: Rect,
    column: u16,
    row: u16,
) -> bool {
    !setup.saving
        && matches!(setup.phase, SetupPhase::Tuning { .. })
        && layout_mode(area) != LayoutMode::TooSmall
        && in_rect(
            compute_geometry(setup, area, presentation).body_area,
            column,
            row,
        )
}

/// Resolves a terminal click cell inside the Studio Preference Tuner.
#[must_use]
pub(crate) fn hit_test(
    setup: &SetupState,
    presentation: &Presentation,
    area: Rect,
    column: u16,
    row: u16,
) -> SetupHit {
    if setup.saving || layout_mode(area) == LayoutMode::TooSmall {
        return SetupHit::Consume;
    }
    let geom = compute_geometry(setup, area, presentation);
    if !in_rect(geom.box_area, column, row) {
        return SetupHit::Consume;
    }
    if matches!(setup.phase, SetupPhase::Tuning { .. }) {
        for (step, rect) in geom.step_pills {
            if in_rect(rect, column, row) {
                return SetupHit::StepTab(step);
            }
        }
        for (idx, rect) in geom.rows {
            if in_rect(rect, column, row) {
                return SetupHit::OptionRow(idx);
            }
        }
    } else {
        if geom.done_btn.is_some_and(|rect| in_rect(rect, column, row)) {
            return SetupHit::DoneSkipped;
        }
        if geom
            .reopen_btn
            .is_some_and(|rect| in_rect(rect, column, row))
        {
            return SetupHit::ReopenTuner;
        }
    }
    SetupHit::Consume
}

/// Renders the centered floating Studio Preference Tuner overlay.
pub(crate) fn render_setup(
    setup: &SetupState,
    catalog: &ValidatedThemes,
    keymap: &KeymapSnapshot,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    if layout_mode(area) == LayoutMode::TooSmall {
        return;
    }
    let geom = compute_geometry(setup, area, presentation);
    if geom.box_area.width < 12 || geom.box_area.height < 6 {
        return;
    }
    let keys = SetupKeys::new(keymap);

    Clear.render(geom.box_area, buf);

    let subtitle = match &setup.phase {
        SetupPhase::SkippedSaved { .. } => "Default preferences",
        SetupPhase::Tuning { .. } if setup.saving => "Saving preferences",
        SetupPhase::Tuning { .. } if setup.first_run => "First-run studio setup",
        SetupPhase::Tuning { .. } => "Preferences",
    };
    let theme = &presentation.theme;
    let title = Line::from(vec![
        Span::styled(
            format!("{}Tune Ignatius", presentation.icon(Icon::Brand)),
            theme.style(Token::Focus).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  {subtitle}"), theme.style(Token::Muted)),
    ]);
    overlay_block_line(title, presentation).render(geom.box_area, buf);

    if matches!(setup.phase, SetupPhase::Tuning { .. }) {
        render_step_pills(setup, presentation, &geom, buf);
    } else {
        render_skipped_header(setup, presentation, geom.tabs_area, buf);
    }

    if geom.body_area.y > geom.tabs_area.bottom() {
        let rule_y = geom.tabs_area.bottom();
        render_rule(
            Rect::new(geom.tabs_area.x, rule_y, geom.tabs_area.width, 1),
            presentation,
            buf,
        );
    }

    match &setup.phase {
        SetupPhase::Tuning { step, row } => match step {
            SetupStep::Icons => render_step_icons(setup, *row, presentation, &geom, buf),
            SetupStep::Theme => render_step_theme(setup, *row, catalog, presentation, &geom, buf),
            SetupStep::Ergonomics => render_step_ergonomics(setup, *row, presentation, &geom, buf),
            SetupStep::Review => render_step_review(setup, *row, &keys, presentation, &geom, buf),
        },
        SetupPhase::SkippedSaved { path, error } => {
            render_skipped_saved(
                setup,
                path,
                error.as_deref(),
                &keys,
                presentation,
                &geom,
                buf,
            );
        }
    }

    if geom.footer_area.height > 0 {
        let rule_y = geom.footer_area.y.saturating_sub(1);
        if rule_y >= geom.body_area.bottom() {
            render_rule(
                Rect::new(geom.footer_area.x, rule_y, geom.footer_area.width, 1),
                presentation,
                buf,
            );
        }
        render_footer_rail(setup, &keys, presentation, &geom, buf);
    }
}

fn render_rule(area: Rect, presentation: &Presentation, buf: &mut Buffer) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let ch = hairline_rule(presentation);
    let line = Line::from(Span::styled(
        ch.repeat(usize::from(area.width)),
        presentation.theme.style(Token::Border),
    ));
    Paragraph::new(line).render(area, buf);
}

fn render_step_pills(
    setup: &SetupState,
    presentation: &Presentation,
    geom: &SetupGeometry,
    buf: &mut Buffer,
) {
    let active_step = match setup.phase {
        SetupPhase::Tuning { step, .. } => step,
        SetupPhase::SkippedSaved { .. } => SetupStep::Review,
    };
    let theme = &presentation.theme;
    for (step, rect) in geom.step_pills {
        if rect.width == 0 {
            continue;
        }
        let style = if step == active_step {
            theme.active_tab(Token::Focus)
        } else {
            theme.recessed_pill(Token::Muted)
        };
        let label = trunc(
            &step_pill_label(step, geom.tabs_area.width),
            usize::from(rect.width),
            presentation,
        );
        Paragraph::new(Line::from(Span::styled(label, style))).render(rect, buf);
    }
}

fn render_skipped_header(
    setup: &SetupState,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let theme = &presentation.theme;
    let (label, token) = if setup.saving {
        (" Saving defaults... ", Token::Info)
    } else if matches!(setup.phase, SetupPhase::SkippedSaved { error: Some(_), .. }) {
        (" Could not save defaults ", Token::Danger)
    } else {
        (" Defaults saved ", Token::Success)
    };
    let line = Line::from(Span::styled(label, theme.capsule(token)));
    Paragraph::new(line).render(area, buf);
}

fn render_step_icons(
    setup: &SetupState,
    focused_row: usize,
    presentation: &Presentation,
    geom: &SetupGeometry,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let body = geom.body_area;
    if body.height == 0 || body.width == 0 {
        return;
    }

    if presentation.glyphs.is_ascii() && body.height >= 8 {
        let mut specimen = vec![Line::from("ASCII preview: DB | Schema | Table | Editor")];
        if body.height >= 11 {
            specimen.push(Line::from("Unicode uses geometric symbols."));
            specimen.push(Line::from(
                "Nerd Font icons need a compatible terminal font.",
            ));
        }
        Paragraph::new(specimen)
            .style(
                theme
                    .surface(Token::SurfaceAlt)
                    .patch(theme.style(Token::Text)),
            )
            .render(Rect::new(body.x, body.y, body.width, 3), buf);
    } else if body.height >= 11 {
        let nerd = Glyphs::new(GlyphTier::Nerd);
        let unicode = Glyphs::new(GlyphTier::Unicode);
        let card = Rect::new(body.x, body.y, body.width, 3);
        let nerd_sample = format!(
            "{}Brand  {}DB  {}Schema  {}Table  {}Editor",
            nerd.prefix(Icon::Brand),
            nerd.prefix(Icon::Database),
            nerd.prefix(Icon::Schema),
            nerd.prefix(Icon::Table),
            nerd.prefix(Icon::Editor),
        );
        let unicode_sample = format!(
            "{}Brand  {}DB  {}Schema  {}Table  {}Editor",
            unicode.prefix(Icon::Brand),
            unicode.prefix(Icon::Database),
            unicode.prefix(Icon::Schema),
            unicode.prefix(Icon::Table),
            unicode.prefix(Icon::Editor),
        );
        let lines = vec![
            Line::from(Span::styled(
                "Visual check - can your terminal font draw the top icon row cleanly?",
                theme.style(Token::Text),
            )),
            Line::from(vec![
                Span::styled(" Nerd Font: ", theme.style(Token::Header)),
                Span::styled(nerd_sample, theme.style(Token::Focus)),
            ]),
            Line::from(vec![
                Span::styled(" Unicode:   ", theme.style(Token::Muted)),
                Span::styled(unicode_sample, theme.style(Token::Info)),
            ]),
        ];
        Paragraph::new(lines)
            .style(theme.surface(Token::SurfaceAlt))
            .render(card, buf);
    } else if body.height >= 8 {
        let nerd = Glyphs::new(GlyphTier::Nerd);
        let sample = format!(
            "Specimen: {}DB  {}Schema  {}Table  {}Editor",
            nerd.prefix(Icon::Database),
            nerd.prefix(Icon::Schema),
            nerd.prefix(Icon::Table),
            nerd.prefix(Icon::Editor),
        );
        Paragraph::new(Line::from(Span::styled(sample, theme.style(Token::Focus))))
            .style(theme.surface(Token::SurfaceAlt))
            .render(Rect::new(body.x, body.y, body.width, 1), buf);
    }

    let modes = [
        (
            GlyphMode::NerdFont,
            "Nerd Font",
            "icons for terminals with a compatible font",
        ),
        (
            GlyphMode::Auto,
            if setup.glyph_mode == GlyphMode::Unicode {
                "Unicode"
            } else {
                "Automatic"
            },
            if setup.glyph_mode == GlyphMode::Unicode {
                "geometric symbols and rounded borders"
            } else {
                "Unicode or ASCII to suit the terminal"
            },
        ),
        (
            GlyphMode::Ascii,
            "ASCII",
            "plain 7-bit characters (+, -, |) for minimal terminals and logs",
        ),
    ];

    for (idx, rect) in &geom.rows {
        if *idx < 3 {
            let (mode, label, desc) = modes[*idx];
            let selected = match mode {
                GlyphMode::NerdFont => setup.glyph_mode == GlyphMode::NerdFont,
                GlyphMode::Auto => matches!(setup.glyph_mode, GlyphMode::Auto | GlyphMode::Unicode),
                GlyphMode::Ascii => setup.glyph_mode == GlyphMode::Ascii,
                GlyphMode::Unicode => setup.glyph_mode == GlyphMode::Unicode,
            };
            let focused = focused_row == *idx;
            render_radio_row(label, desc, selected, focused, presentation, *rect, buf);
        } else if *idx == 3 {
            let focused = focused_row == 3;
            let (badge, badge_style, note) = match &setup.font_install {
                FontInstallStatus::Idle {
                    installed_path: None,
                } => (
                    " Install Nerd Font Symbols (offline, 2.5 MB) ",
                    if focused {
                        theme.capsule(Token::Focus)
                    } else {
                        theme.keycap(Token::Info)
                    },
                    " [i]",
                ),
                FontInstallStatus::Idle {
                    installed_path: Some(_),
                } => (
                    " Reinstall / Verify Nerd Font Symbols (offline) ",
                    if focused {
                        theme.capsule(Token::Success)
                    } else {
                        theme.keycap(Token::Success)
                    },
                    " already in user fonts [i]",
                ),
                FontInstallStatus::Installing => (
                    " Installing SymbolsNerdFontMono-Regular.ttf... ",
                    theme.capsule(Token::Info),
                    "",
                ),
                FontInstallStatus::Installed {
                    already_present: false,
                    ..
                } => (
                    " Installed Nerd Font Symbols ",
                    theme.capsule(Token::Success),
                    " select Nerd Font to use its icons",
                ),
                FontInstallStatus::Installed {
                    already_present: true,
                    ..
                } => (
                    " Nerd Font Symbols ready on disk ",
                    theme.capsule(Token::Success),
                    " reload terminal if boxes remain",
                ),
                FontInstallStatus::Failed(_) => (
                    " Retry Install Nerd Font Symbols (offline) ",
                    theme.capsule(Token::Danger),
                    " [i]",
                ),
            };
            let lead = if focused { "> " } else { "  " };
            let line = Line::from(vec![
                Span::styled(lead, theme.style(Token::Focus).add_modifier(Modifier::BOLD)),
                Span::styled(badge, badge_style),
                Span::styled(note, theme.style(Token::Muted)),
            ]);
            Paragraph::new(line).render(*rect, buf);

            let status_y = rect.bottom();
            if status_y < body.bottom() {
                let status_rect = Rect::new(body.x, status_y, body.width, 1);
                let status_line = match &setup.font_install {
                    FontInstallStatus::Installed {
                        path, restart_hint, ..
                    } => Line::from(vec![
                        Span::styled("  Saved: ", theme.style(Token::Success)),
                        Span::styled(
                            trunc(
                                &sanitize_for_display(&format!(
                                    "{} - {}",
                                    path.display(),
                                    restart_hint
                                )),
                                usize::from(body.width.saturating_sub(9)),
                                presentation,
                            ),
                            theme.style(Token::Text),
                        ),
                    ]),
                    FontInstallStatus::Failed(reason) => Line::from(vec![
                        Span::styled("  Error: ", theme.style(Token::Danger)),
                        Span::styled(
                            trunc(
                                &sanitize_for_display(reason),
                                usize::from(body.width.saturating_sub(9)),
                                presentation,
                            ),
                            theme.style(Token::Text),
                        ),
                    ]),
                    FontInstallStatus::Idle {
                        installed_path: Some(path),
                    } => Line::from(Span::styled(
                        trunc(
                            &sanitize_for_display(&format!("  Found: {}", path.display())),
                            usize::from(body.width),
                            presentation,
                        ),
                        theme.style(Token::Muted),
                    )),
                    FontInstallStatus::Idle {
                        installed_path: None,
                    } => Line::from(Span::styled(
                        "  Installation keeps your selected icon mode.",
                        theme.style(Token::Muted),
                    )),
                    FontInstallStatus::Installing => Line::from(Span::styled(
                        "  Installing locally. Your icon mode stays selected.",
                        theme.style(Token::Muted),
                    )),
                };
                Paragraph::new(status_line).render(status_rect, buf);
            }
        }
    }
}

fn render_radio_row(
    label: &str,
    desc: &str,
    selected: bool,
    focused: bool,
    presentation: &Presentation,
    rect: Rect,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let marker = if presentation.glyphs.is_ascii() {
        if selected { "(*)" } else { "( )" }
    } else if selected {
        "\u{25c9}" // ◉
    } else {
        "\u{25cb}" // ○
    };
    let pointer = if focused { "> " } else { "  " };
    let label_style = if selected || focused {
        theme.style(Token::Focus).add_modifier(Modifier::BOLD)
    } else {
        theme.style(Token::Text)
    };
    let prefix = format!("{pointer}{marker} {label:<15} ");
    let prefix_w = display_width(&prefix);
    let desc_budget = usize::from(rect.width).saturating_sub(prefix_w);
    let line = Line::from(vec![
        Span::styled(pointer, theme.style(Token::Focus)),
        Span::styled(
            format!("{marker} "),
            theme.style(if selected {
                Token::Success
            } else {
                Token::Muted
            }),
        ),
        Span::styled(format!("{label:<15} "), label_style),
        Span::styled(
            trunc(desc, desc_budget, presentation),
            theme.style(Token::Muted),
        ),
    ]);
    let row_style = if focused {
        theme.surface(Token::SurfaceAlt)
    } else {
        theme.surface(Token::SurfaceOverlay)
    };
    Paragraph::new(line).style(row_style).render(rect, buf);
}

fn render_step_theme(
    setup: &SetupState,
    focused_row: usize,
    catalog: &ValidatedThemes,
    presentation: &Presentation,
    geom: &SetupGeometry,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let body = geom.body_area;
    if body.height == 0 || body.width == 0 {
        return;
    }

    let options = setup.theme_options();
    if body.height >= 5 {
        Paragraph::new(Line::from(Span::styled(
            "Choose a palette to preview it in the workbench.",
            theme.style(Token::Text),
        )))
        .render(Rect::new(body.x, body.y, body.width, 1), buf);
    }

    for (idx, rect) in &geom.rows {
        let Some(selection) = options.get(*idx).copied() else {
            continue;
        };
        let (title, _) = theme_selection_description(selection);
        let active = setup.theme == selection;
        let focused = focused_row == *idx;
        let marker = if active {
            if presentation.glyphs.is_ascii() {
                "*"
            } else {
                "\u{25cf}"
            }
        } else {
            " "
        };
        let pointer = if focused { ">" } else { " " };
        let text = trunc(
            &format!("{pointer} {marker} {title}"),
            usize::from(rect.width),
            presentation,
        );
        let style = if focused {
            theme.active_tab(Token::Focus)
        } else if active {
            theme.style(Token::Focus)
        } else {
            theme.style(Token::Text)
        };
        Paragraph::new(Line::from(Span::styled(text, style))).render(*rect, buf);
    }

    if body.width >= 60 && body.height >= 5 {
        let swatch_x = body.x.saturating_add(28);
        let swatch_w = body.right().saturating_sub(swatch_x);
        if swatch_w >= 24 {
            let swatch_rect = Rect::new(
                swatch_x,
                body.y.saturating_add(1),
                swatch_w,
                body.height.saturating_sub(1),
            );
            let preview_theme = catalog
                .theme_for_selection(setup.theme, theme)
                .unwrap_or_else(|| theme.clone());
            let (name, desc) = theme_selection_description(setup.theme);
            let sql_spans = highlighted_sql_spans(
                "SELECT id, amount, NULL FROM orders WHERE env = 'prod';",
                &preview_theme,
                false,
            );
            let mut swatch_lines = vec![
                Line::from(Span::styled(
                    trunc(name, usize::from(swatch_w.saturating_sub(2)), presentation),
                    preview_theme
                        .style(Token::Header)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    trunc(desc, usize::from(swatch_w.saturating_sub(2)), presentation),
                    preview_theme.style(Token::Muted),
                )),
                Line::from(""),
                Line::from(sql_spans),
                Line::from(""),
                Line::from(vec![
                    Span::styled(
                        " PROD ",
                        preview_theme.capsule(Token::EnvironmentProduction),
                    ),
                    Span::raw(" "),
                    Span::styled(" READ/WRITE ", preview_theme.capsule(Token::Success)),
                    Span::raw(" "),
                    Span::styled(" NULL ", preview_theme.style(Token::NullValue)),
                ]),
            ];
            let block = ratatui::widgets::Block::bordered()
                .border_set(presentation.glyphs.borders(true))
                .border_style(preview_theme.style(Token::Focus))
                .style(preview_theme.surface(Token::SurfacePane))
                .title(Line::from(Span::styled(
                    " Live Swatch ",
                    preview_theme.style(Token::Focus),
                )));
            if swatch_rect.height < 8 {
                swatch_lines.truncate(usize::from(swatch_rect.height.saturating_sub(2)).max(1));
            }
            Paragraph::new(swatch_lines)
                .wrap(Wrap { trim: true })
                .block(block)
                .render(swatch_rect, buf);
        }
    }
}

fn render_step_ergonomics(
    setup: &SetupState,
    focused_row: usize,
    presentation: &Presentation,
    geom: &SetupGeometry,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let body = geom.body_area;
    if body.height == 0 || body.width == 0 {
        return;
    }
    if body.height >= 11 {
        Paragraph::new(Line::from(Span::styled(
            "Press Space or Left/Right to toggle each setting live:",
            theme.style(Token::Text),
        )))
        .render(Rect::new(body.x, body.y, body.width, 1), buf);
    }

    let items = [
        (
            if body.width < 52 {
                "Density"
            } else {
                "Layout density"
            },
            ("Comfortable", "Compact"),
            setup.density == Density::Comfortable,
            "Comfortable gives status pills and panes breathing room; Compact shows more rows.",
        ),
        (
            if body.width < 52 {
                "Mouse"
            } else {
                "Mouse reporting"
            },
            ("On", "Off"),
            setup.mouse,
            "Click panes, tabs, splits, and buttons. Hold Shift for native terminal selection.",
        ),
        (
            if body.width < 52 {
                "Motion"
            } else {
                "Interface motion"
            },
            ("Smooth", "Reduced"),
            !setup.reduced_motion,
            "Smooth sweeps theme curtains and spinners cleanly; Reduced keeps everything static.",
        ),
    ];

    for (idx, rect) in &geom.rows {
        let Some((title, (left_lbl, right_lbl), first_active, hint)) = items.get(*idx) else {
            continue;
        };
        let focused = focused_row == *idx;
        let pointer = if focused { "> " } else { "  " };
        let pill_a = if *first_active {
            theme.active_tab(Token::Focus)
        } else {
            theme.recessed_pill(Token::Muted)
        };
        let pill_b = if !*first_active {
            theme.active_tab(Token::Focus)
        } else {
            theme.recessed_pill(Token::Muted)
        };
        let left_marker = if *first_active { "*" } else { " " };
        let right_marker = if *first_active { " " } else { "*" };
        let line1 = Line::from(vec![
            Span::styled(pointer, theme.style(Token::Focus)),
            Span::styled(
                format!("{title} "),
                if focused {
                    theme.style(Token::Focus).add_modifier(Modifier::BOLD)
                } else {
                    theme.style(Token::Text)
                },
            ),
            Span::styled(format!("{left_marker}{left_lbl}"), pill_a),
            Span::raw(" "),
            Span::styled(format!("{right_marker}{right_lbl}"), pill_b),
        ]);
        let mut lines = vec![line1];
        if rect.height >= 2 {
            lines.push(Line::from(Span::styled(
                trunc(
                    &format!("    {hint}"),
                    usize::from(rect.width),
                    presentation,
                ),
                theme.style(Token::Muted),
            )));
        }
        let bg = if focused {
            theme.surface(Token::SurfaceAlt)
        } else {
            theme.surface(Token::SurfaceOverlay)
        };
        Paragraph::new(lines).style(bg).render(*rect, buf);
    }
}

fn render_step_review(
    setup: &SetupState,
    focused_row: usize,
    keys: &SetupKeys,
    presentation: &Presentation,
    geom: &SetupGeometry,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let body = geom.body_area;
    if body.height == 0 || body.width == 0 {
        return;
    }

    if setup.saving {
        Paragraph::new("Saving preferences...")
            .style(theme.style(Token::Info))
            .render(body, buf);
        return;
    }
    let has_save = !geom.rows.is_empty();
    let mut lines = Vec::new();
    if !has_save {
        lines.push(Line::from(Span::styled(
            "Resize to review and save.",
            theme.style(Token::Info),
        )));
    }
    if let Some(error) = &setup.save_error {
        lines.push(Line::from(Span::styled(
            trunc(
                &format!("Save failed: {}", sanitize_for_display(error)),
                usize::from(body.width),
                presentation,
            ),
            theme.style(Token::Danger),
        )));
    }
    for row in &geom.review_lines {
        lines.push(Line::from(Span::styled(
            row.as_str(),
            theme.style(Token::Text),
        )));
    }
    let summary = Rect::new(
        body.x,
        body.y,
        body.width,
        body.height.saturating_sub(u16::from(has_save)),
    );
    Paragraph::new(lines).render(summary, buf);

    for (idx, rect) in &geom.rows {
        let focused = focused_row == *idx;
        if *idx == 0 {
            let label = if body.width < 52 {
                "Save"
            } else {
                "Save & launch"
            };
            let style = if focused {
                theme.capsule(Token::Focus)
            } else {
                theme.active_tab(Token::Focus)
            };
            Paragraph::new(Line::from(Span::styled(
                button_label(label, keys.activate.as_deref(), *rect, presentation),
                style,
            )))
            .render(*rect, buf);
        } else {
            let label = match (setup.first_run, body.width < 52) {
                (true, true) => "Skip defaults",
                (true, false) => "Skip & write defaults",
                (false, true) => "Cancel",
                (false, false) => "Cancel without saving",
            };
            let style = if focused {
                theme.capsule(Token::Info)
            } else {
                theme.keycap(Token::Muted)
            };
            Paragraph::new(Line::from(Span::styled(
                button_label(label, keys.dismiss.as_deref(), *rect, presentation),
                style,
            )))
            .render(*rect, buf);
        }
    }
}

fn button_label(label: &str, key: Option<&str>, area: Rect, presentation: &Presentation) -> String {
    let width = usize::from(area.width);
    if let Some(key) = key.filter(|key| !key.is_empty()) {
        let label_with_key = format!(" {key}  {label}");
        if display_width(&label_with_key) <= width {
            return label_with_key;
        }
    }
    trunc(&format!(" {label} "), width, presentation)
}

fn render_skipped_saved(
    setup: &SetupState,
    path: &std::path::Path,
    error: Option<&str>,
    keys: &SetupKeys,
    presentation: &Presentation,
    geom: &SetupGeometry,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let body = geom.body_area;
    if body.height == 0 || body.width == 0 {
        return;
    }

    let path_str = sanitize_for_display(&path.display().to_string());
    let mut lines = Vec::new();
    if setup.saving {
        lines.push(Line::from(Span::styled(
            format!("Writing {path_str}"),
            theme.style(Token::Text),
        )));
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .render(body, buf);
        return;
    }
    if let Some(err) = error {
        lines.push(Line::from(Span::styled(
            sanitize_for_display(err),
            theme.style(Token::Danger),
        )));
        lines.push(Line::from(Span::styled(
            "Built-in defaults apply for this session.",
            theme.style(Token::Text),
        )));
    } else {
        let defaults = crate::app::setup::UiPreferencesPatch::defaults();
        lines.push(Line::from(Span::styled(
            format!("File: {path_str}"),
            theme.style(Token::Info),
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "Theme {} | Icons {} | Density {} | Mouse {}",
                theme_selection_label(defaults.theme),
                glyph_mode_label(defaults.glyphs),
                density_label(defaults.density),
                if defaults.mouse { "on" } else { "off" }
            ),
            theme.style(Token::Text),
        )));
    }
    lines.push(Line::from(vec![
        Span::styled("Later: ", theme.style(Token::Text)),
        Span::styled(keys.palette.as_str(), theme.keycap(Token::Focus)),
        Span::styled(" -> Tune preferences", theme.style(Token::Text)),
    ]));
    lines.push(Line::from(Span::styled(
        "Shell: ignatius setup",
        theme.style(Token::Info),
    )));
    if error.is_some() {
        lines.push(Line::from(Span::styled(
            format!("File: {path_str}"),
            theme.style(Token::Info),
        )));
    }
    let summary_h = body
        .height
        .saturating_sub(u16::from(geom.done_btn.is_some()));
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .render(Rect::new(body.x, body.y, body.width, summary_h), buf);

    if let Some(rect) = geom.done_btn {
        let (label, key) = if body.width < 52 {
            ("Done", keys.activate.as_deref())
        } else {
            ("Start working", Some(keys.done.as_str()))
        };
        Paragraph::new(Line::from(Span::styled(
            button_label(label, key, rect, presentation),
            theme.capsule(Token::Focus),
        )))
        .render(rect, buf);
    }
    if let Some(rect) = geom.reopen_btn {
        Paragraph::new(Line::from(Span::styled(
            trunc(" R  Re-open tuner ", usize::from(rect.width), presentation),
            theme.keycap(Token::Info),
        )))
        .render(rect, buf);
    }
}

fn render_footer_rail(
    setup: &SetupState,
    keys: &SetupKeys,
    presentation: &Presentation,
    geom: &SetupGeometry,
    buf: &mut Buffer,
) {
    let area = geom.footer_area;
    let theme = &presentation.theme;
    let mut spans = Vec::new();
    let mut remaining = usize::from(area.width);
    let mut hint = |key: Option<&str>, action: &'static str, token| {
        let Some(key) = key.filter(|key| !key.is_empty()) else {
            return;
        };
        let width = display_width(key) + display_width(action) + 4;
        if width <= remaining {
            spans.push(Span::styled(format!(" {key} "), theme.keycap(token)));
            spans.push(Span::styled(
                format!("{action}  "),
                theme.style(Token::Text),
            ));
            remaining -= width;
        }
    };
    let review_buttons_visible = !setup.saving
        && matches!(
            setup.phase,
            SetupPhase::Tuning {
                step: SetupStep::Review,
                ..
            }
        )
        && !geom.rows.is_empty();
    // On Step 4, the action buttons right above already show Enter/Esc and the
    // workbench footer rail shows Esc/Quit, so keep the modal footer rail quiet
    // and focused on navigation rather than repeating those actions.
    if !review_buttons_visible {
        hint(keys.quit.as_deref(), "Quit", Token::Muted);
    }
    if !setup.saving {
        match setup.phase {
            SetupPhase::Tuning { step, row } => {
                if review_buttons_visible {
                    hint(Some(&keys.steps), "Step", Token::Focus);
                    hint(Some("Up/Down"), "Select", Token::Focus);
                } else {
                    let dismiss = match (setup.first_run, area.width < 66) {
                        (true, true) => "Skip defaults",
                        (true, false) => "Skip & write defaults",
                        (false, _) => "Cancel",
                    };
                    hint(keys.dismiss.as_deref(), dismiss, Token::Muted);
                    let activate = match step {
                        SetupStep::Review if row == 0 => "Save",
                        SetupStep::Review => dismiss,
                        SetupStep::Icons if row == 3 => "Install font",
                        _ => "Next",
                    };
                    if step != SetupStep::Review || !geom.rows.is_empty() {
                        hint(keys.activate.as_deref(), activate, Token::Focus);
                    }
                    hint(Some(&keys.steps), "Step", Token::Focus);
                    if step != SetupStep::Review {
                        hint(Some("Up/Down"), "Select", Token::Focus);
                    }
                    match step {
                        SetupStep::Icons => hint(Some("i"), "Install font", Token::Info),
                        SetupStep::Ergonomics => hint(Some("Space"), "Toggle", Token::Info),
                        SetupStep::Theme | SetupStep::Review => {}
                    }
                }
            }
            SetupPhase::SkippedSaved { .. } => {
                hint(Some(&keys.done), "Start working", Token::Focus);
                hint(Some("R"), "Re-open tuner", Token::Info);
            }
        }
    }
    Paragraph::new(Line::from(spans)).render(area, buf);
}

#[cfg(test)]
mod tests;
