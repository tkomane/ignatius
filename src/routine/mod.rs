//! Domain engine for PL/pgSQL routine execution, testing harness, and profiling (`032-plpgsql-routine-runner-and-profiler`).
//!
//! Provides pure models for PostgreSQL functions and procedures, argument parameter
//! binding, transactional savepoint harness SQL synthesis, notice parsing, and
//! diagnostic profiling reports.

#[cfg(test)]
mod tests;

use crate::diagnostics::Diagnostic;
use crate::query::identifiers::{is_identifier_start, quote_identifier, unquoted_identifier_end};
use crate::query::lexer;
use crate::query::value::{Cell, sanitize_for_display};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The semantic kind of PostgreSQL routine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoutineKind {
    /// Standard function (`FUNCTION`) returning a value or set of rows.
    Function,
    /// Stored procedure (`PROCEDURE`) executed via `CALL` without return value.
    Procedure,
    /// Aggregate function (`AGGREGATE`).
    Aggregate,
    /// Window function (`WINDOW`).
    Window,
}

impl RoutineKind {
    /// Formats the routine kind as a human-readable title.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Function => "Function",
            Self::Procedure => "Procedure",
            Self::Aggregate => "Aggregate",
            Self::Window => "Window",
        }
    }

    /// Formats the routine kind as an uppercase SQL keyword.
    #[must_use]
    pub const fn sql_keyword(self) -> &'static str {
        match self {
            Self::Function => "FUNCTION",
            Self::Procedure => "PROCEDURE",
            Self::Aggregate => "AGGREGATE",
            Self::Window => "WINDOW",
        }
    }
}

/// The mode of an argument parameter in a routine signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamMode {
    /// Input parameter (`IN`).
    In,
    /// Output parameter (`OUT`).
    Out,
    /// Bidirectional input/output parameter (`INOUT`).
    InOut,
    /// Variadic array argument (`VARIADIC`).
    Variadic,
    /// Table column return parameter (`TABLE`).
    Table,
}

impl ParamMode {
    /// Parses a PostgreSQL catalog `proargmodes` character into a `ParamMode`.
    #[must_use]
    pub const fn from_catalog_char(c: char) -> Self {
        match c {
            'o' => Self::Out,
            'b' => Self::InOut,
            'v' => Self::Variadic,
            't' => Self::Table,
            _ => Self::In,
        }
    }

    /// Returns the uppercase SQL representation of the parameter mode.
    #[must_use]
    pub const fn sql_keyword(self) -> &'static str {
        match self {
            Self::In => "IN",
            Self::Out => "OUT",
            Self::InOut => "INOUT",
            Self::Variadic => "VARIADIC",
            Self::Table => "TABLE",
        }
    }
}

/// A formal parameter declared in a routine signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineParam {
    /// Name of the parameter, or auto-generated position name `arg<N>`.
    pub name: String,
    /// PostgreSQL data type name (e.g. `integer`, `text`, `timestamp with time zone`).
    pub data_type: String,
    /// Directional mode of the parameter (`IN`, `OUT`, `INOUT`, etc.).
    pub mode: ParamMode,
    /// Optional default value expression.
    pub default_value: Option<String>,
    /// Indicates whether the parameter has a default value.
    pub has_default: bool,
}

impl RoutineParam {
    /// Builds a parameter from what `pg_proc` holds about it.
    ///
    /// `position` counts every parameter from one, outputs included. `name` is
    /// the bare name, and empty for a parameter that has none.
    #[must_use]
    pub fn from_catalog(
        position: usize,
        name: String,
        mode: &str,
        data_type: String,
        default_value: Option<String>,
    ) -> Self {
        Self {
            name: if name.is_empty() {
                format!("arg{position}")
            } else {
                name
            },
            data_type,
            mode: ParamMode::from_catalog_char(mode.chars().next().unwrap_or('i')),
            has_default: default_value.is_some(),
            default_value,
        }
    }

    /// The name as a signature shows it.
    fn shown_name(&self) -> String {
        shown_name(&self.name)
    }

    /// Whether the name reads as a position, so that only a position can give
    /// this parameter its value.
    fn is_named_like_a_position(&self) -> bool {
        // A quoted name can be `$2` or `2`, which means another parameter here.
        let digits = self.name.strip_prefix('$').unwrap_or(&self.name);
        digits.bytes().all(|byte| byte.is_ascii_digit())
    }
}

/// A parameter name, quoted when it would not read as one name otherwise.
fn shown_name(name: &str) -> String {
    let bytes = name.as_bytes();
    let one_word = bytes.first().is_some_and(|&byte| is_identifier_start(byte))
        && unquoted_identifier_end(bytes, 0) == bytes.len()
        && !bytes.iter().any(u8::is_ascii_uppercase);
    // `out text` would read as an output without a name.
    let mode_word = matches!(name, "in" | "out" | "inout" | "variadic");
    if one_word && !mode_word {
        name.to_owned()
    } else {
        quote_identifier(name)
    }
}

/// Complete metadata and signature of a PostgreSQL routine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineSignature {
    /// The routine's OID, which stays the same whatever the search path is.
    #[serde(skip)]
    pub oid: u32,
    /// Database schema containing the routine.
    pub schema: String,
    /// Routine identifier.
    pub name: String,
    /// The routine as `regprocedure` reads it, such as `public.f(integer, text)`.
    /// This is what tells overloads apart.
    pub identity: String,
    /// Specific routine kind (function, procedure, aggregate, window).
    pub kind: RoutineKind,
    /// Implementation language (e.g. `plpgsql`, `sql`, `c`, `internal`).
    pub language: String,
    /// Declared return data type name (e.g. `void`, `record`, `table`, `trigger`).
    /// `None` for a procedure, which PostgreSQL gives no return type.
    pub return_type: Option<String>,
    /// Indicates whether the routine returns multiple rows (`SETOF`).
    pub is_set_returning: bool,
    /// List of formal parameters, with the columns of a `RETURNS TABLE` last.
    pub params: Vec<RoutineParam>,
    /// Source code definition or function body.
    pub source: String,
    /// Volatility category: `immutable`, `stable`, or `volatile`.
    pub volatility: String,
    /// Indicates whether the routine executes with definer privileges (`SECURITY DEFINER`).
    pub security_definer: bool,
}

