//! Layered diagnostics.
//!
//! A failure is never reduced to "query failed". Every diagnostic carries a short
//! headline, what was being attempted, the most likely actionable cause when one is
//! known, a safe next action, and an expandable technical section holding the
//! server's own fields. The same structure feeds the CLI (stderr), the TUI error
//! panel, and `--json` output, so the three cannot drift apart.
//!
//! Every string is passed through [`crate::diagnostics::redaction`] on construction.

use crate::ExitCode;
use crate::diagnostics::redaction::redact_text;
use crate::query::value::{sanitize_for_display, sanitize_lines_for_display};
use std::fmt;

/// The class of failure. Determines the process exit code and the headline tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    /// Bad or conflicting command-line arguments.
    Usage,
    /// Configuration missing, unreadable, invalid, or unmigratable.
    Config,
    /// Could not reach the server.
    Connection,
    /// Reached the server; credentials were rejected.
    Authentication,
    /// TLS could not be established under the requested policy.
    Tls,
    /// The server reported an error for a statement.
    Query,
    /// The statement was cancelled.
    Cancelled,
    /// An export began but did not finish.
    ExportInterrupted,
    /// An unexpected internal failure.
    Internal,
}

impl DiagnosticKind {
    /// Process exit code for this class of failure.
    #[must_use]
    pub const fn exit_code(self) -> ExitCode {
        match self {
            Self::Usage => ExitCode::Usage,
            Self::Config => ExitCode::Config,
            Self::Connection => ExitCode::Connection,
            Self::Authentication => ExitCode::Authentication,
            Self::Tls => ExitCode::Tls,
            Self::Query => ExitCode::Query,
            Self::Cancelled => ExitCode::Cancelled,
            Self::ExportInterrupted => ExitCode::ExportInterrupted,
            Self::Internal => ExitCode::Internal,
        }
    }

    /// Short text label. Never rely on colour alone to convey severity.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Usage => "Usage error",
            Self::Config => "Configuration error",
            Self::Connection => "Connection failed",
            Self::Authentication => "Authentication failed",
            Self::Tls => "TLS failed",
            Self::Query => "Query error",
            Self::Cancelled => "Cancelled",
            Self::ExportInterrupted => "Export incomplete",
            Self::Internal => "Internal error",
        }
    }
}

/// One labelled technical field, shown in the expandable section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechnicalField {
    /// Field name, for example `SQLSTATE` or `Detail`.
    pub label: String,
    /// Field value, already redacted.
    pub value: String,
}

/// A position inside the submitted SQL that the server pointed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SqlPosition {
    /// One-based character position as reported by PostgreSQL.
    pub character: u32,
}

/// Database object facts supplied by PostgreSQL for a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ObjectContext {
    /// Schema supplied by the server, when present.
    pub schema: Option<String>,
    /// Relation or table supplied by the server, when present.
    pub table: Option<String>,
    /// Column supplied by the server, when present.
    pub column: Option<String>,
    /// Constraint supplied by the server, when present.
    pub constraint: Option<String>,
}

impl ObjectContext {
    /// Builds context from PostgreSQL fields, keeping absent fields absent.
    #[must_use]
    pub fn from_server_fields(
        schema: Option<&str>,
        table: Option<&str>,
        column: Option<&str>,
        constraint: Option<&str>,
    ) -> Option<Self> {
        let context = Self {
            schema: redact_optional(schema),
            table: redact_optional(table),
            column: redact_optional(column),
            constraint: redact_optional(constraint),
        };
        (context.schema.is_some()
            || context.table.is_some()
            || context.column.is_some()
            || context.constraint.is_some())
        .then_some(context)
    }

    fn plain_summary(&self) -> String {
        let mut fields = Vec::new();
        for (label, value) in [
            ("schema", self.schema.as_deref()),
            ("table", self.table.as_deref()),
            ("column", self.column.as_deref()),
            ("constraint", self.constraint.as_deref()),
        ] {
            if let Some(value) = value {
                fields.push(format!(
                    "{label} {}",
                    crate::query::value::sanitize_for_display(value)
                ));
            }
        }
        fields.join(", ")
    }
}

fn redact_optional(value: Option<&str>) -> Option<String> {
    let value = value?;
    let value = redact_text(value);
    (!value.is_empty()).then_some(value)
}

