//! QA contract: the job that can sign meets no byte that the job before it did not
//! check, and nothing that is published passes through a cache.
//!
//! Signing for real writes to a public log. So the three jobs of `release-sign.yml` run
//! here from the file itself, as a runner would: its steps, its expressions, its job
//! outputs, its artifacts, and stand-ins only for the actions, `gh`, `cosign` and
//! `cargo`. What they sign is recorded, and most tests ask that this is nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
        .replace("\r\n", "\n")
}

const RELEASE_WORKFLOWS: [&str; 3] = ["release.yml", "release-sign.yml", "release-publish.yml"];

fn workflow(name: &str) -> String {
    read(&format!(".github/workflows/{name}"))
}

/// The jobs of a workflow, by name and in their order, with their text.
fn jobs(workflow: &str) -> Vec<(String, String)> {
    let (_, body) = workflow.split_once("\njobs:\n").expect("jobs");
    let mut jobs: Vec<(String, String)> = Vec::new();
    for line in body.lines() {
        let name = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with([' ', '#']))
            .and_then(|rest| rest.strip_suffix(':'));
        if let Some(name) = name {
            jobs.push((name.to_owned(), String::new()));
        } else if let Some((_, text)) = jobs.last_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    jobs
}

/// The `key: value` lines below one `owner:` that stands at this indentation.
fn entries(text: &str, indentation: usize, owner: &str) -> Vec<(String, String)> {
    let own = " ".repeat(indentation);
    let heading = format!("{own}{owner}:");
    text.lines()
        .skip_while(|line| *line != heading)
        .skip(1)
        .take_while(|line| line.starts_with(&format!("{own}  ")))
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(|line| {
            let (key, value) = line.trim().split_once(": ").expect("one value");
            (key.to_owned(), value.trim_matches('"').to_owned())
        })
        .collect()
}

fn steps(job: &str) -> Vec<String> {
    let (_, steps) = job.split_once("\n    steps:\n").expect("steps");
    format!("\n{steps}")
        .split("\n      - ")
        .skip(1)
        .map(|step| format!("        {step}\n"))
        .collect()
}

fn value<'a>(step: &'a str, key: &str) -> Option<&'a str> {
    let key = format!("        {key}: ");
    step.lines().find_map(|line| line.strip_prefix(&key))
}

/// The action that a step uses, without its version.
fn action(step: &str) -> Option<&str> {
    value(step, "uses")?.split('@').next()
}

/// An action can cache without the word standing in the workflow, as `setup-go` does by
/// default. These were read at their pinned commits: none of them restores a cache, nor
/// does the one action that `attest-build-provenance` calls.
#[test]
fn every_action_near_a_release_is_one_that_was_read_and_restores_nothing() {
    let known = BTreeSet::from([
        "./.github/actions/select-postgres-fixture",
        "actions/attest-build-provenance",
        "actions/checkout",
        "actions/download-artifact",
        "actions/upload-artifact",
        "dtolnay/rust-toolchain",
        "sigstore/cosign-installer",
    ]);
    let mut used = BTreeSet::new();
    let mut texts: Vec<String> = RELEASE_WORKFLOWS.map(workflow).into();
    texts.push(read(".github/actions/select-postgres-fixture/action.yml"));
    for text in &texts {
        used.extend(
            text.lines()
                .filter_map(|line| line.trim_start_matches([' ', '-']).strip_prefix("uses: "))
                .filter_map(|action| action.split('@').next()),
        );
    }
    assert_eq!(used, known);
}

/// What each job of the signing workflow uses, and the scope that this asks for by the
/// action's own documentation. One scope less stops a tag that cannot be moved, and one
/// more is a gift to whatever gets into the job.
#[test]
fn every_signing_job_has_the_scopes_that_its_steps_ask_for_and_no_other() {
    let text = workflow("release-sign.yml");
    assert!(text.contains("\npermissions: {}\n"));
    for (name, job) in jobs(&text) {
        let mut needed = BTreeMap::new();
        for step in steps(&job) {
            match action(&step) {
                Some("actions/checkout") => {
                    needed.insert("contents", "read");
                }
                // Another run's artifacts need the scope. This run's own do not.
                Some("actions/download-artifact") if step.contains("          run-id: ") => {
                    assert!(step.contains("github-token: ${{ github.token }}"));
                    needed.insert("actions", "read");
                }
                Some("actions/attest-build-provenance") => {
                    needed.insert("attestations", "write");
                    needed.insert("id-token", "write");
                }
                _ => {}
            }
            if step.contains("gh api \"repos/${GITHUB_REPOSITORY}/actions/runs/") {
                needed.insert("actions", "read");
            }
            if step.contains("cosign sign-blob") {
                needed.insert("id-token", "write");
            }
        }
        let granted = entries(&format!("\n{job}"), 4, "permissions");
        let granted: BTreeMap<&str, &str> = granted
            .iter()
            .map(|(scope, access)| (scope.as_str(), access.as_str()))
            .collect();
        assert_eq!(granted, needed, "{name}");
    }
}

