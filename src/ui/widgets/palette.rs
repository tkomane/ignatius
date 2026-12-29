use super::{
    Region, hairline_rule, highlighted_sql_spans, input_cursor, overlay_block, overlay_block_line,
    overlays::RowWindow, painted_width, wrap_review_text,
};
use crate::app::message::{Action, Direction};
use crate::app::model::Model;
use crate::app::palette::{
    Palette, PaletteCommand, PaletteEntry, PsqlEditBlock, Purpose, theme_family_label,
};
use crate::config::ThemeChoice;
use crate::query::value::{display_width, sanitize_for_display, truncate_to_width};
use crate::ui::glyphs::Icon;
use crate::ui::keymap::Keymap;
use crate::ui::layout::Presentation;
use crate::ui::layout::{LayoutMode, OverlayAnchor, body_area, layout_mode, overlay_box};
use crate::ui::theme::{ColorDepth, Theme, Token};
use crate::ui::widgets::footer::PaletteFooterKeys;
use ratatui::buffer::{Buffer, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Widget, Wrap};

fn split_note_lines(text: &str) -> Vec<String> {
    text.split(". ")
        .map(|part| {
            if part.ends_with('.') {
                part.to_owned()
            } else {
                format!("{part}.")
            }
        })
        .collect()
}

fn standing_rows(palette: &Palette) -> usize {
    if palette.purpose == Purpose::PreparePsql {
        // Reserve the action row even when Stage is unavailable.
        1
    } else if palette.only_keeps_saved_query() {
        0
    } else {
        palette
            .purpose
            .standing_note()
            .map_or(0, |note| split_note_lines(note).len())
    }
}

fn palette_row_layout(
    palette: &Palette,
    presentation: &Presentation,
    area: Rect,
) -> (Rect, Vec<String>, usize, usize) {
    let box_area = palette_box(palette, presentation, area);
    let inner_h = usize::from(box_area.height.saturating_sub(2));
    let saved_review = palette.purpose.is_saved_file_review();
    let mut notes = match palette.purpose {
        Purpose::ConfirmSavedRemoval | Purpose::ConfirmSavedReplacement => {
            saved_file_review_lines(palette, box_area)
                .unwrap_or_else(|| vec!["Resize to see the full filename".into()])
        }
        // Keep the preview row in the same place while selection and filtering change.
        Purpose::PreparePsql => vec![String::new()],
        _ => palette
            .context_note
            .as_deref()
            .map(split_note_lines)
            .unwrap_or_default(),
    };
    let standing = standing_rows(palette);
    // The confirmation reserves one input row and both action rows.
    let avail_for_notes = inner_h.saturating_sub(if saved_review { 3 } else { 2 });
    if palette.purpose == Purpose::Commands {
        // Keep the filter, a match and the standing rail. A context row can
        // carry a second shortcut when two complete pairs need separate rows.
        let context_rows = avail_for_notes.saturating_sub(standing);
        notes.truncate(context_rows);
        if notes.is_empty() && context_rows > 0 {
            notes.push(String::new());
        }
    } else {
        notes.truncate(avail_for_notes);
    }
    let effective_standing = standing.min(avail_for_notes.saturating_sub(notes.len()));
    let visible = inner_h
        .saturating_sub(1 + notes.len() + effective_standing)
        .max(1);
    (box_area, notes, effective_standing, visible)
}

fn saved_file_review_lines(palette: &Palette, box_area: Rect) -> Option<Vec<String>> {
    let name = palette.context_note.as_deref()?;
    let lines = wrap_review_text(name, usize::from(box_area.width.saturating_sub(3)));
    (!lines.is_empty() && lines.len() <= usize::from(box_area.height.saturating_sub(5)))
        .then_some(lines)
}

pub(crate) fn saved_file_review_visible(
    palette: &Palette,
    presentation: &Presentation,
    area: Rect,
) -> bool {
    layout_mode(area) != LayoutMode::TooSmall
        && palette.purpose.is_saved_file_review()
        && saved_file_review_lines(palette, palette_box(palette, presentation, area)).is_some()
}

pub(crate) fn palette_box(palette: &Palette, presentation: &Presentation, area: Rect) -> Rect {
    if palette.purpose == Purpose::RemovePsql {
        return psql_removal_layout(palette, presentation, area)
            .map_or_else(Rect::default, |review| review.frame);
    }
    palette_bounds(palette, presentation, area)
}

fn dismiss_control(purpose: Purpose, frame: Rect) -> Option<(Rect, &'static str)> {
    if purpose.is_saved_file_review() {
        return None;
    }
    let (label, width) = if purpose == Purpose::RemovePsql {
        ("[Keep]", 6)
    } else {
        ("[Close]", 7)
    };
    (frame.height > 0 && frame.width > width + 2).then(|| {
        (
            Rect::new(frame.right() - width - 1, frame.y, width, 1),
            label,
        )
    })
}

const PREPARE_ARGUMENTS_BUTTON: &str = "[Arguments]";

fn prepare_arguments_button(frame: Rect) -> Rect {
    let width = PREPARE_ARGUMENTS_BUTTON.len() as u16;
    Rect::new(frame.right() - 1 - width, frame.bottom() - 2, width, 1)
}

fn saved_file_close_strip(purpose: Purpose, frame: Rect, area: Rect) -> Option<Rect> {
    (purpose.is_saved_file_review()
        && (frame.bottom() == area.bottom() || purpose == Purpose::ConfirmSavedReplacement)
        && frame.height > 0
        && frame.width > 2)
        .then(|| Rect::new(frame.x + 1, frame.bottom() - 1, frame.width - 2, 1))
}

fn palette_bounds(palette: &Palette, presentation: &Presentation, area: Rect) -> Rect {
    let minimum = if matches!(
        palette.purpose,
        Purpose::ConfirmSavedRemoval | Purpose::ConfirmSavedReplacement | Purpose::RemovePsql
    ) {
        crate::ui::USABLE_ROWS
    } else {
        let notes = if palette.purpose == Purpose::PreparePsql {
            1
        } else {
            palette
                .context_note
                .as_deref()
                .map_or(0, |note| split_note_lines(note).len())
        };
        let standing = standing_rows(palette);
        // Keep two filenames available for comparison at the smallest size.
        let frame_and_matches = if palette.purpose == Purpose::SavedQueries {
            5
        } else {
            4
        };
        u16::try_from(notes + standing)
            .unwrap_or(u16::MAX)
            .saturating_add(frame_and_matches)
    };
    let target_height = ((u32::from(area.height) * 4 / 5) as u16).max(minimum);
    let wide = palette.supports_preview() || palette.purpose == Purpose::RemovePsql;
    let max_width = if wide && area.width >= crate::ui::MIN_COLUMNS {
        area.width.saturating_sub(4).clamp(76, 96).min(area.width)
    } else {
        76
    };
    let frame = overlay_box(
        area,
        presentation,
        (max_width, target_height),
        minimum,
        OverlayAnchor::Top,
    );
    if palette.purpose == Purpose::Commands {
        frame.intersection(body_area(area))
    } else {
        frame
    }
}

struct PsqlRemovalLayout {
    frame: Rect,
    command: Rect,
    lines: Vec<String>,
    offset: usize,
    max_offset: usize,
}

impl PsqlRemovalLayout {
    fn ready(&self) -> bool {
        self.offset == self.max_offset
    }

    fn action_row(&self) -> Rect {
        Rect::new(
            self.frame.x + 1,
            self.command.bottom(),
            self.frame.width - 2,
            1,
        )
    }
}

fn psql_removal_layout(
    palette: &Palette,
    presentation: &Presentation,
    area: Rect,
) -> Option<PsqlRemovalLayout> {
    if palette.purpose != Purpose::RemovePsql || layout_mode(area) == LayoutMode::TooSmall {
        return None;
    }
    palette.entries.first()?;
    let directive = palette.context_note.as_deref()?;
    // Two border rows and two review rows leave the rest for the command.
    const CHROME_ROWS: u16 = 4;
    let bounds = palette_bounds(palette, presentation, area);
    let command_width = bounds.width.saturating_sub(4);
    if command_width == 0 || bounds.height <= CHROME_ROWS {
        return None;
    }
    let lines = wrap_review_text(&format!("Command  {directive}"), usize::from(command_width));
    let required = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(CHROME_ROWS);
    let frame = Rect {
        height: bounds.height.min(required),
        ..bounds
    };
    let command = Rect::new(
        frame.x + 2,
        frame.y + 1,
        command_width,
        frame.height - CHROME_ROWS,
    );
    let max_offset = lines.len().saturating_sub(usize::from(command.height));
    Some(PsqlRemovalLayout {
        frame,
        command,
        lines,
        offset: palette.review_scroll.min(max_offset),
        max_offset,
    })
}

/// Whether the removal action is visible below the last wrapped command row.
pub(crate) fn psql_removal_ready(
    palette: &Palette,
    presentation: &Presentation,
    area: Rect,
) -> bool {
    psql_removal_layout(palette, presentation, area).is_some_and(|layout| layout.ready())
}

/// Maps review navigation to a bounded wrapped-command row offset.
pub(crate) fn psql_removal_scroll(
    palette: &Palette,
    presentation: &Presentation,
    area: Rect,
    action: &Action,
) -> Option<usize> {
    let destination: fn(&PsqlRemovalLayout) -> usize = match action {
        Action::Move(Direction::Up) => |layout| layout.offset.saturating_sub(1),
        Action::Move(Direction::Down) => |layout| layout.offset.saturating_add(1),
        Action::MovePage(Direction::Up) => |layout| {
            layout
                .offset
                .saturating_sub(usize::from(layout.command.height))
        },
        Action::MovePage(Direction::Down) => |layout| {
            layout
                .offset
                .saturating_add(usize::from(layout.command.height))
        },
        Action::MoveLineStart | Action::MoveBufferStart => |_| 0,
        Action::MoveLineEnd | Action::MoveBufferEnd => |layout| layout.max_offset,
        _ => return None,
    };
    let layout = psql_removal_layout(palette, presentation, area)?;
    Some(destination(&layout).min(layout.max_offset))
}

/// The number of visible match rows in the palette overlay.
pub(crate) fn visible_rows(
    palette: &crate::app::palette::Palette,
    presentation: &Presentation,
    area: Rect,
) -> usize {
    if palette.purpose == Purpose::RemovePsql {
        return usize::from(psql_removal_ready(palette, presentation, area));
    }
    palette_row_layout(palette, presentation, area).3
}

