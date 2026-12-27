//! Central redaction.
//!
//! Every path that renders text which might have come from a connection string,
//! an environment variable, a log line or a process argument goes through here.
//! There is deliberately one implementation: a second one would eventually differ
//! from this one, and the difference would be a credential leak.
//!
//! What this can and cannot do is stated plainly in `docs/security/data-handling.md`.
//! It recognises the shapes PostgreSQL clients and cloud provider tools actually
//! use - URI userinfo, libpq keyword/value pairs, HTTP authorization header values
//! and bare `Bearer` tokens. It cannot recognise a password that appears as bare
//! prose, so callers must never put a bare secret into a message in the first place.

/// Replacement text substituted for every redacted secret.
pub const REDACTED: &str = "[redacted]";

/// Keyword names whose values are treated as secret in keyword/value strings.
const SECRET_KEYWORDS: &[&str] = &[
    "password",
    "pgpassword",
    "sslpassword",
    "sslkeylogfile",
    "passfile",
];

/// Redacts secrets in arbitrary text: connection URIs, keyword/value connection
/// strings, and `KEY=value` pairs that name a secret.
///
/// The result is safe to display, log, copy to the clipboard, or place in a
/// diagnostic bundle.
#[must_use]
pub fn redact_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for part in redacted_parts(input) {
        out.push_str(match part {
            RedactedPart::Visible { text, .. } => text,
            RedactedPart::Mask(_) => REDACTED,
        });
    }
    out
}

/// Redacts a connection string for display. Alias of [`redact_text`] with a name
/// that documents intent at the call site.
#[must_use]
pub fn redact_connection_string(input: &str) -> String {
    redact_text(input)
}

/// Redacts a list of process arguments, joining them for display.
///
/// Process arguments are visible to every other process on the machine, so this
/// makes a log line safe but does not make the original invocation safe. The
/// guidance for that is in `docs/security/data-handling.md`.
#[must_use]
pub fn redact_arguments<I, S>(args: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let joined = args
        .into_iter()
        .map(|a| a.as_ref().to_owned())
        .collect::<Vec<_>>()
        .join(" ");
    redact_text(&joined)
}

/// Finds the password portion of any `scheme://user:password@host` authority.
fn collect_uri_password_spans(input: &str, spans: &mut Vec<(usize, usize)>) {
    let bytes = input.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = input[search_from..].find("://") {
        let authority_start = search_from + rel + 3;
        let authority_end = bytes[authority_start..]
            .iter()
            .position(|b| matches!(b, b'/' | b'?' | b'#' | b' ' | b'\t' | b'\n'))
            .map_or(input.len(), |p| authority_start + p);

        let authority = &input[authority_start..authority_end];
        // Userinfo ends at the last '@' in the authority: a password may itself
        // contain a percent-encoded '@', and hosts never do.
        let mut last_at = authority.rfind('@');
        if is_postgres_scheme(&input[..search_from + rel]) {
            // A generated password can hold a raw '/', '?' or '#', which ends the
            // authority early. An '@' in the path, or anywhere behind an authority
            // that has none, then belongs to it. Where that reading is wrong, it
            // hides more than it had to.
            let rest = &input[authority_start..];
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '`'))
                .unwrap_or(rest.len());
            let query = rest[..end].find('?').filter(|_| last_at.is_some());
            last_at = last_at.max(rest[..query.unwrap_or(end)].rfind('@'));
        }
        if let Some(at) = last_at {
            let userinfo = &input[authority_start..authority_start + at];
            if let Some(colon) = userinfo.find(':') {
                let password_start = authority_start + colon + 1;
                let password_end = authority_start + at;
                spans.push((password_start, password_end));
            }
        }
        search_from = authority_end.max(authority_start);
        if search_from >= input.len() {
            break;
        }
    }
}

/// Whether the text before `://` ends in a PostgreSQL scheme, a driver's variant
/// such as `postgresql+asyncpg` included.
fn is_postgres_scheme(before: &str) -> bool {
    let start = before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
        .map_or(0, |at| {
            at + before[at..].chars().next().map_or(1, char::len_utf8)
        });
    before[start..].to_ascii_lowercase().starts_with("postgres")
}

