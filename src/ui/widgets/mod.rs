pub mod banner;
pub mod editor;
pub mod footer;
pub mod header;
pub mod objects;
pub mod overlays;
pub mod palette;
pub mod results;
pub mod setup;

pub(crate) use banner::render_banner;
pub(crate) use editor::{render_completion, render_editor};
pub(crate) use footer::render_footer;
pub(crate) use header::{render_compact_header, render_header};
pub(crate) use objects::render_objects;
pub(crate) use overlays::{
    render_chords, render_cluster_config, render_confirmation, render_connection_pool,
    render_copy_confirmation, render_data_browser, render_data_masking, render_data_sync,
    render_definition, render_find_replace, render_help, render_import_wizard,
    render_index_advisor, render_lint_findings, render_logical_replication, render_maintenance_ops,
    render_name_prompt, render_parameter_prompt, render_password_prompt, render_plan_confirmation,
    render_plan_diff, render_query_bench_with_motion, render_query_performance,
    render_result_analytics, render_result_diff, render_routine_runner, render_schema_diagram,
    render_schema_diff, render_schema_snapshot, render_security_audit, render_server_activity,
    render_snippet_library, render_sql_runbook, render_synthetic_seed, render_update_review,
    render_update_value_prompt, render_wal_observability,
};
pub(crate) use palette::{render_connection_details, render_palette};
pub(crate) use results::{render_error, render_inspector, render_results};
pub(crate) use setup::render_setup;

use crate::app::model::{Focus, Model};
use crate::query::value::display_width;
use crate::ui::keymap::Keymap;
use crate::ui::layout::{LayoutMode, Presentation, layout_mode, pane_geometry};
use crate::ui::theme::Token;
use ratatui::buffer::{Buffer, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Widget};

/// Counts the cells Ratatui paints for a span of text.
pub(crate) fn painted_width(text: &str) -> usize {
    let span = Span::raw(text);
    span.styled_graphemes(Style::default())
        .map(|grapheme| usize::from(grapheme.symbol.cell_width()))
        .sum()
}

/// Wraps a sanitized removal target using the same graphemes and cells as Paragraph.
fn wrap_review_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    // Sanitized ASCII is printable, with one cell and one byte per grapheme.
    if text.is_ascii() && !text.is_empty() {
        return (0..text.len())
            .step_by(width)
            .map(|start| {
                let end = start.saturating_add(width).min(text.len());
                text[start..end].to_owned()
            })
            .collect();
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    let mut push = |text: &str, cells| {
        if used + cells > width {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        line.push_str(text);
        used += cells;
    };
    let span = Span::raw(text);
    for grapheme in span.styled_graphemes(Style::default()) {
        let symbol = grapheme.symbol;
        // Ratatui narrows its width counters to u16.
        if symbol.len() <= usize::from(u16::MAX) {
            let cells = usize::from(symbol.cell_width());
            if cells > 0 && cells <= width {
                push(symbol, cells);
                continue;
            }
        }
        // Spell out a grapheme the review cannot paint as one unit.
        let mut encoded = [0; 4];
        for ascii in symbol.chars().flat_map(char::escape_unicode) {
            push(ascii.encode_utf8(&mut encoded), 1);
        }
    }
    lines.push(line);
    lines
}

/// A visible text cursor that belongs to the selected glyph tier.
pub(crate) fn input_cursor(presentation: &Presentation) -> &'static str {
    if presentation.glyphs.is_ascii() {
        "|"
    } else {
        "\u{2588}"
    }
}
/// Returns the active key for a discovery prompt, or a plain action label when
/// a test model has not been attached to a runtime keymap yet.
pub(crate) fn action_key_label(keymap: &Keymap, action: &crate::app::Action) -> String {
    keymap
        .contextual_hint(action)
        .map(|(key, _)| key)
        .unwrap_or_else(|| "the command palette".to_owned())
}
/// The key the active keymap binds directly to `action`, read from the model's
/// keymap snapshot, for surfaces drawn without the runtime keymap. A model not
/// yet attached to a runtime reads the default keymap. `None` when nothing is
/// bound, so a caller can leave the hint out rather than invent a key.
pub(crate) fn bound_key(model: &Model, action: &crate::app::Action) -> Option<String> {
    let fallback;
    let snapshot = if model.keymap_snapshot.is_empty() {
        fallback = Keymap::new().snapshot();
        &fallback
    } else {
        &model.keymap_snapshot
    };
    snapshot
        .bindings
        .iter()
        .find(|binding| binding.action == *action)
        .map(|binding| crate::query::value::sanitize_for_display(&binding.key))
}
/// A live clock, to a tenth of a second, spaced like every other duration
/// the interface states (`1.2 s`).
pub(crate) fn live_seconds(elapsed: std::time::Duration) -> String {
    format!("{:.1} s", elapsed.as_secs_f64())
}

/// The theme token that draws a syntax kind.
pub(crate) const fn syntax_token(kind: crate::query::highlight::TokenKind) -> Token {
    use crate::query::highlight::TokenKind as Kind;
    match kind {
        Kind::Keyword => Token::SyntaxKeyword,
        Kind::Literal => Token::SyntaxLiteral,
        Kind::Number => Token::SyntaxNumber,
        Kind::Comment => Token::SyntaxComment,
        Kind::Identifier => Token::SyntaxIdentifier,
        Kind::Plain => Token::Text,
    }
}

