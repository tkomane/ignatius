pub(crate) mod view;

use super::{
    Region, action_key_label, bound_key, focus_accent_style, hairline_rule, inset_empty_area,
    overlay_block_line, pane_block_line_with_motion, row_wave_progress, syntax_token,
};
use crate::app::completion::CompletionMenu;
use crate::app::editor::line_content_end;
use crate::app::model::{Focus, Model, RecoveryUnavailable};
use crate::diagnostics::redact_text;
use crate::query::completion::CompletionScope;
use crate::query::value::{display_width, pad_to_width, sanitize_for_display, truncate_to_width};
use crate::ui::glyphs::Icon;
use crate::ui::keymap::Keymap;
use crate::ui::layout::{
    LayoutMode, OverlayAnchor, Presentation, layout_mode, overlay_box, pane_geometry,
};
use crate::ui::theme::{Theme, Token};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use std::ops::Range;

/// The primary editor buffer's drawable text rectangle inside a pane rectangle.
pub(crate) fn primary_text_area(model: &Model, editor: Rect) -> Rect {
    let mut text_inner = super::inner_rect(editor);
    if text_inner.width == 0 || text_inner.height == 0 {
        return Rect::default();
    }
    if model.recovery_banner.is_some() && text_inner.height > 0 {
        text_inner.y = text_inner.y.saturating_add(1);
        text_inner.height = text_inner.height.saturating_sub(1);
    }
    let show_tab_bar = (model.buffers.count() > 1
        || model.buffers.split_mode != crate::buffer::EditorSplitMode::None)
        && text_inner.height > 2
        && text_inner.width >= 10;
    if show_tab_bar {
        text_inner.y = text_inner.y.saturating_add(1);
        text_inner.height = text_inner.height.saturating_sub(1);
    }
    match model.buffers.split_mode {
        crate::buffer::EditorSplitMode::Vertical if text_inner.width >= 40 => Rect::new(
            text_inner.x,
            text_inner.y,
            text_inner.width / 2,
            text_inner.height,
        ),
        crate::buffer::EditorSplitMode::Horizontal if text_inner.height >= 6 => Rect::new(
            text_inner.x,
            text_inner.y,
            text_inner.width,
            text_inner.height / 2,
        ),
        _ => text_inner,
    }
}

/// The editor's content rectangle in the current layout.
fn editor_content_area(model: &Model, area: Rect) -> Rect {
    pane_geometry(model, area)
        .editor
        .map_or_else(Rect::default, |pane| primary_text_area(model, pane))
}

struct CompletionLayout {
    popup: Rect,
    name_width: usize,
    use_rules: bool,
    candidates: Range<usize>,
}

impl CompletionLayout {
    fn candidate_row(&self, index: usize) -> Option<u16> {
        if !self.candidates.contains(&index) {
            return None;
        }
        let offset = u16::try_from(index - self.candidates.start).ok()?;
        Some(self.popup.y + 2 + u16::from(self.use_rules) + offset)
    }
}

fn completion_layout(
    model: &Model,
    menu: &CompletionMenu,
    presentation: &Presentation,
    area: Rect,
) -> Option<CompletionLayout> {
    if layout_mode(area) == LayoutMode::TooSmall {
        return None;
    }

    let inner = editor_content_area(model, area);
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let (line, _) = model.editor.position();
    let gutter = model.editor.line_count().to_string().len().max(2);
    let capacity = usize::from(inner.width).saturating_sub(gutter + 2);
    if capacity == 0 {
        return None;
    }
    let view = view::viewport(&model.editor, capacity);
    let offset = model
        .editor
        .scroll_row(model.editor.line_count(), inner.height as usize);
    let cursor_y = inner
        .y
        .saturating_add(u16::try_from(line.saturating_sub(1).saturating_sub(offset)).unwrap_or(0))
        .min(inner.y.saturating_add(inner.height.saturating_sub(1)));
    let cursor_x = inner
        .x
        .saturating_add(u16::try_from(gutter + 2 + view.caret_cell).unwrap_or(u16::MAX))
        .min(inner.x.saturating_add(inner.width.saturating_sub(1)));

    let psql = menu.result.scope == CompletionScope::PsqlCommands;
    let min_name_width = if psql { 1 } else { 12 };
    let name_width = menu
        .result
        .candidates
        .iter()
        .map(|candidate| display_width(&sanitize_for_display(candidate.display_label())))
        .max()
        .unwrap_or(min_name_width)
        .clamp(min_name_width, 28);
    let bounds = overlay_box(
        area,
        presentation,
        (u16::MAX, u16::MAX),
        5,
        OverlayAnchor::Center,
    );
    let (x, width) = if psql && area.width < crate::ui::MIN_COLUMNS {
        // Give the short command names room for their descriptions and cover
        // the clipped pane borders along the sides of the popup.
        (area.x, area.width)
    } else {
        let desired_width = u16::try_from(name_width.max(12) + 46).unwrap_or(bounds.width);
        let width = desired_width.clamp(28, 78).min(bounds.width);
        let left_limit = bounds.right().saturating_sub(width).max(bounds.x);
        (
            cursor_x.saturating_sub(1).clamp(bounds.x, left_limit),
            width,
        )
    };
    let max_height = bounds.height;
    let desired_height = u16::try_from(menu.result.candidates.len() + 7).unwrap_or(22);
    let height_cap = desired_height.clamp(5, 22).min(max_height);

    let below = cursor_y.saturating_add(1);
    let bottom = bounds.bottom();
    let space_below = bottom.saturating_sub(below);
    let space_above = cursor_y.saturating_sub(bounds.y);
    let (y, height) = if below.saturating_add(height_cap) <= bottom {
        (below, height_cap)
    } else if space_above >= height_cap {
        (cursor_y.saturating_sub(height_cap), height_cap)
    } else if space_below >= space_above && space_below >= 5 {
        (below, space_below.min(height_cap))
    } else if space_above >= 5 {
        let h = space_above.min(height_cap);
        (cursor_y.saturating_sub(h), h)
    } else if below.saturating_add(height_cap) <= bottom {
        (below, height_cap)
    } else {
        (bottom.saturating_sub(height_cap).max(bounds.y), height_cap)
    };
    let inner_rows = usize::from(height.saturating_sub(2));
    let use_rules = inner_rows >= 6;
    let chrome_rows = 3 + if use_rules { 2 } else { 0 };
    let candidate_rows = inner_rows.saturating_sub(1 + usize::from(use_rules));
    let visible_candidates = inner_rows
        .saturating_sub(chrome_rows)
        .max(1)
        .min(candidate_rows);
    Some(CompletionLayout {
        popup: Rect::new(x, y, width, height),
        name_width,
        use_rules,
        candidates: menu.visible_rows(visible_candidates),
    })
}

pub(super) fn completion_region_at(
    model: &Model,
    menu: &CompletionMenu,
    area: Rect,
    column: u16,
    row: u16,
) -> Option<Region> {
    let layout = completion_layout(model, menu, &model.presentation, area)?;
    if !super::in_rect(layout.popup, column, row) {
        return None;
    }
    let first_visible = layout.candidates.start;
    if column > layout.popup.x
        && column < layout.popup.right().saturating_sub(1)
        && let Some(index) = layout
            .candidates
            .clone()
            .find(|&index| layout.candidate_row(index) == Some(row))
    {
        return Some(Region::CompletionCandidate {
            index,
            first_visible,
        });
    }
    Some(Region::CompletionChrome { first_visible })
}

