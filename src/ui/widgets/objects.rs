use super::{
    action_key_label, focus_accent_style, hairline_rule, input_cursor, inset_empty_area,
    pane_block_line_with_motion, render_scrollbar, wrapped_line_count,
};
use crate::app::model::{Focus, Model};
use crate::query::value::{display_width, sanitize_for_display, truncate_to_width};
use crate::ui::glyphs::Icon;
use crate::ui::keymap::Keymap;
use crate::ui::layout::{LayoutMode, Presentation, layout_mode, pane_geometry};
use crate::ui::theme::{Theme, Token};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};

/// The row rectangle after the pane border, optional filter and reload notice.
pub(crate) fn content_area(model: &Model, inner: Rect) -> Rect {
    let filter_height = u16::from(model.tree.filtering || !model.tree.filter.is_empty());
    let notice_height = 2 * u16::from(model.completion.catalog.deferral().is_some());
    let reserved = (filter_height + notice_height).min(inner.height);
    Rect::new(
        inner.x,
        inner.y + reserved,
        inner.width,
        inner.height - reserved,
    )
}

pub(crate) fn content_capacity(model: &Model, pane: Rect) -> usize {
    let body = content_area(model, super::inner_rect(pane));
    if body.width == 0
        || model.tree.error.is_some()
        || (model.tree.loading && model.tree.roots.is_empty())
    {
        0
    } else {
        usize::from(body.height)
    }
}

