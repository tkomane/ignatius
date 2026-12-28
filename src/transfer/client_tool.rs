//! What `pg_dump` and `pg_restore` are told about the server.
//!
//! The tools connect through libpq, which has defaults and a configuration of
//! its own. Everything Ignatius resolved is therefore handed over explicitly,
//! above all the TLS policy, and what libpq would otherwise read from the
//! environment and prefer is taken away. The child then reaches the server that
//! was named, with the protection that was asked for, or it fails.

use crate::connection::target::NO_CONNECT_LIMIT;
use crate::connection::{ConnectionTarget, Host, SslMode, TargetSessionAttrs};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::query::identifiers::quote_identifier;
use std::path::Path;

/// Variables that would override what is passed to the tool.
///
/// A service file outranks the variables set here, and `PGHOSTADDR` replaces the
/// address of the host that was named. Ignatius has already resolved the service.
pub const REMOVED_VARIABLES: [&str; 3] = ["PGSERVICE", "PGHOSTADDR", "PGPASSWORD"];

/// The first client release that can use the system's trust store.
const SYSTEM_ROOTS_SINCE: u32 = 16;

/// The release that added `transaction_timeout`, to the server and to the
/// settings `pg_restore` sends.
const TRANSACTION_TIMEOUT_SINCE: u32 = 17;

/// How a client tool reaches the server. Holds no secret.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolConnection {
    /// Host names or socket directories, comma separated as libpq reads them.
    pub host: Option<String>,
    /// One port for each host, comma separated.
    pub port: Option<String>,
    /// Role name.
    pub user: Option<String>,
    /// Variables for the child process, in the order they are shown.
    pub environment: Vec<(String, String)>,
}

impl ToolConnection {
    /// The connection for a resolved target.
    ///
    /// # Errors
    ///
    /// Refuses `verify-ca` without a root certificate file. libpq cannot check a
    /// chain against the system's trust store in that mode, and a weaker check
    /// is not used in its place.
    pub fn for_target(target: &ConnectionTarget) -> Result<Self, Diagnostic> {
        let hosts: Vec<String> = target
            .endpoints
            .iter()
            .map(|endpoint| host_text(&endpoint.host))
            .collect();
        let ports: Vec<String> = target
            .endpoints
            .iter()
            .map(|endpoint| endpoint.port.to_string())
            .collect();

        let mut environment = Vec::new();
        let mut set = |name: &str, value: String| environment.push((name.to_owned(), value));
        set("PGSSLMODE", target.sslmode.as_str().to_owned());
        let over_network = target
            .endpoints
            .iter()
            .any(|endpoint| matches!(endpoint.host, Host::Tcp(_)));
        if let Some(path) = &target.root_cert {
            set("PGSSLROOTCERT", path_text(path)?);
        } else if over_network && target.sslmode == SslMode::VerifyCa {
            return Err(Diagnostic::new(
                DiagnosticKind::Tls,
                "sslmode=verify-ca needs sslrootcert here; nothing was sent",
                "passing the TLS policy to the PostgreSQL client tools",
            )
            .likely_cause(
                "pg_dump and pg_restore can use the system's trust store only with verify-full",
            )
            .next_action("pass sslrootcert with the certificate authority, or use verify-full"));
        } else if over_network && target.sslmode == SslMode::VerifyFull {
            set("PGSSLROOTCERT", "system".to_owned());
        }
        if let Some(path) = &target.client_cert {
            set("PGSSLCERT", path_text(path)?);
        }
        if let Some(path) = &target.client_key {
            set("PGSSLKEY", path_text(path)?);
        }
        if target.withhold_client_cert {
            set("PGSSLCERTMODE", "disable".to_owned());
        }
        if target.sslmode.requires_tls() {
            // Otherwise libpq prefers Kerberos encryption, whatever sslmode says.
            set("PGGSSENCMODE", "disable".to_owned());
        }
        if target.target_session_attrs != TargetSessionAttrs::Any {
            set(
                "PGTARGETSESSIONATTRS",
                target.target_session_attrs.as_str().to_owned(),
            );
        }
        set(
            "PGCONNECT_TIMEOUT",
            if target.connect_timeout == NO_CONNECT_LIMIT {
                "0".to_owned()
            } else {
                target.connect_timeout.as_secs().to_string()
            },
        );
        if let Some(path) = per_host_passwords(target) {
            set("PGPASSFILE", path_text(path)?);
        }

        Ok(Self {
            host: Some(hosts.join(",")),
            port: Some(ports.join(",")),
            user: Some(target.user.clone()),
            environment,
        })
    }

    /// Whether the tool must be able to use the system's trust store.
    #[must_use]
    pub fn needs_system_roots(&self) -> bool {
        self.environment
            .iter()
            .any(|(name, value)| name == "PGSSLROOTCERT" && value == "system")
    }

    pub(super) fn push_arguments(&self, args: &mut Vec<String>) {
        for (flag, value) in [("-h", &self.host), ("-p", &self.port), ("-U", &self.user)] {
            if let Some(value) = value {
                args.push(flag.to_owned());
                args.push(value.clone());
            }
        }
    }
}

/// The one password to pass to the tool, or `None` when it reads them itself.
#[must_use]
pub fn tool_password(target: &ConnectionTarget) -> Option<&str> {
    use secrecy::ExposeSecret;

    if per_host_passwords(target).is_some() {
        return None;
    }
    target
        .password
        .as_ref()
        .map(|password| password.expose_secret())
}

/// The password file, when each of several hosts can have a line of its own.
fn per_host_passwords(target: &ConnectionTarget) -> Option<&Path> {
    if target.endpoints.len() < 2 || target.explicit_password {
        return None;
    }
    target.passfile.as_deref()
}

