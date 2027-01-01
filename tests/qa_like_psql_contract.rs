//! QA contract: what `psql` reads from a password file and from `PGCONNECT_TIMEOUT`,
//! Ignatius reads too. Both programs answer here, and their answers are compared.
//!
//! Set `IGNATIUS_TEST_PG_URI` for these tests, and have `psql` on `PATH`. Without
//! one of them they skip.

#![allow(clippy::print_stderr)]

use std::process::Command;

const PROGRAM: &str = env!("CARGO_BIN_EXE_ignatius");

struct Server {
    uri: String,
    home: tempfile::TempDir,
}

/// Where the server is, as a password file and a connection string say it.
struct Place {
    host: String,
    port: String,
    database: String,
}

impl Server {
    fn or_skip() -> Option<Self> {
        let Ok(uri) = std::env::var("IGNATIUS_TEST_PG_URI") else {
            eprintln!("skipping: IGNATIUS_TEST_PG_URI is not set");
            return None;
        };
        let psql = Command::new("psql").arg("--version").output();
        if uri.is_empty() || !psql.is_ok_and(|ran| ran.status.success()) {
            eprintln!("skipping: no server, or no psql on PATH");
            return None;
        }
        let home = tempfile::tempdir().expect("a folder");
        Some(Self { uri, home })
    }

    fn place(&self) -> Place {
        let (_, rest) = self.uri.rsplit_once('@').expect("a user in the URI");
        let (address, rest) = rest.split_once('/').expect("a database in the URI");
        let (host, port) = address.rsplit_once(':').expect("a port in the URI");
        Place {
            host: host.to_owned(),
            port: port.to_owned(),
            database: rest.split('?').next().expect("a name").to_owned(),
        }
    }

    fn clean(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().to_uppercase().starts_with("PG") {
                command.env_remove(name);
            }
        }
        command
            .env("IGNATIUS_CONFIG_DIR", self.home.path().join("config"))
            .env("IGNATIUS_DATA_DIR", self.home.path().join("data"));
        command
    }

    /// Whether `psql` and Ignatius answer `SELECT 1` at `target` with `variables`.
    fn both(&self, target: &str, variables: &[(&str, &str)]) -> (bool, bool, String) {
        let psql = self
            .clean("psql")
            .envs(variables.iter().copied())
            .args(["-X", "-w", "-A", "-t", "-c", "SELECT 1", target])
            .output()
            .expect("run psql");
        let own = self
            .clean(PROGRAM)
            .envs(variables.iter().copied())
            .args(["query", target, "-c", "SELECT 1"])
            .output()
            .expect("run ignatius");
        let said = format!(
            "psql: {}ignatius: {}",
            String::from_utf8_lossy(&psql.stderr),
            String::from_utf8_lossy(&own.stderr)
        );
        (psql.status.success(), own.status.success(), said)
    }

    fn sets(&self, sql: &str) {
        let ran = self
            .clean(PROGRAM)
            .args(["query", &self.uri, "-c", sql])
            .output()
            .expect("run SQL");
        let said = String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success(), "{said}");
    }
}

#[test]
fn a_password_file_opens_the_same_doors_as_for_psql() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let Place {
        host,
        port,
        database,
    } = server.place();
    let role = format!("ig_qa_pass_{}", std::process::id());
    server.sets(&format!("CREATE ROLE {role} LOGIN"));
    let target = format!("host={host} port={port} dbname={database} user={role}");
    let file = server.home.path().join("passwords");
    let line = format!("{host}:{port}:{database}:{role}:");

    let mut wrong = Vec::new();
    let mut opened = 0;
    let mut set = "";
    for (password, written) in [
        ("a", "a:b"),
        ("a", "a:\r\n"),
        ("a", r"a\"),
        ("a", r"\a"),
        (r"a\", r"a\"),
        (r"a\", "a\\\r\n"),
        (r"a\", r"a\\:rest"),
        ("a:b", "a:b"),
        ("a:b", r"a\:b:c"),
        (r"a:b\c", r"a\:b\c"),
        (r"a:b\c", "a\\:b\\\\c\n"),
        ("a ", "a \n"),
        ("a:", "a:"),
        ("a:", r"a\:"),
    ] {
        if set != password {
            set = password;
            let quoted = password.replace('\\', r"\\");
            server.sets(&format!("ALTER ROLE {role} PASSWORD E'{quoted}'"));
        }
        std::fs::write(&file, format!("# a note\n{line}{written}")).expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let only_owner = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(&file, only_owner).expect("permissions");
        }
        let passfile = file.to_str().expect("a path");
        let (psql, own, said) = server.both(&target, &[("PGPASSFILE", passfile)]);
        opened += usize::from(psql);
        if psql != own {
            wrong.push(format!("{password:?} written {written:?}: {said}"));
        }
    }
    server.sets(&format!("DROP ROLE {role}"));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(opened, 10, "the server asks for a password");
}

#[test]
fn a_connect_timeout_is_taken_or_refused_as_by_psql() {
    let Some(server) = Server::or_skip() else {
        return;
    };
    let with = if server.uri.contains('?') { '&' } else { '?' };
    let own_timeout = format!("{}{with}connect_timeout=9", server.uri);
    let mut answers = Vec::new();
    for value in [
        "",
        " ",
        "9",
        " 9 ",
        "+9",
        "0",
        "-1",
        "9s",
        "0x9",
        "2147483648",
    ] {
        for target in [&server.uri, &own_timeout] {
            let (psql, own, said) = server.both(target, &[("PGCONNECT_TIMEOUT", value)]);
            assert_eq!(psql, own, "{value:?}: {said}");
            answers.push(own);
        }
    }
    assert!(answers.contains(&true) && answers.contains(&false));
}