impl RoutineSignature {
    /// Filters parameters that require an input value when invoked.
    #[must_use]
    pub fn input_params(&self) -> Vec<&RoutineParam> {
        self.params
            .iter()
            .filter(|p| {
                matches!(
                    p.mode,
                    ParamMode::In | ParamMode::InOut | ParamMode::Variadic
                )
            })
            .collect()
    }

    /// Why this routine cannot be called on its own, if only a trigger can run it.
    #[must_use]
    pub fn trigger_only_reason(&self) -> Option<&'static str> {
        match self.return_type.as_deref() {
            Some("trigger") => Some("only a trigger can run this function"),
            Some("event_trigger") => Some("only an event trigger can run this function"),
            _ => None,
        }
    }

    /// Formats a clean routine signature heading, e.g. `public.calc_tax(amount numeric, rate numeric) -> numeric`.
    #[must_use]
    pub fn display_signature(&self) -> String {
        // The return type already lists the columns of a `RETURNS TABLE`.
        let args = self
            .params
            .iter()
            .filter(|p| p.mode != ParamMode::Table)
            .map(|p| {
                let mode_prefix = match p.mode {
                    ParamMode::In => String::new(),
                    _ => format!("{} ", p.mode.sql_keyword()),
                };
                let default_suffix = p
                    .default_value
                    .as_deref()
                    .map_or(String::new(), |d| format!(" DEFAULT {d}"));
                format!(
                    "{mode_prefix}{} {}{default_suffix}",
                    p.shown_name(),
                    p.data_type
                )
            })
            .collect::<Vec<_>>()
            .join(", ");

        let ret = match &self.return_type {
            // PostgreSQL's own words, which already say `SETOF` or `TABLE`.
            Some(ty) => format!(" -> {ty}"),
            None => String::new(),
        };

        format!("{}.{}({args}){ret}", self.schema, self.name)
    }
}

/// A value supplied for one input parameter.
///
/// `NULL` is a value of its own, so the text `NULL` can be sent as well.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoutineArgument {
    /// SQL `NULL`.
    Null,
    /// Text that PostgreSQL reads as the parameter's type, exactly as given.
    Text(String),
}

/// What a call sends for one input parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundArgument<'a> {
    /// The text that was supplied.
    Text(&'a str),
    /// A supplied `NULL`.
    Null,
    /// Nothing was supplied, so the parameter's own default expression.
    Default(&'a str),
    /// Nothing was supplied and there is no default, so `NULL` is sent.
    Missing,
}

/// Options configuring the execution of a routine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineExecutionOptions {
    /// Arguments provided by parameter name or ordinal index (`$1`, `$2` or parameter name).
    pub args: BTreeMap<String, RoutineArgument>,
    /// Whether to run within a temporary `SAVEPOINT` and automatically roll back.
    pub rollback_savepoint: bool,
    /// Optional execution timeout in milliseconds.
    pub timeout_ms: Option<u64>,
}

/// One routine and how to call it.
///
/// It carries the signature rather than a name, because a name can have several
/// overloads: what runs is the routine the SQL was shown for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineCall {
    /// The routine to call.
    pub routine: RoutineSignature,
    /// Its arguments, and whether its changes are kept.
    pub options: RoutineExecutionOptions,
}

/// A captured asynchronous `RAISE NOTICE`, `RAISE WARNING`, or `RAISE INFO` diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineNotice {
    /// Notice severity level (e.g. `NOTICE`, `WARNING`, `INFO`, `DEBUG`).
    pub severity: String,
    /// Primary notice message.
    pub message: String,
    /// Optional secondary detail message.
    pub detail: Option<String>,
    /// Optional recommendation or hint.
    pub hint: Option<String>,
    /// Call-stack or error location context.
    pub context: Option<String>,
}

impl RoutineNotice {
    /// The lines that follow the message, safe to display. The context is left
    /// to the JSON, as `psql` leaves it out for anything but an error.
    #[must_use]
    pub fn remarks(&self) -> Vec<String> {
        detail_and_hint(self.detail.as_deref(), self.hint.as_deref())
    }
}

/// What the server said beside a message, one line for each part it gave, safe
/// to display.
fn detail_and_hint(detail: Option<&str>, hint: Option<&str>) -> Vec<String> {
    crate::query::result::notice_remarks(detail, hint)
        .map(|(label, text)| format!("{label}: {}", sanitize_for_display(text)))
        .collect()
}

/// Execution outcome of a routine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoutineExecutionResult {
    /// Full routine name (`schema.name`).
    pub routine_name: String,
    /// Whether execution completed without errors.
    pub success: bool,
    /// Column headers for returned records.
    pub columns: Vec<String>,
    /// Tabular rows returned by the routine.
    pub rows: Vec<Vec<Cell>>,
    /// Captured asynchronous `RAISE` notices and diagnostics.
    pub notices: Vec<RoutineNotice>,
    /// Wall-clock execution elapsed duration in milliseconds.
    pub elapsed_ms: f64,
    /// Indicates whether execution was isolated and rolled back via a savepoint.
    pub rolled_back: bool,
    /// Executed SQL statement.
    pub executed_sql: String,
}

