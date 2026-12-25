//! QA contract: the startup smoke test of the platform jobs runs the binary that the
//! job tested, and it still fails when that binary is missing or wrong.
//!
//! On Unix the script of both workflows runs here for real, against the binary of
//! this test run and against stand-ins. On Windows only the order of the steps is
//! checked, because `bash` can name a Linux subsystem there.

use std::path::Path;

const SMOKE: &str = "Terminal refusal and startup smoke test";
const BUILD: &str = "cargo build --locked --workspace --all-targets --all-features";
const TEST: &str = "cargo test --locked --workspace --all-targets --all-features";
const PLATFORM_JOBS: [&str; 2] = ["ci.yml", "macos.yml"];

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .replace("\r\n", "\n")
}

fn workflow(name: &str) -> String {
    read(&format!(".github/workflows/{name}"))
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The text of one job without its comments.
fn job(workflow: &str, name: &str) -> String {
    let (_, rest) = workflow
        .split_once(&format!("\n  {name}:\n"))
        .unwrap_or_else(|| panic!("no job {name}"));
    let lines: Vec<&str> = rest
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .take_while(|line| indentation(line) > 2)
        .collect();
    lines.join("\n")
}

/// The steps of a job, each with its own lines.
fn steps(job: &str) -> Vec<String> {
    let (_, rest) = job.split_once("\n    steps:\n").expect("steps");
    let mut steps: Vec<String> = Vec::new();
    for line in rest.lines() {
        if line.starts_with("      - ") {
            steps.push(String::new());
        }
        let step = steps.last_mut().expect("a step starts with a dash");
        step.push_str(line);
        step.push('\n');
    }
    steps
}

fn position(steps: &[String], text: &str) -> usize {
    let found: Vec<usize> = (0..steps.len())
        .filter(|index| steps[*index].contains(text))
        .collect();
    assert_eq!(found.len(), 1, "steps with {text}: {found:?}");
    found[0]
}

/// The script takes whatever lies at the path, so the job has to put it there: always,
/// before the smoke test, at that path, and with nothing that builds it again between.
#[test]
fn the_job_always_builds_the_binary_at_the_path_that_the_smoke_test_runs() {
    let cargo_config = read(".cargo/config.toml");
    for name in PLATFORM_JOBS {
        let text = workflow(name);
        let steps = steps(&job(&text, "test"));
        let (build, test, smoke) = (
            position(&steps, &format!("run: {BUILD}\n")),
            position(&steps, &format!("run: {TEST}\n")),
            position(&steps, &format!("name: {SMOKE}\n")),
        );
        assert!(
            build < test && test < smoke,
            "{name}: {build} {test} {smoke}"
        );
        for step in [build, test, smoke] {
            for skipped in ["if:", "continue-on-error:", "working-directory:"] {
                assert!(!steps[step].contains(skipped), "{name}: {}", steps[step]);
            }
        }
        // Without this line macOS and Windows use another shell or other options.
        assert!(steps[smoke].contains("        shell: bash\n"), "{name}");
        assert!(steps[smoke].contains("          ignatius=target/debug/ignatius\n"));

        // Another selection of packages is another binary at the same path.
        for step in &steps[..smoke] {
            for line in step.lines().filter(|line| line.contains("cargo ")) {
                assert!(line.contains(" --workspace "), "{name}: {line}");
                assert!(line.contains(" --all-features"), "{name}: {line}");
            }
        }
        // Any of these moves the binary, and an old one could stay behind.
        for moved in [
            "CARGO_TARGET_DIR",
            "CARGO_BUILD_TARGET",
            "CARGO_BUILD_BUILD_DIR",
            "--target",
            "--release",
            "--profile",
            "    defaults:",
        ] {
            assert!(!job(&text, "test").contains(moved), "{name}: {moved}");
            let global = text.split("\njobs:\n").next().unwrap_or_default();
            assert!(!global.contains(moved), "{name}: {moved}");
        }
        assert!(!text.contains("\ndefaults:"), "{name}");
    }
    assert!(!cargo_config.contains("[build]") && !cargo_config.contains("[env]"));
}

/// The platform jobs no longer compile Ignatius as it is shipped, without xtask. Linux
/// does for every pull request. The candidate archives do for every platform, but only for
/// a version tag or a run started by hand.
#[test]
fn ignatius_is_still_compiled_without_xtask() {
    let ci = workflow("ci.yml");
    for name in ["integration", "drift", "release-evidence"] {
        let job = job(&ci, name);
        assert!(!job.contains("\n    if:"), "{name} must always run");
        let first = job
            .lines()
            .find(|line| line.contains("cargo test ") || line.contains("cargo run "))
            .unwrap_or_else(|| panic!("{name} compiles nothing"));
        for whole in ["--workspace", "xtask"] {
            assert!(!first.contains(whole), "{name}: {first}");
        }
    }
    let archive = job(&workflow("release.yml"), "archive");
    assert!(archive.contains("cargo build --locked --release --target \"$TARGET\" "));
    assert!(!archive.contains("--workspace"));
    for target in [
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
    ] {
        assert!(archive.contains(target), "{target}");
    }
}

#[cfg(unix)]
mod script {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::{Command, Output};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::{PLATFORM_JOBS, SMOKE, job, position, steps, workflow};

    /// A program that starts while another thread writes a stand-in holds that file
    /// open for a moment, and Linux then refuses to run it. So one test at a time.
    fn alone() -> MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        ALONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn smoke_script(name: &str) -> String {
        let steps = steps(&job(&workflow(name), "test"));
        let step = &steps[position(&steps, &format!("name: {SMOKE}\n"))];
        let (_, script) = step.split_once("        run: |\n").expect("a script");
        script
            .lines()
            .map(|line| line.strip_prefix("          ").expect("script margin"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn install(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("folder")).expect("folder");
        fs::write(path, text).expect("stand-in");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
    }

    /// Runs the script as the runner does: from a file, with its options, in the
    /// checkout. A `cargo` that anything calls leaves a mark.
    fn run(script: &str, checkout: &Path) -> Output {
        let bin = checkout.join("bin");
        install(&bin.join("cargo"), "#!/bin/sh\necho called > cargo-ran\n");
        fs::write(checkout.join("step.sh"), script).expect("script");
        let path = std::env::var("PATH").expect("PATH");
        let output = Command::new("bash")
            .args(["--noprofile", "--norc", "-eo", "pipefail", "step.sh"])
            .current_dir(checkout)
            .env("PATH", format!("{}:{path}", bin.display()))
            .output()
            .expect("bash");
        assert!(!checkout.join("cargo-ran").exists(), "the script ran cargo");
        output
    }

    /// Ignatius as far as the script can see it: an exit code for each command.
    fn stand_in(checkout: &Path, codes: [i32; 4]) {
        let [version, doctor, connect, query] = codes;
        install(
            &checkout.join("target/debug/ignatius"),
            &format!(
                "#!/bin/sh\necho \"$*\" >> calls\ncase \"$1\" in\n\
                 version) exit {version} ;;\ndoctor) exit {doctor} ;;\n\
                 connect) exit {connect} ;;\nquery) exit {query} ;;\nesac\nexit 99\n"
            ),
        );
    }

    #[test]
    fn the_smoke_test_passes_with_the_binary_of_this_test_run() {
        let _alone = alone();
        for name in PLATFORM_JOBS {
            let checkout = tempfile::tempdir().expect("folder");
            let debug = checkout.path().join("target/debug");
            fs::create_dir_all(&debug).expect("folder");
            std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_ignatius"), debug.join("ignatius"))
                .expect("link");
            let output = run(&smoke_script(name), checkout.path());
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{name}: {output:?}");
            assert!(
                stdout.contains(env!("CARGO_PKG_VERSION")),
                "{name}: {stdout}"
            );
        }
    }

    #[test]
    fn the_smoke_test_asks_for_the_same_four_commands() {
        let _alone = alone();
        for name in PLATFORM_JOBS {
            let checkout = tempfile::tempdir().expect("folder");
            stand_in(checkout.path(), [0, 0, 2, 4]);
            let output = run(&smoke_script(name), checkout.path());
            assert!(output.status.success(), "{name}: {output:?}");
            let nowhere = "postgres://x@127.0.0.1:1/y?connect_timeout=2";
            assert_eq!(
                fs::read_to_string(checkout.path().join("calls")).expect("calls"),
                format!(
                    "version --verbose\ndoctor\nconnect {nowhere}\nquery {nowhere} -c SELECT 1\n"
                )
            );
        }
    }

    #[test]
    fn the_smoke_test_fails_for_a_missing_or_broken_binary() {
        let _alone = alone();
        for name in PLATFORM_JOBS {
            let script = smoke_script(name);
            let missing = tempfile::tempdir().expect("folder");
            assert!(!run(&script, missing.path()).status.success(), "{name}");

            let broken = tempfile::tempdir().expect("folder");
            stand_in(broken.path(), [0, 0, 2, 4]);
            let binary = broken.path().join("target/debug/ignatius");
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o644)).expect("mode");
            assert!(!run(&script, broken.path()).status.success(), "{name}");

            for codes in [
                [1, 0, 2, 4],
                [101, 0, 2, 4],
                [0, 1, 2, 4],
                [0, 0, 0, 4],
                [0, 0, 4, 4],
                [0, 0, 101, 4],
                [0, 0, 2, 0],
                [0, 0, 2, 2],
                [0, 0, 2, 139],
            ] {
                let checkout = tempfile::tempdir().expect("folder");
                stand_in(checkout.path(), codes);
                let output = run(&script, checkout.path());
                assert!(!output.status.success(), "{name} accepts {codes:?}");
            }
        }
    }
}
