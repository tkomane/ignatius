//! The pieces PostgreSQL reads SQL as.
//!
//! Every rewrite of typed SQL goes through here. A rewrite that scans for itself
//! sooner or later splits, joins or reformats something the server reads as one
//! piece, and then the statement that runs is not the one that was typed.
//!
//! This follows the server's `scan.l` with `standard_conforming_strings` on.
//! Boundaries between statements stay in [`statements`].

use crate::query::identifiers::{is_identifier_start, unquoted_identifier_end};
use crate::query::statements::{self, DollarQuote};

/// What one piece of SQL is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A run of the bytes the server treats as white space.
    Space,
    /// A `--` comment, without the line break that ends it.
    LineComment,
    BlockComment,
    /// A string literal with its prefix, and every segment continued onto
    /// later lines. The line breaks between segments belong to it: without
    /// them they are no longer one string.
    String,
    /// `"name"` or `U&"name"`.
    QuotedIdentifier,
    DollarQuoted,
    /// `$1`, or the client's own `:name`.
    Parameter,
    /// A number, with any letters run onto it, so that a rewrite never turns
    /// text the server rejects into a number and an alias.
    Number,
    Word,
    Operator,
    /// One other character, or `::`, `:=` or `..`.
    Symbol,
}

/// One piece: `sql[start..end]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Lexeme {
    pub(crate) kind: Kind,
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// `false` for a string, name or comment that never ends.
    pub(crate) closed: bool,
}

/// The server's white space. Any other space character, such as a no-break
/// space, is part of a name to it.
pub(crate) const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c')
}

/// `text` without the server's white space at either end.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_ascii() && is_space(c as u8))
}

/// The pieces of `sql`, in order and without gaps.
pub(crate) fn lexemes(sql: &str) -> impl Iterator<Item = Lexeme> {
    let bytes = sql.as_bytes();
    let mut at = 0;
    let mut signs_end = 0;
    std::iter::from_fn(move || {
        (at < sql.len()).then(|| {
            let found = if at < signs_end {
                Lexeme {
                    kind: Kind::Operator,
                    start: at,
                    end: at + 1,
                    closed: true,
                }
            } else {
                lexeme(sql, at)
            };
            at = found.end;
            // The signs an operator gave back are one piece each. Reading on
            // from every one of them would take quadratic time.
            if found.kind == Kind::Operator && at > signs_end {
                signs_end = at;
                while matches!(bytes.get(signs_end), Some(b'+' | b'-'))
                    && bytes.get(signs_end..signs_end + 2) != Some(b"--")
                {
                    signs_end += 1;
                }
            }
            found
        })
    })
}

/// The piece that starts at `start`, which is below `sql.len()` and on a
/// character boundary.
pub(crate) fn lexeme(sql: &str, start: usize) -> Lexeme {
    let bytes = sql.as_bytes();
    let next = |offset: usize| bytes.get(start + offset).copied();
    let piece = |kind, end| Lexeme {
        kind,
        start,
        end,
        closed: true,
    };
    let open = |kind| Lexeme {
        kind,
        start,
        end: sql.len(),
        closed: false,
    };
    let string = |quote| {
        string_end(sql, quote).map_or_else(|| open(Kind::String), |end| piece(Kind::String, end))
    };
    let name = |quote| {
        statements::closed_double_quoted(sql, quote).map_or_else(
            || open(Kind::QuotedIdentifier),
            |end| piece(Kind::QuotedIdentifier, end),
        )
    };
    match bytes[start] {
        byte if is_space(byte) => piece(Kind::Space, run(bytes, start, is_space)),
        b'-' if next(1) == Some(b'-') => piece(
            Kind::LineComment,
            run(bytes, start, |b| !matches!(b, b'\n' | b'\r')),
        ),
        b'/' if next(1) == Some(b'*') => statements::closed_block_comment(sql, start).map_or_else(
            || open(Kind::BlockComment),
            |end| piece(Kind::BlockComment, end),
        ),
        b'\'' => string(start),
        b'"' => name(start),
        b'e' | b'E' | b'b' | b'B' | b'x' | b'X' | b'n' | b'N' if next(1) == Some(b'\'') => {
            string(start + 1)
        }
        b'u' | b'U' if next(1) == Some(b'&') && next(2) == Some(b'\'') => string(start + 2),
        b'u' | b'U' if next(1) == Some(b'&') && next(2) == Some(b'"') => name(start + 2),
        b'$' => match statements::dollar_quote(sql, start) {
            DollarQuote::Closed(end) => piece(Kind::DollarQuoted, end),
            DollarQuote::Unterminated => open(Kind::DollarQuoted),
            DollarQuote::NotQuote if next(1).is_some_and(|b| b.is_ascii_digit()) => piece(
                Kind::Parameter,
                run(bytes, start + 1, |b| b.is_ascii_digit()),
            ),
            DollarQuote::NotQuote => piece(Kind::Symbol, start + 1),
        },
        b'0'..=b'9' => piece(Kind::Number, number_end(bytes, start)),
        b'.' if next(1).is_some_and(|b| b.is_ascii_digit()) => {
            piece(Kind::Number, number_end(bytes, start))
        }
        b'.' if next(1) == Some(b'.') => piece(Kind::Symbol, start + 2),
        b':' if matches!(next(1), Some(b':' | b'=')) => piece(Kind::Symbol, start + 2),
        // As `parameters::discover` reads it: apart from its colon, a name is
        // no parameter any more.
        b':' if named_parameter_end(bytes, start).is_some() => piece(
            Kind::Parameter,
            named_parameter_end(bytes, start).unwrap_or(start + 1),
        ),
        byte if is_identifier_start(byte) => {
            piece(Kind::Word, unquoted_identifier_end(bytes, start))
        }
        byte if is_operator_byte(byte) => piece(Kind::Operator, operator_end(bytes, start)),
        _ => piece(Kind::Symbol, start + 1),
    }
}