/// Groups contiguous same-styled syntax runs using `Theme`/`Token` styling.
pub(crate) fn highlighted_sql_spans(
    source: &str,
    theme: &crate::ui::theme::Theme,
    on_stripe: bool,
) -> Vec<Span<'static>> {
    let syntax = crate::query::highlight::tokens(source);
    let mut spans = Vec::new();
    let mut run = String::new();
    let mut run_style: Option<ratatui::style::Style> = None;
    for (byte, ch) in source.char_indices() {
        let token = syntax_token(crate::query::highlight::kind_at(&syntax, byte));
        let style = if on_stripe {
            theme.on_stripe(token)
        } else {
            theme.style(token)
        };
        if run_style != Some(style) {
            if let Some(previous) = run_style {
                spans.push(Span::styled(std::mem::take(&mut run), previous));
            }
            run_style = Some(style);
        }
        run.push(ch);
    }
    if let Some(previous) = run_style {
        spans.push(Span::styled(run, previous));
    }
    spans
}
/// Horizontal hairline rule glyph for the active tier.
pub(crate) const fn hairline_rule(presentation: &Presentation) -> &'static str {
    if presentation.glyphs.is_ascii() {
        "-"
    } else {
        "\u{2500}"
    }
}

/// Insets an empty-state rectangle with calm breathing room when wide/tall enough.
pub(crate) const fn inset_empty_area(area: Rect) -> Rect {
    let h_pad = if area.width >= 10 { 1 } else { 0 };
    let v_pad = if area.height >= 7 { 1 } else { 0 };
    Rect {
        x: area.x.saturating_add(h_pad),
        y: area.y.saturating_add(v_pad),
        width: area.width.saturating_sub(h_pad.saturating_mul(2)),
        height: area.height.saturating_sub(v_pad),
    }
}

