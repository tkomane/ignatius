//! QA contract: a red check says something about the code.
//!
//! The expressions of the workflows are worked out for each event that starts them,
//! as GitHub does it, instead of compared as text. So the tests ask which runs share
//! a concurrency group and which Mac a run gets, however that is written.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// Every workflow by file name, without comments.
fn workflows() -> BTreeMap<String, String> {
    std::fs::read_dir(repository(".github/workflows"))
        .expect("workflows")
        .map(|entry| entry.expect("workflow").path())
        .map(|path| {
            let name = path.file_name().expect("a name").to_string_lossy();
            let text = std::fs::read_to_string(&path).expect("workflow text");
            let code: Vec<&str> = text
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
                .collect();
            (name.into_owned(), code.join("\n") + "\n")
        })
        .collect()
}

fn workflow(name: &str) -> String {
    workflows().remove(name).unwrap_or_else(|| panic!("{name}"))
}

/// The lines below a key at the start of a line.
fn section<'a>(workflow: &'a str, key: &str) -> Vec<&'a str> {
    workflow
        .lines()
        .skip_while(|line| line.trim_end() != format!("{key}:"))
        .skip(1)
        .take_while(|line| line.starts_with(' '))
        .collect()
}

fn value<'a>(lines: &[&'a str], key: &str) -> Option<&'a str> {
    let prefix = format!("{key}: ");
    lines
        .iter()
        .find_map(|line| line.trim().strip_prefix(&prefix))
}

fn triggers(workflow: &str) -> BTreeSet<String> {
    section(workflow, "on")
        .iter()
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .map(|line| line.trim().trim_end_matches(':').to_owned())
        .collect()
}

/// The jobs of a workflow, by name.
fn jobs(workflow: &str) -> BTreeMap<String, Vec<&str>> {
    let mut jobs: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut current = String::new();
    for line in section(workflow, "jobs") {
        if !line.starts_with("   ") {
            current = line.trim().trim_end_matches(':').to_owned();
        }
        jobs.entry(current.clone()).or_default().push(line);
    }
    jobs
}

// ---------------------------------------------------------------- events

/// What GitHub knows about the event that starts a run.
#[derive(Clone, Copy, Debug, Default)]
struct Event {
    label: &'static str,
    name: &'static str,
    git_ref: &'static str,
    /// The commit that is checked out. For a pull request GitHub makes it.
    sha: &'static str,
    /// Only for a pull request: its number, branch and newest commit.
    number: &'static str,
    head_ref: &'static str,
    head_sha: &'static str,
}

const MAIN: &str = "refs/heads/main";

const FIRST_MERGE: Event = Event {
    label: "a merge",
    name: "push",
    git_ref: MAIN,
    sha: "aaaa",
    number: "",
    head_ref: "",
    head_sha: "",
};
const SECOND_MERGE: Event = Event {
    label: "the next merge",
    sha: "bbbb",
    ..FIRST_MERGE
};
const TAG: Event = Event {
    label: "a version tag on the first merge",
    git_ref: "refs/tags/v0.1.0",
    ..FIRST_MERGE
};
const BY_HAND: Event = Event {
    label: "a run by hand on the first merge",
    name: "workflow_dispatch",
    ..FIRST_MERGE
};
const BY_HAND_ON_A_TAG: Event = Event {
    label: "a run by hand on the tag",
    name: "workflow_dispatch",
    ..TAG
};
const WEEKLY: Event = Event {
    label: "the weekly run on the first merge",
    name: "schedule",
    ..FIRST_MERGE
};
const PULL_REQUEST: Event = Event {
    label: "a pull request",
    name: "pull_request",
    git_ref: "refs/pull/7/merge",
    sha: "cccc",
    number: "7",
    head_ref: "topic",
    head_sha: "c0c0",
};
const PULL_REQUEST_AGAIN: Event = Event {
    label: "a newer push to it",
    sha: "dddd",
    head_sha: "d0d0",
    ..PULL_REQUEST
};
/// A branch of the same name, as every fork can have one.
const OTHER_PULL_REQUEST: Event = Event {
    label: "another pull request",
    git_ref: "refs/pull/8/merge",
    sha: "eeee",
    number: "8",
    head_sha: "e0e0",
    ..PULL_REQUEST
};

const EVENTS: [Event; 9] = [
    FIRST_MERGE,
    SECOND_MERGE,
    TAG,
    BY_HAND,
    BY_HAND_ON_A_TAG,
    WEEKLY,
    PULL_REQUEST,
    PULL_REQUEST_AGAIN,
    OTHER_PULL_REQUEST,
];