/// Finds values of secret-bearing `key=value` pairs.
fn collect_keyword_value_spans(input: &str, spans: &mut Vec<(usize, usize)>) {
    let bytes = input.as_bytes();
    // Whether a double quote was opened earlier on this line, as around a JSON
    // string. A quote inside a password that is already hidden does not count.
    let (mut in_quotes, mut escaped, mut hidden_to) = (false, false, 0);
    let mut short_end = 0;
    for (idx, byte) in bytes.iter().enumerate() {
        if idx >= hidden_to {
            in_quotes = *byte != b'\n' && in_quotes ^ (*byte == b'"' && !escaped);
            escaped = *byte == b'\\' && !escaped;
        }
        if *byte != b'=' {
            continue;
        }
        let Some(key) = keyword_before(input, idx) else {
            continue;
        };
        if !SECRET_KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(key)) {
            continue;
        }
        let mut value_start = idx + 1;
        while value_start < bytes.len() && matches!(bytes[value_start], b' ' | b'\t') {
            value_start += 1;
        }
        let key_start = input[..idx].trim_end_matches([' ', '\t']).len() - key.len();
        let in_query = key_start > 0 && matches!(bytes[key_start - 1], b'?' | b'&');
        let single_quoted = bytes.get(value_start) == Some(&b'\'');
        let value_end = if idx < hidden_to {
            // A keyword inside a hidden value is most likely part of it. The short
            // reading is enough there, and keeps the work linear.
            if single_quoted {
                single_quoted_end(bytes, value_start)
            } else {
                if short_end < value_start {
                    short_end = query_value_end(bytes, value_start, true);
                }
                short_end
            }
        } else if in_query && !single_quoted {
            query_value_end(bytes, value_start, in_quotes)
        } else {
            secret_value_end(bytes, value_start, in_quotes)
        };
        hidden_to = hidden_to.max(value_end);
        spans.push((value_start, value_end));
    }
}

/// The end of a single-quoted libpq value: a backslash escapes the next character.
fn single_quoted_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'\'' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// The end of a value in a URI's query, where `&` starts the next one.
fn query_value_end(bytes: &[u8], start: usize, in_quotes: bool) -> usize {
    bytes[start..]
        .iter()
        .position(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'&') || (in_quotes && *b == b'"'))
        .map_or(bytes.len(), |p| start + p)
}

/// The end of a value as libpq, a shell or an environment file writes it.
///
/// A backslash takes the next character into the value, a space included. JSON
/// doubles that backslash. Quotes group only when the value begins with one, and
/// then a shell may join several quoted parts. Elsewhere `&`, `'` and `"` are
/// part of the password, but for the `"` that closes a string around the value.
fn secret_value_end(bytes: &[u8], start: usize, in_quotes: bool) -> usize {
    let groups = match bytes.get(start) {
        Some(b'\'') => true,
        Some(b'"') => !in_quotes,
        _ => false,
    };
    let mut open = None;
    let mut escaped_quote = false;
    let mut slashes = 0usize;
    let mut i = start;
    while let Some(&byte) = bytes.get(i) {
        let escaped = slashes % 2 == 1 || (in_quotes && slashes / 2 % 2 == 1);
        match (open, byte) {
            (Some(quote), _) if byte == quote && !escaped => {
                open = None;
                // Behind `'...'` the punctuation of a list or a call is text
                // again, unless an escaped quote leaves open where it ended.
                let ends = match bytes.get(i + 1) {
                    Some(b',' | b';' | b')' | b']' | b'}') => quote == b'\'' && !escaped_quote,
                    next => next.is_none(),
                };
                if ends {
                    return i + 1;
                }
            }
            (Some(b'\''), b'\'') => escaped_quote = true,
            (Some(_), _) => {}
            (None, b' ' | b'\t' | b'\n' | b'\r') if !escaped => return i,
            (None, b'"') if in_quotes && slashes.is_multiple_of(2) => return i,
            (None, b'\'' | b'"')
                if groups
                    && !escaped
                    && ((i == start && byte == b'\'')
                        || bytes[i + 1..]
                            .iter()
                            .take_while(|b| **b != b'\n')
                            .any(|b| *b == byte)) =>
            {
                open = Some(byte);
            }
            _ => {}
        }
        slashes = if byte == b'\\' { slashes + 1 } else { 0 };
        i += 1;
    }
    bytes.len()
}

