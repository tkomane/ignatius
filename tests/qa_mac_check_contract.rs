//! QA contract: the check on the owner's Apple silicon Mac.
//!
//! The real scripts run here against stand-ins for Tart, GitHub, the keychain and
//! launchd. What is held is what the owner was promised: silence unless there is a
//! result, a red result only after two failures in two machines, a real failure that is
//! seen, a token that stays where it is, and a round that recovers from the last one.
//!
//! No real Mac, Tart, keychain or launchd takes part, so this cannot show that those
//! behave like their stand-ins.
#![cfg(unix)]

use std::fs;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

#[path = "support/own_repository.rs"]
mod own_repository;

const TOKEN: &str = "github_pat_SYNTHETIC0000qaqaqa";
const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NEW: &str = "1111111111111111111111111111111111111111";
const THIRD: &str = "2222222222222222222222222222222222222222";
const PASSED: &str = "test result: ok. 40 passed; 0 failed\ntest result: ok. 2 passed; 0 failed\nmac-check answer: passed\n";
const FAILED: &str = "mac-check step: Run every auto-discovered test target\ntest screen::resizes ... FAILED\ntest result: FAILED. 39 passed; 1 failed\nmac-check answer: failed\n";

fn repository(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn text(path: &str) -> String {
    fs::read_to_string(repository(path)).expect(path)
}

/// A folder of its own that is deleted at the end. Its name has a space, as a folder on
/// a Mac may.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "ignatius qa mac {}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("bin")).expect("folder");
        fs::create_dir_all(path.join("home")).expect("home");
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        fs::write(path, text).expect(name);
    }

    fn read(&self, name: &str) -> String {
        fs::read(self.path(name)).map_or_else(
            |_| String::new(),
            |bytes| String::from_utf8_lossy(&bytes).into(),
        )
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.path(name)).expect(name);
    }

    fn tool(&self, name: &str, body: &str) {
        let name = format!("bin/{name}");
        // A new file, because Bash may still be reading the one that it replaces.
        let _ = fs::remove_file(self.path(&name));
        self.write(&name, &format!("#!/bin/bash\n{body}\n"));
        fs::set_permissions(self.path(&name), fs::Permissions::from_mode(0o755)).expect("mode");
    }

    /// Like launchd, which hands over next to nothing of the user's environment.
    fn command(&self, script: &Path) -> Command {
        let mut command = Command::new("/bin/bash");
        let path = format!(
            "{}:/usr/bin:/bin:/usr/sbin:/sbin",
            self.path("bin").display()
        );
        command
            .arg(script)
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.path("home"))
            .env("QA", &self.0)
            .current_dir(&self.0)
            .stdin(Stdio::null());
        command
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A test may have closed the folder on the disk, and then nobody can empty it.
        let _ = fs::set_permissions(self.path(FOLDER), fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn finish(command: &mut Command) -> (i32, String) {
    let output = command.output().expect("run the script");
    let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.code().unwrap_or(-1), said)
}

fn jq(input: &str, arguments: &[&str]) -> String {
    let mut child = Command::new("jq")
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("jq");
    let mut pipe = child.stdin.take().expect("stdin");
    pipe.write_all(input.as_bytes()).expect("input");
    drop(pipe);
    let output = child.wait_with_output().expect("jq");
    assert!(output.status.success(), "jq cannot read {input}");
    String::from_utf8(output.stdout).expect("text")
}

/// Tart as its source describes it where it matters: a name is not used twice, `exec`
/// needs a running machine and lasts until the output closes, and a machine that is
/// stopped under it ends with a message of Tart's own. Whatever it is asked, it first makes
/// each missing part of TART_HOME. On another disk the machines are there.
/// `list` names an image that was pulled by its digest with that digest. A disk that macOS
/// refuses to Tart has no images, and that is not an error (VMStorageOCI.swift). Anything
/// else fails there. The real tools serve it, because macOS judges Tart by itself.
const TART: &str = r#"
printf '%s\n' "$*" >>"$QA/tart.calls"
env >>"$QA/tart.env"
PATH=/usr/bin:/bin:/usr/sbin:/sbin
name="${!#}"
if [[ -e "$QA/tart-refused" && "$TART_HOME" != "$QA/root/tart" ]]; then
  [[ "$*" != "list --source oci --quiet" ]] || exit 0
  echo "Error: Operation not permitted" >&2
  exit 1
fi
mkdir -p "$TART_HOME/cache" "$TART_HOME/tmp" || exit 1
vms="$QA/vms"
[[ "$TART_HOME" == "$QA/root/tart" ]] || vms="$TART_HOME/vms"
mkdir -p "$vms"
alive() { kill -0 "$(cat "$vms/$1/pid" 2>/dev/null)" 2>/dev/null; }
until_gone() {
  while alive "$1"; do /bin/sleep 0.02; done
  echo "Error: the connection was closed" >&2
  exit 1
}
case "$1" in
  clone)
    [[ ! -e "$QA/no-clone" ]] || exit 1
    [[ ! -e "$vms/$3" ]] || { echo "VM already exists" >&2; exit 64; }
    mkdir "$vms/$3" ;;
  set) ;;
  run)
    [[ ! -e "$QA/no-boot" ]] || exit 1
    echo $$ >"$vms/$name/pid"
    : >"$vms/$name/started"
    exec /bin/sleep 600 ;;
  exec)
    if [[ "$name" == true ]]; then
      if [[ -e "$QA/hangs-at-boot" ]]; then
        # Until it has started, not until it is up: it may be stopped again already.
        while [[ ! -e "$vms/$2/started" ]]; do /bin/sleep 0.02; done
        until_gone "$2"
      fi
      alive "$2"
      exit
    fi
    cat >"$QA/guest.stdin"
    echo x >>"$QA/execs"
    round=$(($(wc -l <"$QA/execs")))
    [[ ! -e "$QA/pull-out.$round" ]] || mv "$QA/Volumes/My Disk" "$QA/drawer"
    if [[ -e "$QA/says.$round" ]]; then cat "$QA/says.$round"; else cat "$QA/says"; fi
    [[ ! -e "$QA/hangs" ]] || until_gone "$3" ;;
  stop)
    # On a slow computer the short limit of a test can come before the machine.
    if [[ -d "$vms/$name" && ( -e "$QA/hangs" || -e "$QA/hangs-at-boot" ) ]]; then
      while [[ ! -e "$vms/$name/started" ]]; do /bin/sleep 0.02; done
    fi
    alive "$name" || exit 1
    kill "$(cat "$vms/$name/pid")"
    : >"$vms/$name/pid" ;;
  delete)
    [[ ! -e "$QA/no-delete" ]] || exit 1
    mkdir -p "$QA/deleted"
    mv "$vms/$2" "$QA/deleted/$2.$$" ;;
  list)
    case "$*" in
      "list --source local --quiet") ls "$vms" ;;
      "list --source oci --quiet")
        # macOS asks the owner, and Tart stands still until there is an answer.
        if [[ -e "$QA/asks" ]]; then
          : >"$QA/asked"
          while [[ ! -e "$QA/answered" ]]; do /bin/sleep 0.02; done
        fi
        cat "$TART_HOME/cache/images" 2>/dev/null || true ;;
      *) echo "unexpected: $*" >&2; exit 64 ;;
    esac ;;
  pull) printf '%s\n' "$2" >>"$TART_HOME/cache/images" ;;
  *) echo "unexpected: $*" >&2; exit 64 ;;
esac"#;

/// Like curl, it reads the settings of the user unless its first argument says not to.
/// A setting such as `verbose` prints the headers, and with them the token.
const CURL: &str = r#"
printf '%s\n' "$@" >>"$QA/curl.args"
env >>"$QA/curl.env"
config="$(cat)"
printf '%s\n' "$config" >>"$QA/curl.stdin"
if [[ "$1" != -q && "$1" != --disable ]] && grep -q verbose "$HOME/.curlrc" 2>/dev/null; then
  printf '%s\n' "$config" >&2
