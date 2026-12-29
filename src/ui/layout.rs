//! Drawing the full-screen interface.
//!
//! Rendering is a pure function of the model: same model, same pixels. Nothing
//! here reads a clock, a file, or a connection. Even the animated indicators are
//! pure, because the frame counter and the elapsed time arrive in the model.
//!
//! Four rules shape every decision below:
//!
//! - Every state that colour or an icon expresses is also written in words, so
//!   the interface survives `NO_COLOR`, an ASCII terminal, a font without icons,
//!   and colour-blind vision. Decoration is added on top of a readable screen,
//!   never in place of one.
//! - A narrow terminal gets a deliberately different layout, not a clipped one.
//! - Nothing from the database is drawn without passing through
//!   [`crate::query::value::sanitize_for_display`].
//! - Motion is optional. With `ui.reduced-motion` every indicator becomes static
//!   text that says the same thing.

use crate::app::Action;
use crate::app::model::{Focus, LayoutNotice, Model, SplitState};
use crate::app::palette::Purpose;
use crate::query::value::display_width;
use crate::ui::keymap::Keymap;
use crate::ui::theme::Token;
use crate::ui::widgets::footer::PaletteFooterKeys;
use crate::ui::widgets::{
    render_banner, render_chords, render_cluster_config, render_compact_header, render_completion,
    render_confirmation, render_connection_details, render_connection_pool,
    render_copy_confirmation, render_data_browser, render_data_masking, render_data_sync,
    render_definition, render_editor, render_error, render_find_replace, render_footer,
    render_header, render_help, render_import_wizard, render_index_advisor, render_inspector,
    render_lint_findings, render_logical_replication, render_maintenance_ops, render_name_prompt,
    render_objects, render_palette, render_parameter_prompt, render_password_prompt,
    render_plan_confirmation, render_plan_diff, render_query_bench_with_motion,
    render_query_performance, render_result_analytics, render_result_diff, render_results,
    render_routine_runner, render_schema_diagram, render_schema_diff, render_schema_snapshot,
    render_security_audit, render_server_activity, render_setup, render_snippet_library,
    render_sql_runbook, render_synthetic_seed, render_update_review, render_update_value_prompt,
    render_wal_observability,
};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Widget};

#[cfg(test)]
use crate::app::model::QueryPhase;
#[cfg(test)]
use crate::ui::widgets::overlays::plan_metrics;
#[cfg(test)]
use crate::ui::widgets::results::column_alignment;

pub use crate::app::model::Presentation;

/// Which layout the available space allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    /// Editor and results together, with full status.
    Full,
    /// Only the focused pane, with a shortened status line.
    Compact,
    /// Too small to be useful; a message is shown instead.
    TooSmall,
}

/// Whether the terminal can show the smallest supported workbench.
#[must_use]
pub(crate) const fn usable_terminal_size(columns: u16, rows: u16) -> bool {
    columns >= super::USABLE_COLUMNS && rows >= super::USABLE_ROWS
}

/// Chooses a layout for the available space.
#[must_use]
pub const fn layout_mode(area: Rect) -> LayoutMode {
    if !usable_terminal_size(area.width, area.height) {
        LayoutMode::TooSmall
    } else if area.width < super::MIN_COLUMNS || area.height < super::MIN_ROWS {
        LayoutMode::Compact
    } else {
        LayoutMode::Full
    }
}

/// Draws the whole interface using the presentation the model owns.
///
/// While the theme curtain runs, the same model is also drawn in the outgoing
/// theme and the two frames are composited column by column. Every other frame
/// is a single ordinary render.
pub fn render(model: &Model, keymap: &Keymap, area: Rect, buf: &mut Buffer) {
    render_with(model, keymap, &model.presentation, area, buf);
    if model.reduced_motion || model.presentation.reduced_motion {
        return;
    }
    if let Some((outgoing, progress)) = model.motion().theme_curtain() {
        render_curtain(model, keymap, outgoing, progress, area, buf);
    }
}

/// Sweeps the incoming theme, already drawn in `buf`, across the outgoing one.
///
/// Only colours and modifiers are taken from the outgoing frame; every symbol
/// stays the incoming frame's, so the words on screen are identical in every
/// frame of the curtain. The edge is hard at every depth that shows a
/// transition, so each cell is wholly in one theme. The header and footer
/// rails carry the safety badges and change to the incoming theme in the very
/// first frame, so a badge is never split across two palettes; only the body
/// between them sweeps. At 16 colours and below the incoming theme is shown
/// immediately.
fn render_curtain(
    model: &Model,
    keymap: &Keymap,
    outgoing: &crate::ui::theme::Theme,
    progress: f32,
    area: Rect,
    buf: &mut Buffer,
) {
    let incoming = &model.presentation.theme;
    if !incoming.color || !incoming.depth.shows_transitions() {
        return;
    }
    let presentation = Presentation {
        theme: outgoing.clone(),
        ..model.presentation.clone()
    };
    let mut before = Buffer::empty(area);
    render_with(model, keymap, &presentation, area, &mut before);

    let body = curtain_body(model, area);
    for column in 0..body.width {
        if crate::ui::motion::curtain_shows_incoming(column, body.width, progress) {
            continue;
        }
        for row in body.top()..body.bottom() {
            let position = (body.x + column, row);
            let (Some(old), Some(cell)) = (before.cell(position), buf.cell_mut(position)) else {
                continue;
            };
            cell.fg = old.fg;
            cell.bg = old.bg;
            cell.underline_color = old.underline_color;
            cell.modifier = old.modifier;
        }
    }

    if incoming.depth == crate::ui::theme::ColorDepth::TrueColor && body.width > 0 {
        let front_col = (0..body.width)
            .find(|&column| {
                !crate::ui::motion::curtain_shows_incoming(column, body.width, progress)
            })
            .unwrap_or(body.width);
        if front_col > 0
            && front_col < body.width
            && let Some(focus_ink) = incoming.color(Token::Focus)
        {
            let seam_col = body.x + front_col - 1;
            for row in body.top()..body.bottom() {
                let Some(cell) = buf.cell_mut((seam_col, row)) else {
                    continue;
                };
                if !cell.symbol().trim().is_empty() {
                    cell.fg = focus_ink;
                }
            }
        }
    }
}

