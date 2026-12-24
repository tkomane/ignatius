//! Connection targets, precedence, TLS policy and secret references.

pub mod cloud;
mod options;
pub mod passfile;
pub mod service;
pub mod target;

pub use passfile::Lookup as PassfileLookup;
pub use service::ServiceFile;
pub use target::{
    ConnectionArgs, ConnectionTarget, DEFAULT_PORT, Endpoint, EnvSnapshot, Environment, Host,
    MAX_APPLICATION_NAME_BYTES, MAX_CPU_INDEX_TUPLE_COST, MAX_CPU_OPERATOR_COST,
    MAX_CPU_TUPLE_COST, MAX_CURSOR_TUPLE_FRACTION, MAX_DEFAULT_STATISTICS_TARGET,
    MAX_EFFECTIVE_CACHE_SIZE_KB, MAX_EFFECTIVE_IO_CONCURRENCY, MAX_ENDPOINTS,
    MAX_EXTRA_FLOAT_DIGITS, MAX_FROM_COLLAPSE_LIMIT, MAX_GEQO_EFFORT, MAX_GEQO_SEED,
    MAX_GEQO_SELECTION_BIAS, MAX_GEQO_THRESHOLD, MAX_HASH_MEM_MULTIPLIER, MAX_JIT_ABOVE_COST,
    MAX_JIT_INLINE_ABOVE_COST, MAX_JIT_OPTIMIZE_ABOVE_COST, MAX_JOIN_COLLAPSE_LIMIT,
    MAX_MAINTENANCE_WORK_MEM_KB, MAX_PARALLEL_INDEX_SCAN_SIZE_KB, MAX_PARALLEL_MAINTENANCE_WORKERS,
    MAX_PARALLEL_SETUP_COST, MAX_PARALLEL_TABLE_SCAN_SIZE_KB, MAX_PARALLEL_TUPLE_COST,
    MAX_PARALLEL_WORKERS_PER_GATHER, MAX_RANDOM_PAGE_COST, MAX_ROLE_NAME_BYTES,
    MAX_SEARCH_PATH_SCHEMAS, MAX_SEQ_PAGE_COST, MAX_TIMEOUT_DURATION, MAX_TIMEZONE_BYTES,
    MAX_VACUUM_COST_DELAY_MS, MAX_WORK_MEM_KB, MIN_CPU_INDEX_TUPLE_COST, MIN_CPU_OPERATOR_COST,
    MIN_CPU_TUPLE_COST, MIN_CURSOR_TUPLE_FRACTION, MIN_DEFAULT_STATISTICS_TARGET,
    MIN_EFFECTIVE_CACHE_SIZE_KB, MIN_EXTRA_FLOAT_DIGITS, MIN_FROM_COLLAPSE_LIMIT, MIN_GEQO_EFFORT,
    MIN_GEQO_SEED, MIN_GEQO_SELECTION_BIAS, MIN_GEQO_THRESHOLD, MIN_HASH_MEM_MULTIPLIER,
    MIN_JIT_ABOVE_COST, MIN_JIT_INLINE_ABOVE_COST, MIN_JIT_OPTIMIZE_ABOVE_COST,
    MIN_JOIN_COLLAPSE_LIMIT, MIN_MAINTENANCE_WORK_MEM_KB, MIN_PARALLEL_INDEX_SCAN_SIZE_KB,
    MIN_PARALLEL_SETUP_COST, MIN_PARALLEL_TABLE_SCAN_SIZE_KB, MIN_PARALLEL_TUPLE_COST,
    MIN_RANDOM_PAGE_COST, MIN_SEQ_PAGE_COST, MIN_VACUUM_COST_DELAY_MS, MIN_WORK_MEM_KB,
    ResolutionNote, SessionPlannerGuc, SessionTimeoutKind, SslMode, TargetSessionAttrs,
    format_set_read_only_sql, format_set_search_path_sql, format_timeout_duration,
    format_timeout_input, parse_bytea_output_input, parse_client_min_messages_input,
    parse_connection_string, parse_constraint_exclusion_input, parse_cpu_index_tuple_cost_input,
    parse_cpu_operator_cost_input, parse_cpu_tuple_cost_input, parse_cursor_tuple_fraction_input,
    parse_datestyle_order_input, parse_default_statistics_target_input,
    parse_effective_cache_size_input, parse_effective_io_concurrency_input,
    parse_extra_float_digits_input, parse_from_collapse_limit_input, parse_geqo_effort_input,
    parse_geqo_seed_input, parse_geqo_selection_bias_input, parse_geqo_threshold_input,
    parse_hash_mem_multiplier_input, parse_intervalstyle_input, parse_jit_above_cost_input,
    parse_jit_inline_above_cost_input, parse_jit_optimize_above_cost_input,
    parse_join_collapse_limit_input, parse_maintenance_work_mem_input,
    parse_min_parallel_index_scan_size_input, parse_min_parallel_table_scan_size_input,
    parse_parallel_maintenance_workers_input, parse_parallel_setup_cost_input,
    parse_parallel_tuple_cost_input, parse_parallel_workers_input, parse_pg_bool_guc_input,
    parse_plan_cache_mode_input, parse_random_page_cost_input, parse_role_name_input,
    parse_search_path, parse_seq_page_cost_input, parse_synchronous_commit_input,
    parse_timeout_duration, parse_timezone_input, parse_vacuum_cost_delay_input,
    parse_work_mem_input, resolve, validate_application_name_input,
};