/// Resolves a painted dismiss control or match row within the palette.
pub(crate) fn hit_region(
    palette: &Palette,
    model: &Model,
    presentation: &Presentation,
    area: Rect,
    column: u16,
    row: u16,
) -> Option<Region> {
    if layout_mode(area) == LayoutMode::TooSmall {
        return None;
    }
    let hits_dismiss = |frame| {
        model.mouse_enabled
            && dismiss_control(palette.purpose, frame)
                .map(|(control, _)| control)
                .or_else(|| saved_file_close_strip(palette.purpose, frame, area))
                .is_some_and(|control| super::in_rect(control, column, row))
    };
    if palette.purpose == Purpose::RemovePsql {
        let layout = psql_removal_layout(palette, presentation, area)?;
        if hits_dismiss(layout.frame) {
            return Some(Region::PaletteDismiss);
        }
        let action = layout.action_row();
        return (model.mouse_enabled
            && layout.ready()
            && row == action.y
            && (action.x..action.right()).contains(&column)
            && palette.psql_edit_check(model, palette.entries.first()?) == Some(Ok(())))
        .then_some(Region::ConfirmPsqlRemoval { target: action });
    }
    let (palette_area, note_lines, standing, visible) =
        palette_row_layout(palette, presentation, area);
    if hits_dismiss(palette_area) {
        return Some(Region::PaletteDismiss);
    }
    if palette.purpose == Purpose::PreparePsql
        && standing > 0
        && model.mouse_enabled
        && super::in_rect(prepare_arguments_button(palette_area), column, row)
        && palette
            .selected_entry()
            .is_some_and(|entry| palette.prepare_arguments_available(model, &entry))
    {
        return Some(Region::PaletteArguments);
    }
    let inner = Rect {
        x: palette_area.x.saturating_add(1),
        y: palette_area.y.saturating_add(1),
        width: palette_area.width.saturating_sub(2),
        height: palette_area.height.saturating_sub(2),
    };
    if column < inner.x
        || column >= inner.x.saturating_add(inner.width)
        || row < inner.y
        || row >= inner.y.saturating_add(inner.height)
    {
        return None;
    }

    if palette.supports_preview() && area.width >= crate::ui::MIN_COLUMNS && inner.width >= 56 {
        let preview_width = inner.width * 60 / 100;
        let list_width = inner.width.saturating_sub(preview_width);
        if column >= inner.x.saturating_add(list_width) {
            return None;
        }
    }

    let matches = palette.matches();
    let offset = palette.window_start(visible);
    let first_item = inner
        .y
        .saturating_add(1)
        .saturating_add(u16::try_from(note_lines.len()).unwrap_or(u16::MAX));
    if row < first_item {
        return None;
    }
    let position = usize::from(row.saturating_sub(first_item));
    if position >= visible {
        return None;
    }
    let index = offset.saturating_add(position);
    let entry = matches.get(index)?;
    if replacement_blocked(entry, palette, model, presentation, area).is_some() {
        return None;
    }
    Some(Region::OverlayItem { index })
}

fn replacement_blocked(
    entry: &PaletteEntry,
    palette: &Palette,
    model: &Model,
    presentation: &Presentation,
    area: Rect,
) -> Option<&'static str> {
    let PaletteCommand::ReplaceSavedQuery { source, .. } = &entry.command else {
        return None;
    };
    if *source != model.editor_submission(None) {
        Some("Editor changed. Reopen Save.")
    } else if !saved_file_review_visible(palette, presentation, area) {
        Some("Resize to enable Replace")
    } else {
        None
    }
}

#[cfg(test)]
fn hit_row(
    palette: &Palette,
    presentation: &Presentation,
    area: Rect,
    column: u16,
    row: u16,
) -> Option<usize> {
    let mut model = Model::new(10);
    model.mouse_enabled = false;
    match hit_region(palette, &model, presentation, area, column, row) {
        Some(Region::OverlayItem { index }) => Some(index),
        _ => None,
    }
}

fn push_preview_hairline(
    preview_lines: &mut Vec<Line<'static>>,
    preview_w: u16,
    presentation: &Presentation,
    theme: &Theme,
) {
    if !preview_lines.is_empty() && preview_w >= 8 {
        let rule_w = usize::from(preview_w).min(44);
        preview_lines.push(Line::from(Span::styled(
            hairline_rule(presentation).repeat(rule_w),
            theme.style(Token::Border),
        )));
    }
}

const fn purpose_icon(purpose: crate::app::palette::Purpose) -> Icon {
    use crate::app::palette::Purpose;
    match purpose {
        Purpose::Commands => Icon::Key,
        Purpose::GoTo => Icon::SearchPath,
        Purpose::History => Icon::Clock,
        Purpose::Dependencies => Icon::Schema,
        Purpose::SavedQueries
        | Purpose::RemoveSavedQueries
        | Purpose::ConfirmSavedRemoval
        | Purpose::ConfirmSavedReplacement
        | Purpose::PreparePsql
        | Purpose::RemovePsql
        | Purpose::StatementOutline
        | Purpose::EditorBuffers => Icon::Editor,
        Purpose::ResultControls
        | Purpose::ResultColumns
        | Purpose::ResultColumnJump
        | Purpose::ExportFormats => Icon::Rows,
        Purpose::Connections | Purpose::SetSessionIsolation | Purpose::BeginWithIsolation => {
            Icon::Database
        }
    }
}

fn palette_title_line(
    palette: &crate::app::palette::Palette,
    presentation: &Presentation,
    budget: usize,
    has_matches: bool,
) -> Line<'static> {
    let theme = &presentation.theme;
    let raw = palette.purpose.title().trim();
    let (primary, instructions) = raw.split_once("  ").unwrap_or((raw, ""));
    let icon = presentation.icon(purpose_icon(palette.purpose));
    let title = truncate_to_width(
        &format!("{icon}{primary}"),
        budget,
        !presentation.glyphs.is_ascii(),
    );
    let remaining = budget.saturating_sub(display_width(&title) + 2);
    let instructions = if !has_matches && palette.purpose.requires_match_to_accept() {
        ""
    } else if display_width(instructions) <= remaining {
        instructions
    } else {
        instructions
            .split(',')
            .next()
            .filter(|first| display_width(first) <= remaining)
            .unwrap_or("")
    };
    let mut spans = vec![Span::styled(
        title,
        theme.style(Token::Focus).add_modifier(Modifier::BOLD),
    )];
    if !instructions.is_empty() {
        spans.push(Span::styled(
            format!("  {instructions}"),
            theme.style(Token::Muted),
        ));
    }
    Line::from(spans)
}

fn render_palette_frame(
    palette: &Palette,
    presentation: &Presentation,
    frame: Rect,
    buf: &mut Buffer,
    mouse_enabled: bool,
    has_matches: bool,
) {
    let control = mouse_enabled
        .then(|| dismiss_control(palette.purpose, frame))
        .flatten();
    let title_width = control.map_or(frame.width, |(control, _)| {
        control.x.saturating_sub(frame.x)
    });
    let budget = usize::from(title_width)
        .saturating_sub(2 + 2 * usize::from(presentation.spacing().title_padding));
    overlay_block_line(
        palette_title_line(palette, presentation, budget, has_matches),
        presentation,
    )
    .render(frame, buf);
    if let Some((area, label)) = control {
        super::render_pointer_button(label, presentation, area, buf);
    }
}

fn render_spotlight_input(
    palette: &crate::app::palette::Palette,
    match_count: usize,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let theme = &presentation.theme;
    let unicode = !presentation.glyphs.is_ascii();
    let prompt = format!(" {} ", presentation.glyphs.search_prompt());
    let count_label = match_count_label(match_count);
    let count_width = display_width(&count_label);
    let prompt_width = display_width(&prompt);
    let right_pad = usize::from(area.width >= 20);
    let query_budget =
        usize::from(area.width).saturating_sub(prompt_width + 1 + count_width + 2 + right_pad);
    let clean_query = sanitize_for_display(&palette.query);
    let shown_query = if display_width(&clean_query) <= query_budget {
        clean_query
    } else {
        truncate_to_width(&clean_query, query_budget, unicode)
    };
    // An empty query says what typing does, in the quietest ink, and only
    // when it fits beside the count.
    let placeholder = (shown_query.is_empty() && display_width(PLACEHOLDER) < query_budget)
        .then_some(PLACEHOLDER);
    let left_width = prompt_width
        + display_width(&shown_query)
        + 1
        + placeholder.map_or(0, |text| display_width(text) + 1);
    let mut spans = vec![
        Span::styled(
            prompt,
            theme.on_stripe(Token::Focus).add_modifier(Modifier::BOLD),
        ),
        Span::styled(shown_query, theme.on_stripe(Token::Text)),
        Span::styled(input_cursor(presentation), theme.on_stripe(Token::Focus)),
    ];
    if let Some(text) = placeholder {
        spans.push(Span::styled(
            format!(" {text}"),
            theme.on_stripe(Token::Muted),
        ));
    }
    let total_width = usize::from(area.width);
    if left_width + 2 + count_width + right_pad <= total_width {
        let gap = total_width - left_width - count_width - right_pad;
        spans.push(Span::styled(" ".repeat(gap), theme.stripe()));
        spans.push(Span::styled(count_label, theme.on_stripe(Token::Muted)));
        if right_pad == 1 {
            spans.push(Span::styled(" ", theme.stripe()));
        }
    } else if left_width + 2 + count_width <= total_width {
        spans.push(Span::styled(
            format!("  {count_label}"),
            theme.on_stripe(Token::Muted),
        ));
    }
    Paragraph::new(Line::from(spans))
        .style(theme.stripe())
        .render(area, buf);
}

/// What an empty palette query says.
const PLACEHOLDER: &str = "Type to filter";

/// The match count in words, singular when there is exactly one.
fn match_count_label(count: usize) -> String {
    if count == 1 {
        "1 match".to_owned()
    } else {
        format!("{count} matches")
    }
}

