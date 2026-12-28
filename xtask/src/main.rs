//! Development tasks for Ignatius.
//!
//! One portable entry point instead of a shell script and a PowerShell twin that
//! drift apart. Run through the cargo alias:
//!
//! ```text
//! cargo xtask db up        Start the disposable database and print its URI
//! cargo xtask db down      Stop it and delete its data
//! cargo xtask db status    Is it running, and is it ready
//! cargo xtask run          Open the client against the development database
//! cargo xtask sql "SQL"    Run one statement against it
//! cargo xtask test         Everything, including the integration tests
//! cargo xtask verify       Every gate, collecting failures, with a summary
//! cargo xtask security     Local policy, hygiene and supply-chain checks
//! cargo xtask install      Build a release binary and put it on PATH
//! cargo xtask install-hooks  Run the gates before every push
//! ```
//!
//! The development tasks keep dependencies minimal: the release checker adds
//! a local JSON parser and SHA-256 implementation and performs no network
//! access.

mod dev_servers;
mod release;
mod security;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use dev_servers::DevServers;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();

    let result = match refs.as_slice() {
        [] | ["help"] | ["--help"] | ["-h"] => {
            print_help();
            Ok(())
        }
        ["db", "up"] => db_up(),
        ["db", "down"] => db_down(),
        ["db", "status"] => db_status(),
        ["run", rest @ ..] => run_client(rest),
        ["sql", statement, rest @ ..] => run_sql(statement, rest),
        ["test"] => test(),
        ["verify"] => verify(),
        ["security"] => security::run(),
        ["release", "check", path] => release::check(Path::new(path)),
        ["release", "validate", path] => release::validate(Path::new(path)),
        ["release", "generate", rest @ ..] => release::generate(rest),
        ["release", "aggregate", rest @ ..] => release::aggregate(rest),
        ["release", "evidence-scope", rest @ ..] => release::evidence_scope(rest),
        ["release", "manifest", "generate", rest @ ..] => release::manifest_generate(rest),
        ["release", "manifest", "verify", rest @ ..] => release::manifest_verify(rest),
        ["release", "sbom", rest @ ..] => release::sbom(rest),
        ["release", "trust", rest @ ..] => release::trust(rest),
        ["install", rest @ ..] => install(rest),
        ["install-hooks"] => install_hooks(),
        other => Err(format!(
            "unknown task: {}\nRun `cargo xtask help` for the list.",
            other.join(" ")
        )),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("\nxtask: {message}");
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "Development tasks for Ignatius.

  cargo xtask db up        Start the disposable database and print its URI
  cargo xtask db down      Stop it and delete its data
  cargo xtask db status    Is it running, and is it ready
  cargo xtask run [args]   Open the client against the development database
  cargo xtask sql \"SQL\"    Run one statement against it
  cargo xtask test         Everything, including the integration tests
  cargo xtask verify       Every gate, collecting failures, with a summary
  cargo xtask security     Local policy, hygiene and supply-chain checks
  cargo xtask release check PATH
                           Check a non-publishing release catalogue
  cargo xtask release validate PATH
                           Validate a candidate or blocked release record
  cargo xtask release evidence-scope OPTIONS
                           Check an explicit candidate staging-root allowlist
  cargo xtask release generate OPTIONS
                           Generate one non-publishing release record
                           (hash bytes with --artefact-path)
  cargo xtask release aggregate OPTIONS
                           Combine the exact supported target records
  cargo xtask release manifest generate OPTIONS
                           Generate release-manifest.json and SHA256SUMS
  cargo xtask release manifest verify OPTIONS
                           Verify sidecars and exact archive bytes
  cargo xtask release sbom generate --lockfile=PATH --out=PATH
                           Generate the deterministic CycloneDX SBOM
  cargo xtask release sbom verify --lockfile=PATH --sbom=PATH
                           Verify the SBOM matches the lockfile
  cargo xtask release sbom candidate <generate|verify-build|bind> OPTIONS
                           Generate or verify a built target's inventory
  cargo xtask release trust verify --manifest-dir=DIR --bundle-dir=DIR
                           Check signature and provenance sidecars bind
                           their artefacts (binding only, not the
                           independent cryptographic verification)
  cargo xtask install [--dir PATH]
                           Build a release binary and put it on PATH
  cargo xtask install-hooks
                           Run the verification gates before every push

The database credentials are synthetic and live in docker/dev.env.

Every checkout shares one pair of servers, on ports 55432 and 55433. To give this
checkout its own, set IGNATIUS_DEV_PORT for every task: 55442 takes 55442 and 55443."
    );
}

