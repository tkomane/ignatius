//! QA contract: fewer jobs, and each answer still means what it says.
//!
//! GitHub merges on the name of a check and accepts a skipped job as a pass. So these
//! tests work out which job answers under which name, for each event, and what could
//! make it green without its work. The comparison of the PostgreSQL images runs as the
//! real script against a registry that gives every kind of bad answer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The checks that hold a merge, by the ruleset of `main` or, for the security audit and
/// PostgreSQL 15 to 17, by the rule of the project. GitHub itself gives one more, `CodeQL`.
const REQUIRED: [&str; 20] = [
    "Analyze (actions)",
    "Analyze (python)",
    "Analyze (rust)",
    "Dependency advisories and licences",
    "Format, lints and API documentation",
    "Generated output and lockfile drift",
    "GitHub Actions security audit",
    "GitHub Actions semantics",
    "Minimum supported Rust 1.90",
    "PostgreSQL 14",
    "PostgreSQL 15",
    "PostgreSQL 16",
    "PostgreSQL 17",
    "PostgreSQL 18",
    "PostgreSQL 18 Unix socket",
    "Release evidence scope and secret scan",
    "Repository secret scan",
    "Test on Linux",
    "Test on Windows",
    "Test on macOS",
];
const MAC: &str = "Test on macOS";
const BY_HAND: &str = "workflow_dispatch";

fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repository(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .replace("\r\n", "\n")
}

/// Every workflow by file name, without comments and empty lines.
fn workflows() -> BTreeMap<String, String> {
    std::fs::read_dir(repository(".github/workflows"))
        .expect("workflows")
        .map(|entry| entry.expect("a workflow").file_name())
        .map(|name| {
            let name = name.to_string_lossy().into_owned();
            let code: Vec<String> = read(&format!(".github/workflows/{name}"))
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
                .map(str::to_owned)
                .collect();
            (name, code.join("\n") + "\n")
        })
        .collect()
}

/// The lines below a key, up to the next one that is not deeper.
fn below<'a>(lines: &[&'a str], key: &str) -> Vec<&'a str> {
    let depth = key.len() - key.trim_start().len();
    lines
        .iter()
        .skip_while(|line| line.split(" #").next().unwrap_or_default().trim_end() != key)
        .skip(1)
        .take_while(|line| line.len() - line.trim_start().len() > depth)
        .copied()
        .collect()
}

/// Each event that starts a workflow, with its filters.
fn triggers(text: &str) -> BTreeMap<String, Vec<&str>> {
    let lines: Vec<&str> = text.lines().collect();
    // `on: push` or `on: [push]` would hide an event from this reader.
    assert!(
        lines.contains(&"on:"),
        "events are listed one below another"
    );
    let events = below(&lines, "on:");
    events
        .iter()
        .filter(|line| !line.starts_with("   "))
        .map(|line| {
            let name = line.trim().strip_suffix(':').expect("an event");
            (name.to_owned(), below(&events, line))
        })
        .collect()
}

/// The jobs of a workflow, by key.
fn jobs(text: &str) -> BTreeMap<String, Vec<&str>> {
    let lines: Vec<&str> = text.lines().collect();
    let all = below(&lines, "jobs:");
    all.iter()
        .filter(|line| !line.starts_with("   "))
        .map(|line| {
            (
                line.trim().trim_end_matches(':').to_owned(),
                below(&all, line),
            )
        })
        .collect()
}

/// A value of the job itself, not of one of its steps.
fn of_job<'a>(job: &[&'a str], key: &str) -> Option<&'a str> {
    job.iter()
        .find_map(|line| line.strip_prefix(&format!("    {key}:")))
        .map(str::trim)
}

/// `${{ github.event_name == 'x' && 'yes' || 'no' }}` for one event. Every other
/// expression panics, because a guess would hide a mistake.
fn for_event(value: &str, event: &str) -> String {
    let Some(expression) = value.strip_prefix("${{ github.event_name == ") else {
        assert!(!value.contains("github."), "teach the test {value}");
        return value.trim_matches('"').to_owned();
    };
    let parts: Vec<&str> = expression.split('\'').collect();
    let ["", asked, " && ", yes, " || ", no, " }}"] = parts[..] else {
        panic!("teach the test {value}");
    };
    if event == asked { yes } else { no }.to_owned()
}

