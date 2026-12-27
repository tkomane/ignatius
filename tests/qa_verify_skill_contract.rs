//! QA contract: `.claude/skills/verify/` is evidence only if its script does what it
//! says. It must not stop a server that it did not start, mix up two checkouts, touch
//! the shell history of whoever runs it, or call a broken terminal restored.
//!
//! The script runs here in a checkout of its own, with its own home and tmux folder.
//! `docker` and `cargo` are stand-ins that write down what they were asked to do.

// Tests report skips to the developer running them; that is what stderr is for.
#![allow(clippy::print_stderr)]

use std::collections::BTreeSet;
use std::path::Path;

#[cfg(unix)]
#[path = "support/own_repository.rs"]
mod own_repository;

const SKILL: &str = ".claude/skills/verify/SKILL.md";
const SCRIPT: &str = ".claude/skills/verify/tui.sh";
const REVIEW: &str = "REVIEW.md";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

fn word(text: &str) -> String {
    text.chars()
        .take_while(char::is_ascii_lowercase)
        .collect::<String>()
}

/// What stands between backticks on one line, outside the code blocks.
fn quoted(text: &str) -> Vec<String> {
    text.split("```")
        .step_by(2)
        .flat_map(str::lines)
        .flat_map(|line| line.split('`').skip(1).step_by(2))
        .map(str::to_owned)
        .collect()
}

/// A command that the skill names and the script lacks ends in the usage text. One that
/// the usage text leaves out is never found.
#[test]
fn the_skill_the_usage_text_and_the_script_name_the_same_commands() {
    let script = read(SCRIPT);
    let explained: BTreeSet<String> = script
        .lines()
        .filter_map(|line| line.strip_prefix("#   tui.sh "))
        .map(word)
        .collect();
    let (_, commands) = script
        .split_once("case \"${1:-}\" in")
        .expect("the commands of the script");
    let present: BTreeSet<String> = commands
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .filter(|line| line[word(line).len()..].starts_with(')'))
        .map(word)
        .filter(|name| !name.is_empty())
        .collect();
    assert_eq!(explained, present, "usage text and commands of {SCRIPT}");

    let skill = read(SKILL);
    let named: BTreeSet<String> = skill.split("$v ").skip(1).map(word).collect();
    assert!(named.len() > 5, "{SKILL} names only {named:?}");
    let unknown: Vec<_> = named.difference(&present).collect();
    assert!(
        unknown.is_empty(),
        "{SKILL} uses {unknown:?}, not in {SCRIPT}"
    );
}

#[test]
fn every_path_and_key_in_the_instructions_is_real() {
    for file in [SKILL, REVIEW] {
        let mut paths = 0;
        for name in quoted(&read(file)) {
            let made_later = name.starts_with("target/") || name.starts_with('/');
            let path = name.contains('/') || Path::new(&name).extension().is_some();
            if !path || made_later || name.contains([' ', '$', '*']) {
                continue;
            }
            paths += 1;
            assert!(root().join(&name).exists(), "{file}: `{name}`");
        }
        assert!(paths > 0, "{file} names no path");
    }
    let keymap = read("docs/design/keymap.md");
    for key in quoted(&read(SKILL)) {
        if let Some(letter) = key.strip_prefix("C-").filter(|rest| rest.len() == 1) {
            let shown = format!("`Ctrl+{}`", letter.to_uppercase());
            assert!(
                keymap.contains(&shown),
                "{SKILL}: {key} is not in the keymap"
            );
        }
    }
}

/// `close` presses `Ctrl+Q`, which does nothing in plain mode. Whoever follows the skill
/// there is told that the client hangs, unless the skill says how to leave.
#[test]
fn the_skill_says_how_to_leave_the_plain_mode_that_it_asks_for() {
    let skill = read(SKILL);
    assert!(
        !skill.contains("--plain") || skill.contains("\\q"),
        "{SKILL} asks for `--plain` and does not name `\\q`"
    );
}