// ---------------------------------------------------------------- environment

/// The repository root, found from this crate's own location.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the repository root")
        .to_path_buf()
}

/// Absolute path to this already-built xtask executable.
///
/// Tests that validate shell entry points may need xtask again. Passing the
/// current binary prevents them from recursively invoking Cargo while the
/// outer `cargo xtask` process is waiting for the test suite.
fn current_xtask_binary() -> Result<String, String> {
    std::env::current_exe()
        .map_err(|error| format!("could not locate the running xtask binary: {error}"))?
        .into_os_string()
        .into_string()
        .map_err(|_| "the running xtask binary path is not valid UTF-8".to_owned())
}

/// The pair of disposable servers this run acts on.
fn dev_servers() -> Result<DevServers, String> {
    DevServers::selected(&repo_root())
}

/// Reads the synthetic development credentials.
fn dev_env() -> Result<BTreeMap<String, String>, String> {
    let path = repo_root().join("docker").join("dev.env");
    let text = std::fs::read_to_string(&path)
        .map_err(|err| format!("could not read {}: {err}", path.display()))?;
    let mut values = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }
    Ok(values)
}

/// The connection URI, including the synthetic password.
fn dev_uri(servers: &DevServers) -> Result<String, String> {
    let env = dev_env()?;
    let get = |key: &str| -> Result<&String, String> {
        env.get(key)
            .ok_or_else(|| format!("{key} is missing from docker/dev.env"))
    };
    Ok(format!(
        "postgres://{}:{}@127.0.0.1:{}/{}",
        get("POSTGRES_USER")?,
        get("POSTGRES_PASSWORD")?,
        servers.port,
        get("POSTGRES_DB")?
    ))
}

/// The URI of the TLS server. Uses the name the certificate covers.
fn tls_uri(servers: &DevServers) -> Result<String, String> {
    let env = dev_env()?;
    let get = |key: &str| -> Result<&String, String> {
        env.get(key)
            .ok_or_else(|| format!("{key} is missing from docker/dev.env"))
    };
    Ok(format!(
        "postgres://{}:{}@localhost:{}/{}",
        get("POSTGRES_USER")?,
        get("POSTGRES_PASSWORD")?,
        servers.tls_port,
        get("POSTGRES_DB")?
    ))
}

/// The same URI without the password, for printing.
fn dev_uri_safe(servers: &DevServers) -> Result<String, String> {
    let env = dev_env()?;
    Ok(format!(
        "postgres://{}@127.0.0.1:{}/{}",
        env.get("POSTGRES_USER").map_or("?", String::as_str),
        servers.port,
        env.get("POSTGRES_DB").map_or("?", String::as_str)
    ))
}

// -------------------------------------------------------------- process plumbing

/// Runs a command with inherited output, failing with a readable message.
fn run(program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<(), String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env.iter().copied())
        .current_dir(repo_root());
    run_command(&mut command)
}

/// Runs a prepared command the way `run` does.
fn run_command(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|err| format!("could not start `{program}`: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect();
        Err(format!(
            "`{program} {}` failed with {}",
            args.join(" "),
            status
                .code()
                .map_or_else(|| "a signal".to_owned(), |c| format!("exit code {c}"))
        ))
    }
}

/// Runs a command quietly and reports only whether it succeeded.
fn run_quiet(program: &str, args: &[&str]) -> bool {
    succeeds_quietly(Command::new(program).args(args).current_dir(repo_root()))
}