/// A failure described in layers, from human headline to server detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    theme_refusal: Option<crate::ui::theme::ThemeRefusal>,
    /// Class of failure; determines the exit code.
    pub kind: DiagnosticKind,
    /// Short human headline, one line, no jargon.
    pub headline: String,
    /// What the client was trying to do when this happened.
    pub attempted: String,
    /// The most likely actionable cause, when one can honestly be named.
    pub likely_cause: Option<String>,
    /// A safe next action the user can take.
    pub next_action: Option<String>,
    /// Server and adapter detail, shown on request.
    pub technical: Vec<TechnicalField>,
    /// Position in the submitted SQL, when the server reported one.
    pub position: Option<SqlPosition>,
    /// One-based statement ordinal in the submitted buffer, when known.
    pub statement_number: Option<usize>,
    /// Structured database object facts, when PostgreSQL supplied any.
    pub object: Option<ObjectContext>,
}

impl Diagnostic {
    /// Creates a diagnostic. Headline and attempted-action are always redacted.
    #[must_use]
    pub fn new(
        kind: DiagnosticKind,
        headline: impl Into<String>,
        attempted: impl Into<String>,
    ) -> Self {
        Self {
            theme_refusal: None,
            kind,
            headline: redact_text(&headline.into()),
            attempted: redact_text(&attempted.into()),
            likely_cause: None,
            next_action: None,
            technical: Vec::new(),
            position: None,
            statement_number: None,
            object: None,
        }
    }

    /// Builds a configuration failure from the one safe theme refusal type.
    pub(crate) fn from_theme_refusal(refusal: crate::ui::theme::ThemeRefusal) -> Self {
        let mut diagnostic = Self::new(
            DiagnosticKind::Config,
            refusal.line(),
            "validating theme configuration",
        )
        .next_action(format!(
            "edit the theme configuration and re-run `{} config validate`",
            crate::branding::BINARY_NAME
        ));
        diagnostic.theme_refusal = Some(refusal);
        diagnostic
    }

    /// Exact theme-only human line; ordinary diagnostics keep layered rendering.
    #[must_use]
    pub fn theme_refusal_line(&self) -> Option<&str> {
        self.theme_refusal
            .as_ref()
            .map(crate::ui::theme::ThemeRefusal::line)
    }

    /// Adds the most likely actionable cause.
    #[must_use]
    pub fn likely_cause(mut self, cause: impl Into<String>) -> Self {
        self.likely_cause = Some(redact_text(&cause.into()));
        self
    }

    /// Adds a safe next action.
    #[must_use]
    pub fn next_action(mut self, action: impl Into<String>) -> Self {
        self.next_action = Some(redact_text(&action.into()));
        self
    }

    /// Adds one technical field.
    #[must_use]
    pub fn technical(mut self, label: impl Into<String>, value: impl Into<String>) -> Self {
        self.technical.push(TechnicalField {
            label: label.into(),
            value: redact_text(&value.into()),
        });
        self
    }

    /// Adds an optional technical field, skipped when absent.
    #[must_use]
    pub fn technical_opt(self, label: &str, value: Option<impl Into<String>>) -> Self {
        match value {
            Some(v) => self.technical(label, v),
            None => self,
        }
    }

    /// Records the SQL position the server reported.
    #[must_use]
    pub const fn at_position(mut self, character: u32) -> Self {
        self.position = Some(SqlPosition { character });
        self
    }

    /// Records the statement ordinal associated with this diagnostic.
    #[must_use]
    pub fn in_statement(mut self, statement_number: usize) -> Self {
        if statement_number > 0 {
            self.statement_number = Some(statement_number);
        }
        self
    }

    /// Adds structured PostgreSQL object context.
    #[must_use]
    pub fn object_context(mut self, object: ObjectContext) -> Self {
        self.object = Some(object);
        self
    }

    /// Exit code this diagnostic maps to.
    #[must_use]
    pub const fn exit_code(&self) -> ExitCode {
        self.kind.exit_code()
    }

