//! QA contract: who may read and who may write the build cache of the macOS tests.
//!
//! The two inputs are worked out for each kind of run instead of compared as text,
//! with the action's documented defaults for an input that is missing. An action
//! ignores an input it does not know, so a misspelt one counts as missing here too.

use std::collections::BTreeMap;
use std::path::Path;

const CACHE: &str = "Swatinem/rust-cache@";

fn workflows() -> BTreeMap<String, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    std::fs::read_dir(root)
        .expect("workflows")
        .map(|entry| entry.expect("workflow").path())
        .map(|path| {
            let name = path.file_name().expect("name").to_string_lossy();
            let text = std::fs::read_to_string(&path).expect("workflow text");
            // Comments may speak of what a workflow does not do.
            let code: Vec<&str> = text
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
                .collect();
            (name.into_owned(), code.join("\n") + "\n")
        })
        .collect()
}

fn macos() -> String {
    workflows().remove("macos.yml").expect("macos.yml")
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The jobs of a workflow by the name that `rust-cache` puts into its key.
fn jobs(workflow: &str) -> BTreeMap<String, String> {
    let (_, rest) = workflow.split_once("\njobs:\n").expect("jobs");
    let mut jobs = BTreeMap::new();
    let mut current = String::new();
    for line in rest.lines() {
        if indentation(line) == 2 {
            current = line.trim().trim_end_matches(':').to_owned();
        }
        let text: &mut String = jobs.entry(current.clone()).or_default();
        text.push_str(line);
        text.push('\n');
    }
    jobs
}

/// The events that start a workflow.
fn triggers(workflow: &str) -> Vec<String> {
    let (_, rest) = workflow.split_once("on:\n").expect("triggers as a mapping");
    rest.lines()
        .take_while(|line| line.starts_with(' '))
        .filter(|line| indentation(line) == 2)
        .map(|line| line.trim().split(':').next().unwrap_or_default().to_owned())
        .collect()
}

/// The one cache step of macos.yml, line by line.
fn cache_step(workflow: &str) -> Vec<String> {
    assert_eq!(
        workflow.to_lowercase().matches("cache@").count(),
        1,
        "macos.yml has one cache step and no other cache action"
    );
    let mut lines = workflow.lines().skip_while(|line| !line.contains(CACHE));
    let first = lines.next().expect("the cache step");
    assert!(first.trim_start().starts_with("- uses: "), "{first}");
    let mut step = vec![first.trim().to_owned()];
    step.extend(
        lines
            .take_while(|line| indentation(line) > indentation(first))
            .map(|line| line.trim().to_owned()),
    );
    step
}

fn input(step: &[String], name: &str, default: &str) -> String {
    step.iter()
        .find_map(|line| line.strip_prefix(&format!("{name}: ")))
        .unwrap_or(default)
        .to_owned()
}

/// Whether an input is on for a run on `git_ref`. Knows the few forms that make
/// sense here and refuses others, because a guess would hide a mistake.
fn on(value: &str, git_ref: &str) -> bool {
    match value.trim_matches(['"', '\'']) {
        "true" => return true,
        "false" => return false,
        _ => {}
    }
    let mut expression = value
        .strip_prefix("${{ ")
        .and_then(|value| value.strip_suffix(" }}"))
        .unwrap_or_else(|| panic!("not an expression: {value}"));
    let mut wanted = true;
    if let Some(rest) = expression.strip_prefix('!') {
        (expression, wanted) = (rest, false);
    }
    let quoted = |text: &str| -> Option<String> {
        Some(text.strip_prefix('\'')?.strip_suffix('\'')?.to_owned())
    };
    let argument =
        |start: &str, end: &str| quoted(expression.strip_prefix(start)?.strip_suffix(end)?.trim());
    let result = if let Some(prefix) = argument("startsWith(github.ref, ", ")") {
        git_ref.starts_with(&prefix)
    } else if let Some(name) = argument("github.ref == ", "") {
        git_ref == name
    } else if let Some(name) = argument("github.ref != ", "") {
        git_ref != name
    } else {
        panic!("read this expression by hand and teach the test: {value}")
    };
    result == wanted
}

#[test]
fn a_version_tag_reads_and_writes_no_cache_and_only_main_writes_one() {
    let step = cache_step(&macos());
    // Without the input the action restores, and saves.
    let lookup_only = input(&step, "lookup-only", "false");
    let save_if = input(&step, "save-if", "true");
    for (git_ref, restores, saves) in [
        ("refs/heads/main", true, true),
        ("refs/pull/457/merge", true, false),
        // A run started by hand can be on any branch or tag.
        ("refs/heads/claude/ci-macos-cache", true, false),
        ("refs/heads/main-2", true, false),
        ("refs/heads/refs/tags/v1", true, false),
        ("refs/tags/v0.1.0", false, false),
        ("refs/tags/v0.1.0-rc.1", false, false),
        ("refs/tags/main", false, false),
    ] {
        assert_eq!(!on(&lookup_only, git_ref), restores, "restore on {git_ref}");
        assert_eq!(on(&save_if, git_ref), saves, "save on {git_ref}");
    }
}

#[test]
fn the_cache_step_is_the_reviewed_action_and_says_nothing_else() {
    let step = cache_step(&macos());
    let mut names: Vec<&str> = step[1..]
        .iter()
        .map(|line| line.split(':').next().unwrap_or_default())
        .collect();
    names.sort_unstable();
    // No condition, no shared key, no cache of a failed build.
    assert_eq!(names, ["lookup-only", "save-if", "with"]);

    let commit = |line: &str| -> String {
        let (_, rest) = line.split_once(CACHE).expect("the action");
        rest.split(' ').next().unwrap_or_default().to_owned()
    };
    let pinned = commit(&step[0]);
    assert!(
        pinned.len() == 40 && pinned.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "an action that is not pinned to a commit can change under this contract: {pinned}"
    );
    for (name, text) in workflows() {
        for line in text.lines().filter(|line| line.contains(CACHE)) {
            assert_eq!(commit(line), pinned, "{name} runs another rust-cache");
        }
    }
}

/// The compiler is part of the key, and a restore after the first build is no use.
#[test]
fn the_cache_is_restored_between_the_toolchain_and_the_first_build() {
    let workflow = macos();
    let place = |text: &str| {
        workflow
            .find(text)
            .unwrap_or_else(|| panic!("macos.yml has no {text}"))
    };
    assert!(place("dtolnay/rust-toolchain@") < place(CACHE));
    assert!(place(CACHE) < place("cargo "));
}

/// The security audit needs no exception, and the run that restores a cache has
/// nothing that it could pass on.
#[test]
fn the_macos_tests_can_distribute_nothing() {
    let workflow = macos();
    assert!(workflow.contains("\npermissions:\n  contents: read\n"));
    assert_eq!(workflow.matches("permissions:").count(), 1);
    for forbidden in [
        ": write",
        "write-all",
        "secrets.",
        "github.token",
        "upload-",
    ] {
        assert!(!workflow.contains(forbidden), "{forbidden}");
    }
    let audit = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/zizmor.yml");
    let audit = std::fs::read_to_string(audit).expect("zizmor.yml");
    assert!(!audit.contains("- macos.yml"));
}

/// GitHub keeps what a pull request saves apart from `main`. A trigger that runs
/// for somebody else's change with the rights of `main` would undo that, for every
/// cache of the repository.
#[test]
fn nothing_saves_a_cache_for_main_from_somebody_elses_change() {
    let mut cached = 0;
    for (name, text) in workflows() {
        if !text.contains(CACHE) {
            continue;
        }
        cached += 1;
        for event in triggers(&text) {
            assert!(
                ["push", "pull_request", "workflow_dispatch", "schedule"].contains(&event.as_str()),
                "{name} uses a cache and starts on {event}"
            );
        }
    }
    assert!(cached > 1, "this looked at too little");
    assert_eq!(
        triggers(&macos()),
        ["push", "pull_request", "workflow_dispatch"]
    );
}

/// `rust-cache` puts the job's name into the key, unless a key is shared. A job that
/// builds something for users must not find what the macOS tests saved.
#[test]
fn no_workflow_that_builds_for_users_can_ask_for_the_cache_of_the_macos_tests() {
    let own: Vec<String> = jobs(&macos()).into_keys().collect();
    assert_eq!(own, ["test"]);
    let mut builders = 0;
    for (name, text) in workflows() {
        for key in ["shared-key:", "prefix-key:", "add-job-id-key:"] {
            assert!(!text.contains(key), "{name} sets {key}");
        }
        if !text.contains("actions/upload-artifact@") {
            continue;
        }
        for (job, body) in jobs(&text) {
            if body.contains(CACHE) {
                builders += 1;
                assert!(!own.contains(&job), "{name} has a cached job named {job}");
            }
        }
    }
    assert!(builders > 1, "this looked at too little");
}
