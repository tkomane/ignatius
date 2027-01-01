//! Resolving where and how to connect.
//!
//! Precedence, highest first. This order is a contract, tested below and
//! published in `docs/support/compatibility.md`:
//!
//! 1. Explicit command-line arguments (`--host`, `--port`, ...)
//! 2. A connection string given as the target (URI or keyword/value)
//! 3. A named service from `pg_service.conf`
//! 4. PostgreSQL environment variables (`PGHOST`, `PGPORT`, ...)
//! 5. Built-in defaults
//!
//! The password has its own order, because it comes from different places:
//! the connection string, then `PGPASSWORD`, then `.pgpass`. A password file is
//! consulted only when nothing else supplied one.
//!
//! Parameters that libpq defines but this build does not implement are never
//! ignored in silence. Some fail the connection; the rest are reported as notes.
//! Which is which is decided by whether ignoring the parameter could weaken
//! confidentiality or identity checking, reach another server, or run SQL under
//! other settings than were asked for.

use crate::config::ConnectionConfig;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use secrecy::SecretString;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// Transport-level protection requested for the connection.
///
/// These follow libpq's names. `Require` encrypts but does not check identity,
/// which is a different guarantee from `VerifyFull`, and the interface never
/// presents them as equivalent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SslMode {
    /// Never use TLS.
    Disable,
    /// Use TLS if the server offers it. No identity guarantee.
    Prefer,
    /// Require TLS. Encryption only: the certificate is not verified.
    Require,
    /// Require TLS and verify the certificate chain, but not the host name.
    VerifyCa,
    /// Require TLS, verify the chain and the host name.
    #[default]
    VerifyFull,
}

impl SslMode {
    /// Parses a libpq `sslmode` value.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disable" => Ok(Self::Disable),
            "allow" | "prefer" => Ok(Self::Prefer),
            "require" => Ok(Self::Require),
            "verify-ca" => Ok(Self::VerifyCa),
            "verify-full" => Ok(Self::VerifyFull),
            other => Err(format!(
                "unknown sslmode {other:?}; expected one of disable, allow, prefer, require, verify-ca, verify-full"
            )),
        }
    }

    /// The libpq name, for display and for round-tripping.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disable => "disable",
            Self::Prefer => "prefer",
            Self::Require => "require",
            Self::VerifyCa => "verify-ca",
            Self::VerifyFull => "verify-full",
        }
    }

    /// Plain-language description of what this mode actually guarantees.
    #[must_use]
    pub const fn guarantee(self) -> &'static str {
        match self {
            Self::Disable => "no encryption",
            Self::Prefer => "encryption if the server offers it, no identity check",
            Self::Require => "encryption, no identity check",
            Self::VerifyCa => "encryption and a trusted certificate, host name not checked",
            Self::VerifyFull => "encryption, a trusted certificate, and a matching host name",
        }
    }

    /// Whether TLS must be established for the connection to proceed.
    #[must_use]
    pub const fn requires_tls(self) -> bool {
        matches!(self, Self::Require | Self::VerifyCa | Self::VerifyFull)
    }

    /// Whether the server's certificate is checked against a trust store.
    #[must_use]
    pub const fn verifies_certificate(self) -> bool {
        matches!(self, Self::VerifyCa | Self::VerifyFull)
    }
}

/// Session attribute routing and verification policy requested for the connection.
///
/// Follows libpq's `target_session_attrs` vocabulary. Verified directly from
/// PostgreSQL after connecting, never guessed or silently downgraded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetSessionAttrs {
    /// Accept any server regardless of read-only or recovery state.
    #[default]
    Any,
    /// Require a session with `transaction_read_only = off`.
    ReadWrite,
    /// Require a session with `transaction_read_only = on`.
    ReadOnly,
    /// Require a primary server (`pg_is_in_recovery() = false`).
    Primary,
    /// Require a standby server (`pg_is_in_recovery() = true`).
    Standby,
}

impl TargetSessionAttrs {
    /// Parses a libpq `target_session_attrs` value.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "any" => Ok(Self::Any),
            "read-write" => Ok(Self::ReadWrite),
            "read-only" => Ok(Self::ReadOnly),
            "primary" => Ok(Self::Primary),
            "standby" => Ok(Self::Standby),
            other => Err(format!(
                "unknown target_session_attrs {other:?}; expected one of any, read-write, read-only, primary, standby"
            )),
        }
    }

    /// The libpq name, for display and for round-tripping.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::ReadWrite => "read-write",
            Self::ReadOnly => "read-only",
            Self::Primary => "primary",
            Self::Standby => "standby",
        }
    }

    /// Plain-language description of what this policy requires from the session.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Any => "any server (primary or standby, read-write or read-only)",
            Self::ReadWrite => "read-write session (transaction_read_only = off)",
            Self::ReadOnly => "read-only session (transaction_read_only = on)",
            Self::Primary => "primary server (not in recovery)",
            Self::Standby => "standby server (in recovery)",
        }
    }
}

/// How the connection reaches the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Host {
    /// A TCP host name or IP address.
    Tcp(String),
    /// A Unix-domain socket directory.
    Socket(PathBuf),
}

impl Host {
    /// Whether this host is on the local machine, which decides the default
    /// `sslmode`. Loopback is decided by the literal address, never by guessing
    /// from a name.
    #[must_use]
    pub fn is_local(&self) -> bool {
        match self {
            Self::Socket(_) => true,
            Self::Tcp(host) => matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1"),
        }
    }

    /// Display form used in the status bar and diagnostics.
    #[must_use]
    pub fn display(&self) -> String {
        match self {
            Self::Tcp(host) => host.clone(),
            Self::Socket(path) => path.display().to_string(),
        }
    }
}

/// How a connection is classified by the user. Never inferred from a host name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Environment {
    /// No classification was given.
    #[default]
    Unclassified,
    /// A database on this machine.
    Local,
    /// A shared development database.
    Development,
    /// A test database.
    Test,
    /// A staging database.
    Staging,
    /// Production. Marked persistently and in words.
    Production,
    /// A user-defined classification.
    Custom(String),
}

impl Environment {
    /// Parses a classification name.
    pub fn parse(value: &str) -> Result<Self, String> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err("environment name cannot be empty".to_owned());
        }
        Ok(match trimmed.to_ascii_lowercase().as_str() {
            "local" => Self::Local,
            "development" | "dev" => Self::Development,
            "test" => Self::Test,
            "staging" => Self::Staging,
            "production" | "prod" => Self::Production,
            _ => Self::Custom(trimmed.to_owned()),
        })
    }

    /// Short label shown in the status bar. Always text, never colour alone.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Unclassified => "UNCLASSIFIED".to_owned(),
            Self::Local => "LOCAL".to_owned(),
            Self::Development => "DEV".to_owned(),
            Self::Test => "TEST".to_owned(),
            Self::Staging => "STAGING".to_owned(),
            Self::Production => "PROD".to_owned(),
            Self::Custom(name) => name.to_ascii_uppercase(),
        }
    }

    /// Whether this classification is production.
    #[must_use]
    pub const fn is_production(&self) -> bool {
        matches!(self, Self::Production)
    }
}

/// A snapshot of the PostgreSQL environment variables.
///
/// Captured explicitly rather than read at the point of use, so resolution is a
/// pure function and the test suite never mutates process environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvSnapshot {
    /// Variables that were set, keyed by name.
    pub values: BTreeMap<String, String>,
    /// Whether this came from the real process environment.
    ///
    /// A synthetic snapshot never falls back to files in a real home directory,
    /// so a test cannot accidentally read the developer's own `.pgpass`.
    pub from_process: bool,
}

impl EnvSnapshot {
    /// Variables read from the process environment.
    #[must_use]
    pub fn from_process() -> Self {
        const KEYS: &[&str] = &[
            "PGHOST",
            "PGPORT",
            "PGDATABASE",
            "PGUSER",
            "PGPASSWORD",
            "PGAPPNAME",
            "PGSSLMODE",
            "PGTARGETSESSIONATTRS",
            "PGCONNECT_TIMEOUT",
            "PGSERVICE",
            "PGSERVICEFILE",
            "PGPASSFILE",
            "PGSSLROOTCERT",
            "PGSSLCERT",
            "PGSSLKEY",
            "PGOPTIONS",
        ];
        let mut values = BTreeMap::new();
        let refusable = REFUSED_PARAMETERS.iter().map(|known| &known.variable);
        for key in KEYS.iter().chain(refusable.filter(|name| !name.is_empty())) {
            // An empty one counts as not set, except for libpq with this one.
            if let Ok(value) = std::env::var(key)
                && (!value.is_empty() || *key == "PGCONNECT_TIMEOUT")
            {
                values.insert((*key).to_owned(), value);
            }
        }
        Self {
            values,
            from_process: true,
        }
    }

    /// Builds a snapshot from pairs, for tests and for `doctor`.
    #[must_use]
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Self {
            values: pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            from_process: false,
        }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Refuses a variable that would change every connection and cannot be applied.
    pub(crate) fn refuse_unsupported(&self) -> Result<(), Diagnostic> {
        let none = BTreeMap::new();
        reject_unsupported_parameters(&none, &none, self)?;
        let options = self.get("PGOPTIONS").unwrap_or_default();
        crate::connection::options::ServerOptions::parse(options, "PGOPTIONS").map(|_| ())
    }

    /// Names of the variables that were set, for `doctor`. Values are never shown:
    /// one of them is a password.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }
}

/// Explicit command-line connection arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionArgs {
    /// `--host`
    pub host: Option<String>,
    /// `--port`
    pub port: Option<u16>,
    /// `--dbname`
    pub dbname: Option<String>,
    /// `--username`
    pub username: Option<String>,
    /// `--sslmode`
    pub sslmode: Option<SslMode>,
    /// `--target-session-attrs`
    pub target_session_attrs: Option<TargetSessionAttrs>,
    /// `--environment`
    pub environment: Option<Environment>,
    /// `--read-only`
    pub read_only: bool,
    /// `--auth`: the cloud identity provider that supplies the credential.
    pub auth: Option<String>,
    /// `--statement-timeout`
    pub statement_timeout: Option<Duration>,
    /// `--lock-timeout`
    pub lock_timeout: Option<Duration>,
    /// `--idle-in-transaction-session-timeout`
    pub idle_in_transaction_session_timeout: Option<Duration>,
    /// `--search-path`
    pub search_path: Option<Vec<String>>,
}

/// Copying a password on purpose.
///
/// `SecretString` is not `Clone`, which is the right default: a secret should
/// not be duplicated by habit. Where a second connection genuinely needs the
/// same credential - the object tree's - this says so at the call site.
trait CloneSecret {
    /// A copy of this secret, if there is one.
    fn clone_secret(&self) -> Option<SecretString>;
}

impl CloneSecret for Option<SecretString> {
    fn clone_secret(&self) -> Option<SecretString> {
        self.as_ref().map(|secret| {
            SecretString::from(secrecy::ExposeSecret::expose_secret(secret).to_owned())
        })
    }
}

/// A note about the resolved target that the user should see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolutionNote {
    /// Short subject, for example the parameter name.
    pub subject: String,
    /// What the note says.
    pub message: String,
}

/// Maximum number of candidate endpoints permitted in one resolved target.
pub const MAX_ENDPOINTS: usize = 16;

/// One candidate host and port endpoint in failover order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// TCP host name, IP address, or Unix-domain socket directory.
    pub host: Host,
    /// TCP port, also used to name the socket file.
    pub port: u16,
}

/// A fully resolved connection target.
///
/// Deliberately not `Clone`. A value holding a password should be moved, not
/// copied around by habit; where a second target is genuinely needed, it is
/// built explicitly by [`ConnectionTarget::with_password`], which says in its
/// name what it is doing with the secret.
#[derive(Debug)]
pub struct ConnectionTarget {
    /// Primary (first) endpoint host, synced with `endpoints[0]`.
    pub host: Host,
    /// Primary (first) endpoint port, synced with `endpoints[0]`.
    pub port: u16,
    /// Ordered candidate endpoints for sequential failover.
    pub endpoints: Vec<Endpoint>,
    /// Database name.
    pub database: String,
    /// Role name.
    pub user: String,
    /// Password, when one was supplied. Never logged or displayed.
    pub password: Option<SecretString>,
    /// Requested transport protection.
    pub sslmode: SslMode,
    /// Requested session routing and verification policy.
    pub target_session_attrs: TargetSessionAttrs,
    /// An explicit trust root, replacing the operating system's.
    pub root_cert: Option<std::path::PathBuf>,
    /// A client certificate to present.
    pub client_cert: Option<std::path::PathBuf>,
    /// The key for that certificate.
    pub client_key: Option<std::path::PathBuf>,
    /// Whether `sslcertmode=disable` asked for no client certificate at all. The
    /// PostgreSQL client tools would look for one in the home directory.
    pub withhold_client_cert: bool,
    /// `application_name` reported to the server.
    pub application_name: String,
    /// How long to wait for the connection.
    pub connect_timeout: Duration,
    /// Session `statement_timeout`, when explicitly configured. `Some(Duration::ZERO)` disables it.
    pub statement_timeout: Option<Duration>,
    /// Session `lock_timeout`, when explicitly configured. `Some(Duration::ZERO)` disables it.
    pub lock_timeout: Option<Duration>,
    /// Session `idle_in_transaction_session_timeout`, when explicitly configured. `Some(Duration::ZERO)` disables it.
    pub idle_in_transaction_session_timeout: Option<Duration>,
    /// Explicit session `search_path` schemas applied on startup.
    pub search_path: Option<Vec<String>>,
    /// User-declared classification of this database.
    pub environment: Environment,
    /// Whether the session should be made read-only at the server.
    ///
    /// This is a real control, unlike the advisory statement classification:
    /// the server refuses writes itself.
    pub read_only: bool,
    /// Notes worth showing, such as unsupported non-security parameters.
    pub notes: Vec<ResolutionNote>,
    /// The cloud identity provider that supplies this connection's credential.
    ///
    /// When this is set, the password is a short-lived token obtained by running
    /// a program, and the connection may not proceed without one: see
    /// `connection::cloud`. It is kept on the target rather than discarded after
    /// the fetch so that any path opening a connection can check it was done.
    pub auth: Option<String>,
    /// Resolved password file path for per-endpoint `.pgpass` lookup.
    pub(crate) passfile: Option<PathBuf>,
    /// Whether the password came from an explicit source rather than `.pgpass`.
    pub(crate) explicit_password: bool,
}

