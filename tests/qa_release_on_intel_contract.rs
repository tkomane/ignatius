//! QA contract: the archive for Apple silicon is built on a machine that cannot start
//! it, so the first machine that reads what the program says is the runtime job. These
//! tests hold that nothing can go round that job on its way to signing.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

const ARM: &str = "aarch64-apple-darwin";
const INTEL: &str = "x86_64-apple-darwin";
const LINUX: &str = "x86_64-unknown-linux-gnu";
const WINDOWS: &str = "x86_64-pc-windows-msvc";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: impl AsRef<Path>) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

/// A folder of its own for each caller, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "ignatius-qa-intel-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The text of one job without its comments.
fn job(workflow: &str, name: &str) -> String {
    let (_, rest) = workflow
        .split_once(&format!("\n  {name}:\n"))
        .unwrap_or_else(|| panic!("no job {name}"));
    rest.lines()
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .take_while(|line| line.starts_with("   "))
        .fold(String::new(), |text, line| text + line + "\n")
}

/// The runner of every matrix row that names this target.
fn runners(job: &str, target: &str) -> Vec<String> {
    let (_, matrix) = job.split_once("        include:\n").expect("a matrix");
    let (matrix, _) = matrix.split_once("\n    steps:\n").expect("steps");
    matrix
        .split("          - runner: ")
        .filter(|row| {
            row.lines()
                .any(|line| line.trim() == format!("target: {target}"))
        })
        .map(|row| row.lines().next().expect("a label").to_owned())
        .collect()
}

/// A repeat build on another kind of machine has other bytes, and the runtime job is
/// the only one that can start the program, so it may never move to an Intel Mac.
#[test]
fn one_kind_of_mac_builds_and_apple_silicon_runs_the_result() {
    let workflow = read(".github/workflows/release.yml");
    let archive = runners(&job(&workflow, "archive"), ARM);
    let repeats = runners(&job(&workflow, "reproducibility"), ARM);
    let runtime = runners(&job(&workflow, "runtime"), ARM);
    assert_eq!((archive.len(), repeats.len(), runtime.len()), (1, 2, 1));
    assert!(
        repeats.iter().all(|label| *label == archive[0]),
        "{repeats:?}"
    );
    assert!(runtime[0].starts_with("macos-"), "{runtime:?}");
    for intel in ["intel", "large", "13"] {
        assert!(!runtime[0].contains(intel), "{runtime:?}");
    }
}

/// A runtime job that failed, was cancelled or found no Mac must leave no aggregate,
/// because signing takes the aggregate of a run that succeeded and nothing else.
#[test]
fn nothing_is_aggregated_or_signed_without_the_runtime_job() {
    let workflow = read(".github/workflows/release.yml");
    let runtime = job(&workflow, "runtime");
    let aggregate = job(&workflow, "aggregate");
    assert!(runtime.contains("    needs: [source, archive]\n"));
    assert!(aggregate.contains("    needs: [source, archive, runtime]\n"));
    for (name, text) in [("runtime", &runtime), ("aggregate", &aggregate)] {
        for escape in ["continue-on-error", "\n    if:", "        if:", "always()"] {
            assert!(!text.contains(escape), "{name}: {escape}");
        }
    }
    let name = "release-candidate-aggregate-${{ needs.source.outputs.candidate }}";
    assert_eq!(workflow.matches(name).count(), 1);
    assert!(aggregate.contains(name));

    for file in ["release-sign.yml", "release-publish.yml"] {
        let text = read(format!(".github/workflows/{file}"));
        let finished = r#""conclusion": (run.get("conclusion"), "success")"#;
        assert!(text.contains(finished), "{file}");
        assert!(text.contains("release-candidate-aggregate-"), "{file}");
        for part in ["release-candidate-aarch64", "release-repro-"] {
            assert!(!text.contains(part), "{file}: {part}");
        }
    }
}