/// The completion candidates that have a drawable row in the current viewport.
pub(crate) fn completion_visible_rows(model: &Model, menu: &CompletionMenu) -> Range<usize> {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    completion_layout(model, menu, &model.presentation, area)
        .map_or(0..0, |layout| layout.candidates)
}

/// Whether the selected suggestion has a drawable row in the current viewport.
pub(crate) fn completion_candidate_visible(model: &Model, menu: &CompletionMenu) -> bool {
    completion_visible_rows(model, menu).contains(&menu.selected)
}

/// Draws the local completion menu next to the editor caret.
///
/// This is deliberately a static overlay. Completion is frequent keyboard
/// feedback, not a transition that needs to take attention away from the text
/// being written. The status lines carry the catalogue facts that colour or an
/// icon must never be asked to carry alone.
pub(crate) fn render_completion(
    model: &Model,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    let Some(menu) = &model.completion.menu else {
        return;
    };
    let Some(layout) = completion_layout(model, menu, presentation, area) else {
        return;
    };
    let CompletionLayout {
        popup,
        name_width,
        use_rules,
        ..
    } = layout;
    let unicode = !presentation.glyphs.is_ascii();
    ratatui::widgets::Clear.render(popup, buf);

    let content_width = usize::from(popup.width.saturating_sub(2));
    let psql = menu.result.scope == CompletionScope::PsqlCommands;
    let deferred = if psql {
        None
    } else {
        model.completion.catalog.deferral()
    };
    let scope = deferred.map_or_else(
        || menu.result.scope.label(),
        |reason| reason.hint().to_owned(),
    );
    let mut lines = vec![Line::from(Span::styled(
        truncate_to_width(&sanitize_for_display(&scope), content_width, unicode),
        presentation.theme.style(Token::Muted),
    ))];
    if use_rules {
        lines.push(Line::from(Span::styled(
            hairline_rule(presentation).repeat(content_width),
            presentation.theme.style(Token::Border),
        )));
    }
    for index in layout.candidates.clone() {
        let candidate = &menu.result.candidates[index];
        let marker = if index == menu.selected {
            if unicode { "▸" } else { ">" }
        } else {
            " "
        };
        let kind_icon = presentation.icon(candidate_kind_icon(candidate.kind));
        let icon_w = display_width(&kind_icon);
        let label_width = name_width.min(content_width.saturating_sub(8 + icon_w));
        let name = truncate_to_width(
            &sanitize_for_display(candidate.display_label()),
            label_width,
            unicode,
        );
        let name = pad_to_width(&name, label_width);
        let description = if psql {
            candidate.detail.clone().unwrap_or_default()
        } else {
            candidate.plain_detail()
        };
        let detail = truncate_to_width(
            &sanitize_for_display(&description),
            content_width.saturating_sub(label_width + 5 + icon_w),
            unicode,
        );
        let prefix_raw = format!("{marker} {kind_icon}{name}");
        let text = truncate_to_width(&format!("{prefix_raw}  {detail}"), content_width, unicode);
        if index == menu.selected {
            let padded = pad_to_width(&text, content_width);
            lines.push(Line::from(Span::styled(
                padded,
                presentation.theme.style(Token::Selection),
            )));
        } else {
            let kind_token = candidate_kind_token(candidate.kind);
            if text.len() > prefix_raw.len() && text.is_char_boundary(prefix_raw.len()) {
                lines.push(Line::from(vec![
                    Span::styled(
                        text[..prefix_raw.len()].to_owned(),
                        presentation.theme.style(kind_token),
                    ),
                    Span::styled(
                        text[prefix_raw.len()..].to_owned(),
                        presentation.theme.style(Token::Muted),
                    ),
                ]));
            } else {
                lines.push(Line::from(Span::styled(
                    text,
                    presentation.theme.style(kind_token),
                )));
            }
        }
    }
    if menu.result.candidates.is_empty() {
        lines.push(Line::from(Span::styled(
            if psql {
                "No matching psql commands."
            } else {
                "No candidates for this position."
            },
            presentation.theme.style(Token::Warning),
        )));
    }
    if use_rules {
        lines.push(Line::from(Span::styled(
            hairline_rule(presentation).repeat(content_width),
            presentation.theme.style(Token::Border),
        )));
    }
    let summary_sep = if unicode { " \u{00b7} " } else { " | " };
    // The psql menu keeps the active keys when the counts do not fit beside
    // the scope and selected command.
    if !psql || lines.len() + 2 <= usize::from(popup.height.saturating_sub(2)) {
        let shown = if psql {
            layout.candidates.len()
        } else {
            menu.result.candidates.len()
        };
        let mut summary = format!(
            "{shown} of {} shown, {} in scope",
            menu.result.matching_count, menu.result.total_count,
        );
        if !psql {
            let status = &model.completion.catalog;
            let freshness = compact_catalog_freshness(status);
            // What is missing comes first, because a narrow popup cuts the end.
            // The title says that a read was deferred, but not that the names
            // come from a cut one.
            if status.is_truncated() {
                summary = format!("{freshness}{summary_sep}{summary}");
            } else if deferred.is_none() {
                summary = format!("{summary}{summary_sep}{freshness}");
            }
        }
        lines.push(Line::from(Span::styled(
            truncate_to_width(&summary, content_width, unicode),
            presentation.theme.style(Token::Muted),
        )));
    }
    lines.push(completion_key_row(
        model,
        presentation,
        content_width,
        !psql || !menu.result.candidates.is_empty(),
    ));

    let mut title = format!("{}Complete", presentation.icon(Icon::Editor));
    if deferred.is_some() {
        title.push_str(summary_sep);
        title.push_str(crate::postgres::session::CatalogueDeferral::TITLE);
    }
    let title_line = Line::from(Span::styled(
        title,
        presentation
            .theme
            .style(Token::Focus)
            .add_modifier(Modifier::BOLD),
    ));
    Paragraph::new(lines)
        .block(overlay_block_line(title_line, presentation))
        .render(popup, buf);

    if let Some(sel_y) = layout.candidate_row(menu.selected) {
        let sel_style = presentation.theme.style(Token::Selection);
        for cx in (popup.x + 1)..popup.right().saturating_sub(1) {
            buf[(cx, sel_y)].set_style(sel_style);
        }
    }
}

/// Concise catalogue freshness label for the narrow completion popup footer so
/// timestamps never clip mid-year (`at 2...`).
fn compact_catalog_freshness(status: &crate::app::completion::CatalogStatus) -> String {
    use crate::app::completion::CatalogStatus;
    match status {
        // The names still come from the earlier, cut snapshot.
        CatalogStatus::Loading { previous, .. } | CatalogStatus::Deferred { previous, .. }
            if status.is_truncated() =>
        {
            let loaded_at = previous.as_ref().map_or("", |cached| cached.loaded_at());
            let time = extract_hhmm(loaded_at).unwrap_or("ready");
            let reloading = if status.is_loading() {
                ", reloading"
            } else {
                ""
            };
            format!("partial snapshot {time}{reloading}")
        }
        CatalogStatus::NotLoaded => "snapshot not loaded".to_owned(),
        CatalogStatus::Loading { .. } => "loading snapshot".to_owned(),
        CatalogStatus::Ready { catalog, loaded_at } => {
            // A name can be missing from a cut snapshot, so the list says so.
            let snapshot = if catalog.truncated {
                "partial snapshot"
            } else {
                "snapshot"
            };
            format!("{snapshot} {}", extract_hhmm(loaded_at).unwrap_or("ready"))
        }
        CatalogStatus::Deferred { .. } => "snapshot deferred".to_owned(),
        CatalogStatus::Unavailable { .. } => "snapshot unavailable".to_owned(),
    }
}

