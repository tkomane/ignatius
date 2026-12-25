//! QA contract: a release record may say "ready" or "published" only when it is true,
//! and the evidence behind a published version stays in the repository unchanged.
//!
//! The records here are the real published one with one thing wrong at a time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[path = "support/own_repository.rs"]
mod own_repository;

const RC1: &str = "0.1.0-rc.1";
const RC1_EVIDENCE: &str = "release-evidence/runs/0.1.0-rc.1/51764200261-1";

/// SHA-256 of the files that GitHub offers for 0.1.0-rc.1, under the names they
/// have in the repository. GitHub reported the same digests on 25 December 2026.
const RC1_PUBLISHED: [(&str, &str); 17] = [
    (
        "SHA256SUMS",
        "cb80dcfa2719e8393f4f701d71d6cadf0aeef8f467ddd7dec8016e569f899512",
    ),
    (
        "aarch64-apple-darwin.cdx.json",
        "47668231f5a51b866c7668168c3fad2c4a27717b831f92463fe8bf79c6609e60",
    ),
    (
        "ignatius-0.1.0-rc.1-aarch64-apple-darwin.tar.gz.intoto.jsonl",
        "f78bbc4e9f86a027fa835115dd54acb9d6b393937205219b86d1ab92072d8dc6",
    ),
    (
        "ignatius-0.1.0-rc.1-aarch64-apple-darwin.tar.gz.sigstore.json",
        "5c557ec0f0a0e90abfa7ee6279c07f6e4d589cdddf8d25a4049127dc01324ae2",
    ),
    (
        "ignatius-0.1.0-rc.1-x86_64-pc-windows-msvc.zip.intoto.jsonl",
        "3e89c1f55d248158626b5a4c19177d16235bc44388678ebdee9cca56e7ac44b6",
    ),
    (
        "ignatius-0.1.0-rc.1-x86_64-pc-windows-msvc.zip.sigstore.json",
        "1baa08055c1c14d552ec553fa4b3fb4a4a5bd071a28932fffb65c85d97a47d7f",
    ),
    (
        "ignatius-0.1.0-rc.1-x86_64-unknown-linux-gnu.tar.gz.intoto.jsonl",
        "fce02cfec38bf4e7ea09f428eabf31fc0d4b15263e0de7480b33fd1871ea52cc",
    ),
    (
        "ignatius-0.1.0-rc.1-x86_64-unknown-linux-gnu.tar.gz.sigstore.json",
        "acddc8df2de077143f8923095a8e7d2310c8d39af4e6e7ddb84cc37acf315cc7",
    ),
    (
        "index.json",
        "bbe2efffe77dd44cbdee71e15af35dba2187ff3aafc8e57c89d05662b49a76e7",
    ),
    (
        "release-manifest.json",
        "062f90fe2978d998df06dc03de7fd732ea575e302b1544a636729cb506f5a045",
    ),
    (
        "release-record.json",
        "4b5e0c65725c30fa8370ab0cb0fee17af8350685e629bcd33f56de5730228152",
    ),
    (
        "runtime/aarch64-apple-darwin.json",
        "39b5290db820da8f6dae9ccddce5253f5ef5a91203a0ec212913f38fb1648951",
    ),
    (
        "runtime/x86_64-pc-windows-msvc.json",
        "35fec9379b40044d54eac4b41c8dced63ccacaa0befe1f8984c0a309b1eaddb1",
    ),
    (
        "runtime/x86_64-unknown-linux-gnu.json",
        "f74b173f0e1574c2979d40d8fec4a7c9618459a9a8986feb236f3fd73ce48dc4",
    ),
    (
        "trust-verification-summary.json",
        "70ed2786338f0aad23f409104a43acd85ba75fda96ab9fdca93e8d0c0f8bd66c",
    ),
    (
        "x86_64-pc-windows-msvc.cdx.json",
        "3ac3c247186f402a3bf5ff455219b97f5f231a4efada80b7ded1eb49ef133484",
    ),
    (
        "x86_64-unknown-linux-gnu.cdx.json",
        "429330d0343ff151e70b7f0d77393cf707eee5cca7cfcabc9574f8a67a62740f",
    ),
];

fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn parse(path: &Path) -> Value {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_else(|| panic!("no {key}"))
}

fn files_below(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(directory) = open.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        for entry in entries {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                open.push(path);
            } else {
                let name = path.strip_prefix(root).expect("below the root");
                found.insert(name.to_str().expect("UTF-8").replace('\\', "/"));
            }
        }
    }
    found
}