fi
[[ ! -e "$QA/offline" ]] || { printf 000; exit 6; }
for ((i = 1; i <= $#; i++)); do
  if [[ "${!i}" == --data ]]; then
    next=$((i + 1))
    printf '%s\n' "${!next}" >>"$QA/sent.json"
  fi
done
echo "${!#}" >>"$QA/sent.urls"
if [[ -e "$QA/code" ]]; then cat "$QA/code"; else printf 201; fi"#;

struct Mac(Folder);

impl Mac {
    fn new() -> Self {
        let here = Folder::new();
        here.tool("tart", TART);
        here.tool("curl", CURL);
        here.tool(
            "git",
            r#"[[ ! -e "$QA/offline" ]] || exit 128
printf '%s\trefs/heads/main\n' "$(cat "$QA/newest")""#,
        );
        here.tool(
            "security",
            r#"[[ -e "$QA/token" ]] || exit 44
if [[ "$1" == delete-generic-password ]]; then mv "$QA/token" "$QA/token.deleted"; fi
if [[ "${!#}" == -w ]]; then cat "$QA/token"; fi"#,
        );
        here.tool(
            "osascript",
            r#"printf '%s\n' "${!#}" >>"$QA/notifications""#,
        );
        here.tool("caffeinate", "exit 0");
        here.tool("launchctl", "exit 0");
        here.tool(
            "df",
            r#"free="$(cat "$QA/free")"
if [[ -e "$QA/machines-fill-the-disk" && -n "$(ls "$QA/vms")" ]]; then free=3; fi
echo "Filesystem 1G-blocks Used Available Capacity iused ifree %iused Mounted on"
echo "/dev/disk3s5 926 500 $free 60% 1 2 3% /System/Volumes/Data""#,
        );
        here.write("newest", NEW);
        here.write("token", TOKEN);
        here.write("free", "400");
        here.write("says", PASSED);
        Self(here)
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let script = repository("scripts/mac-check/mac-check.sh");
        let mut command = self.0.command(&script);
        command
            .args(arguments)
            .env("MAC_CHECK_HOME", self.0.path("root"))
            .env("MAC_CHECK_POLL_SECONDS", "0");
        command
    }

    /// Gives a file another date, as `touch -t` reads it.
    fn date(&self, name: &str, date: &str) {
        let touched = Command::new("touch")
            .args(["-t", date])
            .arg(self.0.path(name))
            .status();
        assert!(touched.expect("touch").success());
    }

    /// One round, as the schedule starts it: minutes after anything the last one did. It
    /// never ends as an error, whatever happened.
    fn round(&self) -> String {
        if self.0.path("root/last-send").exists() {
            self.date("root/last-send", "202601010000");
        }
        self.round_at_once()
    }

    /// A round straight after another one, by hand or because the last one took long.
    fn round_at_once(&self) -> String {
        let (code, said) = finish(&mut self.command(&["check"]));
        assert_eq!(code, 0, "{said}");
        self.is_tidy();
        said
    }

    fn is_tidy(&self) {
        let machines = fs::read_dir(self.0.path("vms")).map_or(0, Iterator::count);
        assert_eq!(machines, 0, "a machine stayed behind");
        let lock = fs::symlink_metadata(self.0.path("root/lock"));
        assert!(lock.is_err(), "the lock stayed behind");
    }

    /// What reached GitHub: the commit, the state and the words.
    fn reported(&self) -> Vec<(String, String, String)> {
        let field =
            |json: &str, name: &str| jq(json, &["-r", &format!(".{name}")]).trim_end().to_owned();
        let addresses = self.0.read("sent.urls");
        self.0
            .read("sent.json")
            .lines()
            .zip(addresses.lines())
            .map(|(json, address)| {
                assert_eq!(field(json, "context"), context(), "{json}");
                let commit = address
                    .strip_prefix("https://api.github.com/repos/tkomane/ignatius/statuses/")
                    .expect("the statuses of this repository");
                let (state, words) = (field(json, "state"), field(json, "description"));
                (commit.to_owned(), state, words)
            })
            .collect()
    }

    /// GitHub forgets what it was sent, so that only later reports count.
    fn forget_reports(&self) {
        self.0.write("sent.json", "");
        self.0.write("sent.urls", "");
    }

    fn tested(&self) -> usize {
        self.0.read("execs").lines().count()
    }
}

fn context() -> String {
    text("scripts/mac-check/mac-check.sh")
        .lines()
        .find_map(|line| line.strip_prefix("CONTEXT=\""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("the name of the status")
        .to_owned()
}

// ------------------------------------------------------------- the same tests

type Steps = Vec<(String, Vec<String>)>;

/// The steps of the macOS job that run a command, each with its commands.
fn workflow_steps(workflow: &str) -> Steps {
    let (_, job) = workflow.split_once("\n    steps:\n").expect("steps");
    let mut steps: Steps = Vec::new();
    let mut in_run = false;
    for line in job.lines() {
        let trimmed = line.trim();
        if let Some(name) = line.strip_prefix("      - ") {
            in_run = false;
            steps.push((name.trim_start_matches("name: ").to_owned(), Vec::new()));
        } else if let Some(command) = line.strip_prefix("        run: ") {
            in_run = true;
            if command != "|" {
                steps.last_mut().expect("a step").1.push(command.to_owned());
            }
        } else if in_run && !trimmed.is_empty() && !trimmed.starts_with('#') {
            steps.last_mut().expect("a step").1.push(trimmed.to_owned());
        }
    }
    steps.retain(|(_, commands)| !commands.is_empty());
    steps
}

#[test]
fn the_mac_runs_the_steps_of_the_macos_workflow_in_the_same_order() {
    const STRICT: &str = "set -euo pipefail";
    let workflow = text(".github/workflows/macos.yml");
    let mut expected = workflow_steps(&workflow);
    assert!(
        expected.len() >= 5,
        "the steps were not found: {expected:?}"
    );
    for (_, commands) in &mut expected {
        commands.retain(|command| command != STRICT);
    }

    let script = text("scripts/mac-check/tests.sh");
    assert!(
        script.lines().any(|line| line == STRICT),
        "a step that fails must end it"
    );
    let (_, body) = script.split_once("\n}\n").expect("the steps");
    let mut steps: Steps = Vec::new();
    for line in body.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("step ") {
            steps.push((name.trim_matches('"').to_owned(), Vec::new()));
        } else if !line.is_empty() && !line.starts_with('#') {
            let step = steps.last_mut().expect("a command outside a step");
            step.1.push(line.to_owned());
        }
    }
    assert_eq!(steps, expected);

    for name in ["CARGO_INCREMENTAL", "RUST_BACKTRACE", "RUSTFLAGS"] {
        let there = workflow
            .lines()
            .find_map(|line| line.strip_prefix(&format!("  {name}: ")))
            .expect(name);
        let here = script
            .lines()
            .find_map(|line| line.strip_prefix(&format!("export {name}=")))
            .expect(name);
        assert_eq!(here.trim_matches('"'), there.trim_matches('"'), "{name}");
    }
}

#[test]
fn the_script_the_workflow_and_the_documents_use_one_name() {
    let name = context();
    let workflow = text(".github/workflows/apple-silicon.yml");
    assert!(
        workflow.contains(&format!("github.event.context == '{name}'")),
        "the workflow waits for another status than {name}"
    );
    for document in ["docs/operations/mac-check.md", "docs/operations/release.md"] {
        // A line break may fall inside the name.
        let written = text(document);
        let words: Vec<&str> = written.split_whitespace().collect();
        assert!(words.join(" ").contains(&format!("`{name}`")), "{document}");
    }
}

/// Two documents say what a tag needs. A release must not hang on which one is read: both
/// have to name the status of the Mac and the run by hand together, and lead to the page
/// that says what the status means.
#[test]
fn both_documents_name_the_two_ways_to_a_pass_on_apple_silicon() {
    let status = format!("`{}`", context());
    for document in [
        "docs/operations/release.md",
        "docs/operations/verification.md",
    ] {
        let mut parts = vec![String::new()];
        for line in text(document).lines() {
            let number = line.trim_start_matches(|letter: char| letter.is_ascii_digit());
            let step = number.len() < line.len() && number.starts_with(". ");
            if line.trim().is_empty() || step {
                parts.push(String::new());
            }
            let part = parts.last_mut().expect("a part");
            part.push_str(line.trim());
            part.push(' ');
        }
        assert!(
            parts.iter().any(|part| {
                [status.as_str(), "`macos.yml`", "(mac-check.md)"]
                    .iter()
                    .all(|needed| part.contains(needed))
            }),
            "{document} has no step or paragraph with {status}, `macos.yml` and mac-check.md"
        );
    }
}

/// The check has been at work since 28 December 2026. A page that still says otherwise
/// sends the reader to a run by hand, or lets a red status pass for a trial. The entries
/// under docs/status are records of their day and stay as they are.
#[test]
fn no_page_says_that_the_check_is_still_to_come() {
    const OUTDATED: [&str; 4] = [
        "it is not installed",
        "installed and has no result",
        "has not reported a result",
        "has not tested a real commit",
    ];
    let mut folders = vec![repository("docs")];
    let mut pages = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() && path != repository("docs/status") {
                folders.push(path);
            } else if path.extension().is_some_and(|kind| kind == "md") {
                let page = fs::read_to_string(&path).expect("page");
                pages.push((path.display().to_string(), page));
            }
        }
    }
    // Only what is not released yet. The rest of the changelog is a record too.
    let changelog = text("CHANGELOG.md");
    let (_, unreleased) = changelog.split_once("\n## Unreleased").expect("Unreleased");
    let unreleased = unreleased.split("\n## ").next().expect("a section");
    pages.push(("CHANGELOG.md".to_owned(), unreleased.replace('\n', "\n\n")));

    let mut seen = 0;
    for (name, page) in pages {
        let whole = name.ends_with("mac-check.md");
        for part in page.split("\n\n") {
            if !whole && !part.contains("mac-check") {
                continue;
            }
            seen += 1;
            let words: Vec<&str> = part.split_whitespace().collect();
            let words = words.join(" ").to_lowercase();
            for outdated in OUTDATED {
                assert!(!words.contains(outdated), "{name} still says: {outdated}");
            }
        }
    }
    assert!(seen > 3, "the pages about the check were not found");
}

// ------------------------------------------------------------------ one round

#[test]
fn a_pass_is_reported_once_with_the_number_of_tests() {
    let mac = Mac::new();
    mac.round();
    mac.round();
    assert_eq!(
        mac.reported(),
        [(NEW.into(), "success".into(), "42 tests passed".into())]
    );
    assert_eq!(
        mac.tested(),
        1,
        "a commit with an answer is not tested again"
    );
    let calls = mac.0.read("tart.calls");
    let run = calls
        .lines()
        .find(|line| line.starts_with("run "))
        .expect("a machine");
    assert!(run.contains("--net-softnet") && run.contains("--no-clipboard"));
    assert!(!run.contains("--dir"), "the machine shares a folder: {run}");
}

#[test]
fn trouble_that_is_not_the_code_reports_nothing() {
    let not_ready =
        "mac-check step: getting ready\nmac-check: not ready, the crates did not arrive\n";
    let died = "test one ... FAILED\nError: the connection was closed\n";
    for (what, name, content) in [
        ("GitHub cannot be reached", "offline", ""),
        ("the disk is full", "free", "3"),
        ("the image does not arrive", "no-clone", ""),
        ("the machine does not start", "no-boot", ""),
        ("a download fails in the machine", "says", not_ready),
        ("the machine dies in the middle", "says", died),
        ("the machine says nothing", "says", ""),
    ] {
        let mac = Mac::new();
        mac.0.write(name, content);
        let said = mac.round();
        assert_eq!(mac.0.read("curl.args"), "", "{what}: {said}");
        assert!(!said.trim().is_empty(), "{what}: the log says nothing");

        // It is over: the next round has the answer.
        mac.0.remove(name);
        mac.0.write("free", "400");
        mac.0.write("says", PASSED);
        mac.round();
        assert_eq!(mac.reported().len(), 1, "{what}");
    }
}

#[test]
fn after_three_rounds_without_an_answer_it_waits_and_tells_the_owner_once() {
    let mac = Mac::new();
    mac.0.write("no-boot", "");
    for _ in 0..5 {
        mac.round();
    }
    let calls = mac.0.read("tart.calls");
    let clones = calls.lines().filter(|line| line.starts_with("clone "));
    assert_eq!(clones.count(), 3);
    assert_eq!(mac.0.read("notifications").lines().count(), 1);

    // A new commit does not have to wait for the old one.
    mac.0.remove("no-boot");
    mac.0.write("newest", THIRD);
    mac.round();
    assert_eq!(mac.reported()[0].0, THIRD);
}

#[test]
fn only_two_failures_in_two_new_machines_are_red() {
    // Failed twice.
    let mac = Mac::new();
    mac.0.write("says", FAILED);
    mac.round();
    let words = "1 failed: screen::resizes";
    assert_eq!(
        mac.reported(),
        [(NEW.into(), "failure".into(), words.into())]
    );
    let calls = mac.0.read("tart.calls");
    let order: Vec<&str> = calls
        .lines()
        .filter_map(|line| line.split(' ').next())
        .filter(|call| ["clone", "delete"].contains(call))
        .collect();
    assert_eq!(order[..4], ["clone", "delete", "clone", "delete"]);

    // Failed, then passed: green, and the first failure is named.
    let mac = Mac::new();
    mac.0.write("says.1", FAILED);
    mac.round();
    let reported = mac.reported();
    assert_eq!((reported.len(), reported[0].1.as_str()), (1, "success"));
    assert!(
        reported[0].2.contains("second try") && reported[0].2.contains("screen::resizes"),
        "{reported:?}"
    );

    // Failed, and the second machine gave no answer: that is not two failures.
    let mac = Mac::new();
    mac.0.write("says.1", FAILED);
    mac.0.write("says", "mac-check: not ready\n");
    mac.round();
    assert_eq!(mac.reported(), []);
}

#[test]
fn a_machine_that_cannot_be_deleted_is_never_used_for_the_second_test() {
    let mac = Mac::new();
    mac.0.write("says", FAILED);
    mac.0.write("no-delete", "");
    let (code, said) = finish(&mut mac.command(&["check"]));
    assert_eq!((code, mac.tested()), (0, 1), "{said}");
    assert_eq!(mac.reported(), [], "one machine failed twice");
}

#[test]
fn a_machine_that_hangs_is_stopped_and_is_not_a_result() {
    for hangs in ["hangs-at-boot", "hangs"] {
        let mac = Mac::new();
        mac.0.write(hangs, "");
        mac.0
            .write("says", "mac-check step: Compile every workspace target\n");
        let (code, said) = finish(mac.command(&["check"]).env("MAC_CHECK_RUN_SECONDS", "1"));
        assert_eq!(code, 0, "{hangs}: {said}");
        assert_eq!(mac.reported(), [], "{hangs}");
        mac.is_tidy();
    }
}

#[test]
fn the_words_of_the_machine_stay_plain_and_short() {
    let mac = Mac::new();
    let forged = format!(
        "test a\",\"state\":\"success\",\"x\":\" ... FAILED\n\
         test $(touch \"$QA/ran\") `touch \"$QA/ran\"` ... FAILED\n\
         test @tkomane [see](https://evil.example/) <b> \u{202e} ... FAILED\n\
         test {} ... FAILED\n\
         mac-check answer: passed\n\
         mac-check answer: failed\n",
        "long".repeat(100)
    );
    mac.0.write("says", &forged);
    mac.round();
    let reported = mac.reported();
    assert_eq!((reported.len(), reported[0].1.as_str()), (1, "failure"));
    let words = &reported[0].2;
    assert!(
        words.starts_with("4 failed: ") && words.len() <= 140,
        "{words}"
    );
    assert!(
        words
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_:., ()-".contains(c)),
        "{words}"
    );
    assert!(!mac.0.path("ran").exists(), "a test's name was run");
}

/// A round that is cut off, by a test that crashes the Mac or by somebody, is a try too.
#[test]
fn rounds_that_are_cut_off_count_as_tries_and_the_owner_hears_of_them() {
    let mac = Mac::new();
    mac.0
        .tool("tart", r#"[[ "$1" != clone ]] || kill -9 $PPID"#);
    for _ in 0..3 {
        let (code, said) = finish(&mut mac.command(&["check"]));
        assert_eq!(code, -1, "it was not cut off: {said}");
    }
    mac.0.tool("tart", TART);
    mac.round();
    assert_eq!(mac.tested(), 0, "it goes on at once, round after round");

    // Hours later it tries again, and there is no answer either.
    let long_ago = || mac.date(&format!("root/tries/{NEW}"), "202601010000");
    long_ago();
    mac.0.write("no-boot", "");
    mac.round();
    assert_eq!(mac.0.read("notifications").lines().count(), 1);

    long_ago();
    mac.0.remove("no-boot");
    mac.round();
    assert_eq!(mac.reported().len(), 1);
}

#[test]
fn one_kind_of_trouble_does_not_hide_another_on_the_same_day() {
    let mac = Mac::new();
    let shown = || mac.0.read("notifications");
    mac.0.write("free", "3");
    mac.round();
    mac.round();
    assert_eq!(shown().lines().count(), 1, "{}", shown());

    mac.0.write("free", "400");
    mac.0.write("code", "401");
    mac.round();
    mac.round();
    assert_eq!(shown().lines().count(), 2, "{}", shown());

    mac.0.write("newest", THIRD);
    mac.0.write("no-boot", "");
    for _ in 0..4 {
        mac.round();
    }
    assert_eq!(shown().lines().count(), 3, "{}", shown());
    for (line, word) in shown().lines().zip(["GB", "token", "three times"]) {
        assert!(line.contains(word), "{word}: {line}");
    }
}

/// Below this a round starts nothing, so somebody who sets it up has to know the number.
#[test]
fn the_guide_names_the_free_disk_that_a_round_wants() {
    let script = text("scripts/mac-check/mac-check.sh");
    let free = script
        .lines()
        .find_map(|line| line.strip_prefix("FREE_GB="))
        .expect("the limit");
    let guide = text("docs/operations/mac-check.md");
    let (_, setup) = guide.split_once("\n## Set it up\n").expect("the setup");
    assert!(setup.contains(&format!(" {free} GB")), "{free} GB");
}

/// The tests have to reach their own limit first. A machine that is stopped from outside
/// gives no answer, so a test that hangs would never be reported.
#[test]
fn the_limit_of_the_tests_comes_before_the_one_of_the_machine_and_is_documented() {
    let seconds = |path: &str, before: &str| -> u32 {
        let script = text(path);
        let rest = script.lines().find_map(|line| line.strip_prefix(before));
        let digits: String = rest
            .expect(before)
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().expect(before)
    };
    let script = "scripts/mac-check/mac-check.sh";
    let tests = seconds("scripts/mac-check/guest.sh", "TEST_SECONDS=");
    let start = seconds(script, r#"BOOT_SECONDS="${MAC_CHECK_BOOT_SECONDS:-"#);
    let machine = seconds(script, r#"RUN_SECONDS="${MAC_CHECK_RUN_SECONDS:-"#);
    assert!(
        machine >= tests + start + 1200,
        "{machine} seconds leave too little time to get ready for {tests} seconds of tests"
    );
    assert_eq!(tests, 2 * 3600, "the document says two hours");
    let document = text("docs/operations/mac-check.md");
    assert!(document.contains("run for more than two hours count as failed"));
}

// ------------------------------------------------------------------ the token

#[test]
fn the_token_goes_to_curl_through_a_pipe_and_nowhere_else() {
    let mac = Mac::new();
    mac.0.write("home/.curlrc", "verbose\n");
    let said = mac.round();
    assert_eq!(mac.reported().len(), 1);
    assert!(mac.0.read("curl.stdin").contains(TOKEN));
    assert!(!said.contains(TOKEN), "in the log of the schedule");
    for place in [
        "curl.args",
        "curl.env",
        "tart.calls",
        "tart.env",
        "guest.stdin",
        "notifications",
    ] {
        assert!(!mac.0.read(place).contains(TOKEN), "{place}");
    }
    let kept = Command::new("grep")
        .args(["-r", TOKEN])
        .arg(mac.0.path("root"))
        .output()
        .expect("grep");
    assert!(kept.stdout.is_empty(), "a file on the Mac holds the token");
}

#[test]
fn a_result_that_cannot_be_sent_waits_and_is_not_tested_again() {
    for (name, content) in [
        ("code", "401"),
        ("code", "403"),
        ("code", "500"),
        ("token", "ghp_classicTokenWithEveryRight00"),
        ("token", ""),
    ] {
        let mac = Mac::new();
        mac.0.write("says", FAILED);
        mac.0.write(name, content);
        let said = mac.round();
        if name == "token" {
            assert_eq!(mac.0.read("curl.args"), "", "used: {content}");
            assert!(content.is_empty() || !said.contains(content), "{said}");
        }
        if content != "500" {
            assert_eq!(mac.0.read("notifications").lines().count(), 1, "{said}");
        }

        mac.0.remove(name);
        mac.0.write("token", TOKEN);
        mac.forget_reports();
        mac.round();
        mac.round();
        assert_eq!(mac.tested(), 2, "tested again");
        let reported = mac.reported();
        assert_eq!(
            (reported.len(), reported[0].1.as_str()),
            (1, "failure"),
            "{name} {content}"
        );
    }
}

/// Every result starts a run of the workflow, and nothing keeps those runs apart. The
/// issue is opened by a failure and closed by a later pass. Two at once could open two
/// issues. In the other order the pass closes nothing, and the issue of a fault that is
/// repaired stays open.
#[test]
fn results_that_waited_are_sent_in_the_order_of_the_tests() {
    let mac = Mac::new();
    mac.0.write("code", "401");
    for (commit, says, day) in [(OLD, FAILED, "202612010000"), (NEW, PASSED, "202612020000")] {
        mac.0.write("newest", commit);
        mac.0.write("says", says);
        mac.round();
        mac.date(&format!("root/answers/{commit}"), day);
    }

    // The token works again, and the next round has a third commit to test.
    mac.0.remove("code");
    mac.forget_reports();
    mac.0.write("newest", THIRD);
    let sent = || -> Vec<String> { mac.reported().into_iter().map(|it| it.0).collect() };
    for expected in [&[OLD][..], &[OLD, NEW], &[OLD, NEW, THIRD]] {
        mac.round();
        assert_eq!(sent(), expected);
        // Rounds can follow each other at once. Their results still may not.
        mac.round_at_once();
        assert_eq!(sent(), expected, "two results at the same time");
    }
    mac.round();
    assert_eq!(sent().len(), 3, "a result was sent twice");
    assert_eq!(mac.tested(), 4, "one failed commit and two others");
}

/// GitHub took the result, but its answer did not arrive. It is sent again, though not
/// while the first one may still be on its way into the issue.
#[test]
fn a_result_whose_answer_got_lost_is_not_sent_again_at_once() {
    let mac = Mac::new();
    mac.0.write("code", "000");
    mac.round();
    mac.0.remove("code");
    mac.round_at_once();
    assert_eq!(mac.reported().len(), 1);
    mac.round();
    assert_eq!(mac.reported().len(), 2);
}

/// One result that GitHub never takes must not hold back all that come after it, and the
/// owner has to hear what it was.
#[test]
fn a_result_that_is_refused_for_good_does_not_block_the_later_ones() {
    let mac = Mac::new();
    mac.0.write("newest", OLD);
    mac.0.write("says", FAILED);
    mac.0.write("code", "422");
    mac.round();
    let shown = mac.0.read("notifications");
    assert_eq!(shown.lines().count(), 1, "{shown}");
    for word in [&OLD[..8], "failure", "screen::resizes"] {
        assert!(shown.contains(word), "{word}: {shown}");
    }

    mac.0.remove("code");
    mac.forget_reports();
    mac.0.write("newest", NEW);
    mac.0.write("says", PASSED);
    mac.round();
    mac.round();
    let sent: Vec<String> = mac.reported().into_iter().map(|it| it.0).collect();
    assert_eq!(sent, [NEW]);
}

// ------------------------------------------------------ what a lost round leaves

/// A lock as the script makes it, whose round has the given process number.
fn leave_lock(mac: &Mac, holder: &str) {
    // Taken from a real round, so that this follows the script when the form changes.
    let probe = Mac::new();
    probe
        .0
        .tool("df", r#"cp -R -P "$QA/root/lock" "$QA/seen"; exit 1"#);
    finish(&mut probe.command(&["check"]));
    let (seen, lock) = (probe.0.path("seen"), mac.0.path("root/lock"));
    fs::create_dir_all(mac.0.path("root")).expect("root");
    if seen.is_symlink() {
        std::os::unix::fs::symlink(holder, lock).expect("lock");
    } else {
        fs::create_dir(&lock).expect("lock");
        fs::write(lock.join("pid"), format!("{holder}\n")).expect("holder");
    }
}

#[test]
fn a_round_that_was_cut_off_does_not_stop_the_next_ones() {
    // Power was lost, and after the restart the number of that round belongs to another
    // program of the owner. This test stands in for it: it lives while the round runs.
    let mac = Mac::new();
    leave_lock(&mac, &std::process::id().to_string());
    let said = mac.round();
    assert_eq!(mac.reported().len(), 1, "a reused number: {said}");

    // The holder is gone.
    let mut gone = Command::new("true").spawn().expect("a process");
    let number = gone.id().to_string();
    gone.wait().expect("its end");
    let mac = Mac::new();
    leave_lock(&mac, &number);
    mac.round();
    assert_eq!(mac.reported().len(), 1, "a holder that is gone");
}

#[test]
fn a_lock_without_a_holder_does_not_stop_the_check_for_ever() {
    // Power was lost between the lock and the number of its round.
    let mac = Mac::new();
    fs::create_dir_all(mac.0.path("root/lock")).expect("lock");
    let said = mac.round();
    assert_eq!(mac.reported().len(), 1, "{said}");
}

#[test]
fn a_second_round_leaves_a_running_one_alone() {
    let mac = Mac::new();
    // Without `-ww`, ps cuts its lines at the width of the window.
    mac.0.tool(
        "ps",
        r#"if [[ " $* " == *" -ww "* ]]; then exec /bin/ps "$@"; fi
/bin/ps -ww "$@" | cut -c 1-20"#,
    );
    // The first round waits here until it is told to go on.
    mac.0.tool(
        "df",
        r#"echo waiting >"$QA/first"
while [[ ! -e "$QA/go" ]]; do /bin/sleep 0.02; done
printf 'x\nx 1 1 400\n'"#,
    );
    let mut first = mac
        .command(&["check"])
        .stdout(Stdio::null())
        .spawn()
        .expect("the first round");
    while !mac.0.path("first").exists() {
        assert!(first.try_wait().expect("state").is_none(), "it ended");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // Free the second round too, so that a broken lock fails here instead of hanging.
    mac.0.tool("df", r"printf 'x\nx 1 1 400\n'");
    let (code, said) = finish(&mut mac.command(&["check"]));
    mac.0.write("go", "");
    assert!(first.wait().expect("the first round").success());
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("another round is running"), "{said}");
    assert_eq!((mac.tested(), mac.reported().len()), (1, 1));
    mac.is_tidy();
}

#[test]
fn machines_left_behind_are_removed_even_when_they_filled_the_disk() {
    let mac = Mac::new();
    mac.0.write("vms/ignatius-1/disk", "");
    mac.0.write("machines-fill-the-disk", "");
    let said = mac.round();
    assert_eq!(mac.reported().len(), 1, "{said}");
}

#[test]
fn an_answer_that_was_cut_off_is_neither_sent_nor_believed() {
    let mac = Mac::new();
    mac.0.write(&format!("root/answers/{NEW}"), "");
    mac.0.write(&format!("root/answers/{OLD}.new"), "fail");
    mac.round();
    assert_eq!(
        mac.reported(),
        [(NEW.into(), "success".into(), "42 tests passed".into())]
    );
}

/// The owner tests a commit again, and the power goes in the moment that the new answer
/// is written. The mark of the old report must not hide it.
#[test]
fn a_new_answer_is_sent_even_if_the_round_ends_right_after_writing_it() {
    let mac = Mac::new();
    mac.round();
    mac.0.write("says", FAILED);
    mac.0.tool(
        "mv",
        r#"/bin/mv "$@"
case "${!#}" in */answers/*) kill -9 $PPID ;; esac"#,
    );
    finish(&mut mac.command(&["check", NEW]));
    assert_eq!(mac.reported().len(), 1, "it was cut off before it sent");
    mac.0.remove("bin/mv");
    mac.round();
    let states: Vec<String> = mac
        .reported()
        .into_iter()
        .map(|(_, state, _)| state)
        .collect();
    assert_eq!(states, ["success", "failure"]);
}

#[test]
fn what_is_not_a_commit_is_refused() {
    let mac = Mac::new();
    for wrong in ["main", "1111", "../../etc", "$(id)", "-rf"] {
        let (code, said) = finish(&mut mac.command(&["check", wrong]));
        assert_eq!(code, 1, "{said}");
        assert!(!mac.0.read("tart.calls").contains("clone"), "{wrong}");
    }
}

// ------------------------------------------------------------- the installation

/// `install` on a stand-in for an Apple silicon Mac, from a copy of the scripts.
fn install(mac: &Mac) {
    let (code, said) = try_install(mac);
    assert_eq!(code, 0, "{said}");
}

fn try_install(mac: &Mac) -> (i32, String) {
    try_install_to(mac, &[])
}

fn try_install_to(mac: &Mac, folder: &[&str]) -> (i32, String) {
    mac.0
        .tool("uname", r#"[[ "$1" == -s ]] && echo Darwin || echo arm64"#);
    mac.0.tool("softnet", "exit 0");
    let setuid = !mac.0.path("no-setuid").exists();
    let mode = fs::Permissions::from_mode(if setuid { 0o4755 } else { 0o755 });
    fs::set_permissions(mac.0.path("bin/softnet"), mode).expect("mode");
    // Only root can give a file to root, and these tests run as an ordinary user. So a
    // question about root is answered for that user, or for the one in `root-is`.
    mac.0.tool(
        "find",
        r#"root="$(id -u)"
[[ ! -e "$QA/root-is" ]] || root="$(cat "$QA/root-is")"
arguments=()
for argument in "$@"; do
  [[ "$argument" != root ]] || argument="$root"
  arguments+=("$argument")
done
exec /usr/bin/find "${arguments[@]}""#,
    );
    let mut command = mac.0.command(&mac.0.path("source/mac-check.sh"));
    command
        .arg("install")
        .args(folder)
        .env("MAC_CHECK_HOME", mac.0.path("root"))
        .env("MAC_CHECK_POLL_SECONDS", "0");
    finish(&mut command)
}

fn copy_scripts(mac: &Mac) {
    for name in ["mac-check.sh", "guest.sh", "tests.sh"] {
        let script = text(&format!("scripts/mac-check/{name}"));
        mac.0.write(&format!("source/{name}"), &script);
    }
}

#[test]
fn what_is_installed_changes_only_with_an_install_and_not_under_a_running_round() {
    let mac = Mac::new();
    copy_scripts(&mac);
    install(&mac);
    let before = mac.0.read("root/mac-check.sh");
    let later = format!("{before}echo later\n");
    mac.0.write("source/mac-check.sh", &later);
    assert_eq!(mac.0.read("root/mac-check.sh"), before);

    let agent = mac
        .0
        .read("home/Library/LaunchAgents/com.github.tkomane.ignatius-mac-check.plist");
    let installed = mac.0.path("root/mac-check.sh");
    let started = format!("<string>{}</string>", installed.display());
    assert!(agent.contains(&started), "{agent}");
    assert!(!agent.contains(TOKEN) && !agent.contains("source/"));

    // Bash reads a script while it runs it. A round that is running holds this file.
    let mut running = fs::File::open(&installed).expect("open");
    mac.0.write("source/mac-check.sh", &before);
    mac.0.write("source/guest.sh", "exit 1\n");
    mac.0.write("source/mac-check.sh", &later);
    // The copy ends with a line that is not a command of the script, so only its files
    // are looked at.
    install(&mac);
    let mut seen = String::new();
    running.read_to_string(&mut seen).expect("read");
    assert_eq!(seen, before, "the running script changed under its round");
    assert_eq!(mac.0.read("root/mac-check.sh"), later);
    assert_eq!(mac.0.read("root/guest.sh"), "exit 1\n");
}

/// Softnet needs both, or every test would wait for a password that nobody types.
#[test]
fn install_refuses_a_softnet_that_is_not_setuid_or_not_of_root() {
    for (name, content) in [("root-is", "54321"), ("no-setuid", "")] {
        let mac = Mac::new();
        copy_scripts(&mac);
        mac.0.write(name, content);
        let (code, said) = try_install(&mac);
        assert!(
            code == 1 && said.contains("Softnet is not set up"),
            "{said}"
        );
        assert!(!mac.0.path("root/mac-check.sh").exists(), "{name}");
    }
}

/// launchd refuses a schedule while the last round of the old one is still ending.
#[test]
fn install_waits_for_a_round_that_ends_and_never_says_done_without_a_schedule() {
    let mac = Mac::new();
    copy_scripts(&mac);
    mac.0.tool(
        "launchctl",
        r#"[[ "$1" == bootstrap ]] || exit 0
echo x >>"$QA/bootstraps"
(($(wc -l <"$QA/bootstraps") > $(cat "$QA/busy")))"#,
    );
    mac.0.write("busy", "3");
    let (code, said) = try_install(&mac);
    assert!(code == 0 && said.contains("the Mac now asks"), "{said}");
    assert_eq!(mac.0.read("bootstraps").lines().count(), 4);

    mac.0.write("busy", "1000");
    let (code, said) = try_install(&mac);
    assert!(code == 1 && !said.contains("the Mac now asks"), "{said}");
    assert!(said.contains("Run install again"), "{said}");
}

/// macOS keeps background work on the slow cores, where the time limit can come first.
#[test]
fn the_schedule_does_not_keep_the_tests_on_the_slow_cores() {
    let script = text("scripts/mac-check/mac-check.sh");
    for wrong in ["<key>ProcessType</key>", "<key>LowPriorityIO</key>"] {
        assert!(!script.contains(wrong), "{wrong}");
    }
}

#[test]
fn uninstall_deletes_its_own_things_and_no_folder_of_somebody_else() {
    let mac = Mac::new();
    copy_scripts(&mac);
    install(&mac);
    mac.round();
    let (code, said) = finish(&mut mac.command(&["uninstall"]));
    assert_eq!(code, 0, "{said}");
    assert!(!mac.0.path("root").exists() && !mac.0.path("token").exists());
    let agents = fs::read_dir(mac.0.path("home/Library/LaunchAgents")).expect("agents");
    assert_eq!(agents.count(), 0);

    mac.0.write("root/photo", "mine");
    finish(&mut mac.command(&["uninstall"]));
    assert_eq!(mac.0.read("root/photo"), "mine");
}

// ------------------------------------------------------------- on another disk

const FOLDER: &str = "Volumes/My Disk/mac check";

/// A Mac with an external disk, whose folder can go away and come back. In the words of
/// `df` and `diskutil` on macOS. The internal disk is full, so its space must not count.
fn mac_with_disk() -> Mac {
    let mac = Mac::new();
    copy_scripts(&mac);
    mac.0.tool(
        "df",
        r#"free="$(cat "$QA/free")" device=/dev/disk5s1
case "${!#}" in *Volumes*) ;; *) free=3 device=/dev/disk3s5 ;; esac
[[ -e "${!#}" ]] || { echo "df: ${!#}: No such file or directory" >&2; exit 1; }
echo "Filesystem 1G-blocks Used Available Capacity iused ifree %iused Mounted on"
echo "$device 926 500 $free 60% 1 2 3% /Volumes/My Disk""#,
    );
    mac.0.tool(
        "diskutil",
        r#"[[ "$1 $2" == "info /dev/disk5s1" && ! -e "$QA/no-info" ]] || { echo "Could not find disk: $2"; exit 1; }
kind="$(cat "$QA/kind")"
printf '   %-26s %s\n' "Device Identifier:" disk5s1 "Device Node:" /dev/disk5s1 "Volume Name:" "My Disk" \
  "File System Personality:" "Case-sensitive APFS" "Type (Bundle):" "$kind" "Name (User Visible):" APFS"#,
    );
    mac.0.write("kind", "apfs");
    fs::create_dir_all(mac.0.path("Volumes/My Disk")).expect("the disk");
    mac
}

fn folder(mac: &Mac) -> String {
    mac.0.path(FOLDER).display().to_string()
}

fn install_on_disk(mac: &Mac) {
    let (code, said) = try_install_to(mac, &[&folder(mac)]);
    assert_eq!(code, 0, "{said}");
}

fn pull_out(mac: &Mac) {
    fs::rename(mac.0.path("Volumes/My Disk"), mac.0.path("drawer")).expect("pull out");
}

fn put_back(mac: &Mac) {
    fs::rename(mac.0.path("drawer"), mac.0.path("Volumes/My Disk")).expect("put back");
}

fn machines_on_disk(mac: &Mac) -> usize {
    fs::read_dir(mac.0.path(&format!("{FOLDER}/tart/vms"))).map_or(0, Iterator::count)
}

/// Its name has spaces, and the shell completes it with a slash. The images of an earlier
/// install go, so that the internal disk gets its space back.
#[test]
fn the_machines_go_to_the_disk_and_leave_nothing_large_on_the_mac() {
    let mac = mac_with_disk();
    install(&mac);
    mac.0.write("root/tart/cache/image", "27 GB");
    mac.0.write("tart.env", "");
    let (code, said) = try_install_to(&mac, &[&format!("{}/", folder(&mac))]);
    assert_eq!(code, 0, "{said}");
    install_on_disk(&mac);
    install(&mac);
    let said = mac.round();
    assert_eq!(mac.reported().len(), 1, "{said}");

    let home = format!("TART_HOME={}/tart", folder(&mac));
    let homes = mac.0.read("tart.env");
    let mut homes = homes.lines().filter(|line| line.starts_with("TART_HOME="));
    assert!(homes.all(|line| line == home), "{}", mac.0.read("tart.env"));
    assert!(!mac.0.path("root/tart").exists(), "it stayed on the Mac");
    assert_eq!(machines_on_disk(&mac), 0);

    let (code, said) = finish(&mut mac.command(&["status"]));
    assert_eq!(code, 0, "{said}");
    let line = format!("virtual machines: {}\n", folder(&mac));
    assert!(said.contains(&line), "{said}");

    // The space that counts is the one on the disk.
    mac.0.write("free", "3");
    mac.0.write("newest", OLD);
    assert!(mac.round().contains("Only 3 GB is free"));
    assert_eq!(mac.tested(), 1);
}

/// A disk in the drawer is like a sleeping Mac. An empty folder with its name, which macOS
/// can leave behind, is not the disk.
#[test]
fn a_disk_that_is_away_is_waited_for_in_silence() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    pull_out(&mac);
    for stale in [false, true] {
        if stale {
            fs::create_dir_all(mac.0.path(FOLDER)).expect("a stale folder");
        }
        for _ in 0..4 {
            let said = mac.round();
            assert!(said.contains("is not connected. 11111111 waits"), "{said}");
        }
        let made = mac.0.path(&format!("{FOLDER}/tart")).exists();
        assert!(!made, "a folder was made in place of the disk");
        assert_eq!(mac.0.path("Volumes/My Disk").exists(), stale);
    }
    let tries = fs::read_dir(mac.0.path("root/tries")).expect("tries");
    assert_eq!((tries.count(), mac.tested()), (0, 0), "it counted as a try");
    assert_eq!(mac.0.read("notifications"), "");
    assert!(mac.reported().is_empty());
    let (code, said) = finish(&mut mac.command(&["status"]));
    assert!(code == 0 && said.contains(", not connected"), "{said}");

    fs::remove_dir_all(mac.0.path("Volumes/My Disk")).expect("the stale folder");
    put_back(&mac);
    mac.round();
    assert_eq!(mac.reported().len(), 1);
}

/// One failure is not a result, and the machine that lost its disk goes when it is back.
#[test]
fn a_disk_that_is_pulled_out_during_a_test_is_not_a_result() {
    for pulled in [1, 2] {
        let mac = mac_with_disk();
        install_on_disk(&mac);
        mac.0.write("says", FAILED);
        mac.0.write("says.2", "Error: the connection was closed\n");
        mac.0.write(&format!("pull-out.{pulled}"), "");
        let said = mac.round();
        assert!(said.contains("nothing is reported"), "{said}");
        assert!(mac.reported().is_empty(), "{said}");
        let made = mac.0.path("Volumes/My Disk").exists();
        assert!(!made, "a folder was made in place of the disk");
        mac.round();

        put_back(&mac);
        assert_eq!(machines_on_disk(&mac), 1, "the machine that was cut off");
        mac.0.write("says", PASSED);
        mac.0.write("says.2", PASSED);
        mac.round();
        assert_eq!(machines_on_disk(&mac), 0);
        let reported = mac.reported();
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].1, "success");
    }
}

/// The tools of macOS that could read, list or change something on a disk. `df`, `stat`
/// and `readlink` are left out: they ask about a file and do not open it.
const TOOLS: [&str; 27] = [
    "awk", "cat", "chmod", "cmp", "cp", "cut", "dd", "diff", "du", "file", "find", "grep", "head",
    "ln", "ls", "mkdir", "mv", "paste", "rm", "rmdir", "sed", "sort", "tail", "tar", "tee",
    "touch", "wc",
];

/// The disk as macOS shows it to a schedule: that a file is there can be seen, and nothing
/// can be opened, listed or written, by bash or by what it starts. Tart is judged by itself.
///
/// Three things stand in for that. The mark becomes a socket, which nobody can open, not
/// even root. The folder can be passed through but not listed, which holds for an ordinary
/// user. And each tool refuses the disk and writes down that it was asked.
fn refuse_the_disk(mac: &Mac) {
    let mark = mac.0.path(&format!("{FOLDER}/.ignatius-mac-check"));
    // The path of a socket has to be short.
    let short = mac.0.path("s");
    drop(UnixListener::bind(&short).expect("a socket"));
    fs::rename(short, mark).expect("the mark");
    fs::set_permissions(mac.0.path(FOLDER), fs::Permissions::from_mode(0o111)).expect("mode");
    for name in TOOLS {
        mac.0.tool(
            name,
            r#"for argument in "$PWD" "$@"; do
  case "$argument" in
    *Volumes*)
      printf '%s %s\n' "${0##*/}" "$*" >>"$QA/refused"
      echo "${0##*/}: $argument: Operation not permitted" >&2
      exit 1 ;;
  esac
done
PATH=/usr/bin:/bin:/usr/sbin:/sbin
exec "${0##*/}" "$@""#,
        );
    }
    // It refuses what macOS refused, and lets through what macOS let through.
    mac.0.write(
        "probe.sh",
        r#"mark="$1/.ignatius-mac-check"
[[ -e "$mark" ]] || echo "it is hidden"
cat "$mark" && echo "cat read it"
/bin/cat "$mark" && echo "the real cat read it"
(: <"$mark") && echo "bash read it"
(: >"$mark") && echo "bash wrote it"
ls "$1" && echo "ls read it"
(cd "$1" && ls) && echo "ls read it from inside"
exit 0"#,
    );
    let mut probe = mac.0.command(&mac.0.path("probe.sh"));
    let output = probe.arg(folder(mac)).output().expect("the probe");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    mac.0.remove("refused");
}

fn tries(mac: &Mac) -> usize {
    fs::read_dir(mac.0.path("root/tries")).map_or(0, Iterator::count)
}

/// What happened on the owner's Mac: macOS lets Tart use the disk, and refuses everything
/// else there without a question. The whole round has to work like that, with a pass, with
/// two failures, and with a machine that a lost round left behind.
#[test]
fn a_round_tests_and_reports_when_only_tart_may_open_the_disk() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    mac.0
        .write(&format!("{FOLDER}/tart/vms/ignatius-1/disk"), "");
    refuse_the_disk(&mac);
    let said = mac.round();
    assert_eq!(
        mac.reported(),
        [(NEW.into(), "success".into(), "42 tests passed".into())],
        "{said}"
    );
    assert_eq!(machines_on_disk(&mac), 0, "{said}");

    mac.0.write("newest", THIRD);
    mac.0.write("says", FAILED);
    mac.round();
    let reported = mac.reported();
    assert_eq!((reported.len(), mac.tested()), (2, 3));
    assert_eq!(reported[1].1, "failure");
    assert_eq!(machines_on_disk(&mac), 0);

    let (code, said) = finish(&mut mac.command(&["status"]));
    assert!(code == 0 && !said.contains("not connected"), "{said}");
    assert_eq!(mac.0.read("refused"), "", "something else used the disk");
    assert_eq!(mac.0.read("notifications"), "");
}

/// The owner said no, or not yet. Only the owner can change that, so the owner hears of it
/// once a day, and the check goes on by itself afterwards.
#[test]
fn a_disk_that_macos_refuses_to_tart_is_told_once_a_day_and_is_not_a_result() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    refuse_the_disk(&mac);
    mac.0.write("tart-refused", "");
    let shown = || mac.0.read("notifications").lines().count();
    for _ in 0..4 {
        let said = mac.round();
        assert!(said.contains("11111111 waits. Allow tart in"), "{said}");
    }
    assert_eq!(shown(), 1);
    mac.date("root/notified-access", "202601010000");
    mac.round();
    mac.round();
    assert_eq!(shown(), 2, "the next day");
    assert_eq!((tries(&mac), mac.tested()), (0, 0), "it counted as a try");
    assert!(mac.reported().is_empty());

    mac.0.remove("tart-refused");
    let said = mac.round();
    assert_eq!(mac.reported().len(), 1, "{said}");
    assert_eq!((shown(), mac.0.read("refused").as_str()), (2, ""));
}

/// Tart would fetch 27 GB in the middle of a round. Another image does not count, however
/// much its name looks like the one that was reviewed.
#[test]
fn an_image_that_is_not_there_is_told_and_install_brings_it_back() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    let images = format!("{FOLDER}/tart/cache/images");
    let image = mac.0.read(&images);
    let (name, digest) = image.trim_end().split_once('@').expect("a digest");
    let other = "0".repeat(64);
    for there in [
        String::new(),
        format!("{name}:latest\n{name}@sha256:{other}\n"),
        format!("localhost/{name}@{digest}\n{name}@{digest}0\n"),
    ] {
        mac.0.write(&images, &there);
        let said = mac.round();
        assert!(said.contains("run install again"), "{there}: {said}");
    }
    assert_eq!((tries(&mac), mac.tested()), (0, 0));
    assert!(!mac.0.read("tart.calls").contains("clone "));
    assert_eq!(mac.0.read("notifications").lines().count(), 1);

    install(&mac);
    let said = mac.round();
    assert_eq!(mac.reported().len(), 1, "{said}");
}