pub(crate) fn render_objects(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let focused = model.focus == Focus::Objects;
    let unicode = !presentation.glyphs.is_ascii();
    let focus_pulse = (focused && !model.reduced_motion && !presentation.reduced_motion)
        .then(|| model.motion().focus_pulse())
        .flatten();

    // The title doubles as a breadcrumb, so the path to the selected object is
    // visible without a second row of interface.
    let block = pane_block_line_with_motion(
        objects_title_line(model, presentation, focused, focus_pulse, area.width),
        focused,
        focus_pulse,
        presentation,
    );
    let inner = block.inner(area);
    block.render(area, buf);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if let Some(error) = &model.tree.error {
        Paragraph::new(vec![
            Line::from(Span::styled(
                error.headline.clone(),
                theme.style(Token::Danger),
            )),
            Line::from(Span::styled(
                error.next_action.clone().unwrap_or_else(|| {
                    format!(
                        "{} Reload the object tree when the connection is usable.",
                        action_key_label(keymap, &crate::app::Action::ReloadObjects)
                    )
                }),
                theme.style(Token::Muted),
            )),
        ])
        .wrap(Wrap { trim: true })
        .render(inner, buf);
        return;
    }

    if model.tree.loading && model.tree.roots.is_empty() {
        let leader = if presentation.reduced_motion {
            String::new()
        } else {
            format!("{} ", presentation.glyphs.spinner(model.frame))
        };
        Paragraph::new(Line::from(vec![
            Span::styled(leader, theme.style(Token::Info)),
            Span::styled("Reading the catalogue", theme.style(Token::Text)),
        ]))
        .render(inner, buf);
        return;
    }

    let rows = model.tree.rows();
    let mut lines: Vec<Line> = Vec::new();

    // The filter is shown as a line of its own so it is never mistaken for a row.
    let body = content_area(model, inner);
    if model.tree.filtering || !model.tree.filter.is_empty() {
        // The search mark comes from the glyph tiers (U+2315 rendered blank
        // in common Nerd Font Mono builds). ASCII keeps `/`, because the
        // ASCII search mark `>` is also the closed-node chevron and the
        // filter line must never look like a row.
        let mark = if presentation.glyphs.is_ascii() {
            "/".to_owned()
        } else {
            format!("{} ", presentation.glyphs.search_prompt())
        };
        let safe_filter = sanitize_for_display(&model.tree.filter);
        let cursor = if model.tree.filtering {
            input_cursor(presentation)
        } else {
            ""
        };
        let [filter_area, _] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(inner);
        let filter_token = if model.tree.filtering {
            Token::Focus
        } else {
            Token::Muted
        };
        let filter_width = usize::from(filter_area.width);
        let prefix = format!(" {mark}");
        let body_budget =
            filter_width.saturating_sub(display_width(&prefix) + display_width(cursor));
        let shown_filter = if display_width(&safe_filter) <= body_budget {
            safe_filter
        } else {
            let ellipsis = if unicode { "\u{2026}" } else { "..." };
            let tail_budget = body_budget.saturating_sub(ellipsis.len().min(body_budget));
            let mut tail = Vec::new();
            let mut used_tail = 0usize;
            for ch in safe_filter.chars().rev() {
                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if used_tail + cw > tail_budget {
                    break;
                }
                used_tail += cw;
                tail.push(ch);
            }
            tail.reverse();
            let suffix: String = tail.into_iter().collect();
            if body_budget >= display_width(ellipsis) {
                format!("{ellipsis}{suffix}")
            } else {
                suffix
            }
        };
        let prompt = truncate_to_width(
            &format!("{prefix}{shown_filter}{cursor}"),
            filter_width,
            unicode,
        );
        // What is shown is not all of it, so the line says so. Without a match the
        // empty tree says it in full.
        let unread = match model.tree.filter_gaps().unread {
            0 => String::new(),
            _ if rows.is_empty() || model.tree.filter.trim().is_empty() => String::new(),
            count => format!("{count} unread "),
        };
        let mut pad = filter_width.saturating_sub(display_width(&prompt));
        let mut filter_spans = vec![Span::styled(prompt, theme.on_stripe(filter_token))];
        if !unread.is_empty() && pad > display_width(&unread) {
            pad -= display_width(&unread);
            filter_spans.push(Span::styled(" ".repeat(pad), theme.stripe()));
            filter_spans.push(Span::styled(unread, theme.on_stripe(Token::Warning)));
        } else if pad > 0 {
            filter_spans.push(Span::styled(" ".repeat(pad), theme.stripe()));
        }
        Paragraph::new(Line::from(filter_spans).style(theme.stripe())).render(filter_area, buf);
    }

    if let Some(reason) = model.completion.catalog.deferral() {
        let offset = u16::from(model.tree.filtering || !model.tree.filter.is_empty());
        if offset < inner.height {
            let notice = Rect::new(
                inner.x,
                inner.y + offset,
                inner.width,
                (inner.height - offset).min(2),
            );
            let title = crate::postgres::session::CatalogueDeferral::TITLE;
            Paragraph::new(vec![
                Line::from(Span::styled(
                    truncate_to_width(title, usize::from(notice.width), unicode),
                    theme.style(Token::Info),
                )),
                Line::from(Span::styled(
                    truncate_to_width(reason.hint(), usize::from(notice.width), unicode),
                    theme.style(Token::Muted),
                )),
            ])
            .render(notice, buf);
        }
        if model.tree.roots.is_empty() {
            return;
        }
    }

    if rows.is_empty() {
        render_empty_objects(model, keymap, presentation, body, buf);
        return;
    }

    let visible = body.height as usize;
    let offset = model
        .tree
        .window
        .start(model.tree.selected, rows.len(), visible);
    let needs_scrollbar = rows.len() > visible && body.width > 1;
    let max_row_width = usize::from(body.width).saturating_sub(usize::from(needs_scrollbar));
    let filter_query = model.tree.filter.trim();
    let mut selected_y = None;
    let mut resting_selected_y = None;
    let has_distinct_stripe = theme.stripe().bg.is_some() && theme.has_visible_stripe();

    for (screen_row, (index, row)) in rows
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .enumerate()
    {
        let selected = focused && index == model.tree.selected;
        let resting_selected = !focused && index == model.tree.selected;
        if selected {
            selected_y = Some(body.y + u16::try_from(screen_row).unwrap_or(0));
        } else if resting_selected {
            resting_selected_y = Some(body.y + u16::try_from(screen_row).unwrap_or(0));
        }
        let mut spans = Vec::new();
        let node = model.tree.node(&row.path);

        if selected {
            let selection_style = theme.style(Token::Selection);
            for _ in 0..row.depth {
                spans.push(Span::styled(
                    presentation.glyphs.indent_guide(),
                    selection_style,
                ));
            }

            if row.expandable {
                spans.push(Span::styled(
                    format!("{} ", presentation.glyphs.chevron(row.expanded)),
                    selection_style,
                ));
            } else {
                spans.push(Span::styled("  ", selection_style));
            }

            let icon = presentation.icon(row_icon(&row.row_kind));
            if !icon.is_empty() {
                spans.push(Span::styled(icon, selection_style));
            }

            let prefix_width: usize = spans.iter().map(|s| display_width(&s.content)).sum();
            let label_budget = max_row_width.saturating_sub(prefix_width);
            let label = truncate_to_width(&sanitize_for_display(&row.label), label_budget, unicode);
            spans.push(Span::styled(label, selection_style));

            push_bounded_row_detail(
                &mut spans,
                row,
                max_row_width,
                unicode,
                model,
                presentation,
                selection_style,
            );

            let line = Line::from(spans).style(selection_style);
            lines.push(line);
            continue;
        }

        // Indent guides for unselected rows stay whisper-quiet in Border tone
        for _ in 0..row.depth {
            spans.push(Span::styled(
                presentation.glyphs.indent_guide(),
                theme.style(Token::Border),
            ));
        }

        if row.expandable {
            let chevron_token = if resting_selected {
                Token::Focus
            } else {
                Token::Muted
            };
            spans.push(Span::styled(
                format!("{} ", presentation.glyphs.chevron(row.expanded)),
                theme.style(chevron_token),
            ));
        } else if resting_selected {
            // A quiet resting indicator in the leaf gutter links the selected
            // row to the breadcrumb above it and survives ASCII and no-colour.
            let marker = if unicode { "\u{258e} " } else { "| " };
            spans.push(Span::styled(marker, theme.style(Token::Focus)));
        } else {
            spans.push(Span::styled("  ", theme.style(Token::Muted)));
        }

        let resting_label_style = |token: Token| {
            let style = theme.style(token);
            if resting_selected && !has_distinct_stripe {
                style.add_modifier(Modifier::UNDERLINED)
            } else {
                style
            }
        };

        let prefix_width: usize = spans.iter().map(|s| display_width(&s.content)).sum();
        let remaining_after_prefix = max_row_width.saturating_sub(prefix_width);

        match &row.row_kind {
            crate::app::tree::RowKind::Schema { usable } => {
                let (icon_token, label_token) = if *usable {
                    (Token::Focus, Token::Header)
                } else {
                    (Token::Muted, Token::Muted)
                };
                let budget = push_icon_and_budget(
                    &mut spans,
                    presentation.icon(Icon::Schema),
                    theme.style(icon_token),
                    remaining_after_prefix,
                );
                let label = truncate_to_width(&sanitize_for_display(&row.label), budget, unicode);
                push_highlighted_label(
                    &mut spans,
                    &label,
                    filter_query,
                    resting_label_style(label_token),
                    theme,
                );
            }
            crate::app::tree::RowKind::Group(kind) => {
                let budget = push_icon_and_budget(
                    &mut spans,
                    presentation.icon(group_icon(*kind)),
                    theme.style(Token::Info),
                    remaining_after_prefix,
                );
                if let Some(crate::app::tree::Node {
                    kind:
                        crate::app::tree::NodeKind::Group {
                            count,
                            kind: group_kind,
                            ..
                        },
                    ..
                }) = node
                {
                    let count_str = format!(" ({count})");
                    let name_budget = budget.saturating_sub(display_width(&count_str));
                    let plural = truncate_to_width(group_kind.plural(), name_budget, unicode);
                    push_highlighted_label(
                        &mut spans,
                        &plural,
                        filter_query,
                        resting_label_style(Token::Text),
                        theme,
                    );
                    spans.push(Span::styled(count_str, theme.style(Token::Muted)));
                } else {
                    let label =
                        truncate_to_width(&sanitize_for_display(&row.label), budget, unicode);
                    push_highlighted_label(
                        &mut spans,
                        &label,
                        filter_query,
                        resting_label_style(Token::Text),
                        theme,
                    );
                }
            }
            crate::app::tree::RowKind::Object { kind, readable } => match kind {
                crate::postgres::ObjectKind::Index => {
                    let budget = push_icon_and_budget(
                        &mut spans,
                        presentation.icon(Icon::Index),
                        theme.style(Token::Info),
                        remaining_after_prefix,
                    );
                    let label =
                        truncate_to_width(&sanitize_for_display(&row.label), budget, unicode);
                    push_highlighted_label(
                        &mut spans,
                        &label,
                        filter_query,
                        resting_label_style(Token::Muted),
                        theme,
                    );
                }
                crate::postgres::ObjectKind::Extension => {
                    let budget = push_icon_and_budget(
                        &mut spans,
                        presentation.icon(Icon::Extension),
                        theme.style(Token::Success),
                        remaining_after_prefix,
                    );
                    let label =
                        truncate_to_width(&sanitize_for_display(&row.label), budget, unicode);
                    push_highlighted_label(
                        &mut spans,
                        &label,
                        filter_query,
                        resting_label_style(Token::Text),
                        theme,
                    );
                }
                _ => {
                    let budget = push_icon_and_budget(
                        &mut spans,
                        presentation.icon(group_icon(*kind)),
                        theme.style(object_semantic_token(*kind)),
                        remaining_after_prefix,
                    );
                    let label_token = if *readable {
                        Token::Text
                    } else {
                        Token::Warning
                    };
                    let label =
                        truncate_to_width(&sanitize_for_display(&row.label), budget, unicode);
                    push_highlighted_label(
                        &mut spans,
                        &label,
                        filter_query,
                        resting_label_style(label_token),
                        theme,
                    );
                }
            },
            crate::app::tree::RowKind::Column { primary_key, .. } => {
                let icon = presentation.icon(if *primary_key {
                    Icon::KeyColumn
                } else {
                    Icon::Column
                });
                let (icon_token, label_token) = if *primary_key {
                    (Token::Warning, Token::Text)
                } else {
                    (Token::Muted, Token::Muted)
                };
                let budget = push_icon_and_budget(
                    &mut spans,
                    icon,
                    theme.style(icon_token),
                    remaining_after_prefix,
                );
                let label = truncate_to_width(&sanitize_for_display(&row.label), budget, unicode);
                push_highlighted_label(
                    &mut spans,
                    &label,
                    filter_query,
                    resting_label_style(label_token),
                    theme,
                );
            }
            crate::app::tree::RowKind::Message => {
                let budget = push_icon_and_budget(
                    &mut spans,
                    presentation.icon(Icon::Info),
                    theme.style(Token::Muted),
                    remaining_after_prefix,
                );
                let label = truncate_to_width(&sanitize_for_display(&row.label), budget, unicode);
                push_highlighted_label(
                    &mut spans,
                    &label,
                    filter_query,
                    resting_label_style(Token::Muted),
                    theme,
                );
            }
        }

        let detail_style = if row.loading && !presentation.reduced_motion {
            theme.style(Token::Info)
        } else {
            theme.style(Token::Muted)
        };
        push_bounded_row_detail(
            &mut spans,
            row,
            max_row_width,
            unicode,
            model,
            presentation,
            detail_style,
        );

        let line = Line::from(spans);
        lines.push(line);
    }

    Paragraph::new(lines).render(body, buf);

    if let Some(sy) = selected_y {
        let selection_style = theme.style(Token::Selection);
        let row_end = body
            .x
            .saturating_add(u16::try_from(max_row_width).unwrap_or(body.width));
        for x in body.x..row_end {
            buf[(x, sy)].set_style(selection_style);
        }
    } else if let Some(ry) = resting_selected_y
        && let Some(stripe_bg) = theme.stripe().bg
    {
        let row_end = body
            .x
            .saturating_add(u16::try_from(max_row_width).unwrap_or(body.width));
        for x in body.x..row_end {
            buf[(x, ry)].set_bg(stripe_bg);
        }
    }

    if needs_scrollbar {
        render_scrollbar(
            rows.len(),
            visible,
            offset,
            presentation,
            focused,
            Rect {
                x: body.x + body.width.saturating_sub(1),
                y: body.y,
                width: 1,
                height: body.height,
            },
            buf,
        );
    }
}

