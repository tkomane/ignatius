//! Pure domain engine for bulk data transfer, streaming COPY, and backup/restore.
//!
//! Provides protocol-level SQL builders for PostgreSQL `COPY ... FROM STDIN`
//! and `COPY ... TO STDOUT`, CSV/TSV delimiter detection and sample parsing,
//! column type inference, and command-line generators for `pg_dump` and `pg_restore`.

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::identifiers::{quote_identifier, quote_literal};
use crate::query::statements::{
    Strings, ends_in_line_comment, legacy_count_refusal, scan, single_statement, strip_comments,
};
use std::fmt;
use std::io::{self, BufRead};

pub mod backup_file;
pub mod client_tool;
pub mod header;

pub use client_tool::ToolConnection;

#[cfg(test)]
mod tests;

/// Supported transfer formats for bulk import and export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransferFormat {
    /// Comma-separated values (RFC 4180).
    #[default]
    Csv,
    /// Tab-separated values.
    Tsv,
    /// PostgreSQL binary COPY protocol format.
    Binary,
}

impl TransferFormat {
    /// Parses a format name string into a `TransferFormat`.
    #[must_use]
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "csv" => Some(Self::Csv),
            "tsv" => Some(Self::Tsv),
            "bin" | "binary" => Some(Self::Binary),
            _ => None,
        }
    }

    /// Returns the canonical format name.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Binary => "binary",
        }
    }

    /// How a NULL is written when nothing else was asked for: as `COPY` itself
    /// writes it. In the text format that is `\N`, which no text value can be
    /// taken for, because `COPY` doubles a backslash that belongs to the data.
    #[must_use]
    pub const fn default_null(&self) -> &'static str {
        match self {
            Self::Tsv => "\\N",
            Self::Csv | Self::Binary => "",
        }
    }
}

impl fmt::Display for TransferFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Options configuring a bulk data import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    /// Schema of the destination table.
    pub schema: String,
    /// Destination table name.
    pub table: String,
    /// Source file path or identifier.
    pub file_path: String,
    /// Transfer format.
    pub format: TransferFormat,
    /// Field delimiter byte (e.g. `b','` or `b'\t'`).
    pub delimiter: u8,
    /// Whether the first line is a column header row.
    pub has_header: bool,
    /// String representing NULL values.
    pub null_string: String,
    /// Quote character (e.g. `b'"'`).
    pub quote: u8,
    /// Escape character (e.g. `b'"'`).
    pub escape: u8,
    /// Optional specific column names to import into.
    pub columns: Vec<String>,
    /// Whether this is a dry-run test (executed in transaction then rolled back).
    pub dry_run: bool,
    /// Whether to wrap the import in a transaction (`BEGIN; ... COMMIT;`).
    pub transactional: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            schema: "public".to_owned(),
            table: String::new(),
            file_path: String::new(),
            format: TransferFormat::Csv,
            delimiter: b',',
            has_header: true,
            null_string: String::new(),
            quote: b'"',
            escape: b'"',
            columns: Vec::new(),
            dry_run: false,
            transactional: true,
        }
    }
}

/// A mapped column in the import wizard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportColumnMapping {
    /// Column name from the source file.
    pub source_column: String,
    /// Target column name in the database table.
    pub target_column: String,
    /// Inferred or target PostgreSQL data type.
    pub target_type: String,
    /// Whether this column allows null values.
    pub is_nullable: bool,
    /// Whether to skip importing this column.
    pub skip: bool,
}

/// Preview of source file data and inferred structure.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportPreview {
    /// Detected header names.
    pub headers: Vec<String>,
    /// Sample parsed rows (up to preview bound).
    pub sample_rows: Vec<Vec<String>>,
    /// Column mapping recommendations.
    pub column_mappings: Vec<ImportColumnMapping>,
    /// Estimated total rows in the input.
    pub estimated_rows: usize,
    /// The delimiter that `headers` and `sample_rows` were split at.
    pub delimiter: u8,
}