/// Header names whose value carries or contains a credential.
const AUTHORIZATION_HEADERS: &[&str] = &["authorization", "proxy-authorization"];

/// Schemes whose own name is not secret, so only what follows is removed.
const AUTHORIZATION_SCHEMES: &[&str] = &["bearer", "basic", "digest", "negotiate", "ntlm"];

/// Shortest bare `Bearer` value treated as a credential, and the floor for an
/// unrecognised header value. Real tokens are long; the floor keeps ordinary
/// prose such as "the bearer of good news" untouched.
const MIN_BARE_BEARER_TOKEN: usize = 16;

/// Finds the credential in an inline HTTP-style authorization header, which a
/// provider tool may print when a request fails. Quoted and repr-style keys and
/// values are unwrapped first. A known scheme stays visible; anything else that
/// looks like a credential has its whole value removed.
fn collect_authorization_spans(input: &str, spans: &mut Vec<(usize, usize)>) {
    let bytes = input.as_bytes();
    let lower = input.to_ascii_lowercase();
    for header in AUTHORIZATION_HEADERS {
        let mut search_from = 0usize;
        while let Some(relative) = lower[search_from..].find(header) {
            let header_start = search_from + relative;
            let header_end = header_start + header.len();
            let boundary = header_start == 0
                || !(bytes[header_start - 1].is_ascii_alphanumeric()
                    || bytes[header_start - 1] == b'_'
                    || bytes[header_start - 1] == b'-');
            if !boundary {
                search_from = header_end;
                continue;
            }
            let mut cursor = header_end;
            skip_spaces(bytes, &mut cursor);
            // A JSON or repr key may close its quote before the colon.
            if bytes.get(cursor) == Some(&b'"') || bytes.get(cursor) == Some(&b'\'') {
                cursor += 1;
                skip_spaces(bytes, &mut cursor);
            }
            if bytes.get(cursor) != Some(&b':') {
                search_from = header_end;
                continue;
            }
            cursor += 1;
            skip_spaces(bytes, &mut cursor);
            let (value_start, value_end) =
                if bytes.get(cursor) == Some(&b'"') || bytes.get(cursor) == Some(&b'\'') {
                    let quote = bytes[cursor];
                    let start = cursor + 1;
                    let end = bytes[start..]
                        .iter()
                        .position(|b| *b == quote)
                        .map_or_else(|| line_end(bytes, start), |p| start + p);
                    (start, end)
                } else if cursor < bytes.len() {
                    (cursor, line_end(bytes, cursor))
                } else {
                    search_from = header_end;
                    continue;
                };
            let first_end = credential_run_end(bytes, value_start).min(value_end);
            let known_scheme = AUTHORIZATION_SCHEMES
                .iter()
                .any(|scheme| lower[value_start..first_end].eq_ignore_ascii_case(scheme));
            if known_scheme {
                cursor = first_end;
                skip_spaces(bytes, &mut cursor);
                if cursor < value_end {
                    spans.push((cursor, value_end));
                }
            } else if first_end > value_start && credential_shaped(bytes, value_start, value_end) {
                spans.push((value_start, value_end));
            }
            search_from = value_end.max(header_end);
        }
    }
}

/// Whether an unrecognised header value looks like a credential rather than a
/// word of prose: one token at least as long as a bearer token, or a string
/// carrying the `=` an AWS-style credential has.
fn credential_shaped(bytes: &[u8], start: usize, end: usize) -> bool {
    if bytes[start..end].contains(&b'=') {
        return true;
    }
    let first_end = credential_run_end(bytes, start).min(end);
    first_end == end && end.saturating_sub(start) >= MIN_BARE_BEARER_TOKEN
}