/// The rows the theme curtain sweeps: everything between the header and
/// footer rails, or the whole area when the layout is too small to have them.
fn curtain_body(model: &Model, area: Rect) -> Rect {
    if layout_mode(area) == LayoutMode::TooSmall {
        return area;
    }
    let geometry = pane_geometry(model, area);
    let top = geometry.header.bottom();
    let bottom = geometry.footer.top().max(top);
    Rect::new(area.x, top, area.width, bottom - top)
}

/// Draws the whole interface with an explicit presentation.
///
/// The runtime goes through [`render`]; this is the seam that keeps the
/// pre-existing test helper able to pass a chosen presentation without the
/// model having to carry it. The theme curtain draws its outgoing frame
/// through here too, so both presentations recede behind an overlay in
/// exactly the same way.
fn render_with(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    let palette_keys = render_workbench(model, keymap, presentation, area, buf);
    // ASCII mode is the plainest presentation, so like motion it shows the
    // workbench exactly as it is, whatever the colour depth.
    if workbench_recedes(model)
        && layout_mode(area) != LayoutMode::TooSmall
        && !presentation.glyphs.is_ascii()
    {
        recede_workbench(&presentation.theme, curtain_body(model, area), buf);
    }
    render_overlays(model, keymap, presentation, area, palette_keys, buf);
}

/// Whether a blocking overlay is open, so the workbench behind it recedes.
///
/// The completion popup does not count: it annotates the line being typed,
/// and the editor it belongs to stays at full strength. Every other key
/// closes the popup before it does anything else, so it is never open
/// beneath another overlay in practice; if it were, the workbench would
/// simply stay at full strength, which is the safe way to be wrong.
pub(crate) fn workbench_recedes(model: &Model) -> bool {
    crate::ui::widgets::overlay_blocks_panes(model)
        && model.completion.menu.is_none()
        && (model.find_replace.is_none()
            || model.password_prompt.is_some()
            || model.name_prompt.is_some()
            || model.parameter_prompt.is_some()
            || model.update_prompt.is_some()
            || model.pending_update.is_some()
            || model.pending_copy.is_some()
            || model.pending_plan.is_some()
            || model.pending_run.is_some()
            || model.pending_import.is_some()
            || model.pending_operation.is_some()
            || model.prefix_pending
            || model.connection_details
            || model.palette.is_some()
            || model.notice_details.is_some()
            || model.setup.is_some()
            || model.help_open)
}

/// Recedes the pane bodies behind a blocking overlay. A still frame: nothing
/// here moves, and it is present from the first frame the overlay is drawn in.
///
/// Only the rows between the header and footer rails are touched, so the
/// `[PROD]`, `[READ ONLY]` and transaction badges never recede. It runs
/// before any overlay draws, and every overlay clears its own box first, so
/// the overlay itself is never touched either. Symbols are unchanged; at 16
/// colours, without colour and in ASCII the frame is exactly what it was.
fn recede_workbench(theme: &crate::ui::theme::Theme, body: Rect, buf: &mut Buffer) {
    let Some(recession) = theme.recession() else {
        return;
    };
    let body = body.intersection(buf.area);
    for row in body.top()..body.bottom() {
        for column in body.left()..body.right() {
            if let Some(cell) = buf.cell_mut((column, row)) {
                recession.apply(cell);
            }
        }
    }
}

/// The frame, its rails and panes, and the completion popup that belongs to
/// the editor: everything an overlay sits on top of.
fn render_workbench(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) -> PaletteFooterKeys {
    // The frame owns its background: at depths that paint surfaces this cell
    // fill is the base elevation level, so no cell shows the terminal's own
    // background. At 16-colour depth and below it collapses to the existing
    // foreground-only style.
    Block::new()
        .style(
            presentation
                .theme
                .surface(Token::Surface)
                .patch(presentation.theme.style(Token::Text)),
        )
        .render(area, buf);

    let palette_keys = match layout_mode(area) {
        LayoutMode::TooSmall => {
            render_too_small(presentation, area, buf);
            PaletteFooterKeys::default()
        }
        LayoutMode::Compact | LayoutMode::Full => {
            render_panes(model, keymap, presentation, area, buf)
        }
    };

    // Completion belongs to the editor it annotates, so it is drawn with the
    // workbench and is the first layer Esc peels.
    if model.completion.menu.is_some() {
        render_completion(model, presentation, area, buf);
    }
    if model.find_replace.is_some() {
        render_find_replace(model, presentation, area, buf);
    }
    palette_keys
}

