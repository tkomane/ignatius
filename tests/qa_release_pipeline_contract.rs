//! QA contract: what makes one release candidate one set of bytes, and what has to
//! be right before a version tag, which cannot be moved, is pushed.

use std::collections::BTreeSet;
use std::path::Path;

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The jobs of a workflow, by name, with their text.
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

/// The steps of a job that use `action`.
fn steps<'a>(job: &'a str, action: &str) -> Vec<&'a str> {
    job.split("\n      - ")
        .skip(1)
        .filter(|step| step.contains(&format!("uses: {action}@")))
        .collect()
}

fn value<'a>(step: &'a str, key: &str) -> Option<&'a str> {
    step.lines()
        .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix(": "))
}

/// GitHub keeps the artifacts of an earlier attempt when failed jobs run again. A
/// name that the attempt changes would split a candidate, and an upload that may
/// overwrite would put the bytes of two attempts behind one name.
#[test]
fn every_artifact_belongs_to_the_candidate_and_is_stored_once() {
    let workflow = read(".github/workflows/release.yml");
    let candidate = "${{ needs.source.outputs.candidate }}";
    let mut stored = BTreeSet::new();
    let mut fetched = BTreeSet::new();
    for (name, job) in jobs(&workflow) {
        for step in steps(&job, "actions/upload-artifact") {
            // The step has a name of its own on its first line.
            let (_, inputs) = step.split_once("with:").expect("inputs");
            let artifact = value(inputs, "name").expect("a name");
            assert!(artifact.ends_with(candidate), "{name}: {artifact}");
            assert!(!step.contains("overwrite"), "{name}: {artifact}");
            assert!(step.contains("if-no-files-found: error"), "{artifact}");
            assert!(
                stored.insert(artifact.to_owned()),
                "stored twice: {artifact}"
            );
        }
        for step in steps(&job, "actions/download-artifact") {
            let artifact = value(step, "pattern").expect("a pattern");
            assert!(artifact.ends_with(candidate), "{name}: {artifact}");
            fetched.insert(artifact.to_owned());
        }
        // Without `source` in its needs the candidate would be empty text, and
        // nothing would say so.
        if job.contains("needs.source.outputs.") {
            let needs = value(&job, "needs").unwrap_or_default();
            let mut needs = needs.trim_matches(['[', ']']).split(',').map(str::trim);
            assert!(needs.any(|need| need == "source"), "{name}");
        }
    }
    assert_eq!(stored.len(), 6, "{stored:?}");
    assert!(fetched.len() >= 4, "{fetched:?}");
}

/// The last step of a job that builds stores its bytes, so a job that failed has
/// stored nothing and may run again.
#[test]
fn a_build_that_failed_has_stored_nothing() {
    let workflow = read(".github/workflows/release.yml");
    let (_, archive) = jobs(&workflow)
        .into_iter()
        .find(|(name, _)| name == "archive")
        .expect("the archive job");
    let last = archive.split("\n      - ").last().expect("a step");
    assert!(last.contains("actions/upload-artifact@"), "{last}");
}

/// cosign 3 writes the format that is verified by default. Its old switches are
/// deprecated, and one that is removed would stop a tag that cannot be moved.
#[test]
fn signing_uses_no_switch_that_cosign_has_deprecated() {
    let workflow = read(".github/workflows/release-sign.yml");
    let mut switches = BTreeSet::new();
    for command in ["cosign sign-blob", "cosign verify-blob"] {
        let (_, rest) = workflow
            .split_once(&format!(" {command}"))
            .expect("the command");
        let mut lines = rest.lines();
        loop {
            let line = lines.next().expect("the command ends");
            let line_switches = line
                .split_whitespace()
                .filter(|word| word.starts_with("--"));
            switches.extend(line_switches.map(str::to_owned));
            assert!(!line.contains("_flags"), "{command}: {line}");
            if !line.ends_with('\\') {
                break;
            }
        }
    }
    let expected = [
        "--bundle",
        "--certificate-identity",
        "--certificate-oidc-issuer",
        "--yes",
    ];
    assert_eq!(switches.iter().collect::<Vec<_>>(), expected);
}

/// Whether a version is out already, so that the next one has not been started. One
/// that was withdrawn later was out too.
fn is_published(catalogue: &serde_json::Value, version: &str) -> bool {
    let records = catalogue["records"].as_array().expect("records");
    records.iter().any(|record| {
        let steps = record["state_history"].as_array();
        record["product_version"] == version
            && steps.is_some_and(|steps| steps.iter().any(|step| step["to"] == "published"))
    })
}

#[test]
fn a_version_counts_as_published_from_its_record_on() {
    let catalogue = |version: &str, path: &[&str]| {
        let steps: Vec<_> = path
            .windows(2)
            .map(|step| serde_json::json!({"from": step[0], "to": step[1]}))
            .collect();
        serde_json::json!({"records": [{
            "product_version": version, "status": path.last(), "state_history": steps,
        }]})
    };
    for (path, expected) in [
        (&["draft"][..], false),
        (&["draft", "blocked"], false),
        (&["draft", "candidate", "ready"], false),
        (&["draft", "candidate", "withdrawn"], false),
        (&["draft", "candidate", "ready", "published"], true),
        (
            &["draft", "candidate", "ready", "published", "withdrawn"],
            true,
        ),
    ] {
        assert_eq!(
            is_published(&catalogue("1.2.3", path), "1.2.3"),
            expected,
            "{path:?}"
        );
        // The next version has begun, and nothing says that it is out.
        assert!(
            !is_published(&catalogue("1.2.3", path), "1.2.4"),
            "{path:?}"
        );
    }
    assert!(!is_published(&serde_json::json!({"records": []}), "1.2.3"));
}

/// The release workflow compares the licence texts with `Cargo.lock` before it builds.
/// This notices a difference with the change that starts a version. Between releases
/// it does not: an update by Dependabot changes `Cargo.lock` alone, and would fail
/// every time for a file that only a release uses.
#[test]
fn the_licence_texts_name_only_locked_crates() {
    let lock = read("Cargo.lock");
    let locked: BTreeSet<String> = lock
        .split("[[package]]")
        .skip(1)
        .map(|package| {
            let field = |key: &str| {
                package
                    .lines()
                    .find_map(|line| line.strip_prefix(key)?.strip_prefix(" = "))
                    .expect("a field")
                    .trim_matches('"')
                    .to_owned()
            };
            format!("{} {}", field("name"), field("version"))
        })
        .collect();
    let texts = read("THIRD_PARTY_LICENSES.txt");
    let rule = "=".repeat(78);
    let list = texts
        .split(&rule)
        .nth(1)
        .and_then(|list| list.trim().strip_prefix("Crates"))
        .expect("the list of crates");
    let listed: Vec<&str> = list
        .lines()
        .filter_map(|line| line.split_once(": "))
        .map(|(label, _)| label)
        .collect();
    assert!(listed.len() > 100, "{listed:?}");
    let stale: Vec<_> = listed
        .iter()
        .filter(|label| !locked.contains(**label))
        .collect();
    let catalogue = serde_json::from_str(&read("release-notes/catalog.json")).expect("records");
    assert!(
        stale.is_empty() || is_published(&catalogue, env!("CARGO_PKG_VERSION")),
        "run scripts/third-party-licenses.py: {stale:?}"
    );
    // Every direct dependency that every platform links has to be there.
    for name in ["tokio-postgres", "ratatui", "rustls", "serde_json"] {
        assert!(
            listed
                .iter()
                .any(|label| label.split(' ').next() == Some(name)),
            "{name}"
        );
    }
}