/// Options configuring a bulk data export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOptions {
    /// SQL query or table expression to export.
    pub query: String,
    /// Destination file path, or None for standard output.
    pub output_path: Option<String>,
    /// Transfer format.
    pub format: TransferFormat,
    /// Delimiter byte.
    pub delimiter: u8,
    /// Whether to include a header row in the export.
    pub has_header: bool,
    /// String representing NULL values.
    pub null_string: String,
    /// Quote character.
    pub quote: u8,
    /// Escape character.
    pub escape: u8,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            output_path: None,
            format: TransferFormat::Csv,
            delimiter: b',',
            has_header: true,
            null_string: String::new(),
            quote: b'"',
            escape: b'"',
        }
    }
}

/// Supported backup formats for `pg_dump`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackupFormat {
    /// Custom pg_dump archive format (`-F c`).
    #[default]
    Custom,
    /// Plain SQL script (`-F p`).
    Plain,
    /// Directory archive (`-F d`).
    Directory,
    /// Tar archive (`-F t`).
    Tar,
}

impl BackupFormat {
    /// Returns the pg_dump `-F` flag argument.
    #[must_use]
    pub const fn flag_arg(&self) -> &'static str {
        match self {
            Self::Custom => "c",
            Self::Plain => "p",
            Self::Directory => "d",
            Self::Tar => "t",
        }
    }

    /// Parses from string representation.
    #[must_use]
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "custom" | "c" => Some(Self::Custom),
            "plain" | "p" | "sql" => Some(Self::Plain),
            "directory" | "dir" | "d" => Some(Self::Directory),
            "tar" | "t" => Some(Self::Tar),
            _ => None,
        }
    }
}

/// Options configuring a `pg_dump` backup execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupOptions {
    /// Target database name.
    pub database: String,
    /// How the tool reaches the server.
    pub connection: ToolConnection,
    /// Output file or directory path.
    pub output_path: String,
    /// Backup format.
    pub format: BackupFormat,
    /// Optional specific schema to back up.
    pub schema: Option<String>,
    /// Optional specific table to back up.
    pub table: Option<String>,
    /// Clean (drop) database objects prior to output.
    pub clean: bool,
    /// Include commands to create the database.
    pub create: bool,
    /// Dump only data, not schema.
    pub data_only: bool,
    /// Dump only schema, no data.
    pub schema_only: bool,
    /// Verbose output mode.
    pub verbose: bool,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            database: String::new(),
            connection: ToolConnection::default(),
            output_path: String::new(),
            format: BackupFormat::Custom,
            schema: None,
            table: None,
            clean: false,
            create: false,
            data_only: false,
            schema_only: false,
            verbose: false,
        }
    }
}

/// Options configuring a `pg_restore` execution.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RestoreOptions {
    /// Target database name.
    pub database: String,
    /// How the tool reaches the server.
    pub connection: ToolConnection,
    /// Input file or directory path.
    pub input_path: String,
    /// Clean (drop) database objects prior to restore.
    pub clean: bool,
    /// Create the database named in the archive and restore into that one.
    pub create: bool,
    /// Restore only data.
    pub data_only: bool,
    /// Restore only schema.
    pub schema_only: bool,
    /// Stop at the first restore error.
    pub exit_on_error: bool,
    /// Verbose output mode.
    pub verbose: bool,
}

/// Result summary of an import execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportResult {
    /// Number of rows successfully imported.
    pub rows_imported: u64,
    /// Total bytes processed.
    pub bytes_processed: u64,
    /// Elapsed duration in milliseconds.
    pub elapsed_ms: u64,
    /// Status description.
    pub status: String,
}

/// Reads past the header line, in the text format TSV uses, and returns how many
/// bytes it took.
///
/// `COPY` takes `HEADER` for that format only from PostgreSQL 15, so the client
/// drops the line for every version. A line ends as `COPY` ends it: at a line
/// feed, a carriage return or both, unless a backslash comes first.
///
/// # Errors
///
/// Returns the error of the source.
pub fn skip_text_header(source: &mut impl BufRead) -> io::Result<u64> {
    let mut taken = 0;
    let mut escaped = false;
    loop {
        let buffer = source.fill_buf()?;
        if buffer.is_empty() {
            return Ok(taken);
        }
        let mut end = None;
        for (index, byte) in buffer.iter().enumerate() {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if matches!(byte, b'\r' | b'\n') {
                end = Some((index + 1, *byte));
                break;
            }
        }
        let (used, last) = end.unwrap_or((buffer.len(), 0));
        source.consume(used);
        taken += used as u64;
        if last == b'\r' && source.fill_buf()?.first() == Some(&b'\n') {
            source.consume(1);
            taken += 1;
        }
        if last != 0 {
            return Ok(taken);
        }
    }
}

