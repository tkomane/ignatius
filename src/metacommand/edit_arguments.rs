//! Locate and validate the one optional argument on an existing editor directive.

use super::{MetaCommand, command_span, parse_one_arg, parse_standalone, split_command_head};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArgumentKind {
    Pattern,
    Toggle,
    WatchInterval,
}

impl ArgumentKind {
    fn from_parsed(parsed: &MetaCommand) -> Option<Self> {
        match parsed {
            MetaCommand::CatalogQuery { command, .. } if command != r"\conninfo" => {
                Some(Self::Pattern)
            }
            MetaCommand::ToggleExpanded(_) | MetaCommand::ToggleTiming(_) => Some(Self::Toggle),
            MetaCommand::StartWatch { .. } => Some(Self::WatchInterval),
            MetaCommand::CatalogQuery { .. } | MetaCommand::StopWatch | MetaCommand::Help => None,
        }
    }

    fn invalid(self) -> &'static str {
        match self {
            Self::Pattern => "Enter one valid pattern",
            Self::Toggle => "Enter on, off, or leave empty",
            Self::WatchInterval => "Enter 1-3600 seconds or clear",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct EditableArgument<'a> {
    /// Original command head, including the backslash and optional plus suffix.
    pub(crate) command: &'a str,
    pub(crate) kind: ArgumentKind,
    /// Absolute UTF-8 byte range of the raw argument, or the insertion point.
    pub(crate) range: Range<usize>,
    /// Original spelling, including quotes, dots and escapes.
    pub(crate) value: &'a str,
    prefix: &'a str,
    suffix: &'a str,
}

impl EditableArgument<'_> {
    /// Returns only the bytes to splice into the reviewed range.
    pub(crate) fn replacement(&self, value: &str) -> Result<String, &'static str> {
        if value == self.value {
            return Ok(value.to_owned());
        }
        if value
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        {
            return Err("Use one line without controls");
        }
        let value = value.trim_matches(' ');
        if value.is_empty() {
            return Ok(String::new());
        }
        // The field owns one token. Let the lexer distinguish an internal
        // semicolon in a pattern from a trailing statement terminator.
        let (_, rest) = parse_one_arg(value).map_err(|_| self.kind.invalid())?;
        if !rest.is_empty() {
            return Err(self.kind.invalid());
        }
        let replacement = if self.prefix == self.command {
            format!(" {value}")
        } else {
            value.to_owned()
        };
        // Execution trims the directive. Make sure that normalization of the
        // edited text still yields the intended token with the original suffix.
        let candidate = format!("{}{replacement}{}", self.prefix, self.suffix);
        if !editable_argument(&candidate)
            .is_some_and(|argument| argument.kind == self.kind && argument.value == value)
        {
            return Err(self.kind.invalid());
        }
        Ok(replacement)
    }
}

/// Finds an editable directive using the execution grammar and the original buffer offsets.
pub(crate) fn editable_argument(input: &str) -> Option<EditableArgument<'_>> {
    if !input.contains('\\') {
        return None;
    }
    let span = command_span(input)?;
    let directive = &input[span.clone()];
    let kind = ArgumentKind::from_parsed(&parse_standalone(directive).ok()?)?;
    let (_, rest) = split_command_head(directive).ok()?;
    let command = &directive[..directive.len() - rest.len()];
    let head_end = span.start + command.len();
    // When an argument is absent, reuse even trailing spaces/tabs outside the
    // trimmed directive. Leave an existing terminator and line ending in place.
    let after_separator = input[head_end..].trim_start_matches([' ', '\t']);
    let start = input.len() - after_separator.len();
    let rest = input.get(start..span.end).unwrap_or_default();
    let value = if rest.is_empty() || rest.starts_with(';') {
        ""
    } else {
        let (_, suffix) = parse_one_arg(rest).ok()?;
        &rest[..rest.len() - suffix.len()]
    };
    let end = start + value.len();
    Some(EditableArgument {
        command,
        kind,
        range: start..end,
        value,
        prefix: &input[span.start..start],
        suffix: &input[end..span.end.max(end)],
    })
}

#[cfg(test)]
mod tests;
