//! Security and reliability contracts shared by every GitHub Actions workflow.
//!
//! These checks intentionally validate properties rather than one particular
//! action release. Dependabot can update a full, reviewed commit SHA without a
//! second hard-coded copy in a Rust test drifting out of date.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(unix)]
#[path = "support/own_repository.rs"]
mod own_repository;
#[cfg(unix)]
#[path = "support/workflow_socket_readiness.rs"]
mod socket_readiness;

#[derive(Debug)]
struct ActionReference {
    action: String,
    revision: String,
    release_label: String,
    line: usize,
}

fn workflow_paths() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    let mut paths: Vec<PathBuf> = fs::read_dir(&root)
        .expect("read workflow directory")
        .map(|entry| entry.expect("read workflow entry").path())
        .filter(|path| {
            matches!(
                path.extension().and_then(|extension| extension.to_str()),
                Some("yml" | "yaml")
            )
        })
        .collect();
    paths.sort();
    assert!(
        !paths.is_empty(),
        "the repository must define a CI workflow"
    );
    paths
}

fn local_action_paths() -> Vec<PathBuf> {
    fn collect(directory: &Path, paths: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        {
            let path = entry
                .unwrap_or_else(|error| {
                    panic!("read action entry in {}: {error}", directory.display())
                })
                .path();
            if path.is_dir() {
                collect(&path, paths);
            } else if matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some("action.yml" | "action.yaml")
            ) {
                paths.push(path);
            }
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/actions");
    let mut paths = Vec::new();
    if root.exists() {
        collect(&root, &mut paths);
    }
    paths.sort();
    paths
}

fn action_definition_paths() -> Vec<PathBuf> {
    let mut paths = workflow_paths();
    paths.extend(local_action_paths());
    paths.sort();
    paths
}

fn workflow_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn job_block(workflow: &str, name: &str) -> String {
    let lines: Vec<&str> = workflow.lines().collect();
    let marker = format!("  {name}:");
    let start = lines
        .iter()
        .position(|line| *line == marker)
        .unwrap_or_else(|| panic!("workflow has no {name} job"));
    let end = lines[start + 1..]
        .iter()
        .position(|line| {
            line.starts_with("  ")
                && !line.starts_with("    ")
                && line.trim_end().ends_with(':')
                && !line.trim_start().starts_with('#')
        })
        .map_or(lines.len(), |offset| start + 1 + offset);
    lines[start..end].join("\n")
}

fn action_references(path: &Path, workflow: &str) -> Vec<ActionReference> {
    workflow
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let trimmed = line.trim();
            let value = trimmed
                .strip_prefix("- uses: ")
                .or_else(|| trimmed.strip_prefix("uses: "))?;
            if value.starts_with("./") {
                return None;
            }
            let (reference, release_label) = value.split_once(" # ").unwrap_or_else(|| {
                panic!(
                    "{}:{} must label the release represented by its immutable action SHA",
                    path.display(),
                    index + 1
                )
            });
            let (action, revision) = reference.rsplit_once('@').unwrap_or_else(|| {
                panic!(
                    "{}:{} has an external action without a revision",
                    path.display(),
                    index + 1
                )
            });
            Some(ActionReference {
                action: action.to_owned(),
                revision: revision.to_owned(),
                release_label: release_label.to_owned(),
                line: index + 1,
            })
        })
        .collect()
}

fn quoted_toml_assignment(path: &Path, section: &str, key: &str) -> String {
    let text =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let assignment = format!("{key} = ");
    let mut active_section = "";

    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or_default().trim();
        if line.starts_with('[') && line.ends_with(']') {
            active_section = line;
            continue;
        }
        if active_section != section {
            continue;
        }
        if let Some(value) = line.strip_prefix(&assignment) {
            let value = value.trim();
            assert!(
                value.starts_with('"') && value.ends_with('"'),
                "{} {section}.{key} must be a quoted string",
                path.display()
            );
            return value.trim_matches('"').to_owned();
        }
    }

    panic!("{} has no {section}.{key}", path.display());
}

/// Registries whose literal image references must carry an immutable digest.
const CONTAINER_REGISTRIES: [&str; 5] = [
    "docker.io/",
    "ghcr.io/",
    "quay.io/",
    "mcr.microsoft.com/",
    "public.ecr.aws/",
];

/// Matches the zizmor `dependabot-cooldown` default recommendation.
const MINIMUM_COOLDOWN_DAYS: u32 = 7;

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_yaml_content(line: &str) -> bool {
    let trimmed = line.trim_start();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

/// The lines of the workflow step that contains `index`, from its `- ` line
/// up to the next sibling step or the end of the enclosing mapping.
fn step_lines<'lines, 'text>(lines: &'lines [&'text str], index: usize) -> &'lines [&'text str] {
    let own = indentation(lines[index]);
    let start = if lines[index].trim_start().starts_with("- ") {
        index
    } else {
        (0..index)
            .rev()
            .find(|candidate| {
                is_yaml_content(lines[*candidate]) && indentation(lines[*candidate]) < own
            })
            .filter(|candidate| lines[*candidate].trim_start().starts_with("- "))
            .unwrap_or_else(|| panic!("line {} is not inside a workflow step", index + 1))
    };
    let dash = indentation(lines[start]);
    let end = lines[start + 1..]
        .iter()
        .position(|candidate| is_yaml_content(candidate) && indentation(candidate) <= dash)
        .map_or(lines.len(), |offset| start + 1 + offset);
    &lines[start..end]
}

/// Every `run:` script with its 1-based line, including block-scalar bodies
/// and plain-scalar continuation lines.
fn run_scripts(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut scripts = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let key = trimmed.strip_prefix("- ").unwrap_or(trimmed);
        let Some(value) = key.strip_prefix("run:") else {
            continue;
        };
        let key_indentation = indentation(line) + (trimmed.len() - key.len());
        let mut script = vec![value.trim()];
        script.extend(
            lines[index + 1..]
                .iter()
                .take_while(|candidate| {
                    candidate.trim().is_empty() || indentation(candidate) > key_indentation
                })
                .copied(),
        );
        scripts.push((index + 1, script.join("\n")));
    }
    scripts
}

fn exact_rust_release(version: &str) -> String {
    match version.split('.').count() {
        2 => format!("{version}.0"),
        3 => version.to_owned(),
        _ => panic!("unsupported Rust version contract: {version}"),
    }
}

#[test]
fn every_external_action_is_an_immutable_reviewable_release() {
    let mut revisions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut references_seen = 0;

    for path in action_definition_paths() {
        let workflow = workflow_text(&path);
        for reference in action_references(&path, &workflow) {
            references_seen += 1;
            assert!(
                reference.action.contains('/'),
                "{}:{} is not a repository-qualified action: {}",
                path.display(),
                reference.line,
                reference.action
            );
            assert!(
                reference.revision.len() == 40
                    && reference
                        .revision
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit()),
                "{}:{} must pin {} to one full 40-character commit SHA, found {}",
                path.display(),
                reference.line,
                reference.action,
                reference.revision
            );
            assert!(
                reference.release_label.starts_with('v') || reference.release_label == "master",
                "{}:{} must identify the reviewed action release beside the SHA",
                path.display(),
                reference.line
            );
            revisions
                .entry(reference.action)
                .or_default()
                .insert(reference.revision);
        }
    }

    assert!(
        references_seen > 0,
        "no external workflow actions were checked"
    );
    for (action, pins) in revisions {
        assert_eq!(
            pins.len(),
            1,
            "{action} uses inconsistent immutable pins across workflows: {pins:?}"
        );
    }
}

#[test]
fn checkouts_do_not_leave_the_workflow_token_in_git() {
    let mut checkouts = 0;
    let mut named_checkouts = 0;

    for path in action_definition_paths() {
        let workflow = workflow_text(&path);
        let lines: Vec<&str> = workflow.lines().collect();

        for (index, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            let named = !trimmed.starts_with("- ");
            if !trimmed
                .strip_prefix("- ")
                .unwrap_or(trimmed)
                .starts_with("uses: actions/checkout@")
            {
                continue;
            }
            checkouts += 1;
            if named {
                named_checkouts += 1;
            }
            // Search only this step, so a later checkout's setting cannot
            // satisfy an earlier one and a `- name:` step is still checked.
            assert!(
                step_lines(&lines, index)
                    .iter()
                    .any(|candidate| candidate.trim() == "persist-credentials: false"),
                "{}:{} checkout must set persist-credentials: false",
                path.display(),
                index + 1
            );
        }
    }

    assert!(checkouts > 0, "no workflow checkouts were checked");
    assert!(
        named_checkouts > 0,
        "checkouts written after `- name:` must be checked as well as `- uses:` steps"
    );
}

#[test]
fn run_scripts_receive_expressions_only_through_the_environment() {
    let mut scripts = 0;
    for path in action_definition_paths() {
        let text = workflow_text(&path);
        for (line, script) in run_scripts(&text) {
            scripts += 1;
            assert!(
                !script.contains("${{"),
                "{}:{line} expands a GitHub expression into script text; pass it through env: so \
                 the shell receives data instead of code",
                path.display()
            );
        }
    }
    assert!(scripts > 0, "no run scripts were checked");
}

#[test]
fn every_literal_container_image_is_digest_pinned_and_consistent() {
    let mut digests: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for path in action_definition_paths() {
        let text = workflow_text(&path);
        for (index, line) in text.lines().enumerate() {
            if line.trim_start().starts_with('#') {
                continue;
            }
            for raw in line.split_whitespace() {
                let token =
                    raw.trim_matches(|character: char| matches!(character, '"' | '\'' | '\\'));
                let token = token.strip_prefix("docker://").unwrap_or(token);
                if !CONTAINER_REGISTRIES
                    .iter()
                    .any(|registry| token.starts_with(registry))
                {
                    continue;
                }
                let (image, digest) = token.split_once("@sha256:").unwrap_or_else(|| {
                    panic!(
                        "{}:{} must pin container image {token} to an immutable sha256 digest",
                        path.display(),
                        index + 1
                    )
                });
                assert!(
                    digest.len() == 64
                        && digest
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                    "{}:{} must pin {image} to one full lowercase sha256 digest",
                    path.display(),
                    index + 1
                );
                let repository = match image.rsplit_once(':') {
                    Some((repository, tag)) if !tag.contains('/') => repository,
                    _ => image,
                };
                digests
                    .entry(repository.to_owned())
                    .or_default()
                    .insert(digest.to_owned());
            }
        }
    }

    for expected in [
        "docker.io/rhysd/actionlint",
        "ghcr.io/gitleaks/gitleaks",
        "ghcr.io/zizmorcore/zizmor",
    ] {
        assert!(
            digests.contains_key(expected),
            "the digest-pinned security tool {expected} was not found in any workflow"
        );
    }
    for (repository, pins) in digests {
        assert_eq!(
            pins.len(),
            1,
            "{repository} uses inconsistent image digests across workflows: {pins:?}"
        );
    }
}