fn push_highlighted_label(
    spans: &mut Vec<Span<'static>>,
    label: &str,
    filter: &str,
    base_style: Style,
    theme: &Theme,
) {
    if filter.is_empty() || label.is_empty() {
        spans.push(Span::styled(label.to_owned(), base_style));
        return;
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
    let needle: Vec<char> = filter
        .chars()
        .map(|ch| ch.to_lowercase().next().unwrap_or(ch))
        .collect();
    if needle.is_empty() || needle.len() > chars.len() {
        spans.push(Span::styled(label.to_owned(), base_style));
        return;
    }

    let mut matched = vec![false; chars.len()];
    let mut idx = 0usize;
    while idx + needle.len() <= chars.len() {
        if (0..needle.len()).all(|k| chars[idx + k].2 == needle[k]) {
            matched[idx..idx + needle.len()].fill(true);
            idx += needle.len();
        } else {
            idx += 1;
        }
    }

    let highlight_style = theme
        .style(Token::Focus)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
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
}

/// Compact Objects leaves the footer available for retained-data warnings.
pub(super) fn compact_insert_template_notice(model: &Model) -> Option<&str> {
    model.insert_template_notice.as_deref().filter(|_| {
        let area = Rect::new(0, 0, model.size.0, model.size.1);
        model.focus == Focus::Objects
            && layout_mode(area) == LayoutMode::Compact
            && pane_geometry(model, area).objects.is_some()
    })
}

fn objects_title_line(
    model: &Model,
    presentation: &Presentation,
    focused: bool,
    focus_pulse: Option<f32>,
    area_width: u16,
) -> Line<'static> {
    let theme = &presentation.theme;
    let unicode = !presentation.glyphs.is_ascii();
    let pad = usize::from(presentation.spacing().title_padding) * 2;
    let leader_w = usize::from(focused) * 2;
    let focused_w = if focused { 10 } else { 0 };
    let title_budget = usize::from(area_width).saturating_sub(2 + pad + leader_w + focused_w);
    let insert_notice = compact_insert_template_notice(model);
    let zoomed = model.splits.zoomed
        && focused
        && insert_notice.is_none_or(|notice| display_width(notice) + 9 <= title_budget);
    let avail = title_budget.saturating_sub(if zoomed { 9 } else { 0 });

    let mut spans = Vec::new();
    if zoomed {
        spans.push(Span::styled("(zoomed) ", theme.style(Token::Info)));
    }
    let focus_style = focus_accent_style(theme, focus_pulse).add_modifier(Modifier::BOLD);
    let primary_style = if focused {
        focus_style
    } else {
        theme.style(Token::Header)
    };
    let icon = presentation.icon(Icon::View);

    if let Some(notice) = insert_notice {
        spans.push(Span::styled(
            truncate_to_width(notice, avail, unicode),
            theme.style(Token::Warning),
        ));
    } else if let Some(row) = model.tree.selected_row() {
        let separator = if unicode { " \u{203a} " } else { " > " };
        let mut trail = Vec::new();
        for depth in 0..=row.depth {
            let ancestor = &row.path[..=depth];
            if let Some(node) = model.tree.node(ancestor) {
                trail.push(sanitize_for_display(&node.label()));
            }
        }
        let raw_path = if trail.is_empty() {
            "Objects".to_owned()
        } else {
            trail.join(separator)
        };
        let full_crumb = format!("{icon}{raw_path}");
        let truncated = truncate_to_width(&full_crumb, avail, unicode);
        let used = display_width(&truncated);
        if let Some(pos) = truncated.rfind(separator) {
            let prefix_end = pos + separator.len();
            spans.push(Span::styled(
                truncated[..prefix_end].to_owned(),
                theme.style(Token::Muted),
            ));
            spans.push(Span::styled(
                truncated[prefix_end..].to_owned(),
                primary_style,
            ));
        } else {
            spans.push(Span::styled(truncated, primary_style));
        }
        let rem = avail.saturating_sub(used);
        if !model.tree.filter.is_empty() && rem >= 8 {
            let hint = truncate_to_width(
                &format!("  filter: {}", sanitize_for_display(&model.tree.filter)),
                rem,
                unicode,
            );
            spans.push(Span::styled(hint, theme.style(Token::Muted)));
        }
    } else {
        let base = truncate_to_width(&format!("{icon}Objects"), avail, unicode);
        let used = display_width(&base);
        spans.push(Span::styled(base, primary_style));
        let rem = avail.saturating_sub(used);
        if !model.tree.filter.is_empty() && rem >= 8 {
            let hint = truncate_to_width(
                &format!("  filter: {}", sanitize_for_display(&model.tree.filter)),
                rem,
                unicode,
            );
            spans.push(Span::styled(hint, theme.style(Token::Muted)));
        } else if !model.tree.roots.is_empty() && rem >= 10 {
            let count = model.tree.roots.len();
            let noun = if count == 1 { "schema" } else { "schemas" };
            let hint = truncate_to_width(&format!("  {count} {noun}"), rem, unicode);
            spans.push(Span::styled(hint, theme.style(Token::Muted)));
        }
    }

    if focused {
        spans.push(Span::styled(" [focused]", focus_style));
    }
    Line::from(spans)
}