/// Safe bounded `statement_timeout` applied to internal object-tree connections.
pub const DEFAULT_OBJECT_TREE_STATEMENT_TIMEOUT: Duration = Duration::from_secs(30);

/// Safe bounded `lock_timeout` applied to internal object-tree connections.
pub const DEFAULT_OBJECT_TREE_LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// Maximum allowed session timeout duration (24 hours).
pub const MAX_TIMEOUT_DURATION: Duration = Duration::from_secs(86_400);

/// Maximum number of schemas permitted in a configured `search_path`.
pub const MAX_SEARCH_PATH_SCHEMAS: usize = 32;

/// Parses a comma-separated PostgreSQL `search_path` list into unquoted schema
/// names (preserving `$user` as `"$user"`). A name without quotes becomes lower
/// case, as in PostgreSQL.
pub fn parse_search_path(raw: &str) -> Result<Vec<String>, String> {
    if raw.trim().is_empty() {
        return Err("search_path cannot be empty".to_owned());
    }
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err("search_path cannot contain NUL or control characters".to_owned());
    }

    let mut segments = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    current.push('"');
                    let _ = chars.next();
                } else {
                    in_quotes = !in_quotes;
                    current.push('"');
                }
            }
            ',' if !in_quotes => {
                segments.push(std::mem::take(&mut current));
            }
            other => current.push(other),
        }
    }
    if in_quotes {
        return Err("search_path has an unclosed double quote".to_owned());
    }
    segments.push(current);

    if segments.len() > MAX_SEARCH_PATH_SCHEMAS {
        return Err(format!(
            "search_path lists {} schemas (maximum is {MAX_SEARCH_PATH_SCHEMAS})",
            segments.len()
        ));
    }

    let mut schemas = Vec::with_capacity(segments.len());
    for segment in segments {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            return Err("search_path contains an empty schema entry".to_owned());
        }
        let normalized = if trimmed.starts_with('"') || trimmed.ends_with('"') {
            let Some(inner) = trimmed
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
            else {
                return Err(format!(
                    "invalid quoted schema name {trimmed:?} in search_path"
                ));
            };
            // Ensure no unescaped internal quotes remain.
            let mut out = String::with_capacity(inner.len());
            let mut inner_chars = inner.chars().peekable();
            while let Some(ch) = inner_chars.next() {
                if ch == '"' {
                    if inner_chars.peek() == Some(&'"') {
                        out.push('"');
                        let _ = inner_chars.next();
                    } else {
                        return Err(format!(
                            "invalid quoted schema name {trimmed:?} in search_path"
                        ));
                    }
                } else {
                    out.push(ch);
                }
            }
            if out.trim().is_empty() {
                return Err("search_path contains an empty quoted schema name".to_owned());
            }
            out
        } else {
            trimmed.to_ascii_lowercase()
        };
        schemas.push(normalized);
    }

    Ok(schemas)
}

/// Formats a validated `search_path` schema list into a safe `SET search_path`
/// statement using [`crate::query::identifiers::quote_identifier`].
#[must_use]
pub fn format_set_search_path_sql(schemas: &[String]) -> String {
    let quoted: Vec<String> = schemas
        .iter()
        .map(|schema| crate::query::identifiers::quote_identifier(schema))
        .collect();
    format!("SET search_path TO {}", quoted.join(", "))
}

/// The connect timeout that never ends a connection attempt.
pub const NO_CONNECT_LIMIT: Duration = Duration::MAX;

/// Reads `connect_timeout` as libpq does: a whole number of seconds, where zero
/// or less means no limit.
fn parse_connect_timeout(input: &str) -> Result<Duration, Diagnostic> {
    let seconds: i32 = input.trim().parse().map_err(|_| {
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("invalid connect_timeout {input:?}"),
            "resolving the connection target",
        )
        .likely_cause("connect_timeout, or PGCONNECT_TIMEOUT, is a whole number of seconds")
        .next_action("use a number such as 10, or 0 to wait without a limit")
    })?;
    Ok(u64::try_from(seconds).map_or(NO_CONNECT_LIMIT, connect_limit))
}

/// The limit for `seconds`, where zero is none.
const fn connect_limit(seconds: u64) -> Duration {
    if seconds == 0 {
        NO_CONNECT_LIMIT
    } else {
        Duration::from_secs(seconds)
    }
}

/// Parses a human-entered timeout duration (`0`/`0ms`/`0s`, integer seconds, or `ms`/`s`/`m`/`h`).
pub fn parse_timeout_duration(input: &str) -> Result<Duration, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(
            "timeout cannot be empty; use 0 to disable, integer seconds, or a suffix like 500ms, 30s, 5m, 1h"
                .to_owned(),
        );
    }
    if trimmed.starts_with('-') {
        return Err("timeout cannot be negative".to_owned());
    }
    let lower = trimmed.to_ascii_lowercase();
    let (digits, multiplier_ms) = if let Some(rest) = lower.strip_suffix("ms") {
        (rest, 1u64)
    } else if let Some(rest) = lower.strip_suffix('s') {
        (rest, 1_000u64)
    } else if let Some(rest) = lower.strip_suffix('m') {
        (rest, 60_000u64)
    } else if let Some(rest) = lower.strip_suffix('h') {
        (rest, 3_600_000u64)
    } else {
        (lower.as_str(), 1_000u64)
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "invalid timeout {input:?}; expected 0, integer seconds, or a value ending in ms, s, m, or h (for example 500ms, 30s, 5m, 1h)"
        ));
    }
    let value = digits
        .parse::<u64>()
        .map_err(|_| format!("timeout {input:?} is out of range; maximum is 24h (86400s)"))?;
    if value == 0 {
        return Ok(Duration::ZERO);
    }
    let max_ms = u64::try_from(MAX_TIMEOUT_DURATION.as_millis()).unwrap_or(u64::MAX);
    let total_ms = value
        .checked_mul(multiplier_ms)
        .filter(|&ms| ms <= max_ms)
        .ok_or_else(|| format!("timeout {input:?} exceeds maximum of 24h (86400s)"))?;
    Ok(Duration::from_millis(total_ms))
}

/// Formats a timeout duration concisely for diagnostics and UI surfaces.
#[must_use]
pub fn format_timeout_duration(d: Duration) -> String {
    if d.is_zero() {
        return "disabled".to_owned();
    }
    let millis = d.as_millis();
    if !millis.is_multiple_of(1_000) {
        format!("{millis}ms")
    } else {
        let secs = d.as_secs();
        if secs.is_multiple_of(3_600) {
            format!("{}h", secs / 3_600)
        } else if secs.is_multiple_of(60) {
            format!("{}m", secs / 60)
        } else {
            format!("{secs}s")
        }
    }
}

/// Interactive PostgreSQL session timeout setting adjustable mid-session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionTimeoutKind {
    /// Per-statement execution timeout (`statement_timeout`).
    Statement,
    /// Per-lock acquisition wait limit (`lock_timeout`).
    Lock,
    /// Idle-in-transaction abort timeout (`idle_in_transaction_session_timeout`).
    IdleInTransaction,
}

impl SessionTimeoutKind {
    /// PostgreSQL GUC setting name.
    #[must_use]
    pub const fn setting_name(self) -> &'static str {
        match self {
            Self::Statement => "statement_timeout",
            Self::Lock => "lock_timeout",
            Self::IdleInTransaction => "idle_in_transaction_session_timeout",
        }
    }

    /// Formats a bounded `SET <setting> = <ms>` SQL statement after capping at
    /// [`MAX_TIMEOUT_DURATION`].
    #[must_use]
    pub fn format_set_sql(self, duration: Duration) -> String {
        let clamped_ms = duration.as_millis().min(MAX_TIMEOUT_DURATION.as_millis());
        format!("SET {} = {clamped_ms}", self.setting_name())
    }
}

/// Formats an optional duration for editable prompt prefill (`0` when unset or zero).
#[must_use]
pub fn format_timeout_input(duration: Option<Duration>) -> String {
    match duration {
        Some(d) if !d.is_zero() => format_timeout_duration(d),
        _ => "0".to_owned(),
    }
}

/// Formats `SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY | READ WRITE`.
#[must_use]
pub const fn format_set_read_only_sql(read_only: bool) -> &'static str {
    if read_only {
        "SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY"
    } else {
        "SET SESSION CHARACTERISTICS AS TRANSACTION READ WRITE"
    }
}

/// Maximum byte length allowed for interactive PostgreSQL `TimeZone` inputs.
pub const MAX_TIMEZONE_BYTES: usize = 128;

/// Maximum byte length allowed for PostgreSQL `application_name` (`NAMEDATALEN - 1`).
pub const MAX_APPLICATION_NAME_BYTES: usize = 63;

/// Parses and validates an interactive PostgreSQL `TimeZone` input.
///
/// Empty input or ASCII case-insensitive `"default"` / `"reset"` returns
/// `Ok(None)` so the runtime runs `RESET TimeZone`. Valid IANA/POSIX names allow
/// `[A-Za-z0-9/_+:\-. ]` within [`MAX_TIMEZONE_BYTES`].
pub fn parse_timezone_input(raw: &str) -> Result<Option<String>, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    if trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err("time zone cannot contain NUL or control characters");
    }
    if trimmed.len() > MAX_TIMEZONE_BYTES {
        return Err("time zone exceeds 128-byte limit");
    }
    if !trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'+' | b'-' | b':' | b'.' | b' ')
    }) {
        return Err("invalid characters in time zone name (expected e.g. UTC or America/New_York)");
    }
    Ok(Some(trimmed.to_owned()))
}

/// Validates an interactive PostgreSQL `application_name` input.
///
/// Empty input or ASCII case-insensitive `"default"` / `"reset"` returns
/// `Ok(None)` so the runtime runs `RESET application_name`. Non-reset values must
/// be printable ASCII within [`MAX_APPLICATION_NAME_BYTES`] (63 bytes).
pub fn validate_application_name_input(raw: &str) -> Result<Option<String>, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    if trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err("application_name cannot contain NUL or control characters");
    }
    if trimmed.len() > MAX_APPLICATION_NAME_BYTES {
        return Err("application_name exceeds PostgreSQL's 63-byte printable ASCII limit");
    }
    if !trimmed.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return Err("application_name must contain only printable ASCII characters");
    }
    Ok(Some(trimmed.to_owned()))
}

/// Maximum byte length allowed for PostgreSQL role identifiers (`NAMEDATALEN - 1`).
pub const MAX_ROLE_NAME_BYTES: usize = 63;

/// Minimum allowed interactive PostgreSQL `work_mem` in kibibytes (`64kB`).
pub const MIN_WORK_MEM_KB: u64 = 64;

/// Maximum allowed interactive PostgreSQL `work_mem` in kibibytes (`16GB`).
pub const MAX_WORK_MEM_KB: u64 = 16 * 1024 * 1024;

/// Parses and validates an interactive PostgreSQL `SET ROLE` input.
///
/// Empty input or ASCII case-insensitive `"none"` / `"default"` / `"reset"`
/// returns `Ok(None)` so the runtime runs `RESET ROLE`.
pub fn parse_role_name_input(raw: &str) -> Result<Option<String>, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    if trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err("role name cannot contain NUL or control characters");
    }
    if trimmed.len() > MAX_ROLE_NAME_BYTES {
        return Err("role name exceeds PostgreSQL's 63-byte identifier limit");
    }
    Ok(Some(trimmed.to_owned()))
}

/// Parses and validates an interactive PostgreSQL `work_mem` memory budget.
///
/// Empty input or ASCII case-insensitive `"default"` / `"reset"` returns
/// `Ok(None)` so the runtime runs `RESET work_mem`. Bare integers default to
/// `kB`; explicit `kB`, `MB`, and `GB` suffixes are normalized within
/// [`MIN_WORK_MEM_KB`]..=[`MAX_WORK_MEM_KB`] (`64kB`..=`16GB`).
pub fn parse_work_mem_input(raw: &str) -> Result<Option<String>, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    if trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err("work_mem cannot contain NUL or control characters");
    }
    let digit_end = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let digits = &trimmed[..digit_end];
    if digits.is_empty() {
        return Err("work_mem must start with a positive integer (e.g. 64MB, 256MB, 1GB)");
    }
    let unit = trimmed[digit_end..].trim();
    let multiplier = if unit.is_empty() || unit.eq_ignore_ascii_case("kb") {
        1u64
    } else if unit.eq_ignore_ascii_case("mb") {
        1024u64
    } else if unit.eq_ignore_ascii_case("gb") {
        1024u64 * 1024u64
    } else {
        return Err("work_mem must use kB, MB, or GB units (e.g. 64MB, 256MB, 1GB)");
    };
    let value = digits
        .parse::<u64>()
        .map_err(|_| "work_mem exceeds interactive 16GB cap")?;
    let kb = value
        .checked_mul(multiplier)
        .ok_or("work_mem exceeds interactive 16GB cap")?;
    if kb < MIN_WORK_MEM_KB {
        return Err("work_mem must be at least 64kB");
    }
    if kb > MAX_WORK_MEM_KB {
        return Err("work_mem exceeds interactive 16GB cap");
    }
    let normalized = if kb.is_multiple_of(1024 * 1024) {
        format!("{}GB", kb / (1024 * 1024))
    } else if kb.is_multiple_of(1024) {
        format!("{}MB", kb / 1024)
    } else {
        format!("{kb}kB")
    };
    Ok(Some(normalized))
}

/// Interactive cap for PostgreSQL `max_parallel_workers_per_gather`.
pub const MAX_PARALLEL_WORKERS_PER_GATHER: u32 = 64;

/// Minimum allowed PostgreSQL `random_page_cost` for interactive tuning.
pub const MIN_RANDOM_PAGE_COST: f64 = 0.1;

/// Maximum allowed PostgreSQL `random_page_cost` for interactive tuning.
pub const MAX_RANDOM_PAGE_COST: f64 = 100.0;

/// Minimum allowed PostgreSQL `seq_page_cost` for interactive tuning.
pub const MIN_SEQ_PAGE_COST: f64 = 0.1;

/// Maximum allowed PostgreSQL `seq_page_cost` for interactive tuning.
pub const MAX_SEQ_PAGE_COST: f64 = 100.0;

/// Minimum allowed PostgreSQL `maintenance_work_mem` in kibibytes (`1MB`).
pub const MIN_MAINTENANCE_WORK_MEM_KB: u64 = 1024;