/// How many rows `Paragraph` draws at `width` when it wraps without trimming.
///
/// [`wrapped_line_count`] ignores leading spaces, so it is too low for indented
/// text. Mirrors `Paragraph::wrap(Wrap { trim: false })` over each line's
/// styled graphemes without allocating a scratch screen buffer.
pub(crate) fn untrimmed_row_count(lines: &[Line<'_>], width: u16) -> u16 {
    let max_width = usize::from(width.max(1));
    let rows: usize = lines
        .iter()
        .map(|line| untrimmed_line_rows(line, max_width))
        .sum();
    u16::try_from(rows).unwrap_or(u16::MAX)
}

/// Queue of pending whitespace grapheme widths for [`untrimmed_line_rows`].
///
/// Keeps up to eight consecutive equal-width runs inline on the stack so normal
/// lines (including spaces, tabs, ZWSP, and wide spaces) never allocate.
enum PendingWs {
    Inline {
        runs: [(u16, usize); 8],
        head: usize,
        len: usize,
    },
    Heap(std::collections::VecDeque<u16>),
}

impl PendingWs {
    const fn new() -> Self {
        Self::Inline {
            runs: [(0, 0); 8],
            head: 0,
            len: 0,
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Inline { len, .. } => *len == 0,
            Self::Heap(queue) => queue.is_empty(),
        }
    }

    fn clear(&mut self) {
        *self = Self::new();
    }

    fn push(&mut self, width: u16) {
        match self {
            Self::Inline { runs, head, len } => {
                if *len > 0 {
                    let back = (*head + *len - 1) % runs.len();
                    if runs[back].0 == width {
                        runs[back].1 += 1;
                        return;
                    }
                }
                if *len < runs.len() {
                    let slot = (*head + *len) % runs.len();
                    runs[slot] = (width, 1);
                    *len += 1;
                    return;
                }
                let mut queue = std::collections::VecDeque::new();
                for offset in 0..*len {
                    let (run_width, count) = runs[(*head + offset) % runs.len()];
                    queue.extend(std::iter::repeat_n(run_width, count));
                }
                queue.push_back(width);
                *self = Self::Heap(queue);
            }
            Self::Heap(queue) => queue.push_back(width),
        }
    }

    fn drain_up_to(&mut self, mut remaining: usize) -> usize {
        let mut removed = 0usize;
        match self {
            Self::Inline { runs, head, len } => {
                while *len > 0 {
                    let (run_width, count) = runs[*head];
                    let width = usize::from(run_width);
                    if width == 0 {
                        *head = (*head + 1) % runs.len();
                        *len -= 1;
                        continue;
                    }
                    if width > remaining {
                        break;
                    }
                    let take = count.min(remaining / width);
                    let step = take * width;
                    remaining -= step;
                    removed += step;
                    if take == count {
                        *head = (*head + 1) % runs.len();
                        *len -= 1;
                    } else {
                        runs[*head].1 -= take;
                        break;
                    }
                }
            }
            Self::Heap(queue) => {
                while let Some(&front) = queue.front() {
                    let width = usize::from(front);
                    if width > remaining {
                        break;
                    }
                    remaining -= width;
                    removed += width;
                    queue.pop_front();
                }
            }
        }
        removed
    }
}

/// Row count for one `Line` under `Paragraph::wrap(Wrap { trim: false })`.
fn untrimmed_line_rows(line: &Line<'_>, max_width: usize) -> usize {
    let mut rows = 0usize;
    let mut line_width = 0usize;
    let mut line_empty = true;
    let mut word_width = 0usize;
    let mut word_empty = true;
    let mut ws_width = 0usize;
    let mut ws = PendingWs::new();
    let mut non_whitespace_previous = false;

    for grapheme in line
        .spans
        .iter()
        .flat_map(|span| span.styled_graphemes(Style::default()))
    {
        let is_whitespace = grapheme.is_whitespace();
        let raw_width = grapheme.symbol.cell_width();
        let symbol_width = usize::from(raw_width);

        // Ignore symbols wider than the line limit, matching Ratatui's WordWrapper.
        if symbol_width > max_width {
            continue;
        }

        let word_found = non_whitespace_previous && is_whitespace;
        let untrimmed_overflow = line_empty && word_width + ws_width + symbol_width > max_width;

        if word_found || untrimmed_overflow {
            if !ws.is_empty() {
                line_empty = false;
                line_width += ws_width;
                ws.clear();
                ws_width = 0;
            }
            if !word_empty {
                line_empty = false;
                line_width += word_width;
                word_empty = true;
                word_width = 0;
            }
        }

        let line_full = line_width >= max_width;
        let pending_word_overflow =
            symbol_width > 0 && line_width + ws_width + word_width >= max_width;

        if line_full || pending_word_overflow {
            let remaining_width = max_width.saturating_sub(line_width);
            rows += 1;
            line_width = 0;
            line_empty = true;

            ws_width -= ws.drain_up_to(remaining_width);

            if is_whitespace && ws.is_empty() {
                continue;
            }
        }

        if is_whitespace {
            ws_width += symbol_width;
            ws.push(raw_width);
        } else {
            word_width += symbol_width;
            word_empty = false;
        }

        non_whitespace_previous = !is_whitespace;
    }

    if !ws.is_empty() || !word_empty {
        line_empty = false;
    }
    if !line_empty || rows == 0 {
        rows += 1;
    }
    rows
}

/// How many rows a set of word-wrapped lines needs at `width`, measured the
/// way `Paragraph` wraps with trimming, so an empty state can stack its prose,
/// rule and hints at the top without clipping or leaving a gap.
pub(crate) fn wrapped_line_count(lines: &[Line<'_>], width: u16) -> u16 {
    let cols = usize::from(width.max(1));
    let mut rows = 0usize;
    for line in lines {
        let mut current = 0usize;
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        if text.trim().is_empty() {
            rows += 1;
            continue;
        }
        rows += 1;
        for word in text.split_whitespace() {
            let word_w = display_width(word).max(1);
            if current == 0 {
                rows += (word_w - 1) / cols;
                current = ((word_w - 1) % cols) + 1;
            } else if current + 1 + word_w <= cols {
                current += 1 + word_w;
            } else {
                rows += 1 + (word_w - 1) / cols;
                current = ((word_w - 1) % cols) + 1;
            }
        }
    }
    u16::try_from(rows).unwrap_or(u16::MAX)
}

/// The shared bordered block behind a pane.
///
/// It carries the pane elevation as its fill, so every pane interior is painted
/// from the theme rather than inheriting the terminal's background. At
/// 16-colour depth and below the theme returns an empty surface style and
/// nothing is painted, which is the documented colour-off behaviour.
#[cfg(test)]
pub(crate) fn pane_block(
    title: String,
    focused: bool,
    presentation: &Presentation,
) -> Block<'static> {
    bordered_block(title, focused, presentation)
        .style(presentation.theme.surface(Token::SurfacePane))
}

/// The shared bordered block behind a pane with a multi-span editorial title.
pub(crate) fn pane_block_line(
    title: Line<'static>,
    focused: bool,
    presentation: &Presentation,
) -> Block<'static> {
    pane_block_line_with_motion(title, focused, None, presentation)
}

/// Whether both endpoints of a pane focus pulse read at >= 4.5:1 on `SurfacePane`.
fn focus_pulse_inks_are_legible(theme: &crate::ui::theme::Theme) -> bool {
    let pane = theme.rgb(Token::SurfacePane);
    [Token::Info, Token::Focus]
        .into_iter()
        .all(|token| theme.rgb(token).contrast(pane) >= 4.5)
}

/// Accent style for a focused pane border or title, settling from `Info` to `Focus`.
pub(crate) fn focus_accent_style(
    theme: &crate::ui::theme::Theme,
    focus_pulse: Option<f32>,
) -> ratatui::style::Style {
    let base = theme.style(Token::Focus);
    let Some(progress) = focus_pulse.filter(|_| {
        theme.color && theme.depth.shows_transitions() && focus_pulse_inks_are_legible(theme)
    }) else {
        return base;
    };
    match theme.mix(Token::Info, Token::Focus, progress) {
        Some(ink) => base.fg(ink),
        None => base,
    }
}