#[test]
fn workflow_security_audit_is_pinned_offline_and_unconditional() {
    let ci = workflow_text(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/ci.yml"));
    let audit = job_block(&ci, "workflow-security");

    for expected in [
        "name: GitHub Actions security audit",
        "persist-credentials: false",
        "docker run --rm --network none",
        "--volume \"$GITHUB_WORKSPACE:/repo:ro\"",
        "--workdir /repo",
        "ghcr.io/zizmorcore/zizmor:1.32.0@sha256:3014cc8f68f663935f69b3c3e0e41f5ce102b268d97db13db0f62208747f860d",
        "--offline --no-progress --config .github/zizmor.yml .",
    ] {
        assert!(
            audit.contains(expected),
            "the workflow security audit is missing its pinned offline contract: {expected}"
        );
    }
    // Each of these would turn a finding into a pass or hand the scanner a
    // credential it does not need.
    for forbidden in [
        "--no-exit-codes",
        "--min-severity",
        "--min-confidence",
        "--no-config",
        "|| true",
        "set +e",
        "GITHUB_TOKEN",
        "GH_TOKEN",
        "secrets.",
    ] {
        assert!(
            !audit.contains(forbidden),
            "the workflow security audit must stay blocking and credential-free: {forbidden}"
        );
    }
    assert!(
        !audit.lines().any(|line| line.starts_with("    if:")),
        "the workflow security audit must run for every CI trigger"
    );
}

#[test]
fn workflow_security_exceptions_are_the_reviewed_set() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let config = workflow_text(&root.join(".github/zizmor.yml"));
    let mut rule: Option<String> = None;
    let mut exceptions = BTreeSet::new();

    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        match indentation(line) {
            0 => assert_eq!(trimmed, "rules:", "zizmor.yml may only declare rules"),
            2 => {
                rule = Some(
                    trimmed
                        .strip_suffix(':')
                        .unwrap_or_else(|| panic!("unexpected zizmor rule line: {trimmed}"))
                        .to_owned(),
                );
            }
            4 => assert_eq!(
                trimmed, "ignore:",
                "zizmor rules may only list reviewed ignores, never disable or reconfigure an audit"
            ),
            6 => {
                let entry = trimmed
                    .strip_prefix("- ")
                    .unwrap_or_else(|| panic!("unexpected zizmor ignore line: {trimmed}"));
                let rule = rule.as_deref().expect("an ignore belongs to a rule");
                exceptions.insert(format!("{rule} {entry}"));
            }
            _ => panic!("unexpected zizmor.yml structure: {line}"),
        }
    }

    assert_eq!(
        exceptions,
        BTreeSet::from([
            "self-repository ci.yml".to_owned(),
            "self-repository release.yml".to_owned(),
        ]),
        "a zizmor exception was added or removed without updating this reviewed contract"
    );

    // CI restores caches and runs code from pull requests, so it distributes nothing.
    let ci = workflow_text(&root.join(".github/workflows/ci.yml"));
    for forbidden in [
        "actions/upload-artifact@",
        "actions/cache/save@",
        "id-token: write",
        "attestations: write",
        "packages: write",
    ] {
        assert!(
            !ci.contains(forbidden),
            "ci.yml must stay non-distributing: {forbidden}"
        );
    }
}

/// What is published, and what vouches for it, is compiled in its own run from the
/// locked source. A build cache is shared with workflows that release nothing.
#[test]
fn no_release_workflow_uses_a_build_cache() {
    let mut paths = workflow_paths();
    paths.retain(|path| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.is_some_and(|name| name.starts_with("release"))
    });
    assert_eq!(paths.len(), 3, "{paths:?}");
    paths.extend(local_action_paths());
    for path in paths {
        for line in workflow_text(&path)
            .lines()
            .filter(|line| is_yaml_content(line))
        {
            assert!(
                !line.to_ascii_lowercase().contains("cache"),
                "{}: {}",
                path.display(),
                line.trim()
            );
        }
    }
}

#[test]
fn dependabot_delays_version_updates_for_every_ecosystem() {
    let text = workflow_text(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/dependabot.yml"));
    let mut cooldowns: BTreeMap<String, Option<u32>> = BTreeMap::new();
    let mut ecosystem: Option<String> = None;
    let mut in_cooldown = false;

    assert!(
        !text.contains("insecure-external-code-execution"),
        "Dependabot must not execute dependency manifest code"
    );
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix("- package-ecosystem: ") {
            ecosystem = Some(name.to_owned());
            cooldowns.insert(name.to_owned(), None);
            in_cooldown = false;
            continue;
        }
        match indentation(line) {
            4 => in_cooldown = trimmed == "cooldown:",
            6 if in_cooldown => {
                if let Some(days) = trimmed.strip_prefix("default-days: ") {
                    let name = ecosystem.clone().expect("cooldown belongs to an ecosystem");
                    let days = days
                        .parse()
                        .unwrap_or_else(|_| panic!("{name} cooldown days must be a number"));
                    cooldowns.insert(name, Some(days));
                }
            }
            _ => {}
        }
    }

    assert_eq!(
        cooldowns.keys().map(String::as_str).collect::<Vec<_>>(),
        ["cargo", "github-actions"],
        "Dependabot must cover exactly the Cargo and GitHub Actions dependency inputs"
    );
    for (name, days) in cooldowns {
        let days = days.unwrap_or_else(|| panic!("{name} updates need cooldown.default-days"));
        assert!(
            days >= MINIMUM_COOLDOWN_DAYS,
            "{name} version updates must wait at least {MINIMUM_COOLDOWN_DAYS} days, found {days}"
        );
    }
}

/// Every scope that a workflow grants, under "workflow" or the name of the job.
fn permissions(workflow: &str) -> BTreeMap<&str, Vec<&str>> {
    let lines: Vec<&str> = workflow
        .lines()
        .filter(|line| is_yaml_content(line))
        .collect();
    let mut found = BTreeMap::new();
    let mut job = "";
    for (index, line) in lines.iter().enumerate() {
        let own = indentation(line);
        if own == 2 {
            job = line.trim().trim_end_matches(':');
        }
        let Some(inline) = line.trim().strip_prefix("permissions:") else {
            continue;
        };
        let scopes = lines[index + 1..]
            .iter()
            .take_while(|line| indentation(line) > own)
            .map(|line| line.trim());
        let scopes = Some(inline.trim())
            .filter(|inline| !inline.is_empty())
            .into_iter()
            .chain(scopes)
            .collect();
        let owner = if own == 0 { "workflow" } else { job };
        assert!(found.insert(owner, scopes).is_none(), "{owner} twice");
    }
    found
}

#[test]
fn workflows_are_read_only_bounded_and_do_not_use_privileged_pr_code() {
    for path in workflow_paths() {
        let workflow = workflow_text(&path);
        let lines: Vec<&str> = workflow.lines().collect();
        let jobs = lines
            .iter()
            .position(|line| *line == "jobs:")
            .unwrap_or_else(|| panic!("{} has no jobs", path.display()));
        // Every scope is granted to the whole workflow, except in two files. There
        // the one job that may write a release or sign runs no code of the project
        // (ADR-0008), and the jobs that run it can only read.
        let read: &[&str] = &["contents: read"];
        let read_runs: &[&str] = &["actions: read", "contents: read"];
        let name = path.file_name().and_then(|name| name.to_str());
        let publishes = name == Some("release-publish.yml");
        let expected: &[(&str, &[&str])] = match name {
            // Uploads SARIF.
            Some("codeql.yml") => &[("workflow", &["contents: read", "security-events: write"])],
            Some("release-sign.yml") => &[
                ("workflow", &["{}"]),
                ("check", read_runs),
                (
                    "sign",
                    &["actions: read", "attestations: write", "id-token: write"],
                ),
                ("confirm", read),
            ],
            Some("release-publish.yml") => {
                &[("workflow", read_runs), ("publish", &["contents: write"])]
            }
            // Reads the artifacts of an earlier run in this repository.
            Some("windows-archive-runtime-diagnostic.yml") => &[("workflow", read_runs)],
            // Opens an issue when the owner's Mac reports a failure after a merge.
            Some("apple-silicon.yml") => &[("workflow", &["contents: read", "issues: write"])],
            _ => &[("workflow", read)],
        };
        assert_eq!(
            permissions(&workflow),
            expected
                .iter()
                .map(|(owner, scopes)| (*owner, scopes.to_vec()))
                .collect(),
            "{} must grant only its reviewed scopes",
            path.display()
        );
        // Both triggers run with base-repository privileges and cache scope
        // while handling code or artifacts an outside contributor controls.
        for privileged_trigger in ["pull_request_target", "workflow_run"] {
            assert!(
                !workflow.contains(privileged_trigger),
                "{} must not run untrusted pull request code in a privileged context: {privileged_trigger}",
                path.display()
            );
        }
        assert!(
            publishes || !workflow.contains("contents: write"),
            "{} must remain non-publishing",
            path.display()
        );
        assert!(
            !workflow.contains("continue-on-error: true"),
            "{} must not make a required workflow gate advisory",
            path.display()
        );

        let job_starts: Vec<(usize, &str)> = lines[jobs + 1..]
            .iter()
            .enumerate()
            .filter_map(|(offset, line)| {
                let trimmed = line.trim();
                let is_job = line.starts_with("  ")
                    && !line.starts_with("    ")
                    && trimmed.ends_with(':')
                    && !trimmed.starts_with('#');
                is_job.then_some((jobs + 1 + offset, trimmed.trim_end_matches(':')))
            })
            .collect();

        assert!(!job_starts.is_empty(), "{} has no jobs", path.display());
        for (position, (start, name)) in job_starts.iter().enumerate() {
            let end = job_starts
                .get(position + 1)
                .map_or(lines.len(), |(next, _)| *next);
            assert!(
                lines[*start + 1..end]
                    .iter()
                    .any(|line| line.trim_start().starts_with("timeout-minutes:")),
                "{} job {name} needs an explicit timeout-minutes bound",
                path.display()
            );
        }
    }
}