/// `cargo xtask` hands its own program to the tests. Without it, cargo builds one,
/// one test at a time.
fn release_task(args: &[&str]) -> Output {
    static ONE_AT_A_TIME: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = ONE_AT_A_TIME
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut command = match std::env::var_os("IGNATIUS_XTASK_BIN") {
        Some(program) => Command::new(program),
        None => {
            let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()));
            cargo.args(["--locked", "xtask"]);
            cargo
        }
    };
    command
        .arg("release")
        .args(args)
        .current_dir(repository())
        .output()
        .expect("run the release task")
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The repository's catalogue beside a copy of its evidence, to be spoiled.
struct Copy {
    folder: tempfile::TempDir,
    catalogue: Value,
}

impl Copy {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("temporary folder");
        for name in files_below(&repository().join("release-evidence/runs")) {
            let target = folder.path().join("release-evidence/runs").join(&name);
            std::fs::create_dir_all(target.parent().expect("parent")).expect("folder");
            let source = repository().join("release-evidence/runs").join(&name);
            std::fs::copy(source, target).expect("copy");
        }
        let catalogue = parse(&repository().join("release-notes/catalog.json"));
        Self { folder, catalogue }
    }

    fn write(&self, name: &str, catalogue: &Value) -> PathBuf {
        let path = self.folder.path().join(name);
        std::fs::write(&path, serde_json::to_vec_pretty(catalogue).expect("JSON")).expect("write");
        path
    }

    /// The published record with one change, before or after the other records.
    fn validate(&self, last: bool, change: &dyn Fn(&mut Value)) -> Output {
        let mut catalogue = self.catalogue.clone();
        let records = catalogue["records"].as_array_mut().expect("records");
        let place = records
            .iter()
            .position(|record| record["product_version"] == RC1)
            .expect("the published version is in the catalogue");
        let mut record = records.remove(place);
        change(&mut record);
        let place = if last { records.len() } else { 0 };
        assert!(
            !records.is_empty(),
            "there is another record to stand beside"
        );
        records.insert(place, record);
        let path = self.write("catalog.json", &catalogue);
        release_task(&["validate", path.to_str().expect("UTF-8")])
    }

    fn accepts(&self, label: &str, change: &dyn Fn(&mut Value)) {
        for last in [false, true] {
            let output = self.validate(last, change);
            let text = said(&output);
            assert!(output.status.success(), "{label}, last {last}: {text}");
            assert!(text.contains("Release record: valid ("), "{label}: {text}");
        }
    }

    /// Refused in both places, and for the reason given.
    fn refuses(&self, reason: &str, label: &str, change: &dyn Fn(&mut Value)) {
        for last in [false, true] {
            let output = self.validate(last, change);
            let text = said(&output);
            assert_eq!(
                output.status.code(),
                Some(1),
                "{label}, last {last}: {text}"
            );
            assert!(text.contains(reason), "{label}, last {last}: {text}");
            assert!(!text.contains(" 0 issue"), "{label}: {text}");
        }
    }
}

fn remove(value: &mut Value, key: &str) {
    let removed = value.as_object_mut().expect("object").remove(key);
    assert!(removed.is_some(), "the published record has {key}");
}

fn history(states: &[&str]) -> Value {
    states
        .windows(2)
        .map(|pair| json!({"from": pair[0], "to": pair[1]}))
        .collect()
}

#[test]
fn a_true_record_is_valid_wherever_it_stands() {
    let copy = Copy::new();
    copy.accepts("published", &|_| {});
    copy.accepts("ready", &|record| {
        record["status"] = json!("ready");
        record["state_history"] = history(&["draft", "candidate", "ready"]);
        remove(record, "publication_evidence");
    });
    // SECURITY.md answers a bad release with this state.
    copy.accepts("withdrawn", &|record| {
        record["status"] = json!("withdrawn");
        record["state_history"] =
            history(&["draft", "candidate", "ready", "published", "withdrawn"]);
        record["blockers"] = json!(["Withdrawn: a reason"]);
    });
}

type Change = Box<dyn Fn(&mut Value)>;

fn set(path: &'static str, value: Value) -> Change {
    Box::new(move |record| {
        *record.pointer_mut(path).expect("the record has this field") = value.clone();
    })
}

fn without(path: &'static str, key: &'static str) -> Change {
    Box::new(move |record| remove(record.pointer_mut(path).expect("path"), key))
}