/// The shared bordered block behind a pane with a multi-span editorial title
/// and optional `FocusPulse` transition progress.
pub(crate) fn pane_block_line_with_motion(
    title: Line<'static>,
    focused: bool,
    focus_pulse: Option<f32>,
    presentation: &Presentation,
) -> Block<'static> {
    let mut spans = Vec::with_capacity(title.spans.len() + 1);
    let focus_style = focused.then(|| focus_accent_style(&presentation.theme, focus_pulse));
    if let Some(style) = focus_style {
        let leader = if presentation.glyphs.is_ascii() {
            "> "
        } else {
            "\u{258d} "
        };
        spans.push(Span::styled(leader, style.add_modifier(Modifier::BOLD)));
    }
    spans.extend(title.spans);
    // A focused title leads with its marker. The cell between the corner and
    // the marker carries on the heavy rule, so the corner does not hang alone
    // in front of a gap.
    bordered_line_block_with_style(
        Line::from(spans),
        focused,
        focused,
        focus_style,
        presentation,
    )
    .style(presentation.theme.surface(Token::SurfacePane))
}

/// The shared bordered block behind an overlay.
///
/// An overlay is one elevation above a pane, so it paints the overlay surface.
/// Callers clear the rectangle first, then draw this block over it, so no stale
/// cell shows through the frame.
pub(crate) fn overlay_block(title: String, presentation: &Presentation) -> Block<'static> {
    bordered_block(title, true, presentation)
        .style(presentation.theme.surface(Token::SurfaceOverlay))
}

/// The shared bordered block behind an overlay with a multi-span title.
pub(crate) fn overlay_block_line(
    title: Line<'static>,
    presentation: &Presentation,
) -> Block<'static> {
    bordered_line_block_with_style(title, true, false, None, presentation)
        .style(presentation.theme.surface(Token::SurfaceOverlay))
}

pub(crate) fn render_pointer_button(
    label: &'static str,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    Paragraph::new(label)
        .style(presentation.theme.keycap(Token::Focus))
        .render(area, buf);
}

fn bordered_line_block_with_style(
    title: Line<'static>,
    focused: bool,
    lead_rule: bool,
    focus_style: Option<ratatui::style::Style>,
    presentation: &Presentation,
) -> Block<'static> {
    let theme = &presentation.theme;
    let border_style = focus_style
        .unwrap_or_else(|| theme.style(if focused { Token::Focus } else { Token::Border }));
    let padding = " ".repeat(usize::from(presentation.spacing().title_padding));
    let mut spans = Vec::with_capacity(title.spans.len() + 2);
    if lead_rule && !padding.is_empty() {
        // The first padding cell becomes rule, the rest stays space, so the
        // title keeps its width and position.
        let rule = presentation.glyphs.borders(focused).horizontal_top;
        spans.push(Span::styled(rule, border_style));
        if padding.len() > 1 {
            spans.push(Span::raw(padding[1..].to_owned()));
        }
    } else if !padding.is_empty() {
        spans.push(Span::raw(padding.clone()));
    }
    spans.extend(title.spans);
    if !padding.is_empty() {
        spans.push(Span::raw(padding));
    }
    Block::bordered()
        .border_set(presentation.glyphs.borders(focused))
        .border_style(border_style)
        .title(Line::from(spans))
}

/// Shared vertical wave progress for row-based transitions (`FormatRipple`, `ResultSettle`).
///
/// Sweeps downward from row 0 while ensuring every visible row reaches `1.0`
/// before the transition settles.
pub(crate) fn row_wave_progress(progress: f32, visible_row: usize, visible_rows: usize) -> f32 {
    if progress >= 1.0 {
        return 1.0;
    }
    let frac = if visible_rows <= 1 {
        0.0
    } else {
        visible_row as f32 / (visible_rows - 1) as f32
    };
    let lead = 0.45 * frac;
    let span = 0.55;
    if progress < lead {
        1.0
    } else {
        ((progress - lead) / span).clamp(0.0, 1.0)
    }
}

/// Shared hairline vertical scrollbar used by Results and Objects when rows exceed visible height.
pub(crate) fn render_scrollbar(
    total: usize,
    visible: usize,
    offset: usize,
    presentation: &Presentation,
    focused: bool,
    area: Rect,
    buf: &mut ratatui::buffer::Buffer,
) {
    if area.height == 0 || area.width == 0 || total == 0 {
        return;
    }
    let track = area.height as usize;
    let thumb = ((visible * track) / total).clamp(1, track);
    let max_offset = total.saturating_sub(visible);
    let clamped_offset = offset.min(max_offset);
    let position = (clamped_offset * track.saturating_sub(thumb))
        .checked_div(max_offset)
        .unwrap_or(0);

    let (full, empty) = if presentation.glyphs.is_ascii() {
        ("#", "|")
    } else {
        ("\u{2503}", "\u{2502}")
    };
    let thumb_token = if focused { Token::Focus } else { Token::Muted };

    for row in 0..track {
        let inside = row >= position && row < position + thumb;
        let symbol = if inside { full } else { empty };
        let style = presentation
            .theme
            .style(if inside { thumb_token } else { Token::Border });
        buf.set_string(
            area.x,
            area.y + u16::try_from(row).unwrap_or(0),
            symbol,
            style,
        );
    }
}

