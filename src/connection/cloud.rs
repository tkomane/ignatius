//! Short-lived credentials obtained from a cloud's own command-line tool.
//!
//! Azure, AWS and Google Cloud authenticate a PostgreSQL connection the same
//! way, which is the only reason one implementation serves all three honestly:
//! a tool returns a bearer token, the token is presented as the password, and
//! the transport must be encrypted. Only the command differs, so the command is
//! data rather than code and configuration can define its own.
//!
//! Two rules hold everywhere in this module and are worth stating before the
//! types:
//!
//! - **Nothing is fetched for a connection that could be unencrypted.** The
//!   check happens before the program runs, so a misconfigured target costs
//!   nothing and reveals nothing. A bearer token on a plain connection is handed
//!   to anyone on the path, and unlike a password it is immediately usable
//!   elsewhere.
//! - **No shell, ever.** The command is an argument vector and the substitutions
//!   are whole elements, so a database named `; rm -rf /` is inert text.

use crate::connection::target::ConnectionTarget;
use crate::diagnostics::{Diagnostic, DiagnosticKind, redaction};
use secrecy::SecretString;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::time::Instant;

/// How long a provider's program may take before it is treated as hung.
///
/// Generous, because a first sign-in can be slow and a device-code flow slower,
/// and a timeout that fires during a legitimate login is worse than waiting.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Where the token is in a program's standard output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Extract {
    /// The whole of standard output, with surrounding whitespace removed.
    Raw,
    /// A named field of a JSON object printed on standard output.
    JsonField(String),
}

/// A way of obtaining a short-lived credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// The name used on a target and in configuration.
    pub name: String,
    /// The program and its arguments. Element zero is the program.
    pub command: Vec<String>,
    /// Where the token is in what the program prints.
    pub extract: Extract,
    /// How long to wait for it.
    pub timeout: Duration,
    /// What to suggest when the program fails, such as `az login`.
    pub remedy: String,
}

/// Non-secret provider facts suitable for a user-facing trust surface.
///
/// This is deliberately separate from [`Provider`]. A provider contains the
/// executable argument vector that the runtime uses; a presentation contains
/// only the small, safe subset that explains the route to a person. In
/// particular, it never copies an argument that could contain a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderPresentation {
    /// The configured provider name.
    pub name: String,
    /// A human-readable provider label.
    pub display_name: String,
    /// The executable that supplies the credential.
    pub command_name: String,
    /// A safe invocation hint for built-in providers, or a generic custom hint.
    pub invocation: String,
    /// Where the provider expects the credential in its output.
    pub extraction: String,
    /// The documented or provider-defined lifetime caveat.
    pub lifetime: String,
    /// The transport requirement for the route.
    pub transport: String,
    /// What a person should do if the provider cannot supply a credential.
    pub remedy: String,
}

impl Provider {
    /// Builds safe, display-only facts for the connection details surface.
    ///
    /// A provider value has no registry provenance. It shows its executable
    /// and extraction rule as configured facts and keeps its arguments hidden.
    /// Use [`presentation_registry`] to retain the provenance of registry entries.
    #[must_use]
    pub fn presentation(&self) -> ProviderPresentation {
        self.presentation_for_key(&self.name, false)
    }