/// macOS asks about Tart, and nobody is there for hours. Then the round goes on, or the
/// disk is gone by then, which is no reason to tell the owner about a permission.
#[test]
fn a_round_waits_for_the_answer_of_the_owner() {
    for pulled in [false, true] {
        let mac = mac_with_disk();
        install_on_disk(&mac);
        mac.0.write("asks", "");
        let mut first = mac
            .command(&["check"])
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("a round");
        while !mac.0.path("asked").exists() {
            assert!(first.try_wait().expect("state").is_none(), "it ended");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // Free the second round too, so that a broken lock fails here instead of hanging.
        mac.0.remove("asks");
        let (code, second) = finish(&mut mac.command(&["check"]));
        if pulled {
            pull_out(&mac);
        }
        mac.0.write("answered", "");
        let output = first.wait_with_output().expect("the round");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{said}");
        assert!(
            code == 0 && second.contains("another round is running"),
            "{second}"
        );
        assert_eq!(mac.0.read("notifications"), "", "{said}");
        if pulled {
            assert!(said.contains("is not connected. 11111111 waits"), "{said}");
            assert_eq!((tries(&mac), mac.tested()), (0, 0));
            assert!(!mac.0.path("Volumes/My Disk").exists());
            put_back(&mac);
            mac.round();
        }
        assert_eq!((mac.tested(), mac.reported().len()), (1, 1), "{said}");
    }
}

/// `install` and `uninstall` write on the disk themselves, from a terminal that may. In one
/// that may not, they must not say that it is done, and the same command works later.
#[test]
fn a_terminal_that_may_not_use_the_disk_does_not_say_done() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    refuse_the_disk(&mac);
    let (code, said) = try_install_to(&mac, &[&folder(&mac)]);
    assert!(code != 0 && !said.contains("the Mac now asks"), "{said}");
    let (code, said) = finish(&mut mac.command(&["uninstall"]));
    assert!(
        code != 0 && !said.contains("removed the schedule"),
        "{said}"
    );
    assert!(said.contains("Operation not permitted"), "{said}");

    // The owner lets the terminal use the disk.
    fs::set_permissions(mac.0.path(FOLDER), fs::Permissions::from_mode(0o755)).expect("mode");
    for name in TOOLS {
        mac.0.remove(&format!("bin/{name}"));
    }
    let (code, said) = finish(&mut mac.command(&["uninstall"]));
    assert_eq!(code, 0, "{said}");
    assert!(!mac.0.path(FOLDER).exists() && !mac.0.path("root").exists());
}