impl Event {
    fn ref_name(&self) -> &'static str {
        self.git_ref
            .trim_start_matches("refs/heads/")
            .trim_start_matches("refs/tags/")
            .trim_start_matches("refs/pull/")
    }

    /// One name from the `github` context. A name that is missing is empty.
    fn context(&self, name: &str, workflow: &str) -> String {
        match name {
            "github.event_name" => self.name,
            "github.ref" => self.git_ref,
            "github.ref_name" => self.ref_name(),
            "github.sha" => self.sha,
            "github.head_ref" => self.head_ref,
            "github.event.pull_request.number" => self.number,
            "github.event.pull_request.head.sha" => self.head_sha,
            "github.workflow" => workflow,
            _ => panic!("teach the test what {name} is"),
        }
        .to_owned()
    }

    /// `||`, `&&` and `==` over names and texts, in GitHub's order. Anything else
    /// panics, because a guess would hide a mistake.
    fn expression(&self, text: &str, workflow: &str) -> String {
        let truthy = |value: &String| !value.is_empty() && value != "false";
        let text = text.trim();
        if let Some((left, right)) = text.split_once("||") {
            let left = self.expression(left, workflow);
            return if truthy(&left) {
                left
            } else {
                self.expression(right, workflow)
            };
        }
        if let Some((left, right)) = text.split_once("&&") {
            let left = self.expression(left, workflow);
            return if truthy(&left) {
                self.expression(right, workflow)
            } else {
                left
            };
        }
        if let Some((left, right)) = text.split_once("==") {
            let equal = self
                .expression(left, workflow)
                .eq_ignore_ascii_case(&self.expression(right, workflow));
            return equal.to_string();
        }
        if let Some(literal) = text.strip_prefix('\'') {
            return literal.strip_suffix('\'').expect("a whole text").to_owned();
        }
        self.context(text, workflow)
    }

    /// A value of a workflow with its expressions filled in.
    fn fill(&self, value: &str, workflow: &str) -> String {
        let mut filled = String::new();
        let mut rest = value;
        while let Some((before, after)) = rest.split_once("${{") {
            let (expression, after) = after.split_once("}}").expect("a whole expression");
            filled.push_str(before);
            filled.push_str(&self.expression(expression, workflow));
            rest = after;
        }
        filled + rest
    }
}

#[test]
fn the_reader_of_expressions_follows_the_order_of_github() {
    let fill = |value: &str| BY_HAND.fill(value, "W");
    assert_eq!(
        fill("a-${{ github.event_name }}-b"),
        "a-workflow_dispatch-b"
    );
    assert_eq!(fill("${{ github.head_ref || github.ref_name }}"), "main");
    // `&&` binds before `||`.
    assert_eq!(fill("${{ 'x' || github.head_ref && 'y' }}"), "x");
    assert_eq!(fill("${{ github.head_ref && 'x' || 'y' }}"), "y");
    assert_eq!(
        fill("${{ github.event_name == 'push' && 'x' || 'y' }}"),
        "y"
    );
}

// ---------------------------------------------------------------- the Mac

/// Apple silicon is often not to be had, and GitHub calls that a failure. So nothing
/// that starts by itself may wait for one here.
#[test]
fn a_change_never_waits_for_apple_silicon_and_a_run_by_hand_gets_it() {
    let macos = workflow("macos.yml");
    let jobs = jobs(&macos);
    assert_eq!(jobs.keys().collect::<Vec<_>>(), ["test"]);
    let runner = value(&jobs["test"], "runs-on").expect("a runner");
    let mut asked = BTreeSet::new();
    for event in EVENTS {
        if !triggers(&macos).contains(event.name) {
            continue;
        }
        asked.insert(event.name);
        let expected = if event.name == "workflow_dispatch" {
            "macos-latest"
        } else {
            "macos-26-intel"
        };
        assert_eq!(event.fill(runner, "macOS"), expected, "{}", event.label);
    }
    // Each event that starts this workflow was looked at.
    assert_eq!(asked.len(), triggers(&macos).len());

    // No other workflow that runs for a pull request or for main asks for a Mac.
    for (name, text) in workflows() {
        let release = name == "release.yml";
        let by_hand = triggers(&text)
            .iter()
            .all(|event| event == "workflow_dispatch");
        if name != "macos.yml" && !release && !by_hand {
            assert!(!text.contains("macos-latest"), "{name}");
            assert!(!text.contains("macos-26"), "{name}");
        }
    }
    // The release does, and starts for a version tag and by hand only.
    let release = section(&workflow("release.yml"), "on").join("\n");
    assert!(release.starts_with("  push:\n    tags:\n"), "{release}");
    assert!(!release.contains("branches:"), "{release}");
}