/// The border, title and focus styling shared by panes and overlays.
fn bordered_block(title: String, focused: bool, presentation: &Presentation) -> Block<'static> {
    let theme = &presentation.theme;
    // Existing callers own at most one decorative edge space. Removing that
    // wrapper, rather than trimming, preserves whitespace in title content.
    let content = title.strip_prefix(' ').unwrap_or(&title);
    let content = content.strip_suffix(' ').unwrap_or(content);
    let padding = " ".repeat(usize::from(presentation.spacing().title_padding));
    let title = format!("{padding}{content}{padding}");
    Block::bordered()
        .border_set(presentation.glyphs.borders(focused))
        .border_style(theme.style(if focused { Token::Focus } else { Token::Border }))
        .title(Span::styled(
            title,
            if focused {
                theme.style(Token::Focus)
            } else {
                theme.style(Token::Muted)
            },
        ))
}

// ------------------------------------------------------------------- regions

/// What sits under a screen cell, for mouse dispatch.
///
/// Every position is derived from the same layout arithmetic the renderers use,
/// so a hit region can never disagree with what was drawn. The carried indices
/// are the ones a mouse verb needs to act on the same row, column or line the
/// keyboard would.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    /// The status header row.
    Header,
    /// The status footer row.
    Footer,
    /// The command palette control in the workbench header.
    PaletteOpen,
    /// The Close or Keep control in an open palette.
    PaletteDismiss,
    /// The optional argument control in Prepare psql command.
    PaletteArguments,
    /// The visible confirmation row of a current psql command removal review.
    ConfirmPsqlRemoval {
        /// The action area as drawn before the review closes.
        target: Rect,
    },
    /// One row of the object tree.
    SidebarRow {
        /// Zero-based index within the tree's visible rows.
        index: usize,
    },
    /// A position in the editor text.
    EditorText {
        /// One-based document line.
        line: usize,
        /// One-based document column.
        column: usize,
    },
    /// The line-number gutter beside the editor text.
    EditorGutter {
        /// One-based document line.
        line: usize,
    },
    /// A tab in the editor buffer tab bar.
    EditorTab {
        /// Zero-based index into `model.buffers.buffers`.
        index: usize,
    },
    /// The `[+]` new-buffer button on the editor buffer tab bar.
    NewEditorTab,
    /// A result column header cell.
    ResultsHeaderCell {
        /// Zero-based source column.
        column: usize,
    },
    /// A result value cell.
    ResultsCell {
        /// Zero-based position within the displayed rows.
        row: usize,
        /// Zero-based source column.
        column: usize,
    },
    /// The result grid scrollbar.
    ResultsScrollbar,
    /// The divider between the object tree and the main panes.
    VerticalSplit,
    /// The divider between the editor and the results.
    HorizontalSplit,
    /// One item of an overlay list.
    OverlayItem {
        /// Zero-based item index.
        index: usize,
    },
    /// One drawn row of the editor completion popup.
    CompletionCandidate {
        /// Zero-based index in the completion result.
        index: usize,
        /// The first candidate displayed in the popup's current viewport.
        first_visible: usize,
    },
    /// The popup outside candidate rows. The wheel still owns this area.
    CompletionChrome {
        /// The first candidate displayed in the popup's current viewport.
        first_visible: usize,
    },
    /// The rule cell between two result columns, for resizing.
    ColumnEdge {
        /// Zero-based source column to the left of the edge.
        column: usize,
    },
}

/// Resolves a screen cell to the region under it.
///
/// Unowned cells return `None`. An open overlay takes precedence over the
/// panes behind it.
#[must_use]
pub fn region_at(model: &Model, area: Rect, column: u16, row: u16) -> Option<Region> {
    if !in_rect(area, column, row) {
        return None;
    }

    // Overlays own the frame they are painted over. They are checked topmost
    // first, in the same order `layout::render` draws them, so a click resolves
    // to the region a user can actually see.
    if model.password_prompt.is_some()
        || model.setup.is_some()
        || model.name_prompt.is_some()
        || model.parameter_prompt.is_some()
        || model.update_prompt.is_some()
        || model.pending_update.is_some()
        || model.pending_copy.is_some()
        || model.pending_plan.is_some()
        || model.pending_import.is_some()
        || model.pending_operation.is_some()
        || model.pending_run.is_some()
        || model.prefix_pending
        || model.connection_details
    {
        return None;
    }
    if let Some(palette) = &model.palette {
        return palette::hit_region(palette, model, &model.presentation, area, column, row);
    }
    if model.notice_details.is_some()
        || model.definition.is_some()
        || model.schema_diagram.is_some()
        || model.server_activity.is_some()
        || model.security_audit.is_some()
        || model.schema_diff.is_some()
        || model.import_wizard.is_some()
        || model.routine_runner.is_some()
        || model.maintenance_ops.is_some()
        || model.query_performance.is_some()
        || model.index_advisor.is_some()
        || model.wal_observability.is_some()
        || model.connection_pool.is_some()
        || model.data_masking.is_some()
        || model.data_sync.is_some()
        || model.synthetic_seed.is_some()
        || model.snippet_library.is_some()
        || model.lint_findings.is_some()
        || model.logical_replication.is_some()
        || model.cluster_config.is_some()
        || model.data_browser.is_some()
        || model.plan_diff.is_some()
        || model.result_analytics.is_some()
        || model.result_diff.is_some()
        || model.query_bench.is_some()
        || model.schema_snapshot.is_some()
        || model.sql_runbook.is_some()
        || model.inspector.is_some()
        || model.help_open
    {
        return None;
    }
    if model.find_replace.is_some() {
        return None;
    }
    if let Some(menu) = &model.completion.menu {
        return editor::completion_region_at(model, menu, area, column, row);
    }

    let geometry = pane_geometry(model, area);
    if layout_mode(area) == LayoutMode::TooSmall {
        return None;
    }
    if in_rect(geometry.header, column, row) {
        if header::palette_control(model, geometry.header)
            .is_some_and(|(control, _)| in_rect(control, column, row))
        {
            return Some(Region::PaletteOpen);
        }
        return Some(Region::Header);
    }
    if in_rect(geometry.footer, column, row) {
        return Some(Region::Footer);
    }
    if geometry
        .vertical_split
        .is_some_and(|rect| in_rect(rect, column, row))
    {
        return Some(Region::VerticalSplit);
    }
    if geometry
        .horizontal_split
        .is_some_and(|rect| in_rect(rect, column, row))
    {
        return Some(Region::HorizontalSplit);
    }
    if let Some(tree) = geometry.objects.filter(|rect| in_rect(*rect, column, row)) {
        return sidebar_row_region(model, tree, column, row);
    }
    if let Some(editor) = geometry.editor.filter(|rect| in_rect(*rect, column, row)) {
        return editor_region(model, editor, column, row);
    }
    if let Some(results) = geometry.results.filter(|rect| in_rect(*rect, column, row)) {
        return results_region(model, results, column, row);
    }
    None
}