#[test]
fn macos_tests_match_the_shared_platform_tests_and_answer_for_the_required_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    let ci = workflow_text(&root.join("ci.yml"));
    let macos = workflow_text(&root.join("macos.yml"));

    // The steps live in two files, so a test target added to one must reach the other.
    let shared = job_block(&ci, "test");
    let native = job_block(&macos, "test");
    let commands = |job: &str| {
        job.lines()
            .map(str::trim)
            .filter(|line| line.contains("cargo ") || line.starts_with("- uses: "))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(commands(&native), commands(&shared));
    // Tests that start cargo side by side can find xtask missing on macOS.
    let xtask = "IGNATIUS_XTASK_BIN: ${{ github.workspace }}/target/debug/xtask\n        run: cargo test --locked --workspace --all-targets";
    assert!(native.contains(xtask) && shared.contains(xtask));
    let mac = fs::read_to_string(root.join("../../scripts/mac-check/tests.sh")).expect("tests.sh");
    assert!(mac.contains("export IGNATIUS_XTASK_BIN=\"$PWD/target/debug/xtask\"\n"));
    // Apple silicon is scarce at GitHub, so it is asked for by hand only.
    assert!(native.contains(
        "runs-on: ${{ github.event_name == 'workflow_dispatch' && 'macos-latest' || 'macos-26-intel' }}"
    ));
    assert!(native.contains("run: command -v script"));
    assert!(
        !shared.contains("macos"),
        "only macos.yml may ask for a Mac"
    );

    // The caches of this repository fill its 10 GB limit, so only main saves this one.
    let steps: Vec<_> = native.lines().collect();
    let cache = steps
        .iter()
        .position(|line| line.contains("rust-cache@"))
        .expect("macos.yml restores the dependencies that main compiled");
    assert_eq!(
        step_lines(&steps, cache)[1..]
            .iter()
            .filter(|line| is_yaml_content(line))
            .map(|line| line.trim())
            .collect::<Vec<_>>(),
        ["with:", "save-if: ${{ github.ref == 'refs/heads/main' }}"],
    );

    // The ruleset requires this name. A run by hand can start on any branch and uses
    // another Mac, so it must not answer under it.
    assert!(native.contains(
        "    name: ${{ github.event_name == 'workflow_dispatch' && 'macOS tests on Apple silicon' || 'Test on macOS' }}\n"
    ));
    for trigger in ["branches: [main]", "  pull_request:\n"] {
        assert!(macos.contains(trigger), "{trigger}");
    }
}

/// A version tag names a commit that `main` tested already, and release.yml checks that
/// it is on main and runs the whole Linux gate again before it builds anything.
#[test]
fn a_version_tag_starts_the_release_and_repeats_no_other_checks() {
    let started: Vec<_> = workflow_paths()
        .into_iter()
        .filter(|path| {
            let workflow = workflow_text(path);
            let (on, _) = workflow.split_once("\npermissions:").expect("triggers");
            on.lines()
                .any(|line| line.trim_start().starts_with("tags:"))
        })
        .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
        .collect();
    assert_eq!(started, ["release.yml"]);
}

#[cfg(unix)]
#[test]
fn the_smoke_test_runs_the_binary_that_the_platform_job_tested() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    let ci = workflow_text(&root.join("ci.yml"));
    let macos = workflow_text(&root.join("macos.yml"));
    let step = "Terminal refusal and startup smoke test";

    let shared = step_script(&job_block(&ci, "test"), step);
    assert_eq!(step_script(&job_block(&macos, "test"), step), shared);
    for expected in [
        "ignatius=target/debug/ignatius\n",
        "\"$ignatius\" version --verbose\n",
        "\"$ignatius\" doctor\n",
        "\"$ignatius\" connect \"postgres://",
        "\"$ignatius\" query \"postgres://",
        "\"$connect_status\" -ne 2",
        "\"$query_status\" -ne 4",
    ] {
        assert!(shared.contains(expected), "the smoke test lost: {expected}");
    }
    assert!(
        !shared.lines().any(|line| line.trim().starts_with("cargo ")),
        "a cargo command here can compile a binary that no other step tested"
    );
}

#[test]
fn release_sign_workflow_is_non_publishing_and_pinned() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release-sign.yml");
    let workflow = workflow_text(&path);

    for expected in [
        "on:\n  workflow_dispatch:",
        "persist-credentials: false",
        "digest-mismatch: error",
        // Dependabot moves these pins, and another test requires a full commit.
        "sigstore/cosign-installer@",
        "actions/attest-build-provenance@",
        "\"path\": (run.get(\"path\"), \".github/workflows/release.yml\")",
        "\"head_branch\": (run.get(\"head_branch\"), ref_name)",
        "cargo --locked xtask release manifest verify",
        "cargo --locked xtask release sbom candidate bind",
        "cargo --locked xtask release trust verify",
        "cosign sign-blob",
        "cosign verify-blob",
        "gh attestation verify",
        "https://token.actions.githubusercontent.com",
        "https://slsa.dev/provenance/v1",
    ] {
        assert!(
            workflow.contains(expected),
            "release-sign.yml is missing required trust contract: {expected}"
        );
    }

    for forbidden in [
        "pull_request:",
        "push:",
        "contents: write",
        "gh release create",
        "gh release upload",
    ] {
        assert!(
            !workflow.contains(forbidden),
            "release-sign.yml must remain workflow_dispatch-only and non-publishing: {forbidden}"
        );
    }
}

/// Whatever runs in the signing job could sign any file as the identity that users
/// trust. So it gets the reviewed steps of this file and pinned actions, and it signs
/// only what the read-only job before it checked.
#[test]
fn the_job_that_can_sign_runs_nothing_of_the_project() {
    let workflow = include_str!("../.github/workflows/release-sign.yml");
    let sign = job_block(workflow, "sign");
    let uses: Vec<&str> = sign
        .lines()
        .filter_map(|line| line.trim_start_matches([' ', '-']).strip_prefix("uses: "))
        .map(|action| action.split('@').next().unwrap_or_default())
        .collect();
    let attest = "actions/attest-build-provenance";
    assert_eq!(
        uses,
        [
            "actions/download-artifact",
            "sigstore/cosign-installer",
            attest,
            attest,
            attest,
            "actions/upload-artifact",
        ]
    );
    for forbidden in ["cargo", "xtask", "scripts/", "GITHUB_WORKSPACE", "eval"] {
        assert!(!sign.contains(forbidden), "{forbidden}");
    }
    let refusal = sign.find("- name: Refuse any file that is not the checked one");
    for signature in ["cosign sign-blob", attest] {
        assert!(refusal.is_some_and(|at| at < sign.find(signature).expect(signature)));
    }

    // A job that failed stops the next one, and the run with it. Publishing accepts
    // only a run that succeeded, so the last check holds back a release as well.
    let confirm = job_block(workflow, "confirm");
    assert!(sign.contains("\n    needs: check\n"));
    assert!(confirm.contains("\n    needs: sign\n"));
    assert!(confirm.contains("cargo --locked xtask release trust verify"));
    for escape in ["\n    if:", "\n        if:", "always()"] {
        assert!(!workflow.contains(escape), "{escape:?}");
    }
    let publish = include_str!("../.github/workflows/release-publish.yml");
    assert!(publish.contains("\"conclusion\": (run.get(\"conclusion\"), \"success\")"));
}

/// The body of one named step's `run:` block, as the runner would execute it.
#[cfg(unix)]
fn step_script(workflow: &str, step: &str) -> String {
    let lines: Vec<&str> = workflow.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim() == format!("- name: {step}"))
        .unwrap_or_else(|| panic!("no step named {step}"));
    let body = step_lines(&lines, start);
    let run = body
        .iter()
        .position(|line| line.trim() == "run: |")
        .unwrap_or_else(|| panic!("{step} has no run block"));
    let margin = indentation(body[run + 1]);
    body[run + 1..]
        .iter()
        .take_while(|line| line.trim().is_empty() || indentation(line) >= margin)
        .map(|line| line.get(margin..).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(unix)]
#[test]
fn a_version_tag_must_name_the_version_and_a_commit_on_main() {
    let workflow = include_str!("../.github/workflows/release.yml");
    let script = step_script(
        workflow,
        "Require a version tag to name this version on main",
    );
    let dir = tempfile::tempdir().expect("isolated repository");
    let git = |args: &[&str]| {
        let status = own_repository::command("git")
            .args(["-c", "user.name=fixture", "-c", "commit.gpgsign=false"])
            .args(["-c", "user.email=fixture@example.invalid"])
            .args(args)
            .current_dir(dir.path())
            .stdout(std::process::Stdio::null())
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?}");
    };
    let commit = |changelog: &str| {
        fs::write(dir.path().join("CHANGELOG.md"), changelog).expect("changelog");
        git(&["add", "."]);
        git(&["commit", "--quiet", "--message=fixture"]);
    };
    let check_as = |kind: &str, tag: &str| {
        let output = own_repository::command("bash")
            .args(["-c", &script])
            .current_dir(dir.path())
            .env("GITHUB_REF_TYPE", kind)
            .env("GITHUB_REF_NAME", tag)
            .output()
            .expect("run the tag check");
        let text = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), text)
    };
    let check = |tag: &str| check_as("tag", tag);

    fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n",
    )
    .expect("manifest");
    git(&["init", "--quiet", "--initial-branch=main"]);
    commit("# Changelog\n\n## Unreleased\n\n## [0.1.0]\n");
    git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert_eq!(check("v0.1.0"), (true, String::new()));

    // A rehearsal of a branch has no tag to hold to. A run started on a tag always has:
    // nothing that a person types can name other source for it.
    assert_eq!(check_as("branch", "main"), (true, String::new()));
    let (_, triggers) = workflow.split_once("\non:\n").expect("triggers");
    let (triggers, _) = triggers.split_once("\npermissions:").expect("triggers");
    assert!(triggers.trim_end().ends_with("\n  workflow_dispatch:"));

    for tag in ["v0.1.1", "v0.1.0-rc.1", "0.1.0"] {
        let (passed, text) = check(tag);
        assert!(!passed && text.contains("does not name"), "{tag}: {text}");
    }

    commit("# Changelog\n\n## [0.1.0] - 2027-01-05\n");
    let (passed, text) = check("v0.1.0");
    assert!(!passed && text.contains("is not on main"), "{text}");
    git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let (passed, text) = check("v0.1.0");
    assert!(!passed && text.contains("exactly one"), "{text}");
}