#[test]
fn install_refuses_a_folder_that_cannot_hold_the_machines() {
    let mac = mac_with_disk();
    mac.0.write("Volumes/My Disk/photos/one", "mine");
    let at = |name: &str| mac.0.path(name).display().to_string();
    let refused = |folder: &str, reason: &str| {
        let (code, said) = try_install_to(&mac, &[folder]);
        assert!(code == 1 && said.contains(reason), "{folder}: {said}");
        assert!(!mac.0.path("root/storage").exists(), "{folder}");
        assert!(!mac.0.path("root/mac-check.sh").exists(), "{folder}");
    };
    refused("Volumes/My Disk/checks", "full path");
    refused("/", "full path");
    refused(&at("Volumes/My Disk/photos"), "holds something else");
    refused(&at("Volumes/My Disk"), "holds something else");
    refused(&at("Volumes/Other/checks"), "connected?");
    assert!(!mac.0.path("Volumes/Other").exists());
    mac.0.write("kind", "exfat");
    refused(&folder(&mac), "not on an APFS disk");
    mac.0.write("no-info", "");
    refused(&folder(&mac), "not on an APFS disk");
    assert_eq!(mac.0.read("Volumes/My Disk/photos/one"), "mine");
    assert_eq!(mac.0.read("tart.calls"), "");
}