    fn presentation_for_key(&self, name: &str, from_built_in: bool) -> ProviderPresentation {
        let (display_name, invocation, lifetime) = match (from_built_in, name) {
            (true, "entra") => (
                "Microsoft Entra ID".to_owned(),
                "az account get-access-token (OSS RDBMS resource)".to_owned(),
                "short-lived OAuth 2.0 token, typically 5-60 minutes".to_owned(),
            ),
            (true, "aws") => (
                "AWS IAM database authentication".to_owned(),
                "aws rds generate-db-auth-token".to_owned(),
                "short-lived signed token, valid for 15 minutes".to_owned(),
            ),
            (true, "gcp") => (
                "Google Cloud SQL IAM".to_owned(),
                "gcloud sql generate-login-token".to_owned(),
                "short-lived OAuth 2.0 token, valid for about 1 hour".to_owned(),
            ),
            _ => (
                format!("Configured provider {name:?}"),
                "configured provider command (arguments hidden)".to_owned(),
                "short-lived credential, lifetime defined by the provider".to_owned(),
            ),
        };

        let command_name = self
            .command
            .first()
            .cloned()
            .unwrap_or_else(|| "not configured".to_owned());
        let extraction = match &self.extract {
            Extract::Raw => "trimmed standard output".to_owned(),
            Extract::JsonField(field) => format!("JSON field {field:?}"),
        };
        let remedy = if self.remedy.trim().is_empty() {
            "check the provider command and its sign-in state".to_owned()
        } else {
            self.remedy.clone()
        };

        ProviderPresentation {
            name: name.to_owned(),
            display_name,
            command_name,
            invocation,
            extraction,
            lifetime,
            transport: "TLS required before a bearer token is requested".to_owned(),
            remedy,
        }
    }
}

/// The providers this build knows without being told.
///
/// Every command here is transcribed from the vendor's own documentation,
/// checked on 2026-08-16 and cited in `specs/011-cloud-identity/spec.md`. They
/// are defaults rather than law: a cloud can change its tool between our
/// releases, and configuration replaces any of these without waiting for one.
#[must_use]
pub fn built_in() -> Vec<Provider> {
    vec![
        Provider {
            name: "entra".into(),
            // Azure Database for PostgreSQL Flexible Server. The token is an
            // OAuth 2.0 access token for the OSS RDBMS resource, valid for
            // between 5 and 60 minutes.
            command: vec![
                "az".into(),
                "account".into(),
                "get-access-token".into(),
                "--resource-type".into(),
                "oss-rdbms".into(),
                "--output".into(),
                "json".into(),
            ],
            extract: Extract::JsonField("accessToken".into()),
            timeout: DEFAULT_TIMEOUT,
            remedy: "sign in with `az login`, and check the subscription with `az account show`"
                .into(),
        },
        Provider {
            name: "aws".into(),
            // RDS and Aurora IAM authentication. The token is a signed request
            // valid for 15 minutes. The region comes from the AWS CLI's own
            // configuration and environment, which is why it is not named here.
            command: vec![
                "aws".into(),
                "rds".into(),
                "generate-db-auth-token".into(),
                "--hostname".into(),
                "{host}".into(),
                "--port".into(),
                "{port}".into(),
                "--username".into(),
                "{user}".into(),
            ],
            extract: Extract::Raw,
            timeout: DEFAULT_TIMEOUT,
            remedy: "check credentials with `aws sts get-caller-identity`, and make sure a \
                     region is set - the token cannot be signed without one"
                .into(),
        },
        Provider {
            name: "gcp".into(),
            // Cloud SQL IAM database authentication. An OAuth 2.0 token with
            // the Cloud SQL Admin API scope, valid for one hour.
            command: vec!["gcloud".into(), "sql".into(), "generate-login-token".into()],
            extract: Extract::Raw,
            timeout: DEFAULT_TIMEOUT,
            remedy: "sign in with `gcloud auth login`, and check the project with \
                     `gcloud config list`"
                .into(),
        },
    ]
}

/// Every provider this run understands, built-ins first and configuration last.
///
/// Configuration replacing a built-in is deliberate and supported: a cloud may
/// change its tool between our releases, and waiting for a release to reach a
/// database is not an answer anyone should accept.
#[must_use]
pub fn registry(configured: &BTreeMap<String, Provider>) -> BTreeMap<String, Provider> {
    let mut all: BTreeMap<String, Provider> = built_in()
        .into_iter()
        .map(|provider| (provider.name.clone(), provider))
        .collect();
    for (name, provider) in configured {
        all.insert(name.clone(), provider.clone());
    }
    all
}