fn push_icon_and_budget(
    spans: &mut Vec<Span<'static>>,
    icon: String,
    icon_style: Style,
    remaining: usize,
) -> usize {
    let icon_w = display_width(&icon);
    if !icon.is_empty() {
        spans.push(Span::styled(icon, icon_style));
    }
    remaining.saturating_sub(icon_w)
}

fn push_bounded_row_detail(
    spans: &mut Vec<Span<'static>>,
    row: &crate::app::tree::TreeRow,
    max_width: usize,
    unicode: bool,
    model: &Model,
    presentation: &Presentation,
    style: Style,
) {
    let used: usize = spans.iter().map(|s| display_width(&s.content)).sum();
    let remaining = max_width.saturating_sub(used);
    if row.loading && !presentation.reduced_motion {
        let suffix = format!(" {}", presentation.glyphs.spinner(model.frame));
        if display_width(&suffix) <= remaining {
            spans.push(Span::styled(suffix, style));
        }
    } else if row.loading {
        if remaining >= 8 {
            spans.push(Span::styled(" loading", style));
        }
    } else if let Some(detail) = &row.detail {
        let detail_budget = remaining.saturating_sub(2);
        let min_budget = if unicode { 3 } else { 5 };
        if detail_budget >= min_budget {
            let clean = sanitize_for_display(detail);
            let clipped = clip_detail(&clean, detail_budget, unicode);
            spans.push(Span::styled(format!("  {clipped}"), style));
        }
    }
}