/// The refusal for a TSV export with a header from a server whose `COPY` cannot
/// write one. An unreadable version is left for the server to judge.
#[must_use]
pub fn text_header_refusal(options: &ExportOptions, server_version: &str) -> Option<Diagnostic> {
    let major = client_tool::major_version(server_version)?;
    (options.format == TransferFormat::Tsv && options.has_header && major < 15).then(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("PostgreSQL {major} cannot write a TSV header; nothing was exported"),
            "exporting data",
        )
        .likely_cause("COPY writes a header in this format only from PostgreSQL 15")
        .next_action("pass --no-header, or export as CSV")
    })
}

/// Builds the PostgreSQL `COPY ... FROM STDIN` SQL statement.
///
/// A TSV header is not part of the statement: see [`skip_text_header`].
#[must_use]
pub fn build_copy_from_sql(options: &ImportOptions) -> String {
    let target = if options.schema.is_empty() {
        quote_identifier(&options.table)
    } else {
        format!(
            "{}.{}",
            quote_identifier(&options.schema),
            quote_identifier(&options.table)
        )
    };

    let cols = if options.columns.is_empty() {
        String::new()
    } else {
        let quoted: Vec<String> = options
            .columns
            .iter()
            .map(|c| quote_identifier(c))
            .collect();
        format!(" ({})", quoted.join(", "))
    };

    match options.format {
        TransferFormat::Binary => {
            format!("COPY {target}{cols} FROM STDIN WITH (FORMAT binary)")
        }
        TransferFormat::Csv => {
            let delim_char = options.delimiter as char;
            let quote_char = options.quote as char;
            let escape_char = options.escape as char;
            format!(
                "COPY {target}{cols} FROM STDIN WITH (FORMAT csv, DELIMITER {}, HEADER {}, NULL {}, QUOTE {}, ESCAPE {})",
                quote_literal(&delim_char.to_string()),
                options.has_header,
                quote_literal(&options.null_string),
                quote_literal(&quote_char.to_string()),
                quote_literal(&escape_char.to_string())
            )
        }
        TransferFormat::Tsv => {
            format!(
                "COPY {target}{cols} FROM STDIN WITH (FORMAT text, DELIMITER E'\\t', NULL {})",
                quote_literal(&options.null_string)
            )
        }
    }
}

/// What `COPY ... TO` reads for a typed export argument: a query in parentheses,
/// or a table.
///
/// `SELECT`, `WITH`, `VALUES` and `TABLE` open a query in any case, behind
/// comments or opening parentheses, when what follows fits. Otherwise the text
/// names a table: used as typed when it opens with `"` or holds a dot, so
/// PostgreSQL reads its quotes, case and column list, and quoted whole when not.
///
/// # Errors
///
/// Refuses a query or qualified name that is not exactly one closed statement,
/// before anything is sent.
pub fn export_source(raw: &str) -> Result<String, Diagnostic> {
    let text = raw.trim();
    let query = opens_query(text);
    if !query && !text.starts_with('"') && !text.contains('.') {
        return Ok(quote_identifier(text));
    }
    let attempted = "reading the export argument";
    if !scan(text, Strings::Standard).closed {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "the export argument has a quote or comment that is not closed; nothing was sent",
            attempted,
        )
        .next_action("close the quote or comment, then run the export again"));
    }
    if let Some(refusal) = legacy_count_refusal(text, attempted) {
        return Err(refusal);
    }
    let Some(statement) = single_statement(text) else {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "export takes one query or one table; nothing was sent",
            attempted,
        )
        .next_action("export each query with its own command"));
    };
    let body = statement.text;
    // A trailing `--` comment must not swallow what follows it.
    let end = if ends_in_line_comment(&body) {
        "\n"
    } else {
        ""
    };
    Ok(if query {
        format!("({body}{end})")
    } else {
        format!("{body}{end}")
    })
}

