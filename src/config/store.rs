//! Reading, validating, migrating and atomically writing configuration.
//!
//! Rules that hold for every write:
//!
//! - Writes go to a temporary file in the same directory, are flushed and synced,
//!   then renamed over the target. A crash mid-write leaves the old file intact.
//! - The file is restricted to its owner where the platform allows it.
//! - A migration takes a timestamped backup before it changes anything.
//! - Nothing is migrated implicitly. Loading reports that a migration is needed;
//!   the user runs `config migrate` when they choose to.

use crate::config::paths::Paths;
use crate::config::schema::{CURRENT_SCHEMA_VERSION, Config, PendingConfig};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// Where the loaded configuration came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigSource {
    /// No file exists; built-in defaults are in use.
    Defaults,
    /// Values were read from `config.toml`.
    File,
}

/// A successfully loaded configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The effective configuration.
    pub config: Config,
    /// Validated palettes bound to the configuration admitted by this load.
    pub themes: crate::ui::theme::ValidatedThemes,
    /// Whether it came from a file or from defaults.
    pub source: ConfigSource,
    /// Set when the file's schema is older than this build understands.
    pub pending_migration: Option<(u32, u32)>,
}

/// Loads configuration, or returns a diagnostic explaining exactly what is wrong.
///
/// A missing file is not an error: the product works on first run with no
/// configuration at all.
pub fn load(paths: &Paths) -> Result<Loaded, Diagnostic> {
    let path = &paths.config_file;
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            let themes = resolve_themes(&config)?;
            return Ok(Loaded {
                config,
                themes,
                source: ConfigSource::Defaults,
                pending_migration: None,
            });
        }
        Err(err) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Config,
                format!("could not read {}", path.display()),
                "loading configuration",
            )
            .likely_cause(err.to_string())
            .next_action(format!(
                "check the file's permissions, or move it aside to start from defaults: {}",
                path.display()
            ))
            .technical("Path", path.display().to_string()));
        }
    };

    let pending: PendingConfig = toml::from_str(&text).map_err(|err| {
        let mut diagnostic = Diagnostic::new(
            DiagnosticKind::Config,
            "configuration file is not valid",
            "parsing configuration",
        )
        .likely_cause(err.message().to_owned())
        .next_action(format!(
            "fix the file and re-run `{} config validate`, or move it aside to start from defaults",
            crate::branding::BINARY_NAME
        ))
        .technical("Path", path.display().to_string());
        if let Some(span) = err.span() {
            let line = 1 + text[..span.start.min(text.len())].matches('\n').count();
            diagnostic = diagnostic.technical("Line", line.to_string());
        }
        diagnostic
    })?;

    let pending_migration = (pending.schema_version < CURRENT_SCHEMA_VERSION)
        .then_some((pending.schema_version, CURRENT_SCHEMA_VERSION));

    let issues = pending.validate();
    if !issues.is_empty() {
        let mut diagnostic = Diagnostic::new(
            DiagnosticKind::Config,
            format!("{} setting(s) are out of range", issues.len()),
            "validating configuration",
        )
        .likely_cause(format!("{}: {}", issues[0].path, issues[0].message))
        .next_action(issues[0].suggestion.clone())
        .technical("Path", path.display().to_string());
        for issue in &issues {
            diagnostic = diagnostic.technical(issue.path.clone(), issue.message.clone());
        }
        return Err(diagnostic);
    }

    let (config, themes) = pending.resolve().map_err(Diagnostic::from_theme_refusal)?;
    Ok(Loaded {
        config,
        themes,
        source: ConfigSource::File,
        pending_migration,
    })
}

fn resolve_themes(config: &Config) -> Result<crate::ui::theme::ValidatedThemes, Diagnostic> {
    crate::ui::theme::ValidatedThemes::resolve(config.ui.theme, config.theme.as_ref())
        .map_err(Diagnostic::from_theme_refusal)
}

/// What a migration did, or would do under `--dry-run`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    /// Schema version found in the file.
    pub from_version: u32,
    /// Schema version after migration.
    pub to_version: u32,
    /// Human-readable steps applied, in order.
    pub steps: Vec<String>,
    /// Backup written before the change, when one was needed.
    pub backup: Option<std::path::PathBuf>,
    /// True when nothing was written because nothing needed to change.
    pub no_op: bool,
    /// True when this was a dry run.
    pub dry_run: bool,
}

/// Migrates the configuration file to the current schema version.
///
/// Safe to run repeatedly: an already-current file is reported as a no-op and
/// nothing is written.
pub fn migrate(paths: &Paths, dry_run: bool) -> Result<MigrationReport, Diagnostic> {
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    migrate_at(paths, dry_run, &stamp)
}

fn migrate_at(paths: &Paths, dry_run: bool, stamp: &str) -> Result<MigrationReport, Diagnostic> {
    migrate_with_backup_writer(paths, dry_run, stamp, |file, contents| {
        file.write_all(contents)
    })
}