/// Severity classification of a routine profiling finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileFindingSeverity {
    /// Critical logic bug or unhandled error path.
    Error,
    /// Warning such as dead code or unindexed table scan.
    Warning,
    /// Optimization or readability suggestion.
    Info,
    /// Code style or conventions recommendation.
    Style,
}

impl ProfileFindingSeverity {
    /// Renders an uppercase label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warning => "WARNING",
            Self::Info => "INFO",
            Self::Style => "STYLE",
        }
    }
}

/// A diagnostic finding reported during static profiling of a PL/pgSQL routine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileFinding {
    /// Diagnostic classification code (e.g. `unused_variable`, `type_mismatch`, `dead_code`).
    pub code: String,
    /// Finding severity.
    pub severity: ProfileFindingSeverity,
    /// Diagnostic description.
    pub message: String,
    /// Source line number within the function body if available.
    pub line: Option<usize>,
    /// Suspect SQL statement or expression fragment if identified.
    pub statement: Option<String>,
    /// More about the problem, when `plpgsql_check` gave it.
    pub detail: Option<String>,
    /// What to do about it, when `plpgsql_check` gave it.
    pub hint: Option<String>,
    /// The tables a trigger function was checked against that have this finding.
    /// Empty for any other routine, and when a comment in it names the table.
    pub tables: Vec<CheckedTable>,
}

/// A table that a trigger function was checked against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckedTable {
    /// Its name with its schema, quoted where PostgreSQL needs it.
    pub name: String,
    /// Its triggers that call the function and have the finding.
    pub triggers: Vec<String>,
}

impl ProfileFinding {
    /// How many tables [`remarks`](Self::remarks) names before it counts the rest.
    const TABLES_NAMED: usize = 5;

    /// The lines that follow the message and the statement, safe to display.
    #[must_use]
    pub fn remarks(&self) -> Vec<String> {
        let mut lines = detail_and_hint(self.detail.as_deref(), self.hint.as_deref());
        if !self.tables.is_empty() {
            let named = self.tables.iter().take(Self::TABLES_NAMED).map(|table| {
                let plural = if table.triggers.len() == 1 { "" } else { "s" };
                let triggers = table.triggers.join(", ");
                sanitize_for_display(&format!("{} (trigger{plural} {triggers})", table.name))
            });
            let mut line = named.collect::<Vec<_>>().join(", ");
            if let Some(rest @ 1..) = self.tables.len().checked_sub(Self::TABLES_NAMED) {
                line.push_str(&format!(" and {rest} more"));
            }
            let plural = if self.tables.len() == 1 { "" } else { "s" };
            lines.push(format!("Table{plural}: {line}"));
        }
        lines
    }
}

/// Why a routine call, or its `plpgsql_check`, failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutineCallError {
    /// The reason, in the server's words when it gave one.
    pub message: String,
    /// The server's SQLSTATE, when the server refused the call.
    pub sqlstate: Option<String>,
}

impl From<Diagnostic> for RoutineCallError {
    fn from(diagnostic: Diagnostic) -> Self {
        Self {
            message: diagnostic.headline,
            sqlstate: diagnostic
                .technical
                .into_iter()
                .find(|field| field.label == "SQLSTATE")
                .map(|field| field.value),
        }
    }
}

impl std::fmt::Display for RoutineCallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&sanitize_for_display(&self.message))?;
        match &self.sqlstate {
            Some(state) => write!(f, " (SQLSTATE {})", sanitize_for_display(state)),
            None => Ok(()),
        }
    }
}

/// Which analyzer the findings of a profile came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutineAnalyzer {
    /// The server's `plpgsql_check` extension.
    PlpgsqlCheck,
    /// [`static_inspect_routine_source`], which reads the source text alone.
    Builtin,
}

impl RoutineAnalyzer {
    /// The name shown to people.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PlpgsqlCheck => "plpgsql_check",
            Self::Builtin => "builtin static analyzer",
        }
    }
}

/// Full diagnostic performance and static analysis profile of a routine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoutineProfileReport {
    /// Routine signature analyzed.
    pub routine: RoutineSignature,
    /// What `analyzer` found.
    pub findings: Vec<ProfileFinding>,
    /// Which analyzer the findings came from.
    pub analyzer: RoutineAnalyzer,
    /// The SQL of the sample call. `None` when it was not made.
    pub invocation_sql: Option<String>,
    /// Notices captured during execution.
    pub notices: Vec<RoutineNotice>,
    /// How long the sample call took in milliseconds, if it worked. One of this,
    /// `sample_call_error` and `sample_call_skipped` is set, and says which it was.
    pub elapsed_ms: Option<f64>,
    /// Why the sample call failed, if it did.
    pub sample_call_error: Option<RoutineCallError>,
    /// Why the sample call was not made, if it was not.
    pub sample_call_skipped: Option<String>,
    /// Whether the sample call was rolled back, which a failed one is too. One
    /// that was not made had nothing to roll back.
    pub rolled_back: bool,
    /// Whether the database has the `plpgsql_check` extension. It can still have
    /// failed, or found nothing, so `analyzer` says whose findings these are.
    pub has_plpgsql_check: bool,
    /// Why `plpgsql_check` could not check this routine, if it could not.
    pub plpgsql_check_error: Option<RoutineCallError>,
}

impl RoutineProfileReport {
    /// What became of `plpgsql_check` when the findings are not its own.
    #[must_use]
    pub fn plpgsql_check_note(&self) -> Option<String> {
        match (&self.plpgsql_check_error, self.analyzer) {
            (Some(error), _) => Some(format!("plpgsql_check failed: {error}")),
            (None, RoutineAnalyzer::Builtin) if self.has_plpgsql_check => {
                Some("plpgsql_check ran and found nothing.".to_owned())
            }
            (None, _) => None,
        }
    }
}