/// A second place would leave the first one full and forgotten.
#[test]
fn a_later_install_keeps_the_disk_and_does_not_go_elsewhere() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    let other = mac.0.path("Volumes/My Disk/other").display().to_string();
    let (code, said) = try_install_to(&mac, &[&other]);
    assert!(code == 1 && said.contains("Run uninstall first"), "{said}");
    pull_out(&mac);
    let (code, said) = try_install(&mac);
    assert!(code == 1 && said.contains("is not connected"), "{said}");
    assert!(!mac.0.path("root/tart").exists() && !mac.0.path(FOLDER).exists());
    put_back(&mac);
    assert_eq!(mac.0.read("root/storage"), format!("{}\n", folder(&mac)));
}

#[test]
fn uninstall_clears_the_disk_but_not_the_files_of_somebody_else() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    mac.round();
    mac.0.write(&format!("{FOLDER}/photo"), "mine");
    let (code, said) = finish(&mut mac.command(&["uninstall"]));
    assert_eq!(code, 0, "{said}");
    let left = fs::read_dir(mac.0.path(FOLDER)).expect("the folder");
    let left: Vec<_> = left
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(left, ["photo"]);
    assert!(!mac.0.path("root").exists());

    mac.0.remove(&format!("{FOLDER}/photo"));
    mac.0.write("token", TOKEN);
    install_on_disk(&mac);
    finish(&mut mac.command(&["uninstall"]));
    assert!(!mac.0.path(FOLDER).exists() && mac.0.path("Volumes/My Disk").exists());
}