#[test]
fn a_record_that_says_published_and_is_not_is_refused() {
    let copy = Copy::new();
    let zeros = "0".repeat(64);
    let cases: Vec<(&str, &str, Change)> = vec![
        (
            "without verified signature evidence",
            "no signature",
            set("/artefacts/1/signature_status", json!("not-configured")),
        ),
        (
            "without verified provenance evidence",
            "no provenance",
            set("/artefacts/2/provenance_status", json!("missing")),
        ),
        (
            "checksum does not match the release artefact",
            "another checksum",
            set("/artefacts/0/checksum", json!(zeros)),
        ),
        (
            "size_bytes does not match the release artefact",
            "another size",
            set("/artefacts/0/size_bytes", json!(1)),
        ),
        (
            "requires complete evidence",
            "incomplete evidence",
            set("/evidence_reference/status", json!("incomplete")),
        ),
        (
            "evidence_reference.path does not exist",
            "evidence that is not there",
            set(
                "/evidence_reference/path",
                json!("release-evidence/runs/0.1.0-rc.1/1-1/index.json"),
            ),
        ),
        (
            "requires owner authorization",
            "no authorization",
            without("", "authorization_reference"),
        ),
        (
            "authorization_reference is not a controlled reference",
            "an authorization in free words",
            set("/authorization_reference", json!("the owner said yes")),
        ),
        (
            "requires verified publication evidence",
            "no publication evidence",
            without("", "publication_evidence"),
        ),
        (
            "requires verified publication evidence",
            "a publication that was only seen",
            set("/publication_evidence/status", json!("observed")),
        ),
        (
            "publication_evidence.product_version does not match",
            "the publication of another version",
            set("/publication_evidence/product_version", json!("0.1.0-rc.2")),
        ),
        (
            "publication_evidence.source_revision does not match",
            "the publication of another source",
            set(
                "/publication_evidence/source_revision",
                json!("a".repeat(40)),
            ),
        ),
        (
            "requires a clean source state",
            "a modified source",
            set("/source_state", json!("modified")),
        ),
        (
            "source_revision does not match",
            "another source",
            set("/source_revision", json!("a".repeat(40))),
        ),
        (
            "build_identity does not match",
            "another build",
            set("/build_identity", json!("ci/1-1")),
        ),
        (
            "blockers[0]: still open",
            "an open blocker",
            Box::new(|record| record["blockers"] = json!(["still open"])),
        ),
        (
            "missing supported target: x86_64-pc-windows-msvc",
            "a target left out everywhere",
            Box::new(|record| {
                for list in ["artefacts", "target_rows"] {
                    let rows = record[list].as_array_mut().expect("list");
                    rows.retain(|row| row["target"] != "x86_64-pc-windows-msvc");
                }
            }),
        ),
        (
            "does not cover the release artefact set exactly",
            "a target called out of scope",
            Box::new(|record| {
                record["artefacts"].as_array_mut().expect("list").remove(0);
                let row = &mut record["target_rows"][0];
                remove(row, "artefact_name");
                row["coverage"] = json!("out-of-scope");
                row["blocked_reason"] = json!("not built");
            }),
        ),
        (
            "is not an allowed transition",
            "published without having been ready",
            Box::new(|record| {
                record["state_history"] = history(&["draft", "candidate", "published"]);
            }),
        ),
    ];
    for (reason, label, change) in &cases {
        copy.refuses(reason, label, change);
    }
}

#[test]
fn only_a_known_state_with_its_own_history_is_valid() {
    let copy = Copy::new();
    for status in ["draft", "candidate", "blocked", "ready", "withdrawn"] {
        let change = set("/status", json!(status));
        copy.refuses("state_history does not end at status", status, &change);
    }
    // Nothing leads to a draft, so a catalogue never holds one.
    copy.refuses("not an allowed transition", "a draft", &|record| {
        record["status"] = json!("draft");
        record["state_history"] = history(&["draft", "draft"]);
    });
    copy.refuses("status is not recognised", "shipped", &|record| {
        record["status"] = json!("shipped");
        record["state_history"] = history(&["draft", "candidate", "shipped"]);
    });
    copy.refuses("status is required", "no status", &|record| {
        remove(record, "status");
    });
    copy.refuses("status must be text", "a list", &|record| {
        record["status"] = json!(["published"]);
    });
}