/// Every overlay above the workbench. They are drawn in the order Esc peels
/// them, so the topmost one is always the one a keypress will act on.
fn render_overlays(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    palette_keys: PaletteFooterKeys,
    buf: &mut Buffer,
) {
    let shadow_body =
        (layout_mode(area) != LayoutMode::TooSmall).then(|| curtain_body(model, area));
    let shadow_active = shadow_body.is_some()
        && presentation.theme.color
        && presentation.theme.depth.paints_surfaces()
        && !presentation.glyphs.is_ascii();
    // Help and notice details can fill the terminal beneath Commands. Keep the
    // workbench rails drawn for the active palette while preserving the stack.
    let palette_rails = (shadow_body.is_some()
        && (model.help_open || model.notice_details.is_some())
        && model
            .palette
            .as_ref()
            .is_some_and(|p| p.purpose == Purpose::Commands))
    .then(|| {
        [area.top(), area.bottom().saturating_sub(1)]
            .into_iter()
            .flat_map(|y| (area.left()..area.right()).map(move |x| (x, y)))
            .filter_map(|position| buf.cell(position).map(|cell| (position, cell.clone())))
            .collect::<Vec<_>>()
    });
    let mut render_layer = |require_overlay_bg: bool, draw: &mut dyn FnMut(&mut Buffer)| {
        if !shadow_active {
            draw(buf);
            return;
        }
        let before = buf.clone();
        draw(buf);
        if let Some(body) = shadow_body
            && let Some(box_area) =
                changed_overlay_box(&before, buf, area, presentation, require_overlay_bg)
        {
            paint_overlay_shadow(box_area, body, presentation, buf);
        }
    };

    if let Some(inspector) = &model.inspector {
        render_layer(false, &mut |b| {
            render_inspector(model, *inspector, presentation, area, b);
        });
    }
    if let Some(definition) = &model.definition {
        render_layer(false, &mut |b| {
            render_definition(definition, presentation, area, b);
        });
    }
    if let Some(diagram) = &model.schema_diagram {
        render_layer(false, &mut |b| {
            render_schema_diagram(diagram, presentation, area, b);
        });
    }
    if let Some(activity) = &model.server_activity {
        render_layer(false, &mut |b| {
            render_server_activity(activity, presentation, area, b);
        });
    }
    if let Some(audit) = &model.security_audit {
        render_layer(false, &mut |b| {
            render_security_audit(audit, presentation, area, b);
        });
    }
    if let Some(diff) = &model.schema_diff {
        render_layer(false, &mut |b| {
            render_schema_diff(diff, presentation, area, b);
        });
    }
    if let Some(wizard) = &model.import_wizard {
        render_layer(false, &mut |b| {
            render_import_wizard(
                wizard,
                model.import_in_flight.is_some(),
                presentation,
                area,
                b,
            );
        });
    }
    if let Some(runner) = &model.routine_runner {
        render_layer(false, &mut |b| {
            let production = model.environment().is_production();
            render_routine_runner(
                runner,
                production,
                presentation,
                area,
                b,
                &mut 0,
                &mut crate::ui::widgets::overlays::RowWindow::default(),
            );
        });
    }
    if let Some(ops) = &model.maintenance_ops {
        render_layer(false, &mut |b| {
            let production = model.environment().is_production();
            render_maintenance_ops(
                ops,
                production,
                presentation,
                area,
                b,
                &mut crate::ui::widgets::overlays::RowWindow::default(),
            );
        });
    }
    if let Some(perf) = &model.query_performance {
        render_layer(false, &mut |b| {
            render_query_performance(perf, presentation, area, b);
        });
    }
    if let Some(advisor) = &model.index_advisor {
        render_layer(false, &mut |b| {
            render_index_advisor(advisor, presentation, area, b);
        });
    }
    if let Some(wal) = &model.wal_observability {
        render_layer(false, &mut |b| {
            render_wal_observability(wal, presentation, area, b);
        });
    }
    if let Some(pool) = &model.connection_pool {
        render_layer(false, &mut |b| {
            render_connection_pool(pool, presentation, area, b);
        });
    }
    if let Some(mask) = &model.data_masking {
        render_layer(false, &mut |b| {
            render_data_masking(mask, presentation, area, b);
        });
    }
    if let Some(sync) = &model.data_sync {
        render_layer(false, &mut |b| {
            render_data_sync(sync, presentation, area, b);
        });
    }
    if let Some(seed) = &model.synthetic_seed {
        render_layer(false, &mut |b| {
            render_synthetic_seed(seed, presentation, area, b);
        });
    }
    if let Some(snippet_lib) = &model.snippet_library {
        render_layer(false, &mut |b| {
            render_snippet_library(snippet_lib, keymap, presentation, area, b);
        });
    }
    if let Some(lint) = &model.lint_findings {
        render_layer(false, &mut |b| {
            render_lint_findings(lint, presentation, area, b);
        });
    }
    if let Some(rep) = &model.logical_replication {
        render_layer(false, &mut |b| {
            render_logical_replication(rep, presentation, area, b);
        });
    }
    if let Some(cfg) = &model.cluster_config {
        render_layer(false, &mut |b| {
            render_cluster_config(cfg, presentation, area, b);
        });
    }
    if let Some(browser) = &model.data_browser {
        render_layer(false, &mut |b| {
            render_data_browser(browser, presentation, area, b);
        });
    }
    if let Some(diff) = &model.plan_diff {
        render_layer(false, &mut |b| {
            render_plan_diff(diff, presentation, area, b);
        });
    }
    if let Some(analytics) = &model.result_analytics {
        render_layer(false, &mut |b| {
            render_result_analytics(analytics, presentation, area, b);
        });
    }
    if let Some(result_diff) = &model.result_diff {
        render_layer(false, &mut |b| {
            render_result_diff(result_diff, presentation, area, b);
        });
    }
    if let Some(bench) = &model.query_bench {
        let settle = (!model.reduced_motion && !presentation.reduced_motion)
            .then(|| model.motion().bench_settle())
            .flatten();
        render_layer(false, &mut |b| {
            render_query_bench_with_motion(bench, model.frame, settle, presentation, area, b);
        });
    }
    if let Some(snapshot) = &model.schema_snapshot {
        render_layer(false, &mut |b| {
            render_schema_snapshot(snapshot, presentation, area, b);
        });
    }
    if let Some(runbook) = &model.sql_runbook {
        render_layer(false, &mut |b| {
            render_sql_runbook(runbook, presentation, area, b);
        });
    }
    if model.help_open {
        render_layer(false, &mut |b| {
            render_help(model, presentation, area, b);
        });
    }
    if model.notice_details.is_some() {
        render_layer(false, &mut |b| {
            crate::ui::notices::render(model, presentation, area, b);
        });
    }
    if let Some(palette) = &model.palette {
        render_layer(palette_rails.is_some(), &mut |b| {
            for (position, cell) in palette_rails.iter().flatten() {
                b[*position].clone_from(cell);
            }
            render_palette(palette, model, keymap, presentation, area, palette_keys, b);
        });
    }
    if model.connection_details {
        render_layer(true, &mut |b| {
            render_connection_details(model, keymap, presentation, area, b);
        });
    }
    if model.prefix_pending && layout_mode(area) != LayoutMode::TooSmall {
        render_layer(false, &mut |b| {
            render_chords(keymap, presentation, model.prefix_scroll, area, b);
        });
    }
    if model.pending_import.is_some() {
        render_layer(false, &mut |b| {
            crate::ui::widgets::overlays::render_sending_review(
                model,
                crate::ui::review::Kind::Import,
                presentation,
                area,
                b,
            );
        });
    }
    if model.pending_operation.is_some() {
        render_layer(false, &mut |b| {
            crate::ui::widgets::overlays::render_sending_review(
                model,
                crate::ui::review::Kind::Operation,
                presentation,
                area,
                b,
            );
        });
    }
    if model.pending_run.is_some() {
        render_layer(false, &mut |b| {
            render_confirmation(model, presentation, area, b);
        });
    }
    if model.pending_plan.is_some() {
        render_layer(false, &mut |b| {
            render_plan_confirmation(model, presentation, area, b);
        });
    }
    if model.pending_copy.is_some() {
        render_layer(false, &mut |b| {
            render_copy_confirmation(model, presentation, area, b);
        });
    }
    if model.pending_update.is_some() {
        render_layer(false, &mut |b| {
            render_update_review(model, presentation, area, b);
        });
    }
    if let Some(prompt) = &model.update_prompt {
        render_layer(false, &mut |b| {
            render_update_value_prompt(prompt, presentation, area, b);
        });
    }
    if model.parameter_prompt.is_some() {
        render_layer(false, &mut |b| {
            render_parameter_prompt(model, presentation, area, b);
        });
    }
    if let Some(prompt) = &model.name_prompt {
        render_layer(false, &mut |b| {
            render_name_prompt(prompt, keymap, presentation, area, model.mouse_enabled, b);
        });
    }
    if let Some(setup) = &model.setup
        && layout_mode(area) != LayoutMode::TooSmall
    {
        render_layer(true, &mut |b| {
            render_setup(
                setup,
                &model.theme_catalog,
                &model.keymap_snapshot,
                presentation,
                area,
                b,
            );
        });
    }
    // Topmost, because nothing else can be done until the connection is open.
    if let Some(prompt) = &model.password_prompt {
        render_layer(false, &mut |b| {
            render_password_prompt(prompt, presentation, area, b);
        });
    }
    // Above everything: the next key answers this question.
    if model.quit_question == crate::app::model::QuitQuestion::Asked
        && let Some(work) = model.unfinished_work()
    {
        render_layer(false, &mut |b| {
            crate::ui::widgets::overlays::render_quit_question(work, keymap, presentation, area, b);
        });
    }
}

