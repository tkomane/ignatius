//! SQL identifier quoting and PostgreSQL byte rules for bare names.

/// Uses PostgreSQL's byte ranges, including the non-ASCII bytes of UTF-8.
pub(crate) const fn is_identifier_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte >= 0x80
}

/// Byte range shared by a bare name and a dollar tag after the first byte.
pub(crate) const fn is_identifier_part_without_dollar(byte: u8) -> bool {
    is_identifier_start(byte) || byte.is_ascii_digit()
}

/// Scans a bare name from an identifier start, including dollar signs in the
/// name so they cannot start a separate dollar-quoted literal.
pub(crate) fn unquoted_identifier_end(bytes: &[u8], start: usize) -> usize {
    let mut end = start + 1;
    while end < bytes.len() && (is_identifier_part_without_dollar(bytes[end]) || bytes[end] == b'$')
    {
        end += 1;
    }
    end
}

/// `value` as a string literal that PostgreSQL reads the same way whether
/// `standard_conforming_strings` is on or off. With it off, a backslash in a
/// plain `'...'` literal escapes the next character, so a value could close its
/// own literal and run the rest of itself as SQL. A value holding a backslash
/// is therefore written as an `E'...'` string.
///
/// Every client-built literal goes through here. NUL has no literal form, and
/// callers that can meet one refuse it first.
#[must_use]
pub fn quote_literal(value: &str) -> String {
    let doubled = value.replace('\'', "''");
    if value.contains('\\') {
        format!("E'{}'", doubled.replace('\\', "\\\\"))
    } else {
        format!("'{doubled}'")
    }
}

/// Quotes an identifier for safe inclusion in SQL.
///
/// PostgreSQL doubles an embedded quote inside a quoted identifier. Quoting
/// unconditionally is deliberate: it is correct for reserved words, mixed
/// case, and names containing anything at all, and it never needs a judgement
/// call about which names are "safe".
#[must_use]
pub fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Why a typed object name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectNameError {
    /// The name, or the schema before the dot, is empty.
    Empty,
    /// A part opens with `"` and never closes it.
    Unterminated,
    /// Something other than one dot and one name follows a closing quote.
    TrailingText,
}

impl ObjectNameError {
    /// The reason in words, for a message or a prompt.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Empty => "the name or its schema is empty",
            Self::Unterminated => "a quoted name is not closed",
            Self::TrailingText => "only name or schema.name is accepted after a closing quote",
        }
    }
}

impl std::fmt::Display for ObjectNameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// Reads `name` or `schema.name` as an operator types it, returning the bare
/// parts for [`quote_identifier`] or a catalog lookup.
///
/// A part that opens with `"` is a quoted identifier: dots inside it belong to
/// the name and `""` is one quote. Any other part is taken as typed, without case
/// folding, and an unquoted name runs to the end, so `s.odd.name` is `odd.name`
/// in schema `s`. Spaces around the separating dot are ignored.
///
/// # Errors
///
/// Returns [`ObjectNameError`] when a quoted part is malformed or a part is
/// empty. The name is refused rather than guessed at, because a guess could
/// reach a different object.
pub fn parse_object_name(raw: &str) -> Result<(Option<String>, String), ObjectNameError> {
    let raw = raw.trim();
    let (first, rest) = if raw.starts_with('"') {
        let (first, rest) = take_quoted_part(raw)?;
        match rest.trim_start().strip_prefix('.') {
            Some(rest) => (first, Some(rest.trim_start())),
            None if rest.is_empty() => (first, None),
            None => return Err(ObjectNameError::TrailingText),
        }
    } else {
        match raw.split_once('.') {
            Some((first, rest)) => (first.trim_end().to_owned(), Some(rest.trim_start())),
            None => (raw.to_owned(), None),
        }
    };
    let (schema, name) = match rest {
        None => (None, first),
        Some(rest) if rest.starts_with('"') => {
            let (name, trailing) = take_quoted_part(rest)?;
            if !trailing.is_empty() {
                return Err(ObjectNameError::TrailingText);
            }
            (Some(first), name)
        }
        Some(rest) => (Some(first), rest.to_owned()),
    };
    if name.is_empty() || schema.as_deref() == Some("") {
        return Err(ObjectNameError::Empty);
    }
    Ok((schema, name))
}

/// Takes the quoted identifier `text` opens with, and what follows it.
fn take_quoted_part(text: &str) -> Result<(String, &str), ObjectNameError> {
    let body = &text[1..];
    let mut name = String::new();
    let mut characters = body.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        if character != '"' {
            name.push(character);
        } else if characters.next_if(|&(_, next)| next == '"').is_some() {
            name.push('"');
        } else {
            return Ok((name, &body[index + 1..]));
        }
    }
    Err(ObjectNameError::Unterminated)
}

#[cfg(test)]
mod tests;