/// Maximum allowed PostgreSQL `maintenance_work_mem` in kibibytes (`64GB`).
pub const MAX_MAINTENANCE_WORK_MEM_KB: u64 = 64 * 1024 * 1024;

/// Minimum allowed PostgreSQL `effective_cache_size` in kibibytes (`1MB`).
pub const MIN_EFFECTIVE_CACHE_SIZE_KB: u64 = 1024;

/// Maximum allowed PostgreSQL `effective_cache_size` in kibibytes (`1024GB`).
pub const MAX_EFFECTIVE_CACHE_SIZE_KB: u64 = 1024 * 1024 * 1024;

/// Minimum allowed PostgreSQL `join_collapse_limit` for interactive tuning.
pub const MIN_JOIN_COLLAPSE_LIMIT: u32 = 1;

/// Maximum allowed PostgreSQL `join_collapse_limit` for interactive tuning.
pub const MAX_JOIN_COLLAPSE_LIMIT: u32 = 1000;

/// Minimum allowed PostgreSQL `from_collapse_limit` for interactive tuning.
pub const MIN_FROM_COLLAPSE_LIMIT: u32 = 1;

/// Maximum allowed PostgreSQL `from_collapse_limit` for interactive tuning.
pub const MAX_FROM_COLLAPSE_LIMIT: u32 = 1000;

/// Minimum allowed PostgreSQL `geqo_threshold` for interactive tuning.
pub const MIN_GEQO_THRESHOLD: u32 = 2;

/// Maximum allowed PostgreSQL `geqo_threshold` for interactive tuning.
pub const MAX_GEQO_THRESHOLD: u32 = 1000;

/// Minimum allowed PostgreSQL `default_statistics_target` for interactive tuning.
pub const MIN_DEFAULT_STATISTICS_TARGET: u32 = 1;

/// Maximum allowed PostgreSQL `default_statistics_target` for interactive tuning.
pub const MAX_DEFAULT_STATISTICS_TARGET: u32 = 10_000;

/// Maximum allowed PostgreSQL `max_parallel_maintenance_workers` for interactive tuning.
pub const MAX_PARALLEL_MAINTENANCE_WORKERS: u32 = 1024;

/// Maximum allowed PostgreSQL `effective_io_concurrency` for interactive tuning.
pub const MAX_EFFECTIVE_IO_CONCURRENCY: u32 = 1000;

/// Minimum allowed PostgreSQL `vacuum_cost_delay` in milliseconds.
pub const MIN_VACUUM_COST_DELAY_MS: f64 = 0.0;

/// Maximum allowed PostgreSQL `vacuum_cost_delay` in milliseconds.
pub const MAX_VACUUM_COST_DELAY_MS: f64 = 100.0;

/// Minimum allowed PostgreSQL `hash_mem_multiplier` for interactive tuning.
pub const MIN_HASH_MEM_MULTIPLIER: f64 = 1.0;

/// Maximum allowed PostgreSQL `hash_mem_multiplier` for interactive tuning.
pub const MAX_HASH_MEM_MULTIPLIER: f64 = 1000.0;

/// Minimum allowed PostgreSQL `cpu_tuple_cost` for interactive tuning.
pub const MIN_CPU_TUPLE_COST: f64 = 0.0;

/// Maximum allowed PostgreSQL `cpu_tuple_cost` for interactive tuning.
pub const MAX_CPU_TUPLE_COST: f64 = 100.0;

/// Minimum allowed PostgreSQL `parallel_setup_cost` for interactive tuning.
pub const MIN_PARALLEL_SETUP_COST: f64 = 0.0;

/// Maximum allowed PostgreSQL `parallel_setup_cost` for interactive tuning.
pub const MAX_PARALLEL_SETUP_COST: f64 = 1_000_000.0;

/// Minimum allowed PostgreSQL `parallel_tuple_cost` for interactive tuning.
pub const MIN_PARALLEL_TUPLE_COST: f64 = 0.0;

/// Maximum allowed PostgreSQL `parallel_tuple_cost` for interactive tuning.
pub const MAX_PARALLEL_TUPLE_COST: f64 = 100.0;

/// Minimum allowed PostgreSQL `jit_above_cost` (`-1` disables JIT).
pub const MIN_JIT_ABOVE_COST: f64 = -1.0;

/// Maximum allowed PostgreSQL `jit_above_cost` for interactive tuning.
pub const MAX_JIT_ABOVE_COST: f64 = 10_000_000.0;

/// Minimum allowed PostgreSQL `cpu_index_tuple_cost` for interactive tuning.
pub const MIN_CPU_INDEX_TUPLE_COST: f64 = 0.0;

/// Maximum allowed PostgreSQL `cpu_index_tuple_cost` for interactive tuning.
pub const MAX_CPU_INDEX_TUPLE_COST: f64 = 100.0;

/// Minimum allowed PostgreSQL `cpu_operator_cost` for interactive tuning.
pub const MIN_CPU_OPERATOR_COST: f64 = 0.0;

/// Maximum allowed PostgreSQL `cpu_operator_cost` for interactive tuning.
pub const MAX_CPU_OPERATOR_COST: f64 = 100.0;

/// Minimum allowed PostgreSQL `jit_inline_above_cost` (`-1` disables JIT inlining).
pub const MIN_JIT_INLINE_ABOVE_COST: f64 = -1.0;

/// Maximum allowed PostgreSQL `jit_inline_above_cost` for interactive tuning.
pub const MAX_JIT_INLINE_ABOVE_COST: f64 = 10_000_000.0;

/// Minimum allowed PostgreSQL `jit_optimize_above_cost` (`-1` disables JIT optimization).
pub const MIN_JIT_OPTIMIZE_ABOVE_COST: f64 = -1.0;

/// Maximum allowed PostgreSQL `jit_optimize_above_cost` for interactive tuning.
pub const MAX_JIT_OPTIMIZE_ABOVE_COST: f64 = 10_000_000.0;

/// Minimum non-zero PostgreSQL `min_parallel_table_scan_size` in kibibytes (`8kB`).
pub const MIN_PARALLEL_TABLE_SCAN_SIZE_KB: u64 = 8;

/// Maximum allowed PostgreSQL `min_parallel_table_scan_size` in kibibytes (`64GB`).
pub const MAX_PARALLEL_TABLE_SCAN_SIZE_KB: u64 = 64 * 1024 * 1024;

/// Minimum non-zero PostgreSQL `min_parallel_index_scan_size` in kibibytes (`8kB`).
pub const MIN_PARALLEL_INDEX_SCAN_SIZE_KB: u64 = 8;

/// Maximum allowed PostgreSQL `min_parallel_index_scan_size` in kibibytes (`64GB`).
pub const MAX_PARALLEL_INDEX_SCAN_SIZE_KB: u64 = 64 * 1024 * 1024;

/// Minimum allowed PostgreSQL `cursor_tuple_fraction` for interactive tuning.
pub const MIN_CURSOR_TUPLE_FRACTION: f64 = 0.0;

/// Maximum allowed PostgreSQL `cursor_tuple_fraction` for interactive tuning.
pub const MAX_CURSOR_TUPLE_FRACTION: f64 = 1.0;

/// Minimum allowed PostgreSQL `geqo_effort` for interactive tuning.
pub const MIN_GEQO_EFFORT: u32 = 1;

/// Maximum allowed PostgreSQL `geqo_effort` for interactive tuning.
pub const MAX_GEQO_EFFORT: u32 = 10;

/// Minimum allowed PostgreSQL `geqo_selection_bias` for interactive tuning.
pub const MIN_GEQO_SELECTION_BIAS: f64 = 1.5;

/// Maximum allowed PostgreSQL `geqo_selection_bias` for interactive tuning.
pub const MAX_GEQO_SELECTION_BIAS: f64 = 2.0;

/// Minimum allowed PostgreSQL `geqo_seed` for interactive tuning.
pub const MIN_GEQO_SEED: f64 = 0.0;

/// Maximum allowed PostgreSQL `geqo_seed` for interactive tuning.
pub const MAX_GEQO_SEED: f64 = 1.0;

/// Minimum allowed PostgreSQL `extra_float_digits` for interactive tuning.
pub const MIN_EXTRA_FLOAT_DIGITS: i32 = -15;

/// Maximum allowed PostgreSQL `extra_float_digits` for interactive tuning.
pub const MAX_EXTRA_FLOAT_DIGITS: i32 = 3;

/// PostgreSQL session planner diagnostic GUC configurable at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPlannerGuc {
    /// Session `jit` (`on`/`off`).
    Jit,
    /// Session `enable_seqscan` (`on`/`off`).
    EnableSeqscan,
    /// Session `enable_indexscan` (`on`/`off`).
    EnableIndexscan,
    /// Session `enable_indexonlyscan` (`on`/`off`).
    EnableIndexonlyscan,
    /// Session `enable_bitmapscan` (`on`/`off`).
    EnableBitmapscan,
    /// Session `enable_sort` (`on`/`off`).
    EnableSort,
    /// Session `enable_hashagg` (`on`/`off`).
    EnableHashagg,
    /// Session `enable_hashjoin` (`on`/`off`).
    EnableHashjoin,
    /// Session `enable_nestloop` (`on`/`off`).
    EnableNestloop,
    /// Session `enable_mergejoin` (`on`/`off`).
    EnableMergejoin,
    /// Session `enable_material` (`on`/`off`).
    EnableMaterial,
    /// Session `enable_memoize` (`on`/`off`).
    EnableMemoize,
    /// Session `enable_incremental_sort` (`on`/`off`).
    EnableIncrementalSort,
    /// Session `enable_gathermerge` (`on`/`off`).
    EnableGathermerge,
    /// Session `enable_parallel_hash` (`on`/`off`).
    EnableParallelHash,
    /// Session `enable_partition_pruning` (`on`/`off`).
    EnablePartitionPruning,
    /// Session `enable_parallel_append` (`on`/`off`).
    EnableParallelAppend,
    /// Session `enable_partitionwise_join` (`on`/`off`).
    EnablePartitionwiseJoin,
    /// Session `enable_partitionwise_aggregate` (`on`/`off`).
    EnablePartitionwiseAggregate,
    /// Session `max_parallel_workers_per_gather` (`0..=64`).
    ParallelWorkers,
    /// Session `join_collapse_limit` (`1..=1000`).
    JoinCollapseLimit,
    /// Session `from_collapse_limit` (`1..=1000`).
    FromCollapseLimit,
    /// Session `geqo_threshold` (`2..=1000`).
    GeqoThreshold,
    /// Session `enable_tidscan` (`on`/`off`).
    EnableTidscan,
    /// Session `enable_async_append` (`on`/`off`).
    EnableAsyncAppend,
    /// Session `geqo` (`on`/`off`).
    Geqo,
    /// Session `default_statistics_target` (`1..=10000`).
    DefaultStatisticsTarget,
    /// Session `seq_page_cost` (`0.1..=100.0`).
    SeqPageCost,
    /// Session `random_page_cost` (`0.1..=100.0`).
    RandomPageCost,
    /// Session `maintenance_work_mem` (`1MB..=64GB`).
    MaintenanceWorkMem,
    /// Session `effective_cache_size` (`1MB..=1024GB`).
    EffectiveCacheSize,
    /// Session `plan_cache_mode` (`auto`/`force_generic_plan`/`force_custom_plan`).
    PlanCacheMode,
    /// Session `constraint_exclusion` (`partition`/`on`/`off`).
    ConstraintExclusion,
    /// Session `parallel_leader_participation` (`on`/`off`).
    ParallelLeaderParticipation,
    /// Session `hash_mem_multiplier` (`1.0..=1000.0`).
    HashMemMultiplier,
    /// Session `cpu_tuple_cost` (`0.0..=100.0`).
    CpuTupleCost,
    /// Session `parallel_setup_cost` (`0.0..=1000000.0`).
    ParallelSetupCost,
    /// Session `parallel_tuple_cost` (`0.0..=100.0`).
    ParallelTupleCost,
    /// Session `jit_above_cost` (`-1` or `0.0..=10000000.0`).
    JitAboveCost,
    /// Session `cpu_index_tuple_cost` (`0.0..=100.0`).
    CpuIndexTupleCost,
    /// Session `cpu_operator_cost` (`0.0..=100.0`).
    CpuOperatorCost,
    /// Session `jit_inline_above_cost` (`-1` or `0.0..=10000000.0`).
    JitInlineAboveCost,
    /// Session `jit_optimize_above_cost` (`-1` or `0.0..=10000000.0`).
    JitOptimizeAboveCost,
    /// Session `min_parallel_table_scan_size` (`0` or `8kB..=64GB`).
    MinParallelTableScanSize,
    /// Session `min_parallel_index_scan_size` (`0` or `8kB..=64GB`).
    MinParallelIndexScanSize,
    /// Session `cursor_tuple_fraction` (`0.0..=1.0`).
    CursorTupleFraction,
    /// Session `geqo_effort` (`1..=10`).
    GeqoEffort,
    /// Session `jit_expressions` (`on`/`off`).
    JitExpressions,
    /// Session `jit_tuple_deforming` (`on`/`off`).
    JitTupleDeforming,
    /// Session `geqo_selection_bias` (`1.5..=2.0`).
    GeqoSelectionBias,
    /// Session `geqo_seed` (`0.0..=1.0`).
    GeqoSeed,
    /// Session `synchronous_commit` (`on`/`off`/`local`/`remote_write`/`remote_apply`).
    SynchronousCommit,
    /// Session `bytea_output` (`hex`/`escape`).
    ByteaOutput,
    /// Session `intervalstyle` (`postgres`/`postgres_verbose`/`sql_standard`/`iso_8601`).
    IntervalStyle,
    /// Session `extra_float_digits` (`-15..=3`).
    ExtraFloatDigits,
    /// Session `client_min_messages` (`debug5`..`debug1`/`log`/`notice`/`warning`/`error`).
    ClientMinMessages,
    /// Session `quote_all_identifiers` (`on`/`off`).
    QuoteAllIdentifiers,
    /// Session `check_function_bodies` (`on`/`off`).
    CheckFunctionBodies,
    /// Session `row_security` (`on`/`off`).
    RowSecurity,
    /// Session `DateStyle` input order; output stays ISO.
    DateStyle,
    /// Session `max_parallel_maintenance_workers` (`0..=1024`).
    ParallelMaintenanceWorkers,
    /// Session `effective_io_concurrency` (`0..=1000`).
    EffectiveIoConcurrency,
    /// Session `vacuum_cost_delay` (`0..=100` milliseconds).
    VacuumCostDelay,
}