/// Projects the runtime registry into display-only facts.
///
/// The exact configured key supplies provenance even when its definition is
/// identical to a built-in. Only entries supplied by the built-ins get vendor
/// labels, invocation hints and lifetime claims.
#[must_use]
pub fn presentation_registry(
    configured: &BTreeMap<String, Provider>,
) -> BTreeMap<String, ProviderPresentation> {
    registry(configured)
        .into_iter()
        .map(|(name, provider)| {
            let view = provider.presentation_for_key(&name, !configured.contains_key(&name));
            (name, view)
        })
        .collect()
}

/// Looks a provider up by name, refusing an unknown one with the list.
pub fn find(
    registry: &BTreeMap<String, Provider>,
    name: &str,
) -> Result<Provider, Box<Diagnostic>> {
    registry.get(name).cloned().ok_or_else(|| {
        let known: Vec<&str> = registry.keys().map(String::as_str).collect();
        Box::new(
            Diagnostic::new(
                DiagnosticKind::Config,
                format!("unknown authentication provider {name:?}"),
                "resolving how to authenticate",
            )
            .likely_cause("the name is not a built-in one and configuration does not define it")
            .next_action(format!(
                "use one of: {}. Any other is defined under [auth.providers] in config.toml",
                known.join(", ")
            )),
        )
    })
}

/// Refuses a target that would let a bearer token travel unencrypted.
///
/// Separate from fetching, and called before it, so that the answer to "was the
/// token ever at risk" is "it was never asked for".
pub fn require_encryption(
    target: &ConnectionTarget,
    provider: &str,
) -> Result<(), Box<Diagnostic>> {
    if target.sslmode.requires_tls() {
        return Ok(());
    }
    Err(Box::new(
        Diagnostic::new(
            DiagnosticKind::Config,
            format!(
                "sslmode={} would allow an unencrypted connection, and {provider} authenticates \
                 with a bearer token",
                target.sslmode.as_str()
            ),
            "checking the transport before asking for a credential",
        )
        .likely_cause(
            "a token presented as a password is usable by anyone who sees it, so unlike a \
             password it may not be sent on a connection that might not be encrypted",
        )
        .next_action(
            "set sslmode=require or stronger. verify-full is what every cloud's own \
             documentation uses, and is the default for a target that is not loopback",
        )
        .technical("Provider", provider.to_owned())
        .technical("Requested sslmode", target.sslmode.as_str().to_owned()),
    ))
}

/// Gives a target the credential its provider supplies, if it names one.
///
/// The single place every path goes through, so that "did this connection get
/// its token" has one answer rather than seven. A target naming no provider is
/// returned untouched, which is what makes this safe to call unconditionally.
///
/// # Errors
///
/// When the provider is unknown, the transport would allow plain text, or the
/// credential could not be obtained. In none of those cases is a connection
/// attempted: there is nothing to attempt it with, and asking a person for a
/// password instead would be a lie about what is wrong.
pub async fn authenticate(
    target: ConnectionTarget,
    configured: &BTreeMap<String, Provider>,
) -> Result<ConnectionTarget, Box<Diagnostic>> {
    let Some(name) = target.auth.clone() else {
        return Ok(target);
    };
    let (provider, launch) = resolve_provider(&name, configured)?;
    let token = fetch_selected(&provider, &target, launch).await?;
    Ok(target.with_password(token))
}