/// The query in an export argument, from its first keyword on, or `None` when the
/// argument names a table. The classifier reads leading keywords, and an opening
/// parenthesis would hide them.
#[must_use]
pub fn export_query(raw: &str) -> Option<&str> {
    let text = raw.trim();
    opens_query(text).then(|| after_openers(text))
}

/// `text` without its leading whitespace, opening parentheses and comments. An
/// unclosed comment leaves nothing.
fn after_openers(mut text: &str) -> &str {
    loop {
        text = text.trim_start_matches(|c: char| c == '(' || c.is_whitespace());
        if text.starts_with("--") {
            text = text.find(['\n', '\r']).map_or("", |end| &text[end..]);
        } else if text.starts_with("/*") {
            let mut depth = 0_usize;
            let mut at = 0;
            loop {
                let rest = &text[at..];
                if rest.starts_with("/*") {
                    depth += 1;
                    at += 2;
                } else if rest.starts_with("*/") {
                    depth -= 1;
                    at += 2;
                } else {
                    at += rest.chars().next().map_or(0, char::len_utf8);
                }
                if depth == 0 || at == text.len() {
                    break;
                }
            }
            text = &text[at..];
        } else {
            return text;
        }
    }
}

/// Whether `text` opens a query rather than naming a table such as `values` or
/// `withdrawals`.
fn opens_query(text: &str) -> bool {
    let text = strip_comments(after_openers(text));
    let text = text.trim_start();
    let in_word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '$') || !c.is_ascii();
    let (word, rest) = text.split_at(text.find(|c| !in_word(c)).unwrap_or(text.len()));
    let rest = rest.trim_start();
    match word.to_ascii_uppercase().as_str() {
        "SELECT" => true,
        "VALUES" => rest.starts_with('('),
        "WITH" | "TABLE" => rest.starts_with(|c| c == '"' || in_word(c)),
        _ => false,
    }
}

/// Builds the PostgreSQL `COPY ... TO STDOUT` SQL statement.
///
/// # Errors
///
/// Returns the refusal from [`export_source`].
pub fn build_copy_to_sql(options: &ExportOptions) -> Result<String, Diagnostic> {
    let source = export_source(&options.query)?;

    Ok(match options.format {
        TransferFormat::Binary => {
            format!("COPY {source} TO STDOUT WITH (FORMAT binary)")
        }
        TransferFormat::Csv => {
            let delim_char = options.delimiter as char;
            let quote_char = options.quote as char;
            let escape_char = options.escape as char;
            format!(
                "COPY {source} TO STDOUT WITH (FORMAT csv, DELIMITER {}, HEADER {}, NULL {}, QUOTE {}, ESCAPE {})",
                quote_literal(&delim_char.to_string()),
                options.has_header,
                quote_literal(&options.null_string),
                quote_literal(&quote_char.to_string()),
                quote_literal(&escape_char.to_string())
            )
        }
        TransferFormat::Tsv => {
            format!(
                "COPY {source} TO STDOUT WITH (FORMAT text, DELIMITER E'\\t', NULL {}{})",
                quote_literal(&options.null_string),
                if options.has_header {
                    ", HEADER true"
                } else {
                    ""
                }
            )
        }
    })
}

/// Reads the delimiter of a CSV file from its header line.
///
/// A comma outside quotes settles it. Only a header without one can name
/// another: a tab, semicolon or pipe, the most frequent first. The lines below
/// the header hold data, where such a character says nothing about the format.
#[must_use]
pub fn detect_csv_delimiter(sample: &str) -> u8 {
    let mut counts = [(b',', 0_usize), (b'\t', 0), (b';', 0), (b'|', 0)];
    let mut in_quotes = false;
    for byte in sample.bytes() {
        match byte {
            b'"' => in_quotes = !in_quotes,
            _ if in_quotes => {}
            b'\r' | b'\n' => break,
            _ => {
                if let Some((_, count)) = counts.iter_mut().find(|(name, _)| *name == byte) {
                    *count += 1;
                }
            }
        }
    }
    if counts[0].1 > 0 {
        return b',';
    }
    let mut best = counts[0];
    for candidate in counts {
        if candidate.1 > best.1 {
            best = candidate;
        }
    }
    best.0
}