/// `tests/qa_merge_rule_contract.rs` does not read this file, and a reviewer may read no
/// other. A kind of fault that "keeps coming back" was also fixed more than once.
#[test]
fn a_review_lets_nothing_in_and_cites_more_than_one_fix() {
    let review = read(REVIEW);
    for sentence in review.replace('\n', " ").to_lowercase().split(". ") {
        let about = sentence.contains("merge") || sentence.contains("approve");
        assert!(
            !about || sentence.contains(" not ") || sentence.contains("`agents.md`"),
            "{REVIEW}: {sentence}"
        );
    }
    let mut kinds = 0;
    for row in review.lines().filter(|line| line.contains("| #")) {
        kinds += 1;
        let fixes: BTreeSet<&str> = row
            .split([' ', '|'])
            .filter(|word| word.starts_with('#'))
            .collect();
        assert!(fixes.len() > 1, "{REVIEW}: fixed once only: {row}");
    }
    assert!(kinds > 0, "{REVIEW} has no table of faults");
}

#[cfg(unix)]
mod script {
    use super::{SCRIPT, SKILL, own_repository, read, root};
    use std::fs;
    use std::net::{TcpListener, TcpStream};
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::PathBuf;
    use std::process::{Child, Command, Output, Stdio};
    use std::sync::atomic::{AtomicU16, Ordering};
    use std::time::{Duration, Instant};

    /// Long enough for a machine that is busy with other tests. Nothing waits this long
    /// when all is well.
    const PATIENCE: Duration = Duration::from_secs(60);