impl SessionPlannerGuc {
    /// Canonical PostgreSQL GUC identifier.
    #[must_use]
    pub const fn guc_name(self) -> &'static str {
        match self {
            Self::Jit => "jit",
            Self::EnableSeqscan => "enable_seqscan",
            Self::EnableIndexscan => "enable_indexscan",
            Self::EnableIndexonlyscan => "enable_indexonlyscan",
            Self::EnableBitmapscan => "enable_bitmapscan",
            Self::EnableSort => "enable_sort",
            Self::EnableHashagg => "enable_hashagg",
            Self::EnableHashjoin => "enable_hashjoin",
            Self::EnableNestloop => "enable_nestloop",
            Self::EnableMergejoin => "enable_mergejoin",
            Self::EnableMaterial => "enable_material",
            Self::EnableMemoize => "enable_memoize",
            Self::EnableIncrementalSort => "enable_incremental_sort",
            Self::EnableGathermerge => "enable_gathermerge",
            Self::EnableParallelHash => "enable_parallel_hash",
            Self::EnablePartitionPruning => "enable_partition_pruning",
            Self::EnableParallelAppend => "enable_parallel_append",
            Self::EnablePartitionwiseJoin => "enable_partitionwise_join",
            Self::EnablePartitionwiseAggregate => "enable_partitionwise_aggregate",
            Self::ParallelWorkers => "max_parallel_workers_per_gather",
            Self::JoinCollapseLimit => "join_collapse_limit",
            Self::FromCollapseLimit => "from_collapse_limit",
            Self::GeqoThreshold => "geqo_threshold",
            Self::EnableTidscan => "enable_tidscan",
            Self::EnableAsyncAppend => "enable_async_append",
            Self::Geqo => "geqo",
            Self::DefaultStatisticsTarget => "default_statistics_target",
            Self::SeqPageCost => "seq_page_cost",
            Self::RandomPageCost => "random_page_cost",
            Self::MaintenanceWorkMem => "maintenance_work_mem",
            Self::EffectiveCacheSize => "effective_cache_size",
            Self::PlanCacheMode => "plan_cache_mode",
            Self::ConstraintExclusion => "constraint_exclusion",
            Self::ParallelLeaderParticipation => "parallel_leader_participation",
            Self::HashMemMultiplier => "hash_mem_multiplier",
            Self::CpuTupleCost => "cpu_tuple_cost",
            Self::ParallelSetupCost => "parallel_setup_cost",
            Self::ParallelTupleCost => "parallel_tuple_cost",
            Self::JitAboveCost => "jit_above_cost",
            Self::CpuIndexTupleCost => "cpu_index_tuple_cost",
            Self::CpuOperatorCost => "cpu_operator_cost",
            Self::JitInlineAboveCost => "jit_inline_above_cost",
            Self::JitOptimizeAboveCost => "jit_optimize_above_cost",
            Self::MinParallelTableScanSize => "min_parallel_table_scan_size",
            Self::MinParallelIndexScanSize => "min_parallel_index_scan_size",
            Self::CursorTupleFraction => "cursor_tuple_fraction",
            Self::GeqoEffort => "geqo_effort",
            Self::JitExpressions => "jit_expressions",
            Self::JitTupleDeforming => "jit_tuple_deforming",
            Self::GeqoSelectionBias => "geqo_selection_bias",
            Self::GeqoSeed => "geqo_seed",
            Self::SynchronousCommit => "synchronous_commit",
            Self::ByteaOutput => "bytea_output",
            Self::IntervalStyle => "intervalstyle",
            Self::ExtraFloatDigits => "extra_float_digits",
            Self::ClientMinMessages => "client_min_messages",
            Self::QuoteAllIdentifiers => "quote_all_identifiers",
            Self::CheckFunctionBodies => "check_function_bodies",
            Self::RowSecurity => "row_security",
            Self::DateStyle => "DateStyle",
            Self::ParallelMaintenanceWorkers => "max_parallel_maintenance_workers",
            Self::EffectiveIoConcurrency => "effective_io_concurrency",
            Self::VacuumCostDelay => "vacuum_cost_delay",
        }
    }

    /// Display label in Connection details and notices.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Jit => "JIT",
            Self::EnableSeqscan => "enable_seqscan",
            Self::EnableIndexscan => "enable_indexscan",
            Self::EnableIndexonlyscan => "enable_indexonlyscan",
            Self::EnableBitmapscan => "enable_bitmapscan",
            Self::EnableSort => "enable_sort",
            Self::EnableHashagg => "enable_hashagg",
            Self::EnableHashjoin => "enable_hashjoin",
            Self::EnableNestloop => "enable_nestloop",
            Self::EnableMergejoin => "enable_mergejoin",
            Self::EnableMaterial => "enable_material",
            Self::EnableMemoize => "enable_memoize",
            Self::EnableIncrementalSort => "enable_incremental_sort",
            Self::EnableGathermerge => "enable_gathermerge",
            Self::EnableParallelHash => "enable_parallel_hash",
            Self::EnablePartitionPruning => "enable_partition_pruning",
            Self::EnableParallelAppend => "enable_parallel_append",
            Self::EnablePartitionwiseJoin => "enable_partitionwise_join",
            Self::EnablePartitionwiseAggregate => "enable_partitionwise_aggregate",
            Self::ParallelWorkers => "max_parallel_workers_per_gather",
            Self::JoinCollapseLimit => "join_collapse_limit",
            Self::FromCollapseLimit => "from_collapse_limit",
            Self::GeqoThreshold => "geqo_threshold",
            Self::EnableTidscan => "enable_tidscan",
            Self::EnableAsyncAppend => "enable_async_append",
            Self::Geqo => "geqo",
            Self::DefaultStatisticsTarget => "default_statistics_target",
            Self::SeqPageCost => "seq_page_cost",
            Self::RandomPageCost => "random_page_cost",
            Self::MaintenanceWorkMem => "maintenance_work_mem",
            Self::EffectiveCacheSize => "effective_cache_size",
            Self::PlanCacheMode => "plan_cache_mode",
            Self::ConstraintExclusion => "constraint_exclusion",
            Self::ParallelLeaderParticipation => "parallel_leader_participation",
            Self::HashMemMultiplier => "hash_mem_multiplier",
            Self::CpuTupleCost => "cpu_tuple_cost",
            Self::ParallelSetupCost => "parallel_setup_cost",
            Self::ParallelTupleCost => "parallel_tuple_cost",
            Self::JitAboveCost => "jit_above_cost",
            Self::CpuIndexTupleCost => "cpu_index_tuple_cost",
            Self::CpuOperatorCost => "cpu_operator_cost",
            Self::JitInlineAboveCost => "jit_inline_above_cost",
            Self::JitOptimizeAboveCost => "jit_optimize_above_cost",
            Self::MinParallelTableScanSize => "min_parallel_table_scan_size",
            Self::MinParallelIndexScanSize => "min_parallel_index_scan_size",
            Self::CursorTupleFraction => "cursor_tuple_fraction",
            Self::GeqoEffort => "geqo_effort",
            Self::JitExpressions => "jit_expressions",
            Self::JitTupleDeforming => "jit_tuple_deforming",
            Self::GeqoSelectionBias => "geqo_selection_bias",
            Self::GeqoSeed => "geqo_seed",
            Self::SynchronousCommit => "synchronous_commit",
            Self::ByteaOutput => "bytea_output",
            Self::IntervalStyle => "intervalstyle",
            Self::ExtraFloatDigits => "extra_float_digits",
            Self::ClientMinMessages => "client_min_messages",
            Self::QuoteAllIdentifiers => "quote_all_identifiers",
            Self::CheckFunctionBodies => "check_function_bodies",
            Self::RowSecurity => "row_security",
            Self::DateStyle => "DateStyle",
            Self::ParallelMaintenanceWorkers => "max_parallel_maintenance_workers",
            Self::EffectiveIoConcurrency => "effective_io_concurrency",
            Self::VacuumCostDelay => "vacuum_cost_delay",
        }
    }

    /// Prompt field prefix shown inside `NamePrompt`.
    #[must_use]
    pub const fn prompt_label(self) -> &'static str {
        match self {
            Self::Jit => "JIT: ",
            Self::EnableSeqscan => "Seq scan: ",
            Self::EnableIndexscan => "Index scan: ",
            Self::EnableIndexonlyscan => "Index-only scan: ",
            Self::EnableBitmapscan => "Bitmap scan: ",
            Self::EnableSort => "Sort: ",
            Self::EnableHashagg => "Hash agg: ",
            Self::EnableHashjoin => "Hash join: ",
            Self::EnableNestloop => "Nested loop: ",
            Self::EnableMergejoin => "Merge join: ",
            Self::EnableMaterial => "Materialize: ",
            Self::EnableMemoize => "Memoize: ",
            Self::EnableIncrementalSort => "Incremental sort: ",
            Self::EnableGathermerge => "Gather merge: ",
            Self::EnableParallelHash => "Parallel hash: ",
            Self::EnablePartitionPruning => "Partition pruning: ",
            Self::EnableParallelAppend => "Parallel append: ",
            Self::EnablePartitionwiseJoin => "Partitionwise join: ",
            Self::EnablePartitionwiseAggregate => "Partitionwise agg: ",
            Self::ParallelWorkers => "Parallel workers: ",
            Self::JoinCollapseLimit => "Join collapse: ",
            Self::FromCollapseLimit => "From collapse: ",
            Self::GeqoThreshold => "GEQO threshold: ",
            Self::EnableTidscan => "TID scan: ",
            Self::EnableAsyncAppend => "Async append: ",
            Self::Geqo => "GEQO: ",
            Self::DefaultStatisticsTarget => "Stats target: ",
            Self::SeqPageCost => "Seq page cost: ",
            Self::RandomPageCost => "Random page cost: ",
            Self::MaintenanceWorkMem => "Maint work_mem: ",
            Self::EffectiveCacheSize => "Effective cache: ",
            Self::PlanCacheMode => "Plan cache mode: ",
            Self::ConstraintExclusion => "Constraint exclusion: ",
            Self::ParallelLeaderParticipation => "Parallel leader: ",
            Self::HashMemMultiplier => "Hash mem mult: ",
            Self::CpuTupleCost => "CPU tuple cost: ",
            Self::ParallelSetupCost => "Parallel setup cost: ",
            Self::ParallelTupleCost => "Parallel tuple cost: ",
            Self::JitAboveCost => "JIT above cost: ",
            Self::CpuIndexTupleCost => "CPU index tuple cost: ",
            Self::CpuOperatorCost => "CPU operator cost: ",
            Self::JitInlineAboveCost => "JIT inline above cost: ",
            Self::JitOptimizeAboveCost => "JIT optimize above cost: ",
            Self::MinParallelTableScanSize => "Min par table scan: ",
            Self::MinParallelIndexScanSize => "Min par index scan: ",
            Self::CursorTupleFraction => "Cursor tuple fraction: ",
            Self::GeqoEffort => "GEQO effort: ",
            Self::JitExpressions => "JIT expressions: ",
            Self::JitTupleDeforming => "JIT tuple deform: ",
            Self::GeqoSelectionBias => "GEQO selection bias: ",
            Self::GeqoSeed => "GEQO seed: ",
            Self::SynchronousCommit => "Sync commit: ",
            Self::ByteaOutput => "Bytea output: ",
            Self::IntervalStyle => "Interval style: ",
            Self::ExtraFloatDigits => "Float digits: ",
            Self::ClientMinMessages => "Client msgs: ",
            Self::QuoteAllIdentifiers => "Quote idents: ",
            Self::CheckFunctionBodies => "Check fn bodies: ",
            Self::RowSecurity => "Row security: ",
            Self::DateStyle => "Date style: ",
            Self::ParallelMaintenanceWorkers => "Par maint workers: ",
            Self::EffectiveIoConcurrency => "IO concurrency: ",
            Self::VacuumCostDelay => "Vacuum delay (ms): ",
        }
    }

    /// Modal title shown inside `NamePrompt`.
    #[must_use]
    pub const fn prompt_title(self) -> &'static str {
        match self {
            Self::Jit => "Set session jit",
            Self::EnableSeqscan => "Set enable_seqscan",
            Self::EnableIndexscan => "Set enable_indexscan",
            Self::EnableIndexonlyscan => "Set enable_indexonlyscan",
            Self::EnableBitmapscan => "Set enable_bitmapscan",
            Self::EnableSort => "Set enable_sort",
            Self::EnableHashagg => "Set enable_hashagg",
            Self::EnableHashjoin => "Set enable_hashjoin",
            Self::EnableNestloop => "Set enable_nestloop",
            Self::EnableMergejoin => "Set enable_mergejoin",
            Self::EnableMaterial => "Set enable_material",
            Self::EnableMemoize => "Set enable_memoize",
            Self::EnableIncrementalSort => "Set enable_incremental_sort",
            Self::EnableGathermerge => "Set enable_gathermerge",
            Self::EnableParallelHash => "Set enable_parallel_hash",
            Self::EnablePartitionPruning => "Set enable_partition_pruning",
            Self::EnableParallelAppend => "Set enable_parallel_append",
            Self::EnablePartitionwiseJoin => "Set enable_partitionwise_join",
            Self::EnablePartitionwiseAggregate => "Set enable_partitionwise_aggregate",
            Self::ParallelWorkers => "Set max_parallel_workers_per_gather",
            Self::JoinCollapseLimit => "Set join_collapse_limit",
            Self::FromCollapseLimit => "Set from_collapse_limit",
            Self::GeqoThreshold => "Set geqo_threshold",
            Self::EnableTidscan => "Set enable_tidscan",
            Self::EnableAsyncAppend => "Set enable_async_append",
            Self::Geqo => "Set geqo",
            Self::DefaultStatisticsTarget => "Set default_statistics_target",
            Self::SeqPageCost => "Set seq_page_cost",
            Self::RandomPageCost => "Set random_page_cost",
            Self::MaintenanceWorkMem => "Set maintenance_work_mem",
            Self::EffectiveCacheSize => "Set effective_cache_size",
            Self::PlanCacheMode => "Set plan_cache_mode",
            Self::ConstraintExclusion => "Set constraint_exclusion",
            Self::ParallelLeaderParticipation => "Set parallel_leader_participation",
            Self::HashMemMultiplier => "Set hash_mem_multiplier",
            Self::CpuTupleCost => "Set cpu_tuple_cost",
            Self::ParallelSetupCost => "Set parallel_setup_cost",
            Self::ParallelTupleCost => "Set parallel_tuple_cost",
            Self::JitAboveCost => "Set jit_above_cost",
            Self::CpuIndexTupleCost => "Set cpu_index_tuple_cost",
            Self::CpuOperatorCost => "Set cpu_operator_cost",
            Self::JitInlineAboveCost => "Set jit_inline_above_cost",
            Self::JitOptimizeAboveCost => "Set jit_optimize_above_cost",
            Self::MinParallelTableScanSize => "Set min_parallel_table_scan_size",
            Self::MinParallelIndexScanSize => "Set min_parallel_index_scan_size",
            Self::CursorTupleFraction => "Set cursor_tuple_fraction",
            Self::GeqoEffort => "Set geqo_effort",
            Self::JitExpressions => "Set jit_expressions",
            Self::JitTupleDeforming => "Set jit_tuple_deforming",
            Self::GeqoSelectionBias => "Set geqo_selection_bias",
            Self::GeqoSeed => "Set geqo_seed",
            Self::SynchronousCommit => "Set synchronous_commit",
            Self::ByteaOutput => "Set bytea_output",
            Self::IntervalStyle => "Set intervalstyle",
            Self::ExtraFloatDigits => "Set extra_float_digits",
            Self::ClientMinMessages => "Set client_min_messages",
            Self::QuoteAllIdentifiers => "Set quote_all_identifiers",
            Self::CheckFunctionBodies => "Set check_function_bodies",
            Self::RowSecurity => "Set row_security",
            Self::DateStyle => "Set DateStyle input order",
            Self::ParallelMaintenanceWorkers => "Set max_parallel_maintenance_workers",
            Self::EffectiveIoConcurrency => "Set effective_io_concurrency",
            Self::VacuumCostDelay => "Set vacuum_cost_delay",
        }
    }

    /// Parses and validates an interactive user input for this GUC (`Ok(None)` means `RESET`).
    pub fn parse_input(self, raw: &str) -> Result<Option<String>, String> {
        match self {
            Self::Jit
            | Self::EnableSeqscan
            | Self::EnableIndexscan
            | Self::EnableIndexonlyscan
            | Self::EnableBitmapscan
            | Self::EnableSort
            | Self::EnableHashagg
            | Self::EnableHashjoin
            | Self::EnableNestloop
            | Self::EnableMergejoin
            | Self::EnableMaterial
            | Self::EnableMemoize
            | Self::EnableIncrementalSort
            | Self::EnableGathermerge
            | Self::EnableParallelHash
            | Self::EnablePartitionPruning
            | Self::EnableParallelAppend
            | Self::EnablePartitionwiseJoin
            | Self::EnablePartitionwiseAggregate
            | Self::EnableTidscan
            | Self::EnableAsyncAppend
            | Self::Geqo
            | Self::ParallelLeaderParticipation
            | Self::JitExpressions
            | Self::JitTupleDeforming
            | Self::QuoteAllIdentifiers
            | Self::CheckFunctionBodies
            | Self::RowSecurity => parse_pg_bool_guc_input(raw, self.guc_name()),
            Self::DateStyle => parse_datestyle_order_input(raw),
            Self::ParallelMaintenanceWorkers => parse_parallel_maintenance_workers_input(raw),
            Self::EffectiveIoConcurrency => parse_effective_io_concurrency_input(raw),
            Self::VacuumCostDelay => parse_vacuum_cost_delay_input(raw),
            Self::ParallelWorkers => parse_parallel_workers_input(raw),
            Self::JoinCollapseLimit => parse_join_collapse_limit_input(raw),
            Self::FromCollapseLimit => parse_from_collapse_limit_input(raw),
            Self::GeqoThreshold => parse_geqo_threshold_input(raw),
            Self::DefaultStatisticsTarget => parse_default_statistics_target_input(raw),
            Self::SeqPageCost => parse_seq_page_cost_input(raw),
            Self::RandomPageCost => parse_random_page_cost_input(raw),
            Self::MaintenanceWorkMem => parse_maintenance_work_mem_input(raw),
            Self::EffectiveCacheSize => parse_effective_cache_size_input(raw),
            Self::PlanCacheMode => parse_plan_cache_mode_input(raw),
            Self::ConstraintExclusion => parse_constraint_exclusion_input(raw),
            Self::HashMemMultiplier => parse_hash_mem_multiplier_input(raw),
            Self::CpuTupleCost => parse_cpu_tuple_cost_input(raw),
            Self::ParallelSetupCost => parse_parallel_setup_cost_input(raw),
            Self::ParallelTupleCost => parse_parallel_tuple_cost_input(raw),
            Self::JitAboveCost => parse_jit_above_cost_input(raw),
            Self::CpuIndexTupleCost => parse_cpu_index_tuple_cost_input(raw),
            Self::CpuOperatorCost => parse_cpu_operator_cost_input(raw),
            Self::JitInlineAboveCost => parse_jit_inline_above_cost_input(raw),
            Self::JitOptimizeAboveCost => parse_jit_optimize_above_cost_input(raw),
            Self::MinParallelTableScanSize => parse_min_parallel_table_scan_size_input(raw),
            Self::MinParallelIndexScanSize => parse_min_parallel_index_scan_size_input(raw),
            Self::CursorTupleFraction => parse_cursor_tuple_fraction_input(raw),
            Self::GeqoEffort => parse_geqo_effort_input(raw),
            Self::GeqoSelectionBias => parse_geqo_selection_bias_input(raw),
            Self::GeqoSeed => parse_geqo_seed_input(raw),
            Self::SynchronousCommit => parse_synchronous_commit_input(raw),
            Self::ByteaOutput => parse_bytea_output_input(raw),
            Self::IntervalStyle => parse_intervalstyle_input(raw),
            Self::ExtraFloatDigits => parse_extra_float_digits_input(raw),
            Self::ClientMinMessages => parse_client_min_messages_input(raw),
        }
    }
}