#[test]
fn evidence_that_was_changed_no_longer_carries_the_record() {
    let copy = Copy::new();
    let path = copy.folder.path().join(RC1_EVIDENCE).join("index.json");
    let original = parse(&path);
    let zeros = "0".repeat(64);
    for (pointer, value, reason) in [
        (
            "/inventory_status",
            json!("missing"),
            "inventory_status is not verified",
        ),
        (
            "/source_revision",
            json!("a".repeat(40)),
            "bundle.source_revision does not match",
        ),
        (
            "/artefacts/2/checksum",
            json!(zeros),
            "checksum does not match",
        ),
    ] {
        let mut index = original.clone();
        *index.pointer_mut(pointer).expect("field") = value;
        std::fs::write(&path, index.to_string()).expect("write");
        copy.refuses(reason, pointer, &|_| {});
    }
    std::fs::remove_file(&path).expect("remove");
    copy.refuses("path does not exist", "no index", &|_| {});
}

/// The manifest tasks read such a record too, and once named each fault twice.
#[test]
fn a_false_record_reaches_no_manifest_and_each_fault_is_named_once() {
    let copy = Copy::new();
    let mut catalogue = parse(&repository().join(RC1_EVIDENCE).join("release-record.json"));
    remove(&mut catalogue["records"][0], "authorization_reference");
    let record = copy.write("record.json", &catalogue);
    let evidence = repository().join(RC1_EVIDENCE);
    let argument = |path: &Path| path.to_str().expect("UTF-8").to_owned();
    let output = release_task(&[
        "manifest",
        "verify",
        "--record",
        &argument(&record),
        "--artefact-dir",
        &argument(copy.folder.path()),
        "--manifest",
        &argument(&evidence.join("release-manifest.json")),
        "--checksums",
        &argument(&evidence.join("SHA256SUMS")),
    ]);
    let text = said(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    let faults = text.matches("requires owner authorization").count();
    assert_eq!(faults, 1, "{text}");
}

/// Every version that the catalogue calls published, now and later.
#[test]
fn every_published_record_keeps_evidence_that_agrees_with_it() {
    let output = release_task(&["validate", "release-notes/catalog.json"]);
    assert!(output.status.success(), "{}", said(&output));

    let catalogue = parse(&repository().join("release-notes/catalog.json"));
    let published: Vec<&Value> = catalogue["records"]
        .as_array()
        .expect("records")
        .iter()
        .filter(|record| record["status"] == "published")
        .collect();
    let versions: Vec<&str> = published
        .iter()
        .map(|record| text(record, "product_version"))
        .collect();
    assert!(versions.contains(&RC1), "{versions:?}");

    for record in published {
        let version = text(record, "product_version");
        let run = text(record, "build_identity")
            .strip_prefix("ci/")
            .expect("a release is built in CI");
        let place = format!("release-evidence/runs/{version}/{run}");
        let index = format!("{place}/index.json");
        assert_eq!(text(&record["evidence_reference"], "path"), index);
        let folder = repository().join(&place);

        // The record as it was published says ready. Only the publication is newer.
        let retained_path = format!("{place}/release-record.json");
        let output = release_task(&["check", &retained_path]);
        assert!(output.status.success(), "{version}: {}", said(&output));
        let mut expected = record.clone();
        remove(&mut expected, "publication_evidence");
        expected["status"] = json!("ready");
        expected["state_history"] = history(&["draft", "candidate", "ready"]);
        let retained = parse(&repository().join(&retained_path));
        assert_eq!(retained["records"], json!([expected]), "{version}");

        // The approval is one that the owner's decision record holds.
        let decision =
            repository().join("docs/architecture/decisions/0008-packaging-and-release.md");
        let decision = std::fs::read_to_string(decision).expect("ADR-0008");
        let approval = text(record, "authorization_reference");
        assert!(decision.contains(&format!("`{approval}`")), "{approval}");
        let page = format!("publication:github.com/tkomane/ignatius/releases/tag/v{version}");
        assert_eq!(text(&record["publication_evidence"], "reference"), page);

        // The index could be wrong together with the record. These were made before it.
        let artefacts = record["artefacts"].as_array().expect("artefacts");
        let sums: BTreeMap<String, String> = std::fs::read_to_string(folder.join("SHA256SUMS"))
            .expect("SHA256SUMS")
            .lines()
            .map(|line| line.split_once("  ").expect("sum and name"))
            .map(|(sum, name)| (name.to_owned(), sum.to_owned()))
            .collect();
        let recorded: BTreeMap<String, String> = artefacts
            .iter()
            .map(|item| {
                (
                    text(item, "name").to_owned(),
                    text(item, "checksum").to_owned(),
                )
            })
            .collect();
        assert_eq!(recorded, sums, "{version}");
        let output = release_task(&[
            "trust",
            "verify",
            &format!("--manifest-dir={place}"),
            &format!("--bundle-dir={place}"),
        ]);
        assert!(output.status.success(), "{version}: {}", said(&output));

        let mut files: BTreeSet<String> = [
            "SHA256SUMS",
            "index.json",
            "release-manifest.json",
            "release-record.json",
            "trust-verification-summary.json",
        ]
        .map(str::to_owned)
        .into();
        for item in artefacts {
            let (name, target) = (text(item, "name"), text(item, "target"));
            files.insert(format!("{name}.sigstore.json"));
            files.insert(format!("{name}.intoto.jsonl"));
            files.insert(format!("{target}.cdx.json"));
            files.insert(format!("runtime/{target}.json"));
            let runtime = parse(&folder.join(format!("runtime/{target}.json")));
            assert_eq!(runtime["status"], "pass", "{name}");
            assert_eq!(runtime["archive_name"], name);
            assert_eq!(runtime["build_identity"], record["build_identity"]);
            assert_eq!(runtime["source_revision"], record["source_revision"]);
        }
        assert_eq!(files_below(&folder), files, "{version}");
        let summary = parse(&folder.join("trust-verification-summary.json"));
        assert_eq!(text(&summary, "release_tag"), format!("v{version}"));
        assert_eq!(summary["signing_sha"], record["source_revision"]);
    }
}

#[test]
fn the_evidence_of_the_first_test_version_is_what_was_published() {
    let folder = repository().join(RC1_EVIDENCE);
    let found: BTreeMap<String, String> = files_below(&folder)
        .into_iter()
        .map(|name| {
            let bytes = std::fs::read(folder.join(&name)).expect("evidence");
            let digest = Sha256::digest(&bytes);
            let digest = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            (name, digest)
        })
        .collect();
    let published: BTreeMap<String, String> = RC1_PUBLISHED
        .iter()
        .map(|(name, digest)| ((*name).to_owned(), (*digest).to_owned()))
        .collect();
    assert_eq!(found, published);
}

/// The test above reads the working tree. Git can store other bytes than it shows:
/// one published file was made on Windows, and a commit once dropped its CRLF.
#[test]
fn git_never_converts_retained_evidence() {
    if !repository().join(".git").exists() {
        return; // A source archive has nothing to ask.
    }
    let output = own_repository::command("git")
        .args(["ls-files", "--eol", "--", "release-evidence/runs"])
        .current_dir(repository())
        .output()
        .expect("git");
    assert!(output.status.success(), "{}", said(&output));
    let listing = said(&output);
    let mut files = 0;
    for line in listing.lines() {
        let (facts, name) = line.split_once('\t').expect("facts and a name");
        let facts: Vec<&str> = facts.split_whitespace().collect();
        let stored = facts[0].strip_prefix("i/").expect("stored");
        let shown = facts[1].strip_prefix("w/").expect("shown");
        assert_eq!(stored, shown, "{name}");
        assert!(facts.contains(&"attr/-text"), "{line}");
        files += 1;
    }
    assert!(files >= RC1_PUBLISHED.len(), "{listing}");
}

/// `release.yml` asks `validate` first. What that lets through now and did not
/// before must still stop at the next step, since a build makes only candidates.
#[test]
fn a_finished_record_is_no_input_for_a_new_build() {
    let copy = Copy::new();
    let ready = parse(&repository().join(RC1_EVIDENCE).join("release-record.json"));
    let mut withdrawn = ready.clone();
    withdrawn["records"][0]["status"] = json!("withdrawn");
    withdrawn["records"][0]["state_history"] = history(&["draft", "candidate", "withdrawn"]);
    let output_path = copy.folder.path().join("aggregate.json");
    for (state, catalogue) in [("ready", ready), ("withdrawn", withdrawn)] {
        let path = copy.write("record.json", &catalogue);
        let path = path.to_str().expect("UTF-8");
        let valid = release_task(&["validate", path]);
        assert!(valid.status.success(), "{state}: {}", said(&valid));
        let output = release_task(&[
            "aggregate",
            "--output",
            output_path.to_str().expect("UTF-8"),
            "--evidence-path",
            "release-evidence/runs/0.1.0-rc.1/1-1/index.json",
            "--input",
            path,
            "--input",
            path,
            "--input",
            path,
        ]);
        let text = said(&output);
        assert_eq!(output.status.code(), Some(1), "{state}: {text}");
        let reason = "must have candidate or blocked status";
        assert!(text.contains(reason), "{state}: {text}");
        assert!(!output_path.exists(), "{state}");
    }
}