    /// Whether something comes true in time.
    fn soon(mut happened: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + PATIENCE;
        while !happened() {
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    const DOCKER: &str = r#"#!/bin/sh
echo "docker $*" >> "$QA/record"
[ -f "$QA/docker-works" ] || exit 1
case " $* " in *" ps "*|*" inspect "*) cat "$QA/containers" ;; esac
"#;
    const CARGO: &str = "#!/bin/sh\necho \"cargo $*\" >> \"$QA/record\"\n";

    /// A client that draws, waits for one key and puts back all that it changed.
    const DRAW: &str = r"#!/bin/sh
saved=$(stty -g)
stty raw -echo
printf '\033[?1049h\033[?1000h\033[?25lSTAND-IN\r\n'
head -c 1 > /dev/null
";
    const RESTORE: [&str; 5] = [
        "printf '\\033[?25h'",
        "printf '\\033[?1000l'",
        "printf '\\033[?1049l'",
        "stty \"$saved\"",
        "exit 0",
    ];

    fn executable(path: &PathBuf, text: &str) {
        fs::write(path, text).expect("a program");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("its mode");
    }

    fn text(output: &Output) -> String {
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    }

    fn has(program: &str) -> bool {
        let found = Command::new("sh")
            .args(["-c", "command -v \"$0\"", program])
            .output()
            .is_ok_and(|output| output.status.success());
        if !found {
            eprintln!("skipping: {program} is not installed");
        }
        found
    }

    struct Desk {
        dir: tempfile::TempDir,
        port: u16,
    }

    impl Desk {
        fn new(port: u16) -> Self {
            // Not the default folder: a socket path has to stay short on macOS.
            let dir = tempfile::Builder::new()
                .prefix("qa-verify")
                .tempdir_in("/tmp")
                .expect("a directory");
            let desk = Self { dir, port };
            for name in ["bin", "home", "tmux"] {
                fs::create_dir(desk.path(name)).expect("a directory");
            }
            for name in ["record", "containers"] {
                fs::write(desk.path(name), "").expect("a file");
            }
            executable(&desk.path("bin/docker"), DOCKER);
            executable(&desk.path("bin/cargo"), CARGO);
            desk.checkout("one");
            desk
        }

        /// One whose port nobody listens on. It is below the ports that a system hands out
        /// by itself, so that no other test or program gets it in the meantime.
        fn with_a_free_port() -> Self {
            static TRIED: AtomicU16 = AtomicU16::new(0);
            let first = u16::try_from(std::process::id() % 8000).expect("a small number");
            let port = (0..200)
                .map(|_| 20_000 + (first + TRIED.fetch_add(1, Ordering::Relaxed)) % 9000)
                .find(|port| TcpListener::bind(("127.0.0.1", *port)).is_ok())
                .expect("a free port");
            Self::new(port)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn checkout(&self, name: &str) {
            let checkout = self.path(name);
            fs::create_dir_all(checkout.join(".claude/skills/verify")).expect("a directory");
            fs::create_dir_all(checkout.join("docker/init")).expect("a directory");
            fs::copy(root().join(SCRIPT), checkout.join(SCRIPT)).expect("the script");
            fs::copy(
                root().join("docker/dev.env"),
                checkout.join("docker/dev.env"),
            )
            .expect("the credentials");
            for file in fs::read_dir(root().join("docker/init")).expect("the fixtures") {
                let file = file.expect("a fixture");
                fs::copy(
                    file.path(),
                    checkout.join("docker/init").join(file.file_name()),
                )
                .expect("a fixture");
            }
            let made = own_repository::command("git")
                .args(["init", "--quiet"])
                .current_dir(&checkout)
                .status()
                .expect("git runs");
            assert!(made.success(), "git init");
        }

        fn command(&self, checkout: &str, program: &str) -> Command {
            let path = std::env::var("PATH").expect("PATH");
            let mut command = own_repository::command(program);
            command
                .current_dir(self.path(checkout))
                .env(
                    "PATH",
                    format!("{}:{path}", self.path("bin").to_str().expect("a path")),
                )
                .env("QA", self.dir.path())
                .env("HOME", self.path("home"))
                .env("TMUX_TMPDIR", self.path("tmux"))
                .env("IGNATIUS_DEV_PORT", self.port.to_string())
                .env("IGNATIUS_BIN", self.path("client"))
                .env_remove("HISTFILE")
                .env_remove("TMUX");
            command
        }

        fn run_in(&self, checkout: &str, arguments: &[&str]) -> Output {
            self.command(checkout, "bash")
                .arg(SCRIPT)
                .args(arguments)
                .output()
                .expect("bash runs")
        }

        fn run(&self, arguments: &[&str]) -> Output {
            self.run_in("one", arguments)
        }

        fn ok(&self, arguments: &[&str]) -> String {
            let output = self.run(arguments);
            assert!(output.status.success(), "{arguments:?}: {}", text(&output));
            text(&output)
        }

        /// Opens a client that is a stand-in, and waits until it has drawn.
        fn open(&self, client: &str) {
            executable(&self.path("client"), client);
            self.ok(&["open", "80x24"]);
            self.ok(&["wait", "STAND-IN", "60"]);
        }

        fn docker_works(&self, containers: &str) {
            fs::write(self.path("docker-works"), "").expect("a file");
            fs::write(self.path("containers"), containers).expect("a file");
        }

        /// Whether the shared servers were removed, which deletes their data.
        fn removed_the_servers(&self) -> bool {
            fs::read_to_string(self.path("record"))
                .expect("the record")
                .contains("xtask db down")
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let folders = fs::read_dir(self.path("tmux")).into_iter().flatten();
            for folder in folders.flatten() {
                for socket in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
                    let _ = Command::new("tmux")
                        .arg("-S")
                        .arg(socket.path())
                        .arg("kill-server")
                        .output();
                }
            }
            // A client that is on its way out can still write a file.
            for _ in 0..100 {
                if fs::remove_dir_all(self.dir.path()).is_ok() || !self.dir.path().exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// It accepts a connection and never says a word.
    fn someone_elses_server() -> TcpListener {
        TcpListener::bind("127.0.0.1:0").expect("a port")
    }

    fn listens(port: u16) -> bool {
        TcpStream::connect(("127.0.0.1", port)).is_ok()
    }

    fn port_of(server: &TcpListener) -> u16 {
        server.local_addr().expect("an address").port()
    }

    #[test]
    fn the_script_can_be_run_as_the_skill_runs_it() {
        let mode = fs::metadata(root().join(SCRIPT))
            .expect("the script")
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111, "{SCRIPT} is not executable");
        let desk = Desk::with_a_free_port();
        assert_eq!(desk.run(&[]).status.code(), Some(2), "no command");
        assert_eq!(desk.run(&["dwon"]).status.code(), Some(2), "a typing error");
    }

    #[test]
    fn down_stops_what_up_started_and_leaves_the_rest() {
        let desk = Desk::with_a_free_port();
        assert!(!desk.run(&["down"]).status.success(), "nothing was started");
        desk.docker_works("ours");
        desk.ok(&["up"]);
        assert!(!desk.removed_the_servers());
        desk.ok(&["down"]);
        assert!(desk.removed_the_servers(), "the servers it started stay up");
        assert!(!desk.run(&["down"]).status.success(), "it was stopped once");

        let theirs = someone_elses_server();
        let desk = Desk::new(port_of(&theirs));
        desk.docker_works("theirs");
        desk.ok(&["up"]);
        desk.ok(&["down"]);
        assert!(!desk.removed_the_servers(), "it removed another's servers");
    }

    /// Every checkout shares one pair of servers. Ours can be removed and started again
    /// by someone else while the note that we started one is still there.
    #[test]
    fn a_server_that_took_the_place_of_ours_outlives_down() {
        let desk = Desk::with_a_free_port();
        desk.docker_works("ours");
        desk.ok(&["up"]);
        let _theirs = TcpListener::bind(("127.0.0.1", desk.port)).expect("the port");
        desk.docker_works("theirs");
        let said = desk.ok(&["up"]);
        let _ = desk.run(&["down"]);
        assert!(
            !desk.removed_the_servers(),
            "`down` removed the servers of someone else, after `up` said: {said}"
        );
    }

    #[test]
    fn what_up_says_about_down_is_what_down_does() {
        let desk = Desk::with_a_free_port();
        desk.docker_works("ours");
        desk.ok(&["up"]);
        let _ours = TcpListener::bind(("127.0.0.1", desk.port)).expect("the port");
        let said = desk.ok(&["up"]);
        desk.ok(&["down"]);
        assert_eq!(
            said.contains("leaves it running"),
            !desk.removed_the_servers(),
            "the second `up` said: {said}"
        );
    }

    #[test]
    fn a_machine_without_a_server_is_told_that_the_checks_are_skipped() {
        let desk = Desk::with_a_free_port();
        let script = desk.path("one").join(SCRIPT);
        let without = read(SCRIPT).replace("/usr/lib/postgresql", "/nonexistent/postgresql");
        fs::write(&script, without).expect("the script");
        let output = desk.run(&["up"]);
        let said = text(&output);
        assert!(!output.status.success(), "{said}");
        assert!(said.contains("SKIP"), "it stopped without a reason: {said}");
    }

    /// The numbers of the local servers on a port. Their children do not name it.
    fn postgres_on(port: u16) -> Vec<String> {
        let found = Command::new("pgrep")
            .args(["-f", &format!("^[^ ]*postgres .*-p {port} ")])
            .output()
            .expect("pgrep runs");
        String::from_utf8_lossy(&found.stdout)
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    /// The data directories that a local server on this port has left.
    fn data_of(port: u16) -> Vec<PathBuf> {
        fs::read_dir("/tmp")
            .expect("/tmp")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                fs::read_to_string(path.join("db/postmaster.opts"))
                    .is_ok_and(|options| options.contains(&format!("{port}")))
            })
            .collect()
    }

    /// Stops the server and removes its data, whatever the test found.
    struct Local(u16);

    impl Drop for Local {
        fn drop(&mut self) {
            for process in postgres_on(self.0) {
                let _ = Command::new("kill").args(["-9", &process]).status();
            }
            for data in data_of(self.0) {
                let _ = fs::remove_dir_all(data);
            }
        }
    }

    fn local_postgres() -> bool {
        let installed = fs::read_dir("/usr/lib/postgresql")
            .into_iter()
            .flatten()
            .flatten()
            .any(|version| version.path().join("bin/initdb").exists());
        if !installed {
            eprintln!("skipping: no PostgreSQL in /usr/lib/postgresql");
        }
        installed && has("pgrep") && has("psql")
    }

    const FIXTURES: &str = "SELECT count(*) FROM rendering_cases";

    /// What the server of a desk answers, or its error.
    fn asks(desk: &Desk, query: &str) -> String {
        let answer = Command::new("psql")
            .args(["-qXAtc", query, desk.ok(&["uri"]).trim()])
            .env_remove("PGTZ")
            .env_remove("PGOPTIONS")
            .output()
            .expect("psql runs");
        text(&answer).trim().to_owned()
    }

    #[test]
    fn a_local_server_is_ready_after_up_and_gone_after_down() {
        if !local_postgres() {
            return;
        }
        let desk = Desk::with_a_free_port();
        let _local = Local(desk.port);
        let said = desk.ok(&["up"]);
        assert!(said.contains("TLS as a SKIP"), "{said}");
        assert_eq!(asks(&desk, FIXTURES), "7", "the fixtures");
        desk.ok(&["down"]);
        assert!(!listens(desk.port), "it still runs");
        assert_eq!(data_of(desk.port), Vec::<PathBuf>::new());
    }

    /// The Docker fixtures run in UTC and the suite counts on it. `initdb` takes the time
    /// zone of the machine.
    #[test]
    fn a_local_server_keeps_the_time_zone_of_the_fixtures() {
        if !local_postgres() {
            return;
        }
        let desk = Desk::with_a_free_port();
        let _local = Local(desk.port);
        let up = desk
            .command("one", "bash")
            .env("TZ", "Africa/Johannesburg")
            .args([SCRIPT, "up"])
            .output()
            .expect("bash runs");
        assert!(up.status.success(), "{}", text(&up));
        let offset = asks(&desk, "SELECT extract(timezone FROM now())::int");
        assert_eq!(offset, "0", "seconds from UTC");
    }

    #[test]
    fn a_local_server_that_died_can_still_be_cleaned_up() {
        if !local_postgres() {
            return;
        }
        let desk = Desk::with_a_free_port();
        let _local = Local(desk.port);
        desk.ok(&["up"]);
        for process in postgres_on(desk.port) {
            let _ = Command::new("kill").args(["-9", &process]).status();
        }
        assert!(soon(|| !listens(desk.port)), "it is still there");
        let first = text(&desk.run(&["down"]));
        assert_eq!(data_of(desk.port), Vec::<PathBuf>::new(), "{first}");
        let second = text(&desk.run(&["down"]));
        assert!(second.contains("nothing"), "it never lets go: {second}");
    }

    /// A start that failed half-way left a server without the tables. The next `up` may
    /// repair that or fail, but it may not say that all is ready.
    #[test]
    fn up_does_not_call_a_server_ready_that_lacks_the_fixtures() {
        if !local_postgres() {
            return;
        }
        let desk = Desk::with_a_free_port();
        let _local = Local(desk.port);
        let broken = desk.path("one/docker/init/00-broken.sql");
        fs::write(&broken, "SELECT this is not SQL;\n").expect("a fixture");
        let output = desk.run(&["up"]);
        assert!(!output.status.success(), "{}", text(&output));
        fs::remove_file(&broken).expect("the fixture is repaired");
        let output = desk.run(&["up"]);
        if output.status.success() {
            assert_eq!(asks(&desk, FIXTURES), "7", "it said: {}", text(&output));
        }
        let _ = desk.run(&["down"]);
        assert!(!listens(desk.port), "`down` left it running");
        assert_eq!(data_of(desk.port), Vec::<PathBuf>::new());
    }

    /// A desk whose local server can be stopped at a step while it starts. A test then has
    /// an order of its own, on a fast machine and a slow one.
    fn desk_that_can_hold() -> Desk {
        let bin = fs::read_dir("/usr/lib/postgresql")
            .expect("PostgreSQL")
            .flatten()
            .map(|version| version.path().join("bin"))
            .find(|bin| bin.join("initdb").exists())
            .expect("its programs");
        let desk = Desk::with_a_free_port();
        // The server's own user has to get at these when root runs the test.
        let (held, wrapped) = (desk.path("held"), desk.path("postgresql/0/bin"));
        fs::create_dir(&held).expect("a directory");
        fs::create_dir_all(&wrapped).expect("a directory");
        for (path, mode) in [(desk.dir.path(), 0o755), (held.as_path(), 0o777)] {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("a mode");
        }
        for name in ["pg_ctl", "postgres"] {
            std::os::unix::fs::symlink(bin.join(name), wrapped.join(name)).expect("a link");
        }
        for name in ["initdb", "psql"] {
            let lines = [
                "#!/bin/sh".to_owned(),
                format!("if [ \"$QA_HOLD\" = {name} ]; then"),
                "  echo \"$*\" > \"$QA/held/reached\"".to_owned(),
                "  while [ ! -e \"$QA/held/go\" ]; do sleep 0.1; done".to_owned(),
                "fi".to_owned(),
                format!("exec {} \"$@\"", bin.join(name).display()),
            ];
            executable(&wrapped.join(name), &lines.join("\n"));
        }
        let postgresql = desk.path("postgresql");
        let changed = read(SCRIPT).replace(
            "/usr/lib/postgresql",
            postgresql.to_str().expect("a path in UTF-8"),
        );
        fs::write(desk.path("one").join(SCRIPT), changed).expect("the script");
        desk
    }

    fn start(desk: &Desk, hold: &str) -> Child {
        desk.command("one", "bash")
            .env("QA_HOLD", hold)
            .args([SCRIPT, "up"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("bash runs")
    }

    /// A call that seems to hang is often repeated. The first is held before it starts its
    /// server, and then while it loads the fixtures.
    #[test]
    fn down_stops_the_server_after_two_starts_at_once() {
        if !local_postgres() {
            return;
        }
        for hold in ["initdb", "psql"] {
            let desk = desk_that_can_hold();
            let _local = Local(desk.port);
            let mut first = start(&desk, hold);
            let reached = soon(|| desk.path("held/reached").exists());
            let mut second = start(&desk, "");
            // It may also wait for the first, so this has an end.
            let end = Instant::now() + Duration::from_secs(15);
            while second.try_wait().expect("its state").is_none() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(50));
            }
            fs::write(desk.path("held/go"), "").expect("a file");
            let ready = [first.wait(), second.wait()]
                .map(|status| status.expect("its state").success())
                .contains(&true);
            assert!(reached && ready, "{hold}: neither of them started a server");
            let said = text(&desk.run(&["down"]));
            assert!(
                !listens(desk.port),
                "{hold}: nobody owns the server: {said}"
            );
            assert_eq!(data_of(desk.port), Vec::<PathBuf>::new(), "{hold}");
        }
    }

    /// An agent's call is cut off when it takes too long.
    #[test]
    fn a_start_that_is_cut_off_leaves_nothing_behind() {
        if !local_postgres() {
            return;
        }
        for hold in ["initdb", "psql"] {
            let desk = desk_that_can_hold();
            let _local = Local(desk.port);
            let mut up = start(&desk, hold);
            assert!(soon(|| desk.path("held/reached").exists()), "{hold}");
            let folders: Vec<PathBuf> = fs::read_to_string(desk.path("held/reached"))
                .expect("what the program was asked")
                .split_whitespace()
                .filter_map(|word| word.strip_suffix("/db").map(PathBuf::from))
                .chain(data_of(desk.port))
                .collect();
            assert!(!folders.is_empty(), "{hold}: no data folder is known");
            let _ = Command::new("kill").arg(up.id().to_string()).status();
            fs::write(desk.path("held/go"), "").expect("a file");
            assert!(!up.wait().expect("its state").success(), "{hold}");
            assert!(
                soon(|| !listens(desk.port)),
                "{hold}: the server still runs"
            );
            let gone = soon(|| !folders.iter().any(|folder| folder.exists()));
            for folder in &folders {
                let _ = fs::remove_dir_all(folder);
            }
            assert!(gone, "{hold}: {folders:?}");
            assert!(!desk.run(&["down"]).status.success(), "{hold}: a note");
        }
    }

    #[test]
    fn close_accepts_a_restored_terminal_and_nothing_less() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        desk.open(&format!("{DRAW}{}", RESTORE.join("\n")));
        desk.ok(&["close"]);
        for (left_out, instead, fault) in [
            (4, "exit 3", "another exit code"),
            (2, "true", "the alternate screen"),
            (3, "true", "raw input"),
        ] {
            let mut steps = RESTORE;
            steps[left_out] = instead;
            desk.open(&format!("{DRAW}{}", steps.join("\n")));
            let output = desk.run(&["close"]);
            assert!(!output.status.success(), "{fault}: {}", text(&output));
        }
        // The next look must not find the client that failed.
        assert!(!desk.run(&["shot", "after"]).status.success());
    }

    #[test]
    fn down_closes_the_workbench_too() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        desk.docker_works("ours");
        desk.ok(&["up"]);
        desk.open(&format!("{DRAW}{}", RESTORE.join("\n")));
        desk.ok(&["down"]);
        assert!(!desk.run(&["shot", "after"]).status.success());
    }