fn parse_pg_memory_guc_input(
    raw: &str,
    guc_name: &str,
    allow_zero: bool,
    min_kb: u64,
    max_kb: u64,
    min_label: &str,
    max_label: &str,
) -> Result<Option<String>, String> {
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(format!(
            "{guc_name} cannot contain NUL or control characters"
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    let digit_end = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let digits = &trimmed[..digit_end];
    if digits.is_empty() {
        let example = if allow_zero {
            "0, 512kB, 8MB, 1GB"
        } else {
            "64MB, 256MB, 4GB"
        };
        return Err(format!(
            "{guc_name} must start with a non-negative integer (e.g. {example})"
        ));
    }
    let unit = trimmed[digit_end..].trim();
    let multiplier = if unit.is_empty() || unit.eq_ignore_ascii_case("kb") {
        1u64
    } else if unit.eq_ignore_ascii_case("mb") {
        1024u64
    } else if unit.eq_ignore_ascii_case("gb") {
        1024u64 * 1024u64
    } else {
        return Err(format!(
            "{guc_name} must use kB, MB, or GB units (e.g. 64MB, 256MB, 4GB)"
        ));
    };
    let value = digits
        .parse::<u64>()
        .map_err(|_| format!("{guc_name} exceeds interactive {max_label} cap"))?;
    let kb = value
        .checked_mul(multiplier)
        .ok_or_else(|| format!("{guc_name} exceeds interactive {max_label} cap"))?;
    if allow_zero && kb == 0 {
        return Ok(Some("0".to_owned()));
    }
    if kb < min_kb {
        return if allow_zero {
            Err(format!("{guc_name} must be 0 or at least {min_label}"))
        } else {
            Err(format!("{guc_name} must be at least {min_label}"))
        };
    }
    if kb > max_kb {
        return Err(format!("{guc_name} exceeds interactive {max_label} cap"));
    }
    let normalized = if kb.is_multiple_of(1024 * 1024) {
        format!("{}GB", kb / (1024 * 1024))
    } else if kb.is_multiple_of(1024) {
        format!("{}MB", kb / 1024)
    } else {
        format!("{kb}kB")
    };
    Ok(Some(normalized))
}

fn parse_pg_zero_or_memory_guc_input(
    raw: &str,
    guc_name: &str,
    min_nonzero_kb: u64,
    max_kb: u64,
    min_label: &str,
    max_label: &str,
) -> Result<Option<String>, String> {
    parse_pg_memory_guc_input(
        raw,
        guc_name,
        true,
        min_nonzero_kb,
        max_kb,
        min_label,
        max_label,
    )
}

/// Parses and validates `maintenance_work_mem` (`1MB..=64GB`, or empty/`default`/`reset` for `RESET`).
pub fn parse_maintenance_work_mem_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_memory_guc_input(
        raw,
        "maintenance_work_mem",
        false,
        MIN_MAINTENANCE_WORK_MEM_KB,
        MAX_MAINTENANCE_WORK_MEM_KB,
        "1MB",
        "64GB",
    )
}

/// Parses and validates `effective_cache_size` (`1MB..=1024GB`, or empty/`default`/`reset` for `RESET`).
pub fn parse_effective_cache_size_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_memory_guc_input(
        raw,
        "effective_cache_size",
        false,
        MIN_EFFECTIVE_CACHE_SIZE_KB,
        MAX_EFFECTIVE_CACHE_SIZE_KB,
        "1MB",
        "1024GB",
    )
}

/// Parses a boolean PostgreSQL GUC input (`on`/`off` aliases, or empty/`default`/`reset` for `RESET`).
pub fn parse_pg_bool_guc_input(raw: &str, guc_name: &str) -> Result<Option<String>, String> {
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(format!("{guc_name} must not contain control characters"));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    if trimmed.eq_ignore_ascii_case("on")
        || trimmed.eq_ignore_ascii_case("true")
        || trimmed.eq_ignore_ascii_case("yes")
        || trimmed == "1"
    {
        return Ok(Some("on".to_owned()));
    }
    if trimmed.eq_ignore_ascii_case("off")
        || trimmed.eq_ignore_ascii_case("false")
        || trimmed.eq_ignore_ascii_case("no")
        || trimmed == "0"
    {
        return Ok(Some("off".to_owned()));
    }
    Err(format!(
        "Invalid {guc_name} value: use on, off, or empty/default to RESET"
    ))
}

fn parse_pg_uint_guc_input(
    raw: &str,
    guc_name: &str,
    min: u32,
    max: u32,
) -> Result<Option<String>, String> {
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(format!("{guc_name} must not contain control characters"));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    if !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "Invalid {guc_name}: use {min}..={max} or empty/default to RESET"
        ));
    }
    let value: u32 = trimmed
        .parse()
        .map_err(|_| format!("Invalid {guc_name}: use {min}..={max} or empty/default to RESET"))?;
    if value < min || value > max {
        return Err(format!(
            "Invalid {guc_name}: use {min}..={max} or empty/default to RESET"
        ));
    }
    Ok(Some(value.to_string()))
}

/// Parses `max_parallel_workers_per_gather` (`0..=64`, or empty/`default`/`reset` for `RESET`).
pub fn parse_parallel_workers_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(
        raw,
        "max_parallel_workers_per_gather",
        0,
        MAX_PARALLEL_WORKERS_PER_GATHER,
    )
}

/// Parses `join_collapse_limit` (`1..=1000`, or empty/`default`/`reset` for `RESET`).
pub fn parse_join_collapse_limit_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(
        raw,
        "join_collapse_limit",
        MIN_JOIN_COLLAPSE_LIMIT,
        MAX_JOIN_COLLAPSE_LIMIT,
    )
}

/// Parses `from_collapse_limit` (`1..=1000`, or empty/`default`/`reset` for `RESET`).
pub fn parse_from_collapse_limit_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(
        raw,
        "from_collapse_limit",
        MIN_FROM_COLLAPSE_LIMIT,
        MAX_FROM_COLLAPSE_LIMIT,
    )
}

/// Parses `geqo_threshold` (`2..=1000`, or empty/`default`/`reset` for `RESET`).
pub fn parse_geqo_threshold_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(
        raw,
        "geqo_threshold",
        MIN_GEQO_THRESHOLD,
        MAX_GEQO_THRESHOLD,
    )
}

/// Parses `default_statistics_target` (`1..=10000`, or empty/`default`/`reset` for `RESET`).
pub fn parse_default_statistics_target_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(
        raw,
        "default_statistics_target",
        MIN_DEFAULT_STATISTICS_TARGET,
        MAX_DEFAULT_STATISTICS_TARGET,
    )
}

fn parse_pg_cost_guc_input(
    raw: &str,
    guc_name: &str,
    min: f64,
    max: f64,
) -> Result<Option<String>, String> {
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(format!("{guc_name} must not contain control characters"));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    let parsed: f64 = trimmed
        .parse()
        .map_err(|_| format!("Invalid {guc_name}: use {min}..={max} or empty/default to RESET"))?;
    if !parsed.is_finite() || !(min..=max).contains(&parsed) {
        return Err(format!(
            "Invalid {guc_name}: use {min}..={max} or empty/default to RESET"
        ));
    }
    let parsed = if parsed == 0.0 { 0.0 } else { parsed };
    let formatted = format!("{parsed:.4}");
    let normalized = formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned();
    Ok(Some(normalized))
}

/// Parses `seq_page_cost` (`0.1..=100.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_seq_page_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(raw, "seq_page_cost", MIN_SEQ_PAGE_COST, MAX_SEQ_PAGE_COST)
}

/// Parses `random_page_cost` (`0.1..=100.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_random_page_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "random_page_cost",
        MIN_RANDOM_PAGE_COST,
        MAX_RANDOM_PAGE_COST,
    )
}

fn parse_pg_enum_guc_input(
    raw: &str,
    guc_name: &str,
    allowed: &[&str],
) -> Result<Option<String>, String> {
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(format!("{guc_name} must not contain control characters"));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    if let Some(&canonical) = allowed
        .iter()
        .find(|&&option| trimmed.eq_ignore_ascii_case(option))
    {
        return Ok(Some(canonical.to_owned()));
    }
    Err(format!(
        "Invalid {guc_name}: use {} or empty/default to RESET",
        allowed.join(", ")
    ))
}

/// Parses `plan_cache_mode` (`auto`, `force_generic_plan`, `force_custom_plan`, or empty/`default`/`reset` for `RESET`).
pub fn parse_plan_cache_mode_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_enum_guc_input(
        raw,
        "plan_cache_mode",
        &["auto", "force_generic_plan", "force_custom_plan"],
    )
}