    /// Renders the human-facing form written to stderr.
    ///
    /// Every part is escaped here, because a server chooses its own error text and
    /// could otherwise control the terminal. The fields themselves stay exact, for
    /// [`Self::to_json`].
    ///
    /// `verbose` controls whether the technical section is expanded; the headline,
    /// attempted action, cause and next action are always shown because they are
    /// what makes the failure actionable.
    #[must_use]
    pub fn render_plain(&self, verbose: bool) -> String {
        let mut out = String::new();
        // The server chose some of this text, and `gutter` keeps its extra
        // lines apart from the labels below.
        let field = |text: &str, gutter: &str| sanitize_lines_for_display(text, gutter);
        out.push_str(&format!(
            "{}: {}\n",
            self.kind.label(),
            field(&self.headline, "  | ")
        ));
        out.push_str(&format!("  While: {}\n", field(&self.attempted, "    | ")));
        if let Some(statement_number) = self.statement_number {
            if let Some(position) = self.position {
                out.push_str(&format!(
                    "  Position: statement {statement_number}, character {}\n",
                    position.character
                ));
            } else {
                out.push_str(&format!("  Statement: {statement_number}\n"));
            }
        } else if let Some(position) = self.position {
            out.push_str(&format!("  Position: character {}\n", position.character));
        }
        if let Some(object) = &self.object {
            out.push_str(&format!("  Object: {}\n", object.plain_summary()));
        }
        if let Some(cause) = &self.likely_cause {
            out.push_str(&format!("  Likely cause: {}\n", field(cause, "    | ")));
        }
        if let Some(action) = &self.next_action {
            out.push_str(&format!("  Next: {}\n", field(action, "    | ")));
        }
        if verbose && !self.technical.is_empty() {
            out.push_str("  Details:\n");
            for detail in &self.technical {
                out.push_str(&format!(
                    "    {}: {}\n",
                    sanitize_for_display(&detail.label),
                    field(&detail.value, "      | ")
                ));
            }
        } else if !self.technical.is_empty() {
            out.push_str(&format!(
                "  Details: {} field(s) available, re-run with --verbose\n",
                self.technical.len()
            ));
        }
        out
    }

    /// Renders the machine-readable form used by `--json`.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": self.kind.exit_code().slug(),
            "label": self.kind.label(),
            "headline": self.headline,
            "attempted": self.attempted,
            "likely_cause": self.likely_cause,
            "next_action": self.next_action,
            "position": self.position.map(|p| p.character),
            "statement_number": self.statement_number,
            "object": self.object.as_ref().map(|object| serde_json::json!({
                "schema": object.schema.as_deref().map(crate::query::value::sanitize_for_display),
                "table": object.table.as_deref().map(crate::query::value::sanitize_for_display),
                "column": object.column.as_deref().map(crate::query::value::sanitize_for_display),
                "constraint": object.constraint.as_deref().map(crate::query::value::sanitize_for_display),
            })),
            "technical": self.technical.iter()
                .map(|f| serde_json::json!({ "label": f.label, "value": f.value }))
                .collect::<Vec<_>>(),
            "exit_code": self.kind.exit_code().code(),
        })
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}",
            self.kind.label(),
            sanitize_for_display(&self.headline)
        )
    }
}

impl std::error::Error for Diagnostic {}

/// Renders the offending line of SQL with a caret under the reported position.
///
/// PostgreSQL reports a one-based position in characters, not bytes. Returns
/// `None` when the position falls outside the statement, which happens when the
/// server rewrote the query internally.
#[must_use]
pub fn render_position_marker(sql: &str, position: SqlPosition) -> Option<String> {
    let target = usize::try_from(position.character).ok()?;
    if target == 0 {
        return None;
    }
    let mut consumed = 0usize;
    for (line_number, line) in sql.lines().enumerate() {
        let line_chars = line.chars().count();
        // +1 for the newline that `lines()` removed.
        if target <= consumed + line_chars + 1 {
            let column = target - consumed;
            let caret_offset = line
                .chars()
                .take(column.saturating_sub(1))
                .map(|c| if c == '\t' { 4 } else { 1 })
                .sum::<usize>();
            let gutter = format!("{:>4} | ", line_number + 1);
            let mut out = String::new();
            out.push_str(&gutter);
            out.push_str(&line.replace('\t', "    "));
            out.push('\n');
            out.push_str(&" ".repeat(gutter.len() + caret_offset));
            out.push('^');
            return Some(out);
        }
        consumed += line_chars + 1;
    }
    None
}

#[cfg(test)]
mod tests;