/// GitHub refuses a dispatch with an input that the workflow does not have, or without
/// one that it requires. The commands in the documents are typed on release day.
#[test]
fn every_documented_dispatch_names_the_inputs_that_the_workflow_has() {
    let mut seen = BTreeSet::new();
    let guide = read("docs/operations/release.md");
    for name in RELEASE_WORKFLOWS {
        let text = workflow(name);
        let (triggers, _) = text.split_once("\njobs:\n").expect("jobs");
        let (_, triggers) = triggers
            .split_once("\n  workflow_dispatch:")
            .expect("started by hand");
        let inputs: BTreeSet<&str> = triggers
            .lines()
            .take_while(|line| line.is_empty() || line.starts_with("    "))
            .filter_map(|line| line.strip_prefix("      ")?.strip_suffix(':'))
            .filter(|input| !input.starts_with(' '))
            .collect();
        for command in guide.split(&format!("gh workflow run {name} ")).skip(1) {
            let mut words = Vec::new();
            for line in command.lines() {
                words.extend(line.split_whitespace().filter(|word| *word != "\\"));
                if !line.ends_with('\\') {
                    break;
                }
            }
            assert_eq!(words[0], "--ref", "{name} has to say where it runs");
            let given: BTreeSet<&str> = words
                .windows(2)
                .filter(|pair| pair[0] == "-f")
                .map(|pair| pair[1].split_once('=').expect("a value").0)
                .collect();
            assert_eq!(given, inputs, "{name}");
            seen.insert(name);
        }
        assert_eq!(inputs.is_empty(), name == "release.yml", "{inputs:?}");
    }
    assert!(seen.contains("release-sign.yml") && seen.contains("release-publish.yml"));
}

// Linux only, like the jobs. Their scripts need its `sha256sum` and its Bash, and a Mac
// without GitHub's additions has others.
#[cfg(target_os = "linux")]
#[path = "support/own_repository.rs"]
mod own_repository;

#[cfg(target_os = "linux")]
mod runner {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};

    use super::own_repository::command;
    use super::{action, entries, jobs, steps, value, workflow};

    // The runs of a version that was published, so that the result can be compared.
    const EVIDENCE: &str = "release-evidence/runs/0.1.0-rc.2/52169787512-1";
    const CANDIDATE: &str = "52169787512";
    const SIGNING: &str = "52176593485";
    const REVISION: &str = "e002ecac99e4e590500cd4e81b912f8b77e47af6";
    const TAG: &str = "v0.1.0-rc.2";
    const AGGREGATE: &str = "release-candidate-aggregate-52169787512-1";
    const RECEIPT: &str = "release-reproducibility-52169787512-1";
    const TRUST: &str = "release-trust-bundle-52169787512-1";
    const DARWIN: &str = "ignatius-0.1.0-rc.2-aarch64-apple-darwin.tar.gz";
    const LINUX: &str = "ignatius-0.1.0-rc.2-x86_64-unknown-linux-gnu.tar.gz";
    const WINDOWS: &str = "ignatius-0.1.0-rc.2-x86_64-pc-windows-msvc.zip";
    const TARGETS: [(&str, &str); 3] = [
        ("aarch64-apple-darwin", DARWIN),
        ("x86_64-pc-windows-msvc", WINDOWS),
        ("x86_64-unknown-linux-gnu", LINUX),
    ];

    const GH: &str = r#"#!/bin/sh
case "$1 $2" in
  "api repos/"*) exec cat "$WORLD/runs/${2##*/}" ;;
  "attestation verify") ;;
  *) echo "unexpected: gh $*" >&2; exit 9 ;;
esac
file=$3
shift 3
while [ $# -gt 0 ]; do
  case "$1" in
    --bundle) bundle=$2 ;;
    --source-ref) ref=$2 ;;
    --source-digest) commit=$2 ;;
    --repo) repo=$2 ;;
    --signer-workflow) signer=$2 ;;
  esac
  shift 2
done
[ "$signer" = "$repo/.github/workflows/release-sign.yml" ] || exit 1
sum=$(sha256sum < "$file" | cut -c 1-64)
[ "$(cat "$bundle")" = "attested $sum $ref $commit" ] || { echo "not attested: $file" >&2; exit 1; }
"#;

    const COSIGN: &str = r#"#!/bin/sh
verb=$1
[ "$verb" = version ] && exit 0
shift
while [ $# -gt 1 ]; do
  case "$1" in
    --yes) shift; continue ;;
    --bundle) bundle=$2 ;;
    --certificate-identity) identity=$2 ;;
  esac
  shift 2