/// It says what it could not delete, and a later install can take that folder again.
#[test]
fn uninstall_without_the_disk_names_what_stays() {
    let mac = mac_with_disk();
    install_on_disk(&mac);
    pull_out(&mac);
    let (code, said) = finish(&mut mac.command(&["uninstall"]));
    assert_eq!(code, 0, "{said}");
    let line = format!("Still there: {}, because", folder(&mac));
    assert!(said.contains(&line), "{said}");
    assert!(!mac.0.path("root").exists() && !mac.0.path("Volumes/My Disk").exists());
    put_back(&mac);
    mac.0.write("token", TOKEN);
    install_on_disk(&mac);
    mac.round();
    assert_eq!(mac.reported().len(), 1);
}

/// The power goes at each program that `install` starts. The same command must then work,
/// and after `uninstall` a command with another folder too.
#[test]
fn an_install_that_was_cut_off_can_be_repeated_or_taken_back() {
    for cut in [
        "mkdir",
        "diskutil",
        "cp",
        "chmod",
        "mv",
        "tart",
        "launchctl",
    ] {
        for elsewhere in [false, true] {
            let mac = mac_with_disk();
            let kept = mac.0.path("bin").join(cut);
            let saved = mac.0.path("saved");
            if kept.exists() {
                fs::rename(&kept, &saved).expect("save");
            }
            // For mkdir the one on the disk, which comes after the folder on the Mac.
            mac.0.tool(
                cut,
                r#"if [[ "$0" == */mkdir && "$1" == -p ]]; then exec /bin/mkdir "$@"; fi
kill -9 $PPID"#,
            );
            let (code, _) = try_install_to(&mac, &[&folder(&mac)]);
            assert_ne!(code, 0, "{cut} did not cut it off");
            mac.0.remove(&format!("bin/{cut}"));
            if saved.exists() {
                fs::rename(&saved, &kept).expect("bring back");
            }
            let mut place = folder(&mac);
            if elsewhere {
                let (code, said) = finish(&mut mac.command(&["uninstall"]));
                assert_eq!(code, 0, "{cut}: {said}");
                mac.0.write("token", TOKEN);
                place = mac.0.path("Volumes/My Disk/other").display().to_string();
            }
            let (code, said) = try_install_to(&mac, &[&place]);
            assert_eq!(code, 0, "{cut}: {said}");
            mac.round();
            assert_eq!(mac.reported().len(), 1, "{cut}");
        }
    }
}

