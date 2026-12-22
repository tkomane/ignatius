//! Which pair of disposable PostgreSQL servers a task acts on.
//!
//! Every checkout shares one pair unless `IGNATIUS_DEV_PORT` says otherwise.
//! The live tests use fixed object names, so two gates on one pair drop each
//! other's tables. Setting the variable gives this checkout a pair of its own.
//!
//! One variable decides everything. With a separate project name and ports, a
//! forgotten half would recreate the shared servers on other ports, or let
//! `db down` delete them.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use sha2::{Digest, Sha256};

/// Selects a private pair: the plain server takes this port, TLS the next one.
pub(crate) const PORT_VARIABLE: &str = "IGNATIUS_DEV_PORT";

/// The shared pair. Mirrors the defaults in `docker/compose.yaml`.
const SHARED_PROJECT: &str = "ignatius-dev";
const SHARED_PORT: u16 = 55432;

/// Set for `docker compose` only, and named differently from `PORT_VARIABLE` on
/// purpose. Compose run by hand must keep meaning the shared pair: reading the
/// same variable, it would move the shared servers to the private ports.
const COMPOSE_PORT_VARIABLE: &str = "IGNATIUS_COMPOSE_PORT";
const COMPOSE_TLS_PORT_VARIABLE: &str = "IGNATIUS_COMPOSE_TLS_PORT";

/// One pair of servers: its compose project and the two ports it publishes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DevServers {
    pub(crate) project: String,
    pub(crate) port: u16,
    pub(crate) tls_port: u16,
}

impl DevServers {
    /// The pair selected by the environment for the checkout at `root`.
    pub(crate) fn selected(root: &Path) -> Result<Self, String> {
        Self::resolve(std::env::var_os(PORT_VARIABLE).as_deref(), root)
    }

    fn resolve(setting: Option<&OsStr>, root: &Path) -> Result<Self, String> {
        let Some(setting) = setting else {
            return Ok(Self::shared());
        };
        // An empty value is refused, not read as unset. `db down` with a
        // variable that failed to expand would delete everyone's servers.
        let port = setting
            .to_str()
            .and_then(|text| text.parse::<u16>().ok())
            .filter(|port| (1024..u16::MAX).contains(port))
            .ok_or_else(|| {
                format!(
                    "{PORT_VARIABLE} must be a port from 1024 to 65534, not {setting:?}. \
                     Unset it to use the shared servers on {SHARED_PORT}."
                )
            })?;
        if port == SHARED_PORT {
            return Ok(Self::shared());
        }
        if port.abs_diff(SHARED_PORT) == 1 {
            return Err(format!(
                "{PORT_VARIABLE}={port} overlaps the shared servers. A pair takes two ports, \
                 and the shared one has {SHARED_PORT} and {}.",
                SHARED_PORT + 1
            ));
        }
        Ok(Self {
            project: private_project(port, root),
            port,
            tls_port: port + 1,
        })
    }

    fn shared() -> Self {
        Self {
            project: SHARED_PROJECT.to_owned(),
            port: SHARED_PORT,
            tls_port: SHARED_PORT + 1,
        }
    }

    pub(crate) fn is_shared(&self) -> bool {
        self.project == SHARED_PROJECT
    }

    /// One line naming the pair, so that a log says which servers it used.
    pub(crate) fn describe(&self) -> String {
        let owner = if self.is_shared() {
            "shared by every checkout"
        } else {
            "private to this checkout"
        };
        format!(
            "{} on ports {} and {}, {owner}",
            self.project, self.port, self.tls_port
        )
    }

    /// A `docker compose` command that can reach only this pair.
    ///
    /// The project is always named, because an exported `COMPOSE_PROJECT_NAME`
    /// would otherwise decide what `down` deletes.
    pub(crate) fn compose(&self, root: &Path, args: &[&str]) -> Command {
        let mut command = Command::new("docker");
        command
            .args(["compose", "-p", &self.project, "-f"])
            .arg(root.join("docker").join("compose.yaml"))
            .args(args)
            .env(COMPOSE_PORT_VARIABLE, self.port.to_string())
            .env(COMPOSE_TLS_PORT_VARIABLE, self.tls_port.to_string())
            .current_dir(root);
        command
    }
}

/// Names a private pair after its port and the checkout that asked for it.
///
/// Two checkouts can pick the same port. With the port alone in the name, the
/// second `db up` would replace the first one's servers and data. With the
/// checkout in it, Docker refuses the second because the port is taken.
fn private_project(port: u16, root: &Path) -> String {
    let digest = Sha256::digest(root.to_string_lossy().as_bytes());
    let checkout: String = digest
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{SHARED_PROJECT}-{port}-{checkout}")
}

#[cfg(test)]
mod tests;
