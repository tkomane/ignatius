//! Statement boundaries, result model, value rendering and output formats.

pub mod statements;
pub mod value;

pub mod classify;
pub mod completion;
pub mod copy_sql;
pub mod error_location;
pub mod export;
pub mod format;
pub mod highlight;
pub mod identifiers;
pub(crate) mod lexer;
pub(crate) mod number_order;
pub mod object_sql;
pub mod outline;
pub mod parameters;
pub mod plan;
pub mod result;
pub(crate) mod session_state;
pub mod statement_ops;
pub mod tx;
pub mod update;

pub use classify::{
    Impact, classify, classify_all, classify_sql, legacy_only_note, read_only_session_binds,
    runs_despite_read_only,
};
pub use export::{Abandoned, Export, Finished};
pub use format::{FormatError, FormattedSql, MAX_FORMAT_BYTES, ProtectedRegion, format_sql};
pub use highlight::{TokenKind, kind_at, tokens};
pub use identifiers::quote_identifier;
pub use parameters::{
    MAX_DISTINCT_PARAMETERS, NamedPlaceholder, ParameterBindings, ParameterError,
    ParameterTemplate, discover as discover_parameters,
};
pub use plan::{AttentionBasis, PlanDocument, PlanFact, PlanNode, PlanParseError};
pub use result::{Execution, ExecutionStatus, JobId, Notice, ResultSet, StatementResult};
pub use statements::{Statement, split, statement_at};
pub use update::{
    InsertColumnRefusal, InsertTarget, MAX_UPDATE_SQL_BYTES, RelationReference, UpdateColumn,
    UpdatePlan, UpdateRefusal, UpdateSource, map_insert_columns,
    parse_source as parse_update_source, plan_update,
};
pub use value::{
    Cell, NULL_MARKER, ReportText, display_width, sanitize_for_display, truncate_to_width,
};