/// Shortens a row's detail at a `, ` boundary, so a column reads
/// `text, …` rather than `text, not n…`: each fact is shown whole or not at
/// all, and the marker says that more follows. A first fact too wide for the
/// budget falls back to ordinary truncation.
pub(crate) fn clip_detail(detail: &str, budget: usize, unicode: bool) -> String {
    if display_width(detail) <= budget {
        return detail.to_owned();
    }
    let marker = if unicode {
        crate::query::value::TRUNCATION_MARKER.to_string()
    } else {
        crate::query::value::TRUNCATION_MARKER_ASCII.to_owned()
    };
    let facts: Vec<&str> = detail.split(", ").collect();
    (1..facts.len())
        .rev()
        .map(|kept| format!("{}, {marker}", facts[..kept].join(", ")))
        .find(|candidate| display_width(candidate) <= budget)
        .unwrap_or_else(|| truncate_to_width(detail, budget, unicode))
}

fn render_empty_objects(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    body: Rect,
    buf: &mut Buffer,
) {
    let theme = &presentation.theme;
    let empty_area = if body.width >= 36 {
        inset_empty_area(body)
    } else {
        let top_pad = u16::from(body.height >= 7);
        let left_pad = u16::from(body.width >= 4);
        Rect::new(
            body.x + left_pad,
            body.y + top_pad,
            body.width.saturating_sub(left_pad),
            body.height.saturating_sub(top_pad),
        )
    };
    let keycap = theme.keycap(Token::Focus);
    let rule_width = usize::from(empty_area.width).min(28);
    let avail_width = usize::from(empty_area.width);

    let mut prose_lines: Vec<Line<'static>> = Vec::new();
    let mut hint_lines: Vec<Line<'static>> = Vec::new();

    if model.tree.filter.is_empty() {
        if model.connection.is_usable() {
            let reload_key = action_key_label(keymap, &crate::app::Action::ReloadObjects);
            let headline = "No object rows are loaded yet.";
            let prefix = presentation.glyphs.prefix(Icon::Database);
            let mut head_spans = Vec::new();
            if !prefix.is_empty() && display_width(&prefix) + display_width(headline) <= avail_width
            {
                head_spans.push(Span::styled(
                    prefix,
                    theme.style(Token::Focus).add_modifier(Modifier::BOLD),
                ));
            }
            head_spans.push(Span::styled(headline, theme.style(Token::Header)));
            prose_lines.push(Line::from(head_spans));
            prose_lines.push(Line::from(Span::styled(
                "Schemas, tables, and views populate here once loaded.",
                theme.style(Token::Muted),
            )));
            hint_lines.push(Line::from(vec![
                Span::styled(format!(" {reload_key} "), keycap),
                Span::styled("Reload the object tree.", theme.style(Token::Text)),
            ]));
            if empty_area.height >= 8 {
                let palette_key = action_key_label(keymap, &crate::app::Action::OpenPalette);
                let run_key = action_key_label(keymap, &crate::app::Action::RunBuffer);
                let filter_key = action_key_label(keymap, &crate::app::Action::StartFilter);
                hint_lines.push(Line::from(vec![
                    Span::styled(format!(" {palette_key} "), keycap),
                    Span::styled("Command palette", theme.style(Token::Muted)),
                ]));
                hint_lines.push(Line::from(vec![
                    Span::styled(format!(" {run_key} "), keycap),
                    Span::styled("Execute query", theme.style(Token::Muted)),
                ]));
                hint_lines.push(Line::from(vec![
                    Span::styled(format!(" {filter_key} "), keycap),
                    Span::styled("Filter objects", theme.style(Token::Muted)),
                ]));
            }
        } else if matches!(
            model.connection,
            crate::app::model::ConnectionState::Connecting { .. }
        ) {
            prose_lines.push(Line::from(vec![
                Span::styled(
                    presentation.glyphs.prefix(Icon::Info),
                    theme.style(Token::Info).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "Object tree unavailable until connected.",
                    theme.style(Token::Header),
                ),
            ]));
            prose_lines.push(Line::from(Span::styled(
                "The connection is being established.",
                theme.style(Token::Muted),
            )));
        } else if !model.can_choose_connection() {
            // Nothing to pick from, so the one next action is outside the
            // client: name the configuration route and the command-line
            // route rather than offering a key that would open nothing.
            prose_lines.push(Line::from(vec![
                Span::styled(
                    presentation.glyphs.prefix(Icon::Warning),
                    theme.style(Token::Warning).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "Object tree unavailable until connected.",
                    theme.style(Token::Warning).add_modifier(Modifier::BOLD),
                ),
            ]));
            prose_lines.push(Line::from(Span::styled(
                NAME_A_SERVER,
                theme.style(Token::Muted),
            )));
        } else {
            // The picker is the configured route; use its existing key and
            // wording rather than inventing a second description.
            prose_lines.push(Line::from(vec![
                Span::styled(
                    presentation.glyphs.prefix(Icon::Warning),
                    theme.style(Token::Warning).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "Object tree unavailable until connected.",
                    theme.style(Token::Warning).add_modifier(Modifier::BOLD),
                ),
            ]));
            let advice = if model.started_by_default && model.connection_profiles.is_empty() {
                NAME_A_SERVER
            } else {
                "Object names appear after reload."
            };
            prose_lines.push(Line::from(Span::styled(advice, theme.style(Token::Muted))));
            if let Some((key, label)) =
                keymap.contextual_hint(&crate::app::Action::OpenConnectionPicker)
            {
                hint_lines.push(Line::from(vec![
                    Span::styled(format!(" {key} "), keycap),
                    Span::styled(format!("{label}."), theme.style(Token::Text)),
                ]));
            } else {
                hint_lines.push(Line::from(Span::styled(
                    "Open the command palette to choose a connection.",
                    theme.style(Token::Info),
                )));
            }
        }
    } else {
        let gaps = model.tree.filter_gaps();
        let groups = |count: usize| {
            if count == 1 {
                "1 group".to_owned()
            } else {
                format!("{count} groups")
            }
        };
        let headline = if gaps.reading > 0 {
            "No match so far."
        } else if gaps.unread > 0 || model.tree.may_have_changed() {
            "No match in what was read."
        } else {
            "No object matches this filter."
        };
        let prefix = presentation.glyphs.prefix(Icon::Index);
        let mut head_spans = Vec::new();
        if !prefix.is_empty() && display_width(&prefix) + display_width(headline) <= avail_width {
            head_spans.push(Span::styled(
                prefix,
                theme.style(Token::Warning).add_modifier(Modifier::BOLD),
            ));
        }
        head_spans.push(Span::styled(headline, theme.style(Token::Header)));
        prose_lines.push(Line::from(head_spans));
        prose_lines.push(Line::from(Span::styled(
            format!("Searched {:?}.", sanitize_for_display(&model.tree.filter)),
            theme.style(Token::Muted),
        )));
        if gaps.reading > 0 {
            prose_lines.push(Line::from(Span::styled(
                format!("Still reading {}.", groups(gaps.reading)),
                theme.style(Token::Info),
            )));
        }
        if gaps.unread > 0 {
            prose_lines.push(Line::from(Span::styled(
                format!(
                    "Did not look in {}. Open them in the tree to search them.",
                    groups(gaps.unread)
                ),
                theme.style(Token::Warning),
            )));
        }
        if model.tree.may_have_changed() {
            prose_lines.push(Line::from(Span::styled(
                "SQL that ran since may have changed the objects.",
                theme.style(Token::Warning),
            )));
            let reload_key = action_key_label(keymap, &crate::app::Action::ReloadObjects);
            hint_lines.push(Line::from(vec![
                Span::styled(format!(" {reload_key} "), keycap),
                Span::styled("Reload the tree.", theme.style(Token::Text)),
            ]));
        }
        hint_lines.push(Line::from(vec![
            Span::styled(
                format!(
                    " {} ",
                    action_key_label(keymap, &crate::app::Action::Dismiss)
                ),
                keycap,
            ),
            Span::styled(" or", theme.style(Token::Muted)),
            Span::styled(
                format!(
                    " {} ",
                    action_key_label(keymap, &crate::app::Action::StartFilter)
                ),
                keycap,
            ),
            Span::styled("clears the filter.", theme.style(Token::Muted)),
        ]));
    }

    if hint_lines.is_empty() {
        Paragraph::new(prose_lines)
            .wrap(Wrap { trim: true })
            .render(empty_area, buf);
        return;
    }

    let measured = wrapped_line_count(&prose_lines, empty_area.width);
    let prose = Paragraph::new(prose_lines).wrap(Wrap { trim: true });
    let separator_rows = u16::from(empty_area.height >= 6);
    let hints_height = u16::try_from(hint_lines.len())
        .unwrap_or(u16::MAX)
        .min(empty_area.height);
    let max_prose = empty_area
        .height
        .saturating_sub(hints_height + separator_rows);
    let gap = u16::from(separator_rows > 0 && measured.saturating_add(1) <= max_prose);
    let prose_height = measured.saturating_add(gap).min(max_prose);
    let [prose_rect, sep_rect, hints_rect] = Layout::vertical([
        Constraint::Length(prose_height),
        Constraint::Length(separator_rows),
        Constraint::Length(hints_height),
    ])
    .areas(empty_area);

    prose.render(prose_rect, buf);
    if separator_rows > 0 && rule_width > 0 {
        Paragraph::new(Line::from(Span::styled(
            hairline_rule(presentation).repeat(rule_width),
            theme.style(Token::Border),
        )))
        .render(sep_rect, buf);
    }
    Paragraph::new(hint_lines).render(hints_rect, buf);
}