fn matched_label_spans(label: &str, query: &str, theme: &Theme) -> Vec<Span<'static>> {
    let trimmed = query.trim();
    let base_style = theme.style(Token::Text);
    if trimmed.is_empty() || label.is_empty() {
        return vec![Span::styled(label.to_owned(), base_style)];
    }

    let chars: Vec<(usize, usize, char)> = label
        .char_indices()
        .map(|(start, ch)| {
            (
                start,
                start + ch.len_utf8(),
                ch.to_lowercase().next().unwrap_or(ch),
            )
        })
        .collect();
    let needle: Vec<char> = trimmed
        .chars()
        .map(|ch| ch.to_lowercase().next().unwrap_or(ch))
        .collect();
    if needle.is_empty() || needle.len() > chars.len() {
        return vec![Span::styled(label.to_owned(), base_style)];
    }

    let mut matched = vec![false; chars.len()];
    let mut found_contiguous = false;
    let mut idx = 0;
    while idx + needle.len() <= chars.len() {
        if (0..needle.len()).all(|k| chars[idx + k].2 == needle[k]) {
            matched[idx..idx + needle.len()].fill(true);
            found_contiguous = true;
            idx += needle.len();
        } else {
            idx += 1;
        }
    }

    if !found_contiguous {
        let raw: Vec<char> = label.chars().collect();
        let position_score = |index: usize| -> i32 {
            let boundary = index == 0
                || matches!(raw.get(index - 1), Some('_' | '.' | ' ' | '-' | '/'))
                || (raw[index].is_uppercase()
                    && raw.get(index - 1).is_some_and(char::is_ascii_lowercase));
            10 + if boundary { 14 } else { 0 }
        };
        const UNMATCHED: i32 = i32::MIN / 4;
        let n = needle.len();
        let m = chars.len();
        let mut dp = vec![vec![UNMATCHED; m]; n];
        let mut prev = vec![vec![None; m]; n];
        for (i, needle_ch) in needle.iter().enumerate() {
            let mut best_gap = UNMATCHED;
            let mut best_gap_idx = None;
            for j in 0..m {
                if i > 0 && j >= 2 && dp[i - 1][j - 2] > best_gap {
                    best_gap = dp[i - 1][j - 2];
                    best_gap_idx = Some(j - 2);
                }
                if chars[j].2 != *needle_ch {
                    continue;
                }
                if i == 0 {
                    dp[0][j] = position_score(j);
                } else {
                    let consec = if j > 0 && dp[i - 1][j - 1] > UNMATCHED {
                        dp[i - 1][j - 1] + 18
                    } else {
                        UNMATCHED
                    };
                    if consec >= best_gap && consec > UNMATCHED {
                        dp[i][j] = consec + position_score(j);
                        prev[i][j] = Some(j - 1);
                    } else if best_gap > UNMATCHED {
                        dp[i][j] = best_gap + position_score(j);
                        prev[i][j] = best_gap_idx;
                    }
                }
            }
        }
        if let Some((mut j, _)) = dp[n - 1]
            .iter()
            .enumerate()
            .max_by_key(|&(_, &score)| score)
            .filter(|&(_, &score)| score > UNMATCHED)
        {
            for i in (0..n).rev() {
                matched[j] = true;
                if i > 0 {
                    let Some(p) = prev[i][j] else {
                        break;
                    };
                    j = p;
                }
            }
        }
    }

    if !label.is_ascii() {
        // Ratatui shapes each span separately, so style the whole grapheme.
        let source = Span::raw(label);
        let mut start = 0;
        for grapheme in source.styled_graphemes(Style::default()) {
            let end = start + grapheme.symbol.chars().count();
            let cluster = &mut matched[start..end];
            if cluster.iter().any(|&is_match| is_match) {
                cluster.fill(true);
            }
            start = end;
        }
    }

    let highlight_style = theme
        .style(Token::Focus)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    let mut spans = Vec::new();
    let mut run_start = 0usize;
    while run_start < chars.len() {
        let is_match = matched[run_start];
        let mut run_end = run_start + 1;
        while run_end < chars.len() && matched[run_end] == is_match {
            run_end += 1;
        }
        let byte_start = chars[run_start].0;
        let byte_end = chars[run_end - 1].1;
        spans.push(Span::styled(
            label[byte_start..byte_end].to_owned(),
            if is_match {
                highlight_style
            } else {
                base_style
            },
        ));
        run_start = run_end;
    }
    spans
}

fn truncate_styled_spans(
    spans: Vec<Span<'static>>,
    budget: usize,
    unicode: bool,
    ellipsis_style: Style,
) -> (Vec<Span<'static>>, usize) {
    use unicode_width::UnicodeWidthChar;

    if budget == 0 {
        return (Vec::new(), 0);
    }
    let ellipsis = if unicode { "\u{2026}" } else { "..." };
    let ellipsis_w = display_width(ellipsis);
    if budget <= ellipsis_w {
        let joined: String = spans.iter().map(|s| s.content.as_ref()).collect();
        let clipped = truncate_to_width(&joined, budget, unicode);
        let w = display_width(&clipped);
        return (vec![Span::styled(clipped, ellipsis_style)], w);
    }
    let prefix_budget = budget - ellipsis_w;
    let mut out = Vec::new();
    let mut used = 0usize;
    for span in spans {
        if used >= prefix_budget {
            break;
        }
        let mut piece = String::new();
        for ch in span.content.chars() {
            let cw = ch.width().unwrap_or(0);
            if used + cw > prefix_budget {
                used = prefix_budget;
                break;
            }
            piece.push(ch);
            used += cw;
        }
        if !piece.is_empty() {
            out.push(Span::styled(piece, span.style));
        }
        if used >= prefix_budget {
            break;
        }
    }
    let actual_prefix_w: usize = out.iter().map(|s| display_width(s.content.as_ref())).sum();
    out.push(Span::styled(ellipsis.to_owned(), ellipsis_style));
    (out, actual_prefix_w + ellipsis_w)
}

fn push_wrapped_stripe_sql_lines(
    preview_lines: &mut Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    preview_w: usize,
    theme: &Theme,
) {
    let stripe = theme.stripe();
    if preview_w == 0 {
        preview_lines.push(Line::from(spans).style(stripe));
        return;
    }

    let mut cells: Vec<(char, Style, usize)> = Vec::new();
    for span in spans {
        for ch in span.content.chars() {
            let mut buf = [0u8; 4];
            let w = display_width(ch.encode_utf8(&mut buf));
            cells.push((ch, span.style, w));
        }
    }
    if cells.is_empty() {
        preview_lines.push(Line::from(Span::styled(" ".repeat(preview_w), stripe)).style(stripe));
        return;
    }

    let emit_slice = |out: &mut Vec<Line<'static>>, slice: &[(char, Style, usize)]| {
        let mut line_spans = Vec::new();
        let mut run = String::new();
        let mut run_style: Option<Style> = None;
        let mut used = 0usize;
        for &(ch, style, w) in slice {
            if run_style != Some(style) {
                if let Some(prev) = run_style {
                    line_spans.push(Span::styled(std::mem::take(&mut run), prev));
                }
                run_style = Some(style);
            }
            run.push(ch);
            used += w;
        }
        if let Some(prev) = run_style {
            line_spans.push(Span::styled(run, prev));
        }
        if used < preview_w {
            line_spans.push(Span::styled(" ".repeat(preview_w - used), stripe));
        }
        out.push(Line::from(line_spans).style(stripe));
    };

    let mut start = 0usize;
    while start < cells.len() {
        let mut width_acc = 0usize;
        let mut end = start;
        let mut last_space = None;
        let mut seen_non_space = false;
        while end < cells.len() {
            let (ch, _, w) = cells[end];
            if width_acc + w > preview_w && end > start {
                break;
            }
            if ch.is_whitespace() {
                if seen_non_space {
                    last_space = Some(end);
                }
            } else {
                seen_non_space = true;
            }
            width_acc += w;
            end += 1;
        }
        if end < cells.len()
            && let Some(space_idx) = last_space
            && space_idx > start
        {
            emit_slice(preview_lines, &cells[start..space_idx]);
            start = space_idx + 1;
        } else {
            emit_slice(preview_lines, &cells[start..end]);
            start = end;
        }
    }
}

fn compact_saved_query_name(label: String, budget: usize, unicode: bool) -> (String, usize) {
    let byte_count = label.len();
    if label.is_ascii() && byte_count <= budget {
        return (label, byte_count);
    }
    let source = Span::raw(label.as_str());
    let graphemes: Vec<_> = source
        .styled_graphemes(Style::default())
        .map(|grapheme| {
            let symbol = grapheme.symbol;
            (symbol.len(), usize::from(symbol.cell_width()))
        })
        .collect();
    let full_width = graphemes.iter().map(|(_, width)| width).sum();
    if full_width <= budget {
        return (label, full_width);
    }

    let marker = if unicode { "\u{2026}" } else { "..." };
    let marker_width = usize::from(marker.cell_width());
    if budget <= marker_width {
        return (marker.chars().take(budget).collect(), budget);
    }
    let visible = budget - marker_width;
    let head_budget = visible / 2;
    let (head_bytes, head_width) = fitting_name_part(graphemes.iter().copied(), head_budget);
    let (tail_bytes, tail_width) =
        fitting_name_part(graphemes.iter().rev().copied(), visible - head_width);
    let head = &label[..head_bytes];
    let tail = &label[byte_count - tail_bytes..];
    (
        format!("{head}{marker}{tail}"),
        head_width + marker_width + tail_width,
    )
}

fn fitting_name_part(
    graphemes: impl Iterator<Item = (usize, usize)>,
    budget: usize,
) -> (usize, usize) {
    let mut bytes = 0;
    let mut width = 0;
    for (length, cells) in graphemes {
        if cells > budget - width {
            break;
        }
        bytes += length;
        width += cells;
    }
    (bytes, width)
}

#[expect(
    clippy::too_many_arguments,
    reason = "match line rendering needs entry, query, selection, layout, glyph tier and theme"
)]
fn build_palette_match_line(
    group: &str,
    label: &str,
    query: &str,
    selected: bool,
    detail: &str,
    row_width_target: usize,
    compact_open: bool,
    unicode: bool,
    theme: &Theme,
) -> Line<'static> {
    let text_budget = row_width_target.saturating_sub(1).max(1);
    let selection = if selected {
        theme.style(Token::Selection)
    } else {
        Style::default()
    };
    let group_str = if compact_open {
        " ".to_owned()
    } else {
        truncate_to_width(&format!(" {group:<7} "), text_budget, unicode)
    };
    let mut used = display_width(&group_str);
    let mut spans = vec![Span::styled(
        group_str,
        theme.style(Token::Muted).patch(selection),
    )];

    let label_budget = text_budget.saturating_sub(used);
    if label_budget > 0 {
        let clean_label = sanitize_for_display(label);
        let (clean_label, label_width) = if compact_open {
            compact_saved_query_name(clean_label, label_budget, unicode)
        } else {
            let width = display_width(&clean_label);
            (clean_label, width)
        };
        if label_width <= label_budget {
            used += label_width;
            if selected {
                spans.push(Span::styled(clean_label, selection));
            } else {
                spans.extend(matched_label_spans(&clean_label, query, theme));
            }
        } else if selected {
            let label_str = truncate_to_width(&clean_label, label_budget, unicode);
            used += display_width(&label_str);
            spans.push(Span::styled(label_str, selection));
        } else {
            let (clipped, clipped_w) = truncate_styled_spans(
                matched_label_spans(&clean_label, query, theme),
                label_budget,
                unicode,
                theme.style(Token::Text),
            );
            used += clipped_w;
            spans.extend(clipped);
        }
    }

    if !detail.is_empty() {
        let detail_budget = text_budget.saturating_sub(used + 2);
        if detail_budget >= 3 {
            let detail_str =
                truncate_to_width(&sanitize_for_display(detail), detail_budget, unicode);
            used += 2 + display_width(&detail_str);
            spans.push(Span::styled(
                format!("  {detail_str}"),
                theme.style(Token::Muted).patch(selection),
            ));
        }
    }

    if selected && used < row_width_target {
        spans.push(Span::styled(
            " ".repeat(row_width_target - used),
            theme.style(Token::Selection),
        ));
    }
    let mut line = Line::from(spans);
    if selected {
        line = line.style(theme.style(Token::Selection));
    }
    line
}