/// Parses `constraint_exclusion` (`partition`, `on`, `off`, or empty/`default`/`reset` for `RESET`).
pub fn parse_constraint_exclusion_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_enum_guc_input(raw, "constraint_exclusion", &["partition", "on", "off"])
}

/// Parses `hash_mem_multiplier` (`1.0..=1000.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_hash_mem_multiplier_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "hash_mem_multiplier",
        MIN_HASH_MEM_MULTIPLIER,
        MAX_HASH_MEM_MULTIPLIER,
    )
}

/// Parses `cpu_tuple_cost` (`0.0..=100.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_cpu_tuple_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "cpu_tuple_cost",
        MIN_CPU_TUPLE_COST,
        MAX_CPU_TUPLE_COST,
    )
}

/// Parses `parallel_setup_cost` (`0.0..=1000000.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_parallel_setup_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "parallel_setup_cost",
        MIN_PARALLEL_SETUP_COST,
        MAX_PARALLEL_SETUP_COST,
    )
}

/// Parses `parallel_tuple_cost` (`0.0..=100.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_parallel_tuple_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "parallel_tuple_cost",
        MIN_PARALLEL_TUPLE_COST,
        MAX_PARALLEL_TUPLE_COST,
    )
}

fn parse_pg_jit_threshold_guc_input(
    raw: &str,
    guc_name: &str,
    max: f64,
) -> Result<Option<String>, String> {
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(format!("{guc_name} must not contain control characters"));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    let parsed: f64 = trimmed.parse().map_err(|_| {
        format!("Invalid {guc_name}: use -1 or 0..={max} or empty/default to RESET")
    })?;
    if !parsed.is_finite() {
        return Err(format!(
            "Invalid {guc_name}: use -1 or 0..={max} or empty/default to RESET"
        ));
    }
    if parsed == -1.0 {
        return Ok(Some("-1".to_owned()));
    }
    if !(0.0..=max).contains(&parsed) {
        return Err(format!(
            "Invalid {guc_name}: use -1 or 0..={max} or empty/default to RESET"
        ));
    }
    let parsed = if parsed == 0.0 { 0.0 } else { parsed };
    let formatted = format!("{parsed:.4}");
    let normalized = formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned();
    Ok(Some(normalized))
}

/// Parses `jit_above_cost` (`-1` to disable or `0.0..=10000000.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_jit_above_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_jit_threshold_guc_input(raw, "jit_above_cost", MAX_JIT_ABOVE_COST)
}

/// Parses `cpu_index_tuple_cost` (`0.0..=100.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_cpu_index_tuple_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "cpu_index_tuple_cost",
        MIN_CPU_INDEX_TUPLE_COST,
        MAX_CPU_INDEX_TUPLE_COST,
    )
}

/// Parses `cpu_operator_cost` (`0.0..=100.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_cpu_operator_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "cpu_operator_cost",
        MIN_CPU_OPERATOR_COST,
        MAX_CPU_OPERATOR_COST,
    )
}

/// Parses `jit_inline_above_cost` (`-1` to disable or `0.0..=10000000.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_jit_inline_above_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_jit_threshold_guc_input(raw, "jit_inline_above_cost", MAX_JIT_INLINE_ABOVE_COST)
}

/// Parses `jit_optimize_above_cost` (`-1` to disable or `0.0..=10000000.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_jit_optimize_above_cost_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_jit_threshold_guc_input(raw, "jit_optimize_above_cost", MAX_JIT_OPTIMIZE_ABOVE_COST)
}

/// Parses `min_parallel_table_scan_size` (`0` or `8kB..=64GB`, or empty/`default`/`reset` for `RESET`).
pub fn parse_min_parallel_table_scan_size_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_zero_or_memory_guc_input(
        raw,
        "min_parallel_table_scan_size",
        MIN_PARALLEL_TABLE_SCAN_SIZE_KB,
        MAX_PARALLEL_TABLE_SCAN_SIZE_KB,
        "8kB",
        "64GB",
    )
}

/// Parses `min_parallel_index_scan_size` (`0` or `8kB..=64GB`, or empty/`default`/`reset` for `RESET`).
pub fn parse_min_parallel_index_scan_size_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_zero_or_memory_guc_input(
        raw,
        "min_parallel_index_scan_size",
        MIN_PARALLEL_INDEX_SCAN_SIZE_KB,
        MAX_PARALLEL_INDEX_SCAN_SIZE_KB,
        "8kB",
        "64GB",
    )
}

/// Parses `cursor_tuple_fraction` (`0.0..=1.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_cursor_tuple_fraction_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "cursor_tuple_fraction",
        MIN_CURSOR_TUPLE_FRACTION,
        MAX_CURSOR_TUPLE_FRACTION,
    )
}

/// Parses `geqo_effort` (`1..=10`, or empty/`default`/`reset` for `RESET`).
pub fn parse_geqo_effort_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(raw, "geqo_effort", MIN_GEQO_EFFORT, MAX_GEQO_EFFORT)
}

/// Parses `geqo_selection_bias` (`1.5..=2.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_geqo_selection_bias_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(
        raw,
        "geqo_selection_bias",
        MIN_GEQO_SELECTION_BIAS,
        MAX_GEQO_SELECTION_BIAS,
    )
}

/// Parses `geqo_seed` (`0.0..=1.0`, or empty/`default`/`reset` for `RESET`).
pub fn parse_geqo_seed_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_cost_guc_input(raw, "geqo_seed", MIN_GEQO_SEED, MAX_GEQO_SEED)
}

fn parse_pg_int_guc_input(
    raw: &str,
    guc_name: &str,
    min: i32,
    max: i32,
) -> Result<Option<String>, String> {
    if raw.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(format!("{guc_name} must not contain control characters"));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    let value: i32 = trimmed
        .parse()
        .map_err(|_| format!("Invalid {guc_name}: use {min}..={max} or empty/default to RESET"))?;
    if value < min || value > max {
        return Err(format!(
            "Invalid {guc_name}: use {min}..={max} or empty/default to RESET"
        ));
    }
    Ok(Some(value.to_string()))
}

/// Parses `synchronous_commit` (`on`, `off`, `local`, `remote_write`, `remote_apply`, or empty/`default`/`reset` for `RESET`).
pub fn parse_synchronous_commit_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_enum_guc_input(
        raw,
        "synchronous_commit",
        &["on", "off", "local", "remote_write", "remote_apply"],
    )
}

/// Parses `bytea_output` (`hex`, `escape`, or empty/`default`/`reset` for `RESET`).
pub fn parse_bytea_output_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_enum_guc_input(raw, "bytea_output", &["hex", "escape"])
}

/// Parses `intervalstyle` (`postgres`, `postgres_verbose`, `sql_standard`, `iso_8601`, or empty/`default`/`reset` for `RESET`).
pub fn parse_intervalstyle_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_enum_guc_input(
        raw,
        "intervalstyle",
        &["postgres", "postgres_verbose", "sql_standard", "iso_8601"],
    )
}

/// Parses `extra_float_digits` (`-15..=3`, or empty/`default`/`reset` for `RESET`).
pub fn parse_extra_float_digits_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_int_guc_input(
        raw,
        "extra_float_digits",
        MIN_EXTRA_FLOAT_DIGITS,
        MAX_EXTRA_FLOAT_DIGITS,
    )
}

/// Parses `client_min_messages` (`debug5`..`debug1`, `log`, `notice`, `warning`, `error`, or empty/`default`/`reset` for `RESET`).
pub fn parse_client_min_messages_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_enum_guc_input(
        raw,
        "client_min_messages",
        &[
            "debug5", "debug4", "debug3", "debug2", "debug1", "log", "notice", "warning", "error",
        ],
    )
}

/// Parses the `DateStyle` input order: `MDY`, `DMY` or `YMD`, optionally with `ISO`.
///
/// Output style is always pinned to ISO, because partition bound parsing and
/// generated SQL literals read server text in ISO form. `Ok(None)` means `RESET`.
///
/// # Errors
///
/// Returns a message for any other style or token.
pub fn parse_datestyle_order_input(raw: &str) -> Result<Option<String>, String> {
    const INVALID: &str =
        "Invalid DateStyle: use MDY, DMY, or YMD (ISO output is kept) or empty/default to RESET";
    if raw.chars().any(char::is_control) {
        return Err("DateStyle must not contain control characters".to_owned());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    let mut iso = false;
    let mut order = None;
    for token in trimmed
        .split(|ch: char| ch == ',' || ch.is_ascii_whitespace())
        .filter(|token| !token.is_empty())
    {
        if !iso && token.eq_ignore_ascii_case("ISO") {
            iso = true;
            continue;
        }
        let known = ["MDY", "DMY", "YMD"]
            .into_iter()
            .find(|known| token.eq_ignore_ascii_case(known));
        if known.is_none() || order.is_some() {
            return Err(INVALID.to_owned());
        }
        order = known;
    }
    order
        .map(|order| Some(format!("ISO, {order}")))
        .ok_or_else(|| INVALID.to_owned())
}

/// Parses `max_parallel_maintenance_workers` (`0..=1024`); `Ok(None)` means `RESET`.
///
/// # Errors
///
/// Returns a message when the value is not an integer in range.
pub fn parse_parallel_maintenance_workers_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(
        raw,
        "max_parallel_maintenance_workers",
        0,
        MAX_PARALLEL_MAINTENANCE_WORKERS,
    )
}

/// Parses `effective_io_concurrency` (`0..=1000`); `Ok(None)` means `RESET`.
///
/// # Errors
///
/// Returns a message when the value is not an integer in range.
pub fn parse_effective_io_concurrency_input(raw: &str) -> Result<Option<String>, String> {
    parse_pg_uint_guc_input(
        raw,
        "effective_io_concurrency",
        0,
        MAX_EFFECTIVE_IO_CONCURRENCY,
    )
}

/// Parses `vacuum_cost_delay` in milliseconds (`0..=100`), with an optional
/// lower-case `ms` or `us` suffix as `SHOW` prints it. `Ok(None)` means `RESET`.
///
/// # Errors
///
/// Returns a message for another unit or a value out of range.
pub fn parse_vacuum_cost_delay_input(raw: &str) -> Result<Option<String>, String> {
    const INVALID: &str =
        "Invalid vacuum_cost_delay: use 0..=100 (milliseconds) or empty/default to RESET";
    if raw.chars().any(char::is_control) {
        return Err("vacuum_cost_delay must not contain control characters".to_owned());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("reset")
    {
        return Ok(None);
    }
    let (number, per_ms) = if let Some(number) = trimmed.strip_suffix("us") {
        (number, 1000.0)
    } else {
        (trimmed.strip_suffix("ms").unwrap_or(trimmed), 1.0)
    };
    // Parsed here so that a bare unit, or `default ms`, is an error and not a RESET.
    let value: f64 = number
        .trim_end_matches(' ')
        .parse()
        .map_err(|_| INVALID.to_owned())?;
    let value = value / per_ms;
    if !value.is_finite() || !(MIN_VACUUM_COST_DELAY_MS..=MAX_VACUUM_COST_DELAY_MS).contains(&value)
    {
        return Err(INVALID.to_owned());
    }
    // Not rounded, unlike the cost settings: PostgreSQL keeps this one as a
    // double, and four decimals of a millisecond would send `0.04us` as `0`.
    let value = if value == 0.0 { 0.0 } else { value };
    Ok(Some(value.to_string()))
}

impl ConnectionTarget {
    /// The same target with a password the user has just supplied.
    #[must_use]
    pub fn with_password(&self, password: SecretString) -> Self {
        let mut copy = self.copy_with(Some(password));
        copy.explicit_password = true;
        copy
    }

    /// The same server and credentials, pointing at another database.
    ///
    /// Used by restore drills, which create and restore into a scratch database
    /// on the same server. The caller is responsible for the scratch name; this
    /// method only changes the database field.
    #[must_use]
    pub fn for_database(&self, database: &str) -> Self {
        let mut copy = self.copy_with(self.password.clone_secret());
        copy.database = database.to_owned();
        if copy.password.is_some() {
            copy.explicit_password = true;
        }
        copy
    }

    /// The same target, for the connection the object tree reads on.
    ///
    /// The same server, the same credentials, the same protection. Two things
    /// differ and both are deliberate: it names itself in `application_name` so
    /// the two connections can be told apart in `pg_stat_activity`, and it is
    /// read-only, because reading the catalogue is all it does.
    #[must_use]
    pub fn for_object_tree(&self) -> Self {
        let mut copy = self.copy_with(self.password.clone_secret());
        const OBJECT_SUFFIX: &str = " (objects)";
        // PostgreSQL's standard builds allow 63 bytes for application_name.
        // The server can expand non-printable bytes, so only use a custom
        // prefix when its displayed form fits with the object marker.
        let name = &self.application_name;
        let prefix = if name.len() <= 63 - OBJECT_SUFFIX.len()
            && name.bytes().all(|byte| matches!(byte, b' '..=b'~'))
        {
            name
        } else {
            crate::branding::DEFAULT_APPLICATION_NAME
        };
        copy.application_name = format!("{prefix}{OBJECT_SUFFIX}");
        copy.read_only = true;
        copy.target_session_attrs = TargetSessionAttrs::Any;
        copy.statement_timeout = Some(DEFAULT_OBJECT_TREE_STATEMENT_TIMEOUT);
        copy.lock_timeout = Some(DEFAULT_OBJECT_TREE_LOCK_TIMEOUT);
        copy.idle_in_transaction_session_timeout = None;
        copy.search_path = None;
        copy.endpoints = vec![Endpoint {
            host: self.host.clone(),
            port: self.port,
        }];
        copy
    }

    /// The same target pinned to one concrete endpoint.
    #[must_use]
    pub fn for_endpoint(&self, endpoint: &Endpoint) -> Self {
        let password = self.password_for_endpoint(endpoint);
        let mut copy = self.copy_with(password);
        copy.host = endpoint.host.clone();
        copy.port = endpoint.port;
        copy.endpoints = vec![endpoint.clone()];
        copy
    }

    /// Expands this target into one single-endpoint target per candidate in order.
    ///
    /// When no explicit password was supplied via connection string, `PGPASSWORD`,
    /// password prompt, or cloud provider, `.pgpass` is re-consulted for each
    /// candidate host and port.
    #[must_use]
    pub fn candidate_targets(&self) -> Vec<Self> {
        if self.endpoints.is_empty() {
            return vec![self.for_endpoint(&Endpoint {
                host: self.host.clone(),
                port: self.port,
            })];
        }
        self.endpoints
            .iter()
            .map(|endpoint| self.for_endpoint(endpoint))
            .collect()
    }

    fn password_for_endpoint(&self, endpoint: &Endpoint) -> Option<SecretString> {
        if self.explicit_password {
            return self.password.clone_secret();
        }
        if let Some(path) = &self.passfile {
            let lookup = crate::connection::passfile::lookup(
                path,
                &endpoint.host.display(),
                endpoint.port,
                &self.database,
                &self.user,
            );
            return lookup.password().cloned();
        }
        self.password.clone_secret()
    }

    /// Copies every field, taking the password given.
    ///
    /// Written out field by field rather than derived, so that adding a field
    /// to the target forces a decision here about whether a copy should carry
    /// it. The target itself is deliberately not `Clone`: a value holding a
    /// password should be copied on purpose, through a method that says why.
    fn copy_with(&self, password: Option<SecretString>) -> Self {
        Self {
            host: self.host.clone(),
            port: self.port,
            endpoints: self.endpoints.clone(),
            database: self.database.clone(),
            user: self.user.clone(),
            password,
            sslmode: self.sslmode,
            target_session_attrs: self.target_session_attrs,
            root_cert: self.root_cert.clone(),
            client_cert: self.client_cert.clone(),
            client_key: self.client_key.clone(),
            withhold_client_cert: self.withhold_client_cert,
            application_name: self.application_name.clone(),
            connect_timeout: self.connect_timeout,
            statement_timeout: self.statement_timeout,
            lock_timeout: self.lock_timeout,
            idle_in_transaction_session_timeout: self.idle_in_transaction_session_timeout,
            search_path: self.search_path.clone(),
            environment: self.environment.clone(),
            read_only: self.read_only,
            notes: self.notes.clone(),
            auth: self.auth.clone(),
            passfile: self.passfile.clone(),
            explicit_password: self.explicit_password,
        }
    }

    /// The parameters that were given and that this client does not apply.
    pub(crate) fn unapplied(&self) -> impl Iterator<Item = &str> {
        self.notes
            .iter()
            .filter(|note| note.message == NOT_APPLIED)
            .map(|note| note.subject.as_str())
    }

    /// A display string that is safe to log: it never contains a password.
    #[must_use]
    pub fn safe_display(&self) -> String {
        if self.endpoints.len() > 1 {
            let endpoints = self
                .endpoints
                .iter()
                .map(|ep| format!("{}:{}", ep.host.display(), ep.port))
                .collect::<Vec<_>>()
                .join(",");
            format!("{}@{}/{}", self.user, endpoints, self.database)
        } else {
            format!(
                "{}@{}:{}/{}",
                self.user,
                self.host.display(),
                self.port,
                self.database
            )
        }
    }
}

/// Default PostgreSQL port.
pub const DEFAULT_PORT: u16 = 5432;

/// Parameters that are understood and applied.
const SUPPORTED_KEYS: &[&str] = &[
    "service",
    "passfile",
    "host",
    "port",
    "dbname",
    "user",
    "password",
    "sslmode",
    "target_session_attrs",
    "sslrootcert",
    "sslcert",
    "sslkey",
    "application_name",
    "connect_timeout",
    "statement_timeout",
    "lock_timeout",
    "idle_in_transaction_session_timeout",
    "search_path",
    "options",
    "sslcertmode",
];

/// What a note says of a parameter that was given and has no effect.
const NOT_APPLIED: &str = "parameter is not applied by this release";

/// A parameter whose silent omission would change the protection, the server or
/// the meaning of the connection. Supplying one fails.
struct RefusedParameter {
    key: &'static str,
    /// Its environment variable, or empty when libpq has none.
    variable: &'static str,
    /// Values that ask for what this client does anyway, so nothing is ignored.
    harmless: &'static [&'static str],
}

