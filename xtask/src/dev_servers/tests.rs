use std::ffi::{OsStr, OsString};
use std::path::Path;

use super::{
    COMPOSE_PORT_VARIABLE, COMPOSE_TLS_PORT_VARIABLE, DevServers, SHARED_PORT, SHARED_PROJECT,
};

const COMPOSE_FILE: &str = include_str!("../../../docker/compose.yaml");

fn resolve(setting: &str, root: &str) -> Result<DevServers, String> {
    DevServers::resolve(Some(OsStr::new(setting)), Path::new(root))
}

fn private(setting: &str, root: &str) -> DevServers {
    resolve(setting, root).expect("a private pair")
}

fn compose_arguments(servers: &DevServers) -> Vec<OsString> {
    servers
        .compose(Path::new("/work/one"), &["down", "-v"])
        .get_args()
        .map(OsStr::to_owned)
        .collect()
}

#[test]
fn an_unset_variable_keeps_the_shared_names_and_ports() {
    let servers = DevServers::resolve(None, Path::new("/work/one")).expect("the default");
    assert_eq!(
        servers,
        DevServers {
            project: "ignatius-dev".to_owned(),
            port: 55432,
            tls_port: 55433,
        }
    );
    assert!(servers.is_shared());
}

#[test]
fn naming_the_shared_port_means_the_shared_servers() {
    assert_eq!(private("55432", "/work/one"), DevServers::shared());
}

#[test]
fn a_port_gives_the_checkout_its_own_project_and_two_ports() {
    let servers = private("55442", "/work/one");
    assert_eq!((servers.port, servers.tls_port), (55442, 55443));
    assert!(servers.project.starts_with("ignatius-dev-55442-"));
    assert!(!servers.is_shared());
    assert_eq!(servers, private("55442", "/work/one"), "the name is stable");
}

#[test]
fn a_private_project_name_is_one_compose_accepts() {
    let name = private("55442", "/Work/With Spaces/And_Capitals").project;
    assert!(
        name.bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
        "{name}"
    );
}

#[test]
fn two_checkouts_on_one_port_never_share_a_project() {
    assert_ne!(
        private("55442", "/work/one").project,
        private("55442", "/work/two").project
    );
}

#[test]
fn an_unusable_port_is_refused_instead_of_falling_back_to_the_shared_servers() {
    for setting in ["", " ", "0", "80", "65535", "65536", "-1", "55442 ", "port"] {
        let error = resolve(setting, "/work/one").expect_err(setting);
        assert!(error.contains("IGNATIUS_DEV_PORT"), "{setting:?}: {error}");
    }
}

#[test]
fn a_pair_that_would_take_a_shared_port_is_refused() {
    for setting in ["55431", "55433"] {
        let error = resolve(setting, "/work/one").expect_err(setting);
        assert!(error.contains("overlaps"), "{error}");
    }
    assert!(resolve("55430", "/work/one").is_ok());
    assert!(resolve("55434", "/work/one").is_ok());
}

#[test]
fn every_compose_command_names_its_project_and_ports() {
    for servers in [DevServers::shared(), private("55442", "/work/one")] {
        let arguments = compose_arguments(&servers);
        assert_eq!(arguments[..3], ["compose", "-p", &servers.project]);
        assert_eq!(arguments[arguments.len() - 2..], ["down", "-v"]);

        let command = servers.compose(Path::new("/work/one"), &["up"]);
        let set: Vec<_> = command.get_envs().collect();
        for (name, port) in [
            (COMPOSE_PORT_VARIABLE, servers.port),
            (COMPOSE_TLS_PORT_VARIABLE, servers.tls_port),
        ] {
            let value = OsString::from(port.to_string());
            assert!(
                set.contains(&(OsStr::new(name), Some(value.as_os_str()))),
                "{name} is not {port}: {set:?}"
            );
        }
    }
}

/// CI and people run compose without xtask, so the file has defaults of its own.
#[test]
fn the_compose_file_has_the_same_defaults() {
    for line in [
        format!("name: {SHARED_PROJECT}\n"),
        format!("\"127.0.0.1:${{{COMPOSE_PORT_VARIABLE}:-{SHARED_PORT}}}:5432\"\n"),
        format!(
            "\"127.0.0.1:${{{COMPOSE_TLS_PORT_VARIABLE}:-{}}}:5432\"\n",
            SHARED_PORT + 1
        ),
    ] {
        assert_eq!(COMPOSE_FILE.matches(&line).count(), 1, "{line}");
    }
    assert!(
        !COMPOSE_FILE.contains(super::PORT_VARIABLE),
        "compose run by hand must keep meaning the shared servers"
    );
}