pub(crate) fn render_palette(
    palette: &Palette,
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    footer_keys: PaletteFooterKeys,
    buf: &mut Buffer,
) -> Option<Rect> {
    if layout_mode(area) == LayoutMode::TooSmall {
        return None;
    }
    if palette.purpose == Purpose::RemovePsql {
        return render_psql_removal(palette, model, keymap, presentation, area, buf);
    }
    let theme = &presentation.theme;
    let unicode = !presentation.glyphs.is_ascii();
    let (palette_area, mut note_lines, effective_standing, visible) =
        palette_row_layout(palette, presentation, area);
    let saved_close = saved_file_close_strip(palette.purpose, palette_area, area);
    let clear_area = if saved_close.is_some() && palette_area.bottom() == area.bottom() {
        // The full-height review hides the workbench. Clear the exposed margins too.
        area
    } else {
        palette_area
    };
    ratatui::widgets::Clear.render(clear_area, buf);
    buf.set_style(clear_area, theme.surface(Token::Surface));

    let matches = palette.matches();
    render_palette_frame(
        palette,
        presentation,
        palette_area,
        buf,
        model.mouse_enabled,
        !matches.is_empty(),
    );
    if let Some(strip) = saved_close {
        render_saved_file_close(strip, model.mouse_enabled, keymap, theme, buf);
    }

    let mut inner = Rect {
        x: palette_area.x.saturating_add(1),
        y: palette_area.y.saturating_add(1),
        width: palette_area.width.saturating_sub(2),
        height: palette_area.height.saturating_sub(2),
    };
    if inner.width == 0 || inner.height == 0 {
        return Some(palette_area);
    }

    let preparing_psql = palette.purpose == Purpose::PreparePsql;
    if preparing_psql && !footer_keys.close {
        render_prepare_close(palette_area, keymap, theme, buf);
    }
    let show_preview =
        palette.supports_preview() && area.width >= crate::ui::MIN_COLUMNS && inner.width >= 56;
    let compact_open = palette.purpose == Purpose::SavedQueries && !show_preview;

    let selected = matches.get(palette.selected.min(matches.len().saturating_sub(1)));
    let unavailable_reason = selected.and_then(|entry| entry.command.unavailable_reason());
    let saved_action_key = if saved_close.is_some() {
        let label = selected.and_then(|entry| match &entry.command {
            PaletteCommand::KeepSavedQuery => Some("Keep"),
            PaletteCommand::EditSavedQueryName { .. } => Some("Edit name"),
            PaletteCommand::ReplaceSavedQuery { .. }
                if replacement_blocked(entry, palette, model, presentation, area).is_none() =>
            {
                Some("Replace")
            }
            PaletteCommand::RemoveSavedQuery { .. }
                if saved_file_review_visible(palette, presentation, area) =>
            {
                // The action carries the recovery destination when the
                // exact filename takes the standing note's rows.
                Some(if effective_standing == 0 {
                    "Move to .removed"
                } else {
                    "Move"
                })
            }
            _ => None,
        });
        label.and_then(|label| guided_key_line(keymap, &Action::Activate, label, theme))
    } else {
        None
    };
    if preparing_psql
        && let Some(note) = note_lines.first_mut()
        && let Some(entry) = selected
        && let Some(summary) = palette.psql_prepare_summary(entry)
    {
        *note = summary;
    }
    let note_style = theme.style(if preparing_psql {
        Token::Text
    } else {
        Token::Muted
    });
    let mut note_lines: Vec<_> = note_lines
        .into_iter()
        .map(|note| Line::styled(format!(" {}", sanitize_for_display(&note)), note_style))
        .collect();
    if let Some(reason) = unavailable_reason
        && let Some(note) = note_lines.first_mut()
    {
        *note = Line::styled(
            format!(" {}", sanitize_for_display(reason)),
            theme.style(Token::Warning),
        );
    }
    let command_keys = (palette.purpose == Purpose::Commands && effective_standing > 0)
        .then(|| {
            command_palette_keys(
                keymap,
                footer_keys,
                selected.is_some() && unavailable_reason.is_none(),
                inner.width,
                theme,
                &mut note_lines,
            )
        })
        .flatten();
    let prepare_match_key = if preparing_psql && effective_standing > 0 {
        // Reserve the same full-width rail with a single filtered match or a split preview.
        inner.height -= 1;
        render_prepare_actions(
            palette,
            model,
            selected.copied(),
            keymap,
            presentation,
            palette_area,
            buf,
        )
    } else {
        None
    };
    let match_key = saved_action_key.or(prepare_match_key);
    let compact_labels = compact_open || palette.purpose == Purpose::ConfirmSavedReplacement;
    let highlight_query = palette.highlight_query();
    let match_line = |index: usize, entry: &PaletteEntry, detail: &str, width: usize| {
        let selected = index == palette.selected;
        if let Some(reason) = replacement_blocked(entry, palette, model, presentation, area) {
            return Line::styled(format!(" {reason}"), theme.style(Token::Warning));
        }
        if selected
            && let Some(key_line) = &match_key
            && key_line.width() <= width
        {
            return pad_line_to_width(key_line.spans.clone(), width, theme.style(Token::Selection));
        }
        let redacted_label = palette
            .purpose
            .lists_saved_queries()
            .then(|| crate::diagnostics::redact_text(&entry.label));
        let label = redacted_label.as_deref().unwrap_or(&entry.label);
        let query = if label == entry.label.as_str() {
            highlight_query.as_str()
        } else {
            ""
        };
        build_palette_match_line(
            entry.group,
            label,
            query,
            selected,
            detail,
            width,
            compact_labels,
            unicode,
            theme,
        )
    };
    let standing_lines = if let Some(keys) = command_keys {
        vec![keys]
    } else {
        palette
            .purpose
            .standing_note()
            .map(split_note_lines)
            .unwrap_or_default()
            .into_iter()
            .take(effective_standing)
            .map(|note| Line::styled(note, theme.style(Token::Muted)))
            .collect()
    };

    let input_row = Rect::new(inner.x, inner.y, inner.width, 1);
    if palette.purpose == Purpose::ConfirmSavedReplacement {
        Paragraph::new(" This file already exists.")
            .style(theme.style(Token::Text))
            .render(input_row, buf);
    } else {
        render_spotlight_input(palette, matches.len(), presentation, input_row, buf);
    }

    if !show_preview {
        let body_area = Rect::new(
            inner.x,
            inner.y.saturating_add(1),
            inner.width,
            inner.height.saturating_sub(1),
        );
        let mut lines = note_lines;

        let offset = palette.window_start(visible);
        let target_width = usize::from(inner.width);
        for (index, entry) in matches.iter().enumerate().skip(offset).take(visible) {
            lines.push(match_line(
                index,
                entry,
                entry.visible_detail(palette.purpose),
                target_width,
            ));
        }

        if palette.loading {
            lines.push(Line::from(Span::styled(
                " Reading the catalogue...",
                theme.style(Token::Muted),
            )));
        } else if matches.is_empty() {
            lines.push(Line::from(Span::styled(
                palette.empty_message(),
                theme.style(Token::Muted),
            )));
        }
        lines.extend(standing_lines);

        Paragraph::new(lines)
            .style(theme.surface(Token::SurfaceOverlay))
            .render(body_area, buf);
        return Some(palette_area);
    }

    let mut top_offset = 1u16;
    for note in note_lines {
        Paragraph::new(note)
            .style(theme.surface(Token::SurfaceOverlay))
            .render(
                Rect::new(inner.x, inner.y + top_offset, inner.width, 1),
                buf,
            );
        top_offset += 1;
    }

    let bottom_rows = u16::try_from(standing_lines.len()).unwrap_or(0);
    for (idx, line) in standing_lines.into_iter().enumerate() {
        let y = inner
            .y
            .saturating_add(inner.height)
            .saturating_sub(bottom_rows)
            .saturating_add(u16::try_from(idx).unwrap_or(0));
        Paragraph::new(line)
            .style(theme.surface(Token::SurfaceOverlay))
            .render(Rect::new(inner.x, y, inner.width, 1), buf);
    }

    let content_y = inner.y + top_offset;
    let content_height = inner.height.saturating_sub(top_offset + bottom_rows);

    let preview_width = inner.width * 60 / 100;
    let list_width = inner.width.saturating_sub(preview_width);
    let divider_x = inner.x + list_width;
    let preview_x = divider_x + 2;
    let preview_w = inner.width.saturating_sub(list_width + 2);

    let offset = palette.window_start(visible);
    let divider_glyph = presentation.glyphs.column_rule();
    let divider_style = theme
        .surface(Token::SurfaceOverlay)
        .patch(theme.style(Token::Border));
    for y in content_y..content_y + content_height {
        buf[(divider_x, y)]
            .set_symbol(divider_glyph)
            .set_style(divider_style);
    }
    let track = usize::from(content_height);
    if matches.len() > visible && track > 0 {
        let thumb = ((visible * track) / matches.len()).clamp(1, track);
        let max_offset = matches.len().saturating_sub(visible).max(1);
        let position = (offset.min(max_offset) * track.saturating_sub(thumb)) / max_offset;
        let thumb_glyph = if unicode { "\u{2503}" } else { "#" };
        let thumb_style = theme
            .surface(Token::SurfaceOverlay)
            .patch(theme.style(Token::Focus));
        for row in position..(position + thumb).min(track) {
            buf[(divider_x, content_y + u16::try_from(row).unwrap_or(0))]
                .set_symbol(thumb_glyph)
                .set_style(thumb_style);
        }
    }

    let mut match_lines = Vec::new();
    let target_width = usize::from(list_width);
    for (index, entry) in matches.iter().enumerate().skip(offset).take(visible) {
        match_lines.push(match_line(index, entry, "", target_width));
    }

    if palette.loading {
        match_lines.push(Line::from(Span::styled(
            " Reading the catalogue...",
            theme.style(Token::Muted),
        )));
    } else if matches.is_empty() {
        match_lines.push(Line::from(Span::styled(
            palette.empty_message(),
            theme.style(Token::Muted),
        )));
    }

    let list_area = Rect::new(inner.x, content_y, list_width, content_height);
    Paragraph::new(match_lines)
        .style(theme.surface(Token::SurfaceOverlay))
        .render(list_area, buf);

    if let Some(choice) = palette
        .selected_entry()
        .filter(|_| !matches.is_empty())
        .and_then(|entry| entry.theme_choice())
    {
        let preview_area = Rect::new(preview_x, content_y, preview_w, content_height);
        render_theme_preview(choice, presentation, preview_area, buf);
    } else if let Some(preview_raw) = palette.selected_preview() {
        let mut in_sql_block = false;
        let mut preview_lines: Vec<Line<'static>> = Vec::with_capacity(preview_raw.len());
        for raw_line in preview_raw {
            if raw_line == "SQL:" {
                in_sql_block = true;
                push_preview_hairline(&mut preview_lines, preview_w, presentation, theme);
                preview_lines.push(Line::from(Span::styled(
                    raw_line,
                    theme.style(Token::Header),
                )));
                continue;
            }
            if in_sql_block && !raw_line.starts_with("  ") {
                in_sql_block = false;
            }

            if in_sql_block {
                push_wrapped_stripe_sql_lines(
                    &mut preview_lines,
                    highlighted_sql_spans(&raw_line, theme, true),
                    usize::from(preview_w),
                    theme,
                );
            } else if let Some((key, val)) = raw_line.split_once(": ") {
                if key == "SQL" {
                    push_preview_hairline(&mut preview_lines, preview_w, presentation, theme);
                    let mut line_spans = vec![Span::styled(
                        format!("{key}: "),
                        theme.on_stripe(Token::Header),
                    )];
                    line_spans.extend(highlighted_sql_spans(val, theme, true));
                    push_wrapped_stripe_sql_lines(
                        &mut preview_lines,
                        line_spans,
                        usize::from(preview_w),
                        theme,
                    );
                } else {
                    let value_token = match key {
                        "Query" => Token::Focus,
                        "Origin" | "Tags" => Token::Info,
                        _ => Token::Text,
                    };
                    preview_lines.push(Line::from(vec![
                        Span::styled(format!("{key}: "), theme.style(Token::Header)),
                        Span::styled(val.to_owned(), theme.style(value_token)),
                    ]));
                }
            } else if raw_line.ends_with(':') {
                preview_lines.push(Line::from(Span::styled(
                    raw_line,
                    theme.style(Token::Header),
                )));
            } else if raw_line == "No matching entry selected." {
                preview_lines.push(Line::from(Span::styled(
                    raw_line,
                    theme.style(Token::Muted),
                )));
            } else {
                preview_lines.push(Line::from(Span::styled(raw_line, theme.style(Token::Text))));
            }
        }
        let preview_area = Rect::new(preview_x, content_y, preview_w, content_height);
        Paragraph::new(preview_lines)
            .style(theme.surface(Token::SurfaceOverlay))
            .wrap(Wrap { trim: false })
            .render(preview_area, buf);
    }
    Some(palette_area)
}