/// Runs the rule itself, taken from the source, over every pair.
#[test]
fn only_an_intel_mac_may_stand_in_and_only_for_apple_silicon() {
    let source = read("xtask/src/release/candidate_inventory.rs");
    let (_, rule) = source
        .split_once("\nfn builds_on(")
        .expect("the rule about machines");
    let (rule, _) = rule.split_once("\n}\n").expect("its end");
    let folder = Folder::new();
    let program = folder.0.join("rule.rs");
    let binary = folder
        .0
        .join(format!("rule{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(
        &program,
        format!(
            "fn builds_on({rule}\n}}\nfn main() {{\n\
             for target in {:?} {{ for host in {:?} {{\n\
             if builds_on(target, host) {{ println!(\"{{target}} {{host}}\"); }} }} }} }}\n",
            [ARM, LINUX, WINDOWS],
            [
                ARM,
                INTEL,
                LINUX,
                WINDOWS,
                "aarch64-unknown-linux-gnu",
                "x86_64-apple-ios",
                "",
            ],
        ),
    )
    .expect("the program");
    let compiled = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()))
        .args(["--edition", "2021", "-o"])
        .args([&binary, &program])
        .output()
        .expect("rustc");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let output = Command::new(&binary).output().expect("the rule");
    let allowed = String::from_utf8(output.stdout).expect("text");
    assert_eq!(
        allowed.lines().collect::<Vec<_>>(),
        [
            format!("{ARM} {ARM}"),
            format!("{ARM} {INTEL}"),
            format!("{LINUX} {LINUX}"),
            format!("{WINDOWS} {WINDOWS}"),
        ]
    );

    // A machine that can start the program still has to, and both the build and every
    // later binding ask the rule.
    let code = source.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(code.contains(
        "if facts.host == *target { check_binary_identity(root, &executable, context)?; } else {"
    ));
    assert_eq!(code.matches("check_binary_identity(").count(), 2);
    assert!(code.contains("if !builds_on(target, host) ||"));
    assert!(code.contains("if !builds_on(&context.archive().target, &facts.host) { return Err("));
}

/// The value of the property, in a retained inventory with one field on each line.
fn property<'a>(inventory: &'a str, name: &str) -> &'a str {
    let (_, rest) = inventory
        .split_once(&format!("\"name\": \"{name}\","))
        .unwrap_or_else(|| panic!("no property {name}"));
    text_field(rest, "value")
}

fn text_field<'a>(json: &'a str, name: &str) -> &'a str {
    let (_, rest) = json
        .split_once(&format!("\"{name}\": \""))
        .unwrap_or_else(|| panic!("no field {name}"));
    rest.split('"').next().expect("a value")
}

/// Every published version: a machine that may build the target, and the runtime job
/// read the very program that the inventory names.
#[test]
fn every_retained_inventory_names_an_allowed_machine_and_a_program_that_ran() {
    let mut seen = 0;
    let entries = |path: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .map(|entry| entry.expect("an entry").path())
            .filter(|path| path.is_dir())
            .collect()
    };
    for version in entries(&root().join("release-evidence/runs")) {
        for candidate in entries(&version) {
            for target in [ARM, LINUX, WINDOWS] {
                let inventory = read(candidate.join(format!("{target}.cdx.json")));
                let host = property(&inventory, "ignatius:rust:host");
                assert!(
                    host == target || (target, host) == (ARM, INTEL),
                    "{}: {target} on {host}",
                    candidate.display()
                );
                let runtime = read(candidate.join(format!("runtime/{target}.json")));
                assert_eq!(text_field(&runtime, "status"), "pass");
                assert_eq!(
                    text_field(&runtime, "binary_sha256"),
                    property(&inventory, "ignatius:release:binary-sha256"),
                    "{}: {target}",
                    candidate.display()
                );
                seen += 1;
            }
        }
    }
    assert!(seen >= 3, "no retained inventory was read");
}

/// Three documents say where the archive is built. They have to follow the workflow.
#[test]
fn the_documents_name_the_machine_that_the_workflow_uses() {
    let workflow = read(".github/workflows/release.yml");
    let builder = format!("`{}`", runners(&job(&workflow, "archive"), ARM)[0]);
    let runner = format!("`{}`", runners(&job(&workflow, "runtime"), ARM)[0]);

    let release = read("docs/operations/release.md");
    let (_, section) = release
        .split_once("\n### Where the Apple silicon archive is built\n")
        .expect("the section");
    let section = section.split("\n### ").next().expect("its text");
    assert!(section.contains(&builder), "{section}");

    let compatibility = read("docs/support/compatibility.md");
    let row = compatibility
        .lines()
        .find(|line| line.starts_with(&format!("| `{ARM}` | `tar.gz` |")))
        .expect("the row of the target");
    assert!(row.contains(&builder) && row.contains(&runner), "{row}");

    let verification = read("docs/operations/verification.md");
    let (_, passage) = verification
        .split_once("What this gives up: a fault that only Apple silicon shows")
        .expect("the passage about Apple silicon");
    let passage = passage.split("\n\n").next().expect("its text");
    assert!(
        passage.contains("release.md#where-the-apple-silicon-archive-is-built"),
        "{passage}"
    );
}