/// Runs a provider's program and returns the credential it printed.
///
/// The token reaches this process on the program's standard output and goes
/// straight into a `SecretString`. It is never an environment variable and never
/// an argument, so it cannot appear in a process listing.
///
/// # Errors
///
/// When the program is absent, fails, times out, or prints nothing usable. No
/// message from here ever carries part of a token.
pub async fn fetch(
    provider: &Provider,
    target: &ConnectionTarget,
) -> Result<SecretString, Box<Diagnostic>> {
    // A standalone definition carries no trusted registry origin.
    fetch_selected(provider, target, Launch::Direct).await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Launch {
    Direct,
    BuiltInEntra,
    BuiltInGcp,
}

fn resolve_provider(
    name: &str,
    configured: &BTreeMap<String, Provider>,
) -> Result<(Provider, Launch), Box<Diagnostic>> {
    let provider = find(&registry(configured), name)?;
    let launch = match name {
        _ if configured.contains_key(name) => Launch::Direct,
        "entra" => Launch::BuiltInEntra,
        "gcp" => Launch::BuiltInGcp,
        _ => Launch::Direct,
    };
    Ok((provider, launch))
}

fn capture_command_output(command: &mut Command) -> &mut Command {
    command
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
}

const STDOUT_LIMIT: usize = 1024 * 1024;
const STDERR_LIMIT: usize = 64 * 1024;

struct ProviderOutput {
    status: ExitStatus,
    // None means the stream exceeded its limit. Never display or parse a prefix.
    stdout: Option<Vec<u8>>,
    stderr: Option<Vec<u8>>,
}

/// Drain even after overflow so the child can finish writing and report its status.
async fn read_complete(
    reader: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut complete = Some(Vec::new());
    let mut chunk = [0; 4096];
    loop {
        let count = match reader.read(&mut chunk).await {
            Ok(0) => return Ok(complete),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if let Some(bytes) = &mut complete {
            if count > limit - bytes.len() {
                complete = None;
            } else {
                bytes.extend_from_slice(&chunk[..count]);
            }
        }
    }
}

async fn collect_provider_output(mut child: Child) -> io::Result<ProviderOutput> {
    // Keep both pipe handles owned here until the wait and both drains complete.
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("provider stdout pipe unavailable"))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("provider stderr pipe unavailable"))?;
    let (status, stdout, stderr) = tokio::try_join!(
        child.wait(),
        read_complete(&mut stdout, STDOUT_LIMIT),
        read_complete(&mut stderr, STDERR_LIMIT),
    )?;
    Ok(ProviderOutput {
        status,
        stdout,
        stderr,
    })
}

/// Starts `program` itself. `None` means that there is none, which is the only outcome
/// after which a package may be looked for.
fn spawn_native(
    provider: &Provider,
    program: &str,
    arguments: &[String],
) -> Result<Option<Child>, Box<Diagnostic>> {
    match capture_command_output(Command::new(program).args(arguments)).spawn() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result
            .map(Some)
            .map_err(|error| could_not_run(provider, program, &error.to_string())),
    }
}

/// Starts `az`, or the package that holds it when only its batch file is on `PATH`.
fn spawn_az(
    provider: &Provider,
    program: &str,
    arguments: &[String],
    expired: impl Fn() -> bool,
    variable: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<Child, Box<Diagnostic>> {
    if let Some(child) = spawn_native(provider, program, arguments)? {
        return Ok(child);
    }
    let found = crate::platform::azure_cli::find(variable);
    if expired() {
        return Err(timed_out(provider, program));
    }
    let Some(cli) = found else {
        return Err(az_not_found(provider, program));
    };
    let Some(python) = &cli.python else {
        return Err(az_without_python(provider, program, &cli.launcher));
    };
    let mut command = Command::from(cli.installer.command(python, arguments));
    capture_command_output(&mut command)
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => az_without_python(provider, program, &cli.launcher),
            _ => could_not_run(provider, program, &error.to_string()),
        })
}

/// Starts `gcloud`, or the package that holds it when only its batch file is on `PATH`.
fn spawn_gcloud(
    provider: &Provider,
    program: &str,
    arguments: &[String],
    expired: impl Fn() -> bool,
    variable: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<Child, Box<Diagnostic>> {
    let failed = |error: io::Error| could_not_run(provider, program, &error.to_string());
    if let Some(child) = spawn_native(provider, program, arguments)? {
        return Ok(child);
    }
    let found = crate::platform::google_cloud_cli::find(&variable);
    if expired() {
        return Err(timed_out(provider, program));
    }
    let Some(package) = found else {
        return Err(not_found(provider, program));
    };
    let Some(python) = &package.python else {
        return Err(no_interpreter(provider, program, &package.root));
    };
    let mut command = Command::from(
        package
            .command(python, arguments, &variable)
            .map_err(failed)?,
    );
    capture_command_output(&mut command)
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => no_interpreter(provider, program, &package.root),
            _ => failed(error),
        })
}