fn changed_overlay_box(
    before: &Buffer,
    after: &Buffer,
    area: Rect,
    presentation: &Presentation,
    require_overlay_bg: bool,
) -> Option<Rect> {
    let bounds = area.intersection(after.area);
    let overlay_bg = presentation.theme.surface(Token::SurfaceOverlay).bg;
    let mut min_x = u16::MAX;
    let mut min_y = u16::MAX;
    let mut max_x = 0u16;
    let mut max_y = 0u16;
    let mut found = false;

    for y in bounds.top()..bounds.bottom() {
        for x in bounds.left()..bounds.right() {
            let (Some(old), Some(new)) = (before.cell((x, y)), after.cell((x, y))) else {
                continue;
            };
            if old == new {
                continue;
            }
            if require_overlay_bg && Some(new.bg) != overlay_bg {
                continue;
            }
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            found = true;
        }
    }

    found.then(|| Rect::new(min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
}

/// Paints a crisp 1-cell architectural drop shadow along the right and bottom
/// edges of a floating modal, clamped strictly inside `body` between the header
/// and footer rails.
pub(crate) fn paint_overlay_shadow(
    box_area: Rect,
    body: Rect,
    presentation: &Presentation,
    buf: &mut Buffer,
) {
    if !presentation.theme.color
        || !presentation.theme.depth.paints_surfaces()
        || presentation.glyphs.is_ascii()
        || box_area.width < 2
        || box_area.height < 2
    {
        return;
    }
    let Some(surface_bg) = presentation.theme.surface(Token::Surface).bg else {
        return;
    };
    let border_fg = presentation.theme.color(Token::Border);
    let body = body.intersection(buf.area);

    let paint_cell = |buf: &mut Buffer, x: u16, y: u16| {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.bg = surface_bg;
            if let Some(fg) = border_fg {
                cell.fg = fg;
            }
            cell.modifier.remove(ratatui::style::Modifier::DIM);
        }
    };

    let right_x = box_area.right();
    if right_x > body.left() && right_x < body.right() {
        let y_start = box_area.y.saturating_add(1).max(body.top());
        let y_end = box_area.bottom().saturating_add(1).min(body.bottom());
        for y in y_start..y_end {
            paint_cell(buf, right_x, y);
        }
    }

    let bottom_y = box_area.bottom();
    if bottom_y > body.top() && bottom_y < body.bottom() {
        let x_start = box_area.x.saturating_add(1).max(body.left());
        let x_end = box_area.right().saturating_add(1).min(body.right());
        for x in x_start..x_end {
            paint_cell(buf, x, bottom_y);
        }
    }
}

/// The initial sidebar heuristic, before any explicit adjustment.
#[must_use]
pub const fn sidebar_width(available: u16) -> u16 {
    let proportional = available as u32 * 2 / 5;
    if proportional < 24 {
        24
    } else if proportional > 34 {
        34
    } else {
        proportional as u16
    }
}

/// Effective pane rectangles shared by drawing, input and navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PaneGeometry {
    pub header: Rect,
    pub body: Rect,
    pub footer: Rect,
    pub objects: Option<Rect>,
    pub editor: Option<Rect>,
    pub results: Option<Rect>,
    pub vertical_split: Option<Rect>,
    pub horizontal_split: Option<Rect>,
}

