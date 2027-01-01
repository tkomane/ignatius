//! Safe, ephemeral connection choices for the interactive picker.
//!
//! The configuration file remains the authority for named connections. This
//! module copies only the fields that are safe and useful to show, so the
//! application model never needs to carry a whole profile or its unknown
//! values. A selected row carries its name back to the runtime, which resolves
//! the real target through the existing connection boundary.

use crate::config::schema::Profile;
use crate::connection::cloud::ProviderPresentation;
use crate::connection::{ConnectionTarget, Environment};
use std::collections::BTreeMap;

/// Maximum number of Unicode scalar values in one row's derived detail.
const MAX_DETAIL_CHARS: usize = 240;

/// Safe display data for one configured connection profile.
///
/// This is deliberately not a clone of [`Profile`]. In particular, the
/// flattened unknown-field map is not copied, because it may contain a value
/// that the profile validator must refuse, including a password-shaped field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionProfileSummary {
    /// The profile map key.
    pub name: String,
    /// Optional human description.
    pub description: Option<String>,
    /// Safe location hint, without resolving environment or service files.
    pub location: String,
    /// Safe database hint.
    pub database: String,
    /// Safe role hint.
    pub user: String,
    /// Configured TLS mode, or an explicit statement that the target default
    /// will decide it.
    pub transport: String,
    /// Requested session routing policy when set and not `any`.
    pub target_session_attrs: Option<String>,
    /// Configured `statement_timeout` display string when set.
    pub statement_timeout: Option<String>,
    /// Configured `lock_timeout` display string when set.
    pub lock_timeout: Option<String>,
    /// Configured `idle_in_transaction_session_timeout` display string when set.
    pub idle_in_transaction_session_timeout: Option<String>,
    /// Configured `search_path` display string when set.
    pub search_path: Option<String>,
    /// Configured classification, or the default unclassified state.
    pub environment: String,
    /// The same classification for the header, or `None` where the profile holds
    /// one that is refused.
    pub classification: Option<Environment>,
    /// Whether the profile asks PostgreSQL to make the session read-only.
    pub read_only: bool,
    /// Provider name only, never a token or command output.
    pub auth: Option<String>,
    /// Safe facts used by the connection trust surface after a switch.
    pub provider_presentation: Option<ProviderPresentation>,
    /// A safe validation headline when the profile needs attention.
    pub validation: Option<String>,
}

impl ConnectionProfileSummary {
    /// Builds a safe summary from one profile and resolved provider presentation facts.
    #[must_use]
    pub fn from_profile(
        name: &str,
        profile: &Profile,
        provider_presentations: &BTreeMap<String, ProviderPresentation>,
    ) -> Self {
        let validation = profile.validate(name).err().map(|error| error.headline);
        let auth = profile.auth.clone();
        let provider_presentation = auth
            .as_deref()
            .and_then(|provider| provider_presentations.get(provider))
            .cloned();

        Self {
            // The name is also the resolver key, so preserve it exactly. The
            // renderer owns viewport clipping and display sanitisation.
            name: name.to_owned(),
            description: profile.description.as_deref().map(bounded),
            location: bounded(&location(profile)),
            database: bounded(&profile.dbname.as_deref().map_or_else(
                || "database from environment/defaults".to_owned(),
                |value| value.to_owned(),
            )),
            user: bounded(&profile.user.as_deref().map_or_else(
                || "role from environment/defaults".to_owned(),
                |value| value.to_owned(),
            )),
            transport: bounded(&profile.sslmode.as_deref().map_or_else(
                || "TLS from target defaults".to_owned(),
                |value| format!("TLS {value}"),
            )),
            target_session_attrs: profile
                .target_session_attrs
                .as_deref()
                .and_then(|value| crate::connection::TargetSessionAttrs::parse(value).ok())
                .filter(|attrs| *attrs != crate::connection::TargetSessionAttrs::Any)
                .map(|attrs| attrs.as_str().to_owned()),
            statement_timeout: profile
                .statement_timeout
                .as_deref()
                .and_then(|value| crate::connection::parse_timeout_duration(value).ok())
                .map(crate::connection::format_timeout_duration),
            lock_timeout: profile
                .lock_timeout
                .as_deref()
                .and_then(|value| crate::connection::parse_timeout_duration(value).ok())
                .map(crate::connection::format_timeout_duration),
            idle_in_transaction_session_timeout: profile
                .idle_in_transaction_session_timeout
                .as_deref()
                .and_then(|value| crate::connection::parse_timeout_duration(value).ok())
                .map(crate::connection::format_timeout_duration),
            search_path: profile
                .search_path
                .as_deref()
                .and_then(|value| crate::connection::parse_search_path(value).ok())
                .map(|schemas| bounded(&schemas.join(", "))),
            environment: bounded(&profile.environment.as_deref().map_or_else(
                || "environment unclassified".to_owned(),
                |value| format!("environment {value}"),
            )),
            classification: profile
                .environment
                .as_deref()
                .map_or(Some(Environment::Unclassified), |value| {
                    Environment::parse(value).ok()
                }),
            read_only: profile.read_only,
            auth,
            provider_presentation,
            validation: validation.map(|value| bounded(&value)),
        }
    }