fn render_prepare_actions(
    palette: &Palette,
    model: &Model,
    selected: Option<&PaletteEntry>,
    keymap: &Keymap,
    presentation: &Presentation,
    frame: Rect,
    buf: &mut Buffer,
) -> Option<Line<'static>> {
    let theme = &presentation.theme;
    let row = Rect::new(frame.x + 1, frame.bottom() - 2, frame.width - 2, 1);
    let stage = match selected.and_then(|entry| palette.psql_edit_check(model, entry)) {
        Some(Ok(())) => guided_key_line(keymap, &Action::Activate, "Stage", theme)
            .unwrap_or_default()
            .style(theme.style(Token::Text)),
        Some(Err(PsqlEditBlock::EditorChanged | PsqlEditBlock::TargetChanged)) => {
            stale_guided_review(theme)
        }
        Some(Err(PsqlEditBlock::AtLimit)) | None => return None,
    };
    let stage_width: usize = stage
        .spans
        .iter()
        .map(|span| painted_width(&span.content))
        .sum();
    Paragraph::new(stage).render(row, buf);
    if !selected.is_some_and(|entry| palette.prepare_arguments_available(model, entry)) {
        return None;
    }
    let right = if model.mouse_enabled {
        let button = prepare_arguments_button(frame);
        super::render_pointer_button(PREPARE_ARGUMENTS_BUTTON, presentation, button, buf);
        button.x - 1
    } else {
        row.right()
    };
    let key = keymap
        .bindings()
        .iter()
        .filter(|binding| binding.action == Action::FocusNext)
        .map(|binding| binding.key_label())
        .min_by_key(|key| painted_width(key))?;
    let available = usize::from(right - row.x).saturating_sub(stage_width + 1);
    let key_width = painted_width(&key) + 2;
    let label = if model.mouse_enabled {
        ""
    } else if key_width + " Arguments".len() <= available {
        " Arguments"
    } else {
        " Args"
    };
    let width = key_width + label.len();
    if width > available {
        // Keep both keyboard shortcuts when a long remap needs its own row.
        // The exact selected command and destination remain in the summary.
        return (!model.mouse_enabled).then(|| guided_key_caption(&key, "Args", theme));
    }
    let hint = Line::from(vec![
        Span::styled(format!("[{key}]"), theme.keycap(Token::Focus)),
        Span::styled(label, theme.style(Token::Text)),
    ]);
    let width = u16::try_from(width).ok()?;
    Paragraph::new(hint).render(Rect::new(right - width, row.y, width, 1), buf);
    None
}

fn command_palette_keys(
    keymap: &Keymap,
    footer_keys: PaletteFooterKeys,
    can_choose: bool,
    width: u16,
    theme: &Theme,
    notes: &mut [Line<'static>],
) -> Option<Line<'static>> {
    let key_line = |action, label| {
        guided_key_line(keymap, action, label, theme)
            .map(|line| line.style(theme.style(Token::Text)))
    };
    let choose = (!footer_keys.choose && can_choose)
        .then(|| key_line(&Action::Activate, "Choose"))
        .flatten();
    let close = (!footer_keys.close)
        .then(|| key_line(&Action::Dismiss, "Close"))
        .flatten();
    match (choose, close) {
        (Some(mut choose), Some(close)) => {
            // Leave one cell between the two complete hints.
            if choose.width() + close.width() < usize::from(width) {
                choose.spans.push(Span::raw(" "));
                choose.spans.extend(close.spans);
                Some(choose)
            } else {
                if let Some(note) = notes.last_mut() {
                    *note = choose;
                }
                Some(close)
            }
        }
        (choose, None) => choose,
        (None, close) => close,
    }
}

fn guided_key_line(
    keymap: &Keymap,
    action: &Action,
    label: &str,
    theme: &Theme,
) -> Option<Line<'static>> {
    let (key, _) = keymap.contextual_hint(action)?;
    Some(guided_key_caption(&key, label, theme))
}

fn guided_key_caption(key: &str, label: &str, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::raw(" "),
        Span::styled(format!("[{key}]"), theme.keycap(Token::Focus)),
        Span::raw(format!(" {label}")),
    ])
}

fn render_prepare_close(frame: Rect, keymap: &Keymap, theme: &Theme, buf: &mut Buffer) {
    let width = frame.width.saturating_sub(2);
    let label = "Close";
    let caption_width = |line: &Line<'_>| {
        line.spans
            .iter()
            .map(|span| painted_width(&span.content))
            .sum::<usize>()
    };
    let Some((key, _)) = keymap.fitting_shortcut_hint(&Action::Dismiss, |key, _| {
        caption_width(&guided_key_caption(key, label, theme)) <= usize::from(width)
    }) else {
        return;
    };
    let line = guided_key_caption(&key, label, theme);
    let strip = Rect::new(
        frame.x.saturating_add(1),
        frame.bottom().saturating_sub(1),
        u16::try_from(caption_width(&line)).unwrap_or(width),
        1,
    );
    Paragraph::new(line)
        .style(
            theme
                .surface(Token::SurfaceOverlay)
                .patch(theme.style(Token::Text)),
        )
        .render(strip, buf);
}

fn render_saved_file_close(
    strip: Rect,
    mouse_enabled: bool,
    keymap: &Keymap,
    theme: &Theme,
    buf: &mut Buffer,
) {
    let width = usize::from(strip.width);
    let close = guided_key_line(keymap, &Action::Dismiss, "Close", theme)
        .filter(|line| line.width() <= width)
        .or_else(|| mouse_enabled.then(|| Line::from(" Close")));
    if let Some(close) = close {
        let style = if mouse_enabled {
            theme.keycap(Token::Focus)
        } else {
            theme
                .surface(Token::SurfaceOverlay)
                .patch(theme.style(Token::Text))
        };
        Paragraph::new(pad_line_to_width(close.spans, width, style)).render(strip, buf);
    }
}

fn stale_guided_review(theme: &Theme) -> Line<'static> {
    Line::styled(
        " Review changed. Reopen picker.",
        theme.style(Token::Warning),
    )
}