/// The names under which a job reports, one for each entry of its matrix.
fn checks(key: &str, job: &[&str], event: &str) -> Vec<String> {
    let name = for_event(of_job(job, "name").unwrap_or(key), event);
    let Some((before, rest)) = name.split_once("${{ matrix.") else {
        // What somebody types may follow a text that is no required name already.
        let (fixed, typed) = name.split_once("${{ ").unwrap_or((&name, "inputs."));
        assert!(typed.starts_with("inputs."), "teach the test {name}");
        let could_be = |check: &&str| check.starts_with(fixed);
        assert!(fixed == name || !REQUIRED.iter().any(could_be), "{name}");
        return vec![name];
    };
    let (field, after) = rest.split_once(" }}").expect("a whole expression");
    let matrix = below(job, "      matrix:");
    let prefix = format!("{field}: ");
    let values: Vec<&str> = matrix
        .iter()
        .filter_map(|line| {
            let line = line.trim();
            line.strip_prefix("- ")
                .unwrap_or(line)
                .strip_prefix(&prefix)
        })
        .flat_map(|value| value.trim_matches(['[', ']']).split(", "))
        .map(|value| value.trim_matches('"'))
        .collect();
    assert!(!values.is_empty(), "{key} has no matrix.{field}");
    values
        .iter()
        .map(|value| format!("{before}{value}{after}"))
        .collect()
}

// ---------------------------------------------------------------- the required checks

/// A skipped job counts as a pass. A condition skips one, and so does a job before it
/// that failed. A name that two jobs share is answered by whichever ends last.
#[test]
fn each_required_check_is_one_job_that_a_pull_request_cannot_skip() {
    let workflows = workflows();
    let mut given: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (file, text) in &workflows {
        let events = triggers(text);
        let Some(filters) = events.get("pull_request") else {
            continue;
        };
        // A filter leaves a required check waiting for ever. CodeQL names `main`, the
        // only branch with the rule.
        assert!(
            filters.is_empty() || filters == &["    branches: [main]"],
            "{file}: {filters:?}"
        );
        for (key, job) in jobs(text) {
            for check in checks(&key, &job, "pull_request") {
                if REQUIRED.contains(&check.as_str()) {
                    for may_skip in ["if", "needs", "continue-on-error"] {
                        assert_eq!(of_job(&job, may_skip), None, "{file}: {check}");
                    }
                }
                given.entry(check).or_default().push(file.clone());
            }
        }
    }
    for check in REQUIRED {
        assert_eq!(
            given.get(check).map(Vec::len),
            Some(1),
            "{check}: {given:?}"
        );
    }
    assert_eq!(given[MAC], ["macos.yml"]);
}

/// Somebody can start a workflow by hand on the branch of a pull request, and GitHub
/// lists its checks on the same commit.
#[test]
fn only_a_run_that_a_change_starts_answers_for_the_macos_check() {
    let mut answers = BTreeSet::new();
    for (file, text) in &workflows() {
        for event in triggers(text).keys() {
            for (key, job) in jobs(text) {
                if !checks(&key, &job, event).contains(&MAC.to_owned()) {
                    continue;
                }
                let machine = of_job(&job, "runs-on").expect("a machine");
                let machine = for_event(machine, event);
                assert!(machine.starts_with("macos-"), "{file}: {machine}");
                answers.insert((file.clone(), event.clone()));
            }
        }
    }
    let expected = ["pull_request", "push"].map(|event| ("macos.yml".into(), event.into()));
    assert_eq!(answers, BTreeSet::from(expected));

    let workflows = workflows();
    let job = &jobs(&workflows["macos.yml"])["test"];
    for check in checks("test", job, BY_HAND) {
        assert!(!REQUIRED.contains(&check.as_str()), "{check}");
    }
}