#[cfg(target_os = "linux")]
#[test]
fn signing_accepts_only_a_finished_candidate_from_the_ref_it_signs_as() {
    use std::os::unix::fs::PermissionsExt as _;

    let workflow = include_str!("../.github/workflows/release-sign.yml");
    let script = step_script(workflow, "Validate candidate run metadata");
    let revision = "a".repeat(40);
    let dir = tempfile::tempdir().expect("isolated signing check");
    let gh = dir.path().join("gh");
    fs::write(&gh, "#!/bin/sh\ncat \"$FIXTURE_RUN\"\n").expect("fake gh");
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("executable gh");
    let path = std::env::var("PATH").expect("PATH");

    // (dispatched ref, its commit, run event, run branch, conclusion, latest attempt)
    let check = |git_ref: &str, sha: &str, event: &str, branch: &str, end: &str, latest: u32| {
        let run = dir.path().join("run.json");
        fs::write(
            &run,
            format!(
                r#"{{"id":7,"repository":{{"full_name":"synthetic/repository"}},
                "path":".github/workflows/release.yml","head_branch":"{branch}","event":"{event}",
                "status":"completed","conclusion":"{end}","run_attempt":{latest},
                "head_sha":"{revision}"}}"#
            ),
        )
        .expect("run fixture");
        let result = std::process::Command::new("bash")
            .args(["-c", &script])
            .env("PATH", format!("{}:{path}", dir.path().display()))
            .env("FIXTURE_RUN", &run)
            .env("GITHUB_REPOSITORY", "synthetic/repository")
            .env("GITHUB_REF", git_ref)
            .env("GITHUB_REF_NAME", git_ref.rsplit('/').next().expect("ref"))
            .env("GITHUB_SHA", sha)
            .env("CANDIDATE_RUN", "7")
            .env("CANDIDATE_ATTEMPT", "2")
            .env("SOURCE_REVISION", &revision)
            .output()
            .expect("run the signing check");
        let text = String::from_utf8_lossy(&result.stderr).into_owned();
        (result.status.success(), text)
    };
    let (main, tag) = ("refs/heads/main", "refs/tags/v0.1.0");
    let other = "b".repeat(40);

    // Main may have moved on since a rehearsal. A tag may not.
    for (git_ref, sha, event, branch, latest) in [
        (main, &other, "workflow_dispatch", "main", 2),
        (tag, &revision, "push", "v0.1.0", 2),
        (tag, &revision, "workflow_dispatch", "v0.1.0", 2),
        // The jobs that never got a machine ran again and finished candidate 7-2.
        (tag, &revision, "push", "v0.1.0", 4),
    ] {
        let (passed, text) = check(git_ref, sha, event, branch, "success", latest);
        assert!(passed, "{git_ref} {event} {branch} {latest}: {text}");
    }
    for (git_ref, sha, event, branch, end, latest, expected) in [
        (
            tag,
            &revision,
            "workflow_dispatch",
            "main",
            "success",
            2,
            "head_branch",
        ),
        (
            main,
            &revision,
            "push",
            "v0.1.0",
            "success",
            2,
            "head_branch",
        ),
        (
            tag,
            &revision,
            "push",
            "v0.1.1",
            "success",
            2,
            "head_branch",
        ),
        (
            tag,
            &other,
            "push",
            "v0.1.0",
            "success",
            2,
            "not the candidate source",
        ),
        (main, &revision, "push", "main", "success", 2, "event"),
        (
            tag,
            &revision,
            "push",
            "v0.1.0",
            "cancelled",
            2,
            "conclusion",
        ),
        (
            tag,
            &revision,
            "push",
            "v0.1.0",
            "success",
            1,
            "no attempt 2",
        ),
        (
            "refs/heads/topic",
            &revision,
            "push",
            "topic",
            "success",
            2,
            "dispatch this workflow",
        ),
    ] {
        let (passed, text) = check(git_ref, sha, event, branch, end, latest);
        assert!(!passed && text.contains(expected), "{expected}: {text}");
    }
}

/// What the first job hands on is all that the signing job goes by. It must reach
/// every file that is signed or kept with a signature, and refuse any other byte.
/// Both steps run on Linux and use its `sha256sum`, so this does too.
#[cfg(target_os = "linux")]
#[test]
fn signing_refuses_every_file_that_the_first_job_did_not_check() {
    let workflow = include_str!("../.github/workflows/release-sign.yml");
    let record = step_script(
        workflow,
        "Record the SHA-256 of every file the signing job uses",
    );
    let refuse = step_script(workflow, "Refuse any file that is not the checked one");
    let dir = tempfile::tempdir().expect("isolated runner");
    let candidate = dir.path().join("ignatius-candidate");
    let output = dir.path().join("output");
    let files = [
        "artefacts/ignatius-1.2.3-rc.1+b.5-aarch64-apple-darwin.tar.gz",
        "artefacts/ignatius-1.2.3-rc.1+b.5-x86_64-unknown-linux-gnu.tar.gz",
        "artefacts/ignatius-1.2.3-rc.1+b.5-x86_64-pc-windows-msvc.zip",
        "evidence/release-manifest.json",
        "evidence/SHA256SUMS",
        "record/release-record.json",
    ];
    for file in files {
        let path = candidate.join(file);
        fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        fs::write(path, file).expect("candidate file");
    }
    let run = |script: &str, darwin: &str, checked: &str| {
        let result = std::process::Command::new("bash")
            .args(["-c", script])
            .env("RUNNER_TEMP", dir.path())
            .env("GITHUB_OUTPUT", &output)
            .env("ARCHIVE_DARWIN", darwin)
            .env("ARCHIVE_LINUX", &files[1]["artefacts/".len()..])
            .env("ARCHIVE_WINDOWS", &files[2]["artefacts/".len()..])
            .env("CHECKED_FILES", checked)
            .output()
            .expect("run the step");
        let text = [result.stdout, result.stderr].concat();
        (
            result.status.success(),
            String::from_utf8_lossy(&text).into_owned(),
        )
    };
    let darwin = &files[0]["artefacts/".len()..];
    let (passed, text) = run(&record, darwin, "");
    assert!(passed, "{text}");
    let handed_on = fs::read_to_string(&output).expect("step output");
    let checked = handed_on
        .strip_prefix("files<<END_OF_FILES\n")
        .and_then(|rest| rest.strip_suffix("\nEND_OF_FILES\n"))
        .expect("one output of several lines");
    let (passed, text) = run(&refuse, darwin, checked);
    assert!(passed, "{text}");

    for file in files {
        let path = candidate.join(file);
        fs::write(&path, "changed").expect("change");
        assert!(!run(&refuse, darwin, checked).0, "changed: {file}");
        fs::remove_file(&path).expect("remove");
        assert!(!run(&refuse, darwin, checked).0, "missing: {file}");
        fs::write(&path, file).expect("restore");

        // The first job has to have named each of them.
        let shorter: Vec<&str> = checked
            .lines()
            .filter(|line| !line.ends_with(file))
            .collect();
        let (passed, text) = run(&refuse, darwin, &shorter.join("\n"));
        assert!(!passed && text.contains("did not check"), "{file}: {text}");
    }
    let wrong = checked.replacen(&checked[..64], &"0".repeat(64), 1);
    assert!(!run(&refuse, darwin, &wrong).0, "a wrong digest");
    // What a first job leaves that failed or was skipped.
    assert!(!run(&refuse, "", "").0, "nothing handed on");
    for name in [
        "",
        "../evidence/SHA256SUMS",
        "*",
        "other.tar.gz",
        &darwin.replace('.', "x"),
    ] {
        let (passed, text) = run(&refuse, name, checked);
        assert!(!passed && text.contains("did not check"), "{name}: {text}");
    }
    assert!(run(&refuse, darwin, checked).0, "every change was put back");
}

/// The two workflows meet only through the retained artifact, so a path that one
/// writes and the other does not read is a failure nobody sees before release day.
#[test]
fn signing_reads_only_what_the_candidate_workflow_retains() {
    let sign = include_str!("../.github/workflows/release-sign.yml");
    let release = include_str!("../.github/workflows/release.yml");
    let aggregate = job_block(release, "aggregate");
    let read: BTreeSet<&str> = sign
        .split("$candidate/")
        .skip(1)
        .map(|rest| {
            rest.split(['/', '"', '\n'])
                .next()
                .expect("a retained directory")
        })
        .collect();
    assert_eq!(read, BTreeSet::from(["artefacts", "evidence", "record"]));
    for directory in read {
        assert!(
            aggregate.contains(&format!("\"$upload/{directory}\"")),
            "release-sign.yml reads {directory}/, which the aggregate does not retain"
        );
    }
    assert!(aggregate.contains("\"$upload/evidence/$target.cdx.json\""));
    assert!(sign.contains("\"--sbom=$candidate/evidence/${target}.cdx.json\""));

    // The build identity, the artifact names and the signer's inputs are one value.
    for name in ["release-candidate-aggregate", "release-reproducibility"] {
        assert!(release.contains(&format!(
            "name: {name}-${{{{ needs.source.outputs.candidate }}}}"
        )));
        assert!(sign.contains(&format!(
            "name: {name}-${{{{ env.CANDIDATE_RUN }}}}-${{{{ env.CANDIDATE_ATTEMPT }}}}"
        )));
    }
    assert!(sign.contains("expected_build=\"ci/${CANDIDATE_RUN}-${CANDIDATE_ATTEMPT}\""));
}

