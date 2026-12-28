//! Offline CLI safety-guard contracts for `runbook`, `maintain`, and `profile-routine`.
//!
//! Every test connects to an unreachable loopback endpoint (`127.0.0.1:1`) so
//! exit code `2` (`ExitCode::Usage`) proves refusal happened *before* opening a
//! network connection, while exit code `4` (`ExitCode::Connection`) proves the
//! guard admitted the invocation and proceeded to connect.

use std::process::{Command, Output};

const UNREACHABLE_URI: &str = "postgres://nobody@127.0.0.1:1/none?connect_timeout=1";

fn binary(dir: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command.env("IGNATIUS_CONFIG_DIR", dir.join("config"));
    command.env("IGNATIUS_DATA_DIR", dir.join("data"));
    command.env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
        "PGSSLMODE",
    ] {
        command.env_remove(key);
    }
    command
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited with a code")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn runbook_allow_writes_refuses_production_writes_before_connecting() {
    let dir = tempfile::tempdir().expect("tempdir");
    let runbook_path = dir.path().join("ops.md");
    std::fs::write(
        &runbook_path,
        "# Ops Runbook\n\n\
         ```sql\n-- @name: read_only\nSELECT 1;\n```\n\n\
         ```sql\n-- @name: drop_old\nDROP TABLE legacy_scratch;\n```\n",
    )
    .expect("write runbook");
    let file = runbook_path.to_str().expect("UTF-8 path");

    // Help advertises --confirm-production alongside --allow-writes.
    let help = binary(dir.path())
        .args(["runbook", "--help"])
        .output()
        .expect("runbook --help");
    assert_eq!(code(&help), 0);
    assert!(stdout(&help).contains("--confirm-production"));

    // Production + --allow-writes on a runbook with destructive cells exits 2 before connecting.
    let refused = binary(dir.path())
        .args([
            "runbook",
            UNREACHABLE_URI,
            "--environment",
            "production",
            "-f",
            file,
            "--allow-writes",
        ])
        .output()
        .expect("runbook prod refused");
    assert_eq!(code(&refused), 2, "{}", stderr(&refused));
    let err = stderr(&refused);
    assert!(err.contains("--confirm-production"), "{err}");
    assert!(err.contains("production"), "{err}");

    // Dry-run stays offline and succeeds even with --environment production --allow-writes.
    let dry = binary(dir.path())
        .args([
            "runbook",
            "--environment",
            "production",
            "-f",
            file,
            "--allow-writes",
            "--dry-run",
        ])
        .output()
        .expect("runbook prod dry-run");
    assert_eq!(code(&dry), 0, "{}", stderr(&dry));

    // Selecting only the read cell passes the production write guard and reaches connect (exit 4).
    let read_cell = binary(dir.path())
        .args([
            "runbook",
            UNREACHABLE_URI,
            "--environment",
            "production",
            "-f",
            file,
            "--cell",
            "read_only",
            "--allow-writes",
        ])
        .output()
        .expect("runbook read cell");
    assert_eq!(code(&read_cell), 4, "{}", stderr(&read_cell));

    // Confirming production passes the guard and reaches connect (exit 4).
    let confirmed = binary(dir.path())
        .args([
            "runbook",
            UNREACHABLE_URI,
            "--environment",
            "production",
            "-f",
            file,
            "--allow-writes",
            "--confirm-production",
        ])
        .output()
        .expect("runbook confirmed");
    assert_eq!(code(&confirmed), 4, "{}", stderr(&confirmed));
}

#[test]
fn maintain_refuses_read_only_and_unconfirmed_production_before_connecting() {
    let dir = tempfile::tempdir().expect("tempdir");

    // Every mutating maintenance action refuses --read-only before connecting (exit 2).
    for action in [
        vec!["vacuum", "orders"],
        vec!["vacuum", "--full", "orders"],
        vec!["analyze", "orders"],
        vec!["reindex", "orders"],
        vec!["reindex", "--concurrently", "orders"],
    ] {
        let refused = binary(dir.path())
            .args(["maintain", UNREACHABLE_URI, "--read-only"])
            .args(&action)
            .output()
            .expect("maintain read-only");
        assert_eq!(code(&refused), 2, "{action:?}: {}", stderr(&refused));
        let err = stderr(&refused);
        assert!(err.contains("read-only"), "{action:?}: {err}");
        assert!(
            err.contains("default_transaction_read_only"),
            "{action:?}: {err}"
        );
    }

    // Progress is read-only telemetry: passes the guard and attempts to connect (exit 4).
    let progress = binary(dir.path())
        .args(["maintain", UNREACHABLE_URI, "--read-only", "progress"])
        .output()
        .expect("maintain progress");
    assert_eq!(code(&progress), 4, "{}", stderr(&progress));

    // Locking maintenance on production refuses BEFORE connecting (exit 2, not exit 4).
    for (action, expected) in [
        (
            vec!["vacuum", "--full", "orders"],
            "refusing VACUUM FULL against production",
        ),
        (
            vec!["reindex", "orders"],
            "refusing non-concurrent REINDEX against production",
        ),
    ] {
        let refused = binary(dir.path())
            .args(["maintain", UNREACHABLE_URI, "--environment", "production"])
            .args(&action)
            .output()
            .expect("maintain prod");
        assert_eq!(code(&refused), 2, "{action:?}: {}", stderr(&refused));
        assert!(
            stderr(&refused).contains(expected),
            "{action:?}: {}",
            stderr(&refused)
        );
    }

    // Confirming production passes the pre-connect guard and reaches connect (exit 4).
    let confirmed = binary(dir.path())
        .args([
            "maintain",
            UNREACHABLE_URI,
            "--environment",
            "production",
            "--confirm-production",
            "vacuum",
            "--full",
            "orders",
        ])
        .output()
        .expect("maintain prod confirmed");
    assert_eq!(code(&confirmed), 4, "{}", stderr(&confirmed));
}

#[test]
fn profile_routine_refuses_production_before_connecting() {
    let dir = tempfile::tempdir().expect("tempdir");

    let help = binary(dir.path())
        .args(["profile-routine", "--help"])
        .output()
        .expect("profile-routine --help");
    assert_eq!(code(&help), 0);
    assert!(stdout(&help).contains("--confirm-production"));

    let refused = binary(dir.path())
        .args([
            "profile-routine",
            UNREACHABLE_URI,
            "public.calculate_tax",
            "--environment",
            "production",
        ])
        .output()
        .expect("profile-routine prod refused");
    assert_eq!(code(&refused), 2, "{}", stderr(&refused));
    let err = stderr(&refused);
    assert!(err.contains("--confirm-production"), "{err}");
    assert!(err.contains("production"), "{err}");

    let confirmed = binary(dir.path())
        .args([
            "profile-routine",
            UNREACHABLE_URI,
            "public.calculate_tax",
            "--environment",
            "production",
            "--confirm-production",
        ])
        .output()
        .expect("profile-routine prod confirmed");
    assert_eq!(code(&confirmed), 4, "{}", stderr(&confirmed));
}