async fn fetch_selected(
    provider: &Provider,
    target: &ConnectionTarget,
    launch: Launch,
) -> Result<SecretString, Box<Diagnostic>> {
    require_encryption(target, &provider.name)?;

    let (program, arguments) = command_for(provider, target)?;

    let io_diagnostic = |error: io::Error| {
        if error.kind() == io::ErrorKind::NotFound {
            not_found(provider, &program)
        } else {
            could_not_run(provider, &program, &error.to_string())
        }
    };
    let output = if cfg!(windows) && launch != Launch::Direct {
        let start = Instant::now();
        let expired = || start.elapsed() >= provider.timeout;
        let variable = |name: &str| std::env::var_os(name);
        let child = match launch {
            Launch::BuiltInEntra => spawn_az(provider, &program, &arguments, expired, variable),
            _ => spawn_gcloud(provider, &program, &arguments, expired, variable),
        }?;
        // Finding the package counts against the same limit.
        let left = provider.timeout.saturating_sub(start.elapsed());
        tokio::time::timeout(left, collect_provider_output(child)).await
    } else {
        let mut command = Command::new(&program);
        let child = capture_command_output(command.args(&arguments))
            .spawn()
            .map_err(io_diagnostic)?;
        tokio::time::timeout(provider.timeout, collect_provider_output(child)).await
    }
    .map_err(|_| timed_out(provider, &program))?
    .map_err(io_diagnostic)?;

    credential_from_output(provider, &program, output)
}

fn credential_from_output(
    provider: &Provider,
    program: &str,
    output: ProviderOutput,
) -> Result<SecretString, Box<Diagnostic>> {
    if !output.status.success() {
        return Err(refused(
            provider,
            program,
            output.status,
            output.stderr.as_deref(),
        ));
    }

    let stdout = output.stdout.ok_or_else(|| {
        Box::new(
            Diagnostic::new(
                DiagnosticKind::Authentication,
                format!("{} exceeded the 1 MiB provider stdout limit", provider.name),
                "reading the credential from the provider",
            )
            .next_action(format!(
                "configure the provider to print only the required credential or JSON. {}",
                provider.remedy
            ))
            .technical("Program", program),
        )
    })?;
    let printed = String::from_utf8_lossy(&stdout);
    let token = match &provider.extract {
        Extract::Raw => {
            let trimmed = printed.trim();
            if trimmed.contains('\n') || trimmed.contains('\r') {
                return Err(Box::new(
                    Diagnostic::new(
                        DiagnosticKind::Authentication,
                        format!("{} produced an invalid multiline credential", provider.name),
                        "reading the credential from the provider",
                    )
                    .likely_cause(
                        "the program succeeded but printed multiline output instead of a single-line token; it may have printed a diagnostic, usage text, or error page",
                    )
                    .next_action(provider.remedy.clone())
                    .technical("Program", program),
                ));
            }
            if trimmed.starts_with('<') && trimmed.ends_with('>') {
                return Err(Box::new(
                    Diagnostic::new(
                        DiagnosticKind::Authentication,
                        format!("{} produced an HTML response instead of a credential", provider.name),
                        "reading the credential from the provider",
                    )
                    .likely_cause(
                        "the program succeeded but printed an HTML page instead of a token; an intermediary gateway or proxy may have returned an error page",
                    )
                    .next_action(provider.remedy.clone())
                    .technical("Program", program),
                ));
            }
            trimmed.to_owned()
        }
        Extract::JsonField(field) => extract_field(&printed, field, provider, program)?,
    };

    if token.is_empty() {
        return Err(Box::new(
            Diagnostic::new(
                DiagnosticKind::Authentication,
                format!("{} produced no credential", provider.name),
                "reading the credential from the provider",
            )
            .likely_cause("the program succeeded and printed nothing where the token should be")
            .next_action(provider.remedy.clone())
            .technical("Program", program),
        ));
    }

    if token.contains('\n') || token.contains('\r') {
        return Err(Box::new(
            Diagnostic::new(
                DiagnosticKind::Authentication,
                format!("{} produced an invalid multiline credential", provider.name),
                "reading the credential from the provider",
            )
            .likely_cause(
                "the program succeeded but printed multiline output instead of a single-line token",
            )
            .next_action(provider.remedy.clone())
            .technical("Program", program),
        ));
    }

    Ok(SecretString::from(token))
}