    /// `-f check.sql` means the file beside the caller, and a password or a server that
    /// the caller has set for other work is not for the synthetic one.
    #[test]
    fn the_client_gets_the_callers_folder_and_not_the_callers_server() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        let folder = desk.path("a folder of the caller's");
        fs::create_dir(&folder).expect("a directory");
        fs::write(folder.join("check.sql"), "").expect("a file");
        executable(
            &desk.path("client"),
            "#!/bin/sh\n[ ! -f check.sql ] || echo FOUND\n\
             echo \"host=$PGHOST password=$PGPASSWORD.\"\necho STAND-IN\nsleep 600\n",
        );
        let opened = desk
            .command("one", "bash")
            .current_dir(&folder)
            .env("PGHOST", "production.invalid")
            .env("PGPASSWORD", "for other work")
            .arg(desk.path("one").join(SCRIPT))
            .args(["open", "80x24"])
            .output()
            .expect("bash runs");
        assert!(opened.status.success(), "{}", text(&opened));
        desk.ok(&["wait", "STAND-IN", "60"]);
        let screen = desk.ok(&["shot", "settings"]);
        assert!(screen.contains("FOUND"), "{screen}");
        assert!(screen.contains("host= password=."), "{screen}");
    }

    /// `tests/terminal_restore.rs` holds the client to these two as well.
    #[test]
    fn close_does_not_call_a_hidden_cursor_or_a_captured_mouse_restored() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        for (left_out, fault) in [(0, "a hidden cursor"), (1, "a captured mouse")] {
            let mut steps = RESTORE;
            steps[left_out] = "true";
            desk.open(&format!("{DRAW}{}", steps.join("\n")));
            let output = desk.run(&["close"]);
            assert!(!output.status.success(), "{fault}: {}", text(&output));
        }
    }

    /// Without a screen nothing can be said about one, so that is no pass either.
    #[test]
    fn absent_fails_when_it_cannot_look() {
        let desk = Desk::with_a_free_port();
        let output = desk.run(&["absent", "STAND-IN"]);
        assert!(!output.status.success(), "no screen: {}", text(&output));
        if !has("tmux") {
            return;
        }
        desk.open(&format!("{DRAW}{}", RESTORE.join("\n")));
        desk.ok(&["absent", "something else"]);
        assert!(!desk.run(&["absent", "STAND-IN"]).status.success());
        let output = desk.run(&["absent", "STAND-IN("]);
        assert!(
            !output.status.success(),
            "a broken pattern: {}",
            text(&output)
        );
        // A client that has gone shows nothing, so it can take no key and prove nothing.
        desk.open("#!/bin/sh\necho STAND-IN\nexit 3\n");
        assert!(soon(|| !desk.run(&["key", "Enter"]).status.success()));
        for arguments in [["type", "text"], ["absent", "something else"]] {
            let output = desk.run(&arguments);
            assert!(!output.status.success(), "{arguments:?}: {}", text(&output));
        }
    }

    #[test]
    fn typed_text_arrives_whole() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        desk.open(
            "#!/bin/sh\necho STAND-IN\nwhile IFS= read -r line; do printf '%s\\n' \"$line\" >> \"$QA/typed\"; done\n",
        );
        let texts = [
            "SELECT 'a;b'",
            "C-r",
            "-- a note",
            "\\d orders",
            "SELECT 1;",
        ];
        for typed in texts {
            desk.ok(&["type", typed]);
            desk.ok(&["key", "Enter"]);
        }
        let expected = texts.map(|typed| format!("{typed}\n")).concat();
        let mut arrived = String::new();
        soon(|| {
            arrived = fs::read_to_string(desk.path("typed")).unwrap_or_default();
            arrived.lines().count() >= texts.len()
        });
        assert_eq!(arrived, expected);
    }

    /// tmux types a name that it does not know as text, into the statement that is shown.
    #[test]
    fn keys_are_pressed_and_never_spelled_out() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        desk.open("#!/bin/sh\nstty raw -echo\necho STAND-IN\nexec cat > \"$QA/pressed\"\n");
        assert!(!desk.run(&["key", "Tab", "NoSuchKey"]).status.success());
        // What the skill names, and one of each kind that the workbench uses.
        let keys = [
            "C-r", "C-c", "C-p", "C-k", "C-q", "C-Space", "Escape", "Enter", "BTab", "BSpace",
            "DC", "Up", "Home", "PageDown", "F5", "C-Left", "S-F3", "M-BSpace", "/", ";", "-", "x",
        ];
        desk.ok(&[&["key"], keys.as_slice()].concat());
        let mut pressed = String::new();
        assert!(soon(|| {
            pressed = fs::read_to_string(desk.path("pressed")).unwrap_or_default();
            pressed.ends_with('x')
        }));
        assert!(
            pressed.starts_with('\x12'),
            "Ctrl+R comes first: {pressed:?}"
        );
        assert!(pressed.ends_with("/;-x"), "{pressed:?}");
        for name in keys.iter().filter(|name| name.len() > 1) {
            assert!(!pressed.contains(name), "{name} was typed: {pressed:?}");
        }
    }

    /// Bash cuts the history file to 500 lines when it starts without the user's settings.
    #[test]
    fn open_leaves_the_shell_history_of_the_caller_alone() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        let history = desk.path("home/.bash_history");
        let before: String = (0..2000).map(|line| format!("command {line}\n")).collect();
        fs::write(&history, &before).expect("a history");
        desk.open(&format!("{DRAW}{}", RESTORE.join("\n")));
        desk.ok(&["close"]);
        let after = fs::read_to_string(&history).expect("the history");
        assert!(
            after == before,
            "{} of {} lines are left",
            after.lines().count(),
            before.lines().count()
        );
    }

    /// `up` tells the second checkout to use the server of the first. A screen that is
    /// saved in one must then not show the client of the other.
    #[test]
    fn two_checkouts_on_one_server_have_a_terminal_each() {
        if !has("tmux") {
            return;
        }
        let desk = Desk::with_a_free_port();
        desk.checkout("two");
        for checkout in ["one", "two"] {
            executable(
                &desk.path("client"),
                &format!("#!/bin/sh\necho 'STAND-IN of {checkout}'\nsleep 600\n"),
            );
            let opened = desk.run_in(checkout, &["open", "80x24"]);
            assert!(opened.status.success(), "{}", text(&opened));
            let mine = format!("STAND-IN of {checkout}");
            let shown = desk.run_in(checkout, &["wait", &mine, "60"]);
            assert!(shown.status.success(), "{checkout}: {}", text(&shown));
        }
        let screen = desk.ok(&["shot", "mine"]);
        assert!(screen.contains("STAND-IN of one"), "it saved: {screen}");
    }

    /// The bash block of the skill that opens the client.
    fn example() -> String {
        read(SKILL)
            .split("```bash\n")
            .skip(1)
            .filter_map(|block| block.split("```").next())
            .find(|block| block.contains("$v open "))
            .expect("an example that opens the client")
            .to_owned()
    }

    /// The example presses the run key as soon as its first `wait` returns. While the
    /// client still connects, that key does nothing.
    #[test]
    fn the_first_wait_of_the_example_does_not_pass_before_the_client_is_connected() {
        if !has("tmux") {
            return;
        }
        let example = example();
        let (_, opened) = example.split_once("$v open ").expect("it opens the client");
        let phrase = opened
            .split_once("$v wait '")
            .and_then(|(_, rest)| rest.split('\'').next())
            .expect("a phrase to wait for");
        let silent = someone_elses_server();
        let desk = Desk::new(port_of(&silent));
        let script = |arguments: &[&str]| {
            desk.command("one", "bash")
                .env("IGNATIUS_BIN", env!("CARGO_BIN_EXE_ignatius"))
                .arg(SCRIPT)
                .args(arguments)
                .output()
                .expect("bash runs")
        };
        assert!(script(&["open", "100x30"]).status.success());
        let connecting = script(&["wait", "Connecting", "60"]);
        assert!(connecting.status.success(), "{}", text(&connecting));
        assert!(
            !script(&["wait", phrase, "2"]).status.success(),
            "'{phrase}' is on the screen of a client that is not connected"
        );
    }

    #[test]
    fn the_example_runs_as_it_is_written() {
        if !has("tmux") {
            return;
        }
        let Some(uri) = std::env::var("IGNATIUS_TEST_PG_URI")
            .ok()
            .filter(|uri| !uri.is_empty())
        else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return;
        };
        let port = uri
            .rsplit_once(':')
            .and_then(|(_, rest)| rest.split('/').next())
            .and_then(|port| port.parse().ok())
            .unwrap_or_default();
        let desk = Desk::new(port);
        if desk.ok(&["uri"]).trim() != uri {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not the synthetic fixture");
            return;
        }
        let example = example();
        assert!(
            !example.contains("/tmp/"),
            "two users would share that file"
        );
        let output = desk
            .command("one", "bash")
            .env("IGNATIUS_BIN", env!("CARGO_BIN_EXE_ignatius"))
            .args(["-euc", &format!("v='bash {SCRIPT}'\n{example}")])
            .output()
            .expect("bash runs");
        assert!(output.status.success(), "{}", text(&output));
        let saved = fs::read_to_string(desk.path("one/target/verify/hostile-text.txt"))
            .expect("the saved screen");
        assert!(saved.contains("\\x1B[2J"), "the escape sequence: {saved}");

        // The skill also asks for a look at `--plain`, which `Ctrl+Q` does not end.
        let leave = "for step in 'open 80x24 --plain' 'wait => 60' 'type \\q' 'key Enter' close; \
                     do bash \"$0\" $step; done";
        let output = desk
            .command("one", "bash")
            .env("IGNATIUS_BIN", env!("CARGO_BIN_EXE_ignatius"))
            .args(["-euc", leave, SCRIPT])
            .output()
            .expect("bash runs");
        assert!(output.status.success(), "plain mode: {}", text(&output));
    }
}
