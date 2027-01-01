//! What the header line of an import file says about the columns to load.
//!
//! `COPY` skips the header and loads fields in the order of the table. A file
//! whose header names the columns in another order would then load, without an
//! error, into the wrong ones. So the names decide whenever they are clear, and
//! an import whose names contradict the order is refused.

use super::TransferFormat;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::value::sanitize_for_display;

/// Enough of a file to hold any header that names the columns of a table:
/// PostgreSQL allows 1600 columns with names of 63 bytes.
pub const HEADER_BYTES: u64 = 256 * 1024;

/// How many names a message repeats from the file, and how much of each.
const NAMES_SHOWN: usize = 5;
const NAME_CHARS_SHOWN: usize = 63;

/// A column of the table that an import loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetColumn {
    /// The name, as the catalogue has it.
    pub name: String,
    /// Whether PostgreSQL computes it, so that `COPY` takes no value for it.
    pub generated: bool,
}

/// How the fields of a file find their columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldOrder {
    /// By the names in the header, which are the column list for `COPY`.
    Names {
        /// Whether the table has these columns in another order.
        reordered: bool,
        /// Columns that the header leaves out, and that get their default.
        left_out: Vec<String>,
    },
    /// In the order of the table, because these names are not columns of it.
    Table {
        /// The names that match no column. Empty when none of them does, because
        /// the line may then hold data, which no message repeats.
        unknown: Vec<String>,
    },
}

/// Reads the first line of a CSV or TSV file as names, the way `COPY` reads that
/// format. A byte order mark is not part of the first name. An empty file, and the
/// binary format, have none.
#[must_use]
pub fn header_names(start: &[u8], format: TransferFormat, delimiter: u8) -> Vec<String> {
    let start = start.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(start);
    if start.is_empty() {
        return Vec::new();
    }
    let names = match format {
        TransferFormat::Csv => csv_names(start, delimiter),
        TransferFormat::Tsv => text_names(start, delimiter),
        TransferFormat::Binary => return Vec::new(),
    };
    names
        .iter()
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect()
}

fn csv_names(line: &[u8], delimiter: u8) -> Vec<Vec<u8>> {
    let mut names = vec![Vec::new()];
    let mut quoted = false;
    let mut bytes = line.iter().copied().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'"' if quoted && bytes.peek() == Some(&b'"') => {
                bytes.next();
                push(&mut names, b'"');
            }
            b'"' => quoted = !quoted,
            b'\r' | b'\n' if !quoted => break,
            _ if byte == delimiter && !quoted => names.push(Vec::new()),
            _ => push(&mut names, byte),
        }
    }
    names
}

/// The text format has no quotes. A backslash writes what would end a field.
fn text_names(line: &[u8], delimiter: u8) -> Vec<Vec<u8>> {
    let mut names = vec![Vec::new()];
    let mut bytes = line.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => match bytes.next() {
                Some(b'b') => push(&mut names, 0x08),
                Some(b'f') => push(&mut names, 0x0C),
                Some(b'n') => push(&mut names, b'\n'),
                Some(b'r') => push(&mut names, b'\r'),
                Some(b't') => push(&mut names, b'\t'),
                Some(b'v') => push(&mut names, 0x0B),
                Some(other) => push(&mut names, other),
                None => break,
            },
            b'\r' | b'\n' => break,
            _ if byte == delimiter => names.push(Vec::new()),
            _ => push(&mut names, byte),
        }
    }
    names
}

fn push(names: &mut [Vec<u8>], byte: u8) {
    if let Some(name) = names.last_mut() {
        name.push(byte);
    }
}