// ---------------------------------------------------------------- cancelled runs

/// A cancelled run is a red one. Only a newer push to the same pull request may
/// cause it, because then nobody needs the old answer. GitHub compares groups across
/// workflows, so all of them are compared with each other.
#[test]
fn only_a_newer_push_to_the_same_pull_request_cancels_a_run() {
    let mut runs = Vec::new();
    let mut replacing = BTreeSet::new();
    for (name, text) in workflows() {
        let events = triggers(&text);
        if events.iter().all(|event| event == "workflow_dispatch") {
            continue;
        }
        let concurrency = section(&text, "concurrency");
        let Some(group) = value(&concurrency, "group") else {
            // Without a group nothing cancels it.
            assert!(!text.contains("cancel-in-progress"), "{name}");
            continue;
        };
        assert_eq!(value(&concurrency, "cancel-in-progress"), Some("true"));
        let title = text.lines().next().expect("a title");
        let title = title.strip_prefix("name: ").expect("a title");
        for event in EVENTS {
            if events.contains(event.name) {
                // GitHub does not tell upper from lower case here.
                let group = event.fill(group, title).to_lowercase();
                runs.push((name.clone(), event, group));
            }
        }
    }
    for (place, (name, event, group)) in runs.iter().enumerate() {
        for (other_name, other, other_group) in &runs[place + 1..] {
            let newer = name == other_name && !event.number.is_empty();
            let newer = newer && event.number == other.number;
            if newer {
                replacing.insert(name.clone());
            }
            assert_eq!(
                group == other_group,
                newer,
                "{name} for {}, {other_name} for {}: {group}",
                event.label,
                other.label
            );
        }
    }
    let expected = ["ci.yml", "codeql.yml", "macos-gate.yml", "macos.yml"];
    assert_eq!(replacing.iter().collect::<Vec<_>>(), expected);
}

// ---------------------------------------------------------------- the gate

/// What the gate tells its script about an event.
fn gate_environment(event: &Event) -> BTreeMap<&'static str, String> {
    let gate = workflow("macos-gate.yml");
    let jobs = jobs(&gate);
    ["HEAD_SHA", "HEAD_BRANCH", "EVENT_NAME"]
        .into_iter()
        .map(|name| {
            let given = value(&jobs["gate"], name).expect("given to the script");
            (name, event.fill(given, "macOS gate"))
        })
        .collect()
}

/// GitHub lists a run under the newest commit of a pull request, not under the merge
/// that it checks out, and under the name of its branch or tag.
#[test]
fn the_gate_looks_for_the_run_of_its_own_event() {
    let macos = triggers(&workflow("macos.yml"));
    let gate = triggers(&workflow("macos-gate.yml"));
    // It answers for each run but one by hand, which no merge waits for.
    let by_itself: BTreeSet<String> = macos
        .into_iter()
        .filter(|event| event != "workflow_dispatch")
        .collect();
    assert_eq!(gate, by_itself);
    for (event, sha, branch) in [
        (FIRST_MERGE, "aaaa", "main"),
        (SECOND_MERGE, "bbbb", "main"),
        (TAG, "aaaa", "v0.1.0"),
        (PULL_REQUEST, "c0c0", "topic"),
        (PULL_REQUEST_AGAIN, "d0d0", "topic"),
    ] {
        let given = gate_environment(&event);
        assert_eq!(given["HEAD_SHA"], sha, "{}", event.label);
        assert_eq!(given["HEAD_BRANCH"], branch, "{}", event.label);
        assert_eq!(given["EVENT_NAME"], event.name, "{}", event.label);
    }
}