/// The end of the `:name` whose colon is at `start`. `None` when the letters
/// after the colon are only the start of what the server reads as one piece,
/// as in the slice `a[1:né]` or `a[1:E'2'::int]`: that colon stands alone.
fn named_parameter_end(bytes: &[u8], start: usize) -> Option<usize> {
    let first = *bytes.get(start + 1)?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let end = run(bytes, start, |b| b.is_ascii_alphanumeric() || b == b'_');
    if end < unquoted_identifier_end(bytes, start + 1) {
        return None;
    }
    let prefix = matches!(
        (&bytes[start + 1..end], &bytes[end..]),
        (
            [b'e' | b'E' | b'b' | b'B' | b'x' | b'X' | b'n' | b'N'],
            [b'\'', ..]
        ) | ([b'u' | b'U'], [b'&', b'\'' | b'"', ..])
    );
    (!prefix).then_some(end)
}

/// The end of the run of bytes from `start + 1` that `keep` accepts.
fn run(bytes: &[u8], start: usize, keep: impl Fn(u8) -> bool) -> usize {
    bytes[start + 1..]
        .iter()
        .position(|&byte| !keep(byte))
        .map_or(bytes.len(), |length| start + 1 + length)
}

/// The end of the string whose first quote is at `quote`, joined segments
/// included.
fn string_end(sql: &str, quote: usize) -> Option<usize> {
    let mut end = statements::closed_single_quoted(sql, quote)?;
    // An escape string has its segments joined already.
    while let Some(next) = statements::continuation_quote(sql, end) {
        end = statements::closed_single_quoted(sql, next)?;
    }
    Some(end)
}

/// Digits, one point, an exponent, and whatever letters follow: `0x1F`,
/// `1_000`, `.5e-3`. After a letter a dollar sign belongs to them, as in a
/// name: PostgreSQL 14 reads `1a$b` as a number and its alias.
fn number_end(bytes: &[u8], start: usize) -> usize {
    let mut point = bytes[start] == b'.';
    let radix = bytes[start] == b'0'
        && bytes
            .get(start + 1)
            .is_some_and(|b| matches!(b, b'x' | b'X' | b'o' | b'O' | b'b' | b'B'));
    let mut end = start + 1;
    let mut letters = false;
    while let Some(&byte) = bytes.get(end) {
        letters |= is_identifier_start(byte);
        match byte {
            b'$' if letters => {}
            b'.' if !point && bytes.get(end + 1) != Some(&b'.') => point = true,
            b'+' | b'-'
                if !radix
                    && matches!(bytes[end - 1], b'e' | b'E')
                    && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) =>
            {
                letters = false;
            }
            byte if byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80 => {}
            _ => break,
        }
        end += 1;
    }
    end
}

const fn is_operator_byte(byte: u8) -> bool {
    matches!(
        byte,
        b'~' | b'!'
            | b'@'
            | b'#'
            | b'^'
            | b'&'
            | b'|'
            | b'`'
            | b'?'
            | b'+'
            | b'-'
            | b'*'
            | b'/'
            | b'%'
            | b'<'
            | b'>'
            | b'='
    )
}

/// The server's rule: an operator stops before a comment, and one of several
/// characters ends in `+` or `-` only when it holds a character that standard
/// SQL does not use, so that `2*-3` reads as `2 * -3`.
fn operator_end(bytes: &[u8], start: usize) -> usize {
    let mut end = start + 1;
    while bytes.get(end).is_some_and(|&b| is_operator_byte(b))
        && !matches!(bytes.get(end..end + 2), Some(b"--" | b"/*"))
    {
        end += 1;
    }
    let unusual = bytes[start..end].iter().any(|b| {
        matches!(
            b,
            b'~' | b'!' | b'@' | b'#' | b'^' | b'&' | b'|' | b'`' | b'?' | b'%'
        )
    });
    while !unusual && end > start + 1 && matches!(bytes[end - 1], b'+' | b'-') {
        end -= 1;
    }
    end
}

#[cfg(test)]
mod tests;
