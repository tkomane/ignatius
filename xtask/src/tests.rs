use super::{built_binary, has_meaningful_stdout};

#[test]
fn empty_compose_output_is_not_a_running_database() {
    assert!(!has_meaningful_stdout(true, b"\n"));
}

#[test]
fn a_compose_container_id_is_running_database_evidence() {
    assert!(has_meaningful_stdout(true, b"container-id\n"));
}

#[test]
fn a_failed_compose_query_is_not_running_database_evidence() {
    assert!(!has_meaningful_stdout(false, b"container-id\n"));
}

/// Cargo can build outside `target/release`, where an older binary may still lie.
#[test]
fn the_binary_to_install_is_the_one_that_cargo_names() {
    let messages = r#"{"reason":"compiler-artifact","target":{"name":"ignatius","kind":["lib"]},"executable":null}
not a message
{"reason":"compiler-artifact","target":{"name":"other","kind":["bin"]},"executable":"/elsewhere/other"}
{"reason":"compiler-artifact","target":{"name":"ignatius","kind":["bin"]},"executable":"/elsewhere/x86_64/release/ignatius"}
{"reason":"build-finished","success":true}"#;
    assert_eq!(
        built_binary(messages),
        Some("/elsewhere/x86_64/release/ignatius".into())
    );
    assert_eq!(built_binary("{\"reason\":\"build-finished\"}"), None);
}