fn render_psql_removal(
    palette: &Palette,
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) -> Option<Rect> {
    let layout = psql_removal_layout(palette, presentation, area)?;
    let theme = &presentation.theme;
    ratatui::widgets::Clear.render(layout.frame, buf);
    render_palette_frame(
        palette,
        presentation,
        layout.frame,
        buf,
        model.mouse_enabled,
        true,
    );

    let lines = layout
        .lines
        .iter()
        .skip(layout.offset)
        .take(usize::from(layout.command.height))
        .map(|line| Line::from(line.as_str()))
        .collect::<Vec<_>>();
    Paragraph::new(lines)
        .style(theme.style(Token::Text))
        .render(layout.command, buf);

    let action = layout.action_row();
    let entry = &palette.entries[0];
    let warning = theme.style(Token::Warning);
    let (action_line, style) = match (palette.psql_edit_check(model, entry), layout.ready()) {
        (Some(Ok(())), true) => (
            guided_key_line(keymap, &Action::Activate, &entry.label, theme)
                .unwrap_or_else(|| Line::from(format!(" {}", entry.label))),
            theme.style(Token::Selection),
        ),
        (Some(Ok(())), false) => (Line::from(" Scroll to end to remove"), warning),
        _ => (stale_guided_review(theme), warning),
    };
    Paragraph::new(action_line).style(style).render(action, buf);

    let keep = guided_key_line(keymap, &Action::Dismiss, "Keep", theme).map_or_else(
        || Line::from(format!(" {}", entry.detail)),
        |mut line| {
            let undo = format!("  {}", entry.detail);
            if line.width() + display_width(&undo) <= usize::from(action.width) {
                line.spans.push(Span::raw(undo));
            }
            line
        },
    );
    Paragraph::new(keep)
        .style(theme.style(Token::Muted))
        .render(Rect::new(action.x, action.bottom(), action.width, 1), buf);
    Some(layout.frame)
}

fn pad_line_to_width(mut spans: Vec<Span<'static>>, width: usize, fill: Style) -> Line<'static> {
    let used: usize = spans.iter().map(|s| display_width(&s.content)).sum();
    if used < width {
        spans.push(Span::styled(" ".repeat(width - used), fill));
    }
    Line::from(spans).style(fill)
}

fn push_wrapped_surface_sql_lines(
    preview_lines: &mut Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    preview_w: usize,
    surface_style: Style,
) {
    if preview_w == 0 {
        preview_lines.push(Line::from(spans).style(surface_style));
        return;
    }

    let mut cells: Vec<(char, Style, usize)> = Vec::new();
    for span in spans {
        let patched = span.style.patch(surface_style);
        for ch in span.content.chars() {
            let mut buf = [0u8; 4];
            let w = display_width(ch.encode_utf8(&mut buf));
            cells.push((ch, patched, w));
        }
    }
    if cells.is_empty() {
        preview_lines.push(
            Line::from(Span::styled(" ".repeat(preview_w), surface_style)).style(surface_style),
        );
        return;
    }

    let emit_slice = |out: &mut Vec<Line<'static>>, slice: &[(char, Style, usize)]| {
        let mut line_spans = Vec::new();
        let mut run = String::new();
        let mut run_style: Option<Style> = None;
        let mut used = 0usize;
        for &(ch, style, w) in slice {
            if run_style != Some(style) {
                if let Some(prev) = run_style {
                    line_spans.push(Span::styled(std::mem::take(&mut run), prev));
                }
                run_style = Some(style);
            }
            run.push(ch);
            used += w;
        }
        if let Some(prev) = run_style {
            line_spans.push(Span::styled(run, prev));
        }
        if used < preview_w {
            line_spans.push(Span::styled(" ".repeat(preview_w - used), surface_style));
        }
        out.push(Line::from(line_spans).style(surface_style));
    };

    let mut start = 0usize;
    while start < cells.len() {
        let mut width_acc = 0usize;
        let mut end = start;
        let mut last_space = None;
        let mut seen_non_space = false;
        while end < cells.len() {
            let (ch, _, w) = cells[end];
            if width_acc + w > preview_w && end > start {
                break;
            }
            if ch.is_whitespace() {
                if seen_non_space {
                    last_space = Some(end);
                }
            } else {
                seen_non_space = true;
            }
            width_acc += w;
            end += 1;
        }
        if end < cells.len()
            && let Some(space_idx) = last_space
            && space_idx > start
        {
            emit_slice(preview_lines, &cells[start..space_idx]);
            start = space_idx + 1;
        } else {
            emit_slice(preview_lines, &cells[start..end]);
            start = end;
        }
    }
}

fn render_theme_preview(
    choice: ThemeChoice,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let active_theme = &presentation.theme;
    let preview_theme = Theme::from_choice(choice, active_theme.color, active_theme.depth);
    let family = theme_family_label(choice);
    let plain_fallback = !preview_theme.color
        || preview_theme.depth == ColorDepth::None
        || presentation.glyphs.is_ascii();

    if plain_fallback {
        let lines = vec![
            Line::from(vec![
                Span::styled("Theme: ", active_theme.style(Token::Header)),
                Span::styled(choice.label(), active_theme.style(Token::Focus)),
                Span::styled(format!(" ({family})"), active_theme.style(Token::Muted)),
            ]),
            Line::from(Span::styled(
                hairline_rule(presentation).repeat(usize::from(area.width).min(44)),
                active_theme.style(Token::Border),
            )),
            Line::from(Span::styled(
                "Header: Ignatius: demo  [PROD]",
                active_theme.style(Token::Text),
            )),
            Line::from(Span::styled(
                "SQL: SELECT id, total FROM orders WHERE status = 'paid';",
                active_theme.style(Token::Text),
            )),
            Line::from(Span::styled(
                "Row 1: paid | 14500",
                active_theme.style(Token::Text),
            )),
            Line::from(Span::styled(
                "Row 2: [null] | 7350",
                active_theme.style(Token::Muted),
            )),
            Line::from(Span::styled(
                "Swatches: Focus Info Success Warning Danger SyntaxKeyword",
                active_theme.style(Token::Muted),
            )),
        ];
        Paragraph::new(lines)
            .style(active_theme.surface(Token::SurfaceOverlay))
            .wrap(Wrap { trim: false })
            .render(area, buf);
        return;
    }

    let w = usize::from(area.width);
    let overlay_surface = preview_theme.surface(Token::SurfaceOverlay);
    let pane_surface = preview_theme.surface(Token::SurfacePane);
    let stripe_surface = preview_theme.stripe();
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(10);

    // 1. Theme name + luminance family pill (`Dark` / `Light` / `High contrast`).
    lines.push(pad_line_to_width(
        vec![
            Span::styled("Theme: ", preview_theme.style(Token::Muted)),
            Span::styled(
                choice.label(),
                preview_theme
                    .style(Token::Header)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                format!(" {family} "),
                preview_theme.recessed_pill(Token::Info),
            ),
        ],
        w,
        overlay_surface,
    ));

    // 2. Hairline divider.
    lines.push(pad_line_to_width(
        vec![Span::styled(
            hairline_rule(presentation).repeat(w.min(44)),
            preview_theme.style(Token::Border),
        )],
        w,
        overlay_surface,
    ));

    // 3. Mini header strip (`Ignatius: demo  [PROD]`).
    lines.push(pad_line_to_width(
        vec![
            Span::styled(" Ignatius: ", preview_theme.keycap(Token::Header)),
            Span::styled("demo ", preview_theme.on_stripe(Token::Header)),
            Span::styled(
                " [PROD] ",
                preview_theme.capsule(Token::EnvironmentProduction),
            ),
        ],
        w,
        stripe_surface,
    ));

    // 4. Mini highlighted SQL snippet on SurfacePane.
    let sql = "SELECT id, total FROM orders WHERE status = 'paid';";
    let mut sql_spans = vec![Span::styled(" ", pane_surface)];
    sql_spans.extend(highlighted_sql_spans(sql, &preview_theme, false));
    push_wrapped_surface_sql_lines(&mut lines, sql_spans, w, pane_surface);

    // 5. Mini 2-row result preview (`paid | 14500`, `[null] | 7350`).
    lines.push(pad_line_to_width(
        vec![
            Span::styled(
                " paid ",
                preview_theme.style(Token::Text).patch(pane_surface),
            ),
            Span::styled("|", preview_theme.style(Token::Border).patch(pane_surface)),
            Span::styled(
                " 14500",
                preview_theme.style(Token::SyntaxNumber).patch(pane_surface),
            ),
        ],
        w,
        pane_surface,
    ));
    lines.push(pad_line_to_width(
        vec![
            Span::styled(" ", stripe_surface),
            Span::styled("[null]", preview_theme.on_stripe(Token::NullValue)),
            Span::styled(" ", stripe_surface),
            Span::styled("|", preview_theme.on_stripe(Token::Border)),
            Span::styled(" 7350", preview_theme.on_stripe(Token::SyntaxNumber)),
        ],
        w,
        stripe_surface,
    ));

    // 6. Hairline + 6-token semantic colour swatch bar.
    lines.push(pad_line_to_width(
        vec![Span::styled(
            hairline_rule(presentation).repeat(w.min(44)),
            preview_theme.style(Token::Border),
        )],
        w,
        overlay_surface,
    ));
    let mut swatch_spans = vec![Span::styled(
        "Swatches: ",
        preview_theme.style(Token::Muted),
    )];
    for token in [
        Token::Focus,
        Token::Info,
        Token::Success,
        Token::Warning,
        Token::Danger,
        Token::SyntaxKeyword,
    ] {
        swatch_spans.push(Span::styled(
            "\u{2588}\u{2588}",
            preview_theme.style(token).patch(overlay_surface),
        ));
        swatch_spans.push(Span::styled(" ", overlay_surface));
    }
    lines.push(pad_line_to_width(swatch_spans, w, overlay_surface));
    if lines.len() < usize::from(area.height) {
        lines.push(pad_line_to_width(
            vec![Span::styled(
                truncate_to_width("Focus  Info  Success  Warning  Danger  Keyword", w, true),
                preview_theme.style(Token::Muted),
            )],
            w,
            overlay_surface,
        ));
    }

    Paragraph::new(lines)
        .style(overlay_surface)
        .render(area, buf);
}

// ------------------------------------------------------ connection details

/// Shows the connection's trust boundary without performing any work.
///
/// This is intentionally a read-only surface rather than a settings dialog.
/// It explains the facts that are easy to compress too far in the header - in
/// particular which cloud tool supplied a credential and what TLS actually
/// guarantees - while making it impossible to refresh or mutate anything by
/// opening it.
pub(crate) fn render_connection_details(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) -> Option<Rect> {
    let theme = &presentation.theme;
    // A terminal has no alpha compositing. Clearing and filling the backdrop
    // gives the modal the same focus separation as a scrim without leaving
    // stale text visible around its edges, including in no-colour mode.
    ratatui::widgets::Clear.render(area, buf);
    Block::new().style(theme.stripe()).render(area, buf);

    let box_area = connection_details_area(presentation, area);
    let width = box_area.width;
    let height = box_area.height;
    if width < 28 || height < 8 {
        Paragraph::new(Line::from(Span::styled(
            "Connection details need a larger terminal. Esc closes.",
            theme.style(Token::Text),
        )))
        .block(overlay_block(
            " Connection details ".to_owned(),
            presentation,
        ))
        .render(area, buf);
        return None;
    }

    ratatui::widgets::Clear.render(box_area, buf);
    // The overlay fill comes from the depth-aware surface route, so 256-colour
    // terminals get an indexed colour and 16-colour or colour-off terminals
    // paint nothing rather than a raw `Color::Rgb`.
    let panel_style = theme.surface(Token::SurfaceOverlay);

    let lines = connection_details_lines(model, theme);
    let rows = connection_details_rows(&lines, box_area);
    let scroll = model.connection_details_scroll;
    let offset = u16::try_from(rows.offset(scroll)).unwrap_or(u16::MAX);
    let mut block = overlay_block(
        format!(
            " {}Connection details  Esc to close ",
            presentation.icon(Icon::Info)
        ),
        presentation,
    );
    let (keys, room) = (keymap.scroll_keys(), usize::from(width - 2));
    if let Some(position) = rows.position(scroll, &keys, "for more details", room, presentation) {
        block = block.title_bottom(position);
    }
    Paragraph::new(lines)
        .block(block)
        .style(panel_style)
        .wrap(Wrap { trim: true })
        .scroll((offset, 0))
        .render(box_area, buf);
    Some(box_area)
}