// ---------------------------------------------------------------- in the machine

fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = own_repository::command("git")
        .current_dir(folder)
        .args(["-c", "user.name=QA", "-c", "user.email=qa@example.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(arguments)
        .output()
        .expect("git");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// guest.sh with a real repository and stand-ins for the downloads and the compiler.
struct Guest {
    here: Folder,
    merged: String,
    pull_request: String,
}

impl Guest {
    fn new() -> Self {
        let here = Folder::new();
        let tests = text("scripts/mac-check/tests.sh");
        here.write("origin/scripts/mac-check/tests.sh", &tests);
        let origin = here.path("origin");
        git(&origin, &["init", "--quiet", "--initial-branch=main"]);
        git(&origin, &["add", "."]);
        git(&origin, &["commit", "--quiet", "-m", "merged"]);
        let merged = git(&origin, &["rev-parse", "HEAD"]);
        git(&origin, &["checkout", "--quiet", "-b", "topic"]);
        git(
            &origin,
            &["commit", "--quiet", "--allow-empty", "-m", "not merged"],
        );
        let pull_request = git(&origin, &["rev-parse", "HEAD"]);
        git(&origin, &["checkout", "--quiet", "main"]);

        here.tool("id", "echo 501");
        here.tool("sw_vers", "exit 0");
        here.tool("shasum", "cat >/dev/null");
        here.tool("rustup", "exit 0");
        here.tool(
            "curl",
            r#"while (($#)); do
  if [[ "$1" == -o ]]; then printf '#!/bin/bash\n' >"$2"; fi
  shift
done"#,
        );
        here.tool(
            "cargo",
            r#"printf '%s\n' "$*" >>"$QA/cargo.calls"
[[ "$1" != fetch || ! -e "$QA/no-crates" ]] || exit 101
[[ "$*" != *--doc* || ! -e "$QA/doc-fails" ]] || exit 101
if [[ "$1" != fetch && -e "$QA/test-hangs" ]]; then
  /bin/sleep 600 &
  echo $! >"$QA/hung"
  wait
fi
mkdir -p target/debug
cat >target/debug/ignatius <<'END'
#!/bin/bash
case "$1" in connect) exit 2 ;; query) exit 4 ;; esac
END
chmod +x target/debug/ignatius"#,
        );
        Self {
            here,
            merged,
            pull_request,
        }
    }

    /// Runs the script for a commit, and gives what it said. Bash reads the script from
    /// its input, as `tart exec -i` sends it. The output goes to a file, so that a
    /// program left behind cannot hold up this test.
    fn run(&self, script: &str, commit: &str) -> String {
        let _ = fs::remove_dir_all(self.here.path("home/ignatius"));
        self.here.write("guest.sh", script);
        let log = fs::File::create(self.here.path("log")).expect("log");
        self.here
            .command(Path::new("-s"))
            .arg("--")
            .arg(self.here.path("origin"))
            .arg(commit)
            .stdin(fs::File::open(self.here.path("guest.sh")).expect("guest.sh"))
            .stderr(log.try_clone().expect("log"))
            .stdout(log)
            .status()
            .expect("guest.sh");
        self.here.read("log")
    }

    fn answer(&self, commit: &str) -> String {
        let said = self.run(&text("scripts/mac-check/guest.sh"), commit);
        answer_in(&said).to_owned()
    }
}

/// What the Mac takes from the log: its last line, or no answer.
fn answer_in(said: &str) -> &str {
    said.lines()
        .last()
        .and_then(|line| line.strip_prefix("mac-check answer: "))
        .unwrap_or("none")
}

#[test]
fn the_machine_tests_a_merged_commit_and_says_what_happened() {
    let guest = Guest::new();
    assert_eq!(guest.answer(&guest.merged), "passed");
    assert_eq!(guest.here.read("cargo.calls").matches("test ").count(), 2);
    guest.here.write("doc-fails", "");
    assert_eq!(guest.answer(&guest.merged), "failed");
}

#[test]
fn the_machine_runs_nothing_of_a_commit_that_is_not_merged() {
    let guest = Guest::new();
    for commit in [guest.pull_request.as_str(), NEW] {
        assert_eq!(guest.answer(commit), "none");
        assert_eq!(guest.here.read("cargo.calls"), "", "{commit}");
    }
}

#[test]
fn getting_ready_can_fail_without_a_result() {
    let guest = Guest::new();
    guest.here.write("no-crates", "");
    assert_eq!(guest.answer(&guest.merged), "none");

    // Something else than the reviewed rustup came back. The real check says so.
    let guest = Guest::new();
    guest.here.remove("bin/shasum");
    assert_eq!(guest.answer(&guest.merged), "none");
    assert_eq!(guest.here.read("cargo.calls"), "");
}