#[cfg(unix)]
mod programs {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Output;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    /// Linux refuses to start a file that is open for writing, and a program that
    /// another thread starts inherits such a file for a moment. So one test at a time.
    fn alone() -> MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        ALONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn words(output: &Output) -> String {
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    }

    fn pinned_rust() -> String {
        let toolchain = read("rust-toolchain.toml");
        let (_, rest) = toolchain
            .split_once("\nchannel = \"")
            .expect("a pinned compiler");
        rest.split('"').next().expect("a version").to_owned()
    }

    /// What a right program says about itself.
    fn identity() -> String {
        format!(
            "Ignatius 9.8.7\n  source revision: {} (clean)\n  build identity:  ci/7-1\n  \
             target:          {ARM}\n  compiler:        rustc {} (0123456789 2026-07-14)\n",
            "a".repeat(40),
            pinned_rust()
        )
    }

    /// As much of Ignatius as the smoke test asks for.
    fn stand_in(identity: &str) -> Vec<u8> {
        format!(
            r#"#!/bin/sh
config="$IGNATIUS_CONFIG_DIR/config.toml"
valid() {{ grep -qx 'schema_version = 1' "$config" || exit 3; }}
case "$*" in
  'version --verbose') cat <<'IDENTITY'
{identity}IDENTITY
  ;;
  'doctor --json') echo '{{"version":"9.8.7","checks":[{{"name":"one","status":"OK"}}],"summary":{{"ok":1,"warn":0,"fail":0,"skipped":0}}}}' ;;
  'config paths') ;;
  'config init') mkdir -p "$IGNATIUS_CONFIG_DIR" && echo 'schema_version = 1' > "$config" ;;
  'config validate' | doctor) valid ;;
  'connect '*) exit 2 ;;
  '--plain connect '*) cat > /dev/null
    mkdir -p "$IGNATIUS_DATA_DIR/logs" && echo started > "$IGNATIUS_DATA_DIR/logs/ignatius.log"
    exit 4 ;;
  *) exit 99 ;;