fn extract_hhmm(timestamp: &str) -> Option<&str> {
    let bytes = timestamp.as_bytes();
    if bytes.len() < 5 {
        return None;
    }
    for i in 0..=bytes.len() - 5 {
        let prev_is_digit = i > 0 && bytes[i - 1].is_ascii_digit();
        let next_is_digit = i + 5 < bytes.len() && bytes[i + 5].is_ascii_digit();
        if !prev_is_digit
            && !next_is_digit
            && bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2] == b':'
            && bytes[i + 3].is_ascii_digit()
            && bytes[i + 4].is_ascii_digit()
        {
            return timestamp.get(i..i + 5);
        }
    }
    None
}

/// The popup's keys as keycaps, the way the footer draws them, recessed onto
/// the popup's own surface. Each key comes from the active keymap, and a pair
/// that does not fit is left out whole rather than cut.
fn completion_key_row(
    model: &Model,
    presentation: &Presentation,
    width: usize,
    show_accept: bool,
) -> Line<'static> {
    use crate::app::message::{Action, Direction};
    let theme = &presentation.theme;
    let separator = if presentation.glyphs.is_ascii() {
        " | "
    } else {
        " \u{00b7} "
    };
    let separator_width = display_width(separator);
    let vertical = match (
        bound_key(model, &Action::Move(Direction::Up)),
        bound_key(model, &Action::Move(Direction::Down)),
    ) {
        (Some(up), Some(down)) => Some(format!("{up}/{down}")),
        (one, other) => one.or(other),
    };
    let pairs = [
        (
            show_accept
                .then(|| bound_key(model, &Action::Activate))
                .flatten(),
            "Accept",
        ),
        (bound_key(model, &Action::Dismiss), "Cancel"),
        (vertical, "Move"),
    ];
    let mut spans = Vec::new();
    let mut used = 0usize;
    for (key, label) in pairs {
        let Some(key) = key else { continue };
        let keycap = format!(" {key} ");
        let sep_w = if used > 0 { separator_width } else { 0 };
        let pair_width = sep_w + display_width(&keycap) + display_width(label);
        if used + pair_width > width {
            break;
        }
        if used > 0 {
            spans.push(Span::styled(separator, theme.style(Token::Border)));
        }
        spans.push(Span::styled(keycap, theme.recessed_pill(Token::Focus)));
        spans.push(Span::styled(label, theme.style(Token::Text)));
        used += pair_width;
    }
    Line::from(spans)
}

const fn candidate_kind_icon(kind: crate::query::completion::CandidateKind) -> Icon {
    use crate::query::completion::{CandidateKind, CatalogObjectKind};
    match kind {
        CandidateKind::Keyword => Icon::Keyword,
        CandidateKind::PsqlCommand => Icon::Editor,
        CandidateKind::Cte => Icon::SearchPath,
        CandidateKind::Column => Icon::Column,
        CandidateKind::Object(
            CatalogObjectKind::Table
            | CatalogObjectKind::ForeignTable
            | CatalogObjectKind::PartitionedTable,
        ) => Icon::Table,
        CandidateKind::Object(CatalogObjectKind::View) => Icon::View,
        CandidateKind::Object(CatalogObjectKind::MaterializedView) => Icon::MaterializedView,
        CandidateKind::Object(CatalogObjectKind::Sequence) => Icon::Sequence,
        CandidateKind::Object(CatalogObjectKind::Function) => Icon::Function,
    }
}

fn candidate_kind_token(kind: crate::query::completion::CandidateKind) -> Token {
    use crate::query::completion::{CandidateKind, CatalogObjectKind};
    match kind {
        CandidateKind::Keyword => Token::SyntaxKeyword,
        CandidateKind::PsqlCommand => Token::Info,
        CandidateKind::Cte => Token::Focus,
        CandidateKind::Column => Token::Text,
        CandidateKind::Object(CatalogObjectKind::Function) => Token::SyntaxNumber,
        CandidateKind::Object(_) => Token::Info,
    }
}
/// Draws the one-row crash recovery capsule above the buffer tab bar.
///
/// The wording is chosen from the journal itself: unsaved buffers get the
/// louder label, an untouched session keeps the quiet one. Either way the
/// counts, the keys and the two words carry the meaning without colour.
fn render_recovery_capsule(
    model: &Model,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    let Some(journal) = &model.recovery_banner else {
        return;
    };
    if area.width == 0 || area.height == 0 {
        return;
    }
    let theme = &presentation.theme;
    let unsaved = journal.unsaved_buffer_count();
    let (count, noun) = if unsaved > 0 {
        (unsaved, "UNSAVED BUFFER")
    } else {
        (journal.recoverable_buffer_count(), "OPEN BUFFER")
    };
    let plural = if count == 1 { "" } else { "S" };
    let truncated = journal.truncated_buffer_count();
    let truncated_suffix = if truncated > 0 {
        format!(", {truncated} TRUNCATED")
    } else {
        String::new()
    };
    let capsule_style = if unsaved > 0 {
        theme.capsule(Token::Warning)
    } else {
        theme.pill(Token::Focus)
    };
    let wide_label = format!("[CRASH RECOVERY: {count} {noun}{plural}{truncated_suffix}]");
    let medium_label = format!("[CRASH RECOVERY: {count} {noun}{plural}{truncated_suffix}]");
    let short_label = format!("[CRASH RECOVERY: {count}]");
    let minimal_label = format!("[RECOVERY: {count}]");

    // Degrade in steps that keep the label and the chord meaning. `^K` is the
    // conventional ASCII spelling of Ctrl+K when the full hint does not fit.
    let wide_width =
        wide_label.chars().count() + " [Ctrl+K r] Restore   [Ctrl+K d] Discard".chars().count();
    let medium_width = medium_label.chars().count() + " ^K r Restore  ^K d Discard".chars().count();
    let words_width = short_label.chars().count() + " ^K r Restore  ^K d Discard".chars().count();
    let letters_width = minimal_label.chars().count() + " ^K r/d".chars().count();
    let width = area.width as usize;

    let spans = if width >= wide_width {
        vec![
            Span::styled(wide_label, capsule_style),
            Span::raw(" "),
            Span::styled("[Ctrl+K r] ", theme.style(Token::Info)),
            Span::styled("Restore   ", theme.style(Token::Muted)),
            Span::styled("[Ctrl+K d] ", theme.style(Token::Info)),
            Span::styled("Discard", theme.style(Token::Muted)),
        ]
    } else if width >= medium_width {
        vec![
            Span::styled(medium_label, capsule_style),
            Span::raw(" "),
            Span::styled("^K r ", theme.style(Token::Info)),
            Span::styled("Restore  ", theme.style(Token::Muted)),
            Span::styled("^K d ", theme.style(Token::Info)),
            Span::styled("Discard", theme.style(Token::Muted)),
        ]
    } else if width >= words_width {
        vec![
            Span::styled(short_label, capsule_style),
            Span::raw(" "),
            Span::styled("^K r ", theme.style(Token::Info)),
            Span::styled("Restore  ", theme.style(Token::Muted)),
            Span::styled("^K d ", theme.style(Token::Info)),
            Span::styled("Discard", theme.style(Token::Muted)),
        ]
    } else if width >= letters_width {
        vec![
            Span::styled(minimal_label, capsule_style),
            Span::raw(" "),
            Span::styled("^K r/d", theme.style(Token::Info)),
        ]
    } else {
        vec![Span::styled(minimal_label, capsule_style)]
    };
    Line::from(spans).render(area, buf);
}