/// The key of an input parameter by its position, counting inputs from zero.
///
/// Unlike a name it is never shared: an unnamed parameter is listed as
/// `arg<N>`, which another parameter can really be called.
#[must_use]
pub fn argument_key(position: usize) -> String {
    format!("${}", position + 1)
}

/// The entry of `args` that the input parameter at `position` takes, if one is
/// there: by name, then by [`argument_key`], then by a number from zero.
fn supplied_argument<'a>(
    param: &RoutineParam,
    position: usize,
    args: &'a BTreeMap<String, RoutineArgument>,
) -> Option<(&'a String, &'a RoutineArgument)> {
    args.get_key_value(&param.name)
        .filter(|_| !param.is_named_like_a_position())
        .or_else(|| args.get_key_value(&argument_key(position)))
        .or_else(|| args.get_key_value(&position.to_string()))
}

/// What a call sends for the input parameter at `position`, counting from zero.
///
/// The SQL and the screen both read it, so they cannot disagree.
#[must_use]
pub fn bound_argument<'a>(
    param: &'a RoutineParam,
    position: usize,
    args: &'a BTreeMap<String, RoutineArgument>,
) -> BoundArgument<'a> {
    let supplied = supplied_argument(param, position, args).map(|(_, value)| value);
    match (supplied, param.default_value.as_deref()) {
        (Some(RoutineArgument::Text(text)), _) => BoundArgument::Text(text),
        (Some(RoutineArgument::Null), _) => BoundArgument::Null,
        (None, Some(default)) => BoundArgument::Default(default),
        (None, None) => BoundArgument::Missing,
    }
}