#[test]
fn shared_ci_runs_the_complete_declared_coverage() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/ci.yml");
    let workflow = workflow_text(&path);

    for expected in [
        "workflow_dispatch:",
        "schedule:",
        "group: ci-${{ github.workflow }}-${{ github.event_name }}-${{ github.ref }}-${{ github.event.pull_request.number || github.sha }}",
        "cancel-in-progress: true",
        "cargo test --locked --workspace --all-targets --all-features",
        "cargo test --locked --workspace --doc --all-features",
        "cargo +1.90.0 check --locked --workspace --all-targets --all-features",
        "cargo test --locked --test postgres_socket_integration",
        "workflow-lint:\n    name: GitHub Actions semantics",
        "Lint workflows and referenced local action metadata",
        "docker.io/rhysd/actionlint@sha256:b1934ee5f1c509618f2508e6eb47ee0d3520686341fec936f3b79331f9315667",
        "--network none",
        "--volume \"$GITHUB_WORKSPACE:/repo:ro\"",
        "--workdir /repo",
        "if: always()",
    ] {
        assert!(
            workflow.contains(expected),
            "shared CI is missing its reliability contract: {expected}"
        );
    }

    let platform_tests = job_block(&workflow, "test");
    assert!(
        platform_tests.contains("- name: Linux\n            runner: ubuntu-24.04"),
        "Linux tests must run on the Ubuntu 24.04 GNU release baseline"
    );
    assert!(
        platform_tests.contains(
            "- name: Require the Unix PTY launcher\n        if: runner.os != 'Windows'\n        shell: bash\n        run: command -v script\n      - name: Run every auto-discovered test target"
        ),
        "Unix CI must require script before running the terminal contracts"
    );
    let steps: Vec<_> = platform_tests.lines().collect();
    let guided = steps
        .iter()
        .position(|line| line.trim() == "- name: Guided commands through Windows ConPTY")
        .expect("Windows CI must exercise guided command editing through ConPTY");
    assert!(
        steps[..guided].iter().any(|line| {
            line.trim() == "run: cargo build --locked --workspace --all-targets --all-features"
        }),
        "guided ConPTY must exercise the binary already built in the Windows job"
    );
    let step = step_lines(&steps, guided);
    for expected in [
        "if: runner.os == 'Windows' && (github.event_name == 'pull_request' || (github.event_name == 'push' && github.ref == 'refs/heads/main'))",
        "timeout-minutes: 4",
        "shell: pwsh",
        "run: ./tests/support/windows_guided/Run.ps1 -IgnatiusExe target/debug/ignatius.exe",
    ] {
        assert!(
            step.iter().any(|line| line.trim() == expected),
            "the guided ConPTY CI step is missing {expected}"
        );
    }

    let integration = job_block(&workflow, "integration");
    assert!(
        integration
            .lines()
            .any(|line| line.trim() == r#"postgres: ["14", "15", "16", "17", "18"]"#),
        "the TCP/TLS matrix must run every supported PostgreSQL major before merge"
    );
    assert!(
        !integration.lines().any(|line| line.starts_with("    if:")),
        "all CI triggers must run the TCP/TLS matrix"
    );
    for expected in [
        "\n      IGNATIUS_TEST_PG_URI: postgres://",
        "\n      IGNATIUS_TEST_PG_TLS_URI: postgres://",
        "generated_and_identity_columns_use_server_defaults_in_live_insert_templates -- --exact --nocapture",
        "cargo test --locked --lib postgres::session",
        "sslmode=verify-full&sslrootcert=${{ github.workspace }}/docker/tls/generated/ca.crt",
    ] {
        assert!(
            integration.contains(expected),
            "the TCP/TLS integration job is missing live-endpoint wiring: {expected}"
        );
    }

    // These ran over plain PostgreSQL with every other database test. They run once more with TLS.
    for expected in [
        "--test parameter_semantics_contract",
        "--test runtime_privacy_contract",
        "--test notice_retention_contract",
        "--test retained_result_contract",
        "--test plan_history_contract",
        "cli::interactive::tests::notice_",
    ] {
        assert!(
            integration.contains(expected),
            "this contract must also run over verified TLS: {expected}"
        );
    }

    let socket = job_block(&workflow, "socket-integration");
    for expected in [
        "IGNATIUS_TEST_PG_SOCKET_URI=\"host='$IGNATIUS_SOCKET_DIR'",
        "cargo test --locked --test postgres_socket_integration --test guided_commands_contract -- --show-output 2>&1 |\n            scripts/refuse-skipped-tests.sh\n",
        "Start the socket fixture",
        "pg_isready -h 127.0.0.1",
    ] {
        assert!(
            socket.contains(expected),
            "the socket integration job is missing its live-endpoint wiring: {expected}"
        );
    }
    // Every test that asks for the socket is in that job. No other has one.
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for entry in fs::read_dir(tests).expect("tests") {
        let path = entry.expect("a test").path();
        let reads = path.extension().is_some_and(|kind| kind == "rs")
            && fs::read_to_string(&path)
                .expect("a test")
                .contains("std::env::var(\"IGNATIUS_TEST_PG_SOCKET_URI\")");
        let name = path.file_stem().expect("a name").to_string_lossy();
        assert!(
            !reads || name == "workflow_contract" || socket.contains(&format!("--test {name} ")),
            "{name} never meets a Unix socket"
        );
    }
}

/// The real step with a `cargo` that writes down what it is asked for. A file that is not
/// there never meets a server on a pull request, and nothing else would tell.
#[cfg(unix)]
#[test]
fn every_test_that_can_ask_for_a_server_is_in_the_postgresql_jobs() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ci = workflow_text(&root.join(".github/workflows/ci.yml"));
    let step = "Every database test over plain PostgreSQL and TLS";
    let script = step_script(&job_block(&ci, "integration"), step);
    let folder = tempfile::tempdir().expect("a folder");
    let cargo = folder.path().join("cargo");
    let body = "#!/bin/bash\nprintf '%s\\n' \"$@\" > \"$ASKED\"\necho successes:\necho \"$SAYS\"\n";
    fs::write(&cargo, body).expect("a stand-in");
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("executable");
    let path = std::env::var("PATH").expect("PATH");
    let run = |says: &str| {
        std::process::Command::new("bash")
            .args(["-c", &script])
            .current_dir(root)
            .env("PATH", format!("{}:{path}", folder.path().display()))
            .env("ASKED", folder.path().join("asked"))
            .env("SAYS", says)
            .env("IGNATIUS_PG_VERSION", "17")
            .output()
            .expect("run the step")
            .status
            .success()
    };
    assert!(run("test a ... ok"));
    for (says, passes) in [
        ("skipping: IGNATIUS_TEST_PG_URI is not set", false),
        ("skipping: IGNATIUS_TEST_PG_TLS_URI is not set", false),
        (
            "skipping: IGNATIUS_TEST_PG_PLPGSQL_CHECK_URI is not set",
            true,
        ),
        (
            "skipping: ssl_groups needs PostgreSQL 18, and this server is 170012.",
            true,
        ),
    ] {
        assert_eq!(run(says), passes, "{says}");
    }
    let asked = fs::read_to_string(folder.path().join("asked")).expect("the request");
    let asked: BTreeSet<_> = asked.lines().collect();
    for expected in ["--locked", "--lib", "--no-fail-fast", "--show-output"] {
        assert!(asked.contains(expected), "{asked:?}");
    }

    let reads = |path: &Path| {
        let text = fs::read_to_string(path).unwrap_or_default();
        text.contains("IGNATIUS_TEST_PG_URI") || text.contains("IGNATIUS_TEST_PG_TLS_URI")
    };
    let mut found = 0;
    let mut open = vec![root.join("tests")];
    while let Some(directory) = open.pop() {
        for entry in fs::read_dir(&directory).expect("tests") {
            let path = entry.expect("a test").path();
            if path.is_dir() {
                open.push(path);
            } else if reads(&path) {
                // A helper that reads it would hide the tests that use the helper.
                assert_eq!(directory, root.join("tests"), "{}", path.display());
                let name = path.file_stem().expect("a name").to_string_lossy();
                assert!(asked.contains(format!("--test={name}").as_str()), "{name}");
                found += 1;
            }
        }
    }
    assert!(found > 70, "{found}");
}