/// Reads a typed `--delimiter` for this format.
///
/// `COPY` takes one single-byte character. A tab may also be typed as `\t`,
/// because most shells make a real one hard to type.
///
/// # Errors
///
/// Refuses anything else, and a delimiter for a format that has a fixed one or
/// none, rather than using a part of it or ignoring it.
pub fn parse_delimiter(typed: &str, format: TransferFormat) -> Result<u8, Diagnostic> {
    let refuse = |headline: String, action: &str| {
        Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("{headline}; nothing was sent"),
            "reading --delimiter",
        )
        .next_action(action))
    };
    let delimiter = match typed.as_bytes() {
        b"\\t" => b'\t',
        [byte] if byte.is_ascii() => *byte,
        _ => {
            return refuse(
                format!("--delimiter takes one ASCII character, not {typed:?}"),
                "pass one character, for example ';', or '\\t' for a tab",
            );
        }
    };
    match format {
        TransferFormat::Csv if matches!(delimiter, b'"' | b'\r' | b'\n' | 0) => refuse(
            format!("{typed:?} cannot separate the fields of a CSV file"),
            "pass another character, for example ';'",
        ),
        TransferFormat::Tsv if delimiter != b'\t' => refuse(
            "--format tsv always separates fields with a tab".to_owned(),
            "leave out --delimiter, or use --format csv with it",
        ),
        TransferFormat::Binary => refuse(
            "--format binary has no delimiter".to_owned(),
            "leave out --delimiter, or use --format csv with it",
        ),
        TransferFormat::Csv | TransferFormat::Tsv => Ok(delimiter),
    }
}

/// Parses a CSV or TSV sample into header columns and sample rows.
#[must_use]
pub fn parse_csv_header_and_sample(
    content: &str,
    delimiter: u8,
    max_rows: usize,
) -> (Vec<String>, Vec<Vec<String>>) {
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut current_field = String::new();
    let mut in_quotes = false;
    let mut chars = content.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                chars.next();
                current_field.push('"');
            } else {
                in_quotes = !in_quotes;
            }
        } else if !in_quotes && ch == delimiter as char {
            current_row.push(current_field);
            current_field = String::new();
        } else if !in_quotes && (ch == '\n' || ch == '\r') {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            current_row.push(current_field);
            current_field = String::new();

            // `COPY` takes the first line as the header, also when it is blank.
            if rows.is_empty() || !current_row.iter().all(|s| s.trim().is_empty()) {
                rows.push(current_row);
            }
            current_row = Vec::new();

            if rows.len() > max_rows {
                break;
            }
        } else {
            current_field.push(ch);
        }
    }

    if !current_field.is_empty() || !current_row.is_empty() {
        current_row.push(current_field);
        if !current_row.iter().all(|s| s.trim().is_empty()) {
            rows.push(current_row);
        }
    }

    if rows.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let headers = rows.remove(0);
    let sample = rows.into_iter().take(max_rows).collect();
    (headers, sample)
}