/// Builds the argument vector, substituting the target's own facts.
///
/// Substitution is by whole element. There is no shell, no word splitting and no
/// quoting to get wrong, so a database or user named to break a command line is
/// simply a long argument.
fn command_for(
    provider: &Provider,
    target: &ConnectionTarget,
) -> Result<(String, Vec<String>), Box<Diagnostic>> {
    let Some((program, rest)) = provider.command.split_first() else {
        return Err(Box::new(
            Diagnostic::new(
                DiagnosticKind::Config,
                format!("the {} provider has no command to run", provider.name),
                "preparing to ask for a credential",
            )
            .next_action("give it a command, starting with the program to run"),
        ));
    };

    let port = target.port.to_string();
    let host = target.host.display();
    let substitute = |value: &String| -> String {
        value
            .replace("{host}", &host)
            .replace("{port}", &port)
            .replace("{user}", &target.user)
            .replace("{database}", &target.database)
    };

    Ok((substitute(program), rest.iter().map(substitute).collect()))
}

fn extract_field(
    printed: &str,
    field: &str,
    provider: &Provider,
    program: &str,
) -> Result<String, Box<Diagnostic>> {
    let parsed: serde_json::Value = serde_json::from_str(printed.trim()).map_err(|error| {
        Box::new(
            Diagnostic::new(
                DiagnosticKind::Authentication,
                format!("{} did not print the JSON it was asked for", provider.name),
                "reading the credential from the provider",
            )
            // The parse error names a position, never content: printing what
            // failed to parse would print the token when the failure is trailing
            // output rather than a missing field.
            .likely_cause(format!("the output could not be parsed as JSON: {error}"))
            .next_action(provider.remedy.clone())
            .technical("Program", program.to_owned()),
        )
    })?;

    parsed
        .get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            Box::new(
                Diagnostic::new(
                    DiagnosticKind::Authentication,
                    format!("{} printed no {field:?} field", provider.name),
                    "reading the credential from the provider",
                )
                .likely_cause("the tool's output shape has changed, or it printed an error object")
                .next_action(format!(
                    "check the tool by hand, or set `extract` for this provider in config.toml. \
                     {}",
                    provider.remedy
                ))
                .technical("Program", program.to_owned()),
            )
        })
}

fn not_found(provider: &Provider, program: &str) -> Box<Diagnostic> {
    Box::new(
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("{program} is not installed, or is not on the path"),
            format!("asking {} for a credential", provider.name),
        )
        // Deliberately not an authentication failure. Nothing has been
        // authenticated or refused; a prerequisite is missing, and saying
        // "authentication failed" would send someone to check their account.
        .likely_cause(format!(
            "the {} provider runs {program}, which this machine does not have",
            provider.name
        ))
        .next_action(format!("install it, then {}", provider.remedy))
        .technical("Provider", provider.name.clone()),
    )
}

fn az_not_found(provider: &Provider, program: &str) -> Box<Diagnostic> {
    Box::new(not_found(provider, program).likely_cause(
        "no folder on PATH holds az.exe, or the az.cmd or az.bat that Microsoft's packages and \
         pip install; a folder that is not a full path is not searched for the last two",
    ))
}