fn migrate_with_backup_writer(
    paths: &Paths,
    dry_run: bool,
    stamp: &str,
    write_backup: impl FnOnce(&mut fs::File, &[u8]) -> io::Result<()>,
) -> Result<MigrationReport, Diagnostic> {
    let path = &paths.config_file;
    if !path.exists() {
        return Ok(MigrationReport {
            from_version: CURRENT_SCHEMA_VERSION,
            to_version: CURRENT_SCHEMA_VERSION,
            steps: vec!["no configuration file exists; defaults are already current".into()],
            backup: None,
            no_op: true,
            dry_run,
        });
    }

    let loaded_text = fs::read_to_string(path).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("could not read {}", path.display()),
            "migrating configuration",
        )
        .likely_cause(err.to_string())
        .next_action("check the file's permissions")
    })?;

    let pending: PendingConfig = toml::from_str(&loaded_text).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Config,
            "configuration file is not valid, so it cannot be migrated",
            "migrating configuration",
        )
        .likely_cause(err.message().to_owned())
        .next_action(format!(
            "fix the syntax first: `{} config validate`",
            crate::branding::BINARY_NAME
        ))
    })?;

    let from_version = pending.schema_version;
    if from_version > CURRENT_SCHEMA_VERSION {
        return Err(Diagnostic::new(
            DiagnosticKind::Config,
            format!(
                "file uses schema version {from_version}, newer than this build understands ({CURRENT_SCHEMA_VERSION})"
            ),
            "migrating configuration",
        )
        .likely_cause("the file was written by a newer version of the product")
        .next_action("upgrade Ignatius; downgrading a configuration file is not supported")
        .technical("Path", path.display().to_string()));
    }

    let (mut config, _themes) = pending.resolve().map_err(Diagnostic::from_theme_refusal)?;
    if from_version == CURRENT_SCHEMA_VERSION {
        return Ok(MigrationReport {
            from_version,
            to_version: CURRENT_SCHEMA_VERSION,
            steps: vec![format!(
                "already at schema version {CURRENT_SCHEMA_VERSION}"
            )],
            backup: None,
            no_op: true,
            dry_run,
        });
    }

    let mut steps = Vec::new();
    // Step 0 -> 1: a file written by hand has no schema_version. Stamping it makes
    // future migrations possible without guessing.
    if config.schema_version == 0 {
        config.schema_version = 1;
        steps.push("stamped schema_version = 1 on a file that had none".into());
    }

    if dry_run {
        return Ok(MigrationReport {
            from_version,
            to_version: config.schema_version,
            steps,
            backup: None,
            no_op: false,
            dry_run,
        });
    }

    let backup = backup_configuration(path, loaded_text.as_bytes(), stamp, write_backup)?;

    let rendered = toml::to_string_pretty(&config).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Internal,
            "could not render the migrated configuration",
            "migrating configuration",
        )
        .likely_cause(err.to_string())
        .next_action("report this with the backup file's contents")
    })?;

    write_atomic(path, &rendered).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Config,
            "could not write the migrated configuration",
            "migrating configuration",
        )
        .likely_cause(err.to_string())
        .next_action(format!(
            "the previous file is intact at {}; restore it if needed",
            backup.display()
        ))
    })?;

    Ok(MigrationReport {
        from_version,
        to_version: config.schema_version,
        steps,
        backup: Some(backup),
        no_op: false,
        dry_run,
    })
}

/// A starter configuration file: every default, written out, with the parts
/// that are worth knowing about shown as comments rather than hidden in a
/// manual.
///
/// A test parses this and compares it with [`Config::default`], so the file the
/// product hands someone is always one this build accepts and always says what
/// this build actually does.
pub const TEMPLATE: &str = r##"# Ignatius configuration.
#
# Every value here is this build's default, written out so it can be changed.
# `ignatius config paths` says where this file and the local state live, and
# `ignatius config validate` checks it.
#
# No password belongs in this file. Passwords come from a password file
# (~/.pgpass), the environment, a connection string, or the prompt.

schema_version = 1

[ui]
# comfortable, compact. Changes only the interactive presentation.
density = "comfortable"
# atelier (default), paper, dark, light, high-contrast, field-industrial, material, custom, auto. custom needs the optional [theme] below.
theme = "atelier"
# auto, unicode, ascii, nerd-font. nerd-font is never chosen automatically:
# whether your font carries the icons cannot be detected from in here.
glyphs = "auto"
# auto, always, never
color = "auto"
# auto, truecolor, 256, 16. 16-colour and below do not paint surfaces.
color-depth = "auto"
# Mouse reporting is on by default. Hold Shift for terminal selection, or set false.
mouse = true
# Replaces animated feedback with static text.
reduced-motion = false
# Opens a local schema-completion menu while typing. Ctrl+K, then Space, always opens it.
completion = true

[query]
# Rows the interactive grid keeps in memory. Reaching this is always reported,
# never hidden. Export streams to disk and is not affected by it.
max-buffered-rows = 10000
# statement_timeout for the session, in milliseconds. 0 leaves the server's own.
statement-timeout-ms = 0