/// Infers the PostgreSQL data type from a slice of sample string values.
#[must_use]
pub fn infer_column_type(values: &[&str]) -> &'static str {
    let non_empty: Vec<&str> = values
        .iter()
        .copied()
        .map(str::trim)
        .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("null") && *v != "\\N")
        .collect();

    if non_empty.is_empty() {
        return "text";
    }

    // Check boolean
    let all_bool = non_empty.iter().all(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "true" | "false" | "t" | "f" | "1" | "0" | "yes" | "no"
        )
    });
    if all_bool {
        return "boolean";
    }

    // Check integer
    let all_int = non_empty.iter().all(|v| v.parse::<i64>().is_ok());
    if all_int {
        return "bigint";
    }

    // Check numeric / float
    let all_numeric = non_empty.iter().all(|v| v.parse::<f64>().is_ok());
    if all_numeric {
        return "numeric";
    }

    // Check timestamp / date (e.g. YYYY-MM-DD)
    let all_date = non_empty.iter().all(|v| {
        v.len() >= 10
            && (v.chars().nth(4) == Some('-') && v.chars().nth(7) == Some('-')
                || v.chars().nth(2) == Some('/') && v.chars().nth(5) == Some('/'))
    });
    if all_date {
        return "timestamptz";
    }

    // Check JSON
    let all_json = non_empty.iter().all(|v| {
        (v.starts_with('{') && v.ends_with('}')) || (v.starts_with('[') && v.ends_with(']'))
    });
    if all_json {
        return "jsonb";
    }

    "text"
}

/// Builds the `pg_dump` command invocation and environment variables.
#[must_use]
pub fn build_pg_dump_command(
    options: &BackupOptions,
    password: Option<&str>,
    redact: bool,
) -> (String, Vec<String>, Vec<(String, String)>) {
    let mut args = Vec::new();

    args.push("-F".to_owned());
    args.push(options.format.flag_arg().to_owned());

    options.connection.push_arguments(&mut args);

    if options.clean {
        args.push("--clean".to_owned());
    }

    if options.create {
        args.push("--create".to_owned());
    }

    if options.data_only {
        args.push("--data-only".to_owned());
    }

    if options.schema_only {
        args.push("--schema-only".to_owned());
    }

    if options.verbose {
        args.push("--verbose".to_owned());
    }

    if let Some(schema) = &options.schema {
        args.push("-n".to_owned());
        args.push(client_tool::exact_schema_pattern(schema));
    }

    if let Some(table) = &options.table {
        args.push("-t".to_owned());
        args.push(client_tool::exact_table_pattern(table));
    }

    args.push("-f".to_owned());
    args.push(options.output_path.clone());

    args.push("-d".to_owned());
    args.push(client_tool::database_argument(&options.database));

    let mut env = options.connection.environment.clone();
    if let Some(pass) = password {
        let val = if redact {
            crate::diagnostics::redaction::REDACTED.to_owned()
        } else {
            pass.to_owned()
        };
        env.push(("PGPASSWORD".to_owned(), val));
    }

    ("pg_dump".to_owned(), args, env)
}

/// Builds the `pg_restore` command invocation and environment variables.
#[must_use]
pub fn build_pg_restore_command(
    options: &RestoreOptions,
    password: Option<&str>,
    redact: bool,
) -> (String, Vec<String>, Vec<(String, String)>) {
    let mut args = Vec::new();

    options.connection.push_arguments(&mut args);

    args.push("-d".to_owned());
    args.push(client_tool::database_argument(&options.database));

    if options.clean {
        args.push("--clean".to_owned());
    }

    if options.create {
        args.push("--create".to_owned());
    }

    if options.data_only {
        args.push("--data-only".to_owned());
    }

    if options.schema_only {
        args.push("--schema-only".to_owned());
    }

    if options.exit_on_error {
        args.push("--exit-on-error".to_owned());
    }

    if options.verbose {
        args.push("--verbose".to_owned());
    }

    args.push(options.input_path.clone());

    let mut env = options.connection.environment.clone();
    if let Some(pass) = password {
        let val = if redact {
            crate::diagnostics::redaction::REDACTED.to_owned()
        } else {
            pass.to_owned()
        };
        env.push(("PGPASSWORD".to_owned(), val));
    }

    ("pg_restore".to_owned(), args, env)
}

/// Renders a transfer result summary as JSON.
#[must_use]
pub fn render_transfer_result_json(result: &ImportResult) -> String {
    format!(
        "{{\n  \"rows\": {},\n  \"bytes\": {},\n  \"elapsed_ms\": {},\n  \"status\": \"{}\"\n}}",
        result.rows_imported,
        result.bytes_processed,
        result.elapsed_ms,
        json_escape(&result.status)
    )
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}