/// The real script against a GitHub with a run for each event. Those on one commit
/// differ in their result, so that an answer from another run shows.
#[cfg(unix)]
#[test]
fn the_gate_answers_with_the_newest_attempt_of_its_own_run() {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = tempfile::tempdir().expect("a directory");
    let gh = directory.path().join("gh");
    std::fs::write(
        &gh,
        r#"#!/usr/bin/env bash
case "$*" in
  *actions/runs/*/jobs*) echo "90 failure 5 12" ;;
  *check-runs*) ;;
  *workflows/macos.yml/runs*"head_sha=aaaa -f event=push -f branch=main "*) echo "1 completed success 3" ;;
  *workflows/macos.yml/runs*"head_sha=aaaa -f event=push -f branch=v0.1.0 "*) echo "2 completed failure 1" ;;
  *workflows/macos.yml/runs*"head_sha=bbbb -f event=push -f branch=main "*) echo "3 completed failure 1" ;;
  *workflows/macos.yml/runs*"head_sha=d0d0 -f event=pull_request -f branch=topic "*) echo "4 completed success 1" ;;
  *) echo "unexpected request: $*" >&2; exit 9 ;;
esac
"#,
    )
    .expect("a stand-in for gh");
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).expect("executable");
    let path = std::env::var("PATH").expect("PATH");
    for (event, code, says) in [
        (
            FIRST_MERGE,
            0,
            "on attempt 3: https://github.com/o/r/actions/runs/1",
        ),
        (TAG, 1, "https://github.com/o/r/actions/runs/2"),
        (SECOND_MERGE, 1, "https://github.com/o/r/actions/runs/3"),
        (
            PULL_REQUEST_AGAIN,
            0,
            "https://github.com/o/r/actions/runs/4",
        ),
    ] {
        let output = std::process::Command::new("bash")
            .arg(repository("scripts/await-macos-tests.sh"))
            .env("PATH", format!("{}:{path}", directory.path().display()))
            .env("REPOSITORY", "o/r")
            .envs(gate_environment(&event))
            .env("POLL_SECONDS", "0")
            .env("LIMIT_SECONDS", "10")
            .env_remove("GITHUB_STEP_SUMMARY")
            .output()
            .expect("run the gate");
        let text = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(code), "{}: {text}", event.label);
        assert!(text.trim_end().ends_with(says), "{}: {text}", event.label);
    }
}

// ---------------------------------------------------------------- Dependabot

/// Dependabot moves these pins every week. A test that repeats one fails then, on
/// every platform, for a change that breaks nothing.
#[test]
fn no_test_repeats_the_commit_of_an_action() {
    let mut pins = BTreeSet::new();
    for text in workflows().values() {
        for line in text.lines().filter(|line| line.contains("uses: ")) {
            if let Some((_, commit)) = line.split_once('@') {
                pins.insert(commit.split(' ').next().unwrap_or_default().to_owned());
            }
        }
    }
    assert!(pins.len() >= 5, "{pins:?}");
    for entry in std::fs::read_dir(repository("tests")).expect("tests") {
        let path = entry.expect("a test").path();
        if path.extension().is_some_and(|kind| kind == "rs") {
            let text = std::fs::read_to_string(&path).expect("a test");
            for pin in &pins {
                assert!(!text.contains(pin.as_str()), "{}: {pin}", path.display());
            }
        }
    }
}

/// Between releases the licence texts may lag behind `Cargo.lock`. What keeps old
/// texts out of a release is this check, before anything is built.
#[test]
fn a_release_builds_nothing_before_it_compared_the_licence_texts() {
    const COMPARE: &str = "run: python3 scripts/third-party-licenses.py --check";
    let release = workflow("release.yml");
    let jobs = jobs(&release);
    let comparing: Vec<&String> = jobs
        .iter()
        .filter(|(_, lines)| lines.iter().any(|line| line.trim() == COMPARE))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(comparing.len(), 1, "{comparing:?}");
    let gate = comparing[0].as_str();

    // The step has a name and a command, so no condition and no permission to fail.
    let lines = &jobs[gate];
    let place = lines
        .iter()
        .position(|line| line.trim() == COMPARE)
        .expect("the step");
    assert!(lines[place - 1].starts_with("      - name: "), "{lines:?}");
    assert!(lines[place + 1].starts_with("      - "), "{lines:?}");

    let needs = |name: &str| -> Vec<&str> {
        value(&jobs[name], "needs")
            .unwrap_or_default()
            .trim_matches(['[', ']'])
            .split(',')
            .map(str::trim)
            .filter(|need| !need.is_empty())
            .collect()
    };
    let before: BTreeSet<&str> = needs(gate).into_iter().collect();
    for (name, lines) in &jobs {
        // A condition of a job could let it run after a failure.
        assert!(
            !lines
                .iter()
                .any(|line| line.starts_with("    if:") || line.contains("continue-on-error")),
            "{name}"
        );
        if name == gate || before.contains(name.as_str()) {
            assert!(!lines.iter().any(|line| line.contains("upload-artifact")));
            continue;
        }
        let mut reached = BTreeSet::new();
        let mut open = needs(name);
        while let Some(need) = open.pop() {
            if reached.insert(need) {
                open.extend(needs(need));
            }
        }
        assert!(reached.contains(gate), "{name} does not wait for {gate}");
    }
}