fn tab_pin_marker(pinned: bool, unicode: bool) -> &'static str {
    if !pinned {
        ""
    } else if unicode {
        "\u{25c6} "
    } else {
        "[P] "
    }
}

fn tab_item_width(label_width: usize, is_active: bool, is_secondary: bool) -> usize {
    if is_active {
        label_width + 3
    } else if is_secondary {
        label_width + 10
    } else {
        label_width + 1
    }
}

fn tab_window_width(start: usize, end: usize, total: usize, widths: &[usize]) -> usize {
    let left = if start > 0 { 2 } else { 0 };
    let right = if end < total { 2 } else { 0 };
    left + widths[start..end].iter().sum::<usize>() + right
}

struct TabHitSpan {
    index: usize,
    start_x: u16,
    end_x: u16,
}

struct TabBarLayout {
    tabs: Vec<TabHitSpan>,
    new_tab_start_x: u16,
    new_tab_end_x: u16,
    start: usize,
    end: usize,
    labels: Vec<String>,
    tab_budget: usize,
    overflow_overhead: usize,
    needs_truncate: bool,
}

fn use_editorial_tab_pills(presentation: &Presentation) -> bool {
    !presentation.glyphs.is_ascii()
        && presentation.theme.color
        && presentation.theme.depth.paints_surfaces()
        && presentation.theme.has_visible_stripe()
}

fn tab_bar_buffers_badge(model: &Model, editorial: bool) -> String {
    if editorial {
        format!(
            " Buffers {}/{} ",
            model.buffers.count(),
            crate::buffer::MAX_EDITOR_BUFFERS
        )
    } else {
        format!(
            "[BUFFERS: {}/{}]",
            model.buffers.count(),
            crate::buffer::MAX_EDITOR_BUFFERS
        )
    }
}

fn tab_bar_split_badge(model: &Model, editorial: bool) -> String {
    if editorial {
        format!(" Split {} ", model.buffers.split_mode.label())
    } else {
        format!("[SPLIT: {}]", model.buffers.split_mode.label())
    }
}

fn compute_tab_bar_layout(
    model: &Model,
    presentation: &Presentation,
    area: Rect,
) -> Option<TabBarLayout> {
    if area.width < 10 || area.height == 0 {
        return None;
    }
    let unicode = !presentation.glyphs.is_ascii();
    let editorial = use_editorial_tab_pills(presentation);
    let left_margin = usize::from(editorial && area.width >= 20);
    let split_active = model.buffers.split_mode != crate::buffer::EditorSplitMode::None;
    let buffers_badge = tab_bar_buffers_badge(model, editorial);
    let mut prefix_width = left_margin + display_width(&buffers_badge) + 1;
    if split_active {
        let split_badge = tab_bar_split_badge(model, editorial);
        prefix_width += display_width(&split_badge) + 1;
    }

    let total = model.buffers.buffers.len();
    let suffix = if editorial { " + " } else { "[+]" };
    if total == 0 {
        let start_x = area
            .x
            .saturating_add(u16::try_from(prefix_width).unwrap_or(u16::MAX));
        return Some(TabBarLayout {
            tabs: Vec::new(),
            new_tab_start_x: start_x,
            new_tab_end_x: start_x.saturating_add(3),
            start: 0,
            end: 0,
            labels: Vec::new(),
            tab_budget: 0,
            overflow_overhead: 0,
            needs_truncate: false,
        });
    }

    let tab_budget = usize::from(area.width).saturating_sub(prefix_width + display_width(suffix));
    let active_idx = model.buffers.active_idx.min(total.saturating_sub(1));

    let labels: Vec<String> = model
        .buffers
        .buffers
        .iter()
        .enumerate()
        .map(|(idx, b)| {
            let pin = tab_pin_marker(b.pinned, unicode);
            format!(
                "{pin}{}: {}",
                idx + 1,
                sanitize_for_display(&b.display_label())
            )
        })
        .collect();
    let widths: Vec<usize> = labels
        .iter()
        .enumerate()
        .map(|(idx, label)| {
            let is_active = idx == active_idx;
            let is_secondary = split_active && model.buffers.secondary_idx == Some(idx);
            tab_item_width(display_width(label), is_active, is_secondary)
        })
        .collect();

    let mut start = active_idx;
    let mut end = active_idx + 1;
    loop {
        let mut expanded = false;
        if end < total && tab_window_width(start, end + 1, total, &widths) <= tab_budget {
            end += 1;
            expanded = true;
        }
        if start > 0 && tab_window_width(start - 1, end, total, &widths) <= tab_budget {
            start -= 1;
            expanded = true;
        }
        if !expanded {
            break;
        }
    }

    let overflow_overhead = if start > 0 { 2 } else { 0 } + if end < total { 2 } else { 0 };
    let needs_truncate =
        start + 1 == end && tab_window_width(start, end, total, &widths) > tab_budget;

    let mut x = prefix_width + usize::from(start > 0) * 2;
    let mut tabs = Vec::with_capacity(end.saturating_sub(start));
    for (idx, raw_label) in labels.iter().enumerate().take(end).skip(start) {
        let is_active = idx == active_idx;
        let is_secondary = split_active && model.buffers.secondary_idx == Some(idx);
        let label_width = if needs_truncate {
            let max_label = tab_budget.saturating_sub(overflow_overhead + 3).max(4);
            display_width(&truncate_to_width(raw_label, max_label, unicode))
        } else {
            display_width(raw_label)
        };
        let item_w = tab_item_width(label_width, is_active, is_secondary);
        let pill_w = item_w.saturating_sub(1).max(1);
        let start_x = area.x.saturating_add(u16::try_from(x).unwrap_or(u16::MAX));
        let end_x = area
            .x
            .saturating_add(u16::try_from(x + pill_w).unwrap_or(u16::MAX));
        tabs.push(TabHitSpan {
            index: idx,
            start_x,
            end_x,
        });
        x += item_w;
    }
    x += usize::from(end < total) * 2;
    let new_tab_start_x = area.x.saturating_add(u16::try_from(x).unwrap_or(u16::MAX));
    let new_tab_end_x = new_tab_start_x.saturating_add(3);

    Some(TabBarLayout {
        tabs,
        new_tab_start_x,
        new_tab_end_x,
        start,
        end,
        labels,
        tab_budget,
        overflow_overhead,
        needs_truncate,
    })
}

pub(crate) fn tab_bar_hit(
    model: &Model,
    presentation: &Presentation,
    area: Rect,
    column: u16,
) -> Option<super::Region> {
    let layout = compute_tab_bar_layout(model, presentation, area)?;
    if column >= layout.new_tab_start_x && column < layout.new_tab_end_x {
        return Some(super::Region::NewEditorTab);
    }
    layout
        .tabs
        .into_iter()
        .find(|tab| column >= tab.start_x && column < tab.end_x)
        .map(|tab| super::Region::EditorTab { index: tab.index })
}