/// A launcher is there, so saying that nothing is on the path would be wrong.
fn az_without_python(provider: &Provider, program: &str, launcher: &Path) -> Box<Diagnostic> {
    Box::new(
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("{program} is on the path, but the Python that runs it was not found"),
            format!("asking {} for a credential", provider.name),
        )
        .likely_cause(format!(
            "{} is there, but python.exe is not where an Azure CLI has it: beside the launcher in \
             a virtual environment, otherwise one folder up. For an Azure CLI that pip installed \
             for one user, PATH must hold the folder of python.exe too. A package manager's own \
             launcher does not show where the Azure CLI is",
            launcher.display()
        ))
        .next_action(
            "put the Azure CLI's own folder on PATH: wbin from Microsoft's installer, bin from \
             the ZIP package, or Scripts of the Python or virtual environment that pip used",
        )
        .technical("Provider", provider.name.clone()),
    )
}

/// The Google Cloud CLI is there, so saying that it is not installed would be wrong.
fn no_interpreter(provider: &Provider, program: &str, root: &Path) -> Box<Diagnostic> {
    Box::new(
        Diagnostic::new(
            DiagnosticKind::Config,
            format!("{program} is installed, but its Python interpreter was not found"),
            format!("asking {} for a credential", provider.name),
        )
        .likely_cause(
            "the Google Cloud CLI was installed without its bundled Python, or CLOUDSDK_PYTHON \
             does not name a python.exe",
        )
        .next_action(
            "install the Google Cloud CLI with its bundled Python and leave CLOUDSDK_PYTHON \
             unset, or set it to the full path of a python.exe that Google supports",
        )
        .technical("Provider", provider.name.clone())
        .technical("Google Cloud CLI", root.display().to_string()),
    )
}

fn timed_out(provider: &Provider, program: &str) -> Box<Diagnostic> {
    let limit = if provider.timeout.as_secs() > 0 {
        format!("{} seconds", provider.timeout.as_secs())
    } else {
        format!("{} ms", provider.timeout.as_millis().max(1))
    };
    Box::new(
        Diagnostic::new(
            DiagnosticKind::Connection,
            format!("{program} did not answer within {limit}"),
            format!("asking {} for a credential", provider.name),
        )
        .likely_cause(
            "the tool may be waiting for an interactive sign-in that nothing here can see",
        )
        .next_action(format!(
            "run it by hand once, then try again. {}",
            provider.remedy
        ))
        .technical("Provider", provider.name.clone()),
    )
}

fn could_not_run(provider: &Provider, program: &str, reason: &str) -> Box<Diagnostic> {
    Box::new(
        Diagnostic::new(
            DiagnosticKind::Connection,
            format!("{program} could not be run"),
            format!("asking {} for a credential", provider.name),
        )
        .likely_cause(reason.to_owned())
        .technical("Provider", provider.name.clone()),
    )
}

fn refused(
    provider: &Provider,
    program: &str,
    status: ExitStatus,
    stderr: Option<&[u8]>,
) -> Box<Diagnostic> {
    let mut diagnostic = Diagnostic::new(
        DiagnosticKind::Authentication,
        format!("{program} could not provide a credential"),
        format!("asking {} for a credential", provider.name),
    )
    .next_action(provider.remedy.clone())
    .technical("Provider", provider.name.clone())
    .technical("Program", program.to_owned())
    .technical("Exit status", status.to_string());
    if let Some(bytes) = stderr {
        let redacted = redaction::redact_text(&String::from_utf8_lossy(bytes));
        let reason = redacted.trim();
        if !reason.is_empty() {
            diagnostic = diagnostic.likely_cause(format!("the tool said: {reason}"));
        }
    } else {
        diagnostic = diagnostic.likely_cause("provider stderr exceeded 64 KiB and was discarded");
    }
    Box::new(diagnostic)
}

#[cfg(test)]
mod tests;