/// Whether an open modal or overlay hides the underlying workspace panes.
#[must_use]
pub const fn overlay_blocks_panes(model: &Model) -> bool {
    model.password_prompt.is_some()
        || model.name_prompt.is_some()
        || model.parameter_prompt.is_some()
        || model.update_prompt.is_some()
        || model.pending_update.is_some()
        || model.pending_copy.is_some()
        || model.pending_plan.is_some()
        || model.pending_import.is_some()
        || model.pending_operation.is_some()
        || model.pending_run.is_some()
        || model.prefix_pending
        || model.connection_details
        || model.palette.is_some()
        || model.notice_details.is_some()
        || model.definition.is_some()
        || model.schema_diagram.is_some()
        || model.server_activity.is_some()
        || model.security_audit.is_some()
        || model.schema_diff.is_some()
        || model.import_wizard.is_some()
        || model.routine_runner.is_some()
        || model.maintenance_ops.is_some()
        || model.query_performance.is_some()
        || model.index_advisor.is_some()
        || model.wal_observability.is_some()
        || model.connection_pool.is_some()
        || model.data_masking.is_some()
        || model.data_sync.is_some()
        || model.synthetic_seed.is_some()
        || model.snippet_library.is_some()
        || model.lint_findings.is_some()
        || model.logical_replication.is_some()
        || model.cluster_config.is_some()
        || model.data_browser.is_some()
        || model.plan_diff.is_some()
        || model.result_analytics.is_some()
        || model.result_diff.is_some()
        || model.query_bench.is_some()
        || model.schema_snapshot.is_some()
        || model.sql_runbook.is_some()
        || model.inspector.is_some()
        || model.help_open
        || model.setup.is_some()
        || model.completion.menu.is_some()
        || model.find_replace.is_some()
}

/// Resolves which pane interior owns a screen cell when no overlay covers the
/// workspace and the cell is not on a border, header, footer or split bar.
#[must_use]
pub fn pane_at(model: &Model, area: Rect, column: u16, row: u16) -> Option<Focus> {
    if !in_rect(area, column, row) || overlay_blocks_panes(model) {
        return None;
    }
    if layout_mode(area) == LayoutMode::TooSmall {
        return None;
    }
    let geometry = pane_geometry(model, area);
    if in_rect(geometry.header, column, row)
        || in_rect(geometry.footer, column, row)
        || geometry
            .vertical_split
            .is_some_and(|rect| in_rect(rect, column, row))
        || geometry
            .horizontal_split
            .is_some_and(|rect| in_rect(rect, column, row))
    {
        return None;
    }
    if let Some(tree) = geometry.objects
        && in_rect(inner_rect(tree), column, row)
    {
        return Some(Focus::Objects);
    }
    if let Some(editor) = geometry.editor
        && in_rect(inner_rect(editor), column, row)
    {
        return Some(Focus::Editor);
    }
    if let Some(results) = geometry.results
        && in_rect(inner_rect(results), column, row)
    {
        return Some(Focus::Results);
    }
    None
}

/// Maps a cell inside the object tree to the row it selects.
fn sidebar_row_region(model: &Model, pane: Rect, column: u16, row: u16) -> Option<Region> {
    let inner = inner_rect(pane);
    if !in_rect(inner, column, row) {
        return None;
    }
    if model.tree.error.is_some() || (model.tree.loading && model.tree.roots.is_empty()) {
        return None;
    }
    let rows = model.tree.rows();
    if rows.is_empty() {
        return None;
    }
    // The filter sits on its own row above the rows, exactly as it is drawn.
    let body = objects::content_area(model, inner);
    if !in_rect(body, column, row) {
        return None;
    }
    let visible = body.height as usize;
    let offset = model
        .tree
        .window
        .start(model.tree.selected, rows.len(), visible);
    let index = offset.saturating_add(usize::from(row.saturating_sub(body.y)));
    if index >= rows.len() {
        return None;
    }
    Some(Region::SidebarRow { index })
}