/// Finds a bare `Bearer` credential, which a provider may print without the
/// header name when it reformats or truncates its output.
fn collect_bearer_spans(input: &str, spans: &mut Vec<(usize, usize)>) {
    const KEYWORD: &str = "bearer";
    let bytes = input.as_bytes();
    let lower = input.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(relative) = lower[search_from..].find(KEYWORD) {
        let keyword_start = search_from + relative;
        let keyword_end = keyword_start + KEYWORD.len();
        let boundary = keyword_start == 0 || !bytes[keyword_start - 1].is_ascii_alphanumeric();
        let mut cursor = keyword_end;
        skip_spaces(bytes, &mut cursor);
        let credential_start = cursor;
        let credential_end = credential_run_end(bytes, credential_start);
        if boundary && credential_end.saturating_sub(credential_start) >= MIN_BARE_BEARER_TOKEN {
            spans.push((credential_start, credential_end));
        }
        search_from = credential_end.max(keyword_end);
    }
}

/// Advances past spaces and tabs.
fn skip_spaces(bytes: &[u8], cursor: &mut usize) {
    while *cursor < bytes.len() && matches!(bytes[*cursor], b' ' | b'\t') {
        *cursor += 1;
    }
}

/// The end of one credential-shaped run. A token ends at whitespace, quotes,
/// commas, semicolons or brackets; dots and `=` stay inside, as JWTs and base64
/// padding use them.
fn credential_run_end(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .position(|b| {
            matches!(
                b,
                b' ' | b'\t'
                    | b'\n'
                    | b'\r'
                    | b'"'
                    | b'\''
                    | b','
                    | b';'
                    | b'<'
                    | b'>'
                    | b'('
                    | b')'
            )
        })
        .map_or(bytes.len(), |p| start + p)
}

/// The end of the header value: the line break, or the end of the input.
fn line_end(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .position(|b| matches!(b, b'\n' | b'\r'))
        .map_or(bytes.len(), |p| start + p)
}

/// Reads the identifier immediately to the left of an `=`, skipping spaces.
fn keyword_before(input: &str, equals_idx: usize) -> Option<&str> {
    let bytes = input.as_bytes();
    let mut end = equals_idx;
    while end > 0 && matches!(bytes[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        start -= 1;
    }
    if start == end {
        return None;
    }
    Some(&input[start..end])
}

/// Safe display fragments with byte offsets into the original text. A mask
/// carries only its extent, never the bytes it replaced.
pub(crate) enum RedactedPart<'a> {
    Visible { start: usize, text: &'a str },
    Mask(std::ops::Range<usize>),
}

/// Classify the complete value before yielding any fragment for display.
pub(crate) fn redacted_parts(input: &str) -> impl Iterator<Item = RedactedPart<'_>> {
    let mut spans = Vec::new();
    collect_uri_password_spans(input, &mut spans);
    collect_keyword_value_spans(input, &mut spans);
    collect_authorization_spans(input, &mut spans);
    collect_bearer_spans(input, &mut spans);
    spans.retain(|&(start, end)| start < end && end <= input.len());
    spans.sort_unstable();
    // One credential can match multiple shapes. Keep the longest extent
    // across adjacent and overlapping matches before exposing the gaps.
    spans.dedup_by(|next, previous| {
        if next.0 <= previous.1 {
            previous.1 = previous.1.max(next.1);
            true
        } else {
            false
        }
    });

    let mut cursor = 0;
    spans
        .into_iter()
        .chain(std::iter::once((input.len(), input.len())))
        .flat_map(move |(start, end)| {
            let gap = (cursor < start).then(|| RedactedPart::Visible {
                start: cursor,
                text: &input[cursor..start],
            });
            cursor = end;
            [gap, (start < end).then_some(RedactedPart::Mask(start..end))]
                .into_iter()
                .flatten()
        })
}

#[cfg(test)]
mod tests;
