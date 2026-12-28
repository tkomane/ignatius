//! QA contract: what a build carries, as Cargo resolves it and not as `Cargo.toml` reads.
//! A development build stays small, the ways back in the guide work, and the settings
//! that a release rests on hold.

use std::process::Command;

use serde_json::Value;

const GUIDE: &str = "docs/operations/local-development.md";

/// How Cargo would compile the code of this repository for a command: the named
/// settings, once for each different answer. `--unit-graph` prints the plan and compiles
/// nothing. It is not stable yet, so Cargo needs the variable to print it.
fn plan(command: &str, variable: Option<(&str, &str)>, settings: &[&str]) -> String {
    let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()));
    // What the caller chose for its own build is not what the project says.
    for (name, _) in std::env::vars_os() {
        let text = name.to_string_lossy();
        if text.starts_with("CARGO_PROFILE_") || text.ends_with("INCREMENTAL") {
            cargo.env_remove(&name);
        }
    }
    let target = tempfile::tempdir().expect("a directory");
    let output = cargo
        .args(command.split(' ').skip(1))
        .args(["--locked", "--offline", "--unit-graph"])
        .args(["-Z", "unstable-options"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("CARGO_TARGET_DIR", target.path())
        .env("CARGO_BUILD_BUILD_DIR", target.path())
        .env("RUSTC_BOOTSTRAP", "1")
        .envs(variable)
        .output()
        .expect("run cargo");
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{command}: {log}");
    let graph: Value = serde_json::from_slice(&output.stdout).expect("a plan");
    let mut answers: Vec<String> = graph["units"]
        .as_array()
        .expect("units")
        .iter()
        .filter(|unit| {
            let package = unit["pkg_id"].as_str().expect("a package");
            package.starts_with("path+") && unit["target"]["kind"][0] != "custom-build"
        })
        .map(|unit| {
            let answer = settings.iter().map(|name| {
                let value = unit["profile"][*name].to_string();
                let value = match *name {
                    // It also says who decided: {"resolved":{"Named":"debuginfo"}}.
                    "strip" => ["symbols", "debuginfo"]
                        .into_iter()
                        .find(|word| value.contains(word))
                        .unwrap_or("nothing"),
                    _ => value.trim_matches('"'),
                };
                format!("{name} {value}")
            });
            answer.collect::<Vec<_>>().join(", ")
        })
        .collect();
    answers.sort();
    answers.dedup();
    answers.join("; ")
}

const DEVELOPMENT: [&str; 5] = [
    "opt_level",
    "debuginfo",
    "incremental",
    "debug_assertions",
    "overflow_checks",
];

/// Each test program pays again for what a build carries. The checks stay: without them
/// a test does not notice a number that overflows.
#[test]
fn a_development_build_is_small_and_still_checks() {
    for command in [
        "cargo build --workspace --all-targets --all-features",
        "cargo test --no-run --workspace --all-targets --all-features",
    ] {
        assert_eq!(
            plan(command, None, &DEVELOPMENT),
            "opt_level 0, debuginfo 0, incremental false, debug_assertions true, \
             overflow_checks true",
            "{command}"
        );
    }
}

/// The guide says how to get back what the profile gives up. Cargo is asked with the
/// words of the guide, so that a reader who copies them gets what they promise.
#[test]
fn the_ways_back_in_the_guide_work() {
    let guide = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GUIDE);
    let guide = std::fs::read_to_string(guide).expect("the guide");
    let written = |start: &str| {
        guide
            .split('`')
            .find(|code| code.starts_with(start))
            .unwrap_or_else(|| panic!("{GUIDE} does not say `{start}...`"))
    };

    let debugger = written("cargo build --profile ");
    assert_eq!(
        plan(debugger, None, &["debuginfo", "strip"]),
        "debuginfo 2, strip nothing",
        "{debugger}"
    );

    let rebuilds = written("export CARGO_");
    let variable = rebuilds["export ".len()..].split_once('=');
    assert_eq!(
        plan("cargo build", variable, &["incremental"]),
        "incremental true",
        "{rebuilds}"
    );
}

/// The record of a release says how both of its programs were compiled, and
/// `candidate_inventory.rs` refuses any other optimisation, for the packaging program
/// too. That one comes from the development profile, so a change there can stop a
/// release. The names of functions stay in the released program for a crash report.
#[test]
fn a_release_is_compiled_as_its_record_says() {
    assert_eq!(
        plan(
            "cargo build --release",
            None,
            &[
                "name",
                "opt_level",
                "lto",
                "codegen_units",
                "panic",
                "strip",
                "debuginfo",
                "incremental",
            ]
        ),
        "name release, opt_level 3, lto thin, codegen_units 1, panic unwind, \
         strip debuginfo, debuginfo 0, incremental false"
    );
    assert_eq!(
        plan("cargo build --package xtask", None, &["name", "opt_level"]),
        "name dev, opt_level 0"
    );
}

/// A failed test is read from its backtrace. This program is built with the profile, so
/// it asks itself. Windows keeps the names in a file of its own, and is not covered.
#[cfg(unix)]
#[test]
fn a_backtrace_still_names_its_functions() {
    #[inline(never)]
    fn the_function_that_failed() -> String {
        std::backtrace::Backtrace::force_capture().to_string()
    }
    let backtrace = the_function_that_failed();
    assert!(
        backtrace.contains("the_function_that_failed"),
        "{backtrace}"
    );
}