/// The unzoomed editor/results rectangles. Preferences survive small windows;
/// only the effective rectangles clamp to the available space.
pub(crate) fn main_panes(body: Rect, sidebar_visible: bool, splits: &SplitState) -> (Rect, Rect) {
    let width = if sidebar_visible {
        effective_sidebar(body.width, splits)
    } else {
        0
    };
    let main = Rect::new(
        body.x.saturating_add(width),
        body.y,
        body.width.saturating_sub(width),
        body.height,
    );
    let [initial, _] =
        Layout::vertical([Constraint::Percentage(40), Constraint::Min(3)]).areas(main);
    let minimum = 3.min(main.height / 2);
    let editor_height = splits
        .editor_rows
        .unwrap_or(initial.height)
        .clamp(minimum, main.height.saturating_sub(minimum));
    (
        Rect::new(main.x, main.y, main.width, editor_height),
        Rect::new(
            main.x,
            main.y.saturating_add(editor_height),
            main.width,
            main.height.saturating_sub(editor_height),
        ),
    )
}

fn effective_sidebar(available: u16, splits: &SplitState) -> u16 {
    let maximum = 60.min(available.saturating_sub(30));
    splits
        .sidebar_cells
        .unwrap_or_else(|| sidebar_width(available))
        .clamp(20.min(maximum), maximum)
}

/// The body excludes the persistent header and footer.
pub(crate) fn body_area(area: Rect) -> Rect {
    let [_, body, _] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .areas(area);
    body
}

