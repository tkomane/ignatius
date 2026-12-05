//! A single-line, redacted viewport shared by the field and its pointer targets.

use super::{NamePrompt, Presentation, input_cursor};
use crate::diagnostics::redaction::{REDACTED, RedactedPart, redacted_parts};
use crate::query::value::sanitize_for_display;
use ratatui::buffer::{Buffer, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::Style;
use std::{borrow::Cow, collections::VecDeque, ops::Range};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

struct Unit<'a> {
    text: Cow<'a, str>,
    source: Range<usize>,
    width: usize,
}

impl<'a> Unit<'a> {
    fn literal(text: &'a str, source: Range<usize>) -> Self {
        Self {
            text: text.into(),
            source,
            width: text.len(),
        }
    }

    fn grapheme(text: &'a str, source: Range<usize>, capacity: usize) -> Self {
        // Ratatui uses u16 width counters. Keep an unrepresentable cluster
        // selectable without splitting its bytes or wrapping its width.
        if text.len() > usize::from(u16::MAX) {
            return Self::literal("?", source);
        }
        if text.len() == 1 && text.is_ascii() && !text.as_bytes()[0].is_ascii_control() {
            return Self::literal(text, source);
        }
        let safe = sanitize_for_display(text);
        let mut width = usize::from(safe.cell_width());
        let text = if width == 0 {
            let escaped = safe
                .chars()
                .flat_map(char::escape_unicode)
                .take(capacity + 1)
                .collect::<String>();
            width = escaped.len();
            Cow::Owned(escaped)
        } else if safe == text {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(safe)
        };
        if width > capacity {
            Self::literal("?", source)
        } else {
            Self {
                text,
                source,
                width,
            }
        }
    }
}

/// A secret may begin with a combining mark attached to the credential
/// delimiter, or end before a combining mark on its closing quote. Expand
/// only the displayed mask to complete graphemes. A click then lands on an
/// editing boundary without exposing any part of the hidden grapheme.
fn whole_grapheme_parts(value: &str) -> Vec<RedactedPart<'_>> {
    let edge = |at, next| {
        let mut cursor = GraphemeCursor::new(at, value.len(), true);
        if cursor.is_boundary(value, 0) == Ok(true) {
            at
        } else if next {
            cursor
                .next_boundary(value, 0)
                .ok()
                .flatten()
                .unwrap_or(value.len())
        } else {
            cursor.prev_boundary(value, 0).ok().flatten().unwrap_or(0)
        }
    };
    redacted_parts(value)
        .filter_map(|part| match part {
            RedactedPart::Mask(mask) => Some(RedactedPart::Mask(
                edge(mask.start, false)..edge(mask.end, true),
            )),
            RedactedPart::Visible { start, text } => {
                let first = edge(start, true);
                let end = edge(start + text.len(), false);
                (first < end).then(|| RedactedPart::Visible {
                    start: first,
                    text: &text[first - start..end - start],
                })
            }
        })
        .collect()
}

/// Divide a visible slice at the editing boundary before iterating, so a far
/// caret in a large paste only needs to segment its immediate neighbours.
fn units<'a>(
    part: &RedactedPart<'a>,
    range: Range<usize>,
    capacity: usize,
) -> impl DoubleEndedIterator<Item = Unit<'a>> {
    let (start, text, mask) = match part {
        RedactedPart::Visible { start, text } => {
            let from = range.start.saturating_sub(*start).min(text.len());
            let to = range.end.saturating_sub(*start).min(text.len());
            (*start + from, &text[from..to], None)
        }
        RedactedPart::Mask(span) => {
            let mask = (span.start >= range.start && span.end <= range.end)
                .then(|| Unit::literal(REDACTED, span.clone()));
            (0, "", mask)
        }
    };
    mask.into_iter().chain(
        text.grapheme_indices(true)
            .map(move |(i, g)| Unit::grapheme(g, start + i..start + i + g.len(), capacity)),
    )
}

pub(super) struct FieldView<'a> {
    units: VecDeque<Unit<'a>>,
    caret: usize,
}

impl<'a> FieldView<'a> {
    pub(super) fn new(prompt: &'a NamePrompt, presentation: &Presentation, width: u16) -> Self {
        let value = &prompt.typed;
        let pending = prompt.save_request().is_some();
        let raw = if pending {
            value.len()
        } else {
            prompt.field_caret()
        };
        let parts = whole_grapheme_parts(value);
        let caret = parts
            .iter()
            .find_map(|part| match part {
                RedactedPart::Mask(mask) if mask.contains(&raw) => Some(mask.start),
                _ => None,
            })
            .unwrap_or(raw);
        let mut view = Self {
            units: VecDeque::new(),
            caret,
        };
        let mut spare = usize::from(width);
        if !pending && spare > 0 {
            let marker = input_cursor(presentation);
            let width = usize::from(marker.cell_width());
            view.units.push_back(Unit {
                text: marker.into(),
                source: caret..caret,
                width,
            });
            spare = spare.saturating_sub(width);
        }
        let capacity = spare;
        let mut left = parts
            .iter()
            .rev()
            .flat_map(|part| units(part, 0..caret, capacity).rev())
            .peekable();
        let mut right = parts
            .iter()
            .flat_map(|part| units(part, caret..value.len(), capacity))
            .peekable();
        let (mut before, mut after) = (0, 0);
        while spare > 0 {
            let fits_left = left.peek().is_some_and(|unit| unit.width <= spare);
            let fits_right = right.peek().is_some_and(|unit| unit.width <= spare);
            if fits_left && (before <= after || !fits_right) {
                let unit = left.next().expect("peeked left unit");
                before += unit.width;
                spare -= unit.width;
                view.units.push_front(unit);
            } else if fits_right {
                let unit = right.next().expect("peeked right unit");
                after += unit.width;
                spare -= unit.width;
                view.units.push_back(unit);
            } else {
                break;
            }
        }
        view
    }

    pub(super) fn render(&self, area: Rect, style: Style, buf: &mut Buffer) {
        let mut x = area.x;
        for unit in &self.units {
            (x, _) = buf.set_stringn(x, area.y, unit.text.as_ref(), unit.width, style);
        }
    }

    pub(super) fn caret_at(&self, mut cell: usize) -> usize {
        for unit in &self.units {
            if cell < unit.width {
                return unit.source.start;
            }
            cell -= unit.width;
        }
        self.units.back().map_or(self.caret, |unit| unit.source.end)
    }
}
