//! Connection targets, precedence, TLS policy and secret references.

pub mod cloud;
pub mod passfile;
pub mod service;
pub mod target;

pub use passfile::Lookup as PassfileLookup;
pub use service::ServiceFile;
pub use target::{
    ConnectionArgs, ConnectionTarget, DEFAULT_PORT, Endpoint, EnvSnapshot, Environment, Host,
    MAX_APPLICATION_NAME_BYTES, MAX_ENDPOINTS, MAX_SEARCH_PATH_SCHEMAS, MAX_TIMEOUT_DURATION,
    MAX_TIMEZONE_BYTES, ResolutionNote, SessionTimeoutKind, SslMode, TargetSessionAttrs,
    format_set_read_only_sql, format_set_search_path_sql, format_timeout_duration,
    format_timeout_input, parse_connection_string, parse_search_path, parse_timeout_duration,
    parse_timezone_input, resolve, validate_application_name_input,
};