/// One layout calculation for all consumers, including compact safety views.
pub(crate) fn pane_geometry(model: &Model, area: Rect) -> PaneGeometry {
    let [header, _, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let body = body_area(area);
    let mut geometry = PaneGeometry {
        header,
        body,
        footer,
        objects: None,
        editor: None,
        results: None,
        vertical_split: None,
        horizontal_split: None,
    };
    match layout_mode(area) {
        LayoutMode::TooSmall => {}
        LayoutMode::Compact => {
            if model.transaction == crate::query::result::TransactionState::Failed {
                geometry.results = Some(body);
            } else if model.error.is_some() {
                let error_height = body.height.saturating_sub(4).clamp(3, 8);
                let [error, editor] =
                    Layout::vertical([Constraint::Length(error_height), Constraint::Min(1)])
                        .areas(body);
                geometry.results = Some(error);
                geometry.editor = Some(editor);
            } else {
                match model.focus {
                    Focus::Editor => geometry.editor = Some(body),
                    Focus::Results => geometry.results = Some(body),
                    Focus::Objects => geometry.objects = Some(body),
                }
            }
        }
        LayoutMode::Full if model.splits.zoomed => match model.focus {
            Focus::Editor => geometry.editor = Some(body),
            Focus::Results => geometry.results = Some(body),
            Focus::Objects => geometry.objects = Some(body),
        },
        LayoutMode::Full => {
            let (editor, results) = main_panes(body, model.sidebar_visible, &model.splits);
            geometry.editor = Some(editor);
            geometry.results = Some(results);
            geometry.horizontal_split = Some(Rect::new(
                editor.x,
                results.y.saturating_sub(1),
                editor.width,
                2,
            ));
            if model.sidebar_visible {
                let width = effective_sidebar(body.width, &model.splits);
                geometry.objects = Some(Rect::new(body.x, body.y, width, body.height));
                geometry.vertical_split = Some(Rect::new(
                    body.x.saturating_add(width).saturating_sub(1),
                    body.y,
                    2,
                    body.height,
                ));
            }
        }
    }
    geometry
}

fn model_geometry(model: &Model) -> PaneGeometry {
    pane_geometry(model, Rect::new(0, 0, model.size.0, model.size.1))
}

/// A page of editor text in the currently visible pane.
#[must_use]
pub fn editor_page(model: &Model) -> usize {
    model_geometry(model)
        .editor
        .map_or(0, |pane| {
            usize::from(crate::ui::widgets::editor::primary_text_area(model, pane).height)
        })
        .max(1)
}

/// A page of drawable result rows or Plan tree nodes.
#[must_use]
pub fn results_page(model: &Model) -> usize {
    model_geometry(model)
        .results
        .map_or(0, |pane| {
            if model.plan.is_visible() {
                model
                    .plan
                    .document()
                    .map_or(0, |_| crate::ui::widgets::overlays::plan_capacity(pane))
            } else if model.expanded_row
                || model.error.is_some()
                || model.transaction == crate::query::result::TransactionState::Failed
            {
                0
            } else {
                crate::ui::widgets::results::grid_capacity(
                    model,
                    pane,
                    model.presentation.spacing(),
                )
            }
        })
        .max(1)
}

/// A page of the tree's visible rows, including its optional filter line.
pub(crate) fn objects_page(model: &Model) -> usize {
    model_geometry(model)
        .objects
        .map_or(0, |pane| {
            crate::ui::widgets::objects::content_capacity(model, pane)
        })
        .max(1)
}

fn render_panes(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) -> PaletteFooterKeys {
    let geometry = pane_geometry(model, area);
    let mut header = geometry.header;
    if let Some((control, label)) = crate::ui::widgets::header::palette_control(model, header) {
        header.width -= control.width + 1;
        Block::default()
            .style(presentation.theme.surface(Token::SurfaceAlt))
            .render(Rect::new(control.x - 1, control.y, 1, 1), buf);
        crate::ui::widgets::render_pointer_button(label, presentation, control, buf);
    }
    if layout_mode(area) == LayoutMode::Compact {
        render_compact_header(model, presentation, header, buf);
    } else {
        render_header(model, presentation, header, buf);
    }
    if let Some(sidebar) = geometry.objects {
        render_objects(model, keymap, presentation, sidebar, buf);
    }
    if let Some(editor) = geometry.editor {
        render_editor(model, keymap, presentation, editor, buf);
    }
    let connecting_banner = if let crate::app::model::ConnectionState::Connecting { step, target } =
        &model.connection
        && geometry.body.width > 4
        && geometry.body.height > 2
    {
        let banner_y = geometry
            .results
            .map_or(geometry.body.y.saturating_add(1), |results| {
                results.y.saturating_add(1)
            });
        let banner_bottom = geometry.body.bottom().saturating_sub(1);
        let inner_banner = Rect::new(
            geometry.body.x.saturating_add(1),
            banner_y,
            geometry.body.width.saturating_sub(2),
            banner_bottom.saturating_sub(banner_y),
        );
        (banner_bottom > banner_y
            && inner_banner.width >= crate::ui::widgets::banner::TOO_SMALL_WIDTH
            && inner_banner.height >= crate::ui::widgets::banner::TOO_SMALL_HEIGHT)
            .then_some((step, target, inner_banner))
    } else {
        None
    };
    if let Some(results) = geometry.results {
        if model.transaction == crate::query::result::TransactionState::Failed {
            render_results(model, keymap, presentation, results, buf);
        } else if let Some(error) = &model.error {
            render_error(model, error, presentation, results, buf);
        } else if connecting_banner.is_some() {
            // Paint the Results pane frame and SurfacePane interior without
            // top-left waiting prose underneath the centred boot wordmark.
            let focused = model.focus == Focus::Results;
            let focus_pulse = (focused && !model.reduced_motion && !presentation.reduced_motion)
                .then(|| model.motion().focus_pulse())
                .flatten();
            let focus_style =
                crate::ui::widgets::focus_accent_style(&presentation.theme, focus_pulse)
                    .add_modifier(ratatui::style::Modifier::BOLD);
            let mut title_spans = Vec::new();
            if model.splits.zoomed && focused {
                title_spans.push(Span::styled(
                    "(zoomed) ",
                    presentation.theme.style(Token::Info),
                ));
            }
            let primary_style = if focused {
                focus_style
            } else {
                presentation.theme.style(Token::Header)
            };
            title_spans.push(Span::styled(
                format!(
                    "{}Results",
                    presentation.icon(crate::ui::glyphs::Icon::Rows)
                ),
                primary_style,
            ));
            if focused {
                title_spans.push(Span::styled("  [focused]", focus_style));
            }
            crate::ui::widgets::pane_block_line_with_motion(
                Line::from(title_spans),
                focused,
                focus_pulse,
                presentation,
            )
            .render(results, buf);
        } else {
            render_results(model, keymap, presentation, results, buf);
        }
    }
    if let Some((step, target, inner_banner)) = connecting_banner {
        let banner_state = if presentation.reduced_motion || model.reduced_motion {
            crate::ui::widgets::banner::BannerState::Final
        } else {
            model.banner
        };
        let step_label = if target.is_empty() {
            format!("Connecting - {}", step.label())
        } else {
            format!(
                "Connecting to {} - {}",
                crate::query::value::sanitize_for_display(target),
                step.label()
            )
        };
        render_banner(
            banner_state,
            Some(&step_label),
            presentation,
            inner_banner,
            buf,
        );
    }
    let footer = render_footer(model, keymap, presentation, geometry.footer, buf);
    let layout_notice = model.layout_notice.filter(|_| !footer.layout_notice_fits);
    if footer.cancel_in_body || layout_notice.is_some() {
        render_body_captions(
            geometry.body,
            footer.cancel_in_body,
            layout_notice,
            keymap,
            presentation,
            buf,
        );
    }
    footer.palette_keys
}

/// The bottom pane border can carry feedback when the status rail is full.
fn render_body_captions(
    body: Rect,
    cancel: bool,
    layout_notice: Option<LayoutNotice>,
    keymap: &Keymap,
    presentation: &Presentation,
    buf: &mut Buffer,
) {
    if body.height == 0 || body.width <= 2 {
        return;
    }
    let mut rail = Rect::new(
        body.x.saturating_add(1),
        body.bottom().saturating_sub(1),
        body.width - 2,
        1,
    );
    let theme = &presentation.theme;
    let surface = theme.surface(Token::SurfacePane);

    if cancel {
        let width = usize::from(rail.width);
        let notice_width =
            layout_notice.map_or(0, |notice| display_width(notice.wordings()[2]) + 1);
        let fitting_cancel = |available| {
            keymap.fitting_shortcut_hint(&Action::Cancel, |key, label| {
                display_width(key) + display_width(label) + 3 <= available
            })
        };
        let shared_border = fitting_cancel(width.saturating_sub(notice_width));
        let shares_border = shared_border.is_some();
        if let Some((key, label)) = shared_border.or_else(|| fitting_cancel(width)) {
            let caption = Line::from(vec![
                Span::styled(format!(" {key} "), theme.keycap(Token::Focus)),
                Span::raw(label),
                Span::raw(" "),
            ]);
            let cancel_rail = if shares_border {
                let caption_width = u16::try_from(caption.width()).unwrap_or(rail.width);
                rail.width -= caption_width;
                Rect::new(rail.right(), rail.y, caption_width, 1)
            } else {
                // A long key can need its own border. Keep the required
                // layout notice on the bottom edge and all content rows intact.
                Rect::new(rail.x, body.y, rail.width, 1)
            };
            Clear.render(cancel_rail, buf);
            Paragraph::new(caption)
                .style(surface.patch(theme.style(Token::Text)))
                .alignment(ratatui::layout::Alignment::Right)
                .render(cancel_rail, buf);
        }
    }

    if let Some(notice) = layout_notice
        && let Some(wording) = notice
            .wordings()
            .into_iter()
            .find(|wording| display_width(wording) <= usize::from(rail.width))
    {
        Clear.render(rail, buf);
        Paragraph::new(wording)
            .style(surface.patch(theme.style(Token::Info)))
            .render(rail, buf);
    }
}

fn render_too_small(presentation: &Presentation, area: Rect, buf: &mut Buffer) {
    // This message appears in the smallest windows the product ever sees, so it
    // is written to survive them: three short lines, no wrapping, and the way out
    // on a line of its own.
    let text = vec![
        Line::from("Terminal too small"),
        Line::from(format!(
            "Now {}x{}, need {}x{}",
            area.width,
            area.height,
            super::USABLE_COLUMNS,
            super::USABLE_ROWS
        )),
        Line::from(format!("Run: {} query", crate::branding::BINARY_NAME)),
    ];
    Paragraph::new(text)
        .style(presentation.theme.style(Token::Text))
        .render(area, buf);
}

// ---------------------------------------------------------------- inspector

/// Positioning retained by the existing overlay families.
#[derive(Debug, Clone, Copy)]
pub(crate) enum OverlayAnchor {
    Center,
    Top,
    Bottom,
}

/// Preferred clearance yields only when needed for usable interaction rows.
pub(crate) fn overlay_box(
    area: Rect,
    presentation: &Presentation,
    maximum: (u16, u16),
    minimum_rows: u16,
    anchor: OverlayAnchor,
) -> Rect {
    let margin = presentation.spacing().overlay_margin;
    let horizontal = margin.min(area.width.saturating_sub(1) / 2);
    let vertical = margin.min(area.height.saturating_sub(minimum_rows.min(area.height)) / 2);
    let width = area
        .width
        .saturating_sub(horizontal.saturating_mul(2))
        .min(maximum.0);
    let height = area
        .height
        .saturating_sub(vertical.saturating_mul(2))
        .min(maximum.1);
    let x = area.x.saturating_add(area.width.saturating_sub(width) / 2);
    let y = match anchor {
        OverlayAnchor::Center => area
            .y
            .saturating_add(area.height.saturating_sub(height) / 2),
        OverlayAnchor::Top => area.y.saturating_add(vertical),
        OverlayAnchor::Bottom => area
            .bottom()
            .saturating_sub(vertical)
            .saturating_sub(height),
    };
    Rect::new(x, y, width, height)
}

/// Protected prompts keep every previously usable vertical interaction row.
/// Preferred margins may widen the box, but may not push an input or review
/// disclosure below the viewport merely to make room outside its border.
pub(crate) fn prompt_box(area: Rect, presentation: &Presentation, maximum: (u16, u16)) -> Rect {
    let height = maximum.1.min(area.height.saturating_sub(2));
    overlay_box(
        area,
        presentation,
        (maximum.0, height),
        height,
        OverlayAnchor::Center,
    )
}

/// Widest the inspector is ever drawn, whatever the terminal allows.
const INSPECTOR_MAX_WIDTH: u16 = 92;
/// Tallest the inspector is ever drawn.
const INSPECTOR_MAX_HEIGHT: u16 = 26;
/// Columns the frame and its padding take from the value.
const INSPECTOR_CHROME_COLUMNS: u16 = 4;
/// Rows the frame, the heading and the position line take from the value.
const INSPECTOR_CHROME_ROWS: u16 = 5;

/// The box the inspector occupies inside an area.
pub(crate) fn inspector_box(area: Rect, presentation: &Presentation) -> Rect {
    overlay_box(
        area,
        presentation,
        (INSPECTOR_MAX_WIDTH, INSPECTOR_MAX_HEIGHT),
        INSPECTOR_CHROME_ROWS + 1,
        OverlayAnchor::Center,
    )
}

/// How much of a value the inspector can show at a terminal size: width in
/// cells, height in lines.
///
/// The reducer clamps scrolling with this and the renderer lays out with it, so
/// "how much fits" has one answer rather than two that drift apart.
#[must_use]
pub fn inspector_viewport(size: (u16, u16), presentation: &Presentation) -> (usize, usize) {
    let box_area = inspector_box(
        Rect {
            x: 0,
            y: 0,
            width: size.0,
            height: size.1,
        },
        presentation,
    );
    (
        box_area.width.saturating_sub(INSPECTOR_CHROME_COLUMNS) as usize,
        box_area.height.saturating_sub(INSPECTOR_CHROME_ROWS) as usize,
    )
}

// --------------------------------------------------------------- definition

/// Rows the frame, the heading and the note take from a definition.
const DEFINITION_CHROME_ROWS: u16 = 5;

/// The box a definition occupies inside an area.
///
/// Wider and taller than the value inspector, because a table definition is
/// read as a whole rather than scanned for one value.
pub(crate) fn definition_box(area: Rect, presentation: &Presentation) -> Rect {
    overlay_box(
        area,
        presentation,
        (100, 34),
        DEFINITION_CHROME_ROWS + 1,
        OverlayAnchor::Center,
    )
}

/// How much of a definition is on screen: width in cells, height in lines.
///
/// One function for the renderer and for the reducer that clamps scrolling.
#[must_use]
pub fn definition_viewport(size: (u16, u16), presentation: &Presentation) -> (usize, usize) {
    let box_area = definition_box(
        Rect {
            x: 0,
            y: 0,
            width: size.0,
            height: size.1,
        },
        presentation,
    );
    (
        box_area.width.saturating_sub(4) as usize,
        box_area.height.saturating_sub(DEFINITION_CHROME_ROWS) as usize,
    )
}

// ------------------------------------------------------------------- testing

/// Renders a buffer to plain text, for tests and for support bundles.
#[must_use]
pub fn buffer_to_string(buf: &Buffer) -> String {
    let area = buf.area();
    let mut out = String::new();
    for y in 0..area.height {
        let mut x = 0u16;
        while x < area.width {
            let symbol = buf[(area.x + x, area.y + y)].symbol();
            out.push_str(symbol);
            // A wide character occupies one cell and reserves the next one. The
            // reserved cell holds a placeholder, so stepping over it is what
            // keeps the reconstructed text the same width as the real screen.
            x += u16::try_from(display_width(symbol).max(1)).unwrap_or(1);
        }
        out.push('\n');
    }
    out
}

/// Convenience for tests: renders a model at a size and returns the text.
#[must_use]
pub fn render_to_string(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    width: u16,
    height: u16,
) -> String {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    render_with(model, keymap, presentation, area, &mut buf);
    buffer_to_string(&buf)
}

#[cfg(test)]
pub(crate) mod tests;