/// Maps a cell inside the editor pane to a tab, gutter line, or text position.
fn editor_region(model: &Model, editor: Rect, column: u16, row: u16) -> Option<Region> {
    let inner = inner_rect(editor);
    if !in_rect(inner, column, row) {
        return None;
    }
    let mut header_inner = inner;
    if model.recovery_banner.is_some() && header_inner.height > 0 {
        if row == header_inner.y {
            return None;
        }
        header_inner.y = header_inner.y.saturating_add(1);
        header_inner.height = header_inner.height.saturating_sub(1);
    }
    let show_tab_bar = (model.buffers.count() > 1
        || model.buffers.split_mode != crate::buffer::EditorSplitMode::None)
        && header_inner.height > 2
        && header_inner.width >= 10;
    if show_tab_bar && row == header_inner.y {
        return editor::tab_bar_hit(
            model,
            &model.presentation,
            Rect::new(header_inner.x, header_inner.y, header_inner.width, 1),
            column,
        );
    }
    let text_inner = editor::primary_text_area(model, editor);
    if !in_rect(text_inner, column, row) || text_inner.width == 0 || text_inner.height == 0 {
        return None;
    }
    let line_count = model.editor.line_count();
    let gutter = line_count.to_string().len().max(2);
    // The renderer draws the right-aligned number, a space, a statement marker
    // and then the text, so text starts this far in from the pane border.
    let text_start = text_inner
        .x
        .saturating_add(u16::try_from(gutter.saturating_add(2)).unwrap_or(u16::MAX));
    let (cursor_line, _) = model.editor.position();
    let height = text_inner.height as usize;
    let offset = model.editor.scroll_row(line_count, height);
    let line = offset
        .saturating_add(usize::from(row.saturating_sub(text_inner.y)))
        .saturating_add(1);
    if line > line_count {
        return None;
    }
    if column < text_start {
        return Some(Region::EditorGutter { line });
    }
    let capacity = usize::from(text_inner.width).saturating_sub(gutter + 2);
    if capacity == 0 {
        return None;
    }
    let viewport = editor::view::viewport(&model.editor, capacity);
    let cell = usize::from(column.saturating_sub(text_start));
    let line_text = model.editor.line_text(line);
    let column = if model.focus == crate::app::model::Focus::Editor
        && line == cursor_line
        && viewport.blank_caret
        && cell == viewport.caret_cell
    {
        viewport.caret_column
    } else {
        editor::view::LineView::project(line_text, viewport.offset.saturating_add(cell), 1, None)
            .column_at(viewport.offset.saturating_add(cell))
    };
    Some(Region::EditorText { line, column })
}

/// The editor's drawable line and text-column capacity.
pub(crate) struct EditorViewport {
    /// How many lines fit.
    pub(crate) rows: usize,
    /// How many display cells fit for line text (excluding gutter and marker).
    pub(crate) columns: usize,
}

/// What the primary editor pane shows, or `None` when it has no drawable text area.
pub(crate) fn editor_viewport(model: &Model, area: Rect) -> Option<EditorViewport> {
    let pane = pane_geometry(model, area).editor?;
    let text_inner = editor::primary_text_area(model, pane);
    if text_inner.width == 0 || text_inner.height == 0 {
        return None;
    }
    let gutter = model.editor.line_count().to_string().len().max(2);
    let columns = usize::from(text_inner.width).saturating_sub(gutter + 2);
    Some(EditorViewport {
        rows: usize::from(text_inner.height),
        columns,
    })
}

/// The rows that fit in the object tree, or `None` when it draws none.
pub(crate) fn objects_viewport(model: &Model, area: Rect) -> Option<usize> {
    let pane = pane_geometry(model, area).objects?;
    Some(objects::content_capacity(model, pane)).filter(|rows| *rows > 0)
}

/// The part of the result grid that is on screen.
pub(crate) struct ResultsViewport {
    /// How many rows fit.
    pub(crate) rows: usize,
    /// The source columns drawn, in order.
    pub(crate) columns: Vec<usize>,
}

/// What the result grid shows, or `None` when something else is in its place.
pub(crate) fn results_viewport(model: &Model, area: Rect) -> Option<ResultsViewport> {
    let set = grid_result(model)?;
    let inner = inner_rect(pane_geometry(model, area).results?);
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let count = model.displayed_rows().len();
    let drawable =
        results::grid_rows(model, set, model.presentation.spacing(), inner, count).drawable;
    let needs_scrollbar = drawable > 0 && count > drawable;
    let grid_width = usize::from(inner.width).saturating_sub(usize::from(needs_scrollbar));
    Some(ResultsViewport {
        rows: drawable.max(1),
        columns: grid_columns(model, set, grid_width).0,
    })
}

/// The result that the Results pane draws as a grid, if it draws one.
fn grid_result(model: &Model) -> Option<&crate::query::result::ResultSet> {
    if model.plan.is_visible()
        || model.expanded_row
        || model.transaction == crate::query::result::TransactionState::Failed
        || model.error.is_some()
    {
        return None;
    }
    model.visible_result().filter(|set| set.is_available())
}