fn tab_glide_inks_are_legible(theme: &Theme) -> bool {
    let surface_alt = theme.rgb(Token::SurfaceAlt);
    [Token::Info, Token::Focus]
        .into_iter()
        .all(|token| theme.rgb(token).contrast(surface_alt) >= 4.5)
}

fn render_tab_bar(
    model: &Model,
    presentation: &Presentation,
    tab_glide: Option<f32>,
    area: Rect,
    buf: &mut Buffer,
) {
    let Some(layout) = compute_tab_bar_layout(model, presentation, area) else {
        return;
    };
    let theme = &presentation.theme;
    let unicode = !presentation.glyphs.is_ascii();
    let editorial = use_editorial_tab_pills(presentation);
    let split_active = model.buffers.split_mode != crate::buffer::EditorSplitMode::None;
    let mut spans = Vec::new();

    if editorial && area.width >= 20 {
        spans.push(Span::raw(" "));
    }
    let buffers_badge = tab_bar_buffers_badge(model, editorial);
    spans.push(Span::styled(
        buffers_badge,
        if editorial {
            theme.recessed_pill(Token::Muted)
        } else {
            theme.pill(Token::Muted)
        },
    ));
    spans.push(Span::raw(" "));

    if split_active {
        let split_badge = tab_bar_split_badge(model, editorial);
        spans.push(Span::styled(
            split_badge,
            if editorial {
                theme.recessed_pill(Token::Info)
            } else {
                theme.style(Token::Info).add_modifier(Modifier::BOLD)
            },
        ));
        spans.push(Span::raw(" "));
    }

    let total = model.buffers.buffers.len();
    let new_tab_span = if editorial {
        Span::styled(" + ", theme.recessed_pill(Token::Focus))
    } else {
        Span::styled("[+]", theme.style(Token::Focus))
    };
    if total == 0 {
        spans.push(new_tab_span);
        Line::from(spans).render(area, buf);
        return;
    }

    let active_idx = model.buffers.active_idx.min(total.saturating_sub(1));
    let start = layout.start;
    let end = layout.end;

    if start > 0 {
        spans.push(Span::styled("< ", theme.style(Token::Info)));
    }

    for (idx, raw_label) in layout.labels.iter().enumerate().take(end).skip(start) {
        let is_active = idx == active_idx;
        let is_secondary = split_active && model.buffers.secondary_idx == Some(idx);
        let is_pinned = model.buffers.buffers[idx].pinned;
        let pin_marker = tab_pin_marker(is_pinned, unicode);
        let label = if layout.needs_truncate {
            let max_label = layout
                .tab_budget
                .saturating_sub(layout.overflow_overhead + 3)
                .max(4);
            truncate_to_width(raw_label, max_label, unicode)
        } else {
            raw_label.clone()
        };

        if is_active {
            let mut active_style = theme.active_tab(Token::Focus);
            if let Some(progress) = tab_glide
                && theme.color
                && theme.depth.shows_transitions()
                && tab_glide_inks_are_legible(theme)
                && let Some(ink) = theme.mix(Token::Info, Token::Focus, progress)
            {
                active_style = active_style.fg(ink);
            }
            let (open_delim, close_delim) = if editorial { (" ", " ") } else { ("[", "]") };
            if is_pinned && tab_glide.is_none() && label.starts_with(pin_marker) {
                let rest = &label[pin_marker.len()..];
                spans.push(Span::styled(open_delim, active_style));
                spans.push(Span::styled(
                    pin_marker.to_owned(),
                    theme.active_tab(Token::Info),
                ));
                spans.push(Span::styled(format!("{rest}{close_delim}"), active_style));
            } else {
                spans.push(Span::styled(
                    format!("{open_delim}{label}{close_delim}"),
                    active_style,
                ));
            }
            spans.push(Span::raw(" "));
        } else if is_secondary {
            let secondary_text = if editorial {
                format!(" Split: {label} ")
            } else {
                format!("[SPLIT: {label}]")
            };
            spans.push(Span::styled(
                secondary_text,
                theme.recessed_pill(Token::Info),
            ));
            spans.push(Span::raw(" "));
        } else if is_pinned && label.starts_with(pin_marker) {
            let rest = &label[pin_marker.len()..];
            spans.push(Span::styled(
                pin_marker.to_owned(),
                theme.style(Token::Info),
            ));
            spans.push(Span::styled(format!("{rest} "), theme.style(Token::Text)));
        } else {
            spans.push(Span::styled(format!("{label} "), theme.style(Token::Muted)));
        }
    }

    if end < total {
        spans.push(Span::styled("> ", theme.style(Token::Info)));
    }

    spans.push(new_tab_span);

    Line::from(spans).render(area, buf);
}

