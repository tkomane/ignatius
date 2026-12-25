//! Keeps a test's git away from the repository that its caller works in.

use std::process::Command;

/// Git exports these to a hook, and every program below it inherits them. A
/// repository made in a temporary folder is then the caller's own instead.
const NAMES_A_REPOSITORY: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

/// A program that finds its repository from its directory alone, as git does
/// and as a shell script that calls git does.
pub fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    for name in NAMES_A_REPOSITORY {
        command.env_remove(name);
    }
    command
}