/// What to do where nothing says which server is meant.
const NAME_A_SERVER: &str =
    "Add a profile in config.toml or pass a connection target when starting.";

/// The icon for a tree row. Icons are supplementary: the label already carries
/// the kind for groups, and the detail carries it for objects.
const fn row_icon(kind: &crate::app::tree::RowKind) -> Icon {
    use crate::app::tree::RowKind;
    match kind {
        RowKind::Schema { .. } => Icon::Schema,
        RowKind::Group(object) | RowKind::Object { kind: object, .. } => group_icon(*object),
        RowKind::Column {
            primary_key: true, ..
        } => Icon::KeyColumn,
        RowKind::Column { .. } => Icon::Column,
        RowKind::Message => Icon::Info,
    }
}

const fn group_icon(kind: crate::postgres::ObjectKind) -> Icon {
    use crate::postgres::ObjectKind;
    match kind {
        ObjectKind::Table | ObjectKind::PartitionedTable | ObjectKind::ForeignTable => Icon::Table,
        ObjectKind::View => Icon::View,
        ObjectKind::MaterializedView => Icon::MaterializedView,
        ObjectKind::Sequence => Icon::Sequence,
        ObjectKind::Function => Icon::Function,
        ObjectKind::Index => Icon::Index,
        ObjectKind::Extension => Icon::Extension,
        ObjectKind::Column => Icon::Column,
    }
}

const fn object_semantic_token(kind: crate::postgres::ObjectKind) -> Token {
    use crate::postgres::ObjectKind;
    match kind {
        ObjectKind::Table | ObjectKind::PartitionedTable | ObjectKind::ForeignTable => Token::Info,
        ObjectKind::View | ObjectKind::MaterializedView => Token::SyntaxKeyword,
        ObjectKind::Sequence => Token::SyntaxLiteral,
        ObjectKind::Function => Token::SyntaxNumber,
        ObjectKind::Index => Token::Info,
        ObjectKind::Extension => Token::Success,
        ObjectKind::Column => Token::Muted,
    }
}

#[cfg(test)]
mod tests;