/// The real check behind the PostgreSQL jobs, given what cargo said.
#[cfg(unix)]
fn refuse_skipped_tests(said: &str, allowed: Option<&str>) -> (bool, String, String) {
    use std::io::Write as _;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/refuse-skipped-tests.sh");
    let mut child = std::process::Command::new("bash")
        .arg(script)
        .args(allowed)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run the check");
    let mut stdin = child.stdin.take().expect("stdin");
    stdin.write_all(said.as_bytes()).expect("the output");
    drop(stdin);
    let output = child.wait_with_output().expect("the check");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[cfg(unix)]
#[test]
fn a_test_that_skipped_for_want_of_a_server_fails_the_job() {
    let ran = "test a ... ok\n\nsuccesses:\n\n---- a stderr ----\n";
    let skipped = |why: &str| format!("{ran}skipping: {why}\n\nsuccesses:\n    a\n");
    let allowed = Some("IGNATIUS_TEST_PG_(SOCKET|POSTGIS)_URI");

    let (passed, stdout, _) = refuse_skipped_tests(ran, None);
    assert!(passed && stdout.starts_with(ran) && stdout.contains("No test skipped."));

    let missing = skipped("IGNATIUS_TEST_PG_URI is not set");
    for allowed in [None, allowed] {
        let (passed, stdout, stderr) = refuse_skipped_tests(&missing, allowed);
        assert!(!passed && stdout.starts_with(&missing), "{stdout}");
        assert!(
            stderr.contains("1 skipping: IGNATIUS_TEST_PG_URI is not set"),
            "{stderr}"
        );
    }

    let socket = skipped("IGNATIUS_TEST_PG_SOCKET_URI is not set");
    assert!(!refuse_skipped_tests(&socket, None).0);
    let (passed, stdout, _) = refuse_skipped_tests(&socket, allowed);
    assert!(passed && stdout.contains("1 skipping: IGNATIUS_TEST_PG_SOCKET_URI"));
    // One that is allowed does not hide one that is not.
    let (passed, _, stderr) = refuse_skipped_tests(&format!("{socket}{missing}"), allowed);
    assert!(!passed && !stderr.contains("SOCKET"), "{stderr}");

    // Without --show-output a skip cannot be seen.
    let (passed, _, stderr) = refuse_skipped_tests("test a ... ok\n", None);
    assert!(!passed && stderr.contains("--show-output"), "{stderr}");
}

/// The shell body of the shared action with a `docker` that fails `failures` times.
#[cfg(unix)]
fn pull_fixture(failures: usize) -> (std::process::Output, String, String) {
    use std::os::unix::fs::PermissionsExt as _;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let action =
        fs::read_to_string(root.join(".github/actions/select-postgres-fixture/action.yml"))
            .expect("read the action");
    let scripts = run_scripts(&action);
    let [(_, script)] = scripts.as_slice() else {
        panic!("the action has one script");
    };
    let folder = tempfile::tempdir().expect("a folder");
    let calls = folder.path().join("calls");
    let tool = |name: &str, body: &str| {
        let path = folder.path().join(name);
        fs::write(
            &path,
            format!("#!/bin/bash\necho \"{name} $*\" >> \"$CALLS\"\n{body}\n"),
        )
        .expect("a stand-in");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
    };
    tool(
        "docker",
        "[[ $(grep -c '^docker' \"$CALLS\") -gt $FAILURES ]]",
    );
    tool("sleep", "");
    let path = std::env::var("PATH").expect("PATH");
    let output = std::process::Command::new("bash")
        .args(["-c", script.trim_start_matches('|')])
        .env("PATH", format!("{}:{path}", folder.path().display()))
        .env("CALLS", &calls)
        .env("FAILURES", failures.to_string())
        .env("INPUT_MAJOR", "18")
        .env("GITHUB_WORKSPACE", root)
        .env("GITHUB_OUTPUT", folder.path().join("output"))
        .output()
        .expect("run the action");
    let read = |name: &str| fs::read_to_string(folder.path().join(name)).unwrap_or_default();
    (output, read("calls"), read("output"))
}

#[cfg(unix)]
#[test]
fn an_image_is_asked_for_three_times_before_a_job_gives_up() {
    let (output, calls, answer) = pull_fixture(0);
    assert!(output.status.success());
    let image = answer.trim().strip_prefix("image=").expect("an image");
    assert!(image.starts_with("docker.io/library/postgres@sha256:"));
    assert_eq!(calls, format!("docker pull --quiet {image}\n"));

    let (output, calls, answer) = pull_fixture(2);
    assert!(output.status.success());
    assert_eq!(answer.lines().count(), 1);
    assert_eq!(calls.matches("docker pull").count(), 3);
    assert_eq!(calls.matches("sleep").count(), 2);

    let (output, calls, answer) = pull_fixture(9);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(calls.matches("docker pull").count(), 3);
    assert!(answer.is_empty(), "a job must not go on without the image");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("in three attempts. Nothing was tested."),
        "{stderr}"
    );
}

#[test]
fn windows_archive_diagnostic_verifies_retained_bytes_before_execution() {
    let workflow = include_str!("../.github/workflows/windows-archive-runtime-diagnostic.yml");
    let events: Vec<_> = workflow
        .lines()
        .skip_while(|line| *line != "on:")
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .filter(|line| line.starts_with("  ") && !line.starts_with("    "))
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(events, ["workflow_dispatch:"]);

    let job = job_block(workflow, "runtime");
    // A candidate keeps the name of its first attempt when dropped jobs run again.
    assert!(job.contains("/actions/runs/$env:CANDIDATE_RUN\"\n"));
    assert!(job.contains("[int]$run.run_attempt -lt [int]$env:CANDIDATE_ATTEMPT"));
    let archive_verification = job
        .find("cargo --locked xtask release manifest verify")
        .expect("retained manifest and archive verification");
    let extraction = job.find("Expand-Archive").expect("verified extraction");
    let runtime = job
        .find("./scripts/release-runtime-windows.ps1")
        .expect("Windows runtime probe");
    assert!(archive_verification < extraction && extraction < runtime);
    let extracted_hash = job
        .find("$runtime.binary_sha256 -cne $binaryHash")
        .expect("exact executable binding for the renderer");
    let renderer = job
        .find("./tests/support/windows_conpty/Run-RendererCalibration.ps1")
        .expect("owned Windows Terminal probe");
    assert!(extraction < extracted_hash && extracted_hash < renderer);
    assert!(job.contains("inputs.probe == 'terminal-renderer-arm64' && 'windows-11-arm'"));
    assert!(workflow.contains("window_cursor_calibration:"));
    assert!(job.contains("$env:PROBE -cne 'terminal-renderer-arm64'"));
    assert!(job.contains("-WindowCursorCalibration:($env:WINDOW_CURSOR_CALIBRATION -ceq 'true')"));
    for name in [
        "baseline.bmp",
        "ignatius-active.bmp",
        "ignatius-restored.bmp",
    ] {
        assert!(job.contains(&format!("/work/{name}")));
    }
    for phase in 0..5 {
        assert!(job.contains(&format!("/work/cursor-phase-{phase}.bmp")));
    }
    assert!(!job.contains("/work/cursor-phase-*.bmp"));
    assert!(!job.contains("/work/**"));
}

#[test]
fn windows_conpty_diagnostic_preserves_native_assertions_and_evidence_scope() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workflow = workflow_text(&root.join(".github/workflows/windows-conpty-diagnostic.yml"));
    let triggers = workflow.split("permissions:").next().unwrap();
    assert!(triggers.contains("workflow_dispatch:"));
    assert!(!triggers.contains("pull_request:") && !triggers.contains("push:"));
    assert!(!workflow.contains("continue-on-error:"));
    let ci = workflow_text(&root.join(".github/workflows/ci.yml"));
    assert!(!ci.contains("RunReviewedCapabilityControls"));
    assert!(triggers.contains("default: native-controls"));
    let desktop = job_block(&workflow, "renderer-desktop");
    assert!(desktop.contains("if: inputs.probe == 'renderer-desktop'"));
    assert!(desktop.contains("tests/support/windows_conpty/Test-Desktop.ps1"));
    assert!(desktop.contains("$facts.status -cne 'available'"));
    let renderer = job_block(&workflow, "renderer-cursor");
    assert!(renderer.contains("if: inputs.probe == 'renderer-cursor'"));
    assert!(renderer.contains("tests/support/windows_conpty/Run-RendererCalibration.ps1"));
    for phase in 0..6 {
        assert!(renderer.contains(&format!("/work/phase-{phase}.bmp")));
    }
    assert!(!renderer.contains("/work/**"));
    let guard = job_block(&workflow, "renderer-guard");
    let guard_build = guard
        .find("tests/support/windows_conpty/Build.ps1")
        .unwrap();
    let guard_controls = guard.find("-RunReviewedPrerequisiteControls").unwrap();
    let guard_renderer = guard.find("-GuardBuildManifest").unwrap();
    assert!(guard_build < guard_controls && guard_controls < guard_renderer);
    assert!(
        guard.contains("'renderer-guard-admission'") && guard.contains("'renderer-guard-matrix'")
    );
    assert!(guard.contains("/work/guard-*/guard-restored.bmp"));
    assert!(!guard.contains("/work/**"));
    let platform = job_block(&workflow, "diagnostic");
    assert!(platform.contains("if: inputs.probe == 'native-controls' || inputs.probe == ''"));
    assert!(platform.contains("runs-on: windows-latest"));
    let native = platform
        .split("- name: Windows ConPTY capability and ownership controls")
        .nth(1)
        .expect("Windows diagnostic must execute the real ConPTY capability/ownership controls")
        .split("- name:")
        .next()
        .unwrap();
    for required in [
        "shell: pwsh",
        "Launch-VsDevShell.ps1",
        "-SkipAutomaticLocation",
        "tests/support/windows_conpty/Build.ps1",
        "-ExpectedRevision $env:GITHUB_SHA",
        "tests/support/windows_conpty/Run-Controls.ps1",
        "-RunReviewedCursorDiagnostic",
        "-RunReviewedCapabilityControls",
        "$env:RUNNER_TEMP",
    ] {
        assert!(
            native.contains(required),
            "missing native ConPTY CI boundary: {required}"
        );
    }
    assert!(
        native.find("-RunReviewedCursorDiagnostic").unwrap()
            < native.find("-RunReviewedCapabilityControls").unwrap(),
        "cursor calibration must run before the preserved failing capability gate"
    );
    let evidence = platform
        .split("- name: Retain bounded Windows ConPTY evidence")
        .nth(1)
        .expect("native Windows observations need retained source-bound evidence")
        .split("- name:")
        .next()
        .unwrap();
    for required in [
        "always() && steps.windows-conpty.outcome",
        "steps.windows-conpty.outcome != 'skipped'",
        "/build/build-manifest.json",
        "/build/prebuild-inputs.json",
        "/runtime/summary.json",
        "/runtime/capture-manifest.json",
        "/runtime/*/controller.json",
        "/runtime/*/translated.bin",
        "/cursor-runtime/summary.json",
        "/cursor-runtime/capture-manifest.json",
        "/cursor-runtime/cursor-routing/controller.json",
        "/cursor-runtime/cursor-routing/supervisor.stdout.bin",
        "/cursor-runtime/cursor-routing/supervisor.stderr.bin",
        "/cursor-runtime/cursor-routing/translated.bin",
        "retention-days: 7",
    ] {
        assert!(
            evidence.contains(required),
            "missing bounded ConPTY evidence: {required}"
        );
    }
    for broad in [
        "/build/**",
        "/target/**",
        "/runtime/**",
        "/cursor-runtime/**",
        "*.exe",
        "*.rlib",
        "*.obj",
    ] {
        assert!(
            !evidence.contains(broad),
            "ConPTY evidence must not upload {broad}"
        );
    }
}