/// Runs a prepared command the way `run_quiet` does.
fn succeeds_quietly(command: &mut Command) -> bool {
    command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Runs a quiet command and reports whether it succeeded with meaningful output.
fn succeeds_with_output(command: &mut Command) -> bool {
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map(|output| has_meaningful_stdout(output.status.success(), &output.stdout))
        .unwrap_or(false)
}

fn has_meaningful_stdout(command_succeeded: bool, stdout: &[u8]) -> bool {
    command_succeeded && stdout.iter().any(|byte| !byte.is_ascii_whitespace())
}

// --------------------------------------------------------------------- tasks

fn db_up() -> Result<(), String> {
    let servers = dev_servers()?;

    // The TLS server needs certificates before it can start. They are throwaway
    // and regenerated on demand, never committed.
    println!("Generating throwaway certificates...");
    run(
        "sh",
        &[&repo_root()
            .join("docker")
            .join("tls")
            .join("generate.sh")
            .to_string_lossy()],
        &[],
    )?;

    println!("Starting {}...", servers.describe());
    run_command(&mut servers.compose(&repo_root(), &["up", "-d"]))?;

    print!("Waiting for it to accept connections");
    flush();
    for attempt in 0..60 {
        if ready_on(&servers, "postgres") && ready_on(&servers, "postgres-tls") {
            println!(" ready after {attempt}s.");
            print_connection_details(&servers)?;
            return Ok(());
        }
        print!(".");
        flush();
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(format!(
        "the database did not become ready within 60 seconds. \
         Check `docker compose -p {} -f docker/compose.yaml logs`.",
        servers.project
    ))
}

fn postgres_ready(servers: &DevServers) -> bool {
    ready_on(servers, "postgres")
}

fn ready_on(servers: &DevServers, service: &str) -> bool {
    let Ok(env) = dev_env() else { return false };
    let (Some(user), Some(db)) = (env.get("POSTGRES_USER"), env.get("POSTGRES_DB")) else {
        return false;
    };
    // Checked over TCP, not the socket. While the entrypoint is still loading
    // the fixtures it runs a temporary server with `listen_addresses` empty, so
    // a socket check would report ready before the tables exist.
    succeeds_quietly(&mut servers.compose(
        &repo_root(),
        &[
            "exec",
            "-T",
            service,
            "pg_isready",
            "-h",
            "127.0.0.1",
            "-U",
            user,
            "-d",
            db,
        ],
    ))
}

fn print_connection_details(servers: &DevServers) -> Result<(), String> {
    println!(
        "
Both databases are ready.

  Plain        {}
  TLS          postgres://{}@localhost:{}/{}
  Password     synthetic, in docker/dev.env
  Certificates docker/tls/generated, regenerated on demand

Try it:

  cargo xtask run                       open the client
  cargo xtask sql \"SELECT * FROM orders\"  run one statement
  cargo xtask test                      run everything, including integration tests

Stop it with `cargo xtask db down`, which also deletes its data.",
        dev_uri_safe(servers)?,
        dev_env()?.get("POSTGRES_USER").map_or("?", String::as_str),
        servers.tls_port,
        dev_env()?.get("POSTGRES_DB").map_or("?", String::as_str)
    );
    if !servers.is_shared() {
        println!(
            "
These servers are private to this checkout. Keep {}={} set for every
task above, `db down` included: without it a task uses the shared servers.",
            dev_servers::PORT_VARIABLE,
            servers.port
        );
    }
    Ok(())
}

fn db_down() -> Result<(), String> {
    let servers = dev_servers()?;
    println!("Removing {}...", servers.describe());
    run_command(&mut servers.compose(&repo_root(), &["down", "-v"]))?;
    println!("Stopped. Its data is gone; `cargo xtask db up` recreates it from the fixtures.");
    Ok(())
}

fn db_status() -> Result<(), String> {
    let servers = dev_servers()?;
    println!("Looking at {}.", servers.describe());
    if !succeeds_with_output(&mut servers.compose(&repo_root(), &["ps", "--quiet"])) {
        println!("Not running. Start it with `cargo xtask db up`.");
        return Ok(());
    }
    if postgres_ready(&servers) {
        println!(
            "Running and accepting connections on port {}.",
            servers.port
        );
        println!("  {}", dev_uri_safe(&servers)?);
    } else {
        println!("The container is up but the server is not accepting connections yet.");
    }
    Ok(())
}

/// Opens the client against the development database.
fn run_client(extra: &[&str]) -> Result<(), String> {
    let servers = dev_servers()?;
    require_database(&servers)?;
    let uri = dev_uri(&servers)?;
    // The URI carries the synthetic password, so it goes in the argument list of
    // a child process rather than into the user's shell history.
    let mut args = vec![
        "run",
        "--quiet",
        "--package",
        "ignatius",
        "--",
        "connect",
        &uri,
    ];
    args.extend_from_slice(extra);
    run("cargo", &args, &[])
}

/// Runs one statement against the development database.
fn run_sql(statement: &str, extra: &[&str]) -> Result<(), String> {
    let servers = dev_servers()?;
    require_database(&servers)?;
    let uri = dev_uri(&servers)?;
    let mut args = vec![
        "run",
        "--quiet",
        "--package",
        "ignatius",
        "--",
        "query",
        &uri,
        "-c",
        statement,
    ];
    args.extend_from_slice(extra);
    run("cargo", &args, &[])
}

fn require_database(servers: &DevServers) -> Result<(), String> {
    if postgres_ready(servers) {
        return Ok(());
    }
    Err(format!(
        "the development database is not running ({}). Start it with `cargo xtask db up`.",
        servers.describe()
    ))
}

/// Runs the whole test suite, including the tests that need a real server.
fn test() -> Result<(), String> {
    let servers = dev_servers()?;
    let uri = dev_uri(&servers)?;
    let tls_uri = tls_uri(&servers)?;
    let xtask_binary = current_xtask_binary()?;
    let mut env = vec![("IGNATIUS_XTASK_BIN", xtask_binary.as_str())];
    println!("Development servers: {}.", servers.describe());
    if postgres_ready(&servers) {
        println!("Running everything, including the integration tests.\n");
        env.extend([
            ("IGNATIUS_TEST_PG_URI", uri.as_str()),
            ("IGNATIUS_TEST_PG_TLS_URI", tls_uri.as_str()),
        ]);
    } else {
        println!(
            "The development database is not running, so the integration tests will skip.
Start it with `cargo xtask db up` to run them.\n"
        );
    }
    run(
        "cargo",
        &[
            "test",
            "--locked",
            "--workspace",
            "--all-targets",
            "--all-features",
        ],
        &env,
    )?;
    run(
        "cargo",
        &["test", "--locked", "--workspace", "--doc", "--all-features"],
        &env,
    )
}

/// Every gate, in the order that fails fastest, collecting independent failures.
///
/// A single early exit would hide the other three problems, so each gate runs
/// even when an earlier one failed, and the summary at the end is the answer.
fn verify() -> Result<(), String> {
    let servers = dev_servers()?;
    let uri = dev_uri(&servers)?;
    let tls_uri = tls_uri(&servers)?;
    let database_available = postgres_ready(&servers);
    let socket_uri = std::env::var("IGNATIUS_TEST_PG_SOCKET_URI")
        .ok()
        .filter(|value| !value.is_empty());
    let socket_available = cfg!(unix) && socket_uri.is_some();
    // The suite inherits this one. No fixture server has the extension.
    let plpgsql_check_available =
        std::env::var("IGNATIUS_TEST_PG_PLPGSQL_CHECK_URI").is_ok_and(|value| !value.is_empty());
    let xtask_binary = current_xtask_binary()?;

    let mut results: Vec<(&str, Result<(), String>)> = Vec::new();

    println!("Development servers: {}.\n", servers.describe());
    println!("== formatting ==");
    results.push((
        "formatting",
        run("cargo", &["fmt", "--all", "--check"], &[]),
    ));

    println!("\n== lints ==");
    results.push((
        "lints",
        run(
            "cargo",
            &[
                "clippy",
                "--locked",
                "--workspace",
                "--all-targets",
                "--all-features",
                "--",
                "-D",
                "warnings",
            ],
            &[],
        ),
    ));

    println!("\n== API documentation ==");
    results.push((
        "API documentation",
        run(
            "cargo",
            &["doc", "--locked", "--workspace", "--no-deps"],
            &[("RUSTDOCFLAGS", "-D warnings")],
        ),
    ));

    println!("\n== complete auto-discovered test suite ==");
    let mut env: Vec<(&str, &str)> = vec![("IGNATIUS_XTASK_BIN", xtask_binary.as_str())];
    if database_available {
        env.extend([
            ("IGNATIUS_TEST_PG_URI", uri.as_str()),
            ("IGNATIUS_TEST_PG_TLS_URI", tls_uri.as_str()),
        ]);
    }
    if let Some(socket_uri) = socket_uri.as_deref() {
        env.push(("IGNATIUS_TEST_PG_SOCKET_URI", socket_uri));
    }
    let workspace_result = run(
        "cargo",
        &[
            "test",
            "--locked",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--no-fail-fast",
        ],
        &env,
    );
    let workspace_passed = workspace_result.is_ok();
    results.push(("workspace tests", workspace_result));

    println!("\n== documentation tests ==");
    results.push((
        "documentation tests",
        run(
            "cargo",
            &["test", "--locked", "--workspace", "--doc", "--all-features"],
            &env,
        ),
    ));

    println!("\n{}", "=".repeat(60));
    let failures: Vec<&str> = results
        .iter()
        .filter(|(_, result)| result.is_err())
        .map(|(name, _)| *name)
        .collect();

    for (name, result) in &results {
        let status = if result.is_ok() { "pass" } else { "FAIL" };
        println!("  {status:<5} {name}");
    }
    if !database_available {
        println!("  skip  database-backed tests (no development database)");
    } else if workspace_passed {
        println!("  pass  database-backed tests (plain and TLS PostgreSQL)");
    } else {
        println!("  info  database fixtures available; inspect failed workspace test results");
    }
    if !socket_available {
        let reason = if cfg!(unix) {
            "IGNATIUS_TEST_PG_SOCKET_URI is not set"
        } else {
            "Unix sockets are not available on this platform"
        };
        println!("  skip  Unix socket integration ({reason})");
    } else if workspace_passed {
        println!("  pass  Unix socket integration");
    } else {
        println!("  info  Unix socket configured; inspect failed workspace test results");
    }
    if !plpgsql_check_available {
        println!("  skip  real plpgsql_check (IGNATIUS_TEST_PG_PLPGSQL_CHECK_URI is not set)");
    } else if workspace_passed {
        println!("  pass  real plpgsql_check");
    } else {
        println!("  info  plpgsql_check configured; inspect failed workspace test results");
    }

    if failures.is_empty() {
        if database_available && socket_available && plpgsql_check_available {
            println!("\nEverything passed.");
        } else {
            println!("\nEverything that ran passed. The skips above remain evidence gaps.");
        }
        Ok(())
    } else {
        Err(format!(
            "{} gate(s) failed: {}",
            failures.len(),
            failures.join(", ")
        ))
    }
}

/// Builds a release binary and puts it somewhere on PATH.
fn install(args: &[&str]) -> Result<(), String> {
    let target_dir = match args {
        ["--dir", dir] => PathBuf::from(dir),
        [] => default_install_dir()?,
        other => {
            return Err(format!(
                "unexpected arguments: {}. Use `cargo xtask install [--dir PATH]`.",
                other.join(" ")
            ));
        }
    };

    println!("Building a release binary...");
    let build = Command::new("cargo")
        .args(["build", "--release", "--package", "ignatius"])
        .arg("--message-format=json-render-diagnostics")
        .current_dir(repo_root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|err| format!("could not start `cargo`: {err}"))?;
    if !build.status.success() {
        return Err(format!("the release build failed with {}", build.status));
    }
    let built = built_binary(&String::from_utf8_lossy(&build.stdout))
        .ok_or("the release build did not name the binary that it made")?;
    let binary_name = built
        .file_name()
        .ok_or_else(|| format!("{} is not a binary", built.display()))?;

    std::fs::create_dir_all(&target_dir)
        .map_err(|err| format!("could not create {}: {err}", target_dir.display()))?;
    let destination = target_dir.join(binary_name);
    std::fs::copy(&built, &destination)
        .map_err(|err| format!("could not write {}: {err}", destination.display()))?;

    println!("Installed to {}", destination.display());
    if on_path(&target_dir) {
        println!("That directory is on your PATH, so `ignatius` works from anywhere now.");
    } else {
        println!(
            "That directory is NOT on your PATH. Add it, or run the binary by its full path:
  export PATH=\"{}:$PATH\"",
            target_dir.display()
        );
    }
    println!("\nRemove it again with:\n  rm {}", destination.display());
    Ok(())
}

/// The binary that Cargo says it made. Its place depends on the target directory
/// and on the target, which the environment and Cargo's configuration can set.
fn built_binary(messages: &str) -> Option<PathBuf> {
    messages
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .filter(|message| message["target"]["name"] == "ignatius")
        .find_map(|message| Some(PathBuf::from(message["executable"].as_str()?)))
}

/// Points git at the version-controlled hooks directory.
///
/// Main requires the CI checks on a pull request. The same gates run locally
/// before a push as an early warning, so a failure is found in seconds rather
/// than after a push. Both are belt and braces: CI still runs on every push.
fn install_hooks() -> Result<(), String> {
    run("git", &["config", "core.hooksPath", ".githooks"], &[])?;
    println!(
        "Installed. `cargo xtask verify` now runs before every push.

Skip it deliberately with `git push --no-verify`.
Remove it with `git config --unset core.hooksPath`."
    );
    Ok(())
}

/// Where to install by default: a per-user directory, never a system one.
fn default_install_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or_else(|| "could not find your home directory; pass --dir".to_owned())?;
    Ok(PathBuf::from(home).join(".local").join("bin"))
}

fn on_path(dir: &Path) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|entry| entry == dir))
        .unwrap_or(false)
}

fn flush() {
    use std::io::Write;
    let _ = std::io::stdout().flush();
}

#[cfg(test)]
mod tests;