#[allow(clippy::too_many_arguments)]
fn render_editor_buffer_pane(
    editor: &crate::app::editor::Editor,
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    inner: Rect,
    buf: &mut Buffer,
    is_active: bool,
    split_badge: Option<(usize, &str)>,
) {
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let theme = &presentation.theme;
    let focused = model.focus == Focus::Editor && is_active;
    let text = editor.text();

    if text.is_empty() {
        if is_active {
            let empty_area = inset_empty_area(inner);
            let keycap = theme.keycap(Token::Focus);
            let ctx = crate::app::discovery::context(model);
            let palette_key = action_key_label(keymap, &crate::app::Action::OpenPalette);
            let help_key = action_key_label(keymap, &crate::app::Action::ToggleHelp);
            let mut prose_lines = Vec::new();
            let mut hint_lines = Vec::new();
            match ctx.connection {
                crate::app::discovery::ConnectionPosture::Disconnected => {
                    prose_lines.push(Line::from(vec![
                        Span::styled(
                            presentation.glyphs.prefix(Icon::Warning),
                            theme.style(Token::Warning).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            "Connection required",
                            theme.style(Token::Warning).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    prose_lines.push(Line::from(Span::styled(
                        "Connect before running SQL. Results appear after a query.",
                        theme.style(Token::Muted),
                    )));
                    hint_lines.push(Line::from(vec![
                        Span::styled(format!(" {palette_key} "), keycap),
                        Span::styled(
                            "Command palette shows available actions.",
                            theme.style(Token::Info),
                        ),
                    ]));
                }
                crate::app::discovery::ConnectionPosture::Connecting => {
                    prose_lines.push(Line::from(vec![
                        Span::styled(
                            presentation.glyphs.prefix(Icon::Info),
                            theme.style(Token::Info).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            "Connecting",
                            theme.style(Token::Info).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    prose_lines.push(Line::from(Span::styled(
                        "The editor is ready. Wait for the connection before running SQL.",
                        theme.style(Token::Muted),
                    )));
                    hint_lines.push(Line::from(vec![
                        Span::styled(format!(" {help_key} "), keycap),
                        Span::styled(
                            "Help explains the keyboard while it connects.",
                            theme.style(Token::Info),
                        ),
                    ]));
                }
                crate::app::discovery::ConnectionPosture::Connected => {
                    let run_key = action_key_label(keymap, &crate::app::Action::RunBuffer);
                    prose_lines.push(Line::from(vec![
                        Span::styled(
                            presentation.glyphs.prefix(Icon::Editor),
                            theme.style(Token::Focus).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            "Start here",
                            theme.style(Token::Focus).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    prose_lines.push(Line::from(Span::styled(
                        "Type SQL in this editor.",
                        theme.style(Token::Text),
                    )));
                    hint_lines.push(Line::from(vec![
                        Span::styled(format!(" {run_key} "), keycap),
                        Span::styled(
                            "Run the buffer once SQL is ready.",
                            theme.style(Token::Info),
                        ),
                    ]));
                    hint_lines.push(Line::from(vec![
                        Span::styled(format!(" {palette_key} "), keycap),
                        Span::styled(
                            "Command palette answers what else is possible.",
                            theme.style(Token::Muted),
                        ),
                    ]));
                }
                crate::app::discovery::ConnectionPosture::Lost
                | crate::app::discovery::ConnectionPosture::Failed => {
                    prose_lines.push(Line::from(vec![
                        Span::styled(
                            presentation.glyphs.prefix(Icon::Warning),
                            theme.style(Token::Danger).add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            ctx.connection.label(),
                            theme.style(Token::Danger).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    prose_lines.push(Line::from(Span::styled(
                        "Reconnect before running SQL. Results remain from the last known query.",
                        theme.style(Token::Muted),
                    )));
                    hint_lines.push(Line::from(vec![
                        Span::styled(format!(" {palette_key} "), keycap),
                        Span::styled(
                            "Command palette shows safe actions.",
                            theme.style(Token::Info),
                        ),
                    ]));
                }
            }
            let min_needed = prose_lines.len().saturating_add(hint_lines.len());
            let show_separator =
                empty_area.height >= 6 && usize::from(empty_area.height) > min_needed;
            if show_separator {
                let rule_width = usize::from(empty_area.width).min(48);
                if rule_width > 0 {
                    prose_lines.push(Line::from(Span::styled(
                        hairline_rule(presentation).repeat(rule_width),
                        theme.style(Token::Border),
                    )));
                }
            }
            prose_lines.extend(hint_lines);
            Paragraph::new(prose_lines)
                .wrap(Wrap { trim: true })
                .render(empty_area, buf);
        } else {
            let badge = split_badge
                .map(|(idx, title)| format!("[SPLIT {}: {}]", idx + 1, sanitize_for_display(title)))
                .unwrap_or_else(|| "[SPLIT: empty buffer]".to_owned());
            let line = Line::from(vec![
                Span::styled(badge, theme.pill(Token::Info)),
                Span::raw(" "),
                Span::styled("(empty buffer)", theme.style(Token::Muted)),
            ]);
            Paragraph::new(vec![line]).render(inner, buf);
        }
        return;
    }

    let (content_area, single_row_badge) = if let Some((idx, title)) = split_badge {
        let badge = format!("[SPLIT {}: {}]", idx + 1, sanitize_for_display(title));
        let badge = truncate_to_width(
            &badge,
            usize::from(inner.width),
            !presentation.glyphs.is_ascii(),
        );
        if inner.height >= 2 {
            Line::from(Span::styled(badge, theme.pill(Token::Info)))
                .render(Rect::new(inner.x, inner.y, inner.width, 1), buf);
            (
                Rect::new(
                    inner.x,
                    inner.y.saturating_add(1),
                    inner.width,
                    inner.height.saturating_sub(1),
                ),
                None,
            )
        } else {
            (inner, Some(badge))
        }
    } else {
        (inner, None)
    };

    let lines: Vec<&str> = text.split('\n').collect();
    let gutter = lines.len().to_string().len().max(2);
    let (cursor_line, _) = editor.position();
    let capacity = usize::from(content_area.width).saturating_sub(gutter + 2);
    let cursor = editor.caret_line().1;
    let viewport = view::viewport(editor, capacity);

    let height = content_area.height as usize;
    let offset = editor.scroll_row(lines.len(), height);

    let syntax = crate::query::highlight::tokens(text);
    let delimiter_pair = if focused {
        crate::query::highlight::matching_delimiter_with_tokens(text, editor.cursor(), &syntax)
    } else {
        None
    };
    let format_ripple = if is_active {
        model.motion().format_ripple()
    } else {
        None
    };
    let visible_rows = height.min(lines.len().saturating_sub(offset)).max(1);
    let error_location = if is_active {
        model.error_location.as_ref()
    } else {
        None
    };
    let current = if is_active {
        crate::query::statements::statement_at(text, editor.cursor())
    } else {
        None
    };
    let find_matches = if is_active {
        model
            .find_replace
            .as_ref()
            .filter(|fr| !fr.query.is_empty())
            .map(|fr| {
                let (matches, _) = editor.find_matches(&fr.query, fr.case_sensitive);
                let active = (!matches.is_empty()).then(|| fr.active_match.min(matches.len() - 1));
                (matches, active)
            })
    } else {
        None
    };
    let marker = if presentation.glyphs.is_ascii() {
        "|"
    } else {
        "\u{258e}"
    };

    let mut line_start = 0usize;
    let mut active_cursor_y = None;

    for (index, raw_line) in lines.iter().enumerate() {
        let number = index + 1;
        let start = line_start;
        let line_feed_or_end = start + raw_line.len();
        line_start = line_feed_or_end + 1;
        if number <= offset || number > offset + height {
            continue;
        }
        let source = &text[start..line_content_end(text, line_feed_or_end)];

        let on_cursor_line = number == cursor_line;
        let visible_row = number - offset - 1;
        let y = content_area.y + u16::try_from(visible_row).unwrap_or(0);
        if focused && on_cursor_line {
            active_cursor_y = Some(y);
        }

        let in_statement = current
            .as_ref()
            .is_some_and(|s| start < s.end.max(s.start + 1) && line_feed_or_end >= s.start);
        let error_line = error_location.is_some_and(|location| location.line == number);
        let line_marker = if error_line {
            "!"
        } else if in_statement {
            marker
        } else {
            presentation.glyphs.column_rule()
        };
        let line_marker_token = if error_line {
            Token::Danger
        } else if in_statement {
            Token::Focus
        } else {
            Token::Border
        };
        let mut line_marker_style = theme.style(line_marker_token);
        if !error_line && let Some(progress) = format_ripple {
            let row_progress = row_wave_progress(progress, visible_row, visible_rows);
            if let Some(fg) = theme.mix(Token::Success, line_marker_token, row_progress) {
                line_marker_style = line_marker_style.fg(fg);
            }
        }
        let line_number_style = if on_cursor_line {
            if focused {
                theme.on_stripe(Token::Focus).add_modifier(Modifier::BOLD)
            } else {
                theme.style(Token::Header)
            }
        } else {
            theme.style(Token::Muted)
        };
        let mut spans = if error_line {
            // Attach `!` to the line number and leave one clear breathing cell
            // before `text_x = gutter + 2` so `1! SELECT` never collides while
            // keeping cursor and click column math identical.
            vec![
                Span::styled(format!("{number:>gutter$}"), line_number_style),
                Span::styled(line_marker, line_marker_style.add_modifier(Modifier::BOLD)),
                Span::raw(" "),
            ]
        } else {
            vec![
                Span::styled(format!("{number:>gutter$} "), line_number_style),
                Span::styled(line_marker, line_marker_style),
            ]
        };

        Line::from(std::mem::take(&mut spans))
            .render(Rect::new(content_area.x, y, content_area.width, 1), buf);
        if capacity == 0 {
            continue;
        }
        let text_x = content_area.x + u16::try_from(gutter + 2).unwrap_or(0);
        let line = view::LineView::project(
            source,
            viewport.offset,
            capacity,
            (number == cursor_line && is_active).then_some(cursor),
        );
        for unit in &line.units {
            let abs_start = start + unit.source.start;
            let abs_end = start + unit.source.end;
            let is_cursor = focused && number == cursor_line && unit.source.contains(&cursor);
            let match_state = find_matches.as_ref().and_then(|(matches, active)| {
                let idx = matches.partition_point(|r| r.end <= abs_start);
                matches
                    .get(idx)
                    .filter(|r| r.start < abs_end)
                    .map(|_| *active == Some(idx))
            });
            let in_error_token = error_location
                .and_then(|location| location.token.as_ref())
                .is_some_and(|token| abs_start < token.end && token.start < abs_end);
            let is_matching_delimiter =
                delimiter_pair.is_some_and(|(a, b)| abs_start == a || abs_start == b);
            let style = if is_cursor {
                theme.style(Token::Selection)
            } else if let Some(is_active_match) = match_state {
                if is_active_match {
                    theme.style(Token::Selection).add_modifier(Modifier::BOLD)
                } else {
                    theme
                        .style(Token::Focus)
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                }
            } else if in_error_token {
                theme.style(Token::Danger)
            } else if is_matching_delimiter {
                theme
                    .style(Token::Focus)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                theme.style(syntax_token(crate::query::highlight::kind_at(
                    &syntax, abs_start,
                )))
            };
            if let Some((cell, visible)) = unit.clipped(viewport.offset, capacity) {
                buf.set_stringn(
                    text_x + u16::try_from(cell).unwrap_or(0),
                    y,
                    visible,
                    capacity - cell,
                    style,
                );
            }
        }
        if focused && number == cursor_line && viewport.blank_caret {
            buf.set_stringn(
                text_x + u16::try_from(viewport.caret_cell).unwrap_or(0),
                y,
                " ",
                1,
                theme.style(Token::Selection),
            );
        }
    }

    if let Some(badge) = single_row_badge {
        let badge_w = display_width(&badge);
        if usize::from(content_area.width) > badge_w + 4 {
            let badge_x = content_area
                .x
                .saturating_add(content_area.width)
                .saturating_sub(u16::try_from(badge_w).unwrap_or(0));
            buf.set_stringn(
                badge_x,
                content_area.y,
                &badge,
                badge_w,
                theme.pill(Token::Info),
            );
        }
    }

    if let Some(cy) = active_cursor_y
        && let Some(stripe_bg) = theme.stripe().bg
    {
        let surface_pane_bg = theme
            .surface(Token::SurfacePane)
            .bg
            .unwrap_or(ratatui::style::Color::Reset);
        for x in content_area.x..content_area.x.saturating_add(content_area.width) {
            if buf[(x, cy)].bg == surface_pane_bg {
                buf[(x, cy)].set_bg(stripe_bg);
            }
        }
    }
}

const MODIFIED_TITLE_BADGE: &str = "  [modified]";
const UNSAVED_TITLE_BADGE: &str = " unsaved";

fn compact_editor_title_status(
    mut position: String,
    (line, column): (usize, usize),
    modified: bool,
    width: usize,
) -> (Option<String>, Option<&'static str>) {
    let position_width = display_width(&position);
    if modified {
        for badge in [MODIFIED_TITLE_BADGE, UNSAVED_TITLE_BADGE] {
            let pair_width = position_width + display_width(badge);
            if pair_width <= width {
                return (Some(position), Some(badge));
            }
            if pair_width == width + 1 {
                // Keep the full coordinates by using one space after Editor.
                position.remove(0);
                return (Some(position), Some(badge));
            }
        }
    } else if position_width <= width {
        return (Some(position), None);
    }

    let short_position = format!("  L{line} C{column}");
    let badge = modified
        .then_some(UNSAVED_TITLE_BADGE)
        .filter(|badge| display_width(badge) <= width);
    let position = (display_width(&short_position) + badge.map_or(0, display_width) <= width)
        .then_some(short_position);
    (position, badge)
}

pub(crate) fn render_editor(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let focused = model.focus == Focus::Editor;
    let (line, column) = model.editor.position();
    let lines_total = model.editor.line_count();
    let lines_noun = if lines_total == 1 { "line" } else { "lines" };
    let line_sep = if presentation.glyphs.is_ascii() {
        ", "
    } else {
        " \u{00b7} "
    };
    let focus_pulse = (focused && !model.reduced_motion && !presentation.reduced_motion)
        .then(|| model.motion().focus_pulse())
        .flatten();
    let tab_glide = (!model.reduced_motion && !presentation.reduced_motion)
        .then(|| model.motion().tab_glide())
        .flatten();
    let has_tab_bar_state = model.buffers.count() > 1
        || model.buffers.split_mode != crate::buffer::EditorSplitMode::None;
    let inner_height_est = area.height.saturating_sub(2);
    let after_recovery_est = if model.recovery_banner.is_some() && inner_height_est > 0 {
        inner_height_est.saturating_sub(1)
    } else {
        inner_height_est
    };
    let tab_bar_visible =
        has_tab_bar_state && after_recovery_est > 2 && area.width.saturating_sub(2) >= 10;

    let mut title_spans = Vec::new();
    if model.splits.zoomed && focused {
        title_spans.push(Span::styled("(zoomed) ", theme.style(Token::Info)));
    }
    let focus_style = focus_accent_style(theme, focus_pulse).add_modifier(Modifier::BOLD);
    let primary_style = if focused {
        focus_style
    } else {
        theme.style(Token::Header)
    };
    let editor_label = format!("{}Editor", presentation.icon(Icon::Editor));
    let pos_label = format!("  line {line}, column {column}");
    let line_count_suffix = format!("{line_sep}{lines_total} {lines_noun}");
    let split_badge = (!tab_bar_visible
        && model.buffers.split_mode != crate::buffer::EditorSplitMode::None)
        .then(|| format!("  [SPLIT: {}]", model.buffers.split_mode.label()));
    let buffers_badge = (!tab_bar_visible && model.buffers.count() > 1).then(|| {
        format!(
            "  [BUFFERS: {}/{}]",
            model.buffers.count(),
            crate::buffer::MAX_EDITOR_BUFFERS
        )
    });
    let prefix_width = 2
        + usize::from(presentation.spacing().title_padding) * 2
        + usize::from(focused) * 2
        + usize::from(model.splits.zoomed && focused) * 9
        + display_width(&editor_label);
    let width = usize::from(area.width);
    let recovery_notice = model.recovery_unavailable.and_then(|reason| {
        let labels = match reason {
            RecoveryUnavailable::SlotBusy => [
                "Recovery in use - save drafts or reopen with a different IGNATIUS_DATA_DIR",
                "Recovery in use - save drafts",
                "No recovery - save SQL",
                "Recovery off",
            ],
            RecoveryUnavailable::Storage => [
                "Recovery unavailable - save drafts and check the data directory",
                "Recovery unavailable - save drafts",
                "No recovery - save SQL",
                "Recovery off",
            ],
        };
        labels
            .into_iter()
            .find(|label| prefix_width + 2 + display_width(label) <= width)
    });
    let used_width = prefix_width + recovery_notice.map_or(0, |label| 2 + display_width(label));
    let modified = model.editor.is_modified();
    let modified_badge = modified.then_some(MODIFIED_TITLE_BADGE);
    let focus_badge = focused.then_some("  [focused]");
    let metadata_width = display_width(&pos_label)
        + split_badge.as_deref().map_or(0, display_width)
        + buffers_badge.as_deref().map_or(0, display_width)
        + modified_badge.map_or(0, display_width)
        + focus_badge.map_or(0, display_width);
    title_spans.push(Span::styled(editor_label, primary_style));
    if let Some(notice) = recovery_notice {
        title_spans.push(Span::raw("  "));
        title_spans.push(Span::styled(notice, theme.pill(Token::Warning)));
    }
    let mut remaining = width.saturating_sub(used_width);
    let (position, modified_badge) = if metadata_width <= remaining {
        (Some(pos_label), modified_badge)
    } else if recovery_notice.is_some() {
        (
            None,
            modified_badge.filter(|badge| display_width(badge) <= remaining),
        )
    } else {
        compact_editor_title_status(pos_label, (line, column), modified, remaining)
    };

    let focus_badge = if let Some(mut pos_text) = position {
        remaining -= display_width(&pos_text) + modified_badge.map_or(0, display_width);
        let mut fits = |label: &str| {
            let label_width = display_width(label);
            if label_width > remaining {
                return false;
            }
            remaining -= label_width;
            true
        };
        let split_badge = split_badge.filter(|badge| fits(badge));
        let buffers_badge = buffers_badge.filter(|badge| fits(badge));
        let focus_badge = focus_badge.filter(|badge| fits(badge));
        if fits(&line_count_suffix) {
            pos_text.push_str(&line_count_suffix);
        }
        title_spans.push(Span::styled(pos_text, theme.style(Token::Muted)));
        if let Some(badge) = split_badge {
            title_spans.push(Span::styled(
                badge,
                theme.style(Token::Info).add_modifier(Modifier::BOLD),
            ));
        }
        if let Some(badge) = buffers_badge {
            title_spans.push(Span::styled(badge, theme.style(Token::Muted)));
        }
        focus_badge
    } else {
        None
    };
    if let Some(badge) = modified_badge {
        let label = badge.trim_start();
        title_spans.push(Span::raw(&badge[..badge.len() - label.len()]));
        title_spans.push(Span::styled(label, theme.pill(Token::Warning)));
    }
    if let Some(badge) = focus_badge {
        title_spans.push(Span::styled(badge, focus_style));
    }

    let mut block =
        pane_block_line_with_motion(Line::from(title_spans), focused, focus_pulse, presentation);
    // The body border can carry a layout notice or Cancel cue. Leave it clear
    // for those and use the existing border row only when the editor has room.
    if area.height > 2
        && !model.phase.is_busy()
        && model.layout_notice.is_none()
        && let Some(name) = model.buffers.active_buffer().saved_query_name.as_deref()
    {
        let name = sanitize_for_display(&redact_text(name));
        let full = format!(" Save default {name} ");
        let available = usize::from(area.width.saturating_sub(2));
        let caption = if display_width(&full) <= available {
            full
        } else {
            " Save default set ".to_owned()
        };
        if display_width(&caption) <= available {
            block = block.title_bottom(Span::styled(caption, theme.style(Token::Info)));
        }
    }
    let inner = block.inner(area);
    block.render(area, buf);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut text_inner = inner;
    if model.recovery_banner.is_some() && text_inner.height > 0 {
        render_recovery_capsule(
            model,
            presentation,
            Rect::new(inner.x, inner.y, inner.width, 1),
            buf,
        );
        text_inner = Rect::new(
            inner.x,
            inner.y.saturating_add(1),
            inner.width,
            inner.height.saturating_sub(1),
        );
    }

    let show_tab_bar = (model.buffers.count() > 1
        || model.buffers.split_mode != crate::buffer::EditorSplitMode::None)
        && text_inner.height > 2
        && text_inner.width >= 10;

    let text_inner = if show_tab_bar {
        render_tab_bar(
            model,
            presentation,
            tab_glide,
            Rect::new(text_inner.x, text_inner.y, text_inner.width, 1),
            buf,
        );
        Rect::new(
            text_inner.x,
            text_inner.y.saturating_add(1),
            text_inner.width,
            text_inner.height.saturating_sub(1),
        )
    } else {
        text_inner
    };

    match model.buffers.split_mode {
        crate::buffer::EditorSplitMode::None => {
            render_editor_buffer_pane(
                &model.editor,
                model,
                keymap,
                presentation,
                text_inner,
                buf,
                true,
                None,
            );
        }
        crate::buffer::EditorSplitMode::Vertical if text_inner.width >= 40 => {
            let left_width = text_inner.width / 2;
            let sep_x = text_inner.x.saturating_add(left_width);
            let right_x = sep_x.saturating_add(1);
            let right_width = text_inner.width.saturating_sub(left_width + 1);

            let left_rect = Rect::new(text_inner.x, text_inner.y, left_width, text_inner.height);
            let right_rect = Rect::new(right_x, text_inner.y, right_width, text_inner.height);

            let sep_char = if presentation.glyphs.is_ascii() {
                "|"
            } else {
                "│"
            };
            for y in text_inner.y..text_inner.y.saturating_add(text_inner.height) {
                buf.set_stringn(sep_x, y, sep_char, 1, theme.style(Token::Border));
            }

            render_editor_buffer_pane(
                &model.editor,
                model,
                keymap,
                presentation,
                left_rect,
                buf,
                true,
                None,
            );

            if let Some(sec_buf) = model.buffers.secondary_buffer() {
                let sec_badge = model
                    .buffers
                    .secondary_idx
                    .map(|idx| (idx, sec_buf.title.as_str()));
                render_editor_buffer_pane(
                    &sec_buf.editor,
                    model,
                    keymap,
                    presentation,
                    right_rect,
                    buf,
                    false,
                    sec_badge,
                );
            }
        }
        crate::buffer::EditorSplitMode::Horizontal if text_inner.height >= 6 => {
            let top_height = text_inner.height / 2;
            let sep_y = text_inner.y.saturating_add(top_height);
            let bottom_y = sep_y.saturating_add(1);
            let bottom_height = text_inner.height.saturating_sub(top_height + 1);

            let top_rect = Rect::new(text_inner.x, text_inner.y, text_inner.width, top_height);
            let bottom_rect = Rect::new(text_inner.x, bottom_y, text_inner.width, bottom_height);

            let sep_char = if presentation.glyphs.is_ascii() {
                "-"
            } else {
                "\u{2500}"
            };
            for x in text_inner.x..text_inner.x.saturating_add(text_inner.width) {
                buf.set_stringn(x, sep_y, sep_char, 1, theme.style(Token::Border));
            }

            render_editor_buffer_pane(
                &model.editor,
                model,
                keymap,
                presentation,
                top_rect,
                buf,
                true,
                None,
            );

            if let Some(sec_buf) = model.buffers.secondary_buffer() {
                let sec_badge = model
                    .buffers
                    .secondary_idx
                    .map(|idx| (idx, sec_buf.title.as_str()));
                render_editor_buffer_pane(
                    &sec_buf.editor,
                    model,
                    keymap,
                    presentation,
                    bottom_rect,
                    buf,
                    false,
                    sec_badge,
                );
            }
        }
        _ => {
            render_editor_buffer_pane(
                &model.editor,
                model,
                keymap,
                presentation,
                text_inner,
                buf,
                true,
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests;
