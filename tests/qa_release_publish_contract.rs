//! QA contract: what may become a public release, and what stops it first.
//!
//! The scripts of `release-publish.yml` run here as the runner would run them, with
//! stand-ins for `gh` and `cosign`. A tag cannot be corrected, so what the tagged
//! source must hold is checked as well.

use std::collections::BTreeSet;
use std::path::Path;

#[cfg(target_os = "linux")]
#[path = "support/own_repository.rs"]
mod own_repository;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TARGETS: [(&str, &str); 3] = [
    ("aarch64-apple-darwin", "tar.gz"),
    ("x86_64-pc-windows-msvc", "zip"),
    ("x86_64-unknown-linux-gnu", "tar.gz"),
];

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .replace("\r\n", "\n")
}

fn archive(version: &str, (target, format): (&str, &str)) -> String {
    format!("ignatius-{version}-{target}.{format}")
}

/// The text of one job, up to the next one.
fn job(workflow: &str, name: &str) -> String {
    let (_, rest) = workflow
        .split_once(&format!("\n  {name}:\n"))
        .unwrap_or_else(|| panic!("no job {name}"));
    let mut text = String::new();
    for line in rest.lines() {
        if line.starts_with("  ") && !line.starts_with("   ") && !line.starts_with("  #") {
            break;
        }
        text.push_str(line);
        text.push('\n');
    }
    text
}

/// The token that can write must not meet anything that could be told what to do:
/// no checkout, no cache, no action but the download, no shell but the reviewed one.
#[test]
fn the_job_that_can_write_runs_nothing_from_the_repository() {
    let workflow = read(".github/workflows/release-publish.yml");
    let publish = job(&workflow, "publish");
    let uses: Vec<&str> = publish
        .lines()
        .filter_map(|line| {
            line.trim_start_matches([' ', '-'])
                .strip_prefix("uses: ")?
                .split('@')
                .next()
        })
        .collect();
    assert_eq!(uses, ["actions/download-artifact"]);
    assert_eq!(publish.matches("run: |").count(), 1);
    for forbidden in ["cargo", "checkout", "python", "bash -c", "eval", "source "] {
        assert!(!publish.contains(forbidden), "{forbidden}");
    }
    assert!(publish.contains("    needs: check\n    if: ${{ inputs.publish }}\n"));
    let release_writes = ["gh release", "--method", "-X "];
    for write in release_writes {
        assert!(!job(&workflow, "check").contains(write), "{write}");
    }
    // It starts by hand only, and a second run waits for the first.
    let triggers = workflow
        .split_once("\non:\n")
        .and_then(|(_, rest)| rest.split_once("\npermissions:\n"))
        .expect("triggers")
        .0;
    let events: Vec<&str> = triggers
        .lines()
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .collect();
    assert_eq!(events, ["  workflow_dispatch:"]);
    assert!(workflow.contains("  cancel-in-progress: false\n"));
}

