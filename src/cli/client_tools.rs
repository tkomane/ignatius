//! Running `pg_dump` and `pg_restore`, and saying truthfully how they ended.
//!
//! The tools report almost every failure with the exit code 1 and a message in
//! the language of the server. Which class of failure it was is therefore asked
//! of the server itself, by connecting the way every other command does.

use super::{interrupts, io_diagnostic, prompt, runtime};
use crate::connection::ConnectionTarget;
use crate::diagnostics::{Diagnostic, DiagnosticKind, redact_text};
use crate::query::value::sanitize_for_display;
use crate::transfer::client_tool::{REMOVED_VARIABLES, tool_major_version};
use std::io::Write;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

/// One command line with the environment it needs.
pub(super) type ToolCommand = (String, Vec<String>, Vec<(String, String)>);

/// How a tool ended.
pub(super) struct Ended {
    pub(super) success: bool,
    /// Whether Ctrl+C was pressed while it ran.
    pub(super) interrupted: bool,
}

/// Sets what the tool needs and removes what would override it.
///
/// The messages stay in English, because [`crate::transfer::client_tool`] reads
/// the one that counts the errors.
pub(super) fn set_environment(
    process: &mut std::process::Command,
    environment: &[(String, String)],
) {
    for name in REMOVED_VARIABLES {
        process.env_remove(name);
    }
    process.env("LC_ALL", "C");
    process.envs(environment.iter().map(|(name, value)| (name, value)));
}

/// The major version of an installed tool.
pub(super) fn tool_version(tool: &str) -> Result<u32, Diagnostic> {
    let output = std::process::Command::new(tool)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| not_runnable(tool, &error))?;
    let printed = String::from_utf8_lossy(&output.stdout);
    tool_major_version(printed.trim()).ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("could not read the version of {tool}"),
            "checking the PostgreSQL client tools",
        )
        .next_action(format!("check that `{tool} --version` works"))
    })
}

fn not_runnable(tool: &str, error: &std::io::Error) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!("could not execute {tool}: {error}"),
        "running the PostgreSQL client tools",
    )
    .next_action(format!(
        "ensure PostgreSQL client utilities ({tool}) are installed and on PATH"
    ))
}

/// Whether Ctrl+C was pressed since the last look. The wait is short but needed: a
/// signal shows only once the runtime has waited for something.
async fn was_pressed(stop: &mut super::Interrupts) -> bool {
    tokio::time::timeout(Duration::from_millis(1), stop.recv())
        .await
        .is_ok()
}

/// Runs a tool to its end, passing on each message as it is printed.
///
/// Ctrl+C reaches the tool too, which then cancels its own statement. Waiting for
/// it is what lets the caller clean up and say what is left. A second Ctrl+C ends
/// the tool.
///
/// `prepare` names the command. It may make the file that the tool writes: Ctrl+C no
/// longer ends the client by then, and comes back as an error before the tool starts.
pub(super) fn run_tool(
    prepare: impl FnOnce() -> Result<ToolCommand, Diagnostic>,
    err: &mut impl Write,
    mut read: impl FnMut(&str),
) -> Result<Ended, Diagnostic> {
    runtime()?.block_on(async {
        let mut stop = interrupts()?;
        let (tool, args, environment) = prepare()?;
        if was_pressed(&mut stop).await {
            return Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                format!("cancelled before {tool} started"),
                "running the PostgreSQL client tools",
            ));
        }
        let mut process = std::process::Command::new(&tool);
        process.args(&args).stderr(Stdio::piped());
        set_environment(&mut process, &environment);
        let mut child = tokio::process::Command::from(process)
            .spawn()
            .map_err(|error| not_runnable(&tool, &error))?;
        let mut interrupted = false;
        if let Some(stderr) = child.stderr.take() {
            let mut lines = BufReader::new(stderr).split(b'\n');
            loop {
                let line = tokio::select! {
                    biased;
                    _ = stop.recv() => {
                        if interrupted {
                            let _ = child.start_kill();
                        } else {
                            let _ = writeln!(
                                err,
                                "Waiting for {tool} to stop. Press Ctrl+C again to end it."
                            );
                        }
                        interrupted = true;
                        continue;
                    }
                    line = lines.next_segment() => line.map_err(io_diagnostic)?,
                };
                let Some(line) = line else { break };
                let line = String::from_utf8_lossy(&line);
                let line = line.trim_end_matches('\r');
                read(line);
                let shown = redact_text(&line.replace('\t', "    "));
                // The tool must not be left behind because nobody reads its messages.
                let _ = writeln!(err, "{}", sanitize_for_display(&shown));
            }
        }
        let status = child.wait().await.map_err(io_diagnostic)?;
        // The terminal tells both, and the tool can be gone before the client looks.
        let interrupted = interrupted || was_pressed(&mut stop).await;
        Ok(Ended {
            success: status.success(),
            interrupted,
        })
    })
}

/// Connects as every other command does, to learn why a tool failed. Returns the
/// server's major version when the connection was not the reason.
///
/// `None` means that it stays open: without a known password the tool may have
/// asked for one on the terminal, and this has nothing to compare it with.
pub(super) fn ask_the_server(
    target: &ConnectionTarget,
    statement_timeout: Duration,
) -> Result<Option<u32>, Diagnostic> {
    let connected = runtime()?.block_on(async {
        crate::postgres::session::connect_to_read(target, statement_timeout)
            .await
            .value
            .map(|session| session.info().server_version.clone())
    });
    match connected {
        Ok(version) => Ok(crate::transfer::client_tool::major_version(&version)),
        Err(diagnostic)
            if diagnostic.kind == DiagnosticKind::Authentication
                && target.password.is_none()
                && prompt::can_ask() =>
        {
            Ok(None)
        }
        Err(diagnostic) => Err(diagnostic),
    }
}