/// Decides how the fields under these names are loaded into `table`.
///
/// Names count when every one is exactly one column of the table, and none comes
/// twice. Otherwise the order of the table is used, as `COPY` does, but only when
/// the number fits and no name says that its field belongs to another column.
///
/// # Errors
///
/// Refuses a header that fits neither way, before anything is sent.
pub fn field_order(
    names: &[String],
    columns: &[TargetColumn],
    table: &str,
) -> Result<FieldOrder, Diagnostic> {
    let column = |name: &String| columns.iter().position(|column| column.name == *name);
    let found: Option<Vec<usize>> = names.iter().map(column).collect();
    if let Some(found) = found.filter(|found| {
        let mut seen = vec![false; columns.len()];
        found
            .iter()
            .all(|index| !std::mem::replace(&mut seen[*index], true))
    }) {
        return Ok(FieldOrder::Names {
            reordered: !found.is_sorted(),
            left_out: columns
                .iter()
                .enumerate()
                .filter(|(index, column)| !column.generated && !found.contains(index))
                .map(|(_, column)| sanitize_for_display(&column.name))
                .collect(),
        });
    }

    let refuse = |headline: String, cause: String| {
        Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("{headline}; nothing was imported"),
            "reading the header of the import file",
        )
        .likely_cause(cause)
        .next_action(format!(
            "write the column names of {table} in the header. To load the fields in the order \
             of the table, remove the header line and pass --no-header"
        )))
    };
    let loaded: Vec<&TargetColumn> = columns.iter().filter(|column| !column.generated).collect();
    let unknown: Vec<&String> = names.iter().filter(|name| column(name).is_none()).collect();
    if names.len() != loaded.len() {
        return refuse(
            format!(
                "the header has {}, and {table} takes {}",
                counted(names.len(), "name"),
                counted(loaded.len(), "column")
            ),
            if unknown.is_empty() {
                "the header names a column more than once".to_owned()
            } else if unknown.len() == names.len() {
                format!("none of the names is a column of {table}")
            } else {
                format!("{table} has no column {}", listed(&unknown))
            },
        );
    }
    for (name, here) in names.iter().zip(&loaded) {
        // The exact name of a column always means that column, also when the one at
        // this place differs from it only in case.
        let exact = columns.iter().find(|column| &column.name == name);
        let same = |column: &&TargetColumn| alike(name, &column.name);
        let meant = exact.or_else(|| (!same(here)).then(|| columns.iter().find(same)).flatten());
        if let Some(meant) = meant.filter(|meant| meant.name != here.name) {
            return refuse(
                format!("the header does not name the columns of {table} clearly"),
                format!(
                    "the field named {} would be loaded into column {}, not {}",
                    shown(name),
                    shown(&here.name),
                    shown(&meant.name)
                ),
            );
        }
    }
    Ok(FieldOrder::Table {
        unknown: if unknown.len() == names.len() {
            Vec::new()
        } else {
            unknown.into_iter().cloned().collect()
        },
    })
}

/// Whether two names are the same but for case, quotes, spaces and punctuation.
/// That is not enough to load by, but enough to doubt an order.
fn alike(left: &str, right: &str) -> bool {
    let key = |name: &str| -> String {
        name.chars()
            .filter(|ch| ch.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let left = key(left);
    !left.is_empty() && left == key(right)
}

fn counted(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

fn shown(name: &str) -> String {
    let mut shown: String = name.chars().take(NAME_CHARS_SHOWN).collect();
    if shown.len() < name.len() {
        shown.push_str("...");
    }
    format!("\"{}\"", sanitize_for_display(&shown))
}

/// The first of these names, for a message.
fn listed<T: AsRef<str>>(names: &[T]) -> String {
    let mut text = names
        .iter()
        .take(NAMES_SHOWN)
        .map(|name| shown(name.as_ref()))
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > NAMES_SHOWN {
        text.push_str(&format!(" and {} more", names.len() - NAMES_SHOWN));
    }
    text
}

impl FieldOrder {
    /// What the person should know about the choice. `None` when the header names
    /// every column in the order of the table.
    #[must_use]
    pub fn notice(&self, table: &str) -> Option<String> {
        match self {
            Self::Table { unknown } => {
                let reason = if unknown.is_empty() {
                    format!("none of them is a column of {table}")
                } else {
                    format!("{table} has no column {}", listed(unknown))
                };
                Some(format!(
                    "The header names were not used, because {reason}. The fields are loaded in \
                     the order of the table."
                ))
            }
            Self::Names {
                reordered,
                left_out,
            } => {
                let mut text = String::new();
                if *reordered {
                    text.push_str(
                        "The header has another order than the table, so each field goes to the \
                         column that it names.",
                    );
                }
                if !left_out.is_empty() {
                    if *reordered {
                        text.push(' ');
                    }
                    text.push_str(&format!(
                        "Not in the header, so left to the default: {}.",
                        listed(left_out)
                    ));
                }
                (!text.is_empty()).then_some(text)
            }
        }
    }
}