done
sum=$(sha256sum < "$1" | cut -c 1-64) || exit 1
case "$verb" in
  sign-blob)
    [ ! -e "$WORLD/outage" ] || { echo "no certificate" >&2; exit 1; }
    echo "$sum ${1##*/}" >> "$WORLD/signed"
    echo "signed $sum https://github.com/$GITHUB_REPOSITORY/.github/workflows/release-sign.yml@$GITHUB_REF" > "$bundle" ;;
  verify-blob)
    [ "$(cat "$bundle")" = "signed $sum $identity" ] || { echo "not signed: $1" >&2; exit 1; } ;;
  *) exit 9 ;;
esac
"#;

    // As lenient as it can be: what the workflow itself does not catch, passes.
    const CARGO: &str = r#"#!/bin/sh
case "$*" in
  "--locked xtask release manifest verify "*) exit 0 ;;
  "--locked xtask release sbom candidate bind "*) exit 0 ;;
  "--locked xtask release trust verify --manifest-dir="*" --bundle-dir="*) ;;
  *) echo "unexpected: cargo $*" >&2; exit 9 ;;
esac
manifest=${6#--manifest-dir=}
bundle=${7#--bundle-dir=}
[ -s "$manifest/release-manifest.json" ] || exit 1
while read -r sum name; do
  for kind in sigstore.json intoto.jsonl; do
    grep -F "$sum" "$bundle/$name.$kind" > /dev/null || { echo "unbound: $name" >&2; exit 1; }
  done
done < "$manifest/SHA256SUMS"
"#;

    type Outputs = BTreeMap<String, String>;

    struct World {
        dir: tempfile::TempDir,
        attempt: u32,
        /// How each job of this attempt ended, and what it handed on.
        ended: BTreeMap<String, Option<Outputs>>,
    }

    fn sha256(path: &Path) -> String {
        let output = command("sha256sum").arg(path).output().expect("sha256sum");
        assert!(output.status.success(), "{}", path.display());
        String::from_utf8_lossy(&output.stdout)[..64].to_owned()
    }

    fn copy(from: &Path, to: &Path) {
        if from.is_dir() {
            fs::create_dir_all(to).expect("folder");
            for entry in fs::read_dir(from).expect("folder") {
                let entry = entry.expect("entry");
                copy(&entry.path(), &to.join(entry.file_name()));
            }
        } else {
            fs::copy(from, to).expect("copy");
        }
    }

    fn files_below(folder: &Path) -> BTreeSet<String> {
        fs::read_dir(folder)
            .expect("folder")
            .map(|entry| entry.expect("entry").file_name())
            .map(|name| name.into_string().expect("UTF-8"))
            .collect()
    }

    fn run_json(id: &str, file: &str, event: &str, conclusion: &str) -> String {
        format!(
            r#"{{"id": {id}, "repository": {{"full_name": "tkomane/ignatius"}},
  "path": ".github/workflows/{file}", "head_branch": "{TAG}", "head_sha": "{REVISION}",
  "event": "{event}", "status": "completed", "conclusion": "{conclusion}", "run_attempt": 2}}"#
        )
    }

    /// What a step wrote for the steps after it. A line that is neither `key=value` nor
    /// part of a `key<<END` block fails the step on GitHub.
    fn parse_outputs(text: &str) -> Result<Outputs, String> {
        let mut outputs = Outputs::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            if let Some((key, value)) = line.split_once('=').filter(|(key, _)| !key.contains("<<"))
            {
                outputs.insert(key.to_owned(), value.to_owned());
            } else if let Some((key, end)) = line.split_once("<<") {
                let mut value = Vec::new();
                loop {
                    match lines.next() {
                        Some(line) if line == end => break,
                        Some(line) => value.push(line),
                        None => return Err(format!("no {end}")),
                    }
                }
                outputs.insert(key.to_owned(), value.join("\n"));
            } else if !line.is_empty() {
                return Err(format!("invalid output line {line:?}"));
            }
        }
        Ok(outputs)
    }

    /// Puts the values into every `${{ }}`. A name that GitHub does not know is empty
    /// there; here only an output may be, because a job or a step need not have set it.
    fn fill(text: &str, known: &Outputs) -> String {
        let mut parts = text.split("${{ ");
        let mut filled = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            let (name, rest) = part.split_once(" }}").expect("the end of an expression");
            match known.get(name) {
                Some(value) => filled.push_str(value),
                None => assert!(name.contains(".outputs."), "unknown: {name}"),
            }
            filled.push_str(rest);
        }
        filled
    }

    impl World {
        fn new() -> Self {
            let world = Self {
                dir: tempfile::tempdir().expect("a world"),
                attempt: 1,
                ended: BTreeMap::new(),
            };
            for (name, text) in [("gh", GH), ("cosign", COSIGN), ("cargo", CARGO)] {
                let path = world.write(&format!("bin/{name}"), text);
                fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
            }
            let run = run_json(CANDIDATE, "release.yml", "push", "success");
            world.write(&format!("runs/{CANDIDATE}"), &run);
            world.candidate(DARWIN);
            world.write(
                &format!("store/{RECEIPT}/reproducibility-evidence.json"),
                &format!(
                    r#"{{"status": "pass", "source_revision": "{REVISION}", "targets": [1, 2, 3]}}"#
                ),
            );
            world
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.path(name);
            fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
            fs::write(&path, text).expect("write");
            path
        }

        /// A file of the candidate as GitHub keeps it.
        fn kept(&self, file: &str) -> PathBuf {
            self.path(&format!("store/{AGGREGATE}/{file}"))
        }

        /// A candidate whose manifest gives the macOS archive this name, as JSON text.
        fn candidate(&self, darwin: &str) {
            let mut sums = Vec::new();
            let mut artefacts = Vec::new();
            for (target, name) in TARGETS {
                let path = self.write(
                    &format!("store/{AGGREGATE}/artefacts/{name}"),
                    &format!("the archive for {target}\n"),
                );
                sums.push(format!("{}  {name}\n", sha256(&path)));
                let name = if name == DARWIN { darwin } else { name };
                artefacts.push(format!(r#"{{"target": "{target}", "name": "{name}"}}"#));
                for (file, text) in [
                    (format!("evidence/{target}.cdx.json"), "{}\n".to_owned()),
                    (
                        format!("runtime/{target}.json"),
                        format!(
                            r#"{{"target": "{target}", "status": "pass", "source_revision": "{REVISION}"}}"#
                        ),
                    ),
                ] {
                    self.write(&format!("store/{AGGREGATE}/{file}"), &text);
                }
            }
            let manifest = format!(
                r#"{{"product_version": "{}", "source_revision": "{REVISION}",
  "build_identity": "ci/{CANDIDATE}-1", "artefacts": [{}]}}
"#,
                &TAG[1..],
                artefacts.join(", ")
            );
            for (file, text) in [
                ("evidence/release-manifest.json", manifest.as_str()),
                ("evidence/SHA256SUMS", &sums.concat()),
                ("record/release-record.json", "{\"records\": []}\n"),
            ] {
                self.write(&format!("store/{AGGREGATE}/{file}"), text);
            }
        }

        fn shell(
            &self,
            script: &str,
            folder: &Path,
            env: &[(String, String)],
        ) -> Result<String, String> {
            let path = std::env::var("PATH").expect("PATH");
            let output = command("bash")
                .args(["--noprofile", "--norc", "-e", "-o", "pipefail", "-c"])
                .arg(script)
                .current_dir(folder)
                .env("PATH", format!("{}:{path}", self.path("bin").display()))
                .env("WORLD", self.dir.path())
                .env("GITHUB_REPOSITORY", "tkomane/ignatius")
                .env("GITHUB_REPOSITORY_OWNER", "tkomane")
                .env("GITHUB_ACTOR", "tkomane")
                .env("GITHUB_REF", format!("refs/tags/{TAG}"))
                .env("GITHUB_REF_NAME", TAG)
                .env("GITHUB_SHA", REVISION)
                .env("GITHUB_RUN_ID", SIGNING)
                .env("GITHUB_RUN_ATTEMPT", self.attempt.to_string())
                .envs(env.iter().map(|(key, value)| (key, value)))
                .output()
                .expect("run bash");
            let text = [output.stdout, output.stderr].concat();
            let text = String::from_utf8_lossy(&text).into_owned();
            if output.status.success() {
                Ok(text)
            } else {
                Err(text)
            }
        }

        /// Does what the action does, as far as the workflow relies on it.
        fn act(&self, action: &str, with: &Outputs, temp: &Path) -> Result<Outputs, String> {
            let input = |key: &str| with.get(key).map(String::as_str);
            match action {
                "actions/checkout" => assert_eq!(input("ref"), Some(REVISION)),
                "dtolnay/rust-toolchain" | "sigstore/cosign-installer" => {}
                "actions/download-artifact" => {
                    let name = input("name").expect("one artifact");
                    // Another run's artifacts are found only with that run's number.
                    let run = if name == TRUST { None } else { Some(CANDIDATE) };
                    assert_eq!(input("run-id"), run, "{name}");
                    assert_eq!(input("digest-mismatch"), Some("error"));
                    let stored = self.path(&format!("store/{name}"));
                    if !stored.is_dir() {
                        return Err(format!("Artifact not found for name: {name}"));
                    }
                    copy(&stored, Path::new(input("path").expect("a path")));
                }
                "actions/attest-build-provenance" => {
                    // A pattern, a list or a folder would attest whatever it reaches.
                    let subject = input("subject-path").expect("a subject");
                    assert!(!subject.contains(['*', '?', '[', ',', '\n']), "{subject}");
                    let path = Path::new(subject);
                    assert!(path.is_file(), "{subject}");
                    let name = path.file_name().expect("a name").to_string_lossy();
                    let sum = sha256(path);
                    self.record("attested", &format!("{sum} {name}\n"));
                    let bundle = temp.join(format!("bundle-{name}"));
                    let text = format!("attested {sum} refs/tags/{TAG} {REVISION}\n");
                    fs::write(&bundle, text).expect("bundle");
                    let bundle = bundle.display().to_string();
                    return Ok(Outputs::from([("bundle-path".to_owned(), bundle)]));
                }
                "actions/upload-artifact" => {
                    let stored = self.path(&format!("store/{}", input("name").expect("a name")));
                    if stored.exists() {
                        return Err("an artifact with this name already exists".to_owned());
                    }
                    copy(Path::new(input("path").expect("a path")), &stored);
                }
                other => panic!("no stand-in for {other}"),
            }
            Ok(Outputs::new())
        }

        fn record(&self, file: &str, line: &str) {
            let mut text = fs::read_to_string(self.path(file)).unwrap_or_default();
            text.push_str(line);
            fs::write(self.path(file), text).expect("record");
        }

        /// Runs one job on a new machine, or skips it as GitHub does.
        fn job(&mut self, name: &str) -> Result<(), String> {
            let text = workflow("release-sign.yml");
            let (_, job) = jobs(&text)
                .into_iter()
                .find(|(job, _)| job == name)
                .unwrap_or_else(|| panic!("no job {name}"));
            let job = format!("\n{job}");
            let mut known = Outputs::new();
            if let Some(needed) = job
                .lines()
                .find_map(|line| line.strip_prefix("    needs: "))
            {
                let Some(Some(outputs)) = self.ended.get(needed) else {
                    return Err(format!("skipped: {needed} did not succeed"));
                };
                for (key, value) in outputs {
                    known.insert(format!("needs.{needed}.outputs.{key}"), value.clone());
                }
            }
            self.ended.insert(name.to_owned(), None);
            let machine = self.path(&format!("machines/{name}-{}", self.attempt));
            let _ = fs::remove_dir_all(&machine);
            let (temp, folder) = (machine.join("temp"), machine.join("workspace"));
            fs::create_dir_all(&temp).expect("temp");
            fs::create_dir_all(&folder).expect("workspace");
            for (key, value) in [
                ("inputs.candidate_run", CANDIDATE),
                ("inputs.candidate_attempt", "1"),
                ("inputs.source_revision", REVISION),
                ("github.token", "synthetic"),
                ("runner.temp", &temp.display().to_string()),
            ] {
                known.insert(key.to_owned(), value.to_owned());
            }
            let mut shared = vec![("RUNNER_TEMP".to_owned(), temp.display().to_string())];
            for (text, indentation) in [(text.as_str(), 0), (job.as_str(), 4)] {
                for (key, value) in entries(text, indentation, "env") {
                    let value = fill(&value, &known);
                    known.insert(format!("env.{key}"), value.clone());
                    shared.push((key, value));
                }
            }
            for step in steps(&job) {
                let title = value(&step, "name").expect("a name");
                assert_eq!(value(&step, "if"), None, "{title}");
                assert_eq!(value(&step, "continue-on-error"), None, "{title}");
                let outputs = if let Some(action) = action(&step) {
                    let with = entries(&step, 8, "with")
                        .into_iter()
                        .map(|(key, value)| (key, fill(&value, &known)))
                        .collect();
                    self.act(action, &with, &temp)
                } else {
                    let (_, script) = step.split_once("        run: |\n").expect("a script");
                    let script: String = script
                        .lines()
                        .take_while(|line| line.is_empty() || line.starts_with("          "))
                        .flat_map(|line| [line.get(10..).unwrap_or_default(), "\n"])
                        .collect();
                    let written = temp.join("output");
                    fs::write(&written, "").expect("output");
                    let mut env = shared.clone();
                    env.push(("GITHUB_OUTPUT".to_owned(), written.display().to_string()));
                    for (key, value) in entries(&step, 8, "env") {
                        env.push((key, fill(&value, &known)));
                    }
                    self.shell(&script, &folder, &env)
                        .and_then(|_| parse_outputs(&fs::read_to_string(&written).expect("output")))
                };
                let outputs = outputs.map_err(|text| format!("{title}: {text}"))?;
                if let Some(id) = value(&step, "id") {
                    for (key, value) in outputs {
                        known.insert(format!("steps.{id}.outputs.{key}"), value);
                    }
                }
            }
            let handed_on = entries(&job, 4, "outputs")
                .into_iter()
                .map(|(key, value)| (key, fill(&value, &known)))
                .collect();
            self.ended.insert(name.to_owned(), Some(handed_on));
            Ok(())
        }

        fn passes(&mut self, name: &str) {
            if let Err(text) = self.job(name) {
                panic!("{name}: {text}");
            }
        }

        /// "Re-run failed jobs": those that passed are not run again, and GitHub keeps
        /// what they handed on.
        fn next_attempt(&mut self) {
            self.attempt += 1;
            self.ended.retain(|_, outputs| outputs.is_some());
        }

        /// What GitHub says of the run: a skipped or failed job is no success.
        fn conclusion(&self) -> &'static str {
            let all = jobs(&workflow("release-sign.yml"));
            let passed = |name: &String| matches!(self.ended.get(name), Some(Some(_)));
            if all.iter().all(|(name, _)| passed(name)) {
                "success"
            } else {
                "failure"
            }
        }

        fn signed(&self) -> BTreeSet<String> {
            let lines = |file: &str| -> BTreeSet<String> {
                let text = fs::read_to_string(self.path(file)).unwrap_or_default();
                text.lines().map(str::to_owned).collect()
            };
            let signed = lines("signed");
            let attested = lines("attested");
            // Between the two an outage may stand, but never another file.
            assert!(attested.is_subset(&signed), "{attested:?} {signed:?}");
            signed
        }

        /// The archives as the candidate holds them now, in the form of `signed`.
        fn archives(&self) -> BTreeSet<String> {
            TARGETS
                .iter()
                .map(|(_, name)| {
                    let path = self.kept(&format!("artefacts/{name}"));
                    format!("{} {name}", sha256(&path))
                })
                .collect()
        }

        /// Runs one step of `release-publish.yml` for this signing run.
        fn publish(&self, step: &str) -> Result<String, String> {
            let run = run_json(
                SIGNING,
                "release-sign.yml",
                "workflow_dispatch",
                self.conclusion(),
            );
            self.write(&format!("runs/{SIGNING}"), &run);
            let text = workflow("release-publish.yml");
            let (_, job) = jobs(&text)
                .into_iter()
                .find(|(name, _)| name == "check")
                .expect("the checking job");
            let step = steps(&job)
                .into_iter()
                .find(|text| value(text, "name") == Some(step))
                .expect("the step");
            let (_, script) = step.split_once("        run: |\n").expect("a script");
            let script: String = script
                .lines()
                .take_while(|line| line.is_empty() || line.starts_with("          "))
                .flat_map(|line| [line.get(10..).unwrap_or_default(), "\n"])
                .collect();
            let temp = self.path("machines/publish");
            let _ = fs::remove_dir_all(&temp);
            for (artifact, folder) in [
                (AGGREGATE, "ignatius-candidate"),
                (TRUST, "ignatius-trust-bundle"),
            ] {
                let stored = self.path(&format!("store/{artifact}"));
                if stored.is_dir() {
                    copy(&stored, &temp.join(folder));
                }
            }
            let temp = temp.display().to_string();
            let env = [
                ("RUNNER_TEMP", temp.as_str()),
                ("GITHUB_REF", "refs/heads/main"),
                ("TRIGGERING_ACTOR", "tkomane"),
                ("TAG", TAG),
                ("SOURCE_REVISION", REVISION),
                ("CANDIDATE_RUN", CANDIDATE),
                ("CANDIDATE_ATTEMPT", "1"),
                ("SIGNING_RUN", SIGNING),
                ("APPROVAL", "approval:owner-2026-12-27-v0.1.0-rc.2"),
            ]
            .map(|(key, value)| (key.to_owned(), value.to_owned()));
            self.shell(&script, self.dir.path(), &env)
        }
    }

    const REQUEST: &str = "Validate the request and both runs";

    /// The real scripts, from the finished candidate to the check before publishing. The
    /// summary is compared with the one that was published from the workflow before it
    /// was split, for the same runs.
    #[test]
    fn a_signed_candidate_reaches_publishing_as_it_did_before() {
        let mut world = World::new();
        for job in ["check", "sign", "confirm"] {
            assert!(world.publish(REQUEST).is_err(), "before {job}");
            world.passes(job);
        }
        assert_eq!(world.signed(), world.archives());

        let trust = world.path(&format!("store/{TRUST}"));
        let mut expected = BTreeSet::from([
            "SHA256SUMS".to_owned(),
            "release-manifest.json".to_owned(),
            "release-record.json".to_owned(),
            "trust-verification-summary.json".to_owned(),
        ]);
        for (_, name) in TARGETS {
            expected.insert(format!("{name}.sigstore.json"));
            expected.insert(format!("{name}.intoto.jsonl"));
        }
        assert_eq!(files_below(&trust), expected);
        let summary = "trust-verification-summary.json";
        let written = fs::read_to_string(trust.join(summary)).expect("summary");
        assert_eq!(written, super::read(&format!("{EVIDENCE}/{summary}")));

        world.publish(REQUEST).expect("publishing accepts the run");
        let step = "Verify checksums, inventories, signatures and provenance";
        world.publish(step).expect("publishing accepts the files");
    }

    #[test]
    fn no_byte_is_signed_that_changed_after_the_check() {
        type Change = fn(&Path);
        let changes: [(&str, Change); 5] = [
            ("longer", |path| {
                let mut bytes = fs::read(path).expect("read");
                bytes.push(b'x');
                fs::write(path, bytes).expect("write");
            }),
            ("empty", |path| fs::write(path, "").expect("write")),
            ("gone", |path| fs::remove_file(path).expect("remove")),
            ("renamed", |path| {
                fs::rename(path, path.with_extension("old")).expect("rename");
            }),
            ("a folder", |path| {
                fs::remove_file(path).expect("remove");
                fs::create_dir(path).expect("folder");
            }),
        ];
        let mut world = World::new();
        world.passes("check");
        for file in [
            "evidence/release-manifest.json",
            "evidence/SHA256SUMS",
            "record/release-record.json",
        ]
        .into_iter()
        .map(str::to_owned)
        .chain(TARGETS.map(|(_, name)| format!("artefacts/{name}")))
        {
            for (how, change) in changes {
                change(&world.kept(&file));
                let refused = world.job("sign").expect_err(&file);
                assert!(refused.starts_with("Refuse any file"), "{how}: {refused}");
                assert_eq!(world.signed(), BTreeSet::new(), "{file} {how}");
                assert!(world.job("confirm").is_err(), "{file} {how}");
                assert!(world.publish(REQUEST).is_err(), "{file} {how}");
                let _ = fs::remove_dir_all(world.path("store").join(AGGREGATE));
                world.candidate(DARWIN);
            }
        }

        // Two archives that changed places have the right bytes under the wrong names.
        let [darwin, linux] = [DARWIN, LINUX].map(|name| world.kept(&format!("artefacts/{name}")));
        let bytes = fs::read(&darwin).expect("read");
        fs::copy(&linux, &darwin).expect("copy");
        fs::write(&linux, bytes).expect("write");
        assert!(world.job("sign").is_err());
        assert_eq!(world.signed(), BTreeSet::new());
        world.candidate(DARWIN);

        // A file that came later is not in the way, and nothing vouches for it.
        world.write(&format!("store/{AGGREGATE}/artefacts/later.zip"), "later\n");
        world.write(&format!("store/{AGGREGATE}/evidence/later.json"), "{}\n");
        world.passes("sign");
        assert_eq!(world.signed(), world.archives());
        let kept = files_below(&world.path(&format!("store/{TRUST}")));
        assert!(kept.iter().all(|name| !name.contains("later")), "{kept:?}");
    }

    /// The program that verifies the manifest allows no such name. The stand-in allows
    /// all, so that here only the workflow is in the way.
    #[test]
    fn no_name_in_a_manifest_makes_the_job_sign_something_else() {
        for (name, file) in [
            ("", None),
            ("../evidence/SHA256SUMS", None),
            ("..", None),
            ("a/b.tar.gz", Some("a/b.tar.gz")),
            ("a\\\\b.tar.gz", Some("a\\b.tar.gz")),
            ("*", Some("*")),
            ("ignatius-*", Some("ignatius-*")),
            ("[a-z]", Some("[a-z]")),
            ("one,two", Some("one,two")),
            ("one two", Some("one two")),
            ("--help", Some("--help")),
            ("$(id)", Some("$(id)")),
            (".hidden", Some(".hidden")),
            ("one\\ntwo", Some("one\ntwo")),
            ("one\\narchive_linux=two", Some("one\narchive_linux=two")),
            ("files<<END", Some("files<<END")),
        ] {
            let mut world = World::new();
            world.candidate(name);
            if let Some(file) = file {
                world.write(&format!("store/{AGGREGATE}/artefacts/{file}"), "other\n");
            }
            let refused = world.job("check").is_err() || world.job("sign").is_err();
            assert!(refused, "{name:?} was accepted");
            assert_eq!(world.signed(), BTreeSet::new(), "{name:?}");
            assert_eq!(world.conclusion(), "failure", "{name:?}");
        }
    }

    /// The signing job sees only the outputs of the job before it. Whatever they hold,
    /// it signs the three archives that they name with their digests, or nothing.
    #[test]
    fn a_damaged_list_from_the_first_job_signs_nothing() {
        let mut world = World::new();
        world.passes("check");
        let good = world.ended["check"].clone().expect("outputs");
        let files = good["files"].clone();
        assert_eq!(files.lines().count(), 6, "{files}");
        let first = files.lines().next().expect("a line");
        let other = "0".repeat(64);
        let mut damaged: Vec<(&str, String)> = vec![
            ("files", String::new()),
            ("files", "\n\n".to_owned()),
            ("files", files.replace('\n', "\r\n")),
            ("files", files.replace("  ", " ")),
            ("files", format!("{files}\nnot a digest")),
            ("files", format!("{files}\n{other}  artefacts/{DARWIN}")),
            ("files", format!("{files}\n{other}  artefacts/none")),
            ("files", files.replacen(&first[..64], &other, 1)),
            ("files", files.replace("artefacts/", "./artefacts/")),
            (
                "files",
                files.replace("artefacts/", "artefacts/../artefacts/"),
            ),
            ("archive_linux", "SHA256SUMS".to_owned()),
            ("archive_linux", format!("{LINUX}\n{DARWIN}")),
            ("archive_windows", format!("{WINDOWS} ")),
            ("archive_windows", format!("../artefacts/{WINDOWS}")),
            ("archive_windows", String::new()),
        ];
        for line in files.lines() {
            let rest: Vec<&str> = files.lines().filter(|kept| *kept != line).collect();
            damaged.push(("files", rest.join("\n")));
        }
        for (key, value) in damaged {
            let mut outputs = good.clone();
            outputs.insert(key.to_owned(), value.clone());
            world.ended.insert("check".to_owned(), Some(outputs));
            let refused = world.job("sign").expect_err(&value);
            assert!(refused.starts_with("Refuse any file"), "{key}: {refused}");
            assert_eq!(world.signed(), BTreeSet::new(), "{key}: {value}");
        }
        // One more correct digest, of a file that is there, does not get that file signed.
        let record = world.kept(&format!("evidence/{}.cdx.json", TARGETS[0].0));
        let more = format!(
            "{files}\n{}  evidence/{}.cdx.json",
            sha256(&record),
            TARGETS[0].0
        );
        let mut outputs = good;
        outputs.insert("files".to_owned(), more);
        world.ended.insert("check".to_owned(), Some(outputs));
        world.passes("sign");
        assert_eq!(world.signed(), world.archives());
    }

    /// "Re-run failed jobs" goes on with the digests of the first attempt, on files that
    /// are downloaded again, and publishing waits until every job has passed.
    #[test]
    fn a_later_attempt_still_signs_only_what_the_first_one_checked() {
        let mut world = World::new();
        world.passes("check");
        let outage = world.write("outage", "");
        assert!(world.job("sign").is_err());
        assert!(world.job("confirm").is_err());
        assert!(world.publish(REQUEST).is_err());

        world.next_attempt();
        fs::remove_file(outage).expect("the outage ends");
        let linux = world.kept(&format!("artefacts/{LINUX}"));
        let bytes = fs::read(&linux).expect("read");
        fs::write(&linux, "built again").expect("write");
        assert!(world.job("sign").is_err());
        assert_eq!(world.signed(), BTreeSet::new());

        world.next_attempt();
        fs::write(&linux, bytes).expect("write");
        world.passes("sign");
        assert_eq!(world.signed(), world.archives());
        assert!(world.publish(REQUEST).is_err(), "the last job has not run");

        // A bundle that the last job refuses is there, and cannot be published.
        let sidecar = world.path(&format!("store/{TRUST}/{LINUX}.intoto.jsonl"));
        let statement = fs::read(&sidecar).expect("read");
        fs::write(&sidecar, "attested something else\n").expect("write");
        assert!(world.job("confirm").is_err());
        let refused = world.publish(REQUEST).expect_err("a run that failed");
        assert!(refused.contains("signing run conclusion"), "{refused}");

        world.next_attempt();
        fs::write(&sidecar, statement).expect("write");
        world.passes("confirm");
        world.publish(REQUEST).expect("every job has passed");
    }

    /// GitHub deletes a candidate after 7 days, and a receipt exists only when the
    /// repeat builds matched.
    #[test]
    fn what_is_missing_or_failed_stops_before_anything_is_signed() {
        for artifact in [AGGREGATE, RECEIPT] {
            let mut world = World::new();
            fs::remove_dir_all(world.path(&format!("store/{artifact}"))).expect("expire");
            let refused = world.job("check").expect_err(artifact);
            assert!(refused.contains("not found"), "{refused}");
            assert!(world.job("sign").expect_err(artifact).contains("skipped"));
        }
        let mut world = World::new();
        world.passes("check");
        fs::remove_dir_all(world.path(&format!("store/{AGGREGATE}"))).expect("expire");
        assert!(world.job("sign").is_err());
        assert_eq!(world.signed(), BTreeSet::new());

        for (from, to) in [
            ("\"pass\"", "\"fail\""),
            ("[1, 2, 3]", "[1, 2]"),
            (REVISION, "0000000000000000000000000000000000000000"),
        ] {
            let mut world = World::new();
            let receipt = format!("store/{RECEIPT}/reproducibility-evidence.json");
            let text = fs::read_to_string(world.path(&receipt)).expect("receipt");
            world.write(&receipt, &text.replace(from, to));
            assert!(world.job("check").is_err(), "{to}");
            assert!(world.job("sign").is_err(), "{to}");
            assert_eq!(world.signed(), BTreeSet::new(), "{to}");
        }
    }
}