/// The number in a key that [`argument_key`] writes. A value given without a
/// name has such a key, which nobody typed.
fn numbered_position(key: &str) -> Option<&str> {
    key.strip_prefix('$')
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// How a message names the argument given under `key`.
pub(crate) fn describe_argument_key(key: &str) -> String {
    numbered_position(key).map_or_else(
        || sanitize_for_display(&shown_name(key)),
        |digits| format!("position {digits}"),
    )
}

/// Why a supplied argument would be left out of the call, if one would be.
///
/// An argument is left out when no input parameter takes it. The parameter that
/// was meant would then get its default or `NULL`, and a call whose changes are
/// kept would keep what that wrote.
pub(crate) fn unused_argument(
    routine: &RoutineSignature,
    args: &BTreeMap<String, RoutineArgument>,
) -> Option<String> {
    let inputs = routine.input_params();
    let taken: Vec<_> = inputs
        .iter()
        .enumerate()
        .map(|(position, param)| supplied_argument(param, position, args).map(|(key, _)| key))
        .collect();
    let unused = args.keys().find(|key| !taken.contains(&Some(key)))?;
    let shown = describe_argument_key(unused);

    // The entry for a position that exists is left out only when its parameter
    // took another one.
    let position = (0..inputs.len())
        .find(|&position| *unused == argument_key(position) || *unused == position.to_string());
    if let Some((position, used)) = position.and_then(|p| taken[p].map(|used| (p, used))) {
        return Some(format!(
            "parameter {} is given twice, as {} and as {shown}",
            sanitize_for_display(&inputs[position].shown_name()),
            describe_argument_key(used)
        ));
    }
    if let Some(digits) = numbered_position(unused) {
        return Some(format!("it has no input parameter at position {digits}"));
    }
    let is_output = |param: &RoutineParam| {
        matches!(param.mode, ParamMode::Out | ParamMode::Table) && param.name == *unused
    };
    if routine.params.iter().any(is_output) {
        return Some(format!("{shown} is an output, which takes no value"));
    }
    let same_but_for_case = inputs.iter().find(|param| {
        !param.is_named_like_a_position() && param.name.to_lowercase() == unused.to_lowercase()
    });
    let hint = same_but_for_case.map_or_else(String::new, |param| {
        format!(
            ". {} differs only in upper and lower case",
            sanitize_for_display(&param.shown_name())
        )
    });
    Some(format!("it has no input parameter {shown}{hint}"))
}

/// What to give a routine instead of an argument it does not take.
pub(crate) fn accepted_arguments(routine: &RoutineSignature) -> String {
    let accepted: Vec<_> = routine
        .input_params()
        .into_iter()
        .enumerate()
        .map(|(position, param)| {
            if param.is_named_like_a_position() {
                argument_key(position)
            } else {
                param.shown_name()
            }
        })
        .collect();
    let name = format!("{}.{}", routine.schema, routine.name);
    sanitize_for_display(&if accepted.is_empty() {
        format!("give no arguments, because {name} takes none")
    } else {
        format!(
            "give only arguments that {name} takes: {}",
            accepted.join(", ")
        )
    })
}

/// Polymorphic types that share one real type within a call.
const ELEMENT_FAMILY: [&str; 6] = [
    "anyelement",
    "anyarray",
    "anynonarray",
    "anyenum",
    "anyrange",
    "anymultirange",
];

/// The other family, whose real type PostgreSQL works out on its own.
const COMPATIBLE_FAMILY: [&str; 5] = [
    "anycompatible",
    "anycompatiblearray",
    "anycompatiblenonarray",
    "anycompatiblerange",
    "anycompatiblemultirange",
];

/// `"any"`, which `format_type` quotes because `ANY` is a keyword.
const ANY_TYPE: &str = "\"any\"";

/// Why PostgreSQL would refuse this call whatever its values are, if it would.
///
/// A supplied value is text without a type. PostgreSQL reads it as the
/// parameter's type, but a polymorphic parameter gets its type from the call.
/// Only a default expression can supply that here, for its own family. Without
/// one, PostgreSQL falls back to `text` for the `anycompatible` family, except
/// for its ranges, and refuses the rest.
#[must_use]
pub fn call_refusal(
    routine: &RoutineSignature,
    args: &BTreeMap<String, RoutineArgument>,
) -> Option<String> {
    let inputs = routine.input_params();
    let uses_default = |position: usize, param: &RoutineParam| {
        matches!(
            bound_argument(param, position, args),
            BoundArgument::Default(_)
        )
    };
    let typed_by_default = |types: &[&str]| {
        inputs.iter().enumerate().any(|(position, param)| {
            types.contains(&param.data_type.as_str()) && uses_default(position, param)
        })
    };
    let refused = inputs.iter().enumerate().find(|&(position, param)| {
        !uses_default(position, param)
            && match param.data_type.as_str() {
                "internal" => true,
                // The whole array is one value, and it needs an array type.
                ANY_TYPE => param.mode == ParamMode::Variadic,
                // An element type does not say which range type is meant.
                "anyrange" | "anymultirange" => !typed_by_default(&["anyrange", "anymultirange"]),
                "anycompatiblerange" | "anycompatiblemultirange" => {
                    !typed_by_default(&["anycompatiblerange", "anycompatiblemultirange"])
                }
                data_type => {
                    ELEMENT_FAMILY.contains(&data_type) && !typed_by_default(&ELEMENT_FAMILY)
                }
            }
    });
    refused.map(|(_, param)| {
        let name = sanitize_for_display(&param.shown_name());
        match param.data_type.as_str() {
            "internal" => format!("parameter {name} is internal, a type SQL has no values for"),
            data_type => format!(
                "parameter {name} is {data_type}, which takes its type from the value, and a \
                 value given here has none. Write the call in SQL with a typed value, such as \
                 5::integer"
            ),
        }
    })
}

/// Writes `value` so that PostgreSQL reads it as the parameter's type and the
/// cast changes nothing.
///
/// `character` and `bit` written without a length mean a length of one, and a
/// cast to them cuts the value short without an error. The quoted catalog
/// names carry no length, as a parameter of either type does.
///
/// A polymorphic type gets no cast. PostgreSQL ignores one to `anyelement` and
/// refuses one to `anyarray`, even where the call says which type is meant.
fn cast_argument(value: &str, data_type: &str) -> String {
    let element = data_type.trim_end_matches("[]");
    let dimensions = &data_type[element.len()..];
    match element {
        "character" => format!("{value}::\"bpchar\"{dimensions}"),
        "bit" => format!("{value}::\"bit\"{dimensions}"),
        _ if is_polymorphic(element) => value.to_owned(),
        _ => format!("{value}::{data_type}"),
    }
}

fn is_polymorphic(data_type: &str) -> bool {
    data_type == ANY_TYPE
        || ELEMENT_FAMILY.contains(&data_type)
        || COMPATIBLE_FAMILY.contains(&data_type)
}

/// A `NULL` of the type of each value the call sends, in order, or `None` when
/// the call leaves one of those types open.
pub(crate) fn typed_nulls(routine: &RoutineSignature) -> Option<Vec<String>> {
    routine
        .params
        .iter()
        .filter(|param| match param.mode {
            ParamMode::In | ParamMode::InOut | ParamMode::Variadic => true,
            ParamMode::Out => routine.kind == RoutineKind::Procedure,
            ParamMode::Table => false,
        })
        .map(|param| {
            let element = param.data_type.trim_end_matches("[]");
            (!is_polymorphic(element)).then(|| cast_argument("NULL", &param.data_type))
        })
        .collect()
}

/// Builds the SQL statement required to execute a routine with given argument values.
///
/// Every supplied value is one string literal cast to the parameter's type, so
/// PostgreSQL reads it as typed and no value can add SQL of its own. Written
/// bare, a number such as `007` would reach a `text` parameter as `7`.
/// [`call_refusal`] says when PostgreSQL could not read one at all.
///
/// `CALL` needs a value in the place of each `OUT` parameter of a procedure.
/// PostgreSQL does not evaluate it, so a typed `NULL` is written there.
///
/// The casts, and `VARIADIC` before a variadic array, also steer the call to this
/// routine and not another overload. They cannot do so always: a polymorphic
/// parameter has no cast, so an overload with an exact type there is preferred
/// to it, and two procedures can differ only in `OUT` against `INOUT`.
/// `Session::call_routine` therefore asks the server which routine this SQL
/// would run, and refuses the call when it is another one.
#[must_use]
pub fn build_routine_call_sql(
    routine: &RoutineSignature,
    args: &BTreeMap<String, RoutineArgument>,
) -> String {
    let is_procedure = routine.kind == RoutineKind::Procedure;

    let mut formatted_args = Vec::new();
    // Counts inputs only, so `$1` is the first value the caller supplies.
    let mut position = 0;
    for param in &routine.params {
        match param.mode {
            ParamMode::In | ParamMode::InOut | ParamMode::Variadic => {}
            ParamMode::Out if is_procedure => {
                formatted_args.push(cast_argument("NULL", &param.data_type));
                continue;
            }
            ParamMode::Out | ParamMode::Table => continue,
        }
        let value = match bound_argument(param, position, args) {
            BoundArgument::Text(text) => crate::query::identifiers::quote_literal(text),
            BoundArgument::Default(default) => default.to_owned(),
            BoundArgument::Null | BoundArgument::Missing => "NULL".to_owned(),
        };
        // The value is the whole array. Without the keyword PostgreSQL looks
        // for a routine that takes the array as one element.
        let variadic = if param.mode == ParamMode::Variadic {
            "VARIADIC "
        } else {
            ""
        };
        let value = cast_argument(&value, &param.data_type);
        formatted_args.push(format!("{variadic}{value}"));
        position += 1;
    }

    let joined_args = formatted_args.join(", ");
    let qualified_name = format!(
        "{}.{}",
        quote_identifier(&routine.schema),
        quote_identifier(&routine.name)
    );

    match routine.kind {
        RoutineKind::Procedure => format!("CALL {qualified_name}({joined_args});"),
        RoutineKind::Function | RoutineKind::Aggregate | RoutineKind::Window => {
            let returns_record = routine
                .return_type
                .as_deref()
                .is_some_and(|ty| ty.eq_ignore_ascii_case("record"));
            if routine.is_set_returning || returns_record {
                format!("SELECT * FROM {qualified_name}({joined_args});")
            } else {
                format!("SELECT {qualified_name}({joined_args});")
            }
        }
    }
}

/// The `plpgsql_check` query for one routine, given the schema the extension is
/// installed in and the routine's [`identity`](RoutineSignature::identity). A
/// name alone fails with overloads.
///
/// `per_trigger` checks a trigger function once for each table and set of
/// transition tables it is used with, because the extension needs them and can
/// find different things. A trigger on a partition is a copy of its parent's.
pub(crate) fn plpgsql_check_sql(
    extension_schema: &str,
    identity: &str,
    per_trigger: bool,
) -> String {
    let check = format!(
        "{}.plpgsql_check_function_tb",
        quote_identifier(extension_schema)
    );
    let routine = regprocedure_literal(identity);
    let columns = "c.lineno, c.statement, c.level, c.message, c.detail, c.hint";
    if !per_trigger {
        return format!(
            "SELECT {columns}, NULL::text AS table_name, NULL::text[] AS triggers \
             FROM {check}({routine}) AS c;"
        );
    }
    format!(
        "SELECT {columns}, t.table_name, t.triggers \
         FROM (\
            SELECT g.tgrelid, g.tgoldtable, g.tgnewtable, \
                pg_catalog.quote_ident(n.nspname) || '.' || pg_catalog.quote_ident(r.relname) \
                    AS table_name, \
                pg_catalog.array_agg(g.tgname::text ORDER BY g.tgname) AS triggers \
            FROM pg_catalog.pg_trigger g \
            JOIN pg_catalog.pg_class r ON r.oid = g.tgrelid \
            JOIN pg_catalog.pg_namespace n ON n.oid = r.relnamespace \
            WHERE g.tgfoid = {routine} AND g.tgparentid = 0 \
            GROUP BY g.tgrelid, g.tgoldtable, g.tgnewtable, n.nspname, r.relname\
         ) AS t \
         CROSS JOIN LATERAL {check}({routine}, t.tgrelid, \
            oldtable => t.tgoldtable, newtable => t.tgnewtable) WITH ORDINALITY AS c \
         ORDER BY t.table_name COLLATE \"C\", t.triggers, c.ordinality;"
    )
}

/// Whether a trigger that [`plpgsql_check_sql`] would check uses the routine.
pub(crate) fn has_trigger_sql(identity: &str) -> String {
    format!(
        "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_trigger \
         WHERE tgfoid = {} AND tgparentid = 0);",
        regprocedure_literal(identity)
    )
}

fn regprocedure_literal(identity: &str) -> String {
    format!(
        "{}::pg_catalog.regprocedure",
        crate::query::identifiers::quote_literal(identity)
    )
}

/// Whether a comment in the routine tells `plpgsql_check` which table to check a
/// trigger function against. The extension then ignores the table it is given,
/// so a finding must not be said to come from that one.
pub(crate) fn comment_names_checked_table(source: &str) -> bool {
    source
        .lines()
        .filter_map(|line| line.split_once("@plpgsql_check_options:"))
        .flat_map(|(_, options)| options.split(|c: char| !c.is_alphanumeric() && c != '_'))
        .any(|word| word.eq_ignore_ascii_case("relid"))
}

/// The severity of a [`plpgsql_check_sql`] row. The extension has one level for
/// errors, and its others, such as `warning extra` and `performance`, are kinds
/// of warning.
pub(crate) fn plpgsql_check_severity(level: Option<&str>) -> ProfileFindingSeverity {
    if level == Some("error") {
        ProfileFindingSeverity::Error
    } else {
        ProfileFindingSeverity::Warning
    }
}

/// Joins findings that differ only in the table or trigger they came from, so a
/// function that many of them use does not repeat each one. Two alike from one
/// trigger stay two.
pub(crate) fn merge_tables(findings: Vec<ProfileFinding>) -> Vec<ProfileFinding> {
    let mut merged: Vec<ProfileFinding> = Vec::new();
    for mut finding in findings {
        let Some(from) = finding.tables.pop() else {
            merged.push(finding);
            continue;
        };
        let known = merged.iter().position(|known| {
            let repeats = known.tables.iter().any(|table| {
                table.name == from.name && from.triggers.iter().any(|t| table.triggers.contains(t))
            });
            let alike = ProfileFinding {
                tables: Vec::new(),
                ..known.clone()
            };
            !known.tables.is_empty() && !repeats && alike == finding
        });
        let at = known.unwrap_or(merged.len());
        if known.is_none() {
            merged.push(finding);
        }
        let tables = &mut merged[at].tables;
        match tables.iter_mut().find(|table| table.name == from.name) {
            Some(table) => table.triggers.extend(from.triggers),
            None => tables.push(from),
        }
    }
    merged
}

/// Builds a `SET LOCAL statement_timeout` statement for a bounded routine call.
///
/// PostgreSQL stores `statement_timeout` as a signed 32-bit millisecond count,
/// so values above `i32::MAX` are clamped rather than rejected as out of range.
#[must_use]
pub fn local_statement_timeout_sql(timeout_ms: u64) -> String {
    let clamped = timeout_ms.min(i32::MAX as u64);
    format!("SET LOCAL statement_timeout = '{clamped}ms';")
}

/// Builds a test harness execution statement wrapping routine invocation in a savepoint rollback.
#[must_use]
pub fn build_test_harness_sql(
    routine: &RoutineSignature,
    args: &BTreeMap<String, RoutineArgument>,
    rollback: bool,
) -> String {
    build_test_harness_sql_with_timeout(routine, args, rollback, None)
}

/// Builds the full SQL transcript for a routine call, including optional savepoint rollback
/// and `SET LOCAL statement_timeout`.
#[must_use]
pub fn build_test_harness_sql_with_timeout(
    routine: &RoutineSignature,
    args: &BTreeMap<String, RoutineArgument>,
    rollback: bool,
    timeout_ms: Option<u64>,
) -> String {
    let call_sql = build_routine_call_sql(routine, args);
    match (rollback, timeout_ms) {
        (false, None) => call_sql,
        (true, None) => format!(
            "BEGIN;\n\
             SAVEPOINT ignatius_routine_test;\n\
             {call_sql}\n\
             ROLLBACK TO SAVEPOINT ignatius_routine_test;\n\
             ROLLBACK;"
        ),
        (true, Some(ms)) => {
            let timeout_sql = local_statement_timeout_sql(ms);
            format!(
                "BEGIN;\n\
                 {timeout_sql}\n\
                 SAVEPOINT ignatius_routine_test;\n\
                 {call_sql}\n\
                 ROLLBACK TO SAVEPOINT ignatius_routine_test;\n\
                 ROLLBACK;"
            )
        }
        (false, Some(ms)) => {
            let timeout_sql = local_statement_timeout_sql(ms);
            format!(
                "BEGIN;\n\
                 {timeout_sql}\n\
                 {call_sql}\n\
                 COMMIT;"
            )
        }
    }
}

/// Performs static analysis on routine source code to detect common PL/pgSQL pitfalls
/// when `plpgsql_check` is not available on the PostgreSQL instance.
#[must_use]
pub fn static_inspect_routine_source(routine: &RoutineSignature) -> Vec<ProfileFinding> {
    let mut findings = Vec::new();

    let mut line_start = 0;
    for (line_idx, line) in routine.source.split_inclusive('\n').enumerate() {
        let line_num = line_idx + 1;
        let trimmed = line.trim();
        // What the line begins may go on below it.
        let statement = &routine.source[line_start + line.len() - line.trim_start().len()..];
        line_start += line.len();

        // 1. Detect dynamic SQL without USING or quote_ident/quote_literal
        if let Some(execute) = trimmed.to_ascii_uppercase().find("EXECUTE ")
            && !has_top_level_word(&statement[execute..], "USING")
            && (trimmed.contains("||") || trimmed.contains("format("))
        {
            findings.push(ProfileFinding {
                code: "dynamic_sql_injection_risk".to_string(),
                severity: ProfileFindingSeverity::Warning,
                message: "Dynamic EXECUTE query uses string concatenation without parameterized USING clauses"
                    .to_string(),
                line: Some(line_num),
                statement: Some(trimmed.to_string()),
                detail: None,
                hint: None,
                tables: Vec::new(),
            });
        }

        // 2. Detect missing STRICT in SELECT INTO
        if trimmed.to_uppercase().starts_with("SELECT ")
            && trimmed.to_uppercase().contains(" INTO ")
            && !trimmed.to_uppercase().contains(" STRICT ")
        {
            findings.push(ProfileFinding {
                code: "select_into_missing_strict".to_string(),
                severity: ProfileFindingSeverity::Info,
                message: "SELECT INTO without STRICT may silently ignore multiple matching rows"
                    .to_string(),
                line: Some(line_num),
                statement: Some(trimmed.to_string()),
                detail: None,
                hint: None,
                tables: Vec::new(),
            });
        }

        // 3. Detect unindexed sequential full-table DELETE or UPDATE without WHERE
        let upper = trimmed.to_uppercase();
        // `UPDATE SET` is the end of an `ON CONFLICT DO`, for one row.
        if (upper.starts_with("DELETE FROM")
            || (upper.starts_with("UPDATE ") && !upper.starts_with("UPDATE SET ")))
            && !has_top_level_word(statement, "WHERE")
            && !upper.contains("RETURNING ")
        {
            findings.push(ProfileFinding {
                code: "unbounded_mutation".to_string(),
                severity: ProfileFindingSeverity::Warning,
                message:
                    "Mutation statement does not declare a WHERE clause and affects all table rows"
                        .to_string(),
                line: Some(line_num),
                statement: Some(trimmed.to_string()),
                detail: None,
                hint: None,
                tables: Vec::new(),
            });
        }
    }

    // 4. Check for declared parameters not referenced in the source. A body that
    // uses `$1` may mean any of them, and case does not count in a bare name.
    let by_number = lexer::lexemes(&routine.source).any(|piece| {
        piece.kind == lexer::Kind::Parameter && routine.source[piece.start..].starts_with('$')
    });
    let source = routine.source.to_lowercase();
    for param in &routine.params {
        if !by_number
            && !param.name.is_empty()
            && !source.contains(&param.name.to_lowercase())
            && matches!(param.mode, ParamMode::In | ParamMode::InOut)
        {
            findings.push(ProfileFinding {
                code: "unused_parameter".to_string(),
                severity: ProfileFindingSeverity::Style,
                message: format!(
                    "Declared parameter '{}' does not appear in routine body",
                    param.name
                ),
                line: None,
                statement: Some(format!("{} {}", param.name, param.data_type)),
                detail: None,
                hint: None,
                tables: Vec::new(),
            });
        }
    }

    findings
}

/// Whether `text`, up to the `;` that ends its first statement, has `word`
/// outside parentheses, strings and comments.
fn has_top_level_word(text: &str, word: &str) -> bool {
    let mut depth = 0_i32;
    lexer::lexemes(text)
        .map(|piece| &text[piece.start..piece.end])
        .take_while(|piece| *piece != ";")
        .any(|piece| {
            match piece {
                "(" => depth += 1,
                ")" => depth -= 1,
                _ => {}
            }
            depth == 0 && piece.eq_ignore_ascii_case(word)
        })
}

/// Adds one line to a table for the terminal.
///
/// The whole line is escaped, not each field, so a field added later cannot be
/// missed: no text from the server can end the line or control the terminal.
fn push_line(out: &mut String, line: &str) {
    out.push_str(&sanitize_for_display(line));
    out.push('\n');
}

/// Writes what the routine raised, the same way for a call and a profile.
fn push_notices(out: &mut String, notices: &[RoutineNotice]) {
    push_line(out, "--- Captured Notices ---");
    for notice in notices {
        push_line(out, &format!("[{}] {}", notice.severity, notice.message));
        for remark in notice.remarks() {
            push_line(out, &format!("  {remark}"));
        }
    }
}

/// Renders a tabular ASCII representation of routine execution results.
#[must_use]
pub fn render_routine_result_table(result: &RoutineExecutionResult) -> String {
    let mut out = String::new();
    push_line(
        &mut out,
        &format!("=== Routine Execution: {} ===", result.routine_name),
    );
    push_line(
        &mut out,
        &format!(
            "Status: {} | Duration: {:.2}ms | Rollback: {}",
            if result.success { "SUCCESS" } else { "FAILED" },
            result.elapsed_ms,
            if result.rolled_back {
                "YES (safe savepoint)"
            } else {
                "NO"
            }
        ),
    );
    out.push('\n');

    if !result.notices.is_empty() {
        push_notices(&mut out, &result.notices);
        out.push('\n');
    }

    if !result.columns.is_empty() {
        push_line(&mut out, "--- Return Records ---");
        let header = sanitize_for_display(&result.columns.join(" | "));
        push_line(&mut out, &header);
        push_line(&mut out, &"-".repeat(header.len().max(20)));

        for row in &result.rows {
            // The marker `ignatius query` prints. An empty text stays empty.
            let values: Vec<_> = row.iter().map(Cell::display).collect();
            push_line(&mut out, &values.join(" | "));
        }
        push_line(&mut out, &format!("({} rows)", result.rows.len()));
    } else {
        push_line(&mut out, "No tabular data returned.");
    }

    out
}

/// Renders a structured JSON representation of routine execution results.
#[must_use]
pub fn render_routine_result_json(result: &RoutineExecutionResult) -> String {
    serde_json::to_string_pretty(result).unwrap_or_else(|_| "{}".to_string())
}

/// Renders a tabular ASCII representation of a routine profile report.
#[must_use]
pub fn render_routine_profile_table(report: &RoutineProfileReport) -> String {
    let mut out = String::new();
    push_line(
        &mut out,
        &format!(
            "=== PL/pgSQL Routine Profile: {} ===",
            report.routine.display_signature()
        ),
    );
    push_line(
        &mut out,
        &format!(
            "Language: {} | Volatility: {} | Security Definer: {}",
            report.routine.language, report.routine.volatility, report.routine.security_definer
        ),
    );
    let rollback = if report.rolled_back { "YES" } else { "NO" };
    let sample = if report.sample_call_skipped.is_some() {
        "Sample call: NOT MADE".to_owned()
    } else if let Some(ms) = report.elapsed_ms {
        format!("Execution Elapsed: {ms:.2}ms | Rollback: {rollback}")
    } else {
        format!("Sample call: FAILED | Rollback: {rollback}")
    };
    push_line(
        &mut out,
        &format!("Profiler: {} | {sample}", report.analyzer.label()),
    );
    if let Some(note) = report.plpgsql_check_note() {
        push_line(&mut out, &note);
    }
    if let Some(error) = &report.sample_call_error {
        push_line(&mut out, &format!("Sample call failed: {error}"));
    }
    if let Some(reason) = &report.sample_call_skipped {
        push_line(&mut out, &format!("Sample call not made: {reason}"));
    }
    out.push('\n');

    if let Some(sql) = &report.invocation_sql {
        push_line(&mut out, "Invocation SQL:");
        // The line breaks are the SQL's own. The indent keeps every line of it
        // apart from the lines of the report.
        for line in sql.split('\n') {
            push_line(&mut out, &format!("  {line}"));
        }
        out.push('\n');
    }

    if report.findings.is_empty() {
        push_line(
            &mut out,
            "Diagnostics: No performance or logic warnings detected.",
        );
    } else {
        push_line(
            &mut out,
            &format!("--- Findings ({} issues) ---", report.findings.len()),
        );
        for finding in &report.findings {
            let line_info = finding
                .line
                .map_or(String::new(), |l| format!(" [line {l}]"));
            push_line(
                &mut out,
                &format!(
                    "[{}] {}{}: {}",
                    finding.severity.label(),
                    finding.code,
                    line_info,
                    finding.message
                ),
            );
            if let Some(ref stmt) = finding.statement {
                push_line(&mut out, &format!("  Statement: {stmt}"));
            }
            for remark in finding.remarks() {
                push_line(&mut out, &format!("  {remark}"));
            }
        }
    }

    if !report.notices.is_empty() {
        out.push('\n');
        push_notices(&mut out, &report.notices);
    }

    out
}

/// Renders a structured JSON representation of a routine profile report.
#[must_use]
pub fn render_routine_profile_json(report: &RoutineProfileReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_string())
}