#[test]
fn shared_ci_uses_reviewed_immutable_postgresql_fixtures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workflow = workflow_text(&root.join(".github/workflows/ci.yml"));
    let selector =
        fs::read_to_string(root.join(".github/actions/select-postgres-fixture/action.yml"))
            .expect("read PostgreSQL fixture selector");
    let resolver = fs::read_to_string(root.join("docker/postgres-image.sh"))
        .expect("read PostgreSQL fixture resolver");
    let images = fs::read_to_string(root.join("docker/postgres-images.env"))
        .expect("read PostgreSQL fixture digest map");

    for expected in [
        "postgres-fixture-drift:\n    name: Reviewed PostgreSQL fixture drift",
        "      check_postgres_fixture_drift:\n        description:",
        "        type: boolean\n        default: false",
        "if: github.event_name == 'schedule' || (github.event_name == 'workflow_dispatch' && inputs.check_postgres_fixture_drift)",
        "docker buildx imagetools inspect --format \"{{.Manifest.Digest}}\"",
        "review and update docker/postgres-images.env",
    ] {
        assert!(
            workflow.contains(expected),
            "shared CI is missing its PostgreSQL fixture drift contract: {expected}"
        );
    }
    assert_eq!(
        workflow
            .matches("uses: ./.github/actions/select-postgres-fixture")
            .count(),
        2,
        "both TCP/TLS and socket fixtures must use the immutable selector"
    );
    assert!(
        !workflow.contains("postgres:18-alpine"),
        "the socket job must not retain a mutable PostgreSQL tag"
    );
    for expected in [
        "case \"$INPUT_MAJOR\" in",
        "14|15|16|17|18)",
        "docker/postgres-image.sh\" \"$INPUT_MAJOR\"",
    ] {
        assert!(
            selector.contains(expected),
            "PostgreSQL fixture selector is missing its safety contract: {expected}"
        );
    }
    for expected in [
        "awk -F= -v key=\"$key\"",
        "expected one fixture image entry",
        "^docker\\.io/library/postgres@sha256:[0-9a-f]{64}$",
    ] {
        assert!(
            resolver.contains(expected),
            "PostgreSQL fixture resolver is missing its safety contract: {expected}"
        );
    }
    assert!(
        !resolver.contains("source "),
        "PostgreSQL fixture map must be parsed as data, not sourced as shell"
    );

    let mut majors = BTreeSet::new();
    for line in images
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
    {
        let (name, image) = line
            .split_once('=')
            .unwrap_or_else(|| panic!("invalid PostgreSQL fixture entry: {line}"));
        let major = name
            .strip_prefix("IGNATIUS_POSTGRES_IMAGE_")
            .unwrap_or_else(|| panic!("unexpected PostgreSQL fixture variable: {name}"));
        assert!(
            ["14", "15", "16", "17", "18"].contains(&major),
            "unsupported PostgreSQL fixture major: {major}"
        );
        assert!(
            image.starts_with("docker.io/library/postgres@sha256:")
                && image.len() == "docker.io/library/postgres@sha256:".len() + 64
                && image
                    .strip_prefix("docker.io/library/postgres@sha256:")
                    .expect("digest prefix")
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit()),
            "PostgreSQL {major} must use one full immutable image digest, found {image}"
        );
        assert!(
            majors.insert(major),
            "duplicate PostgreSQL fixture major: {major}"
        );
    }
    assert_eq!(
        majors,
        BTreeSet::from(["14", "15", "16", "17", "18"]),
        "fixture map must cover exactly the supported PostgreSQL majors"
    );
}

/// Execute the checked-in shell body, with registry reads replaced by a local
/// fake. The real reviewed-map resolver still runs against an isolated copy.
#[cfg(unix)]
fn fixture_drift_run(scenario: &str) -> (std::process::Output, String, Vec<String>) {
    use std::os::unix::fs::PermissionsExt;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workflow = workflow_text(&root.join(".github/workflows/ci.yml"));
    let job = job_block(&workflow, "postgres-fixture-drift");
    let lines: Vec<_> = job.lines().collect();
    let blocks: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == "        run: |")
        .map(|(index, _)| index)
        .collect();
    assert_eq!(
        blocks.len(),
        1,
        "the drift check has one literal shell body"
    );
    let script = lines[blocks[0] + 1..]
        .iter()
        .take_while(|line| line.trim().is_empty() || line.starts_with("          "))
        .map(|line| line.strip_prefix("          ").unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!script.is_empty(), "the real drift shell must execute");

    let isolated = tempfile::tempdir().expect("isolated fixture drift test");
    let docker_dir = isolated.path().join("docker");
    let bin = isolated.path().join("bin");
    fs::create_dir(&docker_dir).expect("isolated resolver directory");
    fs::create_dir(&bin).expect("fake registry client directory");
    let resolver = docker_dir.join("postgres-image.sh");
    fs::copy(root.join("docker/postgres-image.sh"), &resolver).expect("copy real resolver");
    fs::set_permissions(&resolver, fs::Permissions::from_mode(0o755)).expect("executable resolver");

    let map = fs::read_to_string(root.join("docker/postgres-images.env")).expect("reviewed map");
    let mut command = std::process::Command::new("bash");
    for line in map
        .lines()
        .filter(|line| line.starts_with("IGNATIUS_POSTGRES_IMAGE_"))
    {
        let (name, image) = line.split_once('=').expect("reviewed image assignment");
        let major = name
            .strip_prefix("IGNATIUS_POSTGRES_IMAGE_")
            .expect("major");
        let (_, digest) = image.rsplit_once('@').expect("immutable reviewed digest");
        command.env(format!("EXPECTED_{major}"), digest);
    }
    let map = if scenario == "resolver-failure" {
        map.lines()
            .filter(|line| !line.starts_with("IGNATIUS_POSTGRES_IMAGE_15="))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        map
    };
    fs::write(docker_dir.join("postgres-images.env"), map).expect("isolated reviewed map");

    let fake = bin.join("docker");
    fs::write(&fake, r#"#!/bin/bash
set -euo pipefail
if [[ "$#" -ne 6 || "$1" != buildx || "$2" != imagetools || "$3" != inspect || "$4" != --format || "$5" != '{{.Manifest.Digest}}' ]]; then
  echo 'unexpected registry-client invocation' >&2
  exit 97
fi
printf '%s\n' "$6" >> "$MOCK_INSPECTIONS"
major="${6#postgres:}"
major="${major%-alpine}"
case "$MOCK_SCENARIO:$major" in
  drift:14|drift:18)
    printf 'sha256:%064d\n' 0
    ;;
  inspection-failure:15)
    echo 'synthetic registry inspection failure' >&2
    exit 1
    ;;
  malformed:16)
    printf 'UNTRUSTED | registry response\n| injected row |\n'
    ;;
  *)
    key="EXPECTED_$major"
    printf '%s\n' "${!key}"
    ;;
esac
"#).expect("fake registry client");
    fs::set_permissions(fake, fs::Permissions::from_mode(0o755)).expect("executable fake client");
    let summary_path = isolated.path().join("summary.md");
    let inspections_path = isolated.path().join("inspections.txt");
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").expect("system executable path"),
    )))
    .expect("fake-client-first executable path");
    let output = command
        .current_dir(isolated.path())
        .args(["-c", &script])
        .env("PATH", path)
        .env("GITHUB_STEP_SUMMARY", &summary_path)
        .env("MOCK_INSPECTIONS", &inspections_path)
        .env("MOCK_SCENARIO", scenario)
        .output()
        .expect("run real drift shell without Docker or network");
    let summary = fs::read_to_string(summary_path).expect("workflow summary");
    let inspections = fs::read_to_string(inspections_path)
        .expect("fake registry invocation log")
        .lines()
        .map(str::to_owned)
        .collect();
    (output, summary, inspections)
}

#[cfg(unix)]
fn assert_every_fixture_major_is_reported(summary: &str) {
    for major in 14..=18 {
        assert_eq!(
            summary
                .lines()
                .filter(|line| line.starts_with(&format!("| {major} |")))
                .count(),
            1,
            "PostgreSQL {major} must have exactly one summary row: {summary}"
        );
    }
}

#[cfg(unix)]
#[test]
fn fixture_drift_reports_every_matching_major_and_succeeds() {
    let (output, summary, inspections) = fixture_drift_run("matching");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_every_fixture_major_is_reported(&summary);
    assert_eq!(
        inspections,
        [
            "postgres:14-alpine",
            "postgres:15-alpine",
            "postgres:16-alpine",
            "postgres:17-alpine",
            "postgres:18-alpine"
        ]
    );
}

#[cfg(unix)]
#[test]
fn fixture_drift_warns_about_moved_images_and_stays_green() {
    let (output, summary, inspections) = fixture_drift_run("drift");
    // A newer image is no fault here. A run that is red each week for it hides the
    // advisory that is one.
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_every_fixture_major_is_reported(&summary);
    assert_eq!(inspections.len(), 5);
    let stdout = String::from_utf8_lossy(&output.stdout);
    // GitHub reads an annotation only at the start of a line.
    let warned: Vec<_> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("::warning file=docker/postgres-images.env,"))
        .filter_map(|line| line.split_once("::"))
        .map(|(title, _)| title)
        .collect();
    assert_eq!(
        warned,
        [
            "title=PostgreSQL 14 image moved",
            "title=PostgreSQL 18 image moved"
        ]
    );
    let moved: Vec<_> = summary
        .lines()
        .filter(|line| line.contains("**moved**"))
        .map(|line| &line[..5])
        .collect();
    assert_eq!(moved, ["| 14 ", "| 18 "]);
}

#[cfg(unix)]
#[test]
fn fixture_drift_reports_an_inspection_failure_without_hiding_later_majors() {
    let (output, summary, inspections) = fixture_drift_run("inspection-failure");
    assert!(!output.status.success());
    assert_every_fixture_major_is_reported(&summary);
    assert_eq!(
        inspections,
        [
            "postgres:14-alpine",
            "postgres:15-alpine",
            "postgres:16-alpine",
            "postgres:17-alpine",
            "postgres:18-alpine"
        ]
    );
    assert!(summary.contains("inspection failed"));
}

#[cfg(unix)]
#[test]
fn fixture_drift_rejects_malformed_registry_output_without_injecting_summary_rows() {
    let (output, summary, inspections) = fixture_drift_run("malformed");
    assert!(!output.status.success());
    assert_every_fixture_major_is_reported(&summary);
    assert_eq!(inspections.len(), 5);
    assert!(summary.contains("invalid digest"));
    assert!(!summary.contains("UNTRUSTED"));
    assert!(!summary.contains("injected row"));
}