/// The three workflows meet only through artifacts. A name or a path that one side
/// spells differently shows on release day, after the tag.
#[test]
fn publishing_reads_only_what_the_tagged_runs_retain() {
    let publish = read(".github/workflows/release-publish.yml");
    let release = read(".github/workflows/release.yml");
    let sign = read(".github/workflows/release-sign.yml");
    let aggregate = job(&release, "aggregate");

    let after = |text: &str, prefix: &str| -> BTreeSet<String> {
        text.split(prefix)
            .skip(1)
            .map(|rest| {
                rest.split(['"', ' ', '\n'])
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    };
    // `"$candidate"/evidence/*` and `"$candidate/evidence/*"` are the same place.
    let normal = publish
        .replace("$candidate\"/", "$candidate/")
        .replace("$trust\"/", "$trust/")
        .replace("${target}", "$target");
    let read_paths = after(&normal, "$candidate/");
    let expected = [
        "artefacts",
        "artefacts/${name}",
        "artefacts/*",
        "evidence",
        "evidence/$target.cdx.json",
        "evidence/*",
        "evidence/SHA256SUMS",
        "evidence/release-manifest.json",
        "record/release-record.json",
        "runtime/$target.json",
    ];
    assert_eq!(read_paths.iter().collect::<Vec<_>>(), expected);
    for file in [
        "artefacts/$archive_name",
        "record/release-record.json",
        "evidence/release-manifest.json",
        "evidence/SHA256SUMS",
        "evidence/$target.cdx.json",
        "runtime/$target.json",
    ] {
        assert!(aggregate.contains(&format!("\"$upload/{file}\"")), "{file}");
    }
    let trust_paths = after(&normal, "$trust/");
    let expected = [
        "${name}.intoto.jsonl",
        "${name}.sigstore.json",
        "*.intoto.jsonl",
        "*.sigstore.json",
        "trust-verification-summary.json",
    ];
    assert_eq!(trust_paths.iter().collect::<Vec<_>>(), expected);
    for file in [
        "$bundle_dir/${name}.sigstore.json",
        "$bundle_dir/${ARCHIVE_LINUX}.intoto.jsonl",
        "$bundle_dir/trust-verification-summary.json",
    ] {
        assert!(sign.contains(file), "{file}");
    }

    let run = "${{ env.CANDIDATE_RUN }}-${{ env.CANDIDATE_ATTEMPT }}";
    let aggregate_name = "name: release-candidate-aggregate-";
    let candidate = "${{ needs.source.outputs.candidate }}";
    assert!(aggregate.contains(&format!("{aggregate_name}{candidate}\n")));
    assert!(publish.contains(&format!("{aggregate_name}{run}\n")));
    // Stored by the job that signs, and read again by the one after it.
    assert_eq!(
        sign.matches(&format!("name: release-trust-bundle-{run}\n"))
            .count(),
        2
    );
    assert!(publish.contains(&format!("name: release-trust-bundle-{run}\n")));
    // Each from its own run, and never a damaged download.
    assert!(publish.contains("run-id: ${{ env.CANDIDATE_RUN }}\n"));
    assert!(publish.contains("run-id: ${{ env.SIGNING_RUN }}\n"));
    assert_eq!(publish.matches("digest-mismatch: error").count(), 3);
    for (target, _) in TARGETS {
        assert_eq!(publish.matches(target).count(), 2, "{target}");
    }
}

/// The anchor that GitHub gives a heading.
fn heading_anchor(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// These files are read from the tagged source, so a fault in them costs the version.
#[test]
fn the_tagged_source_can_be_released_under_its_version() {
    let heading = format!("## [{VERSION}]");
    let changelog = read("CHANGELOG.md");
    assert_eq!(changelog.lines().filter(|line| *line == heading).count(), 1);

    let notes = read(&format!("release-notes/{VERSION}.md"));
    assert_eq!(
        notes.lines().next(),
        Some(format!("# Ignatius {VERSION}").as_str())
    );
    for target in TARGETS {
        let name = archive(VERSION, target);
        assert!(notes.contains(&name), "the notes do not offer {name}");
    }
    // Every archive, tag and link of the notes is this version's, and leads somewhere.
    for word in notes.split(|c: char| c.is_whitespace() || "`'\"()".contains(c)) {
        if let Some(rest) = word.strip_prefix("ignatius-") {
            let known = TARGETS
                .iter()
                .any(|target| archive(VERSION, *target) == word);
            assert!(known, "ignatius-{rest} is no archive of {VERSION}");
        }
        let blob = "https://github.com/tkomane/ignatius/blob/";
        if let Some(rest) = word.strip_prefix(blob) {
            let path = rest
                .strip_prefix(&format!("v{VERSION}/"))
                .unwrap_or_else(|| panic!("{word} is not of v{VERSION}"));
            let (path, anchor) = path.split_once('#').unwrap_or((path, ""));
            let exists = Path::new(env!("CARGO_MANIFEST_DIR")).join(path).is_file();
            assert!(exists, "{word}");
            let leads = anchor.is_empty()
                || read(path)
                    .lines()
                    .filter_map(|line| line.strip_prefix("## "))
                    .any(|title| heading_anchor(title) == anchor);
            assert!(leads, "no heading for {word}");
        }
    }
    // A merge can put the same lines in twice.
    let mut told = std::collections::HashSet::new();
    let entries = changelog
        .split("\n## ")
        .find(|section| section.starts_with(&format!("[{VERSION}]")))
        .expect("the section of this version");
    for entry in entries.lines().filter(|line| line.starts_with("- ")) {
        assert!(told.insert(entry), "told twice: {entry}");
    }
    assert!(notes.contains(&format!("--source-ref refs/tags/v{VERSION}\n")));
    assert!(notes.contains(".github/workflows/release-sign.yml"));
    // zsh, the shell of macOS, takes a pasted `#` for a command, not for a comment.
    let mut in_block = false;
    for line in notes.lines() {
        if line.starts_with("```") {
            in_block = !in_block;
        }
        assert!(!in_block || !line.contains(" #"), "{line}");
    }
}

/// Everything between one heading of the changelog or a decision and the next.
fn sections(text: &str) -> Vec<(&str, &str)> {
    text.split("\n## ")
        .skip(1)
        .map(|section| section.split_once('\n').unwrap_or((section, "")))
        .collect()
}

/// Whether the entry of a version says that this version itself was given up. The entry of
/// the version after it may say so too, but of another one: "which was never published".
fn gave_up(entry: &str) -> bool {
    let words = entry.split("\n- ").next().unwrap_or_default();
    words.contains("Tagged and built, but never published")
}

/// The version that this one replaces, which is the newest published one, and the versions
/// between the two. Those were tagged and given up, and the changelog has to say so.
fn replaced(changelog: &str) -> (String, Vec<String>) {
    let catalogue: serde_json::Value =
        serde_json::from_str(&read("release-notes/catalog.json")).expect("the catalogue");
    let records = catalogue["records"].as_array().expect("records");
    let published = |version: &str| {
        records.iter().any(|record| {
            record["product_version"] == version
                && (record["status"] == "published" || record["status"] == "withdrawn")
        })
    };
    let mut skipped = Vec::new();
    for (title, entry) in sections(changelog).into_iter().skip(2) {
        let version = title.trim_matches(['[', ']']).to_owned();
        if published(&version) {
            return (version, skipped);
        }
        assert!(
            gave_up(entry),
            "{version} is not in the catalogue, and its entry does not say why"
        );
        skipped.push(version);
    }
    panic!("no published version before {VERSION}");
}

/// The workflows look for the heading only. A new version could take over the heading
/// of an old one, as `[0.1.0]` is of the first candidates, or have a second one with a
/// date, which `validate.sh` sees only after the version has been published.
#[test]
fn the_newest_entry_of_the_changelog_is_the_one_of_this_version() {
    let changelog = read("CHANGELOG.md");
    let sections = sections(&changelog);
    let titles: Vec<&str> = sections.iter().map(|(title, _)| *title).collect();
    let own = format!("[{VERSION}]");
    assert_eq!(titles.first(), Some(&"Unreleased"));
    assert_eq!(titles.get(1), Some(&own.as_str()), "{titles:?}");
    let naming = titles.iter().filter(|title| title.contains(&own)).count();
    assert_eq!(naming, 1, "{titles:?}");

    let (_, entry) = sections[1];
    assert!(entry.contains("\n- "), "no change is listed: {entry}");
    let link = format!("](release-notes/{VERSION}.md)");
    assert!(entry.contains(&link), "it does not lead to its notes");

    // Notes made from those of the last version keep saying what was fixed before it.
    let notes = read(&format!("release-notes/{VERSION}.md"));
    if let Some((_, rest)) = notes.split_once("\n## Fixed since ") {
        let (since, text) = rest.split_once('\n').expect("a text");
        assert_eq!(since, replaced(&changelog).0);
        let advice = text.trim_start().split("\n\n").next().unwrap_or_default();
        assert!(advice.contains(since), "who should replace what? {advice}");
    }
}

/// The versions with a hyphen that a text names, such as `0.1.0-rc.2` in an archive name.
fn test_versions(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || ".-".contains(c)))
        .flat_map(|word| {
            word.match_indices("-rc.").filter_map(move |(at, _)| {
                let core = word[..at].rsplit(['-', 'v']).next()?;
                let digits = word[at + 4..]
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(word.len() - at - 4);
                Some(&word[at - core.len()..at + 4 + digits])
            })
        })
        .collect()
}

/// The notes are made from those of the version before. An older name that stays in them
/// sends people to the wrong version, and compares with one that they do not have.
#[test]
fn the_notes_name_only_this_version_and_the_one_that_it_replaces() {
    let sample = "`ignatius-0.1.0-rc.12-x86_64.zip`, v0.1.0-rc.3/a and 0.1.0-rc.2. Not 0.2.0";
    let found: Vec<&str> = test_versions(sample).into_iter().collect();
    assert_eq!(found, ["0.1.0-rc.12", "0.1.0-rc.2", "0.1.0-rc.3"]);

    let (before, skipped) = replaced(&read("CHANGELOG.md"));
    let notes = read(&format!("release-notes/{VERSION}.md"));
    for version in test_versions(&notes) {
        // One sentence may say what became of a version that was given up.
        let explained = skipped.iter().any(|skipped| skipped == version)
            && notes.matches(version).count() == 1
            && notes.contains(&format!("\n{version} was never published, "));
        assert!(
            version == VERSION || version == before || explained,
            "the notes of {VERSION} name {version}, and {before} came before it"
        );
    }
    assert!(!notes.contains(['\u{2013}', '\u{2014}']), "a long dash");
}

/// Someone who finds the tag of a version that was given up looks for its files. Each page
/// about it has to say that there are none, and where to go instead.
#[test]
fn a_version_that_was_given_up_says_so_wherever_it_is_named() {
    let changelog = read("CHANGELOG.md");
    let (_, own) = sections(&changelog)[1];
    assert!(!gave_up(own), "{VERSION} is the one to use: {own}");

    let decision = read("docs/architecture/decisions/0008-packaging-and-release.md");
    let (_, skipped) = replaced(&changelog);
    for version in skipped {
        let notes = read(&format!("release-notes/{version}.md"));
        let first = notes.split("\n\n").nth(1).unwrap_or_default();
        assert!(
            first.starts_with("**This version was never published.**")
                && first.contains(&format!("]({VERSION}.md)")),
            "the notes of {version} begin with: {first}"
        );
        let title = format!("{version} is skipped - ");
        let decisions = sections(&decision)
            .into_iter()
            .filter(|(heading, _)| heading.starts_with(&title))
            .count();
        assert_eq!(decisions, 1, "ADR-0008 and {version}");
        for page in ["README.md", "docs/status.md", "docs/operations/release.md"] {
            let text = read(page);
            assert!(
                !text.contains(&format!("releases/tag/v{version}")),
                "{page} leads to a release of {version}, which there is not"
            );
        }
    }
}

/// `release-publish.yml` refuses a version without this, but only when the tag exists
/// and is signed. The approval belongs into the change that prepares the version.
#[test]
fn the_owner_approved_exactly_this_version() {
    let decision = read("docs/architecture/decisions/0008-packaging-and-release.md");
    let title = format!("Owner approval of {VERSION} - ");
    let approvals: Vec<_> = sections(&decision)
        .into_iter()
        .filter_map(|(heading, text)| Some((heading.strip_prefix(&title)?, text)))
        .collect();
    let [(date, text)] = approvals[..] else {
        panic!("ADR-0008 has {} sections '{title}DATE'", approvals.len());
    };
    let digits: Vec<usize> = date
        .split('-')
        .filter(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
        .map(str::len)
        .collect();
    assert_eq!(digits, [4, 2, 2], "{date}");
    // One reference, so that nobody has to choose, and it holds the day of the approval.
    let references: Vec<&str> = text
        .split('`')
        .filter(|word| word.starts_with("approval:"))
        .collect();
    assert_eq!(references, [format!("approval:owner-{date}-v{VERSION}")]);
    let version = format!("`{VERSION}`");
    assert!(text.contains(&version), "it does not name {version}");
}

/// PowerShell refuses to extract over the files of an older version without `-Force`.
#[test]
fn the_windows_commands_replace_an_older_version() {
    let notes = read(&format!("release-notes/{VERSION}.md"));
    let lines: Vec<&str> = notes
        .lines()
        .filter(|line| line.starts_with("Expand-Archive "))
        .collect();
    assert!(!lines.is_empty(), "the notes extract nothing");
    for line in lines {
        assert!(line.split(' ').any(|word| word == "-Force"), "{line}");
    }
}

// Linux only, like the jobs. A Mac has another Bash and other tools.
#[cfg(target_os = "linux")]
mod steps {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};

    use super::own_repository::command;

    /// The body of one step's `run:` block.
    fn script(step: &str) -> String {
        let workflow = super::read(".github/workflows/release-publish.yml");
        let (_, rest) = workflow
            .split_once(&format!("- name: {step}\n"))
            .unwrap_or_else(|| panic!("no step {step}"));
        let (_, body) = rest.split_once("        run: |\n").expect("a script");
        body.lines()
            .take_while(|line| line.is_empty() || line.starts_with("          "))
            .map(|line| line.get(10..).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
    }

    struct Bench {
        dir: tempfile::TempDir,
        env: Vec<(String, String)>,
    }

    impl Bench {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("a bench");
            fs::create_dir(dir.path().join("bin")).expect("bin");
            Self {
                dir,
                env: Vec::new(),
            }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.path(name);
            fs::create_dir_all(path.parent().expect("a parent")).expect("directory");
            fs::write(path, text).expect("write");
        }

        fn command(&self, name: &str, text: &str) {
            self.write(&format!("bin/{name}"), text);
            let mode = fs::Permissions::from_mode(0o755);
            fs::set_permissions(self.path(&format!("bin/{name}")), mode).expect("executable");
        }

        fn set(&mut self, key: &str, value: impl Into<String>) {
            self.env.retain(|(name, _)| name != key);
            self.env.push((key.to_owned(), value.into()));
        }

        /// Runs a script as the runner does, and gives its success and its words.
        fn run(&self, script: &str, directory: &Path) -> (bool, String) {
            let path = std::env::var("PATH").expect("PATH");
            let output = command("bash")
                .args([
                    "--noprofile",
                    "--norc",
                    "-e",
                    "-o",
                    "pipefail",
                    "-c",
                    script,
                ])
                .current_dir(directory)
                .env("PATH", format!("{}:{path}", self.path("bin").display()))
                .envs(self.env.iter().map(|(key, value)| (key, value)))
                .output()
                .expect("run bash");
            let text = [output.stdout, output.stderr].concat();
            (
                output.status.success(),
                String::from_utf8_lossy(&text).into_owned(),
            )
        }
    }

    const REVISION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const TAG: &str = "v0.1.0-rc.1";
    const APPROVAL: &str = "approval:owner-2026-12-25-v0.1.0-rc.1";

    fn run_json(id: &str, change: (&str, &str)) -> String {
        let (path, event) = if id == "7" {
            ("release.yml", "push")
        } else {
            ("release-sign.yml", "workflow_dispatch")
        };
        let mut run = serde_json::json!({
            "id": id.parse::<u64>().expect("an ID"),
            "repository": {"full_name": "owner/product"},
            "path": format!(".github/workflows/{path}"),
            "head_branch": TAG,
            "head_sha": REVISION,
            "event": event,
            "status": "completed",
            "conclusion": "success",
            "run_attempt": 3,
        });
        let (key, value) = change;
        if key == "repository" {
            run[key]["full_name"] = value.into();
        } else if key == "run_attempt" {
            run[key] = value.parse::<u64>().expect("an attempt").into();
        } else if !key.is_empty() {
            run[key] = value.into();
        }
        run.to_string()
    }

    fn request() -> Bench {
        let mut bench = Bench::new();
        bench.command(
            "gh",
            "#!/bin/sh\n[ \"$1\" = api ] || exit 9\ncat \"$RUNS/${2##*/}\"\n",
        );
        bench.write("runs/7", &run_json("7", ("", "")));
        bench.write("runs/8", &run_json("8", ("", "")));
        let runs = bench.path("runs").display().to_string();
        for (key, value) in [
            ("RUNS", runs.as_str()),
            ("GITHUB_REF", "refs/heads/main"),
            ("GITHUB_ACTOR", "owner"),
            ("TRIGGERING_ACTOR", "owner"),
            ("GITHUB_REPOSITORY_OWNER", "owner"),
            ("GITHUB_REPOSITORY", "owner/product"),
            ("TAG", TAG),
            ("SOURCE_REVISION", REVISION),
            ("CANDIDATE_RUN", "7"),
            ("CANDIDATE_ATTEMPT", "2"),
            ("SIGNING_RUN", "8"),
            ("APPROVAL", APPROVAL),
        ] {
            bench.set(key, value);
        }
        bench
    }

    #[test]
    fn a_request_must_be_the_owners_for_one_tag_and_its_two_finished_runs() {
        let script = script("Validate the request and both runs");
        let mut bench = request();
        let directory = bench.dir.path().to_owned();
        assert_eq!(bench.run(&script, &directory), (true, String::new()));

        for (key, value, expected) in [
            ("GITHUB_REF", "refs/heads/topic", "on main"),
            ("GITHUB_REF", "refs/tags/v0.1.0-rc.1", "on main"),
            ("GITHUB_REF", "refs/tags/refs/heads/main", "on main"),
            ("GITHUB_ACTOR", "someone", "only the owner's account"),
            // Someone else pressed "Re-run" on the owner's own run.
            ("TRIGGERING_ACTOR", "someone", "only the owner's account"),
            ("TAG", "0.1.0-rc.1", "one product version"),
            ("TAG", "v0.1.0-rc.1\nv0.1.0", "one product version"),
            ("TAG", "v0.1.0-rc.1;id", "one product version"),
            ("TAG", "v0.1", "one product version"),
            ("SOURCE_REVISION", "aaaaaaa", "40-character"),
            ("SOURCE_REVISION", "main", "40-character"),
            ("CANDIDATE_RUN", "../7", "positive integer"),
            ("SIGNING_RUN", "", "positive integer"),
            ("CANDIDATE_ATTEMPT", "0", "positive integer"),
            ("CANDIDATE_ATTEMPT", "4", "no attempt 4"),
            (
                "APPROVAL",
                "approval:owner-2026-12-25-v0.1.0",
                "approval must be",
            ),
            (
                "APPROVAL",
                "approval:owner-2026-12-25-v0.1.0-rc.10",
                "approval must be",
            ),
            (
                "APPROVAL",
                "approval:owner-2026-12-25-v0.1.0-rcx1",
                "approval must be",
            ),
            ("APPROVAL", "approval:owner-v0.1.0-rc.1", "approval must be"),
            // The two runs exchanged, or one of them given twice.
            ("CANDIDATE_RUN", "8", "candidate run path"),
            ("SIGNING_RUN", "7", "signing run path"),
            // GitHub has no such run, so `gh` fails.
            ("SIGNING_RUN", "9", "No such file"),
        ] {
            let before = bench.env.clone();
            bench.set(key, value);
            let (passed, text) = bench.run(&script, &directory);
            assert!(!passed && text.contains(expected), "{key}={value}: {text}");
            bench.env = before;
        }

        for id in ["7", "8"] {
            let label = if id == "7" { "candidate" } else { "signing" };
            for (key, value) in [
                ("repository", "fork/product"),
                ("path", ".github/workflows/ci.yml"),
                ("head_branch", "main"),
                ("head_branch", "v0.1.0"),
                ("head_sha", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
                ("status", "in_progress"),
                ("conclusion", "failure"),
                ("conclusion", "cancelled"),
                ("event", "pull_request"),
            ] {
                bench.write(&format!("runs/{id}"), &run_json(id, (key, value)));
                let (passed, text) = bench.run(&script, &directory);
                let named = text.contains(label) && text.contains(key);
                assert!(!passed && named, "{label} {key}={value}: {text}");
            }
            bench.write(&format!("runs/{id}"), &run_json(id, ("", "")));
        }
        bench.write("runs/7", &run_json("7", ("run_attempt", "1")));
        assert!(!bench.run(&script, &directory).0);
        // Only a run that a person started may sign, but a tag's build may be either.
        bench.write("runs/7", &run_json("7", ("event", "workflow_dispatch")));
        assert!(bench.run(&script, &directory).0);
        bench.write("runs/8", &run_json("8", ("event", "push")));
        assert!(!bench.run(&script, &directory).0);
    }

    struct Source {
        bench: Bench,
        script: String,
    }

    impl Source {
        const ADR: &'static str = "docs/architecture/decisions/0008-packaging-and-release.md";

        fn new() -> Self {
            let bench = Bench::new();
            let script =
                script("Require the tag, the version, the notes and the approval to agree");
            let source = Self { bench, script };
            fs::create_dir(source.bench.path("source")).expect("source");
            source.git(&["init", "--quiet", "--initial-branch=main"]);
            source.file("Cargo.toml", "[package]\nversion = \"0.1.0-rc.1\"\n");
            source.file(
                "release-notes/0.1.0-rc.1.md",
                "# Ignatius 0.1.0-rc.1\n\nText\n",
            );
            source.file(Self::ADR, &format!("The reference is `{APPROVAL}`.\n"));
            source.commit();
            source
        }

        fn git(&self, args: &[&str]) -> String {
            let output = command("git")
                .args(["-c", "user.name=fixture", "-c", "commit.gpgsign=false"])
                .args(["-c", "user.email=fixture@example.invalid"])
                .args(["-c", "tag.gpgsign=false"])
                .args(args)
                .current_dir(self.bench.path("source"))
                .output()
                .expect("run git");
            assert!(output.status.success(), "git {args:?}: {output:?}");
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }

        fn file(&self, name: &str, text: &str) {
            self.bench.write(&format!("source/{name}"), text);
        }

        fn commit(&self) {
            self.git(&["add", "--all"]);
            self.git(&["commit", "--quiet", "--allow-empty", "--message=fixture"]);
        }

        /// Tags HEAD, puts main on it too, and runs the step for it.
        fn check(&mut self) -> (bool, String) {
            self.git(&["tag", "--force", TAG]);
            self.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
            let main = self.git(&["rev-parse", "HEAD"]);
            self.check_with(&main)
        }

        fn check_with(&mut self, main: &str) -> (bool, String) {
            let head = self.git(&["rev-parse", "HEAD"]);
            for (key, value) in [
                ("SOURCE_REVISION", head.as_str()),
                ("GITHUB_SHA", main),
                ("TAG", TAG),
                ("APPROVAL", APPROVAL),
            ] {
                self.bench.set(key, value);
            }
            self.bench.run(&self.script, &self.bench.path("source"))
        }
    }

    #[test]
    fn the_tag_the_version_the_notes_and_the_approval_on_main_must_agree() {
        let mut source = Source::new();
        assert_eq!(source.check(), (true, String::new()));
        let tagged = source.git(&["rev-parse", "HEAD"]);
        let refuse = |source: &mut Source, expected: &str| {
            let (passed, text) = source.check();
            assert!(!passed && text.contains(expected), "{expected}: {text}");
        };

        // Main moves on after the tag, and the approval is read from there.
        source.file("later", "");
        source.commit();
        let main = source.git(&["rev-parse", "HEAD"]);
        source.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        source.git(&["checkout", "--quiet", "--detach", &tagged]);
        assert_eq!(source.check_with(&main), (true, String::new()));
        source.git(&["checkout", "--quiet", "main"]);
        source.file(Source::ADR, "`approval:owner-2026-12-25-v0.1.0-rc.10`\n");
        source.commit();
        let withdrawn = source.git(&["rev-parse", "HEAD"]);
        source.git(&["checkout", "--quiet", "--detach", &tagged]);
        let (passed, text) = source.check_with(&withdrawn);
        assert!(!passed && text.contains("does not record"), "{text}");

        // An annotated tag is an object of its own. No tag, or one elsewhere.
        source.git(&["tag", "--force", "--annotate", "--message=x", TAG]);
        let (passed, text) = source.check_with(&main);
        assert!(!passed && text.contains("not a plain tag"), "{text}");
        source.git(&["tag", "--force", TAG, &main]);
        let (passed, text) = source.check_with(&main);
        assert!(!passed && text.contains("not a plain tag"), "{text}");
        source.git(&["tag", "--delete", TAG]);
        let (passed, text) = source.check_with(&main);
        assert!(!passed && text.contains("not a plain tag"), "{text}");

        // A commit that main does not hold.
        source.git(&["checkout", "--quiet", "--orphan", "aside"]);
        source.file("aside", "");
        source.commit();
        source.git(&["tag", TAG]);
        let (passed, text) = source.check_with(&main);
        assert!(!passed && text.contains("not on main"), "{text}");
        source.git(&["checkout", "--quiet", "--detach", &tagged]);

        let notes = "release-notes/0.1.0-rc.1.md";
        for text in ["", "# Ignatius 0.1.0\n", "Ignatius 0.1.0-rc.1\n"] {
            source.file(notes, text);
            source.commit();
            refuse(&mut source, notes);
        }
        fs::remove_file(source.bench.path(&format!("source/{notes}"))).expect("remove");
        source.commit();
        refuse(&mut source, "is missing");
        let link = source.bench.path(&format!("source/{notes}"));
        std::os::unix::fs::symlink("../Cargo.toml", link).expect("link");
        source.commit();
        refuse(&mut source, "is missing");
        source.file("Cargo.toml", "[package]\nversion = \"0.1.0\"\n");
        source.commit();
        refuse(&mut source, "does not name the Cargo.toml version 0.1.0");
    }

    mod on_the_runner {
        use super::super::{TARGETS, VERSION, archive, read};
        use super::*;
        use serde_json::{Value, json};
        use std::collections::BTreeSet;

        /// `cosign`, `gh attestation` and `cargo xtask`. The first two compare what the
        /// step demands with what the fixture says it was signed as. Everything of
        /// `xtask` is the real one but the inventory check, which needs a real build.
        const TOOLS: &str = r##"#!/usr/bin/env python3
import base64, hashlib, json, os, shutil, subprocess, sys
name, args = os.path.basename(sys.argv[0]), sys.argv[1:]
def option(key):
    return args[args.index(key) + 1]
def digest(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()
def refuse(text):
    sys.exit(f"{name}: {text}")
if name == "cosign":
    assert args[0] == "verify-blob"
    signed = json.load(open(option("--bundle")))
    if base64.b64decode(signed["messageSignature"]["messageDigest"]["digest"]).hex() != digest(args[-1]):
        refuse("signature is for other bytes")
    if signed["identity"] != option("--certificate-identity"):
        refuse("signed by another identity")
    assert option("--certificate-oidc-issuer") == "https://token.actions.githubusercontent.com"
elif name == "gh":
    assert args[:2] == ["attestation", "verify"]
    source = json.load(open(option("--bundle")))["source"]
    asked = {key: option("--" + key) for key in source}
    if source != asked:
        refuse(f"attested for {source}, not {asked}")
    assert option("--predicate-type") == "https://slsa.dev/provenance/v1"
else:
    assert args[:2] == ["--locked", "xtask"], args
    task = args[2:]
    if task[:4] == ["release", "sbom", "candidate", "bind"]:
        given = dict(item[2:].split("=", 1) for item in task[4:])
        manifest = json.load(open(given["manifest"]))
        sums = [item["checksum"] for item in manifest["artefacts"] if item["target"] == given["target"]]
        if json.load(open(given["sbom"])) != {"target": given["target"], "checksum": sums[0]}:
            refuse("the inventory is of another archive")
        sys.exit(0)
    if task[:2] == ["release", "check"]:
        # The path is relative to the checkout, which is not this fixture.
        shutil.copy(task[2], "checked-record.json")
        task[2] = os.path.abspath("checked-record.json")
    xtask = os.environ.get("IGNATIUS_XTASK_BIN")
    command = [xtask] if xtask else [os.environ["REAL_CARGO"], "--locked", "xtask"]
    path = os.environ["PATH"].split(":", 1)[1]
    sys.exit(subprocess.call(command + task, cwd=os.environ["REPOSITORY"], env={**os.environ, "PATH": path}))
"##;

        const TAG: &str = concat!("v", env!("CARGO_PKG_VERSION"));

        fn tools(bench: &mut Bench) {
            for name in ["cosign", "gh", "cargo"] {
                bench.command(name, TOOLS);
            }
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
            bench.set("REAL_CARGO", cargo);
            bench.set("REPOSITORY", env!("CARGO_MANIFEST_DIR"));
        }

        fn edit(path: &Path, change: impl FnOnce(&mut Value)) {
            let mut value = serde_json::from_str(&fs::read_to_string(path).expect("read"))
                .expect("a JSON fixture");
            change(&mut value);
            fs::write(path, value.to_string()).expect("write");
        }

        /// What a tag's two runs retain, and a checkout of the tag.
        struct Candidate {
            bench: Bench,
            candidate: PathBuf,
            trust: PathBuf,
            checkout: PathBuf,
        }

        impl Candidate {
            fn new() -> Self {
                let mut bench = Bench::new();
                tools(&mut bench);
                let candidate = bench.path("temp/ignatius-candidate");
                let trust = bench.path("temp/ignatius-trust-bundle");
                let checkout = bench.path("checkout");
                for directory in ["artefacts", "record", "runtime"] {
                    fs::create_dir_all(candidate.join(directory)).expect("directory");
                }
                for directory in [&trust, &checkout] {
                    fs::create_dir_all(directory).expect("directory");
                }
                fs::create_dir(checkout.join("release-notes")).expect("directory");
                for file in [
                    "LICENSE",
                    "THIRD_PARTY_NOTICES.md",
                    "THIRD_PARTY_LICENSES.txt",
                    &format!("release-notes/{VERSION}.md"),
                ] {
                    fs::write(checkout.join(file), read(file)).expect("copy");
                }

                let xtask = |args: &[&str]| {
                    let args = args.iter().map(|arg| format!("'{arg}'"));
                    let args = args.collect::<Vec<_>>().join(" ");
                    let line = format!("cargo --locked xtask release {args}");
                    let (passed, text) = bench.run(&line, &checkout);
                    assert!(passed, "{line}: {text}");
                };
                let text = |path: PathBuf| path.display().to_string();
                let record = text(candidate.join("record/release-record.json"));
                let artefacts = text(candidate.join("artefacts"));
                let evidence = text(candidate.join("evidence"));
                let index = format!("release-evidence/runs/{VERSION}/7-2/index.json");
                let mut aggregate = vec!["aggregate", "--output", &record];
                aggregate.extend(["--evidence-path", &index]);
                let inputs = TARGETS.map(|(target, _)| text(bench.path(&format!("{target}.json"))));
                for (target, input) in TARGETS.iter().zip(&inputs) {
                    let name = archive(VERSION, *target);
                    let path = candidate.join("artefacts").join(&name);
                    fs::write(&path, format!("synthetic {name}")).expect("archive");
                    let size = fs::metadata(&path).expect("size").len().to_string();
                    let (target, format) = *target;
                    xtask(&[
                        "generate",
                        "--output",
                        input,
                        "--target",
                        target,
                        "--artefact-name",
                        &name,
                        "--artefact-format",
                        format,
                        "--artefact-size",
                        &size,
                        "--notes-entry",
                        &format!("[{VERSION}]"),
                        "--evidence-path",
                        &format!("release-evidence/runs/7-2/{target}/release-record.json"),
                        "--build-identity",
                        "ci/7-2",
                        "--artefact-path",
                        &text(path),
                    ]);
                    aggregate.extend(["--input", input]);
                }
                xtask(&aggregate);
                xtask(&[
                    "manifest",
                    "generate",
                    "--record",
                    &record,
                    "--artefact-dir",
                    &artefacts,
                    "--output-dir",
                    &evidence,
                ]);
                // Only a checkout of the version's tag gives a candidate, and this may
                // be any checkout.
                edit(Path::new(&record), |record| {
                    let record = &mut record["records"][0];
                    record["source_state"] = json!("clean");
                    record["status"] = json!("candidate");
                    record["blockers"] = json!([]);
                    record["state_history"] = json!([{"from": "draft", "to": "candidate"}]);
                });

                let manifest: Value = serde_json::from_str(
                    &fs::read_to_string(format!("{evidence}/release-manifest.json"))
                        .expect("manifest"),
                )
                .expect("a manifest");
                let revision = manifest["source_revision"].as_str().expect("a revision");
                let signer = "owner/product/.github/workflows/release-sign.yml";
                for artefact in manifest["artefacts"].as_array().expect("artefacts") {
                    let checksum = artefact["checksum"].as_str().expect("a checksum");
                    let name = artefact["name"].as_str().expect("a name");
                    let target = artefact["target"].as_str().expect("a target");
                    let put = |path: PathBuf, value: Value| {
                        fs::write(path, value.to_string()).expect("write");
                    };
                    put(
                        candidate.join(format!("evidence/{target}.cdx.json")),
                        json!({"target": target, "checksum": checksum}),
                    );
                    put(
                        candidate.join(format!("runtime/{target}.json")),
                        json!({"target": target, "status": "pass", "source_revision": revision}),
                    );
                    let bytes: Vec<u8> = (0..checksum.len())
                        .step_by(2)
                        .map(|at| u8::from_str_radix(&checksum[at..at + 2], 16).expect("hex"))
                        .collect();
                    put(
                        trust.join(format!("{name}.sigstore.json")),
                        json!({
                            "identity": format!("https://github.com/{signer}@refs/tags/{TAG}"),
                            "messageSignature": {
                                "messageDigest": {"algorithm": "SHA2_256", "digest": base64(&bytes)},
                                "signature": "c3ludGhldGlj",
                            },
                        }),
                    );
                    let statement = json!({
                        "_type": "https://in-toto.io/Statement/v1",
                        "subject": [{"name": name, "digest": {"sha256": checksum}}],
                        "predicateType": "https://slsa.dev/provenance/v1",
                        "predicate": {},
                    });
                    put(
                        trust.join(format!("{name}.intoto.jsonl")),
                        json!({
                            "source": {
                                "repo": "owner/product",
                                "signer-workflow": signer,
                                "source-ref": format!("refs/tags/{TAG}"),
                                "source-digest": revision,
                            },
                            "mediaType": "application/vnd.dev.sigstore.bundle.v0.3+json",
                            "dsseEnvelope": {
                                "payload": base64(statement.to_string().as_bytes()),
                                "payloadType": "application/vnd.in-toto+json",
                                "signatures": [{"sig": "c3ludGhldGlj"}],
                            },
                        }),
                    );
                }
                // The signing run also retains these copies. They are not published.
                for file in ["evidence/release-manifest.json", "evidence/SHA256SUMS"] {
                    let name = file.rsplit('/').next().expect("a name");
                    fs::copy(candidate.join(file), trust.join(name)).expect("copy");
                }
                fs::copy(&record, trust.join("release-record.json")).expect("copy");
                let summary = json!({
                    "signing_run_id": "8", "release_tag": TAG, "signing_sha": revision,
                });
                let path = trust.join("trust-verification-summary.json");
                fs::write(path, summary.to_string()).expect("summary");

                let temp = bench.path("temp").display().to_string();
                let output = bench.path("output").display().to_string();
                let page = bench.path("summary").display().to_string();
                for (key, value) in [
                    ("RUNNER_TEMP", temp.as_str()),
                    ("GITHUB_REPOSITORY", "owner/product"),
                    ("GITHUB_RUN_ID", "9"),
                    ("GITHUB_RUN_ATTEMPT", "1"),
                    ("GITHUB_OUTPUT", &output),
                    ("GITHUB_STEP_SUMMARY", &page),
                    ("TAG", TAG),
                    ("SOURCE_REVISION", revision),
                    ("CANDIDATE_RUN", "7"),
                    ("CANDIDATE_ATTEMPT", "2"),
                    ("SIGNING_RUN", "8"),
                    ("APPROVAL", &format!("approval:owner-2026-12-25-{TAG}")),
                ] {
                    bench.set(key, value);
                }
                Self {
                    bench,
                    candidate,
                    trust,
                    checkout,
                }
            }

            fn verify(&self) -> (bool, String) {
                let script = script("Verify checksums, inventories, signatures and provenance");
                self.bench.run(&script, &self.checkout)
            }

            fn stage(&self) -> (bool, String) {
                let staged = self.bench.path("temp/ignatius-publication");
                let _ = fs::remove_dir_all(staged);
                let _ = fs::remove_dir_all(self.checkout.join("release-evidence"));
                let _ = fs::remove_file(self.bench.path("output"));
                let script = script("Promote the record and stage the files");
                self.bench.run(&script, &self.checkout)
            }

            /// Changes one file, expects the step to refuse, and puts it back.
            fn refuses(
                &self,
                file: &Path,
                change: impl FnOnce(&Path),
                step: impl Fn(&Self) -> (bool, String),
                expected: &str,
            ) {
                let before = fs::read(file).ok();
                change(file);
                let (passed, text) = step(self);
                assert!(
                    !passed && text.contains(expected),
                    "{} for {expected:?}: {text}",
                    file.display()
                );
                match before {
                    Some(bytes) => fs::write(file, bytes).expect("restore"),
                    None => fs::remove_file(file).expect("restore"),
                }
            }
        }

        fn base64(bytes: &[u8]) -> String {
            const ALPHABET: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut text = String::new();
            for chunk in bytes.chunks(3) {
                let word = chunk
                    .iter()
                    .chain([0, 0].iter())
                    .take(3)
                    .fold(0_usize, |word, byte| word << 8 | usize::from(*byte));
                for at in 0..4 {
                    if at <= chunk.len() {
                        text.push(char::from(ALPHABET[word >> (18 - 6 * at) & 63]));
                    } else {
                        text.push('=');
                    }
                }
            }
            text
        }

        fn append(path: &Path) {
            let mut bytes = fs::read(path).expect("read");
            bytes.push(b'x');
            fs::write(path, bytes).expect("write");
        }

        fn remove(path: &Path) {
            fs::remove_file(path).expect("remove");
        }

        #[test]
        fn a_candidate_that_differs_anywhere_from_what_was_signed_is_refused() {
            let mut kept = Candidate::new();
            let (passed, text) = kept.verify();
            assert!(passed, "{text}");

            let linux = archive(VERSION, TARGETS[2]);
            let windows = archive(VERSION, TARGETS[1]);
            let candidate = |file: &str| kept.candidate.join(file);
            let trust = |name: &str, kind: &str| kept.trust.join(format!("{name}.{kind}"));
            let verify = Candidate::verify;

            for (target, _) in TARGETS {
                let runtime = candidate(&format!("runtime/{target}.json"));
                for (key, value) in [
                    ("status", "fail"),
                    ("source_revision", "b"),
                    ("target", "x"),
                ] {
                    let change = |path: &Path| edit(path, |value_| value_[key] = json!(value));
                    kept.refuses(&runtime, change, verify, "false");
                }
                kept.refuses(&runtime, remove, verify, target);
                let sbom = candidate(&format!("evidence/{target}.cdx.json"));
                kept.refuses(&sbom, remove, verify, "cdx.json");
                let change = |path: &Path| edit(path, |sbom| sbom["checksum"] = json!("0"));
                kept.refuses(&sbom, change, verify, "of another archive");
            }
            kept.refuses(
                &candidate(&format!("artefacts/{linux}")),
                append,
                verify,
                &linux,
            );
            kept.refuses(
                &candidate(&format!("artefacts/{windows}")),
                remove,
                verify,
                &windows,
            );
            kept.refuses(&candidate("evidence/SHA256SUMS"), append, verify, "");
            kept.refuses(
                &candidate("evidence/release-manifest.json"),
                append,
                verify,
                "",
            );
            for kind in ["sigstore.json", "intoto.jsonl"] {
                kept.refuses(&trust(&linux, kind), remove, verify, "sidecar");
                let other = trust(&windows, kind);
                let swap = |path: &Path| {
                    fs::copy(&other, path).expect("swap");
                };
                kept.refuses(&trust(&linux, kind), swap, verify, &linux);
            }
            // Signed by a rehearsal on main, by another workflow or for another commit.
            let main = "https://github.com/owner/product/.github/workflows/release-sign.yml@refs/heads/main";
            for name in [&linux, &windows] {
                kept.refuses(
                    &trust(name, "sigstore.json"),
                    |path| edit(path, |bundle| bundle["identity"] = json!(main)),
                    verify,
                    "another identity",
                );
                for (key, value) in [
                    ("source-ref", "refs/heads/main"),
                    ("source-digest", "b"),
                    ("signer-workflow", "owner/product/.github/workflows/ci.yml"),
                    ("repo", "fork/product"),
                ] {
                    kept.refuses(
                        &trust(name, "intoto.jsonl"),
                        |path| edit(path, |bundle| bundle["source"][key] = json!(value)),
                        verify,
                        "attested for",
                    );
                }
            }
            for (key, value) in [
                ("signing_run_id", json!("9")),
                ("release_tag", Value::Null),
                ("signing_sha", json!("b")),
            ] {
                kept.refuses(
                    &kept.trust.join("trust-verification-summary.json"),
                    |path| edit(path, |summary| summary[key] = value),
                    verify,
                    "false",
                );
            }

            // Files of this version and attempt, asked for as another.
            for (key, value) in [("TAG", "v9.9.9"), ("CANDIDATE_ATTEMPT", "3")] {
                let before = kept.bench.env.clone();
                kept.bench.set(key, value);
                let (passed, text) = kept.verify();
                assert!(!passed && text.contains("false"), "{key}: {text}");
                kept.bench.env = before;
            }
            assert!(kept.verify().0, "every change was put back");
        }

        fn staged_files() -> BTreeSet<String> {
            let mut names: BTreeSet<String> = [
                "LICENSE",
                "SHA256SUMS",
                "THIRD_PARTY_LICENSES.txt",
                "THIRD_PARTY_NOTICES.md",
                "release-evidence-index.json",
                "release-manifest.json",
                "release-record.json",
                "trust-verification-summary.json",
            ]
            .map(str::to_owned)
            .into();
            for target in TARGETS {
                let name = archive(VERSION, target);
                names.extend([
                    format!("{}.cdx.json", target.0),
                    format!("runtime-{}.json", target.0),
                    format!("{name}.sigstore.json"),
                    format!("{name}.intoto.jsonl"),
                    name,
                ]);
            }
            names
        }

        #[test]
        fn the_checked_files_are_staged_whole_and_the_record_passes_the_readiness_check() {
            let kept = Candidate::new();
            let (passed, text) = kept.stage();
            assert!(
                passed && text.contains("Release readiness: ready"),
                "{text}"
            );
            let staged = kept.bench.path("temp/ignatius-publication");
            let names: BTreeSet<String> = fs::read_dir(staged.join("assets"))
                .expect("assets")
                .map(|entry| entry.expect("entry").file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .collect();
            assert_eq!(names, staged_files());
            for target in TARGETS {
                let name = archive(VERSION, target);
                assert_eq!(
                    fs::read(staged.join("assets").join(&name)).expect("staged"),
                    fs::read(kept.candidate.join("artefacts").join(&name)).expect("signed")
                );
            }
            let notes = fs::read_to_string(staged.join("notes.md")).expect("notes");
            let whole = read(&format!("release-notes/{VERSION}.md"));
            assert_eq!(whole, format!("# Ignatius {VERSION}\n{notes}"));
            let record = fs::read_to_string(staged.join("assets/release-record.json"));
            let record: Value = serde_json::from_str(&record.expect("record")).expect("JSON");
            let reference = &record["records"][0]["authorization_reference"];
            assert_eq!(*reference, format!("approval:owner-2026-12-25-{TAG}"));

            let evidence = |file: &str| kept.candidate.join("evidence").join(file);
            let stage = Candidate::stage;
            // One file more than the release has, wherever it comes from.
            for extra in [
                evidence("notes.json"),
                kept.candidate.join("artefacts/extra.zip"),
                kept.trust.join("extra.sigstore.json"),
                kept.trust.join("extra.intoto.jsonl"),
            ] {
                let add = |path: &Path| fs::write(path, "{}").expect("add");
                kept.refuses(&extra, add, stage, "staged 24 files, expected 23");
                assert!(!kept.bench.path("output").exists());
            }
            for (file, change) in [
                ("runtime/x86_64-unknown-linux-gnu.json", remove as fn(&Path)),
                ("evidence/SHA256SUMS", remove),
                ("record/release-record.json", remove),
            ] {
                kept.refuses(&kept.candidate.join(file), change, stage, "No such file");
                assert!(!kept.bench.path("output").exists());
            }
            // The readiness check has the last word, not the words written before it.
            kept.refuses(
                &kept.candidate.join("record/release-record.json"),
                |path| {
                    edit(path, |record| {
                        record["records"][0]["source_state"] = json!("detached")
                    })
                },
                stage,
                "requires a clean source state",
            );
            kept.refuses(
                &kept.candidate.join("record/release-record.json"),
                |path| {
                    edit(path, |record| {
                        record["records"][0]["blockers"] = json!(["not yet"])
                    })
                },
                stage,
                "not yet",
            );
        }

        /// GitHub's releases in one JSON file. `BREAK` names one thing that goes wrong.
        const GITHUB: &str = r##"#!/usr/bin/env python3
import hashlib, json, os, subprocess, sys
args, state = sys.argv[1:], json.load(open("../github.json"))
fault = os.environ.get("BREAK", "")
def save():
    json.dump(state, open("../github.json", "w"))
state["calls"].append(args)
save()
if fault == f"call {len(state['calls'])}":
    sys.exit("HTTP 502")
def answer(value):
    out = subprocess.run(["jq", "-r", args[args.index("--jq") + 1]], input=json.dumps(value),
                         capture_output=True, text=True, check=True).stdout
    sys.stdout.write(out)
releases = "repos/owner/product/releases"
if args[:2] == ["release", "create"]:
    flags = [arg for arg in args if arg.startswith("--")]
    for flag in ["--draft", "--verify-tag", "--repo", "--title", "--notes-file"]:
        assert flag in flags, flag
    files = [arg for arg in args if arg.startswith("assets/")]
    assets = [{"name": name[7:], "digest": "sha256:" + hashlib.sha256(open(name, "rb").read()).hexdigest()}
              for name in files]
    if fault == "digest": assets[4]["digest"] = "sha256:" + "0" * 64
    if fault == "no digest": assets[4]["digest"] = None
    if fault == "renamed": assets[4]["name"] += ".1"
    if fault == "missing": assets.pop()
    if fault == "extra": assets.append({"name": "extra", "digest": assets[0]["digest"]})
    if fault == "exchanged":
        assets[0]["digest"], assets[1]["digest"] = assets[1]["digest"], assets[0]["digest"]
    release = {"id": 41, "tag_name": args[2], "draft": True, "prerelease": "--prerelease" in flags,
               "title": args[args.index("--title") + 1], "assets": assets,
               "html_url": "https://github.invalid/r", "notes": open(args[args.index("--notes-file") + 1]).read()}
    if fault != "invisible": state["releases"].append(release)
    if fault == "two drafts": state["releases"].append({**release, "id": 42})
    save()
elif args[0] == "api":
    path = [arg for arg in args if arg.startswith("repos/")][0]
    if path.startswith("repos/owner/product/git/ref/tags/"):
        answer({"object": {"sha": state["tags"][path.rsplit("/", 1)[1]]}})
    elif path == releases + "?per_page=100":
        assert "--paginate" in args
        answer(state["releases"])
    else:
        release = [item for item in state["releases"] if path == f"{releases}/{item['id']}"][0]
        if "--method" in args:
            assert args[args.index("--method") + 1] == "PATCH"
            fields = dict(args[at + 1].split("=") for at, arg in enumerate(args) if arg == "-F")
            assert set(fields) == {"draft", "prerelease"}, fields
            for key, value in fields.items():
                release[key] = {"true": True, "false": False}[value]
            save()
        answer(release)
else:
    sys.exit(f"unexpected call: {args}")
"##;

        /// The checked files of one version, as the publishing job downloads them.
        struct Publication {
            bench: Bench,
            script: String,
        }

        impl Publication {
            fn new(tag: &str) -> Self {
                let mut bench = Bench::new();
                bench.command("gh", GITHUB);
                let root = "temp/ignatius-publication";
                for (at, name) in staged_files().iter().enumerate() {
                    bench.write(&format!("{root}/assets/{name}"), &format!("file {at}\n"));
                }
                bench.write(&format!("{root}/notes.md"), "\nNotes\n");
                let list = "sha256sum -- assets/* notes.md > files.sha256
                    sha256sum < files.sha256 | cut -d ' ' -f 1 | tr -d '\\n'";
                let (passed, listing) = bench.run(list, &bench.path(root));
                assert!(passed && listing.len() == 64, "{listing}");
                for (key, value) in [
                    ("RUNNER_TEMP", bench.path("temp").display().to_string()),
                    (
                        "GITHUB_STEP_SUMMARY",
                        bench.path("summary").display().to_string(),
                    ),
                    ("GITHUB_REPOSITORY", "owner/product".to_owned()),
                    ("TAG", tag.to_owned()),
                    ("SOURCE_REVISION", REVISION.to_owned()),
                    ("LISTING", listing),
                    ("GITHUB_REPOSITORY_OWNER", "owner".to_owned()),
                    ("TRIGGERING_ACTOR", "owner".to_owned()),
                ] {
                    bench.set(key, value);
                }
                let state = json!({"tags": {tag: REVISION}, "releases": [], "calls": []});
                bench.write("temp/github.json", &state.to_string());
                let script = script("Upload to a draft, compare and publish");
                Self { bench, script }
            }

            fn state(&self) -> Value {
                let text = fs::read_to_string(self.bench.path("temp/github.json"));
                serde_json::from_str(&text.expect("state")).expect("JSON")
            }

            fn publish(&self) -> (bool, String) {
                self.bench.run(&self.script, self.bench.dir.path())
            }

            /// Expects a refusal that left nothing new in public.
            fn refuses(&self, expected: &str) {
                let (passed, text) = self.publish();
                assert!(!passed && text.contains(expected), "{expected}: {text}");
                let state = self.state();
                for release in state["releases"].as_array().expect("releases") {
                    let kept = release["title"] == "earlier";
                    assert!(kept || release["draft"] == true, "public: {release}");
                }
            }
        }

        /// Pasted as a whole, the commands of the notes replace an older version, and
        /// must not install, let alone run, a download whose checksum is wrong.
        #[test]
        fn the_install_commands_of_the_notes_stop_at_a_wrong_checksum() {
            let notes = read(&format!("release-notes/{VERSION}.md"));
            let (_, block) = notes.split_once("```bash\n").expect("commands");
            let (block, _) = block.split_once("```").expect("an end");
            assert!(block.contains(&archive(VERSION, TARGETS[2])), "{block}");

            let mut bench = Bench::new();
            let home = bench.path("home");
            bench.set("HOME", home.display().to_string());
            bench.command("ignatius", "#!/bin/sh\necho \"started $1 $2\"\n");
            let name = archive(VERSION, TARGETS[2]);
            let prepare = format!(
                "mkdir home download; tar -czf 'download/{name}' -C bin ignatius
                cd download; echo '{0}  other.zip' > SHA256SUMS; sha256sum '{name}' >> SHA256SUMS",
                "0".repeat(64)
            );
            let (passed, text) = bench.run(&prepare, bench.dir.path());
            assert!(passed, "{text}");
            // A shell that people type into does not stop at an error by itself.
            let typed = format!("set +e +o pipefail\n{block}");
            let download = bench.path("download");
            let installed = home.join(".local/bin/ignatius");
            let older = "mkdir -p \"$HOME/.local/bin\" && cd \"$HOME/.local/bin\" &&
                rm -f ignatius && echo 'echo older' > ignatius && chmod 0555 ignatius";
            assert!(bench.run(older, &download).0);
            let (passed, text) = bench.run(&typed, &download);
            assert!(
                passed && text.ends_with("started version --verbose\n"),
                "{text}"
            );
            let new = fs::read(bench.path("bin/ignatius")).expect("the new version");
            assert_eq!(fs::read(&installed).expect("installed"), new);

            for damage in [
                format!("echo x >> '{name}'"),
                "echo > SHA256SUMS".to_owned(),
            ] {
                assert!(bench.run(older, &download).0);
                assert!(bench.run(&damage, &download).0);
                let (passed, text) = bench.run(&typed, &download);
                assert!(!passed && !text.contains("started"), "{text}");
                let kept = fs::read_to_string(&installed).expect("the older version");
                assert_eq!(kept, "echo older\n");
            }
        }

        #[test]
        fn a_release_is_published_once_with_exactly_the_checked_files() {
            for (tag, title, prerelease) in [
                ("v0.1.0-rc.1", "Ignatius 0.1.0-rc.1 (test version)", true),
                ("v0.1.0", "Ignatius 0.1.0", false),
            ] {
                let publication = Publication::new(tag);
                let (passed, text) = publication.publish();
                assert!(passed, "{text}");
                let state = publication.state();
                let release = &state["releases"][0];
                assert_eq!(release["draft"], false);
                assert_eq!(release["prerelease"], prerelease, "{tag}");
                assert_eq!(release["title"], title);
                assert_eq!(release["notes"], "\nNotes\n");
                assert_eq!(release["assets"].as_array().expect("assets").len(), 23);
                let public =
                    |call: &Value| call.as_array().expect("a call").contains(&json!("PATCH"));
                let calls = state["calls"].as_array().expect("calls");
                assert_eq!(calls.iter().position(public), Some(calls.len() - 1));

                // The same request again finds the release and stops before a write.
                publication.refuses_after_publishing();
            }
        }

        impl Publication {
            fn refuses_after_publishing(&self) {
                let before = self.state()["releases"].clone();
                let (passed, text) = self.publish();
                assert!(!passed && text.contains("already has a release"), "{text}");
                assert_eq!(self.state()["releases"], before);
            }
        }

        #[test]
        fn no_fault_on_the_way_makes_the_draft_public() {
            // Each call to GitHub fails once: the tag, the list, the upload, the list,
            // the digests and the publication itself.
            for call in 1..=6 {
                let mut publication = Publication::new("v0.1.0-rc.1");
                publication.bench.set("BREAK", format!("call {call}"));
                publication.refuses("HTTP 502");
                assert_eq!(
                    publication.state()["calls"].as_array().map(Vec::len),
                    Some(call)
                );
            }
            for (fault, expected) in [
                ("digest", "does not hold the checked files"),
                ("no digest", "does not hold the checked files"),
                ("renamed", "does not hold the checked files"),
                ("missing", "does not hold the checked files"),
                ("extra", "does not hold the checked files"),
                ("exchanged", "does not hold the checked files"),
                ("two drafts", "expected one draft"),
                ("invisible", "expected one draft"),
            ] {
                let mut publication = Publication::new("v0.1.0-rc.1");
                publication.bench.set("BREAK", fault);
                publication.refuses(expected);
            }
        }

        #[test]
        fn nothing_is_uploaded_for_other_files_another_tag_or_an_existing_release() {
            let untouched = |publication: &Publication, expected: &str| {
                publication.refuses(expected);
                let calls = publication.state()["calls"].to_string();
                assert!(!calls.contains("create"), "{calls}");
            };
            let root = "temp/ignatius-publication";

            // Somebody else runs this job alone again.
            let mut publication = Publication::new("v0.1.0-rc.1");
            publication.bench.set("TRIGGERING_ACTOR", "someone");
            untouched(&publication, "only the owner's account may publish");
            let publication = Publication::new("v0.1.0-rc.1");
            append(&publication.bench.path(&format!("{root}/assets/LICENSE")));
            untouched(&publication, "FAILED");
            let publication = Publication::new("v0.1.0-rc.1");
            remove(&publication.bench.path(&format!("{root}/assets/LICENSE")));
            untouched(&publication, "FAILED");
            let publication = Publication::new("v0.1.0-rc.1");
            append(&publication.bench.path(&format!("{root}/notes.md")));
            untouched(&publication, "FAILED");
            // The list was changed to fit the files.
            let publication = Publication::new("v0.1.0-rc.1");
            append(&publication.bench.path(&format!("{root}/files.sha256")));
            untouched(&publication, "differs from the checked one");
            // A file that the list does not name goes no further than the draft.
            let publication = Publication::new("v0.1.0-rc.1");
            publication
                .bench
                .write(&format!("{root}/assets/unlisted"), "x");
            publication.refuses("does not hold the checked files");

            let publication = Publication::new("v0.1.0-rc.1");
            let state = publication.bench.path("temp/github.json");
            edit(&state, |state| state["tags"]["v0.1.0-rc.1"] = json!("b"));
            untouched(&publication, "v0.1.0-rc.1 is on b");
            for draft in [true, false] {
                edit(&state, |state| {
                    state["tags"]["v0.1.0-rc.1"] = json!(REVISION);
                    state["releases"] = json!([
                        {"id": 1, "tag_name": "v0.1.0-rc.1", "draft": draft, "title": "earlier"}
                    ]);
                });
                untouched(&publication, "already has a release or a draft");
            }
            // Another version's release, even one whose name begins alike, is no obstacle.
            edit(&state, |state| {
                state["releases"] = json!([
                    {"id": 1, "tag_name": "v0.1.0-rc.10", "draft": false, "title": "earlier"},
                    {"id": 2, "tag_name": "v0x1.0-rc.1", "draft": false, "title": "earlier"}
                ]);
            });
            let (passed, text) = publication.publish();
            assert!(passed, "{text}");
        }
    }
}