esac
"#
        )
        .into_bytes()
    }

    /// Packs the program as the release does and hands it to the real smoke test.
    fn smoke(program: &[u8]) -> (Output, Option<String>) {
        const BUNDLE: &str = r#"
import hashlib, json, pathlib, subprocess, sys
root, packer, target = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
name = f"ignatius-9.8.7-{target}.tar.gz"
for folder in ("artefacts", "record", "evidence"):
    (root / folder).mkdir()
archive = root / "artefacts" / name
subprocess.run([sys.executable, packer, "--format", "tar.gz", "--source-dir", root / "source",
                "--binary", "ignatius", "--output", archive], check=True)
digest = hashlib.sha256(archive.read_bytes()).hexdigest()
item = {"name": name, "target": target, "checksum": digest, "size_bytes": archive.stat().st_size}
record = {"product_version": "9.8.7", "source_revision": "a" * 40, "build_identity": "ci/7-1",
          "artefacts": [item]}
(root / "record/release-record.json").write_text(json.dumps({"records": [record]}))
(root / "evidence/release-manifest.json").write_text(json.dumps({"artefacts": [item]}))
(root / "evidence/SHA256SUMS").write_text(f"{digest}  {name}\n")
"#;
        let folder = Folder::new();
        fs::create_dir(folder.0.join("source")).expect("a folder");
        let source = folder.0.join("source/ignatius");
        fs::write(&source, program).expect("the program");
        fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).expect("mode");
        let packed = Command::new("python3")
            .args(["-c", BUNDLE])
            .arg(&folder.0)
            .arg(root().join("scripts/create-release-archive.py"))
            .arg(ARM)
            .output()
            .expect("python3");
        assert!(packed.status.success(), "{}", words(&packed));
        let evidence = folder.0.join("runtime-evidence.json");
        let output = Command::new("python3")
            .arg(root().join("scripts/release-runtime-smoke.py"))
            .arg("--bundle")
            .arg(&folder.0)
            .args(["--target", ARM, "--output"])
            .arg(&evidence)
            .output()
            .expect("python3");
        (output, fs::read_to_string(evidence).ok())
    }

    #[test]
    fn the_runtime_check_passes_a_program_that_names_itself_rightly() {
        let _alone = alone();
        let (output, evidence) = smoke(&stand_in(&identity()));
        assert!(output.status.success(), "{}", words(&output));
        let evidence = evidence.expect("runtime evidence");
        assert_eq!(text_field(&evidence, "status"), "pass");
        assert_eq!(text_field(&evidence, "binary_sha256").len(), 64);
    }

    /// The build machine read these five facts before. Now only this check does.
    #[test]
    fn the_runtime_check_refuses_each_wrong_or_missing_fact() {
        let _alone = alone();
        let right = identity();
        let rust = pinned_rust();
        let other_revision = "b".repeat(40);
        for (from, to, refusal) in [
            ("Ignatius 9.8.7", "Ignatius 9.8.6", "product version"),
            ("(clean)", "(modified)", "source revision"),
            (&*"a".repeat(40), &*other_revision, "source revision"),
            ("ci/7-1", "local", "build identity"),
            (ARM, INTEL, "target"),
            (
                &*format!("rustc {rust} "),
                "rustc 1.90.0 ",
                "pinned compiler",
            ),
            // A version that only starts like the pinned one.
            (
                &*format!("rustc {rust} "),
                &*format!("rustc {rust}0 "),
                "pinned compiler",
            ),
            (
                &*format!("rustc {rust} "),
                &*format!("rustc {rust}-nightly "),
                "pinned compiler",
            ),
            ("  compiler: ", "  linker: ", "pinned compiler"),
        ] {
            let wrong = right.replace(from, to);
            assert_ne!(wrong, right, "{from}");
            let (output, evidence) = smoke(&stand_in(&wrong));
            let words = words(&output);
            assert_eq!(output.status.code(), Some(1), "{to}: {words}");
            assert!(words.contains(refusal), "{to}: {words}");
            assert_eq!(evidence, None, "{to}: evidence of a refused program");
        }
    }

    #[test]
    fn the_runtime_check_refuses_a_program_that_cannot_start_or_fails() {
        let _alone = alone();
        // The head of a program for a processor that does not exist, in both formats.
        let mut mach = vec![0xcf, 0xfa, 0xed, 0xfe, 0xff, 0xff, 0xff, 0x00];
        mach.resize(4096, 0);
        let mut elf = b"\x7fELF\x02\x01\x01".to_vec();
        elf.resize(4096, 0xff);
        for program in [mach, elf, b"#!/bin/sh\nexit 1\n".to_vec()] {
            let (output, evidence) = smoke(&program);
            assert_eq!(output.status.code(), Some(1), "{}", words(&output));
            assert_eq!(evidence, None);
        }
    }

    /// The script of the aggregate job, run for real with stand-ins for Cargo and Docker.
    #[cfg(target_os = "linux")]
    mod aggregate {
        use super::*;

        const TARGETS: [(&str, &str); 3] = [(ARM, "tar.gz"), (WINDOWS, "zip"), (LINUX, "tar.gz")];

        struct Bench {
            folder: Folder,
        }

        impl Bench {
            fn new() -> Self {
                let bench = Self {
                    folder: Folder::new(),
                };
                bench.write("checkout/Cargo.toml", "[package]\nversion = \"9.8.7\"\n");
                bench.program(
                    "bin/cargo",
                    r#"#!/bin/bash
[[ "$1 $2 $3" == '--locked xtask release' ]] || exit 98
shift 3
case "$1 ${2:-}" in
  'manifest generate')
    while [[ "$1" != --output-dir ]]; do shift; done
    mkdir -p "$2" && echo '{}' > "$2/release-manifest.json" && echo sums > "$2/SHA256SUMS" ;;
  'aggregate --output') echo '{}' > "$3" ;;
  'check '*)
    echo 'not in a publishable readiness state; requires complete evidence'
    echo 'without verified signature evidence; without verified provenance evidence'
    exit 1 ;;
esac
"#,
                );
                bench.program("bin/docker", "#!/bin/sh\nexit 0\n");
                for (target, format) in TARGETS {
                    let bundle =
                        format!("temp/ignatius-release-inputs/release-candidate-{target}-7-1");
                    let archive = format!("ignatius-9.8.7-{target}.{format}");
                    bench.write(&format!("{bundle}/artefacts/{archive}"), "archive");
                    bench.write(
                        &format!("{bundle}/record/release-record.json"),
                        &format!(
                            r#"{{"records":[{{"product_version":"9.8.7","source_revision":"{}","build_identity":"ci/7-1","target_rows":[{{"target":"{target}"}}]}}]}}"#,
                            "a".repeat(40)
                        ),
                    );
                    bench.write(&format!("{bundle}/evidence/release-manifest.json"), "{}");
                    bench.write(
                        &format!("{bundle}/evidence/SHA256SUMS"),
                        &format!("{}  {archive}\n", "d".repeat(64)),
                    );
                    bench.write(
                        &format!("{bundle}/evidence/{target}.cdx.json"),
                        &format!(
                            r#"{{"metadata":{{"properties":[{{"name":"ignatius:release:binary-sha256","value":"{}"}}]}}}}"#,
                            "c".repeat(64)
                        ),
                    );
                    bench.write(
                        &Self::receipt(target),
                        &format!(
                            r#"{{"status":"pass","target":"{target}","source_revision":"{}","build_identity":"ci/7-1","binary_sha256":"{}"}}"#,
                            "a".repeat(40),
                            "c".repeat(64)
                        ),
                    );
                }
                bench
            }

            fn receipt(target: &str) -> String {
                format!(
                    "temp/ignatius-runtime-inputs/release-runtime-{target}-7-1/runtime-evidence.json"
                )
            }

            fn write(&self, path: &str, text: &str) {
                let path = self.folder.0.join(path);
                fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
                fs::write(path, text).expect("a file");
            }

            fn program(&self, path: &str, text: &str) {
                self.write(path, text);
                let path = self.folder.0.join(path);
                fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
            }

            /// Runs the step. The second value is whether anything is left to upload.
            fn run(&self) -> (Output, bool) {
                let workflow = read(".github/workflows/release.yml");
                let (_, step) = workflow
                    .split_once(
                        "      - name: Reverify, aggregate and inspect candidate evidence\n",
                    )
                    .expect("the step");
                let (_, script) = step.split_once("        run: |\n").expect("its script");
                let (script, _) = script.split_once("\n      - name: ").expect("its end");
                let script = script
                    .lines()
                    .map(|line| line.strip_prefix("          ").unwrap_or_default())
                    .fold(String::new(), |text, line| text + line + "\n");
                self.write("step.sh", &script);
                let path = std::env::var("PATH").expect("PATH");
                let temp = self.folder.0.join("temp");
                let output = Command::new("bash")
                    .args(["--noprofile", "--norc", "-eo", "pipefail"])
                    .arg(self.folder.0.join("step.sh"))
                    .current_dir(self.folder.0.join("checkout"))
                    .env(
                        "PATH",
                        format!("{}:{path}", self.folder.0.join("bin").display()),
                    )
                    .env("RUNNER_TEMP", &temp)
                    .env("GITHUB_STEP_SUMMARY", self.folder.0.join("summary"))
                    .env("EXPECTED_REVISION", "a".repeat(40))
                    .env("CANDIDATE", "7-1")
                    .output()
                    .expect("bash");
                (
                    output,
                    temp.join("ignatius-release/aggregate/upload").exists(),
                )
            }
        }

        #[test]
        fn a_candidate_whose_programs_all_ran_is_aggregated() {
            let _alone = alone();
            let (output, upload) = Bench::new().run();
            assert!(output.status.success() && upload, "{}", words(&output));
        }

        /// For each target, because any of them may lose its check on the build machine.
        #[test]
        fn a_program_that_did_not_run_as_itself_is_never_aggregated() {
            let _alone = alone();
            let (inventoried, foreign) = ("c".repeat(64), "e".repeat(64));
            for (target, _) in TARGETS {
                for (from, to) in [
                    (&*inventoried, &*foreign),
                    ("\"binary_sha256\"", "\"other\""),
                    ("\"pass\"", "\"fail\""),
                    ("\"ci/7-1\"", "\"ci/6-1\""),
                    (&*"a".repeat(40), &*"b".repeat(40)),
                    (target, INTEL),
                ] {
                    let bench = Bench::new();
                    let path = Bench::receipt(target);
                    let receipt = read(bench.folder.0.join(&path));
                    bench.write(&path, &receipt.replace(from, to));
                    let (output, upload) = bench.run();
                    assert!(!output.status.success(), "{target}: {from} as {to}");
                    assert!(!upload, "{target}: {from} as {to}");
                }
                let bench = Bench::new();
                let receipt = bench.folder.0.join(Bench::receipt(target));
                fs::remove_dir_all(receipt.parent().expect("a folder")).expect("removed");
                let (output, upload) = bench.run();
                assert!(!output.status.success() && !upload, "{target}: no receipt");
            }
        }
    }
}
