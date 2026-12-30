use super::painted_width;
use crate::app::Action;
use crate::app::model::{ConnectionState, Model, QueryPhase};
use crate::app::palette::Purpose;
use crate::diagnostics::DiagnosticKind;
use crate::query::result::ExecutionStatus;
use crate::query::value::{display_width, sanitize_for_display, truncate_to_width};
use crate::ui::glyphs::Icon;
use crate::ui::keymap::Keymap;
use crate::ui::layout::Presentation;
use crate::ui::theme::Token;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

trait FooterHintCap {
    fn footer_hint_cap(&self) -> usize;
}

impl FooterHintCap for Presentation {
    fn footer_hint_cap(&self) -> usize {
        self.spacing().footer_hint_cap
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PaletteFooterKeys {
    pub(crate) close: bool,
    pub(crate) choose: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FooterRender {
    pub(crate) layout_notice_fits: bool,
    pub(crate) cancel_in_body: bool,
    pub(crate) palette_keys: PaletteFooterKeys,
}

impl FooterRender {
    const NO_HINTS: Self = Self {
        layout_notice_fits: true,
        cancel_in_body: false,
        palette_keys: PaletteFooterKeys {
            close: false,
            choose: false,
        },
    };
}

struct FooterHint {
    action: Action,
    key: String,
    label: &'static str,
    rank: usize,
}

/// Reports feedback that needs a pane border and the keys drawn for palettes.
pub(crate) fn render_footer(
    model: &Model,
    keymap: &Keymap,
    presentation: &Presentation,
    area: Rect,
    buf: &mut Buffer,
) -> FooterRender {
    let theme = &presentation.theme;
    let idle_lost =
        model.phase == QueryPhase::Idle && matches!(model.connection, ConnectionState::Lost { .. });
    let idle_password = model.phase == QueryPhase::Idle && model.waits_for_password();
    let idle_failed = !idle_password
        && model.phase == QueryPhase::Idle
        && matches!(model.connection, ConnectionState::Failed(_));
    let idle_connecting = model.phase == QueryPhase::Idle
        && matches!(model.connection, ConnectionState::Connecting { .. });
    let idle_disconnected = model.phase == QueryPhase::Idle
        && matches!(model.connection, ConnectionState::Disconnected);
    let server_cancelled = model.phase == QueryPhase::Idle
        && model.connection.is_usable()
        && model
            .last_execution
            .as_ref()
            .filter(|execution| execution.status == ExecutionStatus::Cancelled)
            .and_then(|execution| execution.error.as_ref())
            .is_some_and(|error| {
                // The same diagnostic kind can also describe a local deadline.
                model.error.as_ref() == Some(error)
                    && error.kind == DiagnosticKind::Cancelled
                    && error
                        .technical
                        .iter()
                        .any(|field| field.label == "SQLSTATE" && field.value == "57014")
            });
    let (status_icon, status_token) = match model.phase {
        QueryPhase::Idle if idle_lost || idle_failed => (Icon::Warning, Token::Danger),
        QueryPhase::Idle if idle_connecting || idle_password => (Icon::Info, Token::Info),
        QueryPhase::Idle if idle_disconnected => (Icon::Idle, Token::Muted),
        QueryPhase::Idle if server_cancelled => (Icon::Warning, Token::Warning),
        // Idle is neither news nor success: right after an error a check mark
        // beside `Ready` would read as though something had gone well.
        QueryPhase::Idle => (Icon::Idle, Token::Muted),
        QueryPhase::Running { .. } => (Icon::Info, Token::Info),
        QueryPhase::CancellationRequested { .. } => (Icon::Warning, Token::Warning),
    };

    // While a statement runs or a connection is opening, the status carries the
    // live frame, so the footer is never a static word that could be mistaken
    // for a hung client.
    let leader = if (model.phase.is_busy() || idle_connecting) && !presentation.reduced_motion {
        format!("{} ", presentation.glyphs.spinner(model.frame))
    } else {
        presentation.icon(status_icon)
    };
    let divider = if usize::from(area.width) <= 44 {
        if presentation.glyphs.is_ascii() {
            "|"
        } else {
            "\u{2502}"
        }
    } else {
        presentation.glyphs.separator()
    };
    let divider_width = display_width(divider);
    let has_session_tx = model.phase.is_busy() || model.connection.info().is_some();
    let transaction = model.transaction.label();
    let (status_label, shorter_status) = if idle_lost {
        ("Connection lost", Some("Offline"))
    } else if idle_failed {
        ("Connection failed", Some("Failed"))
    } else if idle_password {
        (crate::app::model::WAITS_FOR_PASSWORD, Some("Password"))
    } else if idle_connecting {
        ("Connecting", None)
    } else if idle_disconnected {
        ("Disconnected", None)
    } else if server_cancelled {
        (ExecutionStatus::Cancelled.label(), Some("Cancelled"))
    } else {
        (model.phase.label(), None)
    };
    let mut status = format!(" {leader}{status_label}");
    let status_overflows = if has_session_tx {
        display_width(&status) + display_width(transaction) + divider_width + 1
            > usize::from(area.width)
    } else {
        display_width(&status) + 1 > usize::from(area.width)
    };
    let notice_waiting = model.buffer_notice.is_some()
        || model.insert_template_notice.is_some()
        || model.format_notice.is_some()
        || model.paste_notice.is_some()
        || model.find_notice.is_some()
        || model.layout_notice.is_some()
        || model.cell_update_notice.is_some();
    if let Some(shorter_status) = shorter_status
        && (status_overflows || (notice_waiting && usize::from(area.width) <= 50))
    {
        status = format!(" {leader}{shorter_status}");
    }
    if let Some(elapsed) = model.running_for.filter(|_| model.phase.is_busy()) {
        status.push_str(&format!(" {}", super::live_seconds(elapsed)));
    }
    let mut spans = vec![Span::styled(status, theme.on_stripe(status_token))];

    // The transaction state is the one thing a user can be wrong about at real
    // cost, so it sits next to the status rather than behind a panel whenever a
    // session exists. While connecting, disconnected, or failed there is no
    // active session transaction to claim.
    if has_session_tx {
        let transaction_token = match model.transaction {
            crate::query::result::TransactionState::Failed => Token::TransactionFailed,
            crate::query::result::TransactionState::Open => Token::TransactionActive,
            _ => Token::Muted,
        };
        spans.push(Span::styled(divider, theme.on_stripe(Token::Border)));
        spans.push(Span::styled(
            transaction.to_owned(),
            theme.on_stripe(transaction_token),
        ));
    }

    let insert_notice = if super::objects::compact_insert_template_notice(model).is_some() {
        None
    } else {
        model.insert_template_notice.as_deref()
    };
    let buffer_notice = insert_notice.or(model.buffer_notice.as_deref());
    let showing_transient_notice = model.retained_data_loss.limited_sets > 0
        || model.notice_state.pending.needs_report()
        || model.format_notice.is_some()
        || model.paste_notice.is_some()
        || buffer_notice.is_some()
        || (model.find_notice.is_some() && model.find_replace.is_none())
        || model.layout_notice.is_some();
    // While an overlay owns input the rail offers that overlay's keys, in its
    // words; workbench keys there would be swallowed and do nothing.
    let overlay_hints = crate::app::discovery::overlay_hint_actions(model);
    let reserve_palette = !model.mouse_enabled
        && !model.phase.is_busy()
        && overlay_hints.is_none()
        && !model.tree.filtering
        && !model.result_filtering
        && !showing_transient_notice
        && model.cell_update_notice.is_none()
        && area.width >= crate::ui::USABLE_COLUMNS;
    let reserve_cancel =
        overlay_hints.is_none() && matches!(model.phase, QueryPhase::Running { .. });
    let mut rendered = FooterRender {
        cancel_in_body: reserve_cancel,
        ..FooterRender::NO_HINTS
    };
    let priority_action = if reserve_cancel {
        Some(Action::Cancel)
    } else {
        reserve_palette.then_some(Action::OpenPalette)
    };
    let status_width: usize = spans.iter().map(|span| painted_width(&span.content)).sum();
    let reserved_hint = priority_action.as_ref().and_then(|action| {
        let (key, label) = keymap.fitting_shortcut_hint(action, |key, label| {
            status_width + 1 + hint_width(key, label) <= usize::from(area.width)
        })?;
        Some(FooterHint {
            action: action.clone(),
            key,
            label,
            rank: 0,
        })
    });
    let hint_separator = if presentation.glyphs.is_ascii() {
        " | "
    } else {
        " \u{00b7} "
    };
    let hint_separator_width = display_width(hint_separator);
    let preparing_psql = !model.connection_details
        && model
            .palette
            .as_ref()
            .is_some_and(|palette| palette.purpose == Purpose::PreparePsql);
    let resolve_overlay_key = |action: &Action, label: &str, used: usize| {
        if preparing_psql && matches!((action, label), (Action::Dismiss, "Close")) {
            keymap
                .fitting_shortcut_hint(action, |key, _| {
                    used + 1 + hint_width(key, label) <= usize::from(area.width)
                })
                .map(|(key, _)| key)
        } else {
            overlay_key(keymap, action)
        }
    };
    // The way out of an overlay outranks the search path: on a rail too short
    // for both, the path gives way so the key that closes (or cancels) shows.
    let way_out_width = overlay_hints.as_ref().and_then(|hints| {
        let holds_session = model.overlay_holds_session();
        let widths: Vec<usize> = hints
            .iter()
            .filter(|(action, _)| {
                matches!(action, Action::Dismiss | Action::Quit)
                    || (holds_session && *action == Action::Cancel)
            })
            .filter_map(|(action, label)| {
                resolve_overlay_key(action, label, status_width).map(|key| hint_width(&key, label))
            })
            .collect();
        (!widths.is_empty()).then(|| {
            widths.iter().sum::<usize>() + hint_separator_width * widths.len().saturating_sub(1)
        })
    });
    let priority_hint_width = way_out_width.or_else(|| {
        reserved_hint
            .as_ref()
            .map(|hint| hint_width(&hint.key, hint.label))
    });
    if let Some(info) = model
        .connection
        .info()
        .filter(|_| !showing_transient_notice)
    {
        let prefix = presentation.icon(Icon::SearchPath);
        let safe_path = sanitize_for_display(&info.search_path);
        let raw_path = format!("{prefix}{safe_path}");
        let path_cap = usize::from(area.width / 3)
            .max(16)
            .saturating_sub(divider_width);
        let path = if way_out_width.is_none() && display_width(&raw_path) > path_cap {
            truncate_to_width(&raw_path, path_cap, !presentation.glyphs.is_ascii())
        } else {
            raw_path
        };
        let path_width = painted_width(&path);
        let crowds_priority_hint = priority_hint_width.is_some_and(|priority| {
            status_width + divider_width + path_width + 1 + priority > usize::from(area.width)
        });
        let clips_lost_path =
            idle_lost && status_width + divider_width + path_width > usize::from(area.width);
        if !crowds_priority_hint && !clips_lost_path {
            spans.push(Span::styled(divider, theme.on_stripe(Token::Border)));
            spans.push(Span::styled(path, theme.on_stripe(Token::Muted)));
        }
    }

    // The footer is a rail, not a second help page. Its candidates are derived
    // from focus and state, while the keymap supplies the exact active key.
    // Stop before the next complete pair would be clipped so every shown hint
    // retains both its key and its meaning in a narrow terminal.
    let mut used: usize = spans.iter().map(|span| painted_width(&span.content)).sum();

    if let Some(badge) =
        crate::ui::notices::badge(model, usize::from(area.width).saturating_sub(used + 1))
    {
        used += display_width(&badge) + 1;
        spans.push(Span::styled(
            format!(" {badge}"),
            theme.on_stripe(Token::Warning),
        ));
    }

    if model.retained_data_loss.limited_sets > 0 && !crate::ui::notices::covered(model) {
        let badge = format!("Limited sets: {}", model.retained_data_loss.limited_sets);
        if display_width(&badge) <= usize::from(area.width).saturating_sub(used + 1) {
            used += display_width(&badge) + 1;
            spans.push(Span::styled(
                format!(" {badge}"),
                theme.on_stripe(Token::Warning),
            ));
        }
    }

    if let Some(notice) = model.layout_notice {
        let remaining = usize::from(area.width).saturating_sub(used + 1);
        let wordings = notice.wordings();
        let wording = wordings
            .into_iter()
            .find(|wording| display_width(wording) <= remaining);
        if let Some(wording) = wording {
            spans.push(Span::styled(
                format!(" {wording}"),
                theme.on_stripe(Token::Info),
            ));
        }
        Paragraph::new(Line::from(spans))
            .style(theme.surface(Token::SurfaceAlt))
            .render(area, buf);
        rendered.layout_notice_fits = wording.is_some();
        return rendered;
    }

    // A paste that did not reach the editor travels the same rail as a format
    // result: it is rendered through the display-sanitising rule, wears the same
    // refusal or information colour, and falls back to its short form rather
    // than losing the message in a narrow terminal. It is checked first because
    // it is the newest feedback when both exist.
    if let Some(notice) = &model.paste_notice {
        let token = if matches!(notice, crate::app::model::PasteNotice::Refused) {
            Token::Warning
        } else {
            Token::Info
        };
        let remaining = usize::from(area.width).saturating_sub(used + 1);
        let full = sanitize_for_display(&notice.message());
        let compact = match notice {
            crate::app::model::PasteNotice::Refused => "Paste refused",
            crate::app::model::PasteNotice::Ignored => "Paste ignored",
        };
        let message = if display_width(&full) <= remaining {
            full
        } else {
            truncate_to_width(compact, remaining, !presentation.glyphs.is_ascii())
        };
        if !message.is_empty() {
            spans.push(Span::styled(format!(" {message}"), theme.on_stripe(token)));
        }
        Paragraph::new(Line::from(spans))
            .style(theme.surface(Token::SurfaceAlt))
            .render(area, buf);
        return rendered;
    }

    // A formatting result is transient feedback for the editor. Give it the
    // rail before contextual hints so a refusal or a successful edit cannot be
    // hidden behind the next action label.
    if let Some(notice) = &model.format_notice {
        let token = if matches!(notice, crate::app::model::FormatNotice::Refused { .. }) {
            Token::Warning
        } else {
            Token::Info
        };
        let remaining = usize::from(area.width).saturating_sub(used + 1);
        let full = notice.message();
        let compact = match notice {
            crate::app::model::FormatNotice::Applied { .. } => "Formatted SQL",
            crate::app::model::FormatNotice::AlreadyFormatted => "already formatted",
            crate::app::model::FormatNotice::Empty => "no SQL to format",
            crate::app::model::FormatNotice::Refused { .. } => "Format skipped",
        };
        let message = if display_width(&full) <= remaining {
            full
        } else {
            truncate_to_width(compact, remaining, !presentation.glyphs.is_ascii())
        };
        if !message.is_empty() {
            let mut style = theme.on_stripe(token);
            if matches!(notice, crate::app::model::FormatNotice::Applied { .. })
                && let Some(progress) = model.motion().notice_settle()
                && notice_inks_are_legible(theme)
                && let Some(ink) = theme.mix(Token::Success, Token::Info, progress)
            {
                style = style.fg(ink);
            }
            spans.push(Span::styled(format!(" {message}"), style));
        }
        Paragraph::new(Line::from(spans))
            .style(theme.surface(Token::SurfaceAlt))
            .render(area, buf);
        return rendered;
    }

    if let Some(notice) = buffer_notice {
        let remaining = usize::from(area.width).saturating_sub(used + 1);
        let full = sanitize_for_display(notice);
        let fallback = if full.starts_with("Buffer") && full.contains("pinned") {
            "Buffer pinned"
        } else {
            &full
        };
        let message = if display_width(&full) <= remaining {
            full
        } else {
            truncate_to_width(fallback, remaining, !presentation.glyphs.is_ascii())
        };
        if !message.is_empty() {
            spans.push(Span::styled(
                format!(" {message}"),
                theme.on_stripe(Token::Warning),
            ));
        }
        Paragraph::new(Line::from(spans))
            .style(theme.surface(Token::SurfaceAlt))
            .render(area, buf);
        return rendered;
    }

    if model.find_replace.is_none()
        && let Some(notice) = &model.find_notice
    {
        let remaining = usize::from(area.width).saturating_sub(used + 1);
        let full = sanitize_for_display(notice);
        let message = if display_width(&full) <= remaining {
            full
        } else {
            truncate_to_width(&full, remaining, !presentation.glyphs.is_ascii())
        };
        if !message.is_empty() {
            spans.push(Span::styled(
                format!(" {message}"),
                theme.on_stripe(Token::Info),
            ));
        }
        Paragraph::new(Line::from(spans))
            .style(theme.surface(Token::SurfaceAlt))
            .render(area, buf);
        return rendered;
    }

    if let Some(notice) = &model.cell_update_notice {
        let remaining = usize::from(area.width).saturating_sub(used + 1);
        let full = sanitize_for_display(notice);
        let message = if display_width(&full) <= remaining {
            full
        } else {
            truncate_to_width(
                "Cell update status",
                remaining,
                !presentation.glyphs.is_ascii(),
            )
        };
        if !message.is_empty() {
            spans.push(Span::styled(
                format!(" {message}"),
                theme.on_stripe(Token::Warning),
            ));
        }
    }

    let used: usize = spans.iter().map(|span| painted_width(&span.content)).sum();
    let separator = hint_separator;
    let separator_width = hint_separator_width;
    let keycap_style = theme.keycap(Token::Focus);
    let label_style = theme.on_stripe(Token::Text);
    // Each candidate resolves to its key and label, with a rank: the order in
    // which pairs are kept when the rail is short. The workbench reserves
    // Cancel or Palette before other hints. An overlay keeps its way out
    // first, then its accept key, then movement.
    let resolved: Vec<FooterHint> = overlay_hints.map_or_else(
        || {
            let ordinary_cap =
                presentation.footer_hint_cap() - usize::from(reserved_hint.is_some());
            let mut hints: Vec<_> = crate::app::discovery::hint_actions_for(model, presentation)
                .into_iter()
                .filter(|action| priority_action.as_ref() != Some(action))
                .take(ordinary_cap)
                .filter_map(|action| {
                    let (key, label) = keymap.contextual_hint(&action)?;
                    Some((action, key, label))
                })
                .enumerate()
                .map(|(rank, (action, key, label))| FooterHint {
                    action,
                    key,
                    label,
                    rank: rank + 1,
                })
                .collect();
            hints.extend(reserved_hint);
            hints
        },
        |hints| {
            hints
                .into_iter()
                .take(presentation.footer_hint_cap())
                .filter_map(|(action, label)| {
                    let rank = match action {
                        Action::Dismiss | Action::Quit => 0,
                        Action::Activate | Action::Cancel => 1,
                        _ => 2,
                    };
                    let key = resolve_overlay_key(&action, label, used)?;
                    Some(FooterHint {
                        action,
                        key,
                        label,
                        rank,
                    })
                })
                .collect()
        },
    );
    let mut by_rank: Vec<usize> = (0..resolved.len()).collect();
    by_rank.sort_by_key(|&index| (resolved[index].rank, index));
    let mut kept = Vec::new();
    let mut hints_width = 0usize;
    for index in by_rank {
        let hint = &resolved[index];
        let pair_width = hint_width(&hint.key, hint.label);
        let added_width = if kept.is_empty() {
            pair_width
        } else {
            separator_width + pair_width
        };
        if used
            .saturating_add(1)
            .saturating_add(hints_width)
            .saturating_add(added_width)
            > usize::from(area.width)
        {
            break;
        }
        hints_width += added_width;
        kept.push(index);
    }
    // Kept pairs are drawn in their natural order, whatever order kept them.
    kept.sort_unstable();
    let mut hint_spans: Vec<Span<'static>> = Vec::new();
    for (position, index) in kept.into_iter().enumerate() {
        let FooterHint {
            action, key, label, ..
        } = &resolved[index];
        if position > 0 {
            hint_spans.push(Span::styled(separator, theme.on_stripe(Token::Border)));
        }
        hint_spans.push(Span::styled(format!(" {key} "), keycap_style));
        hint_spans.push(Span::styled(*label, label_style));
        rendered.palette_keys.close |= matches!((action, *label), (Action::Dismiss, "Close"));
        rendered.palette_keys.choose |= matches!((action, *label), (Action::Activate, "Choose"));
        rendered.cancel_in_body &= *action != Action::Cancel;
    }

    if !hint_spans.is_empty() {
        let total_width = usize::from(area.width);
        if used + hints_width + 2 <= total_width {
            let right_pad = usize::from(used + hints_width + 3 <= total_width);
            let gap = total_width - used - hints_width - right_pad;
            spans.push(Span::raw(" ".repeat(gap)));
            spans.extend(hint_spans);
            if right_pad == 1 {
                spans.push(Span::raw(" "));
            }
        } else {
            spans.push(Span::raw(" "));
            spans.extend(hint_spans);
        }
    }

    Paragraph::new(Line::from(spans))
        .style(theme.surface(Token::SurfaceAlt))
        .render(area, buf);
    rendered
}

fn hint_width(key: &str, label: &str) -> usize {
    painted_width(key) + 2 + painted_width(label)
}

/// The key the keymap binds to an overlay action. Vertical movement names
/// only the up and down keys, because a list moves in one dimension.
fn overlay_key(keymap: &Keymap, action: &Action) -> Option<String> {
    use crate::app::message::Direction;
    if let Action::Move(Direction::Up | Direction::Down) = action {
        let key = |direction| {
            keymap
                .bindings()
                .iter()
                .find(|binding| binding.action == Action::Move(direction))
                .map(crate::ui::keymap::Binding::key_label)
        };
        return match (key(Direction::Up), key(Direction::Down)) {
            (Some(up), Some(down)) => Some(format!("{up}/{down}")),
            (one, other) => one.or(other),
        };
    }
    keymap.contextual_hint(action).map(|(key, _)| key)
}

fn notice_inks_are_legible(theme: &crate::ui::theme::Theme) -> bool {
    let stripe = theme.rgb(Token::SurfaceAlt);
    [Token::Success, Token::Info]
        .into_iter()
        .all(|token| theme.rgb(token).contrast(stripe) >= 4.5)
}

#[cfg(test)]
mod tests;