const fn refused(
    key: &'static str,
    variable: &'static str,
    harmless: &'static [&'static str],
) -> RefusedParameter {
    RefusedParameter {
        key,
        variable,
        harmless,
    }
}

const REFUSED_PARAMETERS: &[RefusedParameter] = &[
    refused("sslcrl", "PGSSLCRL", &[]),
    refused("sslcrldir", "PGSSLCRLDIR", &[]),
    refused("sslpassword", "", &[]),
    refused("requiressl", "PGREQUIRESSL", &["0"]),
    refused("channel_binding", "PGCHANNELBINDING", &[]),
    // GSSAPI encryption is never used here.
    refused("gssencmode", "PGGSSENCMODE", &["disable"]),
    refused("krbsrvname", "PGKRBSRVNAME", &[]),
    refused("requirepeer", "PGREQUIREPEER", &[]),
    // The host name is always sent with TLS.
    refused("sslsni", "PGSSLSNI", &["1"]),
    refused("hostaddr", "PGHOSTADDR", &[]),
    refused("require_auth", "PGREQUIREAUTH", &[]),
    // TLS here is 1.2 or 1.3, never older.
    refused(
        "ssl_min_protocol_version",
        "PGSSLMINPROTOCOLVERSION",
        &["TLSv1", "TLSv1.1", "TLSv1.2"],
    ),
    refused(
        "ssl_max_protocol_version",
        "PGSSLMAXPROTOCOLVERSION",
        &["TLSv1.3"],
    ),
    // `disable` is applied, by sending no client certificate.
    refused("sslcertmode", "PGSSLCERTMODE", &["allow", "disable"]),
    refused("sslnegotiation", "PGSSLNEGOTIATION", &["postgres"]),
];

/// Resolves a connection target from every source, in precedence order.
pub fn resolve(
    target: Option<&str>,
    args: &ConnectionArgs,
    env: &EnvSnapshot,
    config: &ConnectionConfig,
) -> Result<ConnectionTarget, Diagnostic> {
    let mut notes = Vec::new();
    let parsed = match target {
        Some(text) => parse_connection_string(text)?,
        None => BTreeMap::new(),
    };

    // A named service contributes parameters below the connection string and
    // above the environment. It is resolved first so its values can be checked
    // for the same unsupported parameters as anything else.
    let service_name = parsed
        .get("service")
        .cloned()
        .or_else(|| env.get("PGSERVICE").map(str::to_owned));
    let service_values = match &service_name {
        Some(name) => {
            let path = env
                .get("PGSERVICEFILE")
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    env.from_process
                        .then(crate::connection::service::default_path)
                        .flatten()
                });
            let values = crate::connection::service::resolve(name, path.as_deref())?;
            notes.push(ResolutionNote {
                subject: "service".into(),
                message: format!("using service {name:?} ({} parameter(s))", values.len()),
            });
            values
        }
        None => BTreeMap::new(),
    };

    reject_unsupported_parameters(&parsed, &service_values, env)?;
    collect_unsupported_notes(&parsed, &mut notes);
    collect_unsupported_notes(&service_values, &mut notes);

    // Looks a parameter up through the layers below the command line.
    let layered = |key: &str, variable: &str| -> Option<String> {
        parsed
            .get(key)
            .cloned()
            .or_else(|| service_values.get(key).cloned())
            .or_else(|| env.get(variable).map(str::to_owned))
    };

    let options = match layered("options", "PGOPTIONS") {
        Some(value) => {
            let from_env =
                !parsed.contains_key("options") && !service_values.contains_key("options");
            let source = if from_env { "PGOPTIONS" } else { "options" };
            crate::connection::options::ServerOptions::parse(&value, source)?
        }
        None => crate::connection::options::ServerOptions::default(),
    };

    let host_value = args.host.clone().or_else(|| layered("host", "PGHOST"));

    let hosts = match host_value {
        Some(value) => parse_host_list(&value)?,
        None => vec![Host::Tcp("localhost".to_owned())],
    };

    if hosts.iter().any(|h| matches!(h, Host::Socket(_)))
        && !crate::platform::supports_unix_sockets()
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Config,
            "Unix-domain sockets are not available on this platform",
            "resolving the connection target",
        )
        .likely_cause(format!(
            "a socket directory was requested on {}",
            crate::platform::name()
        ))
        .next_action("connect over TCP instead, for example --host localhost --port 5432"));
    }

    let ports = match args.port {
        Some(port) => vec![port; hosts.len()],
        None => {
            let text = layered("port", "PGPORT");
            match text {
                Some(value) => parse_port_list(&value, hosts.len())?,
                None => vec![DEFAULT_PORT; hosts.len()],
            }
        }
    };

    let endpoints: Vec<Endpoint> = hosts
        .into_iter()
        .zip(ports)
        .map(|(host, port)| Endpoint { host, port })
        .collect();
    let host = endpoints[0].host.clone();
    let port = endpoints[0].port;

    let user = args
        .username
        .clone()
        .or_else(|| layered("user", "PGUSER"))
        .or_else(default_user)
        .unwrap_or_else(|| "postgres".to_owned());

    let database = args
        .dbname
        .clone()
        .or_else(|| layered("dbname", "PGDATABASE"))
        .unwrap_or_else(|| user.clone());
    // Taken as a name it would be shown in messages, password included.
    if reads_as_a_connection(&database) {
        return Err(Diagnostic::new(
            DiagnosticKind::Config,
            "a connection string was given as the database name",
            "resolving the connection target",
        )
        .next_action("give it as the connection target, without --dbname or PGDATABASE"));
    }

    let mut password = parsed
        .get("password")
        .cloned()
        .or_else(|| service_values.get("password").cloned())
        .or_else(|| {
            env.get("PGPASSWORD")
                .inspect(|_| {
                    // Consumed, never displayed, and the safer route is offered once.
                    notes.push(ResolutionNote {
                        subject: "PGPASSWORD".into(),
                        message: "using the password from the environment; it is visible to \
                              other processes on this machine. A password file is safer."
                            .into(),
                    });
                })
                .map(str::to_owned)
        })
        .map(SecretString::from);
    let explicit_password = password.is_some();

    let sslmode = match args.sslmode {
        Some(mode) => mode,
        None => {
            let text = layered("sslmode", "PGSSLMODE");
            match text {
                Some(value) => SslMode::parse(&value).map_err(|message| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        message,
                        "resolving the connection target",
                    )
                    .next_action("use verify-full for remote databases")
                })?,
                None => default_sslmode(&endpoints, &mut notes),
            }
        }
    };

    let target_session_attrs = match args.target_session_attrs {
        Some(attrs) => attrs,
        None => {
            let text = layered("target_session_attrs", "PGTARGETSESSIONATTRS");
            match text {
                Some(value) => TargetSessionAttrs::parse(&value).map_err(|message| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        message,
                        "resolving the connection target",
                    )
                    .next_action("use any, read-write, read-only, primary, or standby")
                })?,
                None => TargetSessionAttrs::Any,
            }
        }
    };

    let certificate_path = |key: &str, variable: &str| -> Option<std::path::PathBuf> {
        layered(key, variable).map(std::path::PathBuf::from)
    };
    let root_cert = certificate_path("sslrootcert", "PGSSLROOTCERT");
    let withhold_client_cert = layered("sslcertmode", "PGSSLCERTMODE")
        .is_some_and(|mode| mode.trim().eq_ignore_ascii_case("disable"));
    let client_file = |key: &str, variable: &str| {
        certificate_path(key, variable).filter(|_| !withhold_client_cert)
    };
    let client_cert = client_file("sslcert", "PGSSLCERT");
    let client_key = client_file("sslkey", "PGSSLKEY");

    let application_name =
        layered("application_name", "PGAPPNAME").unwrap_or_else(|| config.application_name.clone());

    let connect_timeout = match layered("connect_timeout", "PGCONNECT_TIMEOUT") {
        Some(value) => parse_connect_timeout(&value)?,
        None => connect_limit(config.connect_timeout_seconds),
    };

    let parse_layered_timeout = |key: &str| -> Result<Option<Duration>, Diagnostic> {
        let text = parsed
            .get(key)
            .cloned()
            .or_else(|| service_values.get(key).cloned());
        match text {
            Some(value) => parse_timeout_duration(&value).map(Some).map_err(|message| {
                Diagnostic::new(
                    DiagnosticKind::Config,
                    format!("invalid {key} {value:?}: {message}"),
                    "resolving the connection target",
                )
                .next_action("use 0 to disable, integer seconds, or a duration like 500ms, 30s, 5m, 1h (max 24h)")
            }),
            None => Ok(None),
        }
    };

    let statement_timeout = match args.statement_timeout {
        Some(duration) => Some(duration),
        None => match parse_layered_timeout("statement_timeout")?.or(options.statement_timeout) {
            Some(duration) => Some(duration),
            None => (config.statement_timeout_seconds > 0)
                .then(|| Duration::from_secs(config.statement_timeout_seconds)),
        },
    };

    let lock_timeout = match args.lock_timeout {
        Some(duration) => Some(duration),
        None => match parse_layered_timeout("lock_timeout")?.or(options.lock_timeout) {
            Some(duration) => Some(duration),
            None => (config.lock_timeout_seconds > 0)
                .then(|| Duration::from_secs(config.lock_timeout_seconds)),
        },
    };

    let idle_in_transaction_session_timeout = match args.idle_in_transaction_session_timeout {
        Some(duration) => Some(duration),
        None => match parse_layered_timeout("idle_in_transaction_session_timeout")?
            .or(options.idle_in_transaction_session_timeout)
        {
            Some(duration) => Some(duration),
            None => (config.idle_in_transaction_session_timeout_seconds > 0)
                .then(|| Duration::from_secs(config.idle_in_transaction_session_timeout_seconds)),
        },
    };

    let search_path = match &args.search_path {
        Some(schemas) => Some(schemas.clone()),
        None => match parsed
            .get("search_path")
            .cloned()
            .or_else(|| service_values.get("search_path").cloned())
        {
            Some(value) => Some(parse_search_path(&value).map_err(|message| {
                Diagnostic::new(
                    DiagnosticKind::Config,
                    format!("invalid search_path {value:?}: {message}"),
                    "resolving the connection target",
                )
                .next_action(
                    "provide a comma-separated list of schema names, e.g. \"$user\", public",
                )
            })?),
            None => options.search_path,
        },
    };

    // A password file is the last resort and the safest of the routes: it keeps
    // the password off the command line, out of the environment, and out of
    // shell history. It is only read when nothing else supplied one.
    let mut passfile = None;
    if !explicit_password {
        let path = parsed
            .get("passfile")
            .or_else(|| service_values.get("passfile"))
            .map(std::path::PathBuf::from)
            .or_else(|| env.get("PGPASSFILE").map(std::path::PathBuf::from))
            .or_else(|| {
                env.from_process
                    .then(crate::connection::passfile::default_path)
                    .flatten()
            });
        if let Some(path) = path {
            let lookup =
                crate::connection::passfile::lookup(&path, &host.display(), port, &database, &user);
            let matched_later = endpoints.len() > 1
                && matches!(lookup, crate::connection::passfile::Lookup::NoMatch { .. })
                && endpoints[1..].iter().any(|ep| {
                    crate::connection::passfile::lookup(
                        &path,
                        &ep.host.display(),
                        ep.port,
                        &database,
                        &user,
                    )
                    .password()
                    .is_some()
                });
            if !matched_later && let Some(note) = lookup.note() {
                notes.push(ResolutionNote {
                    subject: "password file".into(),
                    message: note,
                });
            }
            password = lookup.password().cloned();
            passfile = Some(path);
        }
    }

    Ok(ConnectionTarget {
        host,
        port,
        endpoints,
        database,
        user,
        password,
        sslmode,
        target_session_attrs,
        root_cert,
        client_cert,
        client_key,
        withhold_client_cert,
        application_name,
        connect_timeout,
        statement_timeout,
        lock_timeout,
        idle_in_transaction_session_timeout,
        search_path,
        environment: args.environment.clone().unwrap_or_default(),
        read_only: args.read_only || options.read_only,
        notes,
        // Resolution says which provider was asked for; it never runs it. The
        // credential is fetched afterwards, by a step that can be async and can
        // refuse the transport first.
        auth: args.auth.clone(),
        passfile,
        explicit_password,
    })
}