fn connection_details_area(presentation: &Presentation, area: Rect) -> Rect {
    overlay_box(area, presentation, (96, 96), 8, OverlayAnchor::Center)
}

/// Where a key scrolls the connection details to, or `None` when it does not.
pub(crate) fn scroll_connection_details(model: &Model, action: &Action) -> Option<usize> {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let lines = connection_details_lines(model, &model.presentation.theme);
    connection_details_rows(&lines, connection_details_area(&model.presentation, area))
        .navigate(model.connection_details_scroll, action)
}

/// Counts the rows after wrapping, by drawing them where nobody looks. The last
/// line always has text.
fn connection_details_rows(lines: &[Line<'static>], outer: Rect) -> RowWindow {
    let width = outer.width.saturating_sub(2).max(1);
    let room: usize = lines
        .iter()
        .map(|line| 2 * line.width() / usize::from(width) + 1)
        .sum();
    let scratch = Rect::new(0, 0, width, u16::try_from(room).unwrap_or(u16::MAX));
    let mut drawn = Buffer::empty(scratch);
    Paragraph::new(lines.to_vec())
        .wrap(Wrap { trim: true })
        .render(scratch, &mut drawn);
    let total = drawn
        .content
        .iter()
        .rposition(|cell| cell.symbol() != " ")
        .map_or(0, |last| last / usize::from(width) + 1);
    RowWindow {
        total,
        visible: total.min(usize::from(outer.height.saturating_sub(2))),
    }
}

/// Every fact of the connection details, before wrapping.
fn connection_details_lines(model: &Model, theme: &Theme) -> Vec<Line<'static>> {
    let connection_state = match &model.connection {
        _ if model.waits_for_password() => crate::app::model::WAITS_FOR_PASSWORD.to_owned(),
        crate::app::model::ConnectionState::Disconnected => "Not connected".to_owned(),
        crate::app::model::ConnectionState::Connecting { .. } => "Connecting".to_owned(),
        crate::app::model::ConnectionState::Connected(_) => "Connected".to_owned(),
        crate::app::model::ConnectionState::Lost { .. } => "Connection lost".to_owned(),
        crate::app::model::ConnectionState::Failed(_) => "Connection failed".to_owned(),
    };
    let target = model
        .connection
        .info()
        .map_or_else(|| model.connection.label(), |info| info.target.clone());
    let database = model.connection.info().map_or_else(
        || "unknown until connected".to_owned(),
        |info| info.database.clone(),
    );
    let user = model.connection.info().map_or_else(
        || "unknown until connected".to_owned(),
        |info| info.user.clone(),
    );
    let environment = model.shown_environment();
    let production = environment
        .as_ref()
        .is_some_and(crate::connection::Environment::is_production);
    let environment = environment.map_or_else(
        || "unknown until connected".to_owned(),
        |environment| environment.label(),
    );
    let posture = model.connection.info().map_or_else(
        || "unknown until connected".to_owned(),
        |info| info.posture().to_owned(),
    );

    let mut lines = vec![Line::from(Span::styled(
        "A calm, explicit view of what this session can reach.",
        theme.style(Token::Muted),
    ))];
    push_details_section(&mut lines, "Connection", theme);
    push_detail(
        &mut lines,
        "State",
        connection_state,
        theme.style(Token::Text),
    );
    push_detail(&mut lines, "Target", target, theme.style(Token::Text));
    push_detail(&mut lines, "Database", database, theme.style(Token::Text));
    push_detail(&mut lines, "Role", user, theme.style(Token::Text));
    push_detail(
        &mut lines,
        "Environment",
        environment,
        if production {
            theme.style(Token::EnvironmentProduction)
        } else {
            theme.style(Token::EnvironmentNonProduction)
        },
    );
    push_detail(&mut lines, "Posture", posture, theme.style(Token::Info));
    if let Some(info) = model.connection.info() {
        let backend = match (
            !info.backend_pid.is_empty(),
            !info.server_version.is_empty(),
        ) {
            (true, true) => format!("PID {} ({})", info.backend_pid, info.server_version),
            (true, false) => format!("PID {}", info.backend_pid),
            (false, true) => info.server_version.clone(),
            (false, false) => String::new(),
        };
        if !backend.is_empty() {
            push_detail(&mut lines, "Backend", backend, theme.style(Token::Text));
        }
        push_detail(
            &mut lines,
            "Search path",
            sanitize_for_display(&info.search_path),
            theme.style(Token::Text),
        );
        if let Some(tz) = &model.session_timezone {
            push_detail(
                &mut lines,
                "Time zone",
                sanitize_for_display(tz),
                theme.style(Token::Text),
            );
        }
        if let Some(app_name) = &model.session_application_name {
            push_detail(
                &mut lines,
                "App name",
                sanitize_for_display(app_name),
                theme.style(Token::Text),
            );
        }
        if let Some(role) = &model.session_role {
            let elevated = role != &info.user;
            push_detail(
                &mut lines,
                "Effective role",
                sanitize_for_display(role),
                theme.style(if elevated {
                    Token::Warning
                } else {
                    Token::Text
                }),
            );
        }
        for (label, value_opt) in [
            ("work_mem", &model.session_work_mem),
            ("Maint work_mem", &model.session_maintenance_work_mem),
            ("Effective cache", &model.session_effective_cache_size),
        ] {
            if let Some(value) = value_opt {
                push_detail(
                    &mut lines,
                    label,
                    sanitize_for_display(value),
                    theme.style(Token::Text),
                );
            }
        }
        for (label, value_opt) in [
            ("JIT", &model.session_jit),
            ("Seq scan", &model.session_enable_seqscan),
            ("Index scan", &model.session_enable_indexscan),
            ("Index-only scan", &model.session_enable_indexonlyscan),
            ("Bitmap scan", &model.session_enable_bitmapscan),
            ("Sort", &model.session_enable_sort),
            ("Hash agg", &model.session_enable_hashagg),
            ("Hash join", &model.session_enable_hashjoin),
            ("Nested loop", &model.session_enable_nestloop),
            ("Merge join", &model.session_enable_mergejoin),
            ("Materialize", &model.session_enable_material),
            ("Memoize", &model.session_enable_memoize),
            ("Incremental sort", &model.session_enable_incremental_sort),
            ("Gather merge", &model.session_enable_gathermerge),
            ("Parallel hash", &model.session_enable_parallel_hash),
            ("Partition pruning", &model.session_enable_partition_pruning),
            ("Parallel append", &model.session_enable_parallel_append),
            ("TID scan", &model.session_enable_tidscan),
            ("Async append", &model.session_enable_async_append),
            ("GEQO", &model.session_geqo),
            (
                "Parallel leader",
                &model.session_parallel_leader_participation,
            ),
        ] {
            if let Some(value) = value_opt {
                push_detail(
                    &mut lines,
                    label,
                    sanitize_for_display(value),
                    theme.style(if value == "off" {
                        Token::Warning
                    } else {
                        Token::Text
                    }),
                );
            }
        }
        for (label, value_opt) in [
            (
                "Partitionwise join",
                &model.session_enable_partitionwise_join,
            ),
            (
                "Partitionwise agg",
                &model.session_enable_partitionwise_aggregate,
            ),
        ] {
            if let Some(value) = value_opt {
                push_detail(
                    &mut lines,
                    label,
                    sanitize_for_display(value),
                    theme.style(if value == "off" {
                        Token::Text
                    } else {
                        Token::Warning
                    }),
                );
            }
        }
        if let Some(workers) = &model.session_parallel_workers {
            push_detail(
                &mut lines,
                "Parallel workers",
                sanitize_for_display(workers),
                theme.style(if workers == "0" {
                    Token::Warning
                } else {
                    Token::Text
                }),
            );
        }
        if let Some(cost) = &model.session_random_page_cost {
            push_detail(
                &mut lines,
                "Random page cost",
                sanitize_for_display(cost),
                theme.style(if cost == "4" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_seq_page_cost {
            push_detail(
                &mut lines,
                "Seq page cost",
                sanitize_for_display(cost),
                theme.style(if cost == "1" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(limit) = &model.session_join_collapse_limit {
            push_detail(
                &mut lines,
                "Join collapse",
                sanitize_for_display(limit),
                theme.style(if limit == "8" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(limit) = &model.session_from_collapse_limit {
            push_detail(
                &mut lines,
                "From collapse",
                sanitize_for_display(limit),
                theme.style(if limit == "8" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(limit) = &model.session_geqo_threshold {
            push_detail(
                &mut lines,
                "GEQO threshold",
                sanitize_for_display(limit),
                theme.style(if limit == "12" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(target) = &model.session_default_statistics_target {
            push_detail(
                &mut lines,
                "Stats target",
                sanitize_for_display(target),
                theme.style(if target == "100" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(mode) = &model.session_plan_cache_mode {
            push_detail(
                &mut lines,
                "Plan cache mode",
                sanitize_for_display(mode),
                theme.style(if mode == "auto" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(excl) = &model.session_constraint_exclusion {
            push_detail(
                &mut lines,
                "Constraint excl",
                sanitize_for_display(excl),
                theme.style(if excl == "partition" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(mult) = &model.session_hash_mem_multiplier {
            push_detail(
                &mut lines,
                "Hash mem mult",
                sanitize_for_display(mult),
                theme.style(if mult == "1" || mult == "2" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_cpu_tuple_cost {
            push_detail(
                &mut lines,
                "CPU tuple cost",
                sanitize_for_display(cost),
                theme.style(if cost == "0.01" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_parallel_setup_cost {
            push_detail(
                &mut lines,
                "Par setup cost",
                sanitize_for_display(cost),
                theme.style(if cost == "1000" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_parallel_tuple_cost {
            push_detail(
                &mut lines,
                "Par tuple cost",
                sanitize_for_display(cost),
                theme.style(if cost == "0.1" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_jit_above_cost {
            push_detail(
                &mut lines,
                "JIT above cost",
                sanitize_for_display(cost),
                theme.style(if cost == "100000" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_cpu_index_tuple_cost {
            push_detail(
                &mut lines,
                "CPU idx cost",
                sanitize_for_display(cost),
                theme.style(if cost == "0.005" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_cpu_operator_cost {
            push_detail(
                &mut lines,
                "CPU op cost",
                sanitize_for_display(cost),
                theme.style(if cost == "0.0025" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_jit_inline_above_cost {
            push_detail(
                &mut lines,
                "JIT inline cost",
                sanitize_for_display(cost),
                theme.style(if cost == "500000" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(cost) = &model.session_jit_optimize_above_cost {
            push_detail(
                &mut lines,
                "JIT opt cost",
                sanitize_for_display(cost),
                theme.style(if cost == "500000" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(size) = &model.session_min_parallel_table_scan_size {
            push_detail(
                &mut lines,
                "Min par table",
                sanitize_for_display(size),
                theme.style(if size == "8MB" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(size) = &model.session_min_parallel_index_scan_size {
            push_detail(
                &mut lines,
                "Min par index",
                sanitize_for_display(size),
                theme.style(if size == "512kB" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(fraction) = &model.session_cursor_tuple_fraction {
            push_detail(
                &mut lines,
                "Cursor fraction",
                sanitize_for_display(fraction),
                theme.style(if fraction == "0.1" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(effort) = &model.session_geqo_effort {
            push_detail(
                &mut lines,
                "GEQO effort",
                sanitize_for_display(effort),
                theme.style(if effort == "5" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(jit_expr) = &model.session_jit_expressions {
            push_detail(
                &mut lines,
                "JIT exprs",
                sanitize_for_display(jit_expr),
                theme.style(if jit_expr == "on" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(jit_deform) = &model.session_jit_tuple_deforming {
            push_detail(
                &mut lines,
                "JIT deform",
                sanitize_for_display(jit_deform),
                theme.style(if jit_deform == "on" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(bias) = &model.session_geqo_selection_bias {
            push_detail(
                &mut lines,
                "GEQO bias",
                sanitize_for_display(bias),
                theme.style(if bias == "2" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(seed) = &model.session_geqo_seed {
            push_detail(
                &mut lines,
                "GEQO seed",
                sanitize_for_display(seed),
                theme.style(if seed == "0" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(sync_commit) = &model.session_synchronous_commit {
            push_detail(
                &mut lines,
                "Sync commit",
                sanitize_for_display(sync_commit),
                theme.style(if sync_commit == "on" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(bytea_output) = &model.session_bytea_output {
            push_detail(
                &mut lines,
                "Bytea output",
                sanitize_for_display(bytea_output),
                theme.style(if bytea_output == "hex" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(interval_style) = &model.session_intervalstyle {
            push_detail(
                &mut lines,
                "Interval style",
                sanitize_for_display(interval_style),
                theme.style(if interval_style == "postgres" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(float_digits) = &model.session_extra_float_digits {
            push_detail(
                &mut lines,
                "Float digits",
                sanitize_for_display(float_digits),
                theme.style(if float_digits == "1" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(client_min_messages) = &model.session_client_min_messages {
            push_detail(
                &mut lines,
                "Client msgs",
                sanitize_for_display(client_min_messages),
                theme.style(if client_min_messages == "notice" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(quote_idents) = &model.session_quote_all_identifiers {
            push_detail(
                &mut lines,
                "Quote idents",
                sanitize_for_display(quote_idents),
                theme.style(if quote_idents == "off" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(check_fn_bodies) = &model.session_check_function_bodies {
            push_detail(
                &mut lines,
                "Check fn bodies",
                sanitize_for_display(check_fn_bodies),
                theme.style(if check_fn_bodies == "on" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(row_security) = &model.session_row_security {
            push_detail(
                &mut lines,
                "Row security",
                sanitize_for_display(row_security),
                theme.style(if row_security == "on" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(datestyle) = &model.session_datestyle {
            push_detail(
                &mut lines,
                "Date style",
                sanitize_for_display(datestyle),
                theme.style(if datestyle == "ISO, MDY" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(workers) = &model.session_parallel_maintenance_workers {
            push_detail(
                &mut lines,
                "Par maint workers",
                sanitize_for_display(workers),
                theme.style(if workers != "0" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(concurrency) = &model.session_effective_io_concurrency {
            push_detail(
                &mut lines,
                "IO concurrency",
                sanitize_for_display(concurrency),
                theme.style(if concurrency != "0" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if let Some(delay) = &model.session_vacuum_cost_delay {
            push_detail(
                &mut lines,
                "Vacuum delay",
                sanitize_for_display(delay),
                theme.style(if delay == "0" {
                    Token::Text
                } else {
                    Token::Warning
                }),
            );
        }
        if matches!(
            model.transaction,
            crate::query::result::TransactionState::Open
                | crate::query::result::TransactionState::Failed
        ) {
            let mut tx_summary =
                if model.transaction == crate::query::result::TransactionState::Failed {
                    "Failed (ROLLBACK required)".to_owned()
                } else {
                    "In transaction".to_owned()
                };
            if !model.savepoints.is_empty() {
                tx_summary.push_str(&format!(
                    " ({} savepoint{})",
                    model.savepoints.len(),
                    if model.savepoints.len() == 1 { "" } else { "s" }
                ));
            }
            push_detail(
                &mut lines,
                "Transaction",
                tx_summary,
                theme.style(
                    if model.transaction == crate::query::result::TransactionState::Failed {
                        Token::Danger
                    } else {
                        Token::Info
                    },
                ),
            );
            if let Some(level) = model.active_tx_isolation {
                push_detail(
                    &mut lines,
                    "Isolation",
                    format!("{} (active transaction)", level.label()),
                    theme.style(if level.is_elevated() {
                        Token::Warning
                    } else {
                        Token::Text
                    }),
                );
            }
        } else if let Some(level) = model.session_isolation {
            push_detail(
                &mut lines,
                "Isolation",
                format!("{} (session default)", level.label()),
                theme.style(if level.is_elevated() {
                    Token::Warning
                } else {
                    Token::Text
                }),
            );
        }
        if let Some(timeout) = info.statement_timeout {
            push_detail(
                &mut lines,
                "Statement timeout",
                crate::connection::format_timeout_duration(timeout),
                theme.style(Token::Text),
            );
        }
        if let Some(timeout) = info.lock_timeout {
            push_detail(
                &mut lines,
                "Lock timeout",
                crate::connection::format_timeout_duration(timeout),
                theme.style(Token::Text),
            );
        }
        if let Some(timeout) = info.idle_in_transaction_session_timeout {
            push_detail(
                &mut lines,
                "Idle-in-tx timeout",
                crate::connection::format_timeout_duration(timeout),
                theme.style(Token::Text),
            );
        }
    }

    push_details_section(&mut lines, "Transport", theme);
    if let Some(info) = model.connection.info() {
        push_detail(
            &mut lines,
            "TLS",
            info.tls.label(),
            theme.style(if info.tls.is_encrypted() {
                Token::Success
            } else {
                Token::Warning
            }),
        );
        push_detail(
            &mut lines,
            "Guarantee",
            info.tls.description(),
            theme.style(Token::Text),
        );
    } else {
        push_detail(
            &mut lines,
            "TLS",
            "unknown until the server responds".to_owned(),
            theme.style(Token::Muted),
        );
    }
    if let Some(provider) = &model.credential_presentation {
        push_detail(
            &mut lines,
            "Provider rule",
            provider.transport.clone(),
            theme.style(Token::Info),
        );
    }

    push_details_section(&mut lines, "Authentication", theme);
    if let Some(provider) = &model.credential_presentation {
        push_detail(
            &mut lines,
            "Provider",
            provider.display_name.clone(),
            theme.style(Token::Info),
        );
        push_detail(
            &mut lines,
            "Configured name",
            provider.name.clone(),
            theme.style(Token::Muted),
        );
        push_detail(
            &mut lines,
            "Credential source",
            format!("{} via {}", provider.invocation, provider.command_name),
            theme.style(Token::Text),
        );
        push_detail(
            &mut lines,
            "Output",
            provider.extraction.clone(),
            theme.style(Token::Muted),
        );
        push_detail(
            &mut lines,
            "Lifetime",
            provider.lifetime.clone(),
            theme.style(Token::Text),
        );
        push_detail(
            &mut lines,
            "Safety",
            "token is not shown, stored, logged, or written".to_owned(),
            theme.style(Token::Success),
        );
        push_detail(
            &mut lines,
            "If it fails",
            provider.remedy.clone(),
            theme.style(Token::Info),
        );
    } else if let Some(provider) = &model.credential_provider {
        // This can only occur for a provider whose metadata could not be
        // resolved. Keep the name visible, but do not invent a cloud identity or
        // echo an arbitrary configured command.
        push_detail(
            &mut lines,
            "Provider",
            format!("configured provider {provider:?}"),
            theme.style(Token::Warning),
        );
        push_detail(
            &mut lines,
            "Safety",
            "cloud token route selected; provider details unavailable".to_owned(),
            theme.style(Token::Warning),
        );
    } else {
        push_detail(
            &mut lines,
            "Cloud identity",
            "No cloud token was requested for this session".to_owned(),
            theme.style(Token::Muted),
        );
        push_detail(
            &mut lines,
            "Password routes",
            "connection string, environment, .pgpass, or an interactive prompt".to_owned(),
            theme.style(Token::Text),
        );
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Opening this view performs no refresh, network request, or mutation.  Esc closes.",
        theme.style(Token::Muted),
    )));
    lines
}

fn push_details_section(lines: &mut Vec<Line<'static>>, title: &str, theme: &Theme) {
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        title.to_owned(),
        theme.style(Token::Header),
    )));
}

fn push_detail(lines: &mut Vec<Line<'static>>, label: &str, value: String, style: Style) {
    lines.push(Line::from(vec![
        Span::styled(format!("  {label:<18}"), style.add_modifier(Modifier::BOLD)),
        Span::styled(sanitize_for_display(&value), style),
    ]));
}

#[cfg(test)]
mod tests;