/// Refuses a tool too old for the system's trust store, which would look for a
/// file of that name instead.
///
/// # Errors
///
/// Names the version found and the ways out.
pub fn check_system_roots(
    connection: &ToolConnection,
    tool: &str,
    version: u32,
) -> Result<(), Diagnostic> {
    if !connection.needs_system_roots() || version >= SYSTEM_ROOTS_SINCE {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Tls,
        format!("{tool} {version} cannot verify this server's certificate; nothing was sent"),
        "passing the TLS policy to the PostgreSQL client tools",
    )
    .likely_cause(format!(
        "it can use the system's trust store only from version {SYSTEM_ROOTS_SINCE}"
    ))
    .next_action(format!(
        "pass sslrootcert with the certificate authority, or install the PostgreSQL {SYSTEM_ROOTS_SINCE} client tools or later"
    )))
}

/// Whether this `pg_restore` sends a setting that this server does not know.
///
/// From version 17 it sends `SET transaction_timeout = 0` to every server. An
/// older server refuses that one statement and nothing else is wrong.
#[must_use]
pub const fn sends_unknown_setting(tool: u32, server: u32) -> bool {
    tool >= TRANSACTION_TIMEOUT_SINCE && server < TRANSACTION_TIMEOUT_SINCE
}

/// What the messages of one `pg_restore` run add up to.
///
/// Read line by line, because a verbose run can print without end. The messages
/// must be in English, which `LC_ALL=C` sees to.
#[derive(Debug, Default)]
pub struct RestoreMessages {
    setting_sent: bool,
    last: String,
}

impl RestoreMessages {
    /// Takes the next line the tool printed on standard error.
    pub fn read(&mut self, line: &str) {
        self.setting_sent |= line == UNKNOWN_SETTING;
        if !line.trim().is_empty() {
            line.clone_into(&mut self.last);
        }
    }

    /// How many errors the tool counted and went on after. It prints this last,
    /// and only when it reached the end of the archive.
    #[must_use]
    pub fn errors_ignored(&self) -> Option<u64> {
        self.last.strip_prefix(ERRORS_IGNORED)?.parse().ok()
    }

    /// Whether the unknown setting is the only thing that went wrong, in a run
    /// for which [`sends_unknown_setting`] holds.
    ///
    /// That statement always fails, once, so a count of one leaves room for no
    /// other error. The text of an error comes from the server or the archive,
    /// so on its own it proves nothing here.
    #[must_use]
    pub fn only_the_unknown_setting_failed(&self) -> bool {
        self.setting_sent && self.errors_ignored() == Some(1)
    }
}

/// The line `pg_restore` prints under the error for the unknown setting.
pub const UNKNOWN_SETTING: &str = "Command was: SET transaction_timeout = 0;";

const ERRORS_IGNORED: &str = "pg_restore: warning: errors ignored on restore: ";

/// The major version at the start of a version such as `18.7 (Debian 18.7-1)`.
#[must_use]
pub fn major_version(text: &str) -> Option<u32> {
    let digits = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text[..digits].parse().ok()
}

/// The major version in what `pg_dump --version` prints, such as
/// `pg_dump (PostgreSQL) 18.7`.
#[must_use]
pub fn tool_major_version(printed: &str) -> Option<u32> {
    major_version(printed.split_once(") ")?.1)
}

/// The database an archive was made from, out of `pg_restore --list`.
#[must_use]
pub fn archive_database(listing: &str) -> Option<&str> {
    listing
        .lines()
        .take_while(|line| line.starts_with(';'))
        .find_map(|line| line.strip_prefix(";     dbname: "))
}

/// A database name as the tools' `-d` takes it.
///
/// They read a name that holds `=`, or starts like a URI, as a connection string,
/// which could replace the host and the TLS policy.
#[must_use]
pub fn database_argument(name: &str) -> String {
    let read_as_connection =
        name.contains('=') || name.starts_with("postgres://") || name.starts_with("postgresql://");
    if read_as_connection {
        let escaped = name.replace('\\', "\\\\").replace('\'', "\\'");
        format!("dbname='{escaped}'")
    } else {
        name.to_owned()
    }
}

/// A schema name as a `pg_dump` pattern that matches it alone.
///
/// Unquoted, a pattern folds to lower case and gives `*` and `.` a meaning. Text
/// that opens with a quote is passed as typed.
#[must_use]
pub fn exact_schema_pattern(name: &str) -> String {
    if name.starts_with('"') {
        name.to_owned()
    } else {
        quote_identifier(name)
    }
}

/// A table name as a `pg_dump` pattern, read as `export` reads one: as typed when
/// it opens with a quote or holds a dot, and exactly otherwise.
#[must_use]
pub fn exact_table_pattern(name: &str) -> String {
    if name.contains('.') {
        name.to_owned()
    } else {
        exact_schema_pattern(name)
    }
}

/// A command line that a shell reads back as these arguments.
#[must_use]
pub fn display_command(command: &str, args: &[String]) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-./:,@%+=".contains(c);
    let mut line = command.to_owned();
    for arg in args {
        line.push(' ');
        if !arg.is_empty() && arg.chars().all(plain) {
            line.push_str(arg);
        } else {
            line.push_str(&format!("'{}'", arg.replace('\'', r"'\''")));
        }
    }
    line
}

fn host_text(host: &Host) -> String {
    match host {
        Host::Tcp(name) => name.clone(),
        Host::Socket(directory) => directory.display().to_string(),
    }
}

/// A path as text, refused when it cannot be passed on exactly.
fn path_text(path: &Path) -> Result<String, Diagnostic> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("the path {} is not valid Unicode", path.display()),
            "passing the connection to the PostgreSQL client tools",
        )
        .next_action("use a path that is valid Unicode")
    })
}