/// The name says that the tests ran on that commit, so no step of the job may be left
/// out, may fail unseen or may look at another commit.
#[test]
fn the_macos_check_is_green_only_after_all_of_its_steps() {
    let workflows = workflows();
    let jobs = jobs(&workflows["macos.yml"]);
    assert_eq!(jobs.len(), 1, "a second job would need a name of its own");
    let job = &jobs["test"];
    for line in job {
        let line = line.trim();
        let line = line.strip_prefix("- ").unwrap_or(line);
        for escape in ["if:", "continue-on-error:", "ref:", "repository:"] {
            assert!(!line.starts_with(escape), "{line}");
        }
        for swallowed in ["|| true", "|| :", "--no-run", "exit 0"] {
            assert!(!line.contains(swallowed), "{line}");
        }
    }
    let runs = |command: &str| {
        let run = format!("run: {command}");
        job.iter()
            .any(|line| line.trim().trim_start_matches("- ") == run)
    };
    assert!(runs(
        "cargo test --locked --workspace --all-targets --all-features"
    ));
    assert!(runs("cargo test --locked --workspace --doc --all-features"));
}

// ---------------------------------------------------------------- a version tag

/// GitHub starts a workflow for a tag also when its `push` has no filter at all, or one
/// for paths only.
#[test]
fn a_version_tag_starts_nothing_but_the_release() {
    let mut started = Vec::new();
    for (file, text) in workflows() {
        let events = triggers(&text);
        assert!(!events.contains_key("create"), "{file} starts for a tag");
        let Some(filters) = events.get("push") else {
            continue;
        };
        let has = |key: &str| filters.iter().any(|line| line.trim().starts_with(key));
        if has("tags") || !has("branches:") {
            started.push(file);
        }
    }
    assert_eq!(started, ["release.yml"]);
}

/// Nothing checks by machine that a commit was green on `main` before its tag. The
/// release steps ask a person, so they must name each workflow that runs there.
#[test]
fn the_release_steps_name_every_run_that_a_tag_no_longer_repeats() {
    let on_main: BTreeSet<String> = workflows()
        .values()
        .filter(|text| {
            triggers(text)
                .get("push")
                .is_some_and(|filters| filters.contains(&"    branches: [main]"))
        })
        .map(|text| {
            let title = text
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("name: "));
            title.expect("a title").to_owned()
        })
        .collect();

    let release = read("docs/operations/release.md");
    let (_, steps) = release.split_once("\n## Steps\n").expect("the steps");
    let steps = steps.split("\n## ").next().unwrap_or_default();
    let steps = steps.split_whitespace().collect::<Vec<_>>().join(" ");
    let (before, _) = steps
        .split_once(" runs of this commit on `main` are green")
        .expect("a step that asks for green runs");
    let (_, sentence) = before.rsplit_once(". ").expect("a step");
    let named: BTreeSet<String> = sentence
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    assert_eq!(named, on_main);

    // A moved image is no longer red, so the step has to lead to the real table.
    let ci = &workflows()["ci.yml"];
    let (_, table) = steps.split_once("the table \"").expect("a table");
    let title = table.split('"').next().unwrap_or_default();
    assert!(ci.contains(&format!("printf '### {title}\\n")), "{title}");
}

/// A reader who follows the current instructions must not end at a file that is gone.
#[test]
fn the_current_instructions_name_only_workflows_that_exist() {
    let verification = read("docs/operations/verification.md");
    let current = verification.split("\n## ").nth(1).expect("the coverage");
    let release = read("docs/operations/release.md");
    let (_, steps) = release.split_once("\n## Steps\n").expect("the steps");
    let steps = steps.split("\n## ").next().unwrap_or_default();
    let mac = read("docs/operations/mac-check.md");
    let mut named = BTreeSet::new();
    for text in [current, steps, &mac] {
        named.extend(
            text.split('`')
                .filter(|word| !word.contains([' ', '/', '\n', '*']))
                .filter(|word| {
                    Path::new(word)
                        .extension()
                        .is_some_and(|kind| kind == "yml")
                }),
        );
    }
    assert!(named.contains("macos.yml"), "{named:?}");
    let workflows = workflows();
    for name in named {
        assert!(workflows.contains_key(name), "{name} is gone");
    }
}

// ---------------------------------------------------------------- the PostgreSQL images

#[cfg(unix)]
mod images {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::Command;

    use super::{below, jobs, read, repository, workflows};