[connection]
connect-timeout-seconds = 10
application-name = "ignatius"
# Default session statement_timeout, lock_timeout, and idle_in_transaction_session_timeout in seconds. 0 leaves the server's own.
statement-timeout-seconds = 0
lock-timeout-seconds = 0
idle-in-transaction-session-timeout-seconds = 0

[history]
# Statements that have run, kept on this machine only. A statement mentioning a
# credential is never recorded whatever this says.
enabled = true
max-entries = 1000

[clipboard]
# Sends explicitly copied values through the terminal using OSC 52. The
# terminal, SSH path, or multiplexer may observe or retain the value.
osc52 = false

# Optional custom theme. Keep the whole example commented to use defaults.
# [theme]
# extends = "dark"
# danger = "#F38BA8"

# Named connections. `ignatius connect @orders-prod` uses one.
#
# The classification is the point: written down once, the production write guard
# applies every time.
#
# [profiles.orders-prod]
# host = "db.example.net"
# port = 6432
# dbname = "orders"
# user = "app"
# sslmode = "verify-full"
# environment = "production"
# read-only = false
# description = "the one to be careful with"
# auth = "entra"

# Cloud identity. A short-lived token is obtained by running that cloud's own
# tool and presented as the password, so nothing is stored and nothing expires
# in a file. `entra`, `aws` and `gcp` are built in; the connection is refused
# unless the transport is encrypted, because a bearer token is usable by whoever
# sees it.
#
# This section is only needed for a cloud this build does not know, or when one
# of them changes its tool. The command is run directly, never through a shell,
# and {host}, {port}, {user} and {database} are substituted whole.
#
# [auth.providers.my-cloud]
# command = ["my-cli", "db-token", "--host", "{host}", "--user", "{user}"]
# json-field = "accessToken"   # omit when the whole output is the token
# timeout-seconds = 60
# remedy = "sign in with `my-cli login`"

# Key bindings, by action name. Naming an action replaces its defaults.
# `docs/design/keymap.md` lists every action and how keys are written.
#
# [keys]
# run-buffer = ["f2", "ctrl+r"]
"##;

/// Writes the starter file, atomically and with the same permissions as any
/// other configuration write.
pub fn write_template(paths: &Paths) -> Result<(), Diagnostic> {
    write_atomic(&paths.config_file, TEMPLATE).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("could not write {}", paths.config_file.display()),
            "writing a starter configuration file",
        )
        .likely_cause(err.to_string())
        .next_action("check permissions and free space in the configuration directory")
    })
}

/// Writes the configuration file atomically, creating the directory if needed.
pub fn save(paths: &Paths, config: &Config) -> Result<(), Diagnostic> {
    let _themes = resolve_themes(config)?;
    let rendered = toml::to_string_pretty(config).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Internal,
            "could not render configuration",
            "saving configuration",
        )
        .likely_cause(err.to_string())
    })?;
    write_atomic(&paths.config_file, &rendered).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("could not write {}", paths.config_file.display()),
            "saving configuration",
        )
        .likely_cause(err.to_string())
        .next_action("check permissions and free space in the configuration directory")
    })
}

/// Writes `contents` to `path` atomically: temp file, flush, sync, rename.
fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let _ = crate::platform::restrict_to_owner(dir);

    crate::platform::write_atomic(path, contents.as_bytes())
}

/// Backs up the exact parsed bytes without reopening the configuration source.
fn backup_configuration(
    path: &Path,
    contents: &[u8],
    stamp: &str,
    write_backup: impl FnOnce(&mut fs::File, &[u8]) -> io::Result<()>,
) -> Result<std::path::PathBuf, Diagnostic> {
    for counter in 0..128 {
        let candidate = backup_candidate(path, stamp, counter);
        let mut file = match crate::platform::create_private_file(&candidate) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(backup_failure(&candidate, &error)),
        };
        let result = write_backup(&mut file, contents)
            .and_then(|()| file.flush())
            .and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = result {
            let mut diagnostic = backup_failure(&candidate, &error);
            if let Err(cleanup) = fs::remove_file(&candidate) {
                diagnostic = diagnostic.technical("Partial backup cleanup", cleanup.to_string());
            }
            return Err(diagnostic);
        }
        return Ok(candidate);
    }
    Err(backup_failure(
        &backup_candidate(path, stamp, 127),
        &io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not reserve a new configuration backup after 128 attempts",
        ),
    ))
}

fn backup_candidate(path: &Path, stamp: &str, counter: u32) -> std::path::PathBuf {
    if counter == 0 {
        path.with_extension(format!("toml.{stamp}.bak"))
    } else {
        path.with_extension(format!("toml.{stamp}-{counter}.bak"))
    }
}

fn backup_failure(path: &Path, error: &io::Error) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Config,
        "could not write a backup, so nothing was migrated",
        "backing up configuration before migration",
    )
    .likely_cause(error.to_string())
    .next_action("free space or fix permissions in the configuration directory, then retry")
    .technical("Backup", path.display().to_string())
}

#[cfg(test)]
mod tests;