#[cfg(unix)]
#[test]
fn fixture_drift_reports_a_resolver_failure_and_continues_other_majors() {
    let (output, summary, inspections) = fixture_drift_run("resolver-failure");
    assert!(!output.status.success());
    assert_every_fixture_major_is_reported(&summary);
    assert_eq!(
        inspections,
        [
            "postgres:14-alpine",
            "postgres:16-alpine",
            "postgres:17-alpine",
            "postgres:18-alpine"
        ]
    );
    assert!(summary.contains("resolver failed"));
}

#[cfg(unix)]
#[test]
fn socket_readiness_waits_for_final_tcp_server_after_temporary_socket_start() {
    let previous = socket_readiness::run("eventually-ready", true);
    assert!(previous.output.status.success());
    assert_eq!(previous.events, ["start", "probe:/var/run/postgresql"]);
    assert!(previous.sleeps.is_empty());

    let current = socket_readiness::run("eventually-ready", false);
    assert!(
        current.output.status.success(),
        "{}",
        String::from_utf8_lossy(&current.output.stderr)
    );
    assert_eq!(
        current.events,
        [
            "start",
            "probe:127.0.0.1",
            "probe:127.0.0.1",
            "probe:127.0.0.1"
        ],
        "initialization's socket listener must not satisfy final-server readiness"
    );
    assert_eq!(current.sleeps, ["1", "1"]);
    let stdout = String::from_utf8_lossy(&current.output.stdout);
    assert!(stdout.contains("socket fixture ready on attempt 3"));
    assert!(!stdout.contains("synthetic socket fixture diagnostic"));
    assert_eq!(current.published_env.lines().count(), 2);
    assert!(current.published_env.contains("IGNATIUS_SOCKET_DIR="));
    assert!(
        current
            .published_env
            .contains("IGNATIUS_SOCKET_CONTAINER=ignatius-postgres-socket-123-1")
    );
}

#[cfg(unix)]
#[test]
fn socket_readiness_fails_after_all_60_tcp_attempts_with_diagnostics() {
    let previous = socket_readiness::run("never-ready", true);
    assert!(previous.output.status.success());
    assert_eq!(previous.events, ["start", "probe:/var/run/postgresql"]);

    let current = socket_readiness::run("never-ready", false);
    assert_eq!(
        current.output.status.code(),
        Some(1),
        "a temporary socket must not hide a final server that never starts"
    );
    assert_eq!(current.events.first().map(String::as_str), Some("start"));
    assert_eq!(current.events.last().map(String::as_str), Some("logs"));
    assert_eq!(current.events.len(), 62);
    assert!(
        current.events[1..61]
            .iter()
            .all(|event| event == "probe:127.0.0.1")
    );
    assert_eq!(current.sleeps.len(), 60);
    assert!(current.sleeps.iter().all(|delay| delay == "1"));
    let stdout = String::from_utf8_lossy(&current.output.stdout);
    assert!(stdout.contains("synthetic socket fixture diagnostic"));
    assert!(!stdout.contains("socket fixture ready on attempt"));
    assert!(
        String::from_utf8_lossy(&current.output.stderr)
            .contains("PostgreSQL socket fixture was not ready after 60 attempts")
    );
}

#[test]
fn security_tools_have_a_reproducible_bootstrap_and_no_network_at_scan_time() {
    let workflow =
        workflow_text(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/ci.yml"));

    for forbidden in [
        "EmbarkStudios/cargo-deny-action@",
        "gitleaks/gitleaks-action@",
    ] {
        assert!(
            !workflow.contains(forbidden),
            "shared CI must not delegate scanner installation to an opaque action: {forbidden}"
        );
    }
    for expected in [
        "cargo install --locked --version 0.20.2 --root \"$install_root\" cargo-deny",
        "Cargo verifies the crates.io package checksum",
        "cargo-deny 0.20.2",
        "python3 scripts/check-driver-registry-advisories.py \"$RUNNER_TEMP/cargo-deny/bin/cargo-deny\"",
        "ghcr.io/gitleaks/gitleaks:v8.30.0@sha256:691af3c7c5a48b16f187ce3446d5f194838f91238f27270ed36eef6359a574d9",
        "git --no-banner --redact --log-opts=--all",
    ] {
        assert!(
            workflow.contains(expected),
            "shared CI is missing its reproducible security-tool contract: {expected}"
        );
    }
    assert!(
        workflow.matches("docker run --rm --network none").count() >= 2,
        "both repository and release-evidence secret scans must run without network access"
    );

    let history_scan = job_block(&workflow, "secret-scan");
    for expected in [
        "fetch-depth: 0",
        "--volume \"$GITHUB_WORKSPACE:/repo:ro\"",
        "--workdir /repo",
        "docker run --rm --network none",
        "git --no-banner --redact --log-opts=--all",
    ] {
        assert!(
            history_scan.contains(expected),
            "the repository history scan is missing its complete-history contract: {expected}"
        );
    }
}

#[test]
fn workflow_toolchains_follow_the_two_project_authorities() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let current =
        quoted_toml_assignment(&root.join("rust-toolchain.toml"), "[toolchain]", "channel");
    let minimum = exact_rust_release(&quoted_toml_assignment(
        &root.join("Cargo.toml"),
        "[package]",
        "rust-version",
    ));
    assert_ne!(
        current, minimum,
        "the current toolchain and MSRV should remain separate contracts"
    );

    let mut current_declarations = 0;
    let mut minimum_declarations = 0;
    for path in workflow_paths() {
        let workflow = workflow_text(&path);
        for (index, line) in workflow.lines().enumerate() {
            let Some(value) = line.trim().strip_prefix("toolchain: ") else {
                continue;
            };
            let value = value.trim_matches('"');
            if value == current {
                current_declarations += 1;
            } else if value == minimum {
                minimum_declarations += 1;
            } else {
                panic!(
                    "{}:{} installs Rust {value}, outside current {current} and MSRV {minimum}",
                    path.display(),
                    index + 1
                );
            }
        }
    }

    assert!(
        current_declarations > 0,
        "no workflow installs the rust-toolchain.toml channel {current}"
    );
    assert_eq!(
        minimum_declarations, 1,
        "CI must have one explicit installation of the Cargo.toml MSRV {minimum}"
    );

    let ci = workflow_text(&root.join(".github/workflows/ci.yml"));
    assert!(
        ci.contains(&format!(
            "cargo +{minimum} check --locked --workspace --all-targets --all-features"
        )),
        "the MSRV job must invoke Cargo with +{minimum} so rust-toolchain.toml cannot override it"
    );
}

#[test]
fn production_src_keeps_unit_tests_in_sidecar_files() {
    fn collect_production_files(directory: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        {
            let path = entry
                .unwrap_or_else(|error| panic!("read entry in {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                if path.file_name().and_then(|name| name.to_str()) == Some("tests") {
                    continue;
                }
                collect_production_files(&path, out);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs")
                && path.file_name().and_then(|name| name.to_str()) != Some("tests.rs")
            {
                out.push(path);
            }
        }
    }

    fn line_has_inline_mod_tests(line: &str) -> bool {
        let code = line.split("//").next().unwrap_or("");
        let bytes = code.as_bytes();
        let mut offset = 0;

        while let Some(found) = code[offset..].find("mod") {
            let idx = offset + found;
            let boundary_before =
                idx == 0 || (!bytes[idx - 1].is_ascii_alphanumeric() && bytes[idx - 1] != b'_');
            if boundary_before {
                let after_mod = &code[idx + "mod".len()..];
                let trimmed = after_mod.trim_start();
                if trimmed.len() < after_mod.len()
                    && let Some(after_tests) = trimmed.strip_prefix("tests")
                    && after_tests.trim_start().starts_with('{')
                {
                    return true;
                }
            }
            offset = idx + "mod".len();
        }
        false
    }

    let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_production_files(&src_root, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "expected production Rust source files under {}",
        src_root.display()
    );

    for path in files {
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        for (index, line) in source.lines().enumerate() {
            assert!(
                !line_has_inline_mod_tests(line),
                "{}:{} declares an inline `mod tests {{` block; move unit tests into a sidecar tests.rs so CodeQL excludes test code",
                path.display(),
                index + 1
            );
        }
    }
}

#[test]
fn agents_and_claude_instructions_stay_byte_identical() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let agents = fs::read(root.join("AGENTS.md")).expect("read AGENTS.md");
    let claude = fs::read(root.join("CLAUDE.md")).expect("read CLAUDE.md");
    assert!(!agents.is_empty(), "AGENTS.md must not be empty");
    assert_eq!(
        agents, claude,
        "AGENTS.md and CLAUDE.md must remain byte-for-byte identical"
    );
}

#[test]
fn xtask_security_uses_ci_digests_not_hardcoded_duplicates() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let security =
        fs::read_to_string(root.join("xtask/src/security.rs")).expect("read xtask/src/security.rs");
    let ci = fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .expect("read .github/workflows/ci.yml");

    assert!(
        security.contains(".github")
            && security.contains("workflows")
            && security.contains("ci.yml"),
        "xtask/src/security.rs must read container pins from .github/workflows/ci.yml"
    );
    assert!(
        !security.contains("@sha256:"),
        "xtask/src/security.rs must parse digests from ci.yml instead of containing hardcoded `@sha256:` strings"
    );

    for repo in [
        "docker.io/rhysd/actionlint",
        "ghcr.io/zizmorcore/zizmor",
        "ghcr.io/gitleaks/gitleaks",
    ] {
        let mut found_digest = false;
        for line in ci
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
        {
            for raw in line.split_whitespace() {
                let token = raw.trim_matches(|c: char| matches!(c, '"' | '\'' | '\\'));
                if !token.contains(repo) {
                    continue;
                }
                if let Some((_, digest)) = token.split_once("@sha256:") {
                    found_digest = true;
                    assert!(
                        !security.contains(digest),
                        "xtask/src/security.rs duplicates digest {digest} for {repo} from ci.yml"
                    );
                }
            }
        }
        assert!(found_digest, "expected pinned digest for {repo} in ci.yml");
    }
}