    const MAJORS: [&str; 5] = ["14", "15", "16", "17", "18"];

    /// What the registry says about one major.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Answer {
        Same,
        Moved,
        Refused,
        Says(&'static str),
    }

    use Answer::{Moved, Refused, Same, Says};

    const NEWER: &str = "sha256:abababababababababababababababababababababababababababababababab";

    /// Whatever is not one digest. The last three carry a real one, or an order to GitHub.
    const FAULTS: [Answer; 9] = [
        Refused,
        Says(""),
        Says("<no value>"),
        Says("sha256:abab"),
        Says("sha256:ABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABAB"),
        Says("sha512:abababababababababababababababababababababababababababababababab"),
        Says("sha256:abababababababababababababababababababababababababababababababab0"),
        Says("sha256:abababababababababababababababababababababababababababababababab\nUNTRUSTED"),
        Says("UNTRUSTED\n::warning::UNTRUSTED\n| 14 | UNTRUSTED |"),
    ];

    struct Registry {
        folder: tempfile::TempDir,
        script: String,
    }

    struct Seen {
        green: bool,
        output: String,
        warned: Vec<String>,
        rows: Vec<String>,
    }

    impl Registry {
        fn new() -> Self {
            let folder = tempfile::tempdir().expect("a folder");
            let at = |path: &str| folder.path().join(path);
            std::fs::create_dir(at("docker")).expect("a folder");
            std::fs::create_dir(at("bin")).expect("a folder");
            for file in ["docker/postgres-image.sh", "docker/postgres-images.env"] {
                std::fs::write(at(file), read(file)).expect("a copy");
            }
            std::fs::write(
                at("bin/docker"),
                "#!/usr/bin/env bash\n\
                 major=\"${!#}\"; major=\"${major#postgres:}\"; major=\"${major%-alpine}\"\n\
                 refused=\"REFUSED_$major\"; answer=\"ANSWER_$major\"\n\
                 if [[ -n \"${!refused:-}\" ]]; then echo 'no such image' >&2; exit 1; fi\n\
                 printf '%s\\n' \"${!answer}\"\n",
            )
            .expect("a stand-in for docker");
            for program in ["docker/postgres-image.sh", "bin/docker"] {
                make_executable(&at(program));
            }

            let workflows = workflows();
            let jobs = jobs(&workflows["ci.yml"]);
            let script = below(&jobs["postgres-fixture-drift"], "        run: |")
                .iter()
                .map(|line| line.strip_prefix("          ").expect("a margin"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(script.contains("imagetools inspect"), "{script}");
            Self { folder, script }
        }

        fn reviewed(major: &str) -> String {
            let map = read("docker/postgres-images.env");
            let key = format!("IGNATIUS_POSTGRES_IMAGE_{major}=");
            let image = map.lines().find_map(|line| line.strip_prefix(&key));
            let (_, digest) = image.and_then(|image| image.split_once('@')).expect(major);
            digest.to_owned()
        }

        fn compare(&self, answers: [Answer; 5]) -> Seen {
            let summary = self.folder.path().join("summary.md");
            std::fs::write(&summary, "").expect("a summary");
            let path = std::env::var("PATH").expect("PATH");
            let bin = self.folder.path().join("bin");
            let mut command = Command::new("bash");
            // The options that GitHub gives to `shell: bash`.
            command
                .args([
                    "--noprofile",
                    "--norc",
                    "-eo",
                    "pipefail",
                    "-c",
                    &self.script,
                ])
                .current_dir(self.folder.path())
                .env("PATH", format!("{}:{path}", bin.display()))
                // As on GitHub's Linux machine, `[a-f]` holds no capital letter.
                .env("LC_ALL", "C")
                .env("GITHUB_STEP_SUMMARY", &summary);
            for (major, answer) in MAJORS.into_iter().zip(answers) {
                let says = match answer {
                    Same => Self::reviewed(major),
                    Moved => NEWER.to_owned(),
                    Says(text) => text.to_owned(),
                    Refused => {
                        command.env(format!("REFUSED_{major}"), "yes");
                        continue;
                    }
                };
                command.env(format!("ANSWER_{major}"), says);
            }
            let done = command.output().expect("run the comparison");
            let stdout = String::from_utf8_lossy(&done.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&done.stderr).into_owned();
            let summary = std::fs::read_to_string(&summary).expect("the summary");
            // GitHub reads an order at the start of a line, from both streams.
            let warned = stdout
                .lines()
                .chain(stderr.lines())
                .filter(|line| line.trim_start().starts_with("::"))
                .map(str::to_owned)
                .collect();
            let rows = summary
                .lines()
                .filter(|line| line.starts_with("| 1"))
                .map(str::to_owned)
                .collect();
            Seen {
                green: done.status.success(),
                output: stdout + &stderr + &summary,
                warned,
                rows,
            }
        }

        /// One round, held against the three promises: red for a fault and for nothing
        /// else, one warning for each move, and one row for each major.
        fn check(&self, answers: [Answer; 5]) {
            let seen = self.compare(answers);
            let fault = answers.iter().any(|answer| ![Same, Moved].contains(answer));
            assert_eq!(seen.green, !fault, "{answers:?}: {}", seen.output);
            assert!(!seen.output.contains("UNTRUSTED"), "{}", seen.output);

            let moved: Vec<&str> = MAJORS
                .into_iter()
                .zip(answers)
                .filter(|(_, answer)| *answer == Moved)
                .map(|(major, _)| major)
                .collect();
            assert_eq!(seen.warned.len(), moved.len(), "{answers:?}");
            for (major, warning) in moved.iter().zip(&seen.warned) {
                assert!(warning.starts_with("::warning file="), "{warning}");
                for part in [*major, &Self::reviewed(major), NEWER] {
                    assert!(warning.contains(part), "{warning}");
                }
            }
            assert_eq!(seen.rows.len(), MAJORS.len(), "{:?}", seen.rows);
            for ((major, answer), row) in MAJORS.into_iter().zip(answers).zip(&seen.rows) {
                assert!(row.starts_with(&format!("| {major} |")), "{row}");
                assert_eq!(row.contains("moved"), answer == Moved, "{row}");
                assert_eq!(row.contains("the same"), answer == Same, "{row}");
            }
        }
    }

    fn make_executable(path: &Path) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("executable");
    }