/// Parses a comma-separated list of TCP hosts or Unix socket directories.
pub(crate) fn parse_host_list(raw: &str) -> Result<Vec<Host>, Diagnostic> {
    let mut hosts = Vec::new();
    for segment in raw.split(',') {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            return Err(Diagnostic::new(
                DiagnosticKind::Config,
                "connection host list contains an empty host",
                "resolving the connection target",
            )
            .likely_cause(
                "an empty entry appeared before, between, or after a comma in the host list",
            )
            .next_action(
                "provide a non-empty host name, IP address, or socket directory for each entry",
            ));
        }
        let host = if trimmed.starts_with('/') {
            Host::Socket(PathBuf::from(trimmed))
        } else {
            Host::Tcp(trimmed.to_owned())
        };
        hosts.push(host);
    }
    if hosts.len() > MAX_ENDPOINTS {
        return Err(Diagnostic::new(
            DiagnosticKind::Config,
            format!(
                "too many connection hosts ({}, maximum is {MAX_ENDPOINTS})",
                hosts.len()
            ),
            "resolving the connection target",
        )
        .next_action(format!("specify at most {MAX_ENDPOINTS} hosts")));
    }
    Ok(hosts)
}

fn parse_port_list(raw: &str, host_count: usize) -> Result<Vec<u16>, Diagnostic> {
    let mut parsed = Vec::new();
    for segment in raw.split(',') {
        let port = segment.trim().parse::<u16>().ok().filter(|port| *port != 0);
        // The text is not repeated: in a URI whose password holds a raw `/`, what
        // stands where the port belongs is the start of that password.
        parsed.push(port.ok_or_else(|| {
            Diagnostic::new(
                DiagnosticKind::Config,
                "the port is not a number between 1 and 65535",
                "resolving the connection target",
            )
            .next_action(
                "correct the port. In a URI, write a / in the password as %2F, a ? as %3F, \
                 an @ as %40 and a % as %25",
            )
        })?);
    }
    if parsed.len() == 1 {
        Ok(vec![parsed[0]; host_count])
    } else if parsed.len() == host_count {
        Ok(parsed)
    } else {
        Err(Diagnostic::new(
            DiagnosticKind::Config,
            format!(
                "port count ({}) does not match host count ({host_count})",
                parsed.len()
            ),
            "resolving the connection target",
        )
        .likely_cause("when multiple ports are specified, there must be one port for every host")
        .next_action("supply one port for all hosts or one comma-separated port per host"))
    }
}

/// Chooses a default `sslmode` from where the server is.
///
/// A remote database defaults to full verification. A local one defaults to
/// `prefer`, because local sockets and loopback are not exposed to the network
/// and requiring certificates there would only teach users to turn checks off.
/// If any candidate endpoint is remote, `verify-full` is required.
fn default_sslmode(endpoints: &[Endpoint], notes: &mut Vec<ResolutionNote>) -> SslMode {
    if endpoints.iter().all(|ep| ep.host.is_local()) {
        SslMode::Prefer
    } else {
        notes.push(ResolutionNote {
            subject: "sslmode".into(),
            message: "defaulting to verify-full for a remote host".into(),
        });
        SslMode::VerifyFull
    }
}

fn default_user() -> Option<String> {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .filter(|v| !v.is_empty())
}

/// Refuses what [`REFUSED_PARAMETERS`] lists, naming where each one came from.
fn reject_unsupported_parameters(
    parsed: &BTreeMap<String, String>,
    service: &BTreeMap<String, String>,
    env: &EnvSnapshot,
) -> Result<(), Diagnostic> {
    let mut offenders = Vec::new();
    let mut address = false;
    for known in REFUSED_PARAMETERS {
        let given = parsed.get(known.key).or_else(|| service.get(known.key));
        let Some(value) = given.or_else(|| env.values.get(known.variable)) else {
            continue;
        };
        // libpq reads an empty value as not given.
        let value = value.trim();
        if value.is_empty() || known.harmless.iter().any(|v| v.eq_ignore_ascii_case(value)) {
            continue;
        }
        address |= known.key == "hostaddr";
        offenders.push(if given.is_some() {
            known.key.to_owned()
        } else {
            format!("{} (from {})", known.key, known.variable)
        });
    }
    if offenders.is_empty() {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Config,
        format!(
            "{} connection parameter(s) are not supported yet: {}",
            offenders.len(),
            offenders.join(", ")
        ),
        "resolving the connection target",
    )
    .likely_cause(
        "going on without them would give you weaker protection than you asked for, or another \
         server",
    )
    .next_action(if address {
        "remove them or unset the variable, and give the address as the host. TLS then checks \
         the certificate against the address"
    } else {
        "remove them or unset the variable, or use psql for this connection"
    }))
}

fn collect_unsupported_notes(parsed: &BTreeMap<String, String>, notes: &mut Vec<ResolutionNote>) {
    for key in parsed.keys() {
        if !SUPPORTED_KEYS.contains(&key.as_str())
            && !REFUSED_PARAMETERS.iter().any(|known| known.key == key)
        {
            notes.push(ResolutionNote {
                subject: key.clone(),
                message: NOT_APPLIED.into(),
            });
        }
    }
}

/// Parses either a `postgres://` URI or a libpq keyword/value string.
pub fn parse_connection_string(input: &str) -> Result<BTreeMap<String, String>, Diagnostic> {
    let trimmed = input.trim();
    if trimmed.starts_with("postgres://") || trimmed.starts_with("postgresql://") {
        parse_uri(trimmed)
    } else if trimmed.contains('=') {
        parse_keyword_value(trimmed)
    } else if trimmed.is_empty() {
        Ok(BTreeMap::new())
    } else if reads_as_a_connection(trimmed) {
        // A database name in this place would be repeated in messages, with
        // whatever password the URI holds.
        Err(malformed(
            "it does not start with postgres:// or postgresql://",
        ))
    } else {
        // A bare word is the database name, matching psql's positional argument.
        Ok(BTreeMap::from([("dbname".to_owned(), trimmed.to_owned())]))
    }
}

/// Whether a database name is more likely a connection string with a password: a
/// URI, one without its scheme such as `user:password@host/db`, or keywords.
fn reads_as_a_connection(name: &str) -> bool {
    name.contains("://")
        || name
            .split_once(':')
            .is_some_and(|(_, rest)| rest.contains('@'))
        || crate::diagnostics::redact_text(name) != name
}

fn parse_uri(uri: &str) -> Result<BTreeMap<String, String>, Diagnostic> {
    let mut out = BTreeMap::new();
    let rest = uri
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or_default();

    let (authority_and_path, query) = match rest.split_once('?') {
        Some((left, right)) => (left, Some(right)),
        None => (rest, None),
    };
    let (authority, path) = match authority_and_path.split_once('/') {
        Some((left, right)) => (left, Some(right)),
        None => (authority_and_path, None),
    };

    let host_part = match authority.rsplit_once('@') {
        Some((userinfo, host_part)) => {
            let (user, password) = match userinfo.split_once(':') {
                Some((u, p)) => (u, Some(p)),
                None => (userinfo, None),
            };
            if !user.is_empty() {
                out.insert("user".to_owned(), percent_decode(user, "user name")?);
            }
            if let Some(password) = password {
                out.insert("password".to_owned(), percent_decode(password, "password")?);
            }
            host_part
        }
        None => authority,
    };

    if !host_part.is_empty() {
        let segments: Vec<&str> = host_part.split(',').collect();
        let multi = segments.len() > 1;
        let mut hosts: Vec<String> = Vec::with_capacity(segments.len());
        let mut ports: Vec<Option<String>> = Vec::with_capacity(segments.len());

        for segment in segments {
            if segment.is_empty() {
                return Err(malformed("empty host in connection URI"));
            }
            if let Some(after_open) = segment.strip_prefix('[') {
                let Some((host, rest)) = after_open.split_once(']') else {
                    return Err(malformed("unterminated IPv6 address"));
                };
                if host.is_empty() {
                    return Err(malformed("empty IPv6 host in connection URI"));
                }
                let port = if rest.is_empty() {
                    None
                } else if let Some(port) = rest.strip_prefix(':') {
                    Some(port.to_owned())
                } else {
                    return Err(malformed("unexpected characters after IPv6 address"));
                };
                hosts.push(host.to_owned());
                ports.push(port);
            } else if segment.matches(':').count() == 1
                && let Some((host, port)) = segment.rsplit_once(':')
            {
                if host.is_empty() && multi {
                    return Err(malformed("empty host in connection URI"));
                }
                if !host.is_empty() {
                    hosts.push(percent_decode(host, "host")?);
                }
                ports.push(Some(port.to_owned()));
            } else {
                // Zero colons (host name / IPv4) or more than one colon without
                // brackets (an unbracketed IPv6 literal): never split on ':'.
                hosts.push(percent_decode(segment, "host")?);
                ports.push(None);
            }
        }

        if !hosts.is_empty() {
            out.insert("host".to_owned(), hosts.join(","));
        }
        if ports.iter().any(Option::is_some) {
            let port_list: Vec<String> = ports
                .into_iter()
                .map(|port| port.unwrap_or_else(|| DEFAULT_PORT.to_string()))
                .collect();
            out.insert("port".to_owned(), port_list.join(","));
        }
    }

    if let Some(path) = path.filter(|p| !p.is_empty()) {
        // The rest of a password that holds a raw `/` lands here, and the part
        // before it was read as a port.
        if path.contains('@') {
            return Err(misplaced_userinfo());
        }
        out.insert("dbname".to_owned(), percent_decode(path, "database name")?);
    }

    if let Some(query) = query {
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = key.to_ascii_lowercase();
            // As above, for a password that holds a raw `?`.
            let known = SUPPORTED_KEYS.contains(&key.as_str());
            if key.contains('@') || (value.contains('@') && !known) {
                return Err(misplaced_userinfo());
            }
            out.insert(key, percent_decode(value, "parameter value")?);
        }
    }

    Ok(out)
}

/// Parses `key=value` pairs, honouring single quotes and backslash escapes.
fn parse_keyword_value(input: &str) -> Result<BTreeMap<String, String>, Diagnostic> {
    let mut out = BTreeMap::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let key = input[key_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if key.is_empty() || bytes.get(i) != Some(&b'=') {
            return Err(malformed("expected key=value"));
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }

        let mut value = String::new();
        if bytes.get(i) == Some(&b'\'') {
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                match bytes[i] {
                    b'\\' if i + 1 < bytes.len() => {
                        let next = next_boundary(input, i + 1);
                        value.push_str(&input[i + 1..next]);
                        i = next;
                    }
                    b'\'' => {
                        i += 1;
                        closed = true;
                        break;
                    }
                    _ => {
                        let next = next_boundary(input, i);
                        value.push_str(&input[i..next]);
                        i = next;
                    }
                }
            }
            if !closed {
                return Err(malformed("unterminated quoted value"));
            }
        } else {
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                }
                let next = next_boundary(input, i);
                value.push_str(&input[i..next]);
                i = next;
            }
        }
        out.insert(key, value);
    }
    Ok(out)
}

fn next_boundary(input: &str, i: usize) -> usize {
    let mut next = i + 1;
    while next < input.len() && !input.is_char_boundary(next) {
        next += 1;
    }
    next.min(input.len())
}

/// Says what is wrong with a connection string without repeating any of it.
///
/// What is malformed cannot be redacted with confidence: the mistake can be the
/// very character that would have shown where the password ends.
fn malformed(reason: &str) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Config,
        format!("connection string could not be parsed: {reason}"),
        "reading the connection string",
    )
    .likely_cause("the string is neither a postgres:// URI nor libpq key=value pairs")
    .next_action("use postgres://user@host:5432/dbname, or host=... port=... dbname=...")
}

fn misplaced_userinfo() -> Diagnostic {
    malformed("there is an @ after the host")
        .likely_cause("the user name or password holds a character that ends that part of a URI")
        .next_action("in a password or a name, write / as %2F, ? as %3F, @ as %40 and % as %25")
}

/// Decodes one part of a URI. `part` names it for a refusal, which never repeats it.
fn percent_decode(input: &str, part: &str) -> Result<String, Diagnostic> {
    if !input.contains('%') {
        return Ok(input.to_owned());
    }
    let invalid = || {
        malformed(&format!("the {part} holds a % that is not a valid escape"))
            .likely_cause("in a URI, a % starts an escape of two hexadecimal digits")
            .next_action(format!("write a % in the {part} as %25"))
    };
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let value = input
                .get(i + 1..i + 3)
                .filter(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .ok_or_else(invalid)?;
            out.push(value);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| invalid())
}

#[cfg(test)]
mod tests;