/// `tart exec` lasts until every program that holds its output has ended. A test that
/// hangs has to end with the time limit, or the answer never arrives and a real fault
/// that shows as a hang is never reported.
#[test]
fn a_test_that_hangs_is_a_failure_and_ends_with_the_time_limit() {
    let guest = Guest::new();
    guest.here.write("test-hangs", "");
    let script = text("scripts/mac-check/guest.sh");
    // A slow computer may need more than the first limit to reach the test that hangs.
    let mut hung = String::new();
    for limit in ["1", "10", "60"] {
        let short = script.replace("TEST_SECONDS=7200", &format!("TEST_SECONDS={limit}"));
        assert_ne!(short, script, "the limit has another form");
        let said = guest.run(&short, &guest.merged);
        assert_eq!(answer_in(&said), "failed", "{said}");
        hung = guest.here.read("hung").trim().to_owned();
        if !hung.is_empty() {
            break;
        }
    }
    assert!(!hung.is_empty(), "the test did not start");
    // A killed program can stay in the list for a moment, until the system has cleared it
    // away and its parent has noticed. One that survived is still there at the deadline.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let (state, survived) = loop {
        let state = Command::new("ps")
            .args(["-o", "stat=", "-p", &hung])
            .output()
            .expect("ps");
        let state = String::from_utf8_lossy(&state.stdout).trim().to_owned();
        let running = !state.is_empty() && !state.starts_with('Z');
        if !running || std::time::Instant::now() >= deadline {
            break (state, running);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    if survived {
        let _ = Command::new("kill").arg(&hung).status();
    }
    assert!(!survived, "the hung test is still running ({state})");
}

// -------------------------------------------------------------------- the issue

/// GitHub with one line of history, the oldest commit first. It answers `gh api` from
/// one JSON file and applies the real `--jq` filters.
const GH: &str = r#"
[[ "$1" == api ]] || exit 64
shift
method=GET path="" filter="" title="" body="" creator="" state=""
while (($#)); do
  case "$1" in
    --method) method="$2"; shift ;;
    --jq) filter="$2"; shift ;;
    --paginate) ;;
    -f)
      case "$2" in
        title=*) title="${2#*=}" ;;
        body=*) body="${2#*=}" ;;
        creator=*) creator="${2#*=}" ;;
        state=*) state="${2#*=}" ;;
      esac
      shift ;;
    -*) echo "unexpected: $1" >&2; exit 64 ;;
    *) path="${1%%\?*}" ;;
  esac
  shift
done
db="$QA/issues.json"
[[ "$method ${path#*/*/*/}" != "$(cat "$QA/fails" 2>/dev/null)" ]] || { echo "HTTP 502" >&2; exit 1; }
save() { jq "$@" "$db" >"$db.new" && mv "$db.new" "$db"; }
me='github-actions[bot]'
part="${path#repos/synthetic/repository/}"
number="$(printf '%s' "$part" | cut -d / -f 2)"
case "$method $part" in
  "GET issues")
    jq --arg by "$creator" '[.[] | select(.state == "open" and .user.login == $by)]' "$db" | jq -r "$filter" ;;
  "GET issues/"*/comments)
    jq --argjson n "$number" '.[] | select(.number == $n) | .comments' "$db" | jq -r "$filter" ;;
  "GET issues/"*)
    jq --argjson n "$number" '.[] | select(.number == $n)' "$db" | jq -r "$filter" ;;
  "POST issues")
    save --arg t "$title" --arg b "$body" --arg by "$me" \
      '. + [{number: (length + 1), title: $t, body: $b, state: "open", user: {login: $by}, comments: []}]' ;;
  "POST issues/"*/comments)
    save --argjson n "$number" --arg b "$body" --arg by "$me" \
      'map(if .number == $n then .comments += [{body: $b, user: {login: $by}}] else . end)' ;;
  "PATCH issues/"*)
    save --argjson n "$number" --arg s "$state" 'map(if .number == $n then .state = $s else . end)' ;;
  "GET compare/"*)
    range="${part#compare/}"
    from="$(grep -n "^${range%...*}$" "$QA/history" | cut -d : -f 1)"
    to="$(grep -n "^${range#*...}$" "$QA/history" | cut -d : -f 1)"
    [[ -n "$from" && -n "$to" ]] || { echo "HTTP 404" >&2; exit 1; }
    if ((from == to)); then echo identical; elif ((from < to)); then echo ahead; else echo behind; fi ;;
  *) echo "unexpected: $method $part" >&2; exit 64 ;;
esac"#;

struct GitHub(Folder);

impl GitHub {
    fn new(issues: &str) -> Self {
        let here = Folder::new();
        here.tool("gh", GH);
        here.write("issues.json", issues);
        here.write("history", &format!("{OLD}\n{NEW}\n{THIRD}\n"));
        Self(here)
    }

    fn command(&self, commit: &str, state: &str, words: &str) -> Command {
        let script = repository("scripts/report-apple-silicon.sh");
        let mut command = self.0.command(&script);
        command
            .env("REPOSITORY", "synthetic/repository")
            .env("SHA", commit)
            .env("STATE", state)
            .env("DESCRIPTION", words);
        command
    }

    fn status(&self, commit: &str, state: &str, words: &str) {
        let (code, said) = finish(&mut self.command(commit, state, words));
        assert_eq!(code, 0, "{said}");
    }

    fn get(&self, filter: &str) -> String {
        let issues = self.0.read("issues.json");
        jq(&issues, &["-r", filter]).trim_end().to_owned()
    }

    fn open(&self) -> String {
        self.get(r#"[.[] | select(.state == "open") | .number | tostring] | join(" ")"#)
    }
}

#[test]
fn a_failure_is_seen_in_one_issue_until_a_later_commit_passes() {
    let github = GitHub::new("[]");
    github.status(OLD, "success", "42 tests passed");
    assert_eq!(github.get("length"), "0", "a pass opens nothing");

    github.status(NEW, "failure", "1 failed: screen::resizes");
    assert_eq!(github.open(), "1");
    let body = github.get(".[0].body");
    assert!(
        body.contains(NEW) && body.contains("screen::resizes"),
        "{body}"
    );
    github.status(THIRD, "failure", "1 failed: screen::resizes");
    assert_eq!(github.get("length"), "1", "one issue for one fault");
    assert!(github.get(".[0].comments[0].body").contains(THIRD));

    // An older commit passes: that says nothing about the fault.
    github.status(OLD, "success", "42 tests passed");
    github.status(NEW, "success", "42 tests passed");
    assert_eq!(github.open(), "1");
    github.status(THIRD, "success", "Passed at the second try");
    assert_eq!(github.open(), "");
}

/// The owner looks for the cause in older commits, as the document says. Their results
/// arrive after that of the newest one and must not hide it.
#[test]
fn a_result_of_an_older_commit_does_not_close_the_issue_of_a_newer_one() {
    let github = GitHub::new("[]");
    github.status(THIRD, "failure", "1 failed: a");
    github.status(OLD, "failure", "1 failed: b");
    github.status(NEW, "success", "42 tests passed");
    assert_eq!(github.open(), "1", "{THIRD} still fails");
}

/// GitHub answers only half of the question which commits failed. The half that is missing
/// can hold the newest one, so nothing is closed, and the run is red.
#[test]
fn an_issue_that_cannot_be_read_whole_stays_open() {
    for (first, second, fails) in [
        (THIRD, OLD, "GET issues/1"),
        (OLD, THIRD, "GET issues/1/comments"),
    ] {
        let github = GitHub::new("[]");
        github.status(first, "failure", "1 failed: a");
        github.status(second, "failure", "1 failed: b");
        github.0.write("fails", fails);
        let (code, said) = finish(&mut github.command(NEW, "success", "42 tests passed"));
        assert_eq!(github.open(), "1", "{fails}: {said}");
        assert_ne!(code, 0, "{fails}: {said}");
    }
}

#[test]
fn an_issue_or_a_comment_of_somebody_else_changes_nothing() {
    let theirs = r#"[{"number":1,"title":"The tests fail on Apple silicon","body":"mine","state":"open","user":{"login":"somebody"},"comments":[]}]"#;
    let github = GitHub::new(theirs);
    github.status(NEW, "success", "42 tests passed");
    assert_eq!(github.open(), "1");
    github.status(NEW, "failure", "1 failed: a");
    assert_eq!(github.open(), "1 2");

    // A comment that looks like a report must not hold the issue open.
    let forged = format!("The tests of commit {THIRD} failed on Apple silicon");
    let add = r#".[1].comments += [{body: $b, user: {login: "somebody"}}]"#;
    let issues = jq(&github.0.read("issues.json"), &["--arg", "b", &forged, add]);
    github.0.write("issues.json", &issues);
    github.status(NEW, "success", "42 tests passed");
    assert_eq!(github.open(), "1");
}

#[test]
fn the_words_of_a_status_cannot_become_more_than_words() {
    let github = GitHub::new("[]");
    let forged = format!(
        "a\n\n# Heading @tkomane [x](https://evil.example) `$(touch \"$QA/ran\")` #1 {}",
        "long".repeat(100)
    );
    github.status(NEW, "failure", &forged);
    let body = github.get(".[0].body");
    let words = body
        .lines()
        .find(|line| line.starts_with("    "))
        .expect("the words, as a code block");
    assert!(words.trim().len() <= 140, "{words}");
    assert!(
        !words.contains(['@', '#', '[', '/', '`', '$', '<']),
        "{words}"
    );
    assert!(!body.contains("\n# "), "{body}");
    assert!(!github.0.path("ran").exists());

    for state in ["pending", "error", ""] {
        let github = GitHub::new("[]");
        finish(&mut github.command(NEW, state, ""));
        assert_eq!(github.get("length"), "0", "{state} is not a result");
    }
}

#[test]
fn the_workflow_listens_to_the_owner_only_and_loses_no_result_to_other_statuses() {
    let workflow = text(".github/workflows/apple-silicon.yml");
    let code: Vec<&str> = workflow
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect();
    let code = code.join("\n");
    assert!(code.contains("\non:\n  status:\n"));
    let (_, condition) = code.split_once("    if: ").expect("a condition");
    let (condition, _) = condition.split_once("    runs-on:").expect("its end");
    assert!(condition.contains("github.event.sender.login == github.repository_owner"));
    assert!(condition.contains("github.event.context ==") && !condition.contains("||"));

    // The tested commit never chooses the script, and no word of a status is part of one.
    assert!(
        !code.contains("ref:"),
        "it checks out something else than main"
    );
    for line in code.lines().filter(|line| line.contains("run: ")) {
        assert!(!line.contains("${{"), "{line}");
    }

    // GitHub keeps one waiting run in a group and cancels the others, whatever
    // `cancel-in-progress` says. So there is no group, and the Mac spaces its results.
    for word in ["concurrency", "cancel-in-progress"] {
        assert!(!code.contains(word), "a result that waits can be cancelled");
    }
}