    /// The single detail line shown beside the profile name.
    #[must_use]
    pub fn detail(&self) -> String {
        let mut parts = vec![
            self.location.clone(),
            self.database.clone(),
            self.user.clone(),
            self.transport.clone(),
            self.environment.clone(),
        ];
        if let Some(attrs) = &self.target_session_attrs {
            parts.push(format!("target-session-attrs {attrs}"));
        }
        if let Some(timeout) = &self.statement_timeout {
            parts.push(format!("statement-timeout {timeout}"));
        }
        if let Some(timeout) = &self.lock_timeout {
            parts.push(format!("lock-timeout {timeout}"));
        }
        if let Some(timeout) = &self.idle_in_transaction_session_timeout {
            parts.push(format!("idle-in-tx-timeout {timeout}"));
        }
        if let Some(search_path) = &self.search_path {
            parts.push(format!("search-path {search_path}"));
        }
        if self.read_only {
            parts.push("read-only".to_owned());
        }
        if let Some(provider) = &self.auth {
            parts.push(format!("provider {provider}"));
        }
        if let Some(description) = &self.description
            && !description.trim().is_empty()
        {
            parts.push(format!("description {description}"));
        }
        if let Some(validation) = &self.validation {
            parts.push(format!("configuration needs attention: {validation}"));
        }
        bounded(&parts.join(" | "))
    }
}

/// Safe display data for the connection that the command line asked for.
///
/// The runtime keeps the address and its flags. This holds no password, and no part
/// of the address that the header would not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedConnection {
    /// Role, endpoints and database, without a credential.
    pub target: String,
    /// Requested TLS mode.
    pub transport: String,
    /// The classification that was asked for.
    pub environment: Environment,
    /// Whether the session was asked to be read-only.
    pub read_only: bool,
    /// Provider name only, never a token or command output.
    pub auth: Option<String>,
    /// Safe facts used by the connection trust surface.
    pub provider_presentation: Option<ProviderPresentation>,
}

impl StartedConnection {
    /// Copies what is safe to show from the target that the session started with.
    #[must_use]
    pub fn from_target(
        target: &ConnectionTarget,
        provider_presentations: &BTreeMap<String, ProviderPresentation>,
    ) -> Self {
        Self {
            target: target.safe_display(),
            transport: target.sslmode.as_str().to_owned(),
            environment: target.environment.clone(),
            read_only: target.read_only,
            auth: target.auth.clone(),
            provider_presentation: target
                .auth
                .as_deref()
                .and_then(|provider| provider_presentations.get(provider))
                .cloned(),
        }
    }

    /// The single detail line shown beside the choice.
    #[must_use]
    pub fn detail(&self) -> String {
        let mut parts = vec![
            self.target.clone(),
            format!("TLS {}", self.transport),
            format!("environment {}", self.environment.label()),
        ];
        if self.read_only {
            parts.push("read-only".to_owned());
        }
        if let Some(provider) = &self.auth {
            parts.push(format!("provider {provider}"));
        }
        bounded(&parts.join(" | "))
    }
}

/// Builds summaries in the configuration map's deterministic order.
#[must_use]
pub fn summaries(
    profiles: &BTreeMap<String, Profile>,
    provider_presentations: &BTreeMap<String, ProviderPresentation>,
) -> Vec<ConnectionProfileSummary> {
    profiles
        .iter()
        .map(|(name, profile)| {
            ConnectionProfileSummary::from_profile(name, profile, provider_presentations)
        })
        .collect()
}

/// Describes a profile's configured host(s) and port without claiming resolution.
fn location(profile: &Profile) -> String {
    match (profile.host.as_deref(), profile.port) {
        (Some(host), port) if host.contains(',') => {
            let hosts: Vec<&str> = host
                .split(',')
                .map(str::trim)
                .filter(|segment| !segment.is_empty())
                .collect();
            if hosts.len() > 1 {
                match port {
                    Some(port) => {
                        let rendered = hosts
                            .iter()
                            .map(|h| format!("{h}:{port}"))
                            .collect::<Vec<_>>()
                            .join(",");
                        format!("{rendered} ({} hosts)", hosts.len())
                    }
                    None => format!(
                        "{} ({} hosts, port from defaults)",
                        hosts.join(","),
                        hosts.len()
                    ),
                }
            } else {
                match port {
                    Some(port) => format!("{host}:{port}"),
                    None => format!("{host}:port from defaults"),
                }
            }
        }
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => format!("{host}:port from defaults"),
        (None, Some(port)) => format!("host from environment/defaults:{port}"),
        (None, None) => "host and port from environment/defaults".to_owned(),
    }
}

/// Bounds display-derived text without changing the source configuration.
fn bounded(text: &str) -> String {
    let mut value: String = text.chars().take(MAX_DETAIL_CHARS).collect();
    if text.chars().count() > MAX_DETAIL_CHARS {
        value.push_str("...");
    }
    value
}

#[cfg(test)]
mod tests;