    /// One test, because a program cannot start while another thread writes it.
    #[test]
    fn a_bad_answer_is_red_and_a_newer_image_is_a_warning_in_every_mixture() {
        assert!(repository("docker/postgres-image.sh").is_file());
        let registry = Registry::new();
        registry.check([Same; 5]);
        registry.check([Moved; 5]);
        registry.check([Moved, Same, Moved, Same, Moved]);
        for fault in FAULTS {
            // First and last, so that no later good answer hides it, and among moves.
            registry.check([fault, Same, Same, Same, Same]);
            registry.check([Same, Same, Same, Same, fault]);
            registry.check([Moved, fault, Moved, Same, Moved]);
        }
        registry.check([Moved, Refused, Says(""), Same, Says("sha256:abab")]);

        // Without a readable map no image was compared, so nothing may be green.
        let map = registry.folder.path().join("docker/postgres-images.env");
        std::fs::write(map, "").expect("an empty map");
        let seen = registry.compare([Same; 5]);
        assert!(!seen.green, "{}", seen.output);
        assert_eq!(seen.rows.len(), MAJORS.len(), "{:?}", seen.rows);
    }

    /// The weekly run is what looks. Nothing may excuse its failure either.
    #[test]
    fn the_weekly_run_compares_the_images_and_its_failure_counts() {
        let workflows = workflows();
        let ci = &workflows["ci.yml"];
        assert!(super::triggers(ci).contains_key("schedule"));
        let jobs = jobs(ci);
        let job = &jobs["postgres-fixture-drift"];
        let when = super::of_job(job, "if").expect("a condition");
        assert!(
            when.starts_with("github.event_name == 'schedule' || "),
            "{when}"
        );
        assert!(!job.iter().any(|line| line.contains("continue-on-error")));
        // The job has one condition, so no step of it can be left out.
        let conditions = job
            .iter()
            .filter(|line| line.trim().trim_start_matches("- ").starts_with("if: "));
        assert_eq!(conditions.count(), 1);
    }
}