/// The source columns on screen, and the width of every source column.
fn grid_columns(
    model: &Model,
    set: &crate::query::result::ResultSet,
    grid_width: usize,
) -> (Vec<usize>, Vec<usize>) {
    let widths: Vec<usize> = model
        .result_grid
        .automatic_widths(set)
        .iter()
        .enumerate()
        .map(|(index, automatic)| model.result_grid.width_for(index, *automatic))
        .collect();
    let visible_columns = model.result_grid.visible_columns(set.columns.len());
    let selected_column = visible_columns
        .iter()
        .copied()
        .find(|index| *index == model.selected_column)
        .or_else(|| visible_columns.first().copied());
    let window = model.result_grid.column_window(
        &visible_columns,
        selected_column.unwrap_or(0),
        &widths,
        grid_width.saturating_sub(results::grid_gutter(set, grid_width) + 1),
    );
    (window, widths)
}

/// Maps a cell inside the results pane to a header, value cell or scrollbar.
fn results_region(model: &Model, pane: Rect, column: u16, row: u16) -> Option<Region> {
    let set = grid_result(model)?;
    let inner = inner_rect(pane);
    if !in_rect(inner, column, row) || inner.width == 0 || inner.height == 0 {
        return None;
    }

    let rows = model.displayed_rows();
    let layout = results::grid_rows(model, set, model.presentation.spacing(), inner, rows.len());
    let header_rows = layout.header();
    let drawable_rows = layout.drawable;
    let visible_rows = drawable_rows.max(1);
    let needs_scrollbar = drawable_rows > 0 && rows.len() > drawable_rows;
    let grid_width = (inner.width as usize).saturating_sub(usize::from(needs_scrollbar));

    let top = usize::from(row.saturating_sub(inner.y));
    if needs_scrollbar
        && column == inner.x.saturating_add(inner.width).saturating_sub(1)
        && top >= header_rows
        && top < header_rows + drawable_rows
    {
        return Some(Region::ResultsScrollbar);
    }

    let gutter = results::grid_gutter(set, grid_width);
    let (window, widths) = grid_columns(model, set, grid_width);
    let content_x = inner
        .x
        .saturating_add(u16::try_from(gutter.saturating_add(1)).unwrap_or(u16::MAX));

    if top == layout.column_header() {
        if let Some(column) = column_at(&window, &widths, content_x, column) {
            return Some(Region::ResultsHeaderCell { column });
        }
        if let Some(column) = column_edge_at(&window, &widths, content_x, column) {
            return Some(Region::ColumnEdge { column });
        }
        return None;
    }
    if top < header_rows || top >= header_rows + drawable_rows {
        return None;
    }
    let position = model
        .result_grid
        .window
        .start(model.selected_row, rows.len(), visible_rows)
        .saturating_add(top.saturating_sub(header_rows));
    if position >= rows.len() {
        return None;
    }
    // A narrow result leaves most of the pane empty. A click there means the row.
    let beside =
        column >= content_x && column_edge_at(&window, &widths, content_x, column).is_none();
    let kept = window
        .iter()
        .find(|index| **index == model.selected_column)
        .or(window.last())
        .copied();
    column_at(&window, &widths, content_x, column)
        .or(kept.filter(|_| beside))
        .map(|column| Region::ResultsCell {
            row: position,
            column,
        })
}

/// The source column whose cell contains a screen column, if any.
fn column_at(window: &[usize], widths: &[usize], content_x: u16, column: u16) -> Option<usize> {
    let mut x = content_x;
    for (position, index) in window.iter().enumerate() {
        if position > 0 {
            // The rule and the space after it separate two columns.
            if column == x || column == x.saturating_add(1) {
                return None;
            }
            x = x.saturating_add(2);
        }
        let width = widths
            .get(*index)
            .copied()
            .unwrap_or(crate::app::grid::MIN_COLUMN_WIDTH);
        let block = u16::try_from(width.saturating_add(1)).unwrap_or(u16::MAX);
        if column >= x && column < x.saturating_add(block) {
            return Some(*index);
        }
        x = x.saturating_add(block);
    }
    None
}

/// The source column to the left of the rule cell, for resizing.
fn column_edge_at(
    window: &[usize],
    widths: &[usize],
    content_x: u16,
    column: u16,
) -> Option<usize> {
    let mut x = content_x;
    let mut left = None;
    for (position, index) in window.iter().enumerate() {
        if position > 0 {
            if column == x || column == x.saturating_add(1) {
                return left;
            }
            x = x.saturating_add(2);
        }
        let width = widths
            .get(*index)
            .copied()
            .unwrap_or(crate::app::grid::MIN_COLUMN_WIDTH);
        x = x.saturating_add(u16::try_from(width.saturating_add(1)).unwrap_or(u16::MAX));
        left = Some(*index);
    }
    None
}

/// Whether a screen cell lies inside a rectangle.
fn in_rect(rect: Rect, column: u16, row: u16) -> bool {
    rect.width > 0
        && rect.height > 0
        && column >= rect.x
        && column < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

/// The rectangle inside a one-cell bordered pane.
const fn inner_rect(rect: Rect) -> Rect {
    Rect {
        x: rect.x.saturating_add(1),
        y: rect.y.saturating_add(1),
        width: rect.width.saturating_sub(2),
        height: rect.height.saturating_sub(2),
    }
}

#[cfg(test)]
mod tests;
