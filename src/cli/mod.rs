//! The command tree, its output contracts, and exit codes.
//!
//! The non-interactive surface is a contract, not a convenience: it never
//! prompts when it is not attached to a terminal, keeps data on stdout and
//! diagnostics on stderr, and returns documented exit codes.

mod client_tools;
mod fleet;
pub mod interactive;
pub mod output;
pub mod plain;
pub mod plan_history;
pub mod prompt;

use crate::ExitCode;
use crate::branding;
use crate::config::{self, Paths};
use crate::connection::{ConnectionArgs, EnvSnapshot, Environment, SslMode, TargetSessionAttrs};
use crate::diagnostics::doctor;
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
pub use fleet::FleetArgs;
use output::{Format, OutputOptions};
use secrecy::SecretString;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

/// A full-powered PostgreSQL workbench for the terminal.
#[derive(Debug, Parser)]
#[command(
    name = branding::BINARY_NAME,
    version = branding::VERSION,
    about = branding::TAGLINE,
    long_about = None,
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Global options shared by every command.
    #[command(flatten)]
    pub global: GlobalArgs,

    /// SQL files to preload into editor buffers at startup.
    #[arg(short = 'f', long = "file", value_name = "PATH")]
    pub file: Vec<PathBuf>,

    /// The command to run. Without one, the interactive client opens.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Options that apply to every command.
#[derive(Debug, Args, Clone, Default)]
pub struct GlobalArgs {
    /// Use this directory for configuration instead of the platform default.
    #[arg(long, global = true, value_name = "PATH")]
    pub config_dir: Option<PathBuf>,

    /// When to use colour.
    #[arg(long, global = true, value_name = "WHEN")]
    pub color: Option<ColorChoice>,

    /// Which colour depth to use.
    ///
    /// `auto` detects from the environment. `truecolor` and `256` paint the
    /// theme's surfaces; `16` uses the basic palette and leaves surfaces
    /// unpainted. `NO_COLOR` and `TERM=dumb` still win over any of them.
    #[arg(long, global = true, value_name = "DEPTH")]
    pub color_depth: Option<config::ColorDepthChoice>,

    /// Use ASCII instead of Unicode box drawing.
    #[arg(long, global = true)]
    pub ascii: bool,

    /// Which glyphs to draw with.
    ///
    /// `nerd-font` adds icons and needs a patched font. It is never chosen
    /// automatically, because whether the terminal's font carries the icon range
    /// cannot be detected from inside the terminal.
    #[arg(long, global = true, value_name = "TIER")]
    pub glyphs: Option<GlyphChoice>,

    /// Plain output: no colour, no box drawing, no decoration.
    #[arg(long, global = true)]
    pub plain: bool,

    /// Show technical detail in errors.
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Do not record statements in the history for this session.
    ///
    /// Configuration decides whether history is kept at all; this pauses it for
    /// one run without changing the file.
    #[arg(long, global = true)]
    pub no_history: bool,

    /// Skip the first-run interactive setup prompt when no configuration file exists
    /// (also honored when `IGNATIUS_NO_SETUP=1` or `true`).
    #[arg(long, global = true)]
    pub no_setup: bool,
}

/// Which glyphs may be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum GlyphChoice {
    /// Decide from the environment, falling back to ASCII when unsure.
    Auto,
    /// Box drawing and widely supported symbols.
    Unicode,
    /// ASCII only.
    Ascii,
    /// Icons from a patched Nerd Font.
    NerdFont,
}

impl GlyphChoice {
    const fn tier(self, unicode_capable: bool) -> crate::ui::GlyphTier {
        use crate::ui::GlyphTier;
        match self {
            Self::Auto => {
                if unicode_capable {
                    GlyphTier::Unicode
                } else {
                    GlyphTier::Ascii
                }
            }
            Self::Unicode => GlyphTier::Unicode,
            Self::Ascii => GlyphTier::Ascii,
            Self::NerdFont => GlyphTier::Nerd,
        }
    }
}

/// When colour may be emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum ColorChoice {
    /// Decide from the terminal and from `NO_COLOR`.
    Auto,
    /// Always.
    Always,
    /// Never.
    Never,
}

/// The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Open or test a connection.
    Connect {
        /// Connection target: a URI, a keyword string, or a database name.
        target: Option<String>,
        /// Test the connection and report each stage, without opening the client.
        #[arg(long)]
        check: bool,
        /// SQL files to preload into editor buffers at startup.
        #[arg(short = 'f', long = "file", value_name = "PATH")]
        file: Vec<PathBuf>,
        #[command(flatten)]
        connection: ConnectionOptions,
    },

    /// Execute SQL from an argument, a file, or standard input.
    Query {
        /// Connection target: a URI, a keyword string, or a database name.
        target: Option<String>,
        /// SQL to execute.
        #[arg(short = 'c', long, value_name = "SQL", conflicts_with = "file")]
        command: Option<String>,
        /// Read SQL from a file. Use `-` for standard input.
        #[arg(short = 'f', long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = Format::Table)]
        format: Format,
        /// Destination table for `--format insert`.
        #[arg(long, value_name = "TABLE")]
        insert_table: Option<String>,
        /// Read one named parameter from an environment variable.
        ///
        /// Repeat once per distinct `:name`, for example
        /// `--param-env customer_id=IGNATIUS_CUSTOMER_ID`. Values stay out of
        /// process arguments and are never printed by this command.
        #[arg(long = "param-env", value_name = "NAME=VARIABLE")]
        parameter_env: Vec<String>,
        /// Omit the header row.
        #[arg(long)]
        no_header: bool,
        /// Text used for SQL NULL in csv and tsv output.
        #[arg(long, value_name = "TEXT", default_value = "")]
        null: String,
        /// Maximum rows to hold in memory. Truncation is always reported.
        #[arg(long, value_name = "N")]
        max_rows: Option<usize>,
        /// Stream the result into a file instead of standard output.
        ///
        /// The entire result is not retained in memory. Individual values,
        /// rows and driver frames still use memory. An interrupted export
        /// leaves a `.partial` file and reports row progress and flush uncertainty.
        #[arg(short = 'o', long, value_name = "PATH")]
        output: Option<PathBuf>,
        /// Replace the output file if it already exists.
        #[arg(long)]
        force: bool,
        /// Allow a statement that writes when the target is classified as
        /// production.
        ///
        /// Without it, a production target refuses anything that is not a read.
        /// With `--read-only` instead, a single data statement runs and the
        /// server refuses the write.
        #[arg(long)]
        allow_write: bool,
        #[command(flatten)]
        connection: ConnectionOptions,
    },

    /// Inspect configuration.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },

    /// Check that this machine is set up correctly.
    Doctor {
        /// Emit the report as JSON.
        #[arg(long)]
        json: bool,
        /// Also test this connection target.
        #[arg(long, value_name = "TARGET")]
        target: Option<String>,
    },

    /// Print a shell completion script.
    Completion {
        /// The shell to generate for.
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },

    /// Read or clear the statements that have run.
    History {
        #[command(subcommand)]
        action: HistoryAction,
    },

    /// Lint SQL files or standard input without connecting to a server.
    #[command(name = "lint")]
    Lint(LintArgs),

    /// Inspect, plan, apply or verify versioned SQL migrations.
    #[command(name = "migrate")]
    Migrate(MigrateArgs),

    /// Generate a Markdown, JSON or Mermaid data dictionary from the catalog.
    #[command(name = "docs")]
    Docs(DocsArgs),

    /// Audit table growth, vacuum debt, sequence headroom and partitioning candidates.
    #[command(name = "growth")]
    Growth(GrowthArgs),

    /// Inspect partitions and generate reviewed range-partition DDL.
    #[command(name = "partition")]
    Partition(PartitionArgs),

    /// Print version and build identity.
    Version {
        /// Include build identity and source revision.
        #[arg(long)]
        verbose: bool,
    },

    /// Render or export a schema entity-relationship (ER) diagram.
    Diagram(DiagramArgs),

    /// Generate deterministic SQL DDL scripts for a schema or database object.
    Ddl(DdlArgs),

    /// Inspect live server activity, lock blocker chains, and database health metrics.
    Activity(ActivityArgs),

    /// Audit database roles, privilege grants, and Row-Level Security (RLS) policies.
    Audit(AuditArgs),

    /// Compare schemas and generate reviewable, transactional SQL migration scripts.
    Diff(DiffArgs),

    /// Bulk import data into a table using streaming COPY FROM STDIN.
    Import(ImportArgs),

    /// Bulk export queries or tables using streaming COPY TO STDOUT.
    Export(ExportArgs),

    /// Back up a database or schema using pg_dump with safe credential handling.
    Backup(BackupArgs),

    /// Restore a database or schema from backup using pg_restore.
    Restore(RestoreArgs),

    /// Prove an archive restores into a scratch database and matches the source.
    #[command(name = "restore-drill")]
    RestoreDrill(RestoreDrillArgs),

    /// Execute a stored procedure or function under a safe testing harness with rollback.
    #[command(name = "run-routine")]
    RunRoutine(RunRoutineArgs),

    /// Profile a PL/pgSQL routine for performance bottlenecks, dead code, and injection risks.
    #[command(name = "profile-routine")]
    ProfileRoutine(ProfileRoutineArgs),

    /// Listen for asynchronous pub/sub notifications on a channel.
    Listen(ListenArgs),

    /// Dispatch an asynchronous pub/sub notification to a channel.
    Notify(NotifyArgs),

    /// Execute or monitor database maintenance operations (vacuum, analyze, reindex, progress).
    Maintain(MaintainArgs),

    /// Profile query execution telemetry and stat statements forensics from pg_stat_statements.
    #[command(name = "profile-queries")]
    ProfileQueries(ProfileQueriesArgs),

    /// Analyze redundant indexes, B-tree bloat forensics, and unindexed foreign keys.
    #[command(name = "index-advisor")]
    IndexAdvisor(IndexAdvisorArgs),

    /// Observe transaction throughput, WAL write rates, checkpointer telemetry, and replication lag.
    #[command(name = "wal-stats")]
    WalStats(WalStatsArgs),

    /// Observe connection pool health, client wait queues, and server connection exhaustion.
    #[command(name = "pool-stats")]
    PoolStats(PoolStatsArgs),

    /// Analyze sensitive PII columns, infer masking rules, and generate anonymized view DDL.
    #[command(name = "mask-rules")]
    MaskRules(MaskRulesArgs),

    /// Execute cross-database copy and synchronization pipelines with topological DAG dependency ordering.
    #[command(name = "sync")]
    Sync(SyncArgs),

    /// Synthesize deterministic mock test fixtures across database tables with referential integrity.
    #[command(name = "seed")]
    Seed(SeedArgs),

    /// Inspect, show, or persist reusable SQL snippets and scratchpads.
    #[command(name = "snippet")]
    Snippet(SnippetArgs),

    /// Inspect, restore, or discard an unrecovered crash session journal.
    #[command(name = "recovery")]
    Recovery(RecoveryArgs),

    /// Inspect logical publications, subscriptions, and replication slot WAL retention.
    #[command(name = "replication")]
    Replication(ReplicationArgs),

    /// Inspect server configuration, HBA rules, extensions, tablespaces, and FDWs.
    #[command(name = "cluster")]
    Cluster(ClusterArgs),

    /// Browse table rows with bounded keyset pagination.
    #[command(name = "browse")]
    Browse(BrowseArgs),

    /// Capture extended EXPLAIN (BUFFERS, WAL, SETTINGS) telemetry or diff two query plans.
    #[command(name = "plan-diff")]
    PlanDiff(PlanDiffArgs),

    /// Capture or inspect a local query plan and latency timeline.
    PlanHistory(plan_history::PlanHistoryArgs),

    /// Profile a query result set or export it to HTML or Apache Parquet.
    #[command(name = "analytics")]
    Analytics(AnalyticsArgs),

    /// Benchmark one SQL query or compare baseline vs candidate latency with rollback isolation.
    #[command(name = "bench")]
    Bench(BenchArgs),

    /// Capture canonical schema snapshots or check a live database for schema drift.
    #[command(name = "snapshot")]
    Snapshot(SnapshotArgs),

    /// Parse, dry-run, or execute a Markdown SQL runbook with write-guard safety.
    #[command(name = "runbook")]
    Runbook(RunbookArgs),

    /// Compare named PostgreSQL profiles with read-only catalog probes.
    ///
    /// PGPASSWORD, PGSERVICE, PGSERVICEFILE, PGSSLMODE, PGTARGETSESSIONATTRS,
    /// PGSSLCERT and PGSSLKEY are not used, because one value would go to every
    /// server. Give each profile its own settings, and its password in the password
    /// file.
    Fleet(FleetArgs),

    /// Compare two local JSON or NDJSON result exports completely offline.
    #[command(name = "result-diff")]
    ResultDiff(ResultDiffArgs),

    /// List or inspect saved SQL queries and collections without connecting to a server.
    #[command(name = "queries")]
    Queries {
        #[command(subcommand)]
        action: QueriesAction,
    },

    /// Tune interactive preferences (icons, theme, density) or install bundled Nerd Font symbols.
    #[command(name = "setup")]
    Setup(SetupArgs),
}

/// Arguments for the setup command.
#[derive(Debug, Args, Clone, Default)]
#[command(after_long_help = crate::platform::font::SYMBOLS_FONT_LICENSE)]
pub struct SetupArgs {
    /// Install the bundled MIT-licensed Symbols Nerd Font Mono offline into your user font directory and exit.
    #[arg(long)]
    pub install_font: bool,
}

/// Arguments for the audit command.
#[derive(Debug, Args, Clone)]
pub struct AuditArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Filter tables, policies, and grants to one schema.
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Limit output to a single audit section: roles, rls, or grants.
    #[arg(long, value_enum)]
    pub section: Option<CliAuditSection>,
    /// Output format: table or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliActivityFormat::Table)]
    pub format: CliActivityFormat,
    /// Write the security audit report to a file instead of standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Audit section filter for the audit command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliAuditSection {
    /// Overview of database roles, attributes, and group memberships.
    Roles,
    /// Row-Level Security (RLS) posture and policy definitions.
    Rls,
    /// Tabular privilege grants across relations.
    Grants,
}

impl CliAuditSection {
    /// Maps CLI audit section to domain audit section.
    #[must_use]
    pub const fn into_domain(self) -> crate::audit::AuditSection {
        match self {
            Self::Roles => crate::audit::AuditSection::Roles,
            Self::Rls => crate::audit::AuditSection::RlsPolicies,
            Self::Grants => crate::audit::AuditSection::Grants,
        }
    }
}

/// Arguments for the diff command (`030-visual-schema-designer-and-migrations`).
#[derive(Debug, Args, Clone)]
pub struct DiffArgs {
    /// Connection target or source database: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Optional second connection target (e.g. staging or production database).
    #[arg(long, value_name = "TARGET")]
    pub target2: Option<String>,
    /// Source schema name (default: "public"). The script changes this schema.
    #[arg(long, value_name = "SCHEMA", default_value = "public")]
    pub source_schema: String,
    /// Target schema name: the shape the source schema should get (e.g. "staging").
    #[arg(long, value_name = "SCHEMA")]
    pub target_schema: Option<String>,
    /// Output representation format: sql (default), tree, or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliDiffFormat::Sql)]
    pub format: CliDiffFormat,
    /// Generate migration statements without BEGIN and COMMIT wrapper.
    #[arg(long)]
    pub no_transaction: bool,
    /// Write the schema diff or migration script to a file instead of standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Output representation format for schema diffs and migrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Default)]
#[clap(rename_all = "kebab-case")]
pub enum CliDiffFormat {
    /// Reviewable transactional SQL migration script (`BEGIN; ... COMMIT;`).
    #[default]
    Sql,
    /// Human-readable visual tree showing additions (+), modifications (~), and deletions (-).
    Tree,
    /// Machine-readable structured JSON report (`schema_version: 1`).
    Json,
}

/// Arguments for the activity command.
#[derive(Debug, Args, Clone)]
pub struct ActivityArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Display the hierarchical lock blocker tree instead of the backend table.
    #[arg(long)]
    pub locks: bool,
    /// Output format: table or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliActivityFormat::Table)]
    pub format: CliActivityFormat,
    /// Write the activity snapshot to a file instead of standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Output representation format for server activity and locks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliActivityFormat {
    /// Tabular or hierarchical text representation.
    Table,
    /// Machine-readable JSON snapshot.
    Json,
}

/// Arguments for the ddl command.
#[derive(Debug, Args, Clone)]
pub struct DdlArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Optional object name to inspect (e.g. table or view name).
    pub object_pos: Option<String>,
    /// Schema to inspect (defaults to "public").
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Database object name to inspect.
    #[arg(long, value_name = "OBJECT")]
    pub object: Option<String>,
    /// Include DROP statements before CREATE statements.
    #[arg(long)]
    pub drop: bool,
    /// Destination file to write DDL output to.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Output representation format for schema ER diagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliDiagramFormat {
    /// Terminal cards using Unicode box-drawing.
    Unicode,
    /// Terminal cards using ASCII.
    Ascii,
    /// Mermaid erDiagram syntax.
    Mermaid,
    /// Graphviz DOT syntax.
    Dot,
    /// Standalone vector SVG.
    Svg,
}

impl From<CliDiagramFormat> for crate::diagram::DiagramFormat {
    fn from(format: CliDiagramFormat) -> Self {
        match format {
            CliDiagramFormat::Unicode => Self::Unicode,
            CliDiagramFormat::Ascii => Self::Ascii,
            CliDiagramFormat::Mermaid => Self::Mermaid,
            CliDiagramFormat::Dot => Self::Dot,
            CliDiagramFormat::Svg => Self::Svg,
        }
    }
}

/// Arguments for the diagram command.
#[derive(Debug, Args, Clone)]
pub struct DiagramArgs {
    /// Connection target: a URI, a keyword string, or a database name.
    pub target: Option<String>,
    /// Schema to inspect (defaults to all non-system schemas).
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Anchor table for neighbourhood traversal.
    #[arg(short = 't', long, value_name = "TABLE")]
    pub table: Option<String>,
    /// Neighbourhood hop distance (1 or 2).
    #[arg(long, value_name = "HOPS", value_parser = clap::value_parser!(u8).range(1..=2))]
    pub hops: Option<u8>,
    /// Output representation format.
    #[arg(long, value_enum)]
    pub format: Option<CliDiagramFormat>,
    /// Destination file to write diagram output to.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// History sub-commands.
#[derive(Debug, Subcommand)]
pub enum HistoryAction {
    /// List recent statements, newest first.
    List {
        /// How many to show.
        #[arg(long, value_name = "N", default_value_t = 20)]
        limit: usize,
        /// Emit the entries as JSON, one object per line.
        #[arg(long)]
        json: bool,
    },
    /// Delete the history file.
    Clear {
        /// Required, because this cannot be undone.
        #[arg(long)]
        yes: bool,
    },
    /// Print where the history is kept.
    Path,
    /// Search local statement history offline.
    Search {
        /// Case-insensitive substring to match in SQL, target, or database.
        query: Option<String>,
        /// Filter to an exact database name (case-insensitive).
        #[arg(long, value_name = "DB")]
        database: Option<String>,
        /// Filter to an exact connection environment (`local`, `staging`, `production`).
        #[arg(long, value_name = "ENV")]
        environment: Option<String>,
        /// Filter to an execution outcome (`ok`, `succeeded`, `failed`, `cancelled`, `unknown`).
        #[arg(long, value_name = "STATUS")]
        status: Option<String>,
        /// Only include entries at or after this RFC 3339 timestamp or `YYYY-MM-DD` date.
        #[arg(long, value_name = "TIMESTAMP")]
        since: Option<String>,
        /// Maximum entries to display (newest first, capped at 10,000).
        #[arg(long, value_name = "N", default_value_t = 50)]
        limit: usize,
        /// Emit matching entries as JSON lines.
        #[arg(long)]
        json: bool,
    },
    /// Summarize local statement history counts and client latency offline.
    Stats {
        /// Filter to an exact database name (case-insensitive).
        #[arg(long, value_name = "DB")]
        database: Option<String>,
        /// Filter to an exact connection environment (`local`, `staging`, `production`).
        #[arg(long, value_name = "ENV")]
        environment: Option<String>,
        /// Only include entries at or after this RFC 3339 timestamp or `YYYY-MM-DD` date.
        #[arg(long, value_name = "TIMESTAMP")]
        since: Option<String>,
        /// Emit the summary as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Export sanitized local statement history offline (`jsonl`, `csv`, or `sql`).
    Export {
        /// Export format: `jsonl`, `csv`, or `sql`.
        #[arg(long, value_name = "FORMAT", default_value = "jsonl")]
        format: String,
        /// Write export to this path instead of stdout.
        #[arg(long, value_name = "PATH")]
        output: Option<PathBuf>,
        /// Case-insensitive substring to match in SQL, target, or database.
        query: Option<String>,
        /// Filter to an exact database name (case-insensitive).
        #[arg(long, value_name = "DB")]
        database: Option<String>,
        /// Filter to an exact connection environment (`local`, `staging`, `production`).
        #[arg(long, value_name = "ENV")]
        environment: Option<String>,
        /// Filter to an execution outcome (`ok`, `succeeded`, `failed`, `cancelled`, `unknown`).
        #[arg(long, value_name = "STATUS")]
        status: Option<String>,
        /// Only include entries at or after this RFC 3339 timestamp or `YYYY-MM-DD` date.
        #[arg(long, value_name = "TIMESTAMP")]
        since: Option<String>,
        /// Maximum matching entries to export (newest first, capped at 10,000).
        #[arg(long, value_name = "N", default_value_t = 1000)]
        limit: usize,
        /// Allow overwriting an existing regular output file.
        #[arg(long)]
        force: bool,
    },
}

/// Connection options shared by `connect` and `query`.
#[derive(Debug, Args, Clone, Default)]
pub struct ConnectionOptions {
    /// Server host name, address, or socket directory.
    #[arg(short = 'H', long, value_name = "HOST")]
    pub host: Option<String>,
    /// Server port.
    #[arg(short = 'p', long, value_name = "PORT")]
    pub port: Option<u16>,
    /// Database name.
    #[arg(short = 'd', long, value_name = "NAME")]
    pub dbname: Option<String>,
    /// Role name.
    #[arg(short = 'U', long, value_name = "NAME")]
    pub username: Option<String>,
    /// Transport protection: disable, prefer, require, verify-ca, verify-full.
    #[arg(long, value_name = "MODE")]
    pub sslmode: Option<String>,
    /// Session routing policy: any, read-write, read-only, primary, standby.
    #[arg(long, value_name = "ATTRS")]
    pub target_session_attrs: Option<String>,
    /// How this database is classified, for example production.
    ///
    /// Classification is never inferred from a host name.
    #[arg(long, value_name = "NAME")]
    pub environment: Option<String>,
    /// Ask the server to refuse writes for this session.
    ///
    /// Enforced by PostgreSQL itself, not by guessing at what a statement does.
    #[arg(long)]
    pub read_only: bool,
    /// Obtain the credential from a cloud identity provider.
    ///
    /// `entra` for Microsoft Entra ID, `aws` for RDS and Aurora IAM, `gcp` for
    /// Cloud SQL IAM, or a name defined under `[auth.providers]`. The
    /// credential is a short-lived token fetched at connection time, and the
    /// connection is refused unless the transport is encrypted.
    #[arg(long, value_name = "PROVIDER")]
    pub auth: Option<String>,

    /// Use a named connection from the configuration file.
    ///
    /// `--profile orders-prod` and the shorthand `@orders-prod` are the same
    /// thing. A profile cannot be combined with a connection target: both are
    /// ways of saying where to connect, and choosing between them silently
    /// would be worse than asking.
    #[arg(long, value_name = "NAME")]
    pub profile: Option<String>,

    /// Maximum duration a statement may run before PostgreSQL cancels it.
    ///
    /// Accepts `0` / `0ms` / `0s` to disable, integer seconds (e.g. `30`), or a
    /// duration with `ms`, `s`, `m`, or `h` (up to `24h`).
    #[arg(long, value_name = "DUR")]
    pub statement_timeout: Option<String>,

    /// Maximum duration a statement may wait for a lock before PostgreSQL aborts it.
    ///
    /// Accepts `0` / `0ms` / `0s` to disable, integer seconds (e.g. `5`), or a
    /// duration with `ms`, `s`, `m`, or `h` (up to `24h`).
    #[arg(long, value_name = "DUR")]
    pub lock_timeout: Option<String>,

    /// Maximum duration a session may remain idle inside an open transaction.
    ///
    /// Accepts `0` / `0ms` / `0s` to disable, integer seconds (e.g. `300`), or a
    /// duration with `ms`, `s`, `m`, or `h` (up to `24h`).
    #[arg(long, value_name = "DUR")]
    pub idle_in_transaction_session_timeout: Option<String>,

    /// Comma-separated PostgreSQL `search_path` schemas to apply at startup.
    #[arg(long, value_name = "SCHEMAS")]
    pub search_path: Option<String>,
}

impl ConnectionOptions {
    /// Whether the user supplied any connection-route or safety option that
    /// should keep implicit startup on the existing direct path.
    #[must_use]
    pub fn has_explicit_route(&self) -> bool {
        self.host.is_some()
            || self.port.is_some()
            || self.dbname.is_some()
            || self.username.is_some()
            || self.sslmode.is_some()
            || self.target_session_attrs.is_some()
            || self.environment.is_some()
            || self.read_only
            || self.auth.is_some()
            || self.profile.is_some()
            || self.statement_timeout.is_some()
            || self.lock_timeout.is_some()
            || self.idle_in_transaction_session_timeout.is_some()
            || self.search_path.is_some()
    }

    /// Converts to resolved connection arguments.
    pub fn to_args(&self) -> Result<ConnectionArgs, Diagnostic> {
        let sslmode = match &self.sslmode {
            Some(text) => Some(SslMode::parse(text).map_err(|message| {
                Diagnostic::new(DiagnosticKind::Usage, message, "reading --sslmode")
                    .next_action("use verify-full for remote databases")
            })?),
            None => None,
        };
        let target_session_attrs = match &self.target_session_attrs {
            Some(text) => Some(TargetSessionAttrs::parse(text).map_err(|message| {
                Diagnostic::new(
                    DiagnosticKind::Usage,
                    message,
                    "reading --target-session-attrs",
                )
                .next_action("use any, read-write, read-only, primary, or standby")
            })?),
            None => None,
        };
        let environment = match &self.environment {
            Some(text) => Some(Environment::parse(text).map_err(|message| {
                Diagnostic::new(DiagnosticKind::Usage, message, "reading --environment")
                    .next_action(
                        "use local, development, test, staging, production, or a name of your own",
                    )
            })?),
            None => None,
        };
        let statement_timeout = match &self.statement_timeout {
            Some(text) => Some(
                crate::connection::parse_timeout_duration(text).map_err(|message| {
                    Diagnostic::new(DiagnosticKind::Usage, message, "reading --statement-timeout")
                        .next_action(
                            "use 0 to disable, integer seconds, or a duration like 500ms, 30s, 5m, 1h (max 24h)",
                        )
                })?,
            ),
            None => None,
        };
        let lock_timeout = match &self.lock_timeout {
            Some(text) => Some(
                crate::connection::parse_timeout_duration(text).map_err(|message| {
                    Diagnostic::new(DiagnosticKind::Usage, message, "reading --lock-timeout")
                        .next_action(
                            "use 0 to disable, integer seconds, or a duration like 500ms, 5s, 1m (max 24h)",
                        )
                })?,
            ),
            None => None,
        };
        let idle_in_transaction_session_timeout = match &self.idle_in_transaction_session_timeout {
            Some(text) => Some(
                crate::connection::parse_timeout_duration(text).map_err(|message| {
                    Diagnostic::new(
                        DiagnosticKind::Usage,
                        message,
                        "reading --idle-in-transaction-session-timeout",
                    )
                    .next_action(
                        "use 0 to disable, integer seconds, or a duration like 500ms, 30s, 5m, 1h (max 24h)",
                    )
                })?,
            ),
            None => None,
        };
        let search_path = match &self.search_path {
            Some(text) => Some(
                crate::connection::parse_search_path(text).map_err(|message| {
                    Diagnostic::new(DiagnosticKind::Usage, message, "reading --search-path")
                        .next_action(
                            "provide a comma-separated list of schema names, e.g. \"$user\", public",
                        )
                })?,
            ),
            None => None,
        };
        Ok(ConnectionArgs {
            read_only: self.read_only,
            host: self.host.clone(),
            port: self.port,
            dbname: self.dbname.clone(),
            username: self.username.clone(),
            sslmode,
            target_session_attrs,
            environment,
            auth: self.auth.clone(),
            statement_timeout,
            lock_timeout,
            idle_in_transaction_session_timeout,
            search_path,
        })
    }

    /// Applies a named connection to these arguments.
    ///
    /// A flag the user typed always wins: the profile fills in what was not
    /// said, which is what makes `connect @orders-prod --read-only` mean the
    /// obvious thing.
    fn apply_profile(
        &self,
        args: &mut ConnectionArgs,
        profile: &crate::config::schema::Profile,
        name: &str,
    ) -> Result<(), Diagnostic> {
        profile.validate(name)?;
        if args.host.is_none() {
            args.host.clone_from(&profile.host);
        }
        if args.port.is_none() {
            args.port = profile.port;
        }
        if args.dbname.is_none() {
            args.dbname.clone_from(&profile.dbname);
        }
        if args.username.is_none() {
            args.username.clone_from(&profile.user);
        }
        if args.sslmode.is_none()
            && let Some(text) = &profile.sslmode
        {
            args.sslmode = Some(SslMode::parse(text).map_err(|message| {
                Diagnostic::new(
                    DiagnosticKind::Config,
                    format!("profile {name:?} has an sslmode this build does not know"),
                    "reading connection profiles",
                )
                .likely_cause(message)
                .next_action("use verify-full for remote databases")
            })?);
        }
        if args.target_session_attrs.is_none()
            && let Some(text) = &profile.target_session_attrs
        {
            args.target_session_attrs =
                Some(TargetSessionAttrs::parse(text).map_err(|message| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        format!(
                            "profile {name:?} has a target-session-attrs this build does not know"
                        ),
                        "reading connection profiles",
                    )
                    .likely_cause(message)
                    .next_action("use any, read-write, read-only, primary, or standby")
                })?);
        }
        if args.environment.is_none()
            && let Some(text) = &profile.environment
        {
            args.environment = Some(Environment::parse(text).map_err(|message| {
                Diagnostic::new(
                    DiagnosticKind::Config,
                    format!("profile {name:?} has an environment this build does not know"),
                    "reading connection profiles",
                )
                .likely_cause(message)
                .next_action(
                    "use local, development, test, staging, production, or a name of your own",
                )
            })?);
        }
        if args.auth.is_none() {
            args.auth.clone_from(&profile.auth);
        }
        if args.statement_timeout.is_none()
            && let Some(text) = &profile.statement_timeout
        {
            args.statement_timeout = Some(
                crate::connection::parse_timeout_duration(text).map_err(|message| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        format!("profile {name:?} has an invalid statement-timeout"),
                        "reading connection profiles",
                    )
                    .likely_cause(message)
                    .next_action(
                        "use 0 to disable, integer seconds, or a duration like 500ms, 30s, 5m, 1h (max 24h)",
                    )
                })?,
            );
        }
        if args.lock_timeout.is_none()
            && let Some(text) = &profile.lock_timeout
        {
            args.lock_timeout = Some(
                crate::connection::parse_timeout_duration(text).map_err(|message| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        format!("profile {name:?} has an invalid lock-timeout"),
                        "reading connection profiles",
                    )
                    .likely_cause(message)
                    .next_action(
                        "use 0 to disable, integer seconds, or a duration like 500ms, 5s, 1m (max 24h)",
                    )
                })?,
            );
        }
        if args.idle_in_transaction_session_timeout.is_none()
            && let Some(text) = &profile.idle_in_transaction_session_timeout
        {
            args.idle_in_transaction_session_timeout = Some(
                crate::connection::parse_timeout_duration(text).map_err(|message| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        format!(
                            "profile {name:?} has an invalid idle-in-transaction-session-timeout"
                        ),
                        "reading connection profiles",
                    )
                    .likely_cause(message)
                    .next_action(
                        "use 0 to disable, integer seconds, or a duration like 500ms, 30s, 5m, 1h (max 24h)",
                    )
                })?,
            );
        }
        if args.search_path.is_none()
            && let Some(text) = &profile.search_path
        {
            args.search_path = Some(crate::connection::parse_search_path(text).map_err(
                |message| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        format!("profile {name:?} has an invalid search-path"),
                        "reading connection profiles",
                    )
                    .likely_cause(message)
                    .next_action(
                        "provide a comma-separated list of schema names, e.g. \"$user, public\"",
                    )
                },
            )?);
        }
        // A profile can only add read-only, never take it away: a flag that
        // makes a session safer must not be undone by a file.
        args.read_only = args.read_only || profile.read_only;
        Ok(())
    }
}

/// The connection target and arguments after a profile has been applied.
///
/// Returns the target to connect to, which is `None` when a profile said
/// everything. A profile and a target together are refused rather than merged:
/// both say where to connect, and choosing between them quietly would be worse
/// than asking.
pub(crate) fn resolve_target_and_profile<'a>(
    target: Option<&'a str>,
    options: &ConnectionOptions,
    config: &crate::config::Config,
) -> Result<(Option<&'a str>, ConnectionArgs), Diagnostic> {
    let mut args = options.to_args()?;

    // `@name` is a profile reference. A database really named `@x` is still
    // reachable, through a full connection string, and that is the trade: the
    // shorthand is worth more than the name nobody has.
    let (target, named) = match (target, options.profile.as_deref()) {
        (Some(text), Some(flag)) if text.strip_prefix('@') == Some(flag) => (None, Some(flag)),
        (Some(_), Some(_)) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a connection target and --profile were both given",
                "choosing where to connect",
            )
            .likely_cause("both say where to connect, and they may not agree")
            .next_action("give one of them"));
        }
        (Some(text), None) => match text.strip_prefix('@') {
            Some(name) => (None, Some(name)),
            None => (Some(text), None),
        },
        (None, flag) => (None, flag),
    };

    if let Some(name) = named {
        let Some(profile) = config.profiles.get(name) else {
            let known: Vec<&str> = config.profiles.keys().map(String::as_str).collect();
            let listing = if known.is_empty() {
                "no profiles are defined in the configuration file".to_owned()
            } else {
                format!("it defines: {}", known.join(", "))
            };
            return Err(Diagnostic::new(
                DiagnosticKind::Config,
                format!("profile {name:?} is not in the configuration file"),
                "reading connection profiles",
            )
            .likely_cause(listing)
            .next_action("check the spelling, or add the profile"));
        };
        options.apply_profile(&mut args, profile, name)?;
    }

    Ok((target, args))
}

/// Refuses every profile and provider that a command naming it would refuse.
fn validate_profiles(config: &config::Config) -> Result<(), Diagnostic> {
    let providers = auth_providers(config)?;
    let options = ConnectionOptions::default();
    for (name, profile) in &config.profiles {
        let mut args = ConnectionArgs::default();
        options.apply_profile(&mut args, profile, name)?;
        // An empty environment, so that only the file is judged.
        let target =
            crate::connection::resolve(None, &args, &EnvSnapshot::default(), &config.connection)?;
        if let Some(provider) = &target.auth {
            crate::connection::cloud::find(
                &crate::connection::cloud::registry(&providers),
                provider,
            )
            .map_err(|error| *error)?;
        }
    }
    Ok(())
}

/// Whether implicit interactive startup should ask for a profile before doing
/// any target or credential work.
#[must_use]
pub(crate) fn should_open_connection_picker(
    target: Option<&str>,
    connection: &ConnectionOptions,
    has_profiles: bool,
) -> bool {
    target.is_none() && has_profiles && !connection.has_explicit_route()
}

/// Configuration sub-commands.
#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Show where configuration and local state live.
    Paths,
    /// Show the effective configuration.
    Show,
    /// Write a starter configuration file.
    Init {
        /// Replace an existing file.
        #[arg(long)]
        force: bool,
    },
    /// Check the configuration file.
    Validate,
    /// Update the configuration file to the current schema.
    Migrate {
        /// Report what would change without writing anything.
        #[arg(long)]
        dry_run: bool,
    },
}

/// How output should be presented, after resolving flags and the environment.
#[derive(Debug, Clone)]
pub struct Presentation {
    /// Whether colour may be emitted.
    pub color: bool,
    /// Explicit colour flag, or the absolute plain-mode request; None uses config.
    pub color_override: Option<crate::config::ColorMode>,
    /// The `--color-depth` override, when the flag was given.
    pub color_depth: Option<crate::config::ColorDepthChoice>,
    /// The tier resolved from flags and the environment alone.
    pub glyphs: crate::ui::GlyphTier,
    /// A tier the user asked for explicitly, which overrides configuration.
    pub glyph_override: Option<crate::ui::GlyphTier>,
    /// Whether the environment looks able to render Unicode.
    pub unicode_capable: bool,
    /// Whether to show technical detail in errors.
    pub verbose: bool,
    /// Whether plain output mode was requested.
    pub plain: bool,
    /// Whether colour output is disabled.
    pub no_color: bool,
}

impl Presentation {
    /// Resolves configured colour before depth or a validated theme is selected.
    fn with_configured_color(
        &self,
        configured: crate::config::ColorMode,
        facts: &doctor::TerminalFacts,
    ) -> Self {
        let mut presentation = self.clone();
        presentation.color =
            crate::ui::terminal::should_use_color(self.color_override.unwrap_or(configured), facts);
        presentation.no_color = !presentation.color;
        presentation
    }

    /// Whether anything beyond ASCII may be drawn.
    #[must_use]
    pub fn unicode(&self) -> bool {
        self.glyphs != crate::ui::GlyphTier::Ascii
    }
}

/// Runs the command line, writing to the given streams.
///
/// Returns the exit code rather than exiting, so the whole surface is testable.
pub fn run(cli: &Cli, out: &mut impl Write, err: &mut impl Write) -> ExitCode {
    let paths = cli
        .global
        .config_dir
        .as_ref()
        .map_or_else(Paths::resolve, |dir| Paths::rooted_at(dir));

    let facts = crate::ui::terminal::capabilities();
    let presentation = resolve_presentation(&cli.global, &facts);
    let out = &mut ReaderMayLeave {
        out,
        // These two stream, and decide about a reader that left themselves. Every
        // other command does its work whether or not somebody reads what it says.
        allowed: !matches!(cli.command, Some(Command::Listen(_) | Command::Export(_))),
        left: false,
    };
    // With `2>&1 | head -1` the messages lose their reader too. They only tell
    // about the work.
    let err = &mut ReaderMayLeave {
        out: err,
        allowed: true,
        left: false,
    };

    let result = match &cli.command {
        Some(Command::Completion { shell }) => completion(*shell, out),
        Some(Command::Version { verbose }) => version(*verbose || presentation.verbose, out),
        Some(Command::Config { action }) => config_command(action, &paths, out),
        Some(Command::History { action }) => history_command(action, &paths, out, err),
        Some(Command::Lint(args)) => run_lint(args, out),
        Some(Command::Migrate(args)) => run_migrate(args, &paths, out, err),
        Some(Command::Docs(args)) => run_docs(args, &paths, out, err),
        Some(Command::Growth(args)) => run_growth(args, &paths, out, err),
        Some(Command::Partition(args)) => run_partition(args, &paths, out, err),
        Some(Command::Doctor { json, target }) => {
            doctor_command(*json, target.as_deref(), &paths, &facts, &presentation, out)
        }
        Some(Command::Query {
            target,
            command,
            file,
            format,
            insert_table,
            parameter_env,
            no_header,
            null,
            max_rows,
            output,
            force,
            allow_write,
            connection,
        }) => query_command(
            QueryRequest {
                target: target.as_deref(),
                command: command.as_deref(),
                file: file.as_deref(),
                options: OutputOptions {
                    format: *format,
                    header: !*no_header,
                    null_encoding: null.clone(),
                    unicode: presentation.unicode(),
                    insert_table: insert_table.clone(),
                },
                max_rows: *max_rows,
                output: output.as_deref(),
                force: *force,
                allow_write: *allow_write,
                parameter_env,
                connection,
            },
            &paths,
            out,
            err,
        ),
        Some(Command::Diagram(args)) => diagram_command(args, &paths, &presentation, out, err),
        Some(Command::Ddl(args)) => ddl_command(args, &paths, out, err),
        Some(Command::Activity(args)) => run_activity(args, &paths, &presentation, out, err),
        Some(Command::Audit(args)) => run_audit(args, &paths, &presentation, out, err),
        Some(Command::Diff(args)) => run_diff(args, &paths, &presentation, out, err),
        Some(Command::Import(args)) => run_import(args, &paths, &presentation, out, err),
        Some(Command::Export(args)) => run_export(args, &paths, &presentation, out, err),
        Some(Command::Backup(args)) => run_backup(args, &paths, &presentation, out, err),
        Some(Command::Restore(args)) => run_restore(args, &paths, &presentation, out, err),
        Some(Command::RestoreDrill(args)) => run_restore_drill(args, &paths, out, err),
        Some(Command::RunRoutine(args)) => {
            run_routine_command(args, &paths, &presentation, out, err)
        }
        Some(Command::ProfileRoutine(args)) => {
            profile_routine_command(args, &paths, &presentation, out, err)
        }
        Some(Command::Listen(args)) => run_listen(args, &paths, out, err),
        Some(Command::Notify(args)) => run_notify(args, &paths, out, err),
        Some(Command::Maintain(args)) => run_maintain(args, &paths, &presentation, out, err),
        Some(Command::ProfileQueries(args)) => run_profile_queries(args, &paths, out, err),
        Some(Command::IndexAdvisor(args)) => run_index_advisor(args, &paths, out, err),
        Some(Command::WalStats(args)) => run_wal_stats(args, &paths, out, err),
        Some(Command::PoolStats(args)) => run_pool_stats(args, &paths, out, err),
        Some(Command::MaskRules(args)) => run_mask_rules(args, &paths, out, err),
        Some(Command::Sync(args)) => run_sync(args, &paths, out, err),
        Some(Command::Seed(args)) => run_seed(args, &paths, out, err),
        Some(Command::Snippet(args)) => run_snippet(args, &paths, out, err),
        Some(Command::Recovery(args)) => run_recovery(args, &paths, out, err),
        Some(Command::Replication(args)) => run_replication(args, &paths, out, err),
        Some(Command::Cluster(args)) => run_cluster(args, &paths, out, err),
        Some(Command::Browse(args)) => run_browse(args, &paths, out, err),
        Some(Command::PlanDiff(args)) => run_plan_diff(args, &paths, out, err),
        Some(Command::PlanHistory(args)) => {
            plan_history::run(args, &paths, cli.global.no_history, out)
        }
        Some(Command::Analytics(args)) => run_analytics(args, &paths, out, err),
        Some(Command::Bench(args)) => run_bench(args, &paths, out, err),
        Some(Command::Snapshot(args)) => run_snapshot(args, &paths, out, err),
        Some(Command::Runbook(args)) => run_runbook(args, &paths, out, err),
        Some(Command::Fleet(args)) => fleet::run(args, &paths, out, err),
        Some(Command::ResultDiff(args)) => run_result_diff(args, out, err),
        Some(Command::Queries { action }) => queries_command(action, &paths, out, err),
        Some(Command::Setup(args)) => {
            run_setup_command(args, &paths, &presentation, cli.global.no_history, out)
        }
        Some(Command::Connect {
            target,
            check,
            file,
            connection,
        }) => {
            if *check {
                check_command(target.as_deref(), connection, &paths, out)
            } else if cli.global.plain {
                plain_command(
                    target.as_deref(),
                    connection,
                    &paths,
                    cli.global.no_history,
                    out,
                    err,
                )
            } else {
                let preload = if !file.is_empty() {
                    file.as_slice()
                } else {
                    cli.file.as_slice()
                };
                interactive::run(
                    target.as_deref(),
                    connection,
                    &paths,
                    &presentation,
                    cli.global.no_history,
                    preload,
                    false,
                    cli.global.no_setup || env_truthy("IGNATIUS_NO_SETUP"),
                )
            }
        }
        None if cli.global.plain => plain_command(
            None,
            &ConnectionOptions::default(),
            &paths,
            cli.global.no_history,
            out,
            err,
        ),
        None => interactive::run(
            None,
            &ConnectionOptions::default(),
            &paths,
            &presentation,
            cli.global.no_history,
            cli.file.as_slice(),
            false,
            cli.global.no_setup || env_truthy("IGNATIUS_NO_SETUP"),
        ),
    };

    match result {
        Ok(code) => code,
        Err(diagnostic) => {
            if let Some(line) = diagnostic.theme_refusal_line() {
                let _ = writeln!(err, "{line}");
            } else {
                let _ = write!(err, "{}", diagnostic.render_plain(presentation.verbose));
            }
            diagnostic.exit_code()
        }
    }
}

/// An output whose reader may stop reading, as `head -1` does.
///
/// Where that is `allowed`, the rest is dropped and the command ends with the
/// exit code of its own work. Every other error is passed on.
struct ReaderMayLeave<'a, W: Write> {
    out: &'a mut W,
    allowed: bool,
    left: bool,
}

impl<W: Write> ReaderMayLeave<'_, W> {
    fn unless_left<T>(&mut self, done: std::io::Result<T>, dropped: T) -> std::io::Result<T> {
        match done {
            Err(error) if self.allowed && error.kind() == std::io::ErrorKind::BrokenPipe => {
                self.left = true;
                Ok(dropped)
            }
            done => done,
        }
    }
}

impl<W: Write> Write for ReaderMayLeave<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.left {
            return Ok(bytes.len());
        }
        let done = self.out.write(bytes);
        self.unless_left(done, bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if self.left {
            return Ok(());
        }
        let done = self.out.flush();
        self.unless_left(done, ())
    }
}

/// Returns true when an environment variable carries an explicit truthy toggle.
fn env_truthy(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Resolves flag/environment defaults; loaded configuration applies afterward.
fn run_setup_command<W: Write>(
    args: &SetupArgs,
    paths: &Paths,
    presentation: &Presentation,
    no_history: bool,
    out: &mut W,
) -> Result<ExitCode, Diagnostic> {
    if args.install_font {
        let outcome = crate::platform::font::install_symbols_font()?;
        let line = match &outcome {
            crate::platform::font::FontInstallOutcome::Installed { path, restart_hint } => {
                format!(
                    "Installed bundled Nerd Font symbols to {}\n{}",
                    path.display(),
                    restart_hint
                )
            }
            crate::platform::font::FontInstallOutcome::AlreadyInstalled { path, restart_hint } => {
                format!(
                    "Nerd Font symbols already installed at {}\n{}",
                    path.display(),
                    restart_hint
                )
            }
        };
        writeln!(out, "{line}").map_err(io_diagnostic)?;
        return Ok(ExitCode::Success);
    }
    interactive::run(
        None,
        &ConnectionOptions::default(),
        paths,
        presentation,
        no_history,
        &[],
        true,
        false,
    )
}

fn resolve_presentation(global: &GlobalArgs, facts: &doctor::TerminalFacts) -> Presentation {
    let color_override = if global.plain {
        Some(crate::config::ColorMode::Never)
    } else {
        global.color.map(|choice| match choice {
            ColorChoice::Always => crate::config::ColorMode::Always,
            ColorChoice::Never => crate::config::ColorMode::Never,
            ColorChoice::Auto => crate::config::ColorMode::Auto,
        })
    };
    let color_mode = color_override.unwrap_or(crate::config::ColorMode::Auto);
    // Plain and --ascii are absolute: they are what a user reaches for when the
    // terminal cannot cope, so configuration does not get to override them.
    let forced_ascii = global.plain || global.ascii;
    let unicode_capable = !forced_ascii && facts.unicode;
    let glyph_override = if forced_ascii {
        Some(crate::ui::GlyphTier::Ascii)
    } else {
        global.glyphs.map(|choice| choice.tier(unicode_capable))
    };

    let color = crate::ui::terminal::should_use_color(color_mode, facts);
    Presentation {
        color,
        color_override,
        color_depth: global.color_depth,
        glyphs: glyph_override.unwrap_or(if unicode_capable {
            crate::ui::GlyphTier::Unicode
        } else {
            crate::ui::GlyphTier::Ascii
        }),
        glyph_override,
        unicode_capable,
        verbose: global.verbose,
        plain: global.plain,
        no_color: !color,
    }
}

/// Resolves the active colour depth with flag-over-configuration precedence.
pub(crate) fn resolve_depth(
    flag: Option<crate::config::ColorDepthChoice>,
    configured: crate::config::ColorDepthChoice,
    color: bool,
    facts: &doctor::TerminalFacts,
) -> (crate::ui::theme::ColorDepth, crate::ui::theme::DepthSource) {
    use crate::ui::theme::DepthSource;
    let source = if flag.is_some() {
        Some(DepthSource::Flag)
    } else if configured != crate::config::ColorDepthChoice::Auto {
        Some(DepthSource::Configuration)
    } else {
        None
    };
    crate::ui::terminal::resolve_color_depth(flag.unwrap_or(configured), source, color, facts)
}

fn completion(shell: clap_complete::Shell, out: &mut impl Write) -> Result<ExitCode, Diagnostic> {
    let mut command = Cli::command();
    // The generator panics when it cannot write, so it writes to memory.
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut command, branding::BINARY_NAME, &mut script);
    out.write_all(&script).map_err(io_diagnostic)?;
    Ok(ExitCode::Success)
}

fn version(verbose: bool, out: &mut impl Write) -> Result<ExitCode, Diagnostic> {
    let write = |out: &mut dyn Write| -> std::io::Result<()> {
        writeln!(out, "{} {}", branding::PRODUCT_NAME, branding::VERSION)?;
        if verbose {
            // Product version, source revision, build identity and target are
            // four separate facts. None of them is derived from another.
            writeln!(
                out,
                "  source revision: {} ({})",
                branding::SOURCE_REVISION,
                branding::SOURCE_CLEAN
            )?;
            writeln!(out, "  build identity:  {}", branding::BUILD_IDENTITY)?;
            writeln!(out, "  target:          {}", branding::TARGET_TRIPLE)?;
            writeln!(out, "  compiler:        {}", branding::RUSTC_VERSION)?;
            writeln!(out, "  platform:        {}", crate::platform::name())?;
        }
        Ok(())
    };
    write(out).map_err(io_diagnostic)?;
    Ok(ExitCode::Success)
}

fn config_command(
    action: &ConfigAction,
    paths: &Paths,
    out: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    match action {
        ConfigAction::Paths => {
            for (label, path) in paths.labelled() {
                writeln!(out, "{label}: {}", path.display()).map_err(io_diagnostic)?;
            }
            Ok(ExitCode::Success)
        }
        ConfigAction::Show => {
            let loaded = config::load(paths)?;
            let rendered = toml::to_string_pretty(&loaded.config).map_err(|e| {
                Diagnostic::new(
                    DiagnosticKind::Internal,
                    "could not render configuration",
                    "showing configuration",
                )
                .likely_cause(e.to_string())
            })?;
            let source = match loaded.source {
                config::ConfigSource::Defaults => "built-in defaults (no file yet)",
                config::ConfigSource::File => "file",
            };
            writeln!(out, "# source: {source}").map_err(io_diagnostic)?;
            if let Some((from, to)) = loaded.pending_migration {
                writeln!(
                    out,
                    "# schema version {from} is older than {to}; run `{} config migrate`",
                    branding::BINARY_NAME
                )
                .map_err(io_diagnostic)?;
            }
            write!(out, "{rendered}").map_err(io_diagnostic)?;
            Ok(ExitCode::Success)
        }
        ConfigAction::Init { force } => {
            if paths.config_file.exists() && !*force {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("{} already exists", paths.config_file.display()),
                    "writing a starter configuration file",
                )
                .likely_cause("writing over it would lose whatever it says now")
                .next_action("edit it, or pass --force to replace it"));
            }
            config::write_template(paths)?;
            writeln!(out, "Wrote {}", paths.config_file.display()).map_err(io_diagnostic)?;
            writeln!(
                out,
                "Every value in it is this build's default. No password belongs in it."
            )
            .map_err(io_diagnostic)?;
            Ok(ExitCode::Success)
        }
        ConfigAction::Validate => {
            let loaded = config::load(paths)?;
            // Everything the client would refuse at startup is checked here, or
            // the command would bless a file that then fails to open. The key
            // bindings are the part whose validity is more than TOML shape.
            crate::ui::keymap::Keymap::from_config(&loaded.config.keys)?;
            validate_profiles(&loaded.config)?;
            writeln!(out, "Configuration is valid.").map_err(io_diagnostic)?;
            if let Some((from, to)) = loaded.pending_migration {
                writeln!(
                    out,
                    "Schema version {from} is older than {to}. Run `{} config migrate` to update it.",
                    branding::BINARY_NAME
                )
                .map_err(io_diagnostic)?;
            }
            Ok(ExitCode::Success)
        }
        ConfigAction::Migrate { dry_run } => {
            let report = config::migrate(paths, *dry_run)?;
            if report.no_op {
                for step in &report.steps {
                    writeln!(out, "{step}").map_err(io_diagnostic)?;
                }
                writeln!(out, "Nothing to do.").map_err(io_diagnostic)?;
                return Ok(ExitCode::Success);
            }
            writeln!(
                out,
                "{} schema version {} to {}:",
                if report.dry_run {
                    "Would migrate"
                } else {
                    "Migrated"
                },
                report.from_version,
                report.to_version
            )
            .map_err(io_diagnostic)?;
            for step in &report.steps {
                writeln!(out, "  - {step}").map_err(io_diagnostic)?;
            }
            if let Some(backup) = &report.backup {
                writeln!(out, "Backup written to {}", backup.display()).map_err(io_diagnostic)?;
            }
            Ok(ExitCode::Success)
        }
    }
}

fn doctor_command(
    json: bool,
    target: Option<&str>,
    paths: &Paths,
    facts: &doctor::TerminalFacts,
    presentation: &Presentation,
    out: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let loaded = config::load(paths);
    let configured = loaded
        .as_ref()
        .map(|l| l.config.clone())
        .unwrap_or_default();
    let presentation = presentation.with_configured_color(configured.ui.color, facts);
    // Report the depth actually in use: the flag, then the configuration key,
    // then the environment, with colour-off routes defeating all of them.
    let mut facts = facts.clone();
    let (depth, source) = resolve_depth(
        presentation.color_depth,
        configured.ui.color_depth,
        presentation.color,
        &facts,
    );
    facts.color_depth = depth;
    facts.color_depth_source = source;
    if configured.ui.theme == crate::config::ThemeSelection::Auto
        && facts.is_terminal
        && std::io::stdin().is_terminal()
        && let Ok(mut guard) = crate::ui::TerminalGuard::acquire_raw()
    {
        facts.background_rgb = crate::ui::terminal::probe_osc11_background();
        let _ = guard.restore();
    }
    let mut report = doctor::environment_report(paths, &loaded, &facts);

    let env = EnvSnapshot::from_process();
    report.checks.push(if env.values.is_empty() {
        doctor::Check::ok("postgres environment", "no PG* variables are set")
    } else {
        // Names only. One of these variables holds a password.
        doctor::Check::ok(
            "postgres environment",
            format!("{} set: {}", env.values.len(), env.names().join(", ")),
        )
    });

    if let Some(target) = target {
        let checks = runtime()?.block_on(interactive::probe(target, &configured))?;
        report.checks.extend(checks);
    } else {
        report.checks.push(doctor::Check::skipped(
            "connection",
            "no target given; pass --target to test one",
        ));
    }

    if json {
        writeln!(out, "{}", report.to_json()).map_err(io_diagnostic)?;
    } else {
        write!(out, "{}", report.render_plain()).map_err(io_diagnostic)?;
    }

    Ok(match report.worst() {
        doctor::CheckStatus::Fail => ExitCode::Config,
        _ => ExitCode::Success,
    })
}

/// Everything `query` needs, grouped so the function signature stays readable.
struct QueryRequest<'a> {
    target: Option<&'a str>,
    command: Option<&'a str>,
    file: Option<&'a std::path::Path>,
    options: OutputOptions,
    max_rows: Option<usize>,
    output: Option<&'a std::path::Path>,
    force: bool,
    allow_write: bool,
    parameter_env: &'a [String],
    connection: &'a ConnectionOptions,
}

/// Resolves complete named-parameter mappings before any target or database
/// work. The declaration contains only names; secret values come from the
/// process environment and are kept in `SecretString` immediately.
fn parameter_bindings_from_env(
    sql: &str,
    mappings: &[String],
) -> Result<Option<crate::query::ParameterBindings>, Diagnostic> {
    let template = crate::query::discover_parameters(sql)
        .map_err(|error| error.diagnostic("discovering named parameters"))?;

    if template.is_empty() {
        if mappings.is_empty() {
            return Ok(None);
        }
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "--param-env was supplied, but the statement has no named parameters",
            "reading --param-env mappings",
        )
        .next_action("remove --param-env, or add a :name placeholder to the statement"));
    }

    if mappings.is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "the statement has named parameters but no --param-env mappings",
            "reading named parameter values",
        )
        .next_action(format!(
            "provide one --param-env NAME=VARIABLE mapping for each of: {}",
            template
                .names()
                .iter()
                .map(|name| format!(":{name}"))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }

    let mut mapped = std::collections::BTreeMap::<String, String>::new();
    for mapping in mappings {
        if mapping.matches('=').count() != 1 {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "each --param-env mapping must have the form NAME=VARIABLE",
                "reading --param-env mappings",
            )
            .next_action("use shell-safe parameter and environment names without secret values"));
        }
        let (name, variable) = mapping
            .split_once('=')
            .expect("validated exactly one equals sign");
        if !is_environment_name(name) || !is_environment_name(variable) {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "each --param-env mapping must use non-empty ASCII names",
                "reading --param-env mappings",
            )
            .next_action(
                "use letters, digits and underscores, with a letter or underscore first",
            ));
        }
        if !template.names().iter().any(|expected| expected == name) {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("--param-env names unknown parameter :{name}"),
                "checking named parameter mappings",
            )
            .next_action("map only the distinct :name placeholders in the statement"));
        }
        if mapped
            .insert(name.to_owned(), variable.to_owned())
            .is_some()
        {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("parameter :{name} was mapped more than once"),
                "checking named parameter mappings",
            )
            .next_action("provide exactly one --param-env mapping for each :name"));
        }
    }

    for name in template.names() {
        if !mapped.contains_key(name) {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("no --param-env mapping was supplied for :{name}"),
                "checking named parameter mappings",
            )
            .next_action(format!("add --param-env {name}=VARIABLE")));
        }
    }

    let mut values = Vec::with_capacity(template.names().len());
    for name in template.names() {
        let variable = mapped.get(name).expect("missing mappings were rejected");
        let value = std::env::var(variable).map_err(|error| match error {
            std::env::VarError::NotPresent => Diagnostic::new(
                DiagnosticKind::Usage,
                format!("environment variable {variable} is not set"),
                "reading named parameter values",
            )
            .next_action(format!("set {variable} before running the query")),
            std::env::VarError::NotUnicode(_) => Diagnostic::new(
                DiagnosticKind::Usage,
                format!("environment variable {variable} is not valid UTF-8"),
                "reading named parameter values",
            )
            .next_action(format!("set {variable} to UTF-8 text")),
        })?;
        values.push(SecretString::from(value));
    }

    let bindings = crate::query::ParameterBindings::from_secrets(template.names().to_vec(), values)
        .map_err(|error| error.diagnostic("building named parameter bindings"))?;
    bindings
        .validate()
        .map_err(|error| error.diagnostic("validating named parameter values"))?;
    Ok(Some(bindings))
}

fn is_environment_name(value: &str) -> bool {
    let mut bytes = value.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn query_command(
    request: QueryRequest<'_>,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let sql = read_sql(request.command, request.file)?;
    if sql.trim().is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "no SQL to run",
            "reading the statement to execute",
        )
        .next_action(format!(
            "pass --command \"SELECT 1\", --file query.sql, or pipe SQL into `{} query`",
            branding::BINARY_NAME
        )));
    }

    output::validate_options(&request.options)?;

    let sql = if request.command.is_some() && crate::metacommand::contains_metacommand(&sql) {
        match crate::metacommand::parse_input(&sql) {
            Some(Err(diag)) => return Err(diag),
            Some(Ok(crate::metacommand::MetaCommand::CatalogQuery {
                sql: catalog_sql, ..
            })) => catalog_sql,
            Some(Ok(crate::metacommand::MetaCommand::Help)) => {
                return write_metacommand_help(&request, out, err);
            }
            Some(Ok(
                crate::metacommand::MetaCommand::ToggleExpanded(_)
                | crate::metacommand::MetaCommand::ToggleTiming(_)
                | crate::metacommand::MetaCommand::StartWatch { .. }
                | crate::metacommand::MetaCommand::StopWatch,
            )) => {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "\\x, \\timing, and \\watch require the interactive TUI workbench",
                    "parsing query meta-command",
                )
                .likely_cause(
                    "display toggles and watch loops are interactive session controls",
                )
                .next_action(format!(
                    "launch `{}` without -c for interactive \\x, \\timing, and \\watch, or pass --format with -c in headless mode",
                    branding::BINARY_NAME
                )));
            }
            None => sql,
        }
    } else {
        sql
    };

    let parameters = parameter_bindings_from_env(&sql, request.parameter_env)?;

    let loaded = config::load(paths)?;
    let row_cap = request
        .max_rows
        .unwrap_or(loaded.config.query.max_buffered_rows);
    let (requested, args) =
        resolve_target_and_profile(request.target, request.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    // A production target refuses anything that is not a read unless the caller
    // said otherwise. The classification is advisory and says so; what it buys
    // is that a script cannot write to production by accident on the strength of
    // a copied command line.
    refuse_production_write(&target, request.allow_write, &[&sql])?;

    // An export streams to a file without retaining the complete result.
    if let Some(destination) = request.output {
        use crate::query::export::Export;

        let writer = output::StreamWriter::new(request.options.clone())?;
        Export::check_destination(destination, request.force)?;
        let outcome = runtime()?.block_on(interactive::export_once_with_reservation_reported(
            target,
            &loaded.config,
            sql,
            parameters,
            || Export::create(destination, request.force),
            writer,
        ));
        write_server_notices(err, &outcome.notice_report.unattributed).map_err(io_diagnostic)?;
        write_notice_counts(err, outcome.notice_report.counts).map_err(io_diagnostic)?;
        write_left_behind(err, &outcome.notice_report).map_err(io_diagnostic)?;
        let outcome = outcome.value?;
        return match outcome {
            interactive::ExportOutcome::Completed(finished) => {
                // The summary is a diagnostic, not data, so it goes to stderr
                // even though stdout is empty for an export.
                writeln!(
                    err,
                    "Exported {} row(s) to {}",
                    finished.rows,
                    finished.path.display()
                )
                .map_err(io_diagnostic)?;
                Ok(ExitCode::Success)
            }
            interactive::ExportOutcome::Interrupted { abandoned, reason } => {
                writeln!(err, "{}", abandoned.message()).map_err(io_diagnostic)?;
                Err(Diagnostic::new(
                    DiagnosticKind::ExportInterrupted,
                    reason.headline.clone(),
                    "exporting rows to a file",
                )
                .likely_cause(
                    reason
                        .likely_cause
                        .clone()
                        .unwrap_or_else(|| "the stream ended early".to_owned()),
                )
                .next_action(format!(
                    "the rows written are in {}",
                    abandoned.partial.display()
                )))
            }
        };
    }

    let execution = runtime()?.block_on(interactive::execute_once_with_parameters_reported(
        target,
        &loaded.config,
        sql,
        parameters,
        row_cap,
    ));

    let (execution, missing) = match execution {
        Ok(ran) => ran,
        Err(failure) => {
            return write_query_failure(
                err,
                failure.value,
                &[],
                &failure.notice_report,
                request.options.format,
            );
        }
    };
    if !missing.is_empty() {
        writeln!(
            err,
            "Note: {}",
            crate::postgres::session::held_back_note(&missing)
        )
        .map_err(io_diagnostic)?;
    }
    write_query_execution(out, err, &execution, &request.options)
}

fn write_query_execution(
    out: &mut impl Write,
    err: &mut impl Write,
    execution: &crate::query::result::Execution,
    options: &output::OutputOptions,
) -> Result<ExitCode, Diagnostic> {
    if let Err(error) = output::write_execution(out, execution, options) {
        let diagnostic = match error.kind() {
            std::io::ErrorKind::InvalidInput => output::refusal(&error),
            _ => io_diagnostic(error),
        };
        return write_query_failure(
            err,
            diagnostic,
            &execution.statements,
            &execution.notice_report,
            options.format,
        );
    }
    write_buffered_truncation(err, execution, options.format).map_err(io_diagnostic)?;
    if let Some(error) = &execution.error {
        return write_query_failure(
            err,
            error.clone(),
            &execution.statements,
            &execution.notice_report,
            options.format,
        );
    }
    let notices = observed_notices(&execution.statements, &execution.notice_report);
    if options.format == Format::Json {
        // One object at most, whatever there is to say.
        let mut status = serde_json::json!({});
        if !notices.is_empty() {
            status = serde_json::json!({"kind": "server_notices", "source": "server"});
            status["notices"] = notices_json(&notices);
        }
        if execution.notice_report.counts.needs_report() {
            status["kind"] = "notice_retention".into();
            status["source"] = "client".into();
            status["notice_report"] = execution.notice_report.to_json();
        }
        if let Some(warning) = &execution.notice_report.left_behind {
            if status.get("kind").is_none() {
                status["kind"] = "shared_session".into();
                status["source"] = "client".into();
            }
            status["shared_session_warning"] = warning.as_str().into();
        }
        if status.get("kind").is_some() {
            writeln!(err, "{status}").map_err(io_diagnostic)?;
        }
    } else {
        write_server_notices(err, notices).map_err(io_diagnostic)?;
        write_notice_counts(err, execution.notice_report.counts).map_err(io_diagnostic)?;
        write_left_behind(err, &execution.notice_report).map_err(io_diagnostic)?;
    }
    Ok(ExitCode::Success)
}

/// Every message PostgreSQL sent, in the order it was observed.
///
/// Describing a query can raise the message that running it raises again, such
/// as the one on a name that is too long. That is said once.
fn observed_notices<'a>(
    statements: &'a [crate::query::result::StatementResult],
    report: &'a crate::query::result::NoticeReport,
) -> Vec<&'a crate::query::Notice> {
    let mut notices: Vec<_> = statements
        .iter()
        .flat_map(|statement| &statement.notices)
        .collect();
    let connection: Vec<_> = report
        .unattributed
        .iter()
        .filter(|notice| !notices.iter().any(|said| said.says_the_same_as(notice)))
        .collect();
    notices.extend(connection);
    notices
}

fn notices_json(notices: &[&crate::query::Notice]) -> serde_json::Value {
    notices
        .iter()
        .map(|notice| {
            serde_json::json!({
                "severity": notice.severity,
                "message": notice.message,
                "code": notice.code,
                "detail": notice.detail,
                "hint": notice.hint,
                "context": notice.context,
            })
        })
        .collect()
}

/// Writes messages such as `NOTICE` and `WARNING` to stderr, as `psql` does.
fn write_server_notices<'a>(
    err: &mut impl Write,
    notices: impl IntoIterator<Item = &'a crate::query::Notice>,
) -> std::io::Result<()> {
    for notice in notices {
        writeln!(
            err,
            "{}: {}",
            crate::query::sanitize_for_display(&notice.severity),
            crate::query::value::sanitize_lines_for_display(&notice.message, "  | ")
        )?;
        write_notice_remarks(err, notice)?;
    }
    Ok(())
}

/// Writes the detail and hint of a notice under it, where the server gave them.
pub(crate) fn write_notice_remarks(
    err: &mut impl Write,
    notice: &crate::query::Notice,
) -> std::io::Result<()> {
    for (label, text) in notice.remarks() {
        let text = crate::query::value::sanitize_lines_for_display(text, "    | ");
        writeln!(err, "  {label}: {text}")?;
    }
    Ok(())
}

fn write_query_failure(
    err: &mut impl Write,
    diagnostic: Diagnostic,
    statements: &[crate::query::result::StatementResult],
    report: &crate::query::result::NoticeReport,
    format: Format,
) -> Result<ExitCode, Diagnostic> {
    let notices = observed_notices(statements, report);
    if format == Format::Json {
        // Completed-prefix result bytes remain on stdout; stderr has one diagnostic.
        let mut value = diagnostic.to_json();
        if report.counts.needs_report() {
            value["notice_report"] = report.to_json();
        }
        if !notices.is_empty() {
            value["notices"] = notices_json(&notices);
        }
        if let Some(warning) = &report.left_behind {
            value["shared_session_warning"] = warning.as_str().into();
        }
        writeln!(err, "{value}").map_err(io_diagnostic)?;
        Ok(diagnostic.exit_code())
    } else {
        write_server_notices(err, notices).map_err(io_diagnostic)?;
        write_notice_counts(err, report.counts).map_err(io_diagnostic)?;
        write_left_behind(err, report).map_err(io_diagnostic)?;
        Err(diagnostic)
    }
}

/// Warns of what the SQL left on a server session that other clients get too.
pub(crate) fn write_left_behind(
    err: &mut impl Write,
    report: &crate::query::result::NoticeReport,
) -> std::io::Result<()> {
    match &report.left_behind {
        Some(warning) => writeln!(err, "Warning: {warning}"),
        None => Ok(()),
    }
}

pub(crate) fn write_notice_counts(
    err: &mut impl Write,
    counts: crate::query::result::NoticeCounts,
) -> std::io::Result<()> {
    for line in counts.lines() {
        writeln!(err, "{line}")?;
    }
    Ok(())
}

/// Reports client retention only after buffered data writing succeeds. Counts
/// describe received rows, never an unknown server total or a reason to replay.
fn write_buffered_truncation(
    err: &mut impl Write,
    execution: &crate::query::result::Execution,
    format: Format,
) -> std::io::Result<()> {
    if !matches!(
        format,
        Format::Csv | Format::Tsv | Format::Ndjson | Format::Markdown | Format::Insert
    ) {
        return Ok(());
    }
    for (index, set) in execution
        .statements
        .iter()
        .filter_map(|statement| statement.result_set.as_ref())
        .enumerate()
    {
        if !set.is_available() {
            writeln!(
                err,
                "Result set {} data unavailable: retained no description for {} source columns and {} received rows because the retained-result limit was reached. For a future complete streaming export, choose --output before execution.",
                index + 1,
                set.source_column_count(),
                set.rows_seen
            )?;
        } else if set.is_truncated() {
            writeln!(
                err,
                "Result set {} truncated: retained {} of {} received rows. For a future complete streaming export, choose --output before execution.",
                index + 1,
                set.rows.len(),
                set.rows_seen,
            )?;
        }
    }
    Ok(())
}

/// Opens the plain, line-oriented client.
fn plain_command(
    target: Option<&str>,
    connection: &ConnectionOptions,
    paths: &Paths,
    no_history: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let loaded = config::load(paths)?;
    let (requested, args) = resolve_target_and_profile(target, connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let resolved = authenticate_target(resolved, &loaded.config)?;
    let history = crate::history::History::open(paths, &loaded.config.history, no_history);
    plain::run(resolved, &loaded.config, &history, out, err)
}

/// Reads or clears the statements that have run.
///
/// The history is a file of SQL on this machine, so every command here is about
/// seeing it or removing it. Nothing sends it anywhere.
fn history_command(
    action: &HistoryAction,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let loaded = config::load(paths)?;
    let history = crate::history::History::open(paths, &loaded.config.history, false);

    match action {
        HistoryAction::Path => {
            writeln!(out, "{}", history.path().display()).ok();
            Ok(ExitCode::Success)
        }
        HistoryAction::List { limit, json } => {
            let entries = history.recent(*limit)?;
            if entries.is_empty() {
                let reason = if loaded.config.history.enabled {
                    "No statements have been recorded yet."
                } else {
                    "History is switched off in configuration (history.enabled = false)."
                };
                writeln!(err, "{reason}").ok();
                return Ok(ExitCode::Success);
            }
            for entry in &entries {
                if *json {
                    let line = serde_json::to_string(entry).unwrap_or_default();
                    writeln!(out, "{line}").ok();
                } else {
                    writeln!(
                        out,
                        "{}  {:<11} {:<12} {}",
                        entry.when(),
                        entry.outcome.label(),
                        crate::query::value::aligned(&entry.database),
                        entry.one_line()
                    )
                    .ok();
                }
            }
            // The rule that keeps secrets out of the file belongs where someone
            // is looking at the file.
            if !*json {
                writeln!(
                    err,
                    "Statements that mention a credential are never recorded. \
                     {} entries kept, at most {}.",
                    entries.len(),
                    loaded.config.history.max_entries
                )
                .ok();
            }
            Ok(ExitCode::Success)
        }
        HistoryAction::Clear { yes } => {
            if !*yes {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "clearing the history cannot be undone",
                    "clearing the statement history",
                )
                .likely_cause(format!("this would delete {}", history.path().display()))
                .next_action("pass --yes to confirm"));
            }
            history.clear()?;
            writeln!(err, "History cleared: {}", history.path().display()).ok();
            Ok(ExitCode::Success)
        }
        HistoryAction::Search {
            query,
            database,
            environment,
            status,
            since,
            limit,
            json,
        } => {
            let filter = build_history_filter(
                query.clone(),
                database.clone(),
                environment.clone(),
                status.as_deref(),
                since.as_deref(),
                *limit,
            )?;
            let entries = history.search(&filter)?;
            if entries.is_empty() {
                if !*json {
                    writeln!(err, "No matching history entries found.").ok();
                }
                return Ok(ExitCode::Success);
            }
            for entry in &entries {
                if *json {
                    let line = serde_json::to_string(entry).unwrap_or_default();
                    writeln!(out, "{line}").ok();
                } else {
                    writeln!(
                        out,
                        "{}  {:<11} {:<12} {:<10} {}",
                        entry.when(),
                        entry.outcome.label(),
                        crate::query::value::aligned(&entry.database),
                        entry.environment,
                        entry.one_line()
                    )
                    .ok();
                }
            }
            if !*json {
                writeln!(err, "{} matching history entry/entries.", entries.len()).ok();
            }
            Ok(ExitCode::Success)
        }
        HistoryAction::Stats {
            database,
            environment,
            since,
            json,
        } => {
            let filter = build_history_filter(
                None,
                database.clone(),
                environment.clone(),
                None,
                since.as_deref(),
                crate::history::MAX_HISTORY_QUERY_LIMIT,
            )?;
            let entries = history.search(&filter)?;
            let stats = crate::history::HistoryStats::compute(&entries);
            if *json {
                let encoded = serde_json::to_string_pretty(&stats).map_err(|err| {
                    Diagnostic::new(
                        DiagnosticKind::Internal,
                        "could not serialize history statistics",
                        "computing local history statistics",
                    )
                    .likely_cause(err.to_string())
                })?;
                writeln!(out, "{encoded}").ok();
            } else {
                writeln!(out, "Total entries: {}", stats.total).ok();
                writeln!(
                    out,
                    "Outcomes: ok={}, failed={}, rolled back={}, cancelled={}, unknown={}",
                    stats.succeeded,
                    stats.failed,
                    stats.rolled_back,
                    stats.cancelled,
                    stats.unknown
                )
                .ok();
                if let (Some(med), Some(p95), Some(max)) = (
                    stats.median_elapsed_ms,
                    stats.p95_elapsed_ms,
                    stats.max_elapsed_ms,
                ) {
                    writeln!(out, "Latency (ms): median={med}, p95={p95}, max={max}").ok();
                }
                if !stats.by_database.is_empty() {
                    let dbs = stats
                        .by_database
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    writeln!(out, "Databases: {dbs}").ok();
                }
                if !stats.by_environment.is_empty() {
                    let envs = stats
                        .by_environment
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    writeln!(out, "Environments: {envs}").ok();
                }
            }
            Ok(ExitCode::Success)
        }
        HistoryAction::Export {
            format,
            output,
            query,
            database,
            environment,
            status,
            since,
            limit,
            force,
        } => {
            let export_format = crate::history::HistoryExportFormat::parse(format)?;
            let filter = build_history_filter(
                query.clone(),
                database.clone(),
                environment.clone(),
                status.as_deref(),
                since.as_deref(),
                *limit,
            )?;
            let entries = history.search(&filter)?;
            let payload = crate::history::format_history_export(&entries, export_format)?;
            if let Some(dest) = output {
                write_history_export_file(dest, &payload, *force)?;
                writeln!(
                    err,
                    "Exported {} history entry/entries to {}.",
                    entries.len(),
                    dest.display()
                )
                .ok();
            } else {
                out.write_all(&payload).map_err(|io_err| {
                    Diagnostic::new(
                        DiagnosticKind::Internal,
                        "failed writing history export to stdout",
                        "exporting statement history",
                    )
                    .likely_cause(io_err.to_string())
                })?;
            }
            Ok(ExitCode::Success)
        }
    }
}

fn build_history_filter(
    query: Option<String>,
    database: Option<String>,
    environment: Option<String>,
    status: Option<&str>,
    since: Option<&str>,
    limit: usize,
) -> Result<crate::history::HistoryFilter, Diagnostic> {
    if limit == 0 {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "--limit must be at least 1",
            "building offline history filter",
        ));
    }
    let outcome = status.map(crate::history::Outcome::parse).transpose()?;
    let since_ts = since
        .map(crate::history::parse_since_timestamp)
        .transpose()?;
    Ok(crate::history::HistoryFilter {
        query,
        database,
        environment,
        outcome,
        since: since_ts,
        limit: limit.clamp(1, crate::history::MAX_HISTORY_QUERY_LIMIT),
    })
}

fn write_history_export_file(
    destination: &std::path::Path,
    bytes: &[u8],
    force: bool,
) -> Result<(), Diagnostic> {
    match destination.symlink_metadata() {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!(
                        "{} is a symbolic link; refusing to overwrite",
                        destination.display()
                    ),
                    "opening history export destination",
                )
                .next_action("choose a regular file path instead"));
            }
            if !meta.file_type().is_file() {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("{} is not a regular file", destination.display()),
                    "opening history export destination",
                ));
            }
            if !force {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("{} already exists", destination.display()),
                    "opening history export destination",
                )
                .next_action("pass --force to overwrite an existing regular file"));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("could not inspect {}", destination.display()),
                "opening history export destination",
            )
            .likely_cause(err.to_string()));
        }
    }
    if let Some(parent) = destination.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("could not create {}", parent.display()),
                "opening history export destination",
            )
            .likely_cause(err.to_string())
        })?;
    }
    crate::platform::write_atomic(destination, bytes).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("could not write {}", destination.display()),
            "writing history export",
        )
        .likely_cause(err.to_string())
    })
}

fn check_command(
    target: Option<&str>,
    connection: &ConnectionOptions,
    paths: &Paths,
    out: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let loaded = config::load(paths)?;
    let (requested, args) = resolve_target_and_profile(target, connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    // A parameter without effect is said on standard error, as in every command,
    // and in the report below.
    let unapplied: Vec<&str> = resolved.unapplied().collect();
    for note in &resolved.notes {
        if !unapplied.contains(&note.subject.as_str()) {
            writeln!(out, "Note: {}: {}", note.subject, note.message).map_err(io_diagnostic)?;
        }
    }
    // `check` tests the whole route, and for a cloud target the credential is
    // part of the route. A check that skipped it would report a healthy
    // connection for a target that cannot in fact be connected to.
    let resolved = authenticate_target(resolved, &loaded.config)?;
    let checks = runtime()?.block_on(interactive::probe_target(resolved, &loaded.config))?;
    let report = doctor::Report { checks };
    write!(out, "{}", report.render_plain()).map_err(io_diagnostic)?;
    Ok(match report.worst() {
        doctor::CheckStatus::Fail => ExitCode::Connection,
        _ => ExitCode::Success,
    })
}

fn diagram_command(
    args: &DiagramArgs,
    paths: &Paths,
    presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    use crate::diagram::{DiagramFormat, DiagramHopDepth};

    ensure_output_writable(args.output.as_deref(), args.force)?;
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let mut graph = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        let graph = session.schema_graph(args.schema.as_deref()).await;
        drop(session);
        graph
    })?;

    if let Some(ref table) = args.table {
        let depth = match args.hops.unwrap_or(1) {
            1 => DiagramHopDepth::OneHop,
            _ => DiagramHopDepth::TwoHops,
        };
        graph = graph.filter_neighborhood(table, depth);
    }

    let format = match args.format {
        Some(f) => DiagramFormat::from(f),
        None => {
            if presentation.no_color || presentation.plain {
                DiagramFormat::Ascii
            } else {
                DiagramFormat::Unicode
            }
        }
    };

    let rendered = graph.render(format);
    // The terminal cards say so themselves. The other formats have no place for it.
    if let Some(total) = graph.truncated_from
        && !matches!(format, DiagramFormat::Unicode | DiagramFormat::Ascii)
    {
        writeln!(
            err,
            "Note: the diagram has {} of {total} tables. Name a schema or a table for a complete one.",
            graph.tables.len()
        )
        .map_err(io_diagnostic)?;
    }

    if let Some(ref destination) = args.output {
        let mut export = crate::query::export::Export::create(destination, args.force)?;
        export
            .writer()
            .write_all(rendered.as_bytes())
            .map_err(io_diagnostic)?;
        let _ = export.finish()?;
        writeln!(
            err,
            "Wrote {} diagram ({} table(s), {} relationship(s)) to {}",
            format.label(),
            graph.tables.len(),
            graph.edges.len(),
            destination.display()
        )
        .map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    } else {
        out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    }
}

fn ddl_command(
    args: &DdlArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let (target_raw, object_raw) = match (args.target.as_deref(), args.object_pos.as_deref()) {
        (Some(t), Some(o)) => (Some(t), Some(o)),
        (Some(single), None) => {
            if args.object.is_some()
                || single.starts_with("postgres://")
                || single.starts_with("postgresql://")
                || single.starts_with('@')
                || single.contains('=')
            {
                (Some(single), None)
            } else if single.contains('.') {
                (None, Some(single))
            } else {
                (Some(single), None)
            }
        }
        (None, Some(o)) => (None, Some(o)),
        (None, None) => (None, None),
    };

    let object_ident = args.object.as_deref().or(object_raw);
    let (schema_name, object_name) = match object_ident {
        Some(ident) => {
            let (schema, name) = parse_typed_object_name(ident, "generating object DDL")?;
            let schema = schema
                .or_else(|| args.schema.clone())
                .unwrap_or_else(|| "public".to_owned());
            (schema, Some(name))
        }
        None => (
            args.schema.clone().unwrap_or_else(|| "public".to_owned()),
            None,
        ),
    };

    ensure_output_writable(args.output.as_deref(), args.force)?;
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(target_raw, &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let bundle = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        let result = session
            .generate_ddl(&schema_name, object_name.as_deref())
            .await;
        drop(session);
        result
    })?;

    let rendered = bundle.render_sql(args.drop);
    for note in bundle.notes() {
        writeln!(err, "{note}").map_err(io_diagnostic)?;
    }

    if let Some(ref destination) = args.output {
        let mut export = crate::query::export::Export::create(destination, args.force)?;
        export
            .writer()
            .write_all(rendered.as_bytes())
            .map_err(io_diagnostic)?;
        let _ = export.finish()?;
        writeln!(
            err,
            "Wrote DDL ({} object(s)) to {}",
            bundle.objects.len(),
            destination.display()
        )
        .map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    } else {
        refuse_unprintable_sql(&rendered, "generating object DDL")?;
        out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    }
}

fn run_activity(
    args: &ActivityArgs,
    paths: &Paths,
    presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    ensure_output_writable(args.output.as_deref(), args.force)?;
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let snapshot = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        let result = session.server_activity().await;
        drop(session);
        result
    })?;

    let rendered = match args.format {
        CliActivityFormat::Json => snapshot.render_json(),
        CliActivityFormat::Table => {
            let mode = if args.locks {
                crate::activity::ActivityViewMode::LocksTree
            } else {
                crate::activity::ActivityViewMode::Backends
            };
            snapshot.render_text(mode, presentation.glyphs != crate::ui::GlyphTier::Ascii)
        }
    };

    if let Some(ref destination) = args.output {
        let mut export = crate::query::export::Export::create(destination, args.force)?;
        export
            .writer()
            .write_all(rendered.as_bytes())
            .map_err(io_diagnostic)?;
        let _ = export.finish()?;
        writeln!(
            err,
            "Wrote server activity snapshot ({} backend(s)) to {}",
            snapshot.backends.len(),
            destination.display()
        )
        .map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    } else {
        out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    }
}

fn run_audit(
    args: &AuditArgs,
    paths: &Paths,
    presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    ensure_output_writable(args.output.as_deref(), args.force)?;
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let snapshot = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        let result = session.security_audit(args.schema.as_deref()).await;
        drop(session);
        result
    })?;

    let rendered = match args.format {
        CliActivityFormat::Json => snapshot.render_json(),
        CliActivityFormat::Table => snapshot.render_text(
            args.section.map(CliAuditSection::into_domain),
            presentation.glyphs != crate::ui::GlyphTier::Ascii,
        ),
    };

    if let Some(ref destination) = args.output {
        let mut export = crate::query::export::Export::create(destination, args.force)?;
        export
            .writer()
            .write_all(rendered.as_bytes())
            .map_err(io_diagnostic)?;
        let _ = export.finish()?;
        writeln!(
            err,
            "Wrote security audit report ({} role(s), {} table(s), {} grant(s)) to {}",
            snapshot.roles.len(),
            snapshot.tables.len(),
            snapshot.grants.len(),
            destination.display()
        )
        .map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    } else {
        out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    }
}

fn run_diff(
    args: &DiffArgs,
    paths: &Paths,
    presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    ensure_output_writable(args.output.as_deref(), args.force)?;
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let target2_info = if let Some(ref target2_str) = args.target2 {
        let (requested2, conn_args2) = resolve_target_and_profile(
            Some(target2_str.as_str()),
            &args.connection,
            &loaded.config,
        )?;
        let t2 = crate::connection::resolve(
            requested2,
            &conn_args2,
            &EnvSnapshot::from_process(),
            &loaded.config.connection,
        )?;
        Some(authenticate_target(t2, &loaded.config)?)
    } else {
        None
    };

    let target_schema = match (&args.target_schema, &args.target2) {
        (Some(ts), _) => ts.clone(),
        (None, Some(_)) => args.source_schema.clone(),
        (None, None) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "missing target schema or second connection target to compare",
                "comparing schemas with ignatius diff",
            )
            .likely_cause(
                "ignatius diff requires either --target-schema <SCHEMA> within the same database or --target2 <TARGET> to compare across databases",
            )
            .next_action(
                "specify --target-schema <SCHEMA> (e.g. --target-schema staging) or --target2 <TARGET>",
            ));
        }
    };

    let diff = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;

        if let Some(ref t2) = target2_info {
            let session2 = crate::postgres::session::connect_to_read(
                t2,
                catalogue_statement_timeout(&loaded.config),
            )
            .await
            .value?;
            let source_snap = session.schema_snapshot(&args.source_schema).await;
            let target_snap = session2.schema_snapshot(&target_schema).await;
            drop(session);
            drop(session2);
            let s_snap = source_snap?;
            let t_snap = target_snap?;
            Ok(crate::migration::compute_schema_diff(&s_snap, &t_snap))
        } else {
            let res = session
                .schema_diff(&args.source_schema, &target_schema)
                .await;
            drop(session);
            res
        }
    })?;

    let rendered = match args.format {
        CliDiffFormat::Sql => {
            let options = crate::migration::MigrationOptions {
                use_transaction: !args.no_transaction,
                include_comments: true,
            };
            crate::migration::generate_migration_sql(&diff, &options)
        }
        CliDiffFormat::Tree => crate::migration::render_diff_tree(
            &diff,
            presentation.glyphs != crate::ui::GlyphTier::Ascii,
        ),
        CliDiffFormat::Json => crate::migration::render_diff_json(&diff),
    };

    if let Some(ref destination) = args.output {
        let mut export = crate::query::export::Export::create(destination, args.force)?;
        export
            .writer()
            .write_all(rendered.as_bytes())
            .map_err(io_diagnostic)?;
        let _ = export.finish()?;
        writeln!(
            err,
            "Wrote schema diff ({} change(s)) to {}",
            diff.total_changes(),
            destination.display()
        )
        .map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    } else {
        refuse_unprintable_sql(&rendered, "comparing schemas with ignatius diff")?;
        out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
        Ok(ExitCode::Success)
    }
}

/// Formats the import and export CLI subcommands accept.
///
/// `Jsonl` and `Sql` are not implemented. They stay here, hidden from help, so
/// that asking for one is refused with the command that does the job.
#[derive(Debug, Clone, Copy, clap::ValueEnum, PartialEq, Eq, Default)]
pub enum CliTransferFormat {
    /// Comma-separated values (RFC 4180).
    #[default]
    Csv,
    /// Tab-separated values.
    Tsv,
    /// PostgreSQL binary COPY protocol format.
    Binary,
    /// Newline-delimited JSON. Refused.
    #[value(hide = true)]
    Jsonl,
    /// SQL INSERT statements. Refused.
    #[value(hide = true)]
    Sql,
}

impl CliTransferFormat {
    /// The `COPY` format behind this choice, or `None` when there is none.
    #[must_use]
    pub const fn to_domain(self) -> Option<crate::transfer::TransferFormat> {
        match self {
            Self::Csv => Some(crate::transfer::TransferFormat::Csv),
            Self::Tsv => Some(crate::transfer::TransferFormat::Tsv),
            Self::Binary => Some(crate::transfer::TransferFormat::Binary),
            Self::Jsonl | Self::Sql => None,
        }
    }
}

/// Refuses a format `COPY` cannot read or write, naming the route that works.
fn unsupported_transfer_format(
    command: &str,
    format: CliTransferFormat,
    operation: &'static str,
    next_action: &'static str,
) -> Diagnostic {
    let name = if format == CliTransferFormat::Sql {
        "sql"
    } else {
        "jsonl"
    };
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!("{command} does not support --format {name}; nothing was sent"),
        operation,
    )
    .next_action(next_action)
}

/// Supported formats for the backup CLI subcommand.
#[derive(Debug, Clone, Copy, clap::ValueEnum, PartialEq, Eq, Default)]
pub enum CliBackupFormat {
    /// Custom pg_dump archive format (-F c).
    #[default]
    Custom,
    /// Plain SQL script (-F p).
    Plain,
    /// Directory archive (-F d).
    Directory,
    /// Tar archive (-F t).
    Tar,
}

impl CliBackupFormat {
    /// Converts to domain BackupFormat.
    #[must_use]
    pub const fn to_domain(self) -> crate::transfer::BackupFormat {
        match self {
            Self::Custom => crate::transfer::BackupFormat::Custom,
            Self::Plain => crate::transfer::BackupFormat::Plain,
            Self::Directory => crate::transfer::BackupFormat::Directory,
            Self::Tar => crate::transfer::BackupFormat::Tar,
        }
    }
}

/// Arguments for the import command.
#[derive(Debug, Args, Clone)]
pub struct ImportArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Destination table name, or schema.table (quote parts containing a dot).
    #[arg(short = 't', long, value_name = "TABLE")]
    pub table: String,
    /// Source file path to import.
    #[arg(short = 'f', long, value_name = "FILE")]
    pub file: PathBuf,
    /// Destination schema (defaults to public when --table is unqualified).
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Input file format.
    #[arg(long, value_enum, default_value_t = CliTransferFormat::Csv)]
    pub format: CliTransferFormat,
    /// Field delimiter of a CSV file: one character, or \t for a tab. Without
    /// this it is a comma, unless the header line has none and has tabs,
    /// semicolons or pipes instead.
    #[arg(long, value_name = "CHAR")]
    pub delimiter: Option<String>,
    /// The input file does not contain a header row, so its fields are loaded in
    /// the order of the table. Without this, the first line of a CSV or TSV file
    /// is the header. When every name in it is exactly a column of the table, each
    /// field goes to the column it names, in any order, and the other columns get
    /// their default. Other names are not used, which stderr then says.
    #[arg(long)]
    pub no_header: bool,
    /// Text representing NULL values. By default an empty field in CSV and \N in
    /// TSV, as PostgreSQL's COPY writes them.
    #[arg(long, value_name = "TEXT")]
    pub null: Option<String>,
    /// Dry-run test: executes inside a transaction and rolls back.
    #[arg(long, conflicts_with = "no_transaction")]
    pub dry_run: bool,
    /// Do not wrap the import in a transaction.
    #[arg(long)]
    pub no_transaction: bool,
    /// Confirm write execution against a production target.
    #[arg(long)]
    pub confirm_production: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Arguments for the export command.
#[derive(Debug, Args, Clone)]
pub struct ExportArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// SQL query or table name to export.
    #[arg(value_name = "QUERY")]
    pub query: Option<String>,
    /// Output file format.
    #[arg(long, value_enum, default_value_t = CliTransferFormat::Csv)]
    pub format: CliTransferFormat,
    /// Field delimiter of a CSV file: one character, or \t for a tab. A comma
    /// by default.
    #[arg(long, value_name = "CHAR")]
    pub delimiter: Option<String>,
    /// Omit header row from output. A TSV header needs PostgreSQL 15 or later.
    #[arg(long)]
    pub no_header: bool,
    /// Text representing NULL values. By default an empty field in CSV and \N in
    /// TSV, as PostgreSQL's COPY writes them.
    #[arg(long, value_name = "TEXT")]
    pub null: Option<String>,
    /// Output file path (defaults to standard output).
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite existing output file.
    #[arg(long)]
    pub force: bool,
    /// Allow a query that writes when the target is classified as production.
    ///
    /// Without it, a production target refuses anything that is not a read.
    /// With `--read-only` instead, a single query runs and the server refuses
    /// the write.
    #[arg(long)]
    pub allow_write: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Arguments for the backup command.
#[derive(Debug, Args, Clone)]
pub struct BackupArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Destination backup file or directory path.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: PathBuf,
    /// Backup archive format.
    #[arg(long, value_enum, default_value_t = CliBackupFormat::Custom)]
    pub format: CliBackupFormat,
    /// Filter backup to a single schema, matched exactly, including its case.
    #[arg(short = 'n', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Filter backup to a single table, matched exactly, including its case. A
    /// name with a dot or an opening double quote is read by pg_dump as typed.
    #[arg(short = 't', long, value_name = "TABLE")]
    pub table: Option<String>,
    /// Drop database objects before recreating them.
    #[arg(long)]
    pub clean: bool,
    /// Include commands to create the database in plain text dumps.
    #[arg(long)]
    pub create: bool,
    /// Dump only table data, no schema DDL.
    #[arg(long)]
    pub data_only: bool,
    /// Dump only schema DDL, no table data.
    #[arg(long)]
    pub schema_only: bool,
    /// Print verbose progress and diagnostic messages.
    #[arg(short = 'v', long)]
    pub verbose: bool,
    /// Print the pg_dump command and redacted environment without executing.
    #[arg(long)]
    pub dry_run: bool,
    /// Replace an existing output file once the new backup is complete.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Arguments for the restore command.
#[derive(Debug, Args, Clone)]
pub struct RestoreArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Source backup file or directory path.
    #[arg(short = 'i', long, value_name = "PATH")]
    pub input: PathBuf,
    /// Drop database objects before restoring them.
    #[arg(long)]
    pub clean: bool,
    /// Create the database named in the archive and restore into that one. The
    /// target is then only where to connect first, such as the postgres database.
    #[arg(long)]
    pub create: bool,
    /// Restore only table data.
    #[arg(long)]
    pub data_only: bool,
    /// Restore only schema DDL.
    #[arg(long)]
    pub schema_only: bool,
    /// Print verbose progress messages.
    #[arg(short = 'v', long)]
    pub verbose: bool,
    /// Print the pg_restore command and redacted environment without executing.
    #[arg(long)]
    pub dry_run: bool,
    /// Confirm the restore into a production target.
    #[arg(long)]
    pub confirm_production: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Arguments for `ignatius restore-drill` (`047-restore-drills`).
#[derive(Debug, Args, Clone)]
pub struct RestoreDrillArgs {
    /// Connection target: the source database, as a URI, keyword string, @profile, or name.
    pub target: Option<String>,
    /// Archive to restore: a custom, directory or tar dump.
    #[arg(short = 'b', long, value_name = "PATH")]
    pub backup: PathBuf,
    /// Override the generated scratch database name.
    #[arg(long, value_name = "NAME")]
    pub scratch_database: Option<String>,
    /// Keep the scratch database after a passing drill.
    #[arg(long)]
    pub keep: bool,
    /// Drop the scratch database even when the drill fails.
    #[arg(long)]
    pub drop_on_failure: bool,
    /// Permit creating and dropping a scratch database on a production server.
    #[arg(long)]
    pub allow_production: bool,
    /// Inspect the archive and print the exact steps without changing the server.
    #[arg(long)]
    pub dry_run: bool,
    /// Report format: table or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliActivityFormat::Table)]
    pub format: CliActivityFormat,
    /// Write the report to a file instead of standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn typed_delimiter(
    typed: Option<&str>,
    format: crate::transfer::TransferFormat,
) -> Result<Option<u8>, Diagnostic> {
    typed
        .map(|typed| crate::transfer::parse_delimiter(typed, format))
        .transpose()
}

/// Resolves `--schema` and `--table` for `ignatius import`.
///
/// Accepts `table` or `schema.table` (including double-quoted identifiers with
/// dots or spaces) through [`parse_typed_object_name`]. When `--schema` is
/// omitted, an unqualified table defaults to `public`. An empty or conflicting
/// `--schema` is refused before reading input or connecting.
fn resolve_import_target(
    schema_arg: Option<&str>,
    table_arg: &str,
) -> Result<(String, String), Diagnostic> {
    let operation = "importing data with ignatius import";
    let explicit_schema = match schema_arg {
        Some(raw) if raw.trim().is_empty() => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "cannot use an empty schema name for --schema",
                operation,
            )
            .next_action("pass a non-empty schema name, or omit --schema"));
        }
        Some(raw) => Some(raw),
        None => None,
    };
    let (named_schema, table) = parse_typed_object_name(table_arg, operation)?;
    let schema = match (explicit_schema, named_schema) {
        (Some(explicit), Some(named)) if explicit != named => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("--schema {explicit} conflicts with schema {named} in --table {table_arg}"),
                operation,
            )
            .next_action(
                "pass either --schema and an unqualified --table, or a qualified --table without --schema",
            ));
        }
        (Some(explicit), _) => explicit.to_owned(),
        (None, Some(named)) => named,
        (None, None) => "public".to_owned(),
    };
    Ok((schema, table))
}

fn run_import(
    args: &ImportArgs,
    paths: &Paths,
    _presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let Some(format) = args.format.to_domain() else {
        return Err(unsupported_transfer_format(
            "import",
            args.format,
            "importing data with ignatius import",
            if args.format == CliTransferFormat::Sql {
                "run the file with `ignatius query --file PATH`"
            } else {
                "convert the file to CSV and import that"
            },
        ));
    };

    let delimiter = typed_delimiter(args.delimiter.as_deref(), format)?;
    let (schema, table) = resolve_import_target(args.schema.as_deref(), &args.table)?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    if target.environment == crate::connection::Environment::Production && !args.confirm_production
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "refusing bulk import into a production database without confirmation",
            "importing data with ignatius import",
        )
        .likely_cause("target is classified as production")
        .next_action("pass --confirm-production if this import is intentional"));
    }

    let unreadable = |e: std::io::Error| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("could not read import file {}: {e}", args.file.display()),
            "reading input file",
        )
        .next_action("verify that the file exists and is readable")
    };
    let mut file = std::fs::File::open(&args.file).map_err(unreadable)?;
    // The start is read first and put back, so that a pipe works too.
    let mut start = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take(crate::transfer::header::HEADER_BYTES)
        .read_to_end(&mut start)
        .map_err(unreadable)?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        // A pipe can stall, and a read that waits for it could not be cancelled.
        file.read_to_end(&mut start).map_err(unreadable)?;
    }

    let delimiter = match (delimiter, format) {
        (Some(delimiter), _) => delimiter,
        (None, crate::transfer::TransferFormat::Tsv) => b'\t',
        (None, crate::transfer::TransferFormat::Csv) if !args.no_header => {
            let found = crate::transfer::detect_csv_delimiter(&String::from_utf8_lossy(&start));
            if found != b',' {
                writeln!(
                    err,
                    "The header line separates its fields with {}. Pass --delimiter to choose.",
                    match found {
                        b'\t' => "tabs",
                        b';' => "semicolons",
                        _ => "pipes",
                    }
                )
                .map_err(io_diagnostic)?;
            }
            found
        }
        (None, _) => b',',
    };

    let names = if args.no_header {
        Vec::new()
    } else {
        crate::transfer::header::header_names(&start, format, delimiter)
    };

    let mut options = crate::transfer::ImportOptions {
        schema,
        table,
        file_path: args.file.display().to_string(),
        format,
        delimiter,
        has_header: !args.no_header,
        null_string: args
            .null
            .clone()
            .unwrap_or_else(|| format.default_null().to_owned()),
        quote: b'"',
        escape: b'"',
        columns: Vec::new(),
        dry_run: args.dry_run,
        transactional: !args.no_transaction,
    };

    let result = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_reported(
            &target,
            configured_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        if !names.is_empty() {
            let columns = session.import_columns(&options.schema, &options.table);
            let columns = until_answered(&session, err, columns).await?;
            // Without a table, COPY says what is missing.
            if !columns.is_empty() {
                let table = crate::query::sanitize_for_display(&format!(
                    "{}.{}",
                    options.schema, options.table
                ));
                let order = crate::transfer::header::field_order(&names, &columns, &table)?;
                if let Some(notice) = order.notice(&table) {
                    writeln!(err, "{notice}").map_err(io_diagnostic)?;
                }
                if matches!(order, crate::transfer::header::FieldOrder::Names { .. }) {
                    options.columns = names;
                }
            }
        }
        let source = std::io::Cursor::new(start).chain(file);
        let import = session.execute_import_from(&options, source);
        let res = until_answered(&session, err, import).await;
        drop(session);
        res
    })?;

    if options.format == crate::transfer::TransferFormat::Tsv
        && options.has_header
        && result.bytes_processed > 0
    {
        writeln!(
            err,
            "The first line was skipped as a header. Pass --no-header for a file without one."
        )
        .map_err(io_diagnostic)?;
    }
    writeln!(out, "Import completed: {}", result.status).map_err(io_diagnostic)?;
    writeln!(
        out,
        "Rows: {}, Bytes: {}, Elapsed: {}ms",
        result.rows_imported, result.bytes_processed, result.elapsed_ms
    )
    .map_err(io_diagnostic)?;

    Ok(ExitCode::Success)
}

fn run_export(
    args: &ExportArgs,
    paths: &Paths,
    _presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    use crate::query::export::{Export, PartialFlush};

    let Some(format) = args.format.to_domain() else {
        return Err(unsupported_transfer_format(
            "export",
            args.format,
            "exporting data with ignatius export",
            if args.format == CliTransferFormat::Sql {
                "use `ignatius query --format insert --insert-table TABLE`"
            } else {
                "use `ignatius query --format ndjson`"
            },
        ));
    };

    let query_or_table = match args
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(q) => q.to_string(),
        None => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "an export query or table name is required",
                "exporting data with ignatius export",
            )
            .next_action(
                "pass a SQL query or table name, e.g. ignatius export \"SELECT * FROM users\"",
            ));
        }
    };
    // Refuse an argument COPY cannot read before connecting.
    crate::transfer::export_source(&query_or_table)?;
    let delimiter = typed_delimiter(args.delimiter.as_deref(), format)?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;

    // As for `query`: a `WITH` can change data on its way to the file.
    if let Some(sql) = crate::transfer::export_query(&query_or_table) {
        refuse_production_write(&target, args.allow_write, &[sql])?;
    }
    let target = authenticate_target(target, &loaded.config)?;

    if let Some(destination) = &args.output {
        Export::check_writable(destination, args.force)?;
    }

    let delimiter = delimiter.unwrap_or(match format {
        crate::transfer::TransferFormat::Tsv => b'\t',
        _ => b',',
    });

    let options = crate::transfer::ExportOptions {
        query: query_or_table,
        output_path: args.output.as_ref().map(|p| p.display().to_string()),
        format,
        delimiter,
        has_header: !args.no_header,
        null_string: args
            .null
            .clone()
            .unwrap_or_else(|| format.default_null().to_owned()),
        quote: b'"',
        escape: b'"',
    };

    // An export is one `COPY`, so one transaction holds it to read-only and to its
    // settings.
    let connect = crate::postgres::session::connect_holding_back(
        &target,
        configured_statement_timeout(&loaded.config),
    );
    let read_only = target.read_only;
    if let Some(destination) = &args.output {
        let mut export = None;
        let copied = runtime()?.block_on(async {
            let session = connect.await.value?;
            let copy = session.execute_export_to(&options, |chunk| {
                let active = match &mut export {
                    Some(active) => active,
                    slot @ None => slot.insert(Export::create(destination, args.force)?),
                };
                active
                    .writer()
                    .write_all(chunk)
                    .map_err(|error| active.write_failure(&error))
            });
            let cancellation = crate::postgres::session::StatementCancellation::new();
            copy_until_answered(&session, err, read_only, &cancellation, copy).await
        });
        let bytes = match copied {
            Ok(bytes) => bytes,
            Err(mut diagnostic) => {
                // A local write failure already identifies the recovery file.
                if diagnostic.kind != DiagnosticKind::ExportInterrupted
                    && let Some(export) = export
                {
                    let abandoned = export.abandon();
                    let mut action = format!(
                        "inspect the partial file at {} before continuing",
                        abandoned.partial.display()
                    );
                    if abandoned.flush == PartialFlush::Unconfirmed {
                        action.push_str(". The partial file flush could not be confirmed");
                    }
                    if let Some(existing) = &diagnostic.next_action {
                        action.push_str(". ");
                        action.push_str(existing);
                    }
                    diagnostic = diagnostic.next_action(action);
                }
                return Err(diagnostic);
            }
        };
        let export = match export {
            Some(export) => export,
            None => Export::create(destination, args.force)?,
        };
        let _ = export.finish()?;
        writeln!(err, "Exported {bytes} bytes to {}", destination.display())
            .map_err(io_diagnostic)?;
    } else {
        runtime()?.block_on(async {
            let session = connect.await.value?;
            let cancellation = crate::postgres::session::StatementCancellation::new();
            let mut printed = PrintedExport::new(out, &cancellation);
            let copy = session.execute_export_to(&options, |chunk| printed.take(chunk));
            let copied = copy_until_answered(&session, err, read_only, &cancellation, copy).await;
            printed.finish(copied.map(drop))
        })?;
    }

    Ok(ExitCode::Success)
}

fn run_backup(
    args: &BackupArgs,
    paths: &Paths,
    _presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let format = args.format.to_domain();
    if !args.dry_run {
        crate::transfer::backup_file::check_destination(&args.output, format, args.force)?;
    }
    let target = authenticate_target(target, &loaded.config)?;

    let connection = crate::transfer::ToolConnection::for_target(&target)?;
    check_tool_trust(&connection, "pg_dump", args.dry_run)?;
    let mut options = crate::transfer::BackupOptions {
        database: target.database.clone(),
        connection,
        output_path: args.output.display().to_string(),
        format,
        schema: args.schema.clone(),
        table: args.table.clone(),
        clean: args.clean,
        create: args.create,
        data_only: args.data_only,
        schema_only: args.schema_only,
        verbose: args.verbose,
    };
    let password = crate::transfer::client_tool::tool_password(&target);

    if args.dry_run {
        let command = crate::transfer::build_pg_dump_command(&options, password, true);
        return write_tool_command(out, &command);
    }

    let mut pending = None;
    let ended = client_tools::run_tool(
        || {
            let made = pending.insert(crate::transfer::backup_file::PendingBackup::create(
                &args.output,
                format,
                args.force,
            )?);
            options.output_path = made.partial().display().to_string();
            Ok(crate::transfer::build_pg_dump_command(
                &options, password, false,
            ))
        },
        err,
        |_| {},
    );
    let (ended, pending) = match (ended, pending) {
        (Ok(ended), Some(pending)) => (ended, pending),
        (Ok(_), None) => unreachable!("a tool runs only after its file was made"),
        (Err(diagnostic), pending) => {
            if let Some(pending) = pending {
                let _ = pending.discard();
            }
            return Err(diagnostic);
        }
    };
    if !ended.success {
        let left = pending.discard();
        if ended.interrupted {
            return Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                format!("the backup was cancelled; {left}"),
                "backing up database",
            ));
        }
        client_tools::ask_the_server(&target, configured_statement_timeout(&loaded.config))
            .map_err(|mut diagnostic| {
                diagnostic.headline.push_str("; ");
                diagnostic.headline.push_str(&left);
                diagnostic
            })?;
        return Err(Diagnostic::new(
            DiagnosticKind::Query,
            format!("pg_dump reported an error; {left}"),
            "backing up database",
        )
        .next_action("correct what the pg_dump message above names, then run the backup again"));
    }
    pending.publish()?;

    writeln!(
        err,
        "Backup completed successfully to {}",
        args.output.display()
    )
    .map_err(io_diagnostic)?;
    Ok(ExitCode::Success)
}

/// Refuses a client tool that cannot verify the server the way it was asked to.
///
/// A dry run runs nothing, so there a missing tool is not a reason to stop.
fn check_tool_trust(
    connection: &crate::transfer::ToolConnection,
    tool: &str,
    dry_run: bool,
) -> Result<(), Diagnostic> {
    if !connection.needs_system_roots() {
        return Ok(());
    }
    match client_tools::tool_version(tool) {
        Err(_) if dry_run => Ok(()),
        version => crate::transfer::client_tool::check_system_roots(connection, tool, version?),
    }
}

/// Prints a client tool's command line and environment for a dry run.
fn write_tool_command(
    out: &mut impl Write,
    (tool, arguments, environment): &client_tools::ToolCommand,
) -> Result<ExitCode, Diagnostic> {
    let line = crate::transfer::client_tool::display_command(tool, arguments);
    writeln!(out, "Command: {line}").map_err(io_diagnostic)?;
    for (name, value) in environment {
        writeln!(out, "Env: {name}={value}").map_err(io_diagnostic)?;
    }
    Ok(ExitCode::Success)
}

fn run_restore(
    args: &RestoreArgs,
    paths: &Paths,
    _presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let attempted = "restoring database with ignatius restore";

    if !args.dry_run {
        if target.environment.is_production() && !args.confirm_production {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "refusing to restore into a production database without confirmation",
                attempted,
            )
            .likely_cause("target is classified as production")
            .next_action("pass --confirm-production if this restore is intentional"));
        }
        if target.read_only {
            return Err(read_only_restore_refusal(attempted));
        }
        if !args.input.exists() {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("backup file does not exist: {}", args.input.display()),
                attempted,
            )
            .next_action("verify the backup file path"));
        }
    }
    if args.clean && args.create {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "--clean with --create is refused; nothing was sent",
            attempted,
        )
        .likely_cause("together they drop the whole database named in the archive, not the target")
        .next_action("drop that database yourself, then restore with --create alone"));
    }
    let target = authenticate_target(target, &loaded.config)?;

    let connection = crate::transfer::ToolConnection::for_target(&target)?;
    check_tool_trust(&connection, "pg_restore", args.dry_run)?;
    let options = crate::transfer::RestoreOptions {
        database: target.database.clone(),
        connection,
        input_path: args.input.display().to_string(),
        clean: args.clean,
        create: args.create,
        data_only: args.data_only,
        schema_only: args.schema_only,
        exit_on_error: false,
        verbose: args.verbose,
    };
    let password = crate::transfer::client_tool::tool_password(&target);

    if args.dry_run {
        let command = crate::transfer::build_pg_restore_command(&options, password, true);
        return write_tool_command(out, &command);
    }

    let timeout = configured_statement_timeout(&loaded.config);
    let restored_into = if args.create {
        check_restore_create(&args.input, &target, timeout)?
    } else {
        target.database.clone()
    };

    let command = crate::transfer::build_pg_restore_command(&options, password, false);
    let mut messages = crate::transfer::client_tool::RestoreMessages::default();
    let ended = client_tools::run_tool(|| Ok(command), err, |line| messages.read(line))?;
    if !ended.success {
        let partial = format!(
            "{} may now hold only a part of the archive{}",
            crate::query::identifiers::quote_identifier(&restored_into),
            if args.clean {
                ", and objects that --clean dropped may be missing"
            } else {
                ""
            }
        );
        let check = "check the database before you use it or restore again; nothing is rolled back";
        if ended.interrupted {
            return Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                format!("the restore was cancelled; {partial}"),
                "restoring database",
            )
            .next_action(check));
        }
        let server = client_tools::ask_the_server(&target, timeout).map_err(|mut diagnostic| {
            if diagnostic.kind == DiagnosticKind::Connection {
                diagnostic
                    .headline
                    .push_str("; if it was lost during the restore, ");
                diagnostic.headline.push_str(&partial);
            }
            diagnostic
        })?;
        let tool = client_tools::tool_version("pg_restore")?;
        let harmless = server.is_some_and(|server| {
            crate::transfer::client_tool::sends_unknown_setting(tool, server)
                && messages.only_the_unknown_setting_failed()
        });
        if !harmless {
            return Err(Diagnostic::new(
                DiagnosticKind::Query,
                match messages.errors_ignored() {
                    Some(count) => {
                        format!("pg_restore went on after {count} error(s); {partial}")
                    }
                    None => format!("pg_restore stopped with an error; {partial}"),
                },
                "restoring database",
            )
            .likely_cause("see the pg_restore messages above")
            .next_action(check));
        }
        writeln!(
            err,
            "The error above is harmless: pg_restore {tool} sets transaction_timeout, which this \
             server does not have. pg_restore counted no other error."
        )
        .map_err(io_diagnostic)?;
    }

    writeln!(
        err,
        "Restore completed successfully from {}",
        args.input.display()
    )
    .map_err(io_diagnostic)?;
    Ok(ExitCode::Success)
}

fn read_only_restore_refusal(attempted: &str) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        "refusing to restore through a read-only connection",
        attempted,
    )
    .likely_cause("--read-only was passed, or the profile sets read-only = true")
    .next_action("use a connection that may write if this restore is intentional")
}

/// Checks that `pg_restore --create` can make the database it would restore into,
/// and returns its name.
///
/// The name comes from the archive. When that database exists, `pg_restore`
/// reports that it could not create it and then restores into it all the same.
fn check_restore_create(
    archive: &Path,
    target: &crate::connection::ConnectionTarget,
    timeout: std::time::Duration,
) -> Result<String, Diagnostic> {
    let refuse = |headline: String, action: &str| {
        Diagnostic::new(DiagnosticKind::Usage, headline, "restoring with --create")
            .next_action(action)
    };
    let listing = pg_restore_list(archive)?;
    let Some(name) = crate::transfer::client_tool::archive_database(&listing) else {
        return Err(refuse(
            "the archive does not name the database it was made from; nothing was sent".to_owned(),
            "create the database yourself and restore into it without --create",
        ));
    };
    let shown = crate::query::identifiers::quote_identifier(name);
    let tool = client_tools::tool_version("pg_restore")?;
    let (exists, server) = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_reported(target, timeout)
            .await
            .value?;
        let exists = session.drill_database_exists(name).await?;
        Ok::<_, Diagnostic>((exists, session.info().server_version.clone()))
    })?;
    if exists {
        return Err(refuse(
            format!("--create would create {shown}, which already exists; nothing was restored"),
            "leave out --create and name that database as the target to restore into it",
        ));
    }
    if let Some(server) = crate::transfer::client_tool::major_version(&server)
        && crate::transfer::client_tool::sends_unknown_setting(tool, server)
    {
        return Err(refuse(
            format!(
                "--create needs a pg_restore older than 17 on PostgreSQL {server}, and this is \
                 {tool}; nothing was restored"
            ),
            "create the database yourself and restore into it without --create",
        ));
    }
    Ok(name.to_owned())
}

/// Runs `pg_restore --list` and returns its bounded stdout.
fn pg_restore_list(path: &std::path::Path) -> Result<String, Diagnostic> {
    let output = std::process::Command::new("pg_restore")
        .arg("--list")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("could not execute pg_restore: {error}"),
                "inspecting the backup archive",
            )
            .next_action(
                "ensure PostgreSQL client utilities (pg_restore) are installed and on PATH",
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("text format dump") {
            return Err(drill_usage(crate::drill::DrillError::PlainSql));
        }
        let reason = crate::drill::bounded(
            &crate::diagnostics::redaction::redact_text(&stderr),
            crate::drill::MAX_FAILURE_CHARS,
        );
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            if reason.is_empty() {
                "pg_restore could not read the archive table of contents".to_owned()
            } else {
                format!("pg_restore could not read the archive table of contents: {reason}")
            },
            "inspecting the backup archive",
        )
        .likely_cause(
            "the file is not a pg_dump custom, directory or tar archive, or it is truncated",
        )
        .next_action("verify the archive with `pg_restore --list` and retry"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn drill_usage(error: crate::drill::DrillError) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        error.to_string(),
        "running the restore drill",
    )
    .likely_cause("the archive or the requested scratch database cannot be used")
    .next_action("fix the input and retry; no server changes were made")
}

fn run_restore_drill(
    args: &RestoreDrillArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let format = crate::drill::ArchiveFormat::detect(&args.backup).map_err(drill_usage)?;
    let listing = pg_restore_list(&args.backup)?;
    let summary = crate::drill::parse_toc(&listing).map_err(drill_usage)?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    if target.environment.is_production() && !args.allow_production {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "restore drills create and drop a database on the target server",
            "running the restore drill",
        )
        .likely_cause("the connection target is classified as production")
        .next_action("pass --allow-production when you intend to drill against this server"));
    }
    if target.read_only && !args.dry_run {
        return Err(read_only_restore_refusal("running the restore drill"));
    }

    let tool = client_tools::tool_version("pg_restore")?;
    let connection = crate::transfer::ToolConnection::for_target(&target)?;
    crate::transfer::client_tool::check_system_roots(&connection, "pg_restore", tool)?;

    let timestamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let scratch = args
        .scratch_database
        .clone()
        .unwrap_or_else(|| crate::drill::scratch_name(&target.database, &timestamp));
    crate::drill::validate_scratch_name(&target.database, &scratch).map_err(drill_usage)?;

    let request = crate::drill::DrillRequest {
        source_database: target.database.clone(),
        scratch_database: scratch.clone(),
        archive_path: args.backup.display().to_string(),
        format,
        keep: args.keep,
        drop_on_failure: args.drop_on_failure,
        environment: connection.environment,
    };

    if args.dry_run {
        writeln!(out, "Restore drill plan (no changes will be made)").map_err(io_diagnostic)?;
        let _ = writeln!(
            out,
            "Archive: {} ({}, {})",
            request.archive_path,
            format.label(),
            summary.summary()
        );
        for (index, step) in crate::drill::planned_steps(&request, &summary)
            .iter()
            .enumerate()
        {
            let _ = writeln!(out, "{}. {}: {}", index + 1, step.action, step.detail);
        }
        return Ok(ExitCode::Success);
    }

    // The scratch database is the user's own work: creating and dropping it can
    // wait for a checkpoint, and measuring it takes longer the larger it is.
    let timeout = configured_statement_timeout(&loaded.config);
    let drill = Drill {
        args,
        target,
        timeout,
        tool,
        request,
        toc_entries: summary.entries,
    };
    let (report, export) = runtime()?.block_on(async {
        // From here on, Ctrl+C must not leave the scratch database behind.
        let mut stop = interrupts()?;
        // Reserved first, so that a bad path is not found after a long restore.
        let export = args
            .output
            .as_deref()
            .map(|destination| crate::query::export::Export::create(destination, args.force))
            .transpose()?;
        match drill.run(&mut stop, err).await {
            Ok(report) => Ok((report, export)),
            Err(diagnostic) => {
                if let Some(export) = export {
                    let _ = export.discard_empty();
                }
                Err(diagnostic)
            }
        }
    })?;

    let rendered = match args.format {
        CliActivityFormat::Json => report.render_json(),
        CliActivityFormat::Table => report.render_table(),
    };
    if let Some(mut export) = export {
        export
            .writer()
            .write_all(rendered.as_bytes())
            .map_err(io_diagnostic)?;
        let _ = export.finish()?;
    } else {
        out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
    }

    let _ = writeln!(
        err,
        "Restore drill {} in {} ms; {} source and {} restored relation(s); scratch database {}.",
        report.outcome.label().to_ascii_lowercase(),
        report.duration_ms,
        report
            .source_relations
            .map(|count| count.to_string())
            .unwrap_or_else(|| "?".to_owned()),
        report
            .restored_relations
            .map(|count| count.to_string())
            .unwrap_or_else(|| "?".to_owned()),
        if report.scratch_kept {
            "kept"
        } else {
            "dropped"
        }
    );
    Ok(if report.passed() {
        ExitCode::Success
    } else {
        ExitCode::Findings
    })
}

/// One restore drill whose inputs were checked.
struct Drill<'a> {
    args: &'a RestoreDrillArgs,
    target: crate::connection::ConnectionTarget,
    timeout: std::time::Duration,
    /// The major version of `pg_restore`.
    tool: u32,
    request: crate::drill::DrillRequest,
    toc_entries: usize,
}

/// The database that this drill created, on the server that it created it on.
struct ScratchDatabase {
    target: crate::connection::ConnectionTarget,
    name: String,
    /// The name alone does not prove that a database is this one.
    oid: u32,
}

impl Drill<'_> {
    /// Creates the scratch database, restores into it, compares and cleans up.
    ///
    /// A `stop` at any point ends the drill. The scratch database is then dropped
    /// too, unless `--keep` was given.
    async fn run(
        &self,
        stop: &mut Interrupts,
        err: &mut impl Write,
    ) -> Result<crate::drill::DrillReport, Diagnostic> {
        let started = std::time::Instant::now();
        let (session, source_relations) = tokio::select! {
            biased;
            _ = stop.recv() => {
                return Err(drill_stopped("the restore drill was stopped before it changed anything"));
            }
            prepared = self.prepare() => prepared?,
        };
        let scratch = self.create(&session, err).await?;
        let unknown_setting =
            crate::transfer::client_tool::major_version(&session.info().server_version)
                .is_some_and(|server| {
                    crate::transfer::client_tool::sends_unknown_setting(self.tool, server)
                });
        drop(session);

        let work = async {
            let report = self
                .restore_and_compare(&scratch, source_relations, unknown_setting)
                .await;
            if !report.passed() {
                // Ctrl+C on a terminal also reaches pg_restore, whose end can be
                // seen here first.
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            report
        };
        // Dropping the work ends pg_restore, and the drop below ends its session.
        let finished = tokio::select! {
            biased;
            _ = stop.recv() => None,
            report = work => Some(report),
        };
        let Some(mut report) = finished else {
            return Err(self.clean_up_after_stop(&scratch, err).await);
        };

        if crate::drill::should_drop(report.outcome, self.args.keep, self.args.drop_on_failure) {
            use crate::postgres::drill::ScratchDrop;

            let name = &scratch.name;
            let trouble = match self.drop_scratch(&scratch, false, err).await {
                Ok(ScratchDrop::Dropped | ScratchDrop::Gone { name_reused: false }) => {
                    report.scratch_kept = false;
                    None
                }
                Ok(ScratchDrop::Gone { name_reused: true }) => {
                    report.scratch_kept = false;
                    Some(format!(
                        "another session dropped the scratch database, and another database has \
                         the name {name} now, which was left alone"
                    ))
                }
                Ok(ScratchDrop::Renamed(to)) => Some(format!(
                    "another session renamed the scratch database to {to}, so it was not dropped"
                )),
                Err(error) => Some(format!("{error}; the scratch database was left in place")),
            };
            if let Some(trouble) = trouble {
                report.outcome = crate::drill::DrillOutcome::Failed;
                let reason = crate::drill::bounded(&trouble, crate::drill::MAX_FAILURE_CHARS);
                report.failure = Some(match report.failure.take() {
                    Some(existing) => format!("{existing}; {reason}"),
                    None => reason,
                });
            }
        }
        report.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(report)
    }

    async fn connect(
        &self,
        target: &crate::connection::ConnectionTarget,
    ) -> Result<crate::postgres::Session, Diagnostic> {
        crate::postgres::session::connect_reported(target, self.timeout)
            .await
            .value
    }

    /// Checks that the drill can run, and counts what the source holds.
    async fn prepare(&self) -> Result<(crate::postgres::Session, u64), Diagnostic> {
        let scratch = &self.request.scratch_database;
        let session = self.connect(&self.target).await?;
        if session.drill_database_exists(scratch).await? {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("scratch database {scratch} already exists"),
                "preparing the restore drill",
            )
            .likely_cause("a previous drill used the same name, or the name was chosen explicitly")
            .next_action("pass --scratch-database with a new name or drop the existing database"));
        }
        if !session.drill_can_create_database().await? {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("role {} cannot create a database", self.target.user),
                "preparing the restore drill",
            )
            .likely_cause("restore drills create and drop a scratch database on the source server")
            .next_action("grant CREATEDB to this role or run the drill as a role that has it"));
        }
        let count = session.drill_user_relation_count().await?;
        Ok((session, count))
    }

    /// Creates the scratch database. Only a creation that PostgreSQL confirmed
    /// gives this drill the right to drop it.
    async fn create(
        &self,
        session: &crate::postgres::Session,
        err: &mut impl Write,
    ) -> Result<ScratchDatabase, Diagnostic> {
        let name = &self.request.scratch_database;
        let cancellation = crate::postgres::session::StatementCancellation::new();
        let create = session.run_cancellable(&cancellation, session.drill_create_database(name));
        cancel_on_ctrl_c(err, &cancellation, "the server", create)
            .await
            .map_err(|error| match error.kind {
                DiagnosticKind::Cancelled if cancellation.is_cancelled() => drill_stopped(
                    "the restore drill was stopped before its scratch database existed",
                ),
                DiagnosticKind::Connection => error.next_action(format!(
                    "PostgreSQL did not confirm that it created the scratch database, so look for \
                     {} and drop it if it is there",
                    crate::query::identifiers::quote_identifier(name)
                )),
                _ => error,
            })?;
        let left = |cause: String| {
            Diagnostic::new(
                DiagnosticKind::Connection,
                format!("the scratch database {name} was created, but could not be used"),
                "running the restore drill",
            )
            .likely_cause(cause)
            .next_action(drop_by_hand(name))
        };
        let oid = session
            .drill_database_oid(name)
            .await
            .map_err(|error| left(error.headline))?
            .ok_or_else(|| left("another session dropped or renamed it".to_owned()))?;
        Ok(ScratchDatabase {
            // Of several hosts, only the one that was just used has it.
            target: self.target.for_endpoint(session.connected_endpoint()),
            name: name.clone(),
            oid,
        })
    }

    async fn restore_and_compare(
        &self,
        scratch: &ScratchDatabase,
        source_relations: u64,
        unknown_setting: bool,
    ) -> crate::drill::DrillReport {
        let mut report = crate::drill::DrillReport {
            source_database: self.target.database.clone(),
            scratch_database: scratch.name.clone(),
            archive: self.request.archive_path.clone(),
            archive_format: self.request.format.label().to_owned(),
            toc_entries: self.toc_entries,
            outcome: crate::drill::DrillOutcome::Failed,
            duration_ms: 0,
            source_relations: Some(source_relations),
            restored_relations: None,
            restored_bytes: None,
            scratch_kept: true,
            failure: None,
        };
        report.failure = self.restore(scratch, unknown_setting).await;
        if report.failure.is_some() {
            return report;
        }
        let measured = async {
            let session = self
                .connect(&scratch.target.for_database(&scratch.name))
                .await?;
            let count = session.drill_user_relation_count().await?;
            let bytes = session.drill_database_size().await?;
            Ok::<(u64, u64), Diagnostic>((count, bytes))
        };
        match measured.await {
            Ok((restored, bytes)) => {
                report.restored_relations = Some(restored);
                report.restored_bytes = Some(bytes);
                if restored == source_relations {
                    report.outcome = crate::drill::DrillOutcome::Passed;
                } else {
                    report.failure = Some(format!(
                        "relation count mismatch: {source_relations} in the source, {restored} restored"
                    ));
                }
            }
            Err(error) => {
                report.failure = Some(crate::drill::bounded(
                    &error.to_string(),
                    crate::drill::MAX_FAILURE_CHARS,
                ));
            }
        }
        report
    }

    /// Runs `pg_restore` into the scratch database. Returns why it failed.
    async fn restore(&self, scratch: &ScratchDatabase, unknown_setting: bool) -> Option<String> {
        let connection = match crate::transfer::ToolConnection::for_target(&scratch.target) {
            Ok(connection) => connection,
            Err(error) => {
                return Some(crate::drill::bounded(
                    &error.to_string(),
                    crate::drill::MAX_FAILURE_CHARS,
                ));
            }
        };
        let command = crate::transfer::build_pg_restore_command(
            &crate::transfer::RestoreOptions {
                database: scratch.name.clone(),
                connection,
                input_path: self.request.archive_path.clone(),
                // It would stop at the setting. Then the count of errors decides.
                exit_on_error: !unknown_setting,
                ..crate::transfer::RestoreOptions::default()
            },
            crate::transfer::client_tool::tool_password(&scratch.target),
            false,
        );
        run_drill_restore(&command, unknown_setting).await
    }

    /// Drops the scratch database. Ctrl+C can end the wait for that, but one that
    /// was pressed when the drill was not `stopped` yet first says so.
    async fn drop_scratch(
        &self,
        scratch: &ScratchDatabase,
        stopped: bool,
        err: &mut impl Write,
    ) -> Result<crate::postgres::drill::ScratchDrop, Diagnostic> {
        let mut again = interrupts()?;
        let mut announced = stopped;
        let mut dropping = std::pin::pin!(async {
            let session = self.connect(&scratch.target).await?;
            session
                .drill_drop_database(&scratch.name, scratch.oid)
                .await
        });
        loop {
            tokio::select! {
                biased;
                dropped = &mut dropping => return dropped,
                _ = again.recv() => {
                    if announced {
                        return Err(Diagnostic::new(
                            DiagnosticKind::Connection,
                            "PostgreSQL did not confirm that it dropped the scratch database",
                            "dropping the restore drill scratch database",
                        ));
                    }
                    announced = true;
                    say_dropping(&scratch.name, err);
                }
            }
        }
    }

    /// Cleans up after Ctrl+C, and says what is left on the server.
    async fn clean_up_after_stop(
        &self,
        scratch: &ScratchDatabase,
        err: &mut impl Write,
    ) -> Diagnostic {
        use crate::postgres::drill::ScratchDrop;

        let name = &scratch.name;
        if self.args.keep {
            return drill_stopped(format!(
                "the restore drill was stopped. With --keep it did not drop its scratch database \
                 {name}, which may hold only a part of the archive"
            ))
            .next_action(format!(
                "look at the database first, and {}",
                drop_by_hand(name)
            ));
        }
        say_dropping(name, err);
        match self.drop_scratch(scratch, true, err).await {
            Ok(ScratchDrop::Dropped) => drill_stopped(format!(
                "the restore drill was stopped, and its scratch database {name} was dropped"
            )),
            Ok(ScratchDrop::Gone { name_reused: false }) => drill_stopped(format!(
                "the restore drill was stopped, and another session had removed its scratch \
                 database {name} already"
            )),
            Ok(ScratchDrop::Gone { name_reused: true }) => drill_stopped(format!(
                "the restore drill was stopped. Another session had removed its scratch database, \
                 and another database has the name {name} now, which was left alone"
            )),
            Ok(ScratchDrop::Renamed(to)) => drill_stopped(format!(
                "the restore drill was stopped, but another session renamed its scratch database \
                 {name} to {to}, so it is still there"
            ))
            .next_action(drop_by_hand(&to)),
            Err(error) => Diagnostic::new(
                error.kind,
                format!(
                    "the restore drill was stopped, but its scratch database {name} may still be there"
                ),
                "dropping the restore drill scratch database",
            )
            .likely_cause(error.headline)
            .next_action(drop_by_hand(name)),
        }
    }
}

fn drill_stopped(headline: impl Into<String>) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Cancelled,
        headline,
        "running the restore drill",
    )
    .likely_cause("Ctrl+C was pressed")
}

fn say_dropping(name: &str, err: &mut impl Write) {
    let _ = writeln!(
        err,
        "Dropping the scratch database {name}. Press Ctrl+C again to stop waiting for PostgreSQL."
    );
}

fn drop_by_hand(name: &str) -> String {
    format!(
        "drop it with DROP DATABASE {} when you no longer need it",
        crate::query::identifiers::quote_identifier(name)
    )
}

/// Runs `pg_restore` with bounded, redacted diagnostics. It ends with this future.
///
/// `unknown_setting` says that one statement of it is known to fail on this server.
async fn run_drill_restore(
    (cmd, cmd_args, env): &client_tools::ToolCommand,
    unknown_setting: bool,
) -> Option<String> {
    use crate::transfer::client_tool::{RestoreMessages, UNKNOWN_SETTING};

    let mut process = std::process::Command::new(cmd);
    process.args(cmd_args).stdin(std::process::Stdio::null());
    client_tools::set_environment(&mut process, env);
    let output = tokio::process::Command::from(process)
        .kill_on_drop(true)
        .output()
        .await;
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            return Some(crate::drill::bounded(
                &format!("could not execute {cmd}: {error}"),
                crate::drill::MAX_FAILURE_CHARS,
            ));
        }
    };
    if output.status.success() {
        return None;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut detail = if stderr.trim().is_empty() {
        stdout.as_ref()
    } else {
        stderr.as_ref()
    };
    if unknown_setting {
        let mut messages = RestoreMessages::default();
        stderr.lines().for_each(|line| messages.read(line));
        if messages.only_the_unknown_setting_failed() {
            return None;
        }
        // Report the error that counts, not the expected one before it.
        if let Some((_, rest)) = detail.split_once(UNKNOWN_SETTING) {
            detail = rest;
        }
    }
    let redacted = crate::diagnostics::redaction::redact_text(detail);
    Some(crate::drill::bounded(
        &format!(
            "pg_restore exited with code {:?}: {}",
            output.status.code(),
            redacted
        ),
        crate::drill::MAX_FAILURE_CHARS,
    ))
}

/// Reads SQL from the chosen source, refusing to hang on a terminal.
fn read_sql(command: Option<&str>, file: Option<&std::path::Path>) -> Result<String, Diagnostic> {
    if let Some(sql) = command {
        return Ok(sql.to_owned());
    }
    match file {
        Some(path) if path == std::path::Path::new("-") => read_stdin(),
        Some(path) => std::fs::read_to_string(path).map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("could not read {}", path.display()),
                "reading the SQL file",
            )
            .likely_cause(err.to_string())
            .next_action("check the path and its permissions")
        }),
        None => read_stdin(),
    }
}

fn read_stdin() -> Result<String, Diagnostic> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        // Never sit waiting for input that a person did not mean to give.
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "no SQL given and standard input is a terminal",
            "reading the statement to execute",
        )
        .next_action(format!(
            "pass --command \"SELECT 1\", --file query.sql, or pipe SQL into `{} query`",
            branding::BINARY_NAME
        )));
    }
    let mut buffer = String::new();
    stdin
        .lock()
        .read_to_string(&mut buffer)
        .map_err(io_diagnostic)?;
    Ok(buffer)
}

/// Builds the async runtime used by the commands that talk to a server.
fn runtime() -> Result<tokio::runtime::Runtime, Diagnostic> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                "could not start the async runtime",
                "preparing to connect",
            )
            .likely_cause(err.to_string())
        })
}

/// Every Ctrl+C from the moment this is created.
#[cfg(unix)]
type Interrupts = tokio::signal::unix::Signal;
#[cfg(windows)]
type Interrupts = tokio::signal::windows::CtrlC;

fn interrupts() -> Result<Interrupts, Diagnostic> {
    #[cfg(unix)]
    let listener = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt());
    #[cfg(windows)]
    let listener = tokio::signal::windows::ctrl_c();
    listener.map_err(|error| {
        Diagnostic::new(
            DiagnosticKind::Internal,
            "could not prepare Ctrl+C handling",
            "running a command that Ctrl+C can cancel",
        )
        .likely_cause(error.to_string())
    })
}

/// Runs `work` on the server until PostgreSQL answers. Ctrl+C asks it to cancel.
///
/// The answer decides the outcome, so a command that finished first is reported
/// as finished. When the request cannot be delivered, or a second Ctrl+C ends
/// the wait, nothing says that the command stopped, and neither does this. Once
/// a commit was sent, only its answer counts, and without one it is unknown.
///
/// `work` must be admitted through `cancellation`. `servers` is where to look for
/// what may still be running.
async fn cancel_on_ctrl_c<T>(
    err: &mut impl Write,
    cancellation: &crate::postgres::session::StatementCancellation,
    servers: &str,
    work: impl Future<Output = Result<T, Diagnostic>>,
) -> Result<T, Diagnostic> {
    let mut work = std::pin::pin!(work);
    // Before the command is sent, so that no Ctrl+C can end the client alone.
    let mut first = interrupts()?;
    tokio::select! {
        biased;
        answer = &mut work => return answer,
        _ = first.recv() => {}
    }

    let delivered = cancellation.request_cancel().await;
    // Presses made while the request was on its way asked for the same thing.
    let mut second = interrupts()?;
    let commit_sent = cancellation.is_commit_sent();
    if delivered.is_ok() {
        let _ = writeln!(
            err,
            "{} Press Ctrl+C again to stop waiting for PostgreSQL.",
            if commit_sent {
                "The commit was already sent, so it can no longer be cancelled."
            } else {
                "Cancellation requested."
            }
        );
    }
    let unconfirmed = async {
        if let Err(undelivered) = delivered {
            return undelivered;
        }
        second.recv().await;
        if commit_sent {
            return Diagnostic::new(
                DiagnosticKind::Connection,
                "PostgreSQL did not answer the commit, so whether it took effect is unknown",
                "waiting for the commit",
            )
            .next_action("check the destination before another attempt; nothing is retried");
        }
        Diagnostic::new(
            DiagnosticKind::Connection,
            "PostgreSQL did not confirm the cancellation, so the command may still be running",
            "waiting for the command to stop",
        )
        .next_action(format!(
            "check {servers} with ignatius activity, and stop it with pg_cancel_backend()"
        ))
    };
    tokio::select! {
        biased;
        answer = &mut work => answer,
        diagnostic = unconfirmed => Err(diagnostic),
    }
}

/// [`cancel_on_ctrl_c`] for a command whose `work` on `session` is one step.
async fn until_answered<T>(
    session: &crate::postgres::Session,
    err: &mut impl Write,
    work: impl Future<Output = Result<T, Diagnostic>>,
) -> Result<T, Diagnostic> {
    let cancellation = crate::postgres::session::StatementCancellation::new();
    let work = session.run_cancellable(&cancellation, work);
    cancel_on_ctrl_c(err, &cancellation, "the server", work).await
}

/// [`until_answered`] for the one `COPY` of an export.
///
/// It runs in a transaction of its own when
/// [`crate::postgres::Session::begin_statement`] says it needs one. It is sent
/// only once that transaction is open, and it has worked only once that has ended.
async fn copy_until_answered<T>(
    session: &crate::postgres::Session,
    err: &mut impl Write,
    read_only: bool,
    cancellation: &crate::postgres::session::StatementCancellation,
    copy: impl Future<Output = Result<T, Diagnostic>>,
) -> Result<T, Diagnostic> {
    cancel_on_ctrl_c(err, cancellation, "the server", async {
        let in_transaction = session
            .run_cancellable(cancellation, session.begin_statement(read_only))
            .await?;
        let copy = async {
            let copied = copy.await?;
            if in_transaction {
                session.commit_statement().await?;
            }
            Ok(copied)
        };
        session.run_cancellable(cancellation, copy).await
    })
    .await
}

/// How much of an export is held back before it is printed.
const PRINTED_AT_ONCE: usize = 64 * 1024;

/// An export on its way to standard output, printed as it arrives.
///
/// The end of it is held back until PostgreSQL has confirmed the whole, so a
/// result that is smaller than [`PRINTED_AT_ONCE`] is printed whole or not at all.
struct PrintedExport<'a, W> {
    out: &'a mut W,
    cancellation: &'a crate::postgres::session::StatementCancellation,
    held: Vec<u8>,
    /// Whether some of it is on standard output already.
    begun: bool,
    /// Whether something was left out because of Ctrl+C.
    cut: bool,
    /// Whether the reader, such as `head`, has all it wanted.
    reader_left: bool,
}

impl<'a, W: Write> PrintedExport<'a, W> {
    const fn new(
        out: &'a mut W,
        cancellation: &'a crate::postgres::session::StatementCancellation,
    ) -> Self {
        Self {
            out,
            cancellation,
            held: Vec::new(),
            begun: false,
            cut: false,
            reader_left: false,
        }
    }

    fn take(&mut self, chunk: &[u8]) -> Result<(), Diagnostic> {
        // The rest is still read: a query that also changes data must not be
        // undone because `head` closed the pipe.
        if self.reader_left {
            return Ok(());
        }
        // What was on its way when Ctrl+C was pressed is no longer wanted.
        if self.cancellation.is_cancelled() {
            self.cut = true;
            return Ok(());
        }
        self.held.extend_from_slice(chunk);
        if self.held.len() >= PRINTED_AT_ONCE {
            self.print()?;
        }
        Ok(())
    }

    fn print(&mut self) -> Result<(), Diagnostic> {
        if self.held.is_empty() {
            return Ok(());
        }
        self.begun = true;
        let written = self
            .out
            .write_all(&self.held)
            .and_then(|()| self.out.flush());
        self.held.clear();
        match written {
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
                self.reader_left = true;
                Ok(())
            }
            written => written.map_err(io_diagnostic),
        }
    }

    /// Prints the end of a confirmed export, or says what a failed one left.
    fn finish(mut self, copied: Result<(), Diagnostic>) -> Result<(), Diagnostic> {
        const PART: &str = "only part of the result was written to standard output";
        match copied {
            Ok(()) if self.cut => Err(Diagnostic::new(
                DiagnosticKind::Cancelled,
                if self.begun {
                    PART
                } else {
                    "nothing was written to standard output"
                },
                "writing output",
            )
            .likely_cause("Ctrl+C was pressed after PostgreSQL had finished the statement")
            .next_action("use --output to keep a result of this size in a file")),
            Ok(()) => self.print(),
            Err(mut diagnostic) => {
                if self.begun {
                    let next = diagnostic.next_action.take();
                    let next = next.map_or_else(String::new, |next| format!(". {next}"));
                    diagnostic =
                        diagnostic.next_action(format!("do not use the output: {PART}{next}"));
                }
                Err(diagnostic)
            }
        }
    }
}

/// The cloud identity providers this run understands, from configuration.
///
/// Built-ins are added by the registry; this is only what the file defined, and
/// each is validated here so that a definition which could not work is a
/// configuration error before a terminal is taken rather than a failure at the
/// moment somebody tries to connect.
pub(crate) fn auth_providers(
    config: &crate::config::schema::Config,
) -> Result<std::collections::BTreeMap<String, crate::connection::cloud::Provider>, Diagnostic> {
    let mut providers = std::collections::BTreeMap::new();
    for (name, defined) in &config.auth.providers {
        defined.validate(name)?;
        providers.insert(name.clone(), defined.to_provider(name));
    }
    Ok(providers)
}

/// Says on standard error which connection parameters have no effect, each once.
///
/// It writes to the process's own standard error, before anything connects, so
/// that no command can leave it out.
pub(crate) fn report_unapplied_parameters(target: &crate::connection::ConnectionTarget) {
    static SAID: std::sync::Mutex<std::collections::BTreeSet<String>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut said = SAID
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for name in target.unapplied() {
        if said.insert(name.to_owned()) {
            let _ = writeln!(
                std::io::stderr(),
                "Note: {}: parameter is not applied by this release",
                crate::query::sanitize_for_display(name)
            );
        }
    }
}

/// Gives a resolved target its cloud credential, from a synchronous caller.
///
/// The asynchronous paths call `cloud::authenticate` directly. This exists so
/// the command functions, which are ordinary synchronous code, go through the
/// same single place rather than each growing its own idea of when to fetch.
pub(crate) fn authenticate_target(
    target: crate::connection::ConnectionTarget,
    config: &crate::config::schema::Config,
) -> Result<crate::connection::ConnectionTarget, Diagnostic> {
    report_unapplied_parameters(&target);
    if target.auth.is_none() {
        return Ok(target);
    }
    let providers = auth_providers(config)?;
    runtime()?
        .block_on(crate::connection::cloud::authenticate(target, &providers))
        .map_err(|error| *error)
}

/// Output format for routine execution and profiling reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Default)]
pub enum CliRoutineFormat {
    /// Human-readable tabular summary.
    #[default]
    Table,
    /// Machine-readable structured JSON.
    Json,
}

/// Arguments for the run-routine command (`032-plpgsql-routine-runner-and-profiler`).
#[derive(Debug, Args, Clone)]
pub struct RunRoutineArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Routine name or qualified name (e.g. public.calculate_tax). Add the
    /// argument types to pick an overload (e.g. 'public.calculate_tax(numeric)').
    pub routine: Option<String>,
    /// Argument values in key=value or positional format.
    #[arg(short = 'a', long = "param", value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    /// Execute inside an automatic rollback savepoint (enabled by default).
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    pub rollback: bool,
    /// Output representation format: table (default) or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliRoutineFormat::Table)]
    pub format: CliRoutineFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite existing output file.
    #[arg(long)]
    pub force: bool,
    /// Explicit confirmation required for non-rollback execution against production.
    #[arg(long)]
    pub confirm_production: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Arguments for the profile-routine command (`032-plpgsql-routine-runner-and-profiler`).
#[derive(Debug, Args, Clone)]
pub struct ProfileRoutineArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Routine name or qualified name (e.g. public.calculate_tax). Add the
    /// argument types to pick an overload (e.g. 'public.calculate_tax(numeric)').
    pub routine: Option<String>,
    /// Argument values for the sample call, in key=value or positional format.
    #[arg(short = 'a', long = "param", value_name = "KEY=VALUE")]
    pub params: Vec<String>,
    /// Output representation format: table (default) or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliRoutineFormat::Table)]
    pub format: CliRoutineFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite existing output file.
    #[arg(long)]
    pub force: bool,
    /// Explicit confirmation required to run the live sample call against a production target.
    #[arg(long)]
    pub confirm_production: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Reads a typed `name` or `schema.name`, refusing a malformed one before any
/// connection is made.
fn parse_typed_object_name(
    raw: &str,
    operation: &'static str,
) -> Result<(Option<String>, String), Diagnostic> {
    crate::query::identifiers::parse_object_name(raw).map_err(|error| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("cannot read the name {raw}: {error}"),
            operation,
        )
        .next_action(
            "pass name or schema.name, and quote a part that contains a dot, for example '\"my.schema\".orders'",
        )
    })
}

/// Reads a typed routine name or signature, refusing a malformed one before any
/// connection is made.
fn parse_typed_routine(
    raw: &str,
    operation: &'static str,
) -> Result<Vec<crate::query::identifiers::RoutineReading>, Diagnostic> {
    crate::query::identifiers::parse_routine_name(raw, "public").map_err(|error| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("cannot read the name {raw}: {error}"),
            operation,
        )
        .next_action(
            "pass name, schema.name or a signature such as 'public.f(integer, text)', and quote a part that contains a dot, for example '\"my.schema\".f'",
        )
    })
}

/// Reads every `--param` into the value it gives, by name or by position.
///
/// Two values for one name or position are refused, because only one of them
/// could reach the routine.
fn parse_cli_routine_args(
    param_entries: &[String],
    operation: &'static str,
) -> Result<std::collections::BTreeMap<String, crate::routine::RoutineArgument>, Diagnostic> {
    let mut args = std::collections::BTreeMap::new();
    for (idx, entry) in param_entries.iter().enumerate() {
        let (key, value) = match entry.split_once('=') {
            Some((name, value)) => (parse_cli_parameter_name(name), value),
            None => (crate::routine::argument_key(idx), entry.as_str()),
        };
        let shown = crate::routine::describe_argument_key(&key);
        if args.insert(key, parse_cli_routine_value(value)).is_some() {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("the routine was not called: {shown} is given twice"),
                operation,
            )
            .next_action("give each parameter one value"));
        }
    }
    Ok(args)
}

/// Reads the name in `--param name=value`. In double quotes it is a quoted
/// identifier, as in SQL, and anything else is the name itself.
fn parse_cli_parameter_name(raw: &str) -> String {
    let name = raw.trim();
    match crate::query::identifiers::parse_object_name(name) {
        Ok((None, unquoted)) if name.starts_with('"') => unquoted,
        _ => name.to_owned(),
    }
}

/// Reads one `--param` value: `null` in any case is SQL `NULL`, and a value
/// that is one whole SQL string literal stands for its contents. Anything else
/// is the text itself, so nothing in it can run as SQL.
fn parse_cli_routine_value(raw: &str) -> crate::routine::RoutineArgument {
    use crate::routine::RoutineArgument;

    let value = raw.trim();
    if value.eq_ignore_ascii_case("null") {
        return RoutineArgument::Null;
    }
    let unquoted = value
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .map(|inner| inner.split("''").collect::<Vec<_>>())
        .filter(|parts| parts.iter().all(|part| !part.contains('\'')))
        .map(|parts| parts.join("'"));
    RoutineArgument::Text(unquoted.unwrap_or_else(|| value.to_owned()))
}

/// The statement limit for a command that runs the user's own work, for as long
/// as that takes: maintenance, a migration, an import, a query of theirs.
///
/// It applies when the target names no `statement_timeout`, as it does in the
/// workbench. Zero, the default, sets nothing, so the server's own limit holds.
fn configured_statement_timeout(config: &config::Config) -> std::time::Duration {
    std::time::Duration::from_millis(config.query.statement_timeout_ms)
}

/// The statement limit for a command that only reads the catalogue, statistics
/// or its own ledger, as the object tree does.
///
/// Such a read is quick unless it waits for a lock, and then it should fail and
/// not hang. `[query]` is for the user's own SQL, so it has no say here.
fn catalogue_statement_timeout(_: &config::Config) -> std::time::Duration {
    crate::connection::target::DEFAULT_OBJECT_TREE_STATEMENT_TIMEOUT
}

/// What a command connects for. It decides the statement limit, and what happens
/// when a proxy cannot keep the session read-only.
#[derive(Debug, Clone, Copy)]
enum ConnectFor {
    /// The user's own SQL or data: [`configured_statement_timeout`], and a refusal
    /// if read-only was asked for and cannot be kept.
    OwnWork,
    /// Reading the catalogue, statistics or a ledger, or SQL that runs in a
    /// read-only transaction of its own: [`catalogue_statement_timeout`], and
    /// read-only on the session adds nothing.
    Reading,
}

impl ConnectFor {
    async fn connect(
        self,
        target: &crate::connection::ConnectionTarget,
        config: &config::Config,
    ) -> Result<crate::postgres::Session, Diagnostic> {
        use crate::postgres::session::{connect_reported, connect_to_read};

        match self {
            Self::OwnWork => connect_reported(target, configured_statement_timeout(config)).await,
            Self::Reading => connect_to_read(target, catalogue_statement_timeout(config)).await,
        }
        .value
    }
}

fn run_routine_command(
    args: &RunRoutineArgs,
    paths: &Paths,
    presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let routine_raw = match args
        .routine
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(r) => r,
        None => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a routine name is required",
                "running routine with ignatius run-routine",
            )
            .next_action("pass a routine name, e.g. ignatius run-routine calculate_tax"));
        }
    };
    let readings = parse_typed_routine(routine_raw, "executing routine with ignatius run-routine")?;

    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing routine with ignatius run-routine",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    if !args.rollback && target.environment.is_production() && !args.confirm_production {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "refusing non-rollback routine execution against a production database without confirmation",
            "executing routine without rollback",
        )
        .likely_cause("target is flagged as production and non-rollback execution can mutate data")
        .next_action("pass --confirm-production or keep rollback enabled"));
    }

    let parsed_args = parse_cli_routine_args(
        &args.params,
        "reading the arguments of ignatius run-routine",
    )?;
    require_writable_report(
        args.output.as_deref(),
        "executing routine with ignatius run-routine",
    )?;

    let rt = runtime()?;
    let session = rt.block_on(crate::postgres::session::connect(
        &target,
        configured_statement_timeout(&loaded.config),
    ))?;

    let call = crate::routine::RoutineCall {
        routine: rt.block_on(session.find_routine(&readings))?,
        options: crate::routine::RoutineExecutionOptions {
            args: parsed_args,
            rollback_savepoint: args.rollback,
            timeout_ms: None,
        },
    };
    let cancellation = crate::postgres::session::StatementCancellation::new();
    let called = rt.block_on(cancel_on_ctrl_c(
        err,
        &cancellation,
        "the server",
        session.call_routine(&call, &cancellation),
    ));
    let result = match called {
        Ok(result) => result,
        Err(failed) => {
            // The error is the outcome, whether or not this can be written.
            let _ = write_missing_notices(err, &session);
            return Err(failed);
        }
    };

    let rendered = match args.format {
        CliRoutineFormat::Table => crate::routine::render_routine_result_table(&result),
        CliRoutineFormat::Json => crate::routine::render_routine_result_json(&result),
    };

    if let Some(ref dest) = args.output {
        let done = (!args.rollback).then_some("the routine ran and was not rolled back");
        write_checked_report(dest, &rendered, done)?;
        writeln!(err, "Routine results written to {}", dest.display()).map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }
    write_missing_notices(err, &session)?;

    if presentation.verbose {
        writeln!(
            err,
            "Executed in {:.2}ms (rollback: {})",
            result.elapsed_ms, result.rolled_back
        )
        .map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

fn check_profile_routine_production_guard(
    target: &crate::connection::ConnectionTarget,
    confirm_production: bool,
) -> Result<(), Diagnostic> {
    if target.environment.is_production() && !confirm_production {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "refusing to profile a routine against a production target without confirmation",
            "profiling routine with ignatius profile-routine",
        )
        .likely_cause(
            "the target is classified as production, and profiling executes a live sample call \
             that can acquire locks or advance sequences even when rolled back",
        )
        .next_action(
            "pass --confirm-production if running the sample call on production is intentional",
        )
        .technical("Environment", target.environment.label()));
    }
    Ok(())
}

fn profile_routine_command(
    args: &ProfileRoutineArgs,
    paths: &Paths,
    presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let routine_raw = match args
        .routine
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(r) => r,
        None => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a routine name is required",
                "profiling routine with ignatius profile-routine",
            )
            .next_action("pass a routine name, e.g. ignatius profile-routine calculate_tax"));
        }
    };
    let readings = parse_typed_routine(
        routine_raw,
        "profiling routine with ignatius profile-routine",
    )?;
    let sample_args = parse_cli_routine_args(
        &args.params,
        "reading the arguments of ignatius profile-routine",
    )?;

    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "profiling routine with ignatius profile-routine",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    require_writable_report(
        args.output.as_deref(),
        "profiling routine with ignatius profile-routine",
    )?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    check_profile_routine_production_guard(&target, args.confirm_production)?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt.block_on(crate::postgres::session::connect(
        &target,
        std::time::Duration::from_secs(30),
    ))?;

    let routine = rt.block_on(session.find_routine(&readings))?;
    let report = rt.block_on(session.profile_routine(&routine, &sample_args))?;

    let rendered = match args.format {
        CliRoutineFormat::Table => crate::routine::render_routine_profile_table(&report),
        CliRoutineFormat::Json => crate::routine::render_routine_profile_json(&report),
    };

    if let Some(ref dest) = args.output {
        std::fs::write(dest, &rendered).map_err(io_diagnostic)?;
        writeln!(err, "Routine profile written to {}", dest.display()).map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }
    write_missing_notices(err, &session)?;

    if presentation.verbose {
        let sample = match (&report.sample_call_skipped, report.elapsed_ms) {
            (Some(reason), _) => format!("the sample call was not made: {reason}"),
            (None, Some(ms)) => format!("the sample call took {ms:.2}ms"),
            (None, None) => "the sample call failed".to_owned(),
        };
        writeln!(err, "Profiled {} findings; {sample}", report.findings.len())
            .map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Output stream format for pub/sub event stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Default)]
pub enum CliStreamFormat {
    /// Human-readable aligned table.
    #[default]
    Table,
    /// Line-delimited JSON.
    Jsonl,
    /// Plain payload string only.
    Plain,
}

/// Arguments for the listen command (`033-listen-notify-and-maintenance-ops`).
#[derive(Debug, Args, Clone)]
pub struct ListenArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Pub/Sub channel topic to listen on.
    pub channel: Option<String>,
    /// Seconds to listen for incoming notifications before exiting (default: 10s).
    #[arg(short = 't', long, default_value_t = 10)]
    pub timeout: u64,
    /// Output representation format: table (default), jsonl, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliStreamFormat::Table)]
    pub format: CliStreamFormat,
    /// Destination file to write captured notification stream.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite existing output file.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Arguments for the notify command (`033-listen-notify-and-maintenance-ops`).
#[derive(Debug, Args, Clone)]
pub struct NotifyArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Pub/Sub channel topic to dispatch message to.
    pub channel: Option<String>,
    /// Notification payload string (text or JSON).
    pub payload: Option<String>,
    /// Allow the notification when the target is classified as production.
    ///
    /// What listens decides what it does, so without this a production target
    /// refuses it, as `query` refuses a typed NOTIFY.
    #[arg(long)]
    pub allow_write: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Maintenance subcommands for `ignatius maintain`.
#[derive(Debug, Subcommand, Clone)]
pub enum MaintainAction {
    /// Garbage-collect dead tuples and optimize table storage (VACUUM).
    Vacuum {
        /// Relation/table to vacuum (or omit for entire database).
        #[arg(value_name = "TABLE")]
        table: Option<String>,
        /// Reclaim maximum space by rewriting relation on disk (requires exclusive lock).
        #[arg(long)]
        full: bool,
        /// Freeze tuple transaction IDs.
        #[arg(long)]
        freeze: bool,
        /// Print progress details and dead tuple statistics.
        #[arg(long)]
        verbose: bool,
        /// Update optimizer statistics during vacuum.
        #[arg(long)]
        analyze: bool,
    },
    /// Collect optimizer query statistics on tables (ANALYZE).
    Analyze {
        /// Relation/table to analyze (or omit for entire database).
        #[arg(value_name = "TABLE")]
        table: Option<String>,
        /// Print progress details.
        #[arg(long)]
        verbose: bool,
    },
    /// Rebuild indexes to eliminate bloat and fragmentation (REINDEX).
    Reindex {
        /// Relation/table or index to reindex.
        #[arg(value_name = "TARGET")]
        target: Option<String>,
        /// Build the index concurrently without blocking writes.
        #[arg(long)]
        concurrently: bool,
        /// Reindex an entire schema.
        #[arg(long)]
        schema: bool,
        /// Reindex the entire database.
        #[arg(long)]
        database: bool,
    },
    /// Inspect active maintenance operations from pg_stat_progress_*.
    Progress,
}

/// Arguments for the maintain command (`033-listen-notify-and-maintenance-ops`).
#[derive(Debug, Args, Clone)]
pub struct MaintainArgs {
    /// The maintenance command to run.
    #[command(subcommand)]
    pub action: MaintainAction,
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Output representation format: table (default) or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliRoutineFormat::Table)]
    pub format: CliRoutineFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite existing output file.
    #[arg(long)]
    pub force: bool,
    /// Explicit confirmation required for maintenance on production targets.
    #[arg(long)]
    pub confirm_production: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// How many notifications `listen` holds for a reader that is slower than the
/// sender. A payload is under 8000 bytes, so this is at most 80 MB.
const LISTEN_BACKLOG: usize = 10_000;

/// Where `listen` writes each notification as it arrives.
struct NotificationSink<'a> {
    format: CliStreamFormat,
    file: Option<(&'a Path, std::fs::File)>,
    written: u64,
    dropped: u64,
}

impl<'a> NotificationSink<'a> {
    fn open(args: &'a ListenArgs) -> Result<Self, Diagnostic> {
        let file = args.output.as_deref().map(|path| {
            let mut options = std::fs::OpenOptions::new();
            options.write(true);
            if args.force {
                options.create(true).truncate(true);
            } else {
                options.create_new(true);
            }
            let file = options.open(path).map_err(|error| {
                Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("could not open {}: {error}", path.display()),
                    "capturing notification stream with ignatius listen",
                )
                .next_action("choose a path in an existing folder that you can write to")
            })?;
            Ok::<_, Diagnostic>((path, file))
        });
        Ok(Self {
            format: args.format,
            file: file.transpose()?,
            written: 0,
            dropped: 0,
        })
    }

    /// Writes what was taken and shows it at once. `false` means that the reader,
    /// such as `head`, has all it wanted.
    fn write(
        &mut self,
        taken: crate::ops::TakenNotifications,
        out: &mut impl Write,
        err: &mut impl Write,
    ) -> Result<bool, Diagnostic> {
        if taken.dropped > 0 {
            self.dropped = self.dropped.saturating_add(taken.dropped);
            let _ = writeln!(
                err,
                "Warning: {} notification(s) were dropped after the first {}, because they \
                 arrived faster than they were written.",
                taken.dropped, self.written
            );
        }
        if taken.events.is_empty() {
            return Ok(true);
        }
        let rendered = match self.format {
            CliStreamFormat::Table if self.written == 0 => {
                crate::ops::render_notifications_table(&taken.events)
            }
            CliStreamFormat::Table => crate::ops::render_notification_rows(&taken.events),
            CliStreamFormat::Jsonl => crate::ops::render_notifications_jsonl(&taken.events),
            CliStreamFormat::Plain => {
                // Exact in a file or a pipe. A terminal would obey control
                // characters in it.
                let shown = self.file.is_none() && std::io::stdout().is_terminal();
                let mut lines = String::new();
                for event in &taken.events {
                    if shown {
                        lines.push_str(&crate::query::sanitize_for_display(&event.payload));
                    } else {
                        lines.push_str(&event.payload);
                    }
                    lines.push('\n');
                }
                lines
            }
        };
        let open = self.put(&rendered, out)?;
        self.written += taken.events.len() as u64;
        Ok(open)
    }

    fn put(&mut self, text: &str, out: &mut impl Write) -> Result<bool, Diagnostic> {
        if let Some((path, file)) = &mut self.file {
            file.write_all(text.as_bytes()).map_err(|error| {
                Diagnostic::new(
                    DiagnosticKind::ExportInterrupted,
                    format!("could not write to {}: {error}", path.display()),
                    "capturing notification stream with ignatius listen",
                )
                .next_action(format!(
                    "the file holds the first {} notification(s); what came after them is lost",
                    self.written
                ))
            })?;
            return Ok(true);
        }
        match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(false),
            written => written.map(|()| true).map_err(io_diagnostic),
        }
    }

    /// Says that nothing came, and for a file how much it holds.
    fn finish(&mut self, out: &mut impl Write, err: &mut impl Write) -> Result<(), Diagnostic> {
        if self.written == 0 && matches!(self.format, CliStreamFormat::Table) {
            self.put(crate::ops::NO_NOTIFICATIONS, out)?;
        }
        if let Some((path, _)) = &self.file {
            writeln!(
                err,
                "Captured {} notifications to {}",
                self.written,
                path.display()
            )
            .map_err(io_diagnostic)?;
        }
        Ok(())
    }
}

fn run_listen(
    args: &ListenArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let channel = match args.channel.as_deref() {
        Some(ch) if !ch.trim().is_empty() => ch.trim(),
        _ => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a pub/sub channel name is required",
                "listening on pub/sub channel",
            )
            .likely_cause("ignatius listen expects [TARGET] [CHANNEL]")
            .next_action("provide channel name: ignatius listen [TARGET] <CHANNEL>"));
        }
    };

    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "capturing notification stream with ignatius listen",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    require_writable_report(
        args.output.as_deref(),
        "capturing notification stream with ignatius listen",
    )?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let (mut sink, interrupted, answered) = runtime()?.block_on(async {
        let session =
            crate::postgres::session::connect(&target, std::time::Duration::from_secs(30)).await?;
        session.keep_notifications(LISTEN_BACKLOG);
        session.listen_channel(channel).await?;
        // Only now, so that a refused login leaves an earlier file as it was. A
        // pipe without a reader waits here, where Ctrl+C still ends the client.
        let mut sink = NotificationSink::open(args)?;
        // From here on, Ctrl+C must not throw away what has arrived.
        let mut ctrl_c = interrupts()?;
        writeln!(
            err,
            "Listening on channel \"{}\" (timeout: {}s)...",
            crate::query::sanitize_for_display(channel),
            args.timeout
        )
        .map_err(io_diagnostic)?;

        let mut timeout = std::pin::pin!(tokio::time::sleep(std::time::Duration::from_secs(
            args.timeout
        )));
        let interrupted = loop {
            if !sink.write(session.take_notifications(), out, err)? {
                return Ok((sink, false, true));
            }
            if session.is_closed() {
                break false;
            }
            tokio::select! {
                // First, so that a busy channel cannot outlast them.
                biased;
                _ = ctrl_c.recv() => break true,
                () = &mut timeout => break false,
                () = session.notification_arrived() => {}
            }
        };

        // Listening again changes nothing on the server. PostgreSQL sends what
        // is waiting before it answers, and an answer is the only proof that the
        // connection worked until now: a network can fail without closing it.
        let answered = tokio::select! {
            biased;
            answer = tokio::time::timeout(target.connect_timeout, session.listen_channel(channel)) => {
                matches!(answer, Ok(Ok(())))
            }
            _ = ctrl_c.recv() => false,
        };
        sink.write(session.take_notifications(), out, err)?;
        Ok::<_, Diagnostic>((sink, interrupted, answered))
    })?;
    sink.finish(out, err)?;

    if !answered {
        return Err(Diagnostic::new(
            DiagnosticKind::Connection,
            "the connection was lost while listening, so notifications may be missing",
            format!("listening on channel \"{channel}\""),
        )
        .likely_cause("the server, a proxy or the network ended the session or stopped answering")
        .next_action(
            "run it again to go on listening; PostgreSQL does not repeat what was sent meanwhile",
        ));
    }
    if sink.dropped > 0 {
        return Err(Diagnostic::new(
            DiagnosticKind::ExportInterrupted,
            format!(
                "{} notification(s) are missing, because they arrived faster than they were written",
                sink.dropped
            ),
            format!("listening on channel \"{channel}\""),
        )
        .likely_cause("the program that reads the output is slow, or stopped reading for a while")
        .next_action("write to a file with --output, and read that"));
    }
    if interrupted {
        writeln!(err, "Stopped by Ctrl+C before the timeout.").map_err(io_diagnostic)?;
        return Ok(ExitCode::Cancelled);
    }
    Ok(ExitCode::Success)
}

fn run_notify(
    args: &NotifyArgs,
    paths: &Paths,
    out: &mut impl Write,
    _err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let channel = match args.channel.as_deref() {
        Some(ch) if !ch.trim().is_empty() => ch.trim(),
        _ => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a pub/sub channel name is required",
                "dispatching notification with ignatius notify",
            )
            .likely_cause("ignatius notify expects [TARGET] [CHANNEL] [PAYLOAD]")
            .next_action("pass a channel name, e.g. ignatius notify order_events '{\"id\": 1}'"));
        }
    };

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let sql = crate::ops::build_notify_sql(channel, args.payload.as_deref());
    refuse_production_write(&target, args.allow_write, &[&sql])?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt.block_on(crate::postgres::session::connect(
        &target,
        std::time::Duration::from_secs(30),
    ))?;

    rt.block_on(session.notify_channel(channel, args.payload.as_deref()))?;
    writeln!(
        out,
        "Dispatched notification to channel \"{}\"",
        crate::query::sanitize_for_display(channel)
    )
    .map_err(io_diagnostic)?;

    Ok(ExitCode::Success)
}

async fn maintain_until_answered(
    session: &crate::postgres::Session,
    options: &crate::ops::MaintenanceOptions,
    err: &mut impl Write,
) -> Result<crate::ops::MaintenanceResult, Diagnostic> {
    let cancellation = crate::postgres::session::StatementCancellation::new();
    let work = session.execute_maintenance_cancellable(options, &cancellation);
    let result = cancel_on_ctrl_c(err, &cancellation, "the server", work).await?;
    write_missing_notices(err, session)?;
    Ok(result)
}

/// Shows the notices of the call that just ended which its result does not hold,
/// as after an error, and says how many the client did not keep.
fn write_missing_notices(
    err: &mut impl Write,
    session: &crate::postgres::Session,
) -> Result<(), Diagnostic> {
    match session.take_connection_notice_report() {
        Some(report) => {
            write_server_notices(err, &report.unattributed).map_err(io_diagnostic)?;
            write_notice_counts(err, report.counts).map_err(io_diagnostic)
        }
        None => Ok(()),
    }
}

/// Refuses to show generated SQL that would control the terminal.
///
/// The names and texts in it come from the server. Escaping them would change
/// what the SQL does, so it is exact in a file or a pipe and not shown at all on
/// a terminal.
fn refuse_unprintable_sql(sql: &str, doing: &str) -> Result<(), Diagnostic> {
    if !std::io::stdout().is_terminal() {
        return Ok(());
    }
    let Some((number, line)) = crate::query::value::first_unprintable_line(sql) else {
        return Ok(());
    };
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        "refusing to show this on a terminal: it holds hidden control characters",
        doing,
    )
    .likely_cause(format!(
        "a name or text in the database holds them, first on line {number}: {}",
        line.trim()
    ))
    .next_action("send it to a file with `>` or pipe it to a program. It is exact there"))
}

/// Writes what PostgreSQL reported during maintenance, escaped.
///
/// A verbose report names tables and runs over several lines, so those lines are
/// kept and marked rather than joined.
fn write_maintenance_notices(err: &mut impl Write, notices: &[String]) -> Result<(), Diagnostic> {
    for notice in notices {
        writeln!(
            err,
            "{}",
            crate::query::value::sanitize_lines_for_display(notice, "  | ")
        )
        .map_err(io_diagnostic)?;
    }
    Ok(())
}

/// Writes the warnings and then how it ended. A table that PostgreSQL skipped is
/// a failure, because the command did not do what was asked.
fn write_maintenance_outcome(
    out: &mut impl Write,
    err: &mut impl Write,
    result: &crate::ops::MaintenanceResult,
) -> Result<(), Diagnostic> {
    write_maintenance_notices(err, &result.notices)?;
    if !result.success {
        return Err(Diagnostic::new(
            DiagnosticKind::Query,
            result.message.clone(),
            "executing maintenance command",
        )
        .next_action(
            "name a table, not a view, and connect as its owner or as a role that may maintain it",
        ));
    }
    writeln!(out, "{}", result.message).map_err(io_diagnostic)
}

fn check_maintenance_guards(
    target: &crate::connection::ConnectionTarget,
    action: &MaintainAction,
    confirm_production: bool,
) -> Result<(), Diagnostic> {
    let kind = match action {
        MaintainAction::Progress => return Ok(()),
        MaintainAction::Vacuum {
            full,
            freeze,
            verbose,
            analyze,
            ..
        } => crate::ops::MaintenanceKind::Vacuum {
            full: *full,
            freeze: *freeze,
            verbose: *verbose,
            analyze: *analyze,
        },
        MaintainAction::Analyze { verbose, .. } => {
            crate::ops::MaintenanceKind::Analyze { verbose: *verbose }
        }
        MaintainAction::Reindex {
            concurrently,
            schema,
            database,
            ..
        } => {
            let scope = if *database {
                crate::ops::ReindexScope::Database
            } else if *schema {
                crate::ops::ReindexScope::Schema
            } else {
                crate::ops::ReindexScope::Table
            };
            crate::ops::MaintenanceKind::Reindex {
                concurrently: *concurrently,
                scope,
            }
        }
    };

    if target.read_only {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing {} when read-only was asked for",
                kind.display_name()
            ),
            "executing maintenance command",
        )
        .likely_cause(
            "PostgreSQL executes VACUUM, ANALYZE, REINDEX, and CLUSTER even when \
             default_transaction_read_only = on, so the server would not refuse it",
        )
        .next_action(
            "leave out --read-only, or use a profile without read-only, if maintenance is intended",
        ));
    }

    if target.environment.is_production()
        && kind.needs_production_confirmation()
        && !confirm_production
    {
        return match kind {
            crate::ops::MaintenanceKind::Vacuum { .. } => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "refusing VACUUM FULL against production database without confirmation",
                "executing maintenance command",
            )
            .likely_cause(
                "VACUUM FULL acquires AccessExclusiveLock, blocking concurrent reads and writes",
            )
            .next_action("pass --confirm-production to confirm table-locking maintenance")),
            crate::ops::MaintenanceKind::Reindex { .. } => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "refusing non-concurrent REINDEX against production database without confirmation",
                "executing maintenance command",
            )
            .likely_cause("REINDEX without CONCURRENTLY locks out concurrent reads and writes")
            .next_action("pass --concurrently or --confirm-production")),
            _ => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "refusing {} against production database without confirmation",
                    kind.display_name()
                ),
                "executing maintenance command",
            )
            .likely_cause("it acquires AccessExclusiveLock, blocking concurrent reads and writes")
            .next_action("pass --confirm-production to confirm table-locking maintenance")),
        };
    }

    Ok(())
}

fn run_maintain(
    args: &MaintainArgs,
    paths: &Paths,
    presentation: &Presentation,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing maintenance command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    if !matches!(args.action, MaintainAction::Progress)
        && (args.output.is_some() || args.format != CliRoutineFormat::Table)
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "--output and --format json work only with `maintain progress`",
            "executing maintenance command",
        )
        .likely_cause("vacuum, analyze and reindex print one line and have no report")
        .next_action("leave the option out; nothing was run"));
    }
    require_writable_report(args.output.as_deref(), "executing maintenance command")?;

    let relation = match &args.action {
        MaintainAction::Vacuum { table, .. } | MaintainAction::Analyze { table, .. } => {
            table.as_deref()
        }
        MaintainAction::Reindex {
            target,
            schema: false,
            database: false,
            ..
        } => target.as_deref(),
        MaintainAction::Reindex { .. } | MaintainAction::Progress => None,
    };
    if let Some(relation) = relation {
        parse_typed_object_name(relation, "executing maintenance command")?;
    }

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    check_maintenance_guards(&target, &args.action, args.confirm_production)?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt.block_on(crate::postgres::session::connect(
        &target,
        configured_statement_timeout(&loaded.config),
    ))?;

    match &args.action {
        MaintainAction::Progress => {
            let progress = rt.block_on(session.query_maintenance_progress())?;
            let rendered = match args.format {
                CliRoutineFormat::Table => crate::ops::render_maintenance_progress_table(&progress),
                CliRoutineFormat::Json => crate::ops::render_maintenance_progress_json(&progress),
            };

            if let Some(ref dest) = args.output {
                std::fs::write(dest, &rendered).map_err(io_diagnostic)?;
                writeln!(err, "Progress report written to {}", dest.display())
                    .map_err(io_diagnostic)?;
            } else {
                write!(out, "{rendered}").map_err(io_diagnostic)?;
            }
        }
        MaintainAction::Vacuum {
            table,
            full,
            freeze,
            verbose,
            analyze,
        } => {
            let kind = crate::ops::MaintenanceKind::Vacuum {
                full: *full,
                freeze: *freeze,
                verbose: *verbose,
                analyze: *analyze,
            };
            let opts = crate::ops::MaintenanceOptions {
                kind,
                target: table.clone(),
                confirm_production: args.confirm_production,
            };

            let res = rt.block_on(maintain_until_answered(&session, &opts, err))?;
            write_maintenance_outcome(out, err, &res)?;
            if presentation.verbose {
                writeln!(
                    err,
                    "Executed: {}",
                    crate::query::sanitize_for_display(&res.executed_sql)
                )
                .map_err(io_diagnostic)?;
            }
        }
        MaintainAction::Analyze { table, verbose } => {
            let kind = crate::ops::MaintenanceKind::Analyze { verbose: *verbose };
            let opts = crate::ops::MaintenanceOptions {
                kind,
                target: table.clone(),
                confirm_production: args.confirm_production,
            };

            let res = rt.block_on(maintain_until_answered(&session, &opts, err))?;
            write_maintenance_outcome(out, err, &res)?;
        }
        MaintainAction::Reindex {
            target: reindex_target,
            concurrently,
            schema,
            database,
        } => {
            let scope = if *database {
                crate::ops::ReindexScope::Database
            } else if *schema {
                crate::ops::ReindexScope::Schema
            } else {
                crate::ops::ReindexScope::Table
            };

            let kind = crate::ops::MaintenanceKind::Reindex {
                concurrently: *concurrently,
                scope,
            };
            let opts = crate::ops::MaintenanceOptions {
                kind,
                target: reindex_target.clone(),
                confirm_production: args.confirm_production,
            };

            let res = rt.block_on(maintain_until_answered(&session, &opts, err))?;
            write_maintenance_outcome(out, err, &res)?;
        }
    }

    Ok(ExitCode::Success)
}

fn io_diagnostic(err: std::io::Error) -> Diagnostic {
    Diagnostic::new(DiagnosticKind::Internal, err.to_string(), "writing output")
        .next_action("check the output stream and available space")
}

/// Refuses a report path that cannot be written, before the command connects or
/// changes anything. A new file is created and removed again.
fn require_writable_report(path: Option<&Path>, operation: &str) -> Result<(), Diagnostic> {
    let Some(path) = path else {
        return Ok(());
    };
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    let checked = if path.is_file() || path.is_dir() {
        options.open(path).map(drop)
    } else if path.exists() {
        // Opening a pipe and closing it again would end its reader.
        Ok(())
    } else {
        options
            .create_new(true)
            .open(path)
            .map(drop)
            .and_then(|()| std::fs::remove_file(path))
    };
    checked.map_err(|error| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "nothing was run, because the command cannot write to {}: {error}",
                path.display()
            ),
            operation,
        )
        .next_action("choose a path in an existing folder that you can write to")
    })
}

/// Writes a report whose path was checked before. `done` says what the command
/// has already changed, so a failure here is not taken for a failure of that.
fn write_checked_report(path: &Path, contents: &str, done: Option<&str>) -> Result<(), Diagnostic> {
    std::fs::write(path, contents).map_err(|error| match done {
        None => io_diagnostic(error),
        Some(done) => Diagnostic::new(
            DiagnosticKind::ExportInterrupted,
            format!(
                "{done}, but its report could not be written to {}: {error}",
                path.display()
            ),
            "writing output",
        )
        .next_action("do not run the command again for the report alone"),
    })
}

/// Writes a generated report through an exclusive sibling temp and a rename.
fn write_report_atomic(path: &Path, contents: &str) -> Result<(), Diagnostic> {
    use std::io::Write as _;

    crate::query::export::check_replaceable(path)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("report");
    let temporary = path.with_file_name(format!(".{file_name}.tmp.{}.{nonce}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    let mut file = options.open(&temporary).map_err(io_diagnostic)?;
    if let Err(error) = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
    {
        let _ = std::fs::remove_file(&temporary);
        return Err(io_diagnostic(error));
    }
    drop(file);
    // This replaces an earlier report, on Windows too.
    if let Err(error) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(io_diagnostic(error));
    }
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(directory) = std::fs::File::open(parent)
    {
        let _ = directory.sync_all();
    }
    Ok(())
}

/// Output representation format for query performance profiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliPerformanceFormat {
    /// Aligned tabular overview with statistics capsules.
    #[default]
    Table,
    /// Structured JSON snapshot document.
    Json,
    /// Plain tab-delimited text.
    Plain,
}

/// Arguments for the `profile-queries` command.
#[derive(Debug, Args, Clone)]
pub struct ProfileQueriesArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Metric to rank queries by (mean, total, calls, hit-ratio, io, rows).
    #[arg(short = 's', long, value_name = "METRIC", default_value = "total")]
    pub sort: String,
    /// Maximum number of statements to return (1..200).
    #[arg(short = 'l', long, value_name = "LIMIT", default_value_t = crate::perf::DEFAULT_PERFORMANCE_LIMIT)]
    pub limit: usize,
    /// Minimum execution calls required to include a statement.
    #[arg(long, value_name = "COUNT", default_value_t = 0)]
    pub min_calls: u64,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliPerformanceFormat::Table)]
    pub format: CliPerformanceFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite existing output file.
    #[arg(long)]
    pub force: bool,
    /// Reset execution statistics in pg_stat_statements (SELECT pg_stat_statements_reset()).
    #[arg(long)]
    pub reset: bool,
    /// Allow --reset when the target is classified as production.
    #[arg(long)]
    pub allow_write: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Refuses a reset of the query statistics where the caller asked for nothing to
/// change, or did not say that production may change.
fn check_statistics_reset(
    target: &crate::connection::ConnectionTarget,
    allow_write: bool,
) -> Result<(), Diagnostic> {
    let refusal = |headline: &str| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            headline,
            "resetting query statistics",
        )
    };
    if target.read_only {
        return Err(refusal("refusing to reset query statistics when read-only was asked for")
            .likely_cause("PostgreSQL runs the reset in a read-only session too, so it would not refuse it")
            .next_action("leave out --read-only, or use a profile without read-only, if the reset is intended"));
    }
    if target.environment.is_production() && !allow_write {
        return Err(refusal("refusing to reset query statistics on a production target")
            .likely_cause("the target is classified as production, and the reset discards the statistics of every query")
            .next_action("pass --allow-write if that is what you meant"));
    }
    Ok(())
}

fn run_profile_queries(
    args: &ProfileQueriesArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing profile-queries command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    require_writable_report(args.output.as_deref(), "executing profile-queries command")?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    if args.reset {
        check_statistics_reset(&target, args.allow_write)?;
    }
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt.block_on(crate::postgres::session::connect(
        &target,
        std::time::Duration::from_secs(30),
    ))?;

    if args.reset {
        rt.block_on(session.reset_performance_stats())?;
        writeln!(
            out,
            "Reset pg_stat_statements query execution statistics successfully."
        )
        .map_err(io_diagnostic)?;
        return Ok(ExitCode::Success);
    }

    let sort_order =
        crate::perf::PerformanceSortOrder::from_str_loose(&args.sort).ok_or_else(|| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                format!("unrecognized sort metric '{}'", args.sort),
                "executing profile-queries command",
            )
            .likely_cause(format!(
                "accepted sort metrics are: {}",
                crate::perf::PerformanceSortOrder::ACCEPTED.join(", ")
            ))
            .next_action("choose one of: mean, total, calls, hit-ratio, io, rows")
        })?;

    let snapshot =
        rt.block_on(session.query_performance_from(sort_order, args.limit, args.min_calls))?;
    if args.limit > crate::perf::MAX_PERFORMANCE_QUERIES {
        writeln!(
            err,
            "Note: this report holds at most {} statements, so --limit {} was not used.",
            crate::perf::MAX_PERFORMANCE_QUERIES,
            args.limit
        )
        .map_err(io_diagnostic)?;
    }

    let rendered = match args.format {
        CliPerformanceFormat::Table => snapshot.render_table(),
        CliPerformanceFormat::Json => snapshot.render_json().map_err(|e| {
            Diagnostic::new(DiagnosticKind::Usage, e.to_string(), "serializing JSON")
        })?,
        CliPerformanceFormat::Plain => snapshot.render_plain(),
    };

    if let Some(ref dest) = args.output {
        std::fs::write(dest, &rendered).map_err(io_diagnostic)?;
        writeln!(err, "Performance report written to {}", dest.display()).map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Output representation format for index advisor forensics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliAdvisorFormat {
    /// Aligned tabular overview with status capsules.
    #[default]
    Table,
    /// Structured JSON report document.
    Json,
    /// Plain text report.
    Plain,
}

/// Filter section for index advisor reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliAdvisorSection {
    /// Include all diagnostics (redundant, bloat, unindexed, hypo).
    #[default]
    All,
    /// Redundant and duplicate indexes.
    Redundant,
    /// B-Tree index bloat forensics.
    Bloat,
    /// Missing foreign key indexes.
    Unindexed,
    /// Hypothetical index test results. Always empty: no command runs a test yet.
    Hypo,
}

impl From<CliAdvisorSection> for crate::advisor::AdvisorSection {
    fn from(val: CliAdvisorSection) -> Self {
        match val {
            CliAdvisorSection::All => crate::advisor::AdvisorSection::All,
            CliAdvisorSection::Redundant => crate::advisor::AdvisorSection::Redundant,
            CliAdvisorSection::Bloat => crate::advisor::AdvisorSection::Bloat,
            CliAdvisorSection::Unindexed => crate::advisor::AdvisorSection::Unindexed,
            CliAdvisorSection::Hypo => crate::advisor::AdvisorSection::Hypo,
        }
    }
}

/// Arguments for the `index-advisor` command.
#[derive(Debug, Args, Clone)]
pub struct IndexAdvisorArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Report section to display (all, redundant, bloat, unindexed, hypo).
    #[arg(short = 's', long, value_enum, default_value_t = CliAdvisorSection::All)]
    pub section: CliAdvisorSection,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliAdvisorFormat::Table)]
    pub format: CliAdvisorFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite existing output file.
    #[arg(long)]
    pub force: bool,
    /// Minimum index size in MB to report for bloat or redundant indexes.
    #[arg(long, value_name = "MB", default_value_t = 0)]
    pub min_size: u64,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn run_index_advisor(
    args: &IndexAdvisorArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing index-advisor command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    require_writable_report(args.output.as_deref(), "executing index-advisor command")?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt
        .block_on(crate::postgres::session::connect_to_read(
            &target,
            std::time::Duration::from_secs(30),
        ))
        .value?;

    let min_bytes = args.min_size.saturating_mul(1024 * 1024);
    let report = rt.block_on(session.analyze_indexes(min_bytes))?;

    let section = crate::advisor::AdvisorSection::from(args.section);
    let rendered = match args.format {
        CliAdvisorFormat::Table => report.render_table(section),
        CliAdvisorFormat::Json => report.render_json(),
        CliAdvisorFormat::Plain => report.render_plain(section),
    };

    if let Some(ref dest) = args.output {
        std::fs::write(dest, &rendered).map_err(io_diagnostic)?;
        writeln!(err, "Index advisor report written to {}", dest.display())
            .map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Output representation format for transaction and WAL telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliTelemetryFormat {
    /// Aligned ASCII table with headers.
    #[default]
    Table,
    /// Structured JSON payload.
    Json,
    /// Plain machine-readable text stream.
    Plain,
}

/// Filter section for transaction and WAL telemetry reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliTelemetrySection {
    /// Include all telemetry diagnostics.
    #[default]
    All,
    /// Checkpointer and background writer operational metrics.
    Checkpointer,
    /// Write-Ahead Logging (WAL) and archiver telemetry.
    Wal,
    /// Database transaction throughput, rollbacks, and deadlocks.
    Transactions,
    /// Transaction ID (XID) freeze and wraparound horizon forensics.
    Freeze,
    /// Streaming replication standbys and replication lag.
    Replication,
}

impl From<CliTelemetrySection> for crate::telemetry::TelemetrySection {
    fn from(val: CliTelemetrySection) -> Self {
        match val {
            CliTelemetrySection::All => crate::telemetry::TelemetrySection::All,
            CliTelemetrySection::Checkpointer => crate::telemetry::TelemetrySection::Checkpointer,
            CliTelemetrySection::Wal => crate::telemetry::TelemetrySection::Wal,
            CliTelemetrySection::Transactions => crate::telemetry::TelemetrySection::Transactions,
            CliTelemetrySection::Freeze => crate::telemetry::TelemetrySection::Freeze,
            CliTelemetrySection::Replication => crate::telemetry::TelemetrySection::Replication,
        }
    }
}

/// Arguments for the `wal-stats` command.
#[derive(Debug, Args, Clone)]
pub struct WalStatsArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Report section to display (all, checkpointer, wal, transactions, freeze, replication).
    #[arg(short = 's', long, value_enum, default_value_t = CliTelemetrySection::All)]
    pub section: CliTelemetrySection,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn run_wal_stats(
    args: &WalStatsArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing wal-stats command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    require_writable_report(args.output.as_deref(), "executing wal-stats command")?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt
        .block_on(crate::postgres::session::connect_to_read(
            &target,
            std::time::Duration::from_secs(30),
        ))
        .value?;

    let report = rt.block_on(session.wal_and_transaction_telemetry())?;

    let section = crate::telemetry::TelemetrySection::from(args.section);
    let rendered = match args.format {
        CliTelemetryFormat::Table => report.render_table(section),
        CliTelemetryFormat::Json => report.render_json(),
        CliTelemetryFormat::Plain => report.render_plain(section),
    };

    if let Some(ref dest) = args.output {
        std::fs::write(dest, &rendered).map_err(io_diagnostic)?;
        writeln!(
            err,
            "WAL and transaction report written to {}",
            dest.display()
        )
        .map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Section filter for connection pool reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum CliPoolSection {
    /// All sections (server saturation, pool allocations, and waiting clients).
    #[default]
    All,
    /// Pool allocations and queue metrics.
    Pools,
    /// Server connection capacity, state breakdown, and headroom.
    Server,
    /// Waiting or lock-blocked client forensics.
    Wait,
}

impl From<CliPoolSection> for crate::pool::PoolSection {
    fn from(val: CliPoolSection) -> Self {
        match val {
            CliPoolSection::All => crate::pool::PoolSection::All,
            CliPoolSection::Pools => crate::pool::PoolSection::Pools,
            CliPoolSection::Server => crate::pool::PoolSection::Server,
            CliPoolSection::Wait => crate::pool::PoolSection::Wait,
        }
    }
}

/// Arguments for the `pool-stats` command.
#[derive(Debug, Args, Clone)]
pub struct PoolStatsArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Report section to display (all, pools, server, wait).
    #[arg(short = 's', long, value_enum, default_value_t = CliPoolSection::All)]
    pub section: CliPoolSection,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn run_pool_stats(
    args: &PoolStatsArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing pool-stats command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    require_writable_report(args.output.as_deref(), "executing pool-stats command")?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt
        .block_on(crate::postgres::session::connect_to_read(
            &target,
            std::time::Duration::from_secs(30),
        ))
        .value?;

    let report = rt.block_on(session.connection_pool_telemetry())?;

    let section = crate::pool::PoolSection::from(args.section);
    let rendered = match args.format {
        CliTelemetryFormat::Table => report.render_table(section),
        CliTelemetryFormat::Json => report.render_json(),
        CliTelemetryFormat::Plain => report.render_plain(section),
    };

    if let Some(ref dest) = args.output {
        std::fs::write(dest, &rendered).map_err(io_diagnostic)?;
        writeln!(err, "Connection pool report written to {}", dest.display())
            .map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Output format for the data masking CLI command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliMaskFormat {
    /// Formatted ASCII / Unicode tabular report.
    Table,
    /// Structured JSON payload.
    Json,
    /// Plain text tabular representation.
    Plain,
    /// Executable PostgreSQL view definitions DDL.
    Sql,
}

/// Arguments for the `mask-rules` command.
#[derive(Debug, Args, Clone)]
pub struct MaskRulesArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Filter tables and columns to one schema.
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Prefix prepended to generated view names.
    #[arg(long, default_value = "masked_")]
    pub view_prefix: String,
    /// Output representation format: table (default), json, plain, or sql.
    #[arg(short = 'f', long, value_enum, default_value = "table")]
    pub format: CliMaskFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn run_mask_rules(
    args: &MaskRulesArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing mask-rules command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }
    require_writable_report(args.output.as_deref(), "executing mask-rules command")?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let session = rt
        .block_on(crate::postgres::session::connect_to_read(
            &target,
            std::time::Duration::from_secs(30),
        ))
        .value?;

    let report = rt.block_on(session.analyze_data_masking(args.schema.as_deref()))?;

    let rendered = match args.format {
        CliMaskFormat::Table => report.render_table(),
        CliMaskFormat::Json => report.render_json(),
        CliMaskFormat::Plain => report.render_plain(),
        CliMaskFormat::Sql => report.render_sql(&args.view_prefix),
    };

    if let Some(ref dest) = args.output {
        std::fs::write(dest, &rendered).map_err(io_diagnostic)?;
        writeln!(err, "Data masking report written to {}", dest.display())
            .map_err(io_diagnostic)?;
    } else {
        refuse_unprintable_sql(&rendered, "generating masking rules")?;
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Output format for cross-database synchronization telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliSyncFormat {
    /// Human-readable aligned tabular report.
    Table,
    /// Structured JSON telemetry payload.
    Json,
    /// Plain text tabular representation.
    Plain,
}

/// Arguments for the cross-database copy and sync pipeline command.
#[derive(Debug, Clone, Args)]
pub struct SyncArgs {
    /// Source connection target: a URI, a keyword string, @profile, or a database name.
    #[arg(short = 's', long, value_name = "SOURCE_TARGET")]
    pub source: Option<String>,
    /// Target connection target: a URI, a keyword string, @profile, or a database name.
    #[arg(short = 't', long, value_name = "TARGET_TARGET")]
    pub target: Option<String>,
    /// Classify a literal destination, for example production.
    /// A destination profile supplies its own classification.
    #[arg(long, value_name = "NAME", requires = "target", value_parser = Environment::parse)]
    pub target_environment: Option<Environment>,
    /// Optional positional connection target used as source if --source is omitted.
    pub target_pos: Option<String>,
    /// Filter synchronization to one schema.
    #[arg(long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Specific tables to synchronize, as name or schema.name (can be repeated).
    /// A name must fit exactly one table. If omitted, all tables in the
    /// schema/database are synchronized; a partitioned table counts as one.
    #[arg(long = "table", value_name = "TABLE")]
    pub tables: Vec<String>,
    /// Truncate the selected target tables together before streaming data.
    #[arg(long)]
    pub truncate: bool,
    /// Include foreign-key dependents outside the selection when truncating.
    #[arg(long)]
    pub cascade: bool,
    /// Let triggers on the destination tables run. They can change the copied
    /// rows, so without this option the sync is refused.
    #[arg(long)]
    pub allow_triggers: bool,
    /// Run dry-run verification queries without writing or truncating.
    #[arg(long)]
    pub dry_run: bool,
    /// Confirm writing into a production-classified destination.
    #[arg(long)]
    pub confirm_production: bool,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value = "table")]
    pub format: CliSyncFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    /// Connection options for the source.
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn run_sync(
    args: &SyncArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing sync command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }

    if args.target.is_none() && !args.dry_run {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "a target database connection is required for data synchronization",
            "executing sync command",
        )
        .likely_cause("neither --target nor --dry-run was provided")
        .next_action("provide --target <URI> or pass --dry-run to verify without writing"));
    }

    for table in &args.tables {
        parse_typed_object_name(table, "executing sync command")?;
    }

    let loaded = config::load(paths)?;
    let env = EnvSnapshot::from_process();
    let src_str = args.source.as_deref().or(args.target_pos.as_deref());
    let (src_requested, src_conn_args) =
        resolve_target_and_profile(src_str, &args.connection, &loaded.config)?;
    let src_target = crate::connection::resolve(
        src_requested,
        &src_conn_args,
        &env,
        &loaded.config.connection,
    )?;

    let tgt_target = if let Some(tgt_str) = args.target.as_deref() {
        if args.target_environment.is_some() && tgt_str.starts_with('@') {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "--target-environment requires a literal destination",
                "choosing the sync destination classification",
            )
            .next_action("use the environment setting of the destination profile"));
        }
        let (tgt_requested, mut tgt_conn_args) = resolve_target_and_profile(
            Some(tgt_str),
            &ConnectionOptions::default(),
            &loaded.config,
        )?;
        if let Some(environment) = &args.target_environment {
            tgt_conn_args.environment = Some(environment.clone());
        }
        let tgt_target = crate::connection::resolve(
            tgt_requested,
            &tgt_conn_args,
            &env,
            &loaded.config.connection,
        )?;
        if !args.dry_run && args.connection.read_only {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "sync --read-only covers the source only, and this sync would write to the destination",
                "checking whether sync can write to the destination",
            )
            .likely_cause("sync never writes to its source, so the option may have been meant for the destination")
            .next_action("pass --dry-run to write nothing, or leave out --read-only"));
        }
        if !args.dry_run
            && args.connection.environment.is_some()
            && src_target.environment.is_production()
            && tgt_target.environment == Environment::Unclassified
        {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "--environment classifies the source, and nothing says what the destination is",
                "checking whether sync can write to the destination",
            )
            .likely_cause("the production classification may have been meant for the destination")
            .next_action(if tgt_str.starts_with('@') {
                "set environment in the profile of the destination"
            } else {
                "say what the destination is with --target-environment, for example production or staging"
            }));
        }
        if !args.dry_run && tgt_target.environment.is_production() && !args.confirm_production {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "refusing to synchronize into a production destination without confirmation",
                "checking whether sync can write to the destination",
            )
            .likely_cause("the destination is classified as production")
            .next_action("pass --confirm-production to write, or --dry-run to verify"));
        }
        if !args.dry_run && tgt_target.read_only {
            return Err(crate::sync::read_only_destination(
                "its profile or its connection options open it read-only",
            ));
        }
        Some(tgt_target)
    } else {
        None
    };

    require_writable_report(args.output.as_deref(), "executing sync command")?;
    let src_target = authenticate_target(src_target, &loaded.config)?;
    let rt = runtime()?;
    let statement_timeout = configured_statement_timeout(&loaded.config);
    let src_session = rt.block_on(crate::postgres::session::connect(
        &src_target,
        statement_timeout,
    ))?;

    let cancellation = crate::postgres::session::StatementCancellation::new();
    let report = if let Some(tgt_target) = tgt_target {
        let tgt_target = authenticate_target(tgt_target, &loaded.config)?;
        let mut tgt_session = rt.block_on(crate::postgres::session::connect(
            &tgt_target,
            statement_timeout,
        ))?;
        let options = crate::sync::SyncOptions {
            schema: args.schema.as_deref(),
            tables: &args.tables,
            truncate: args.truncate,
            cascade: args.cascade,
            allow_triggers: args.allow_triggers,
            dry_run: args.dry_run,
        };
        rt.block_on(cancel_on_ctrl_c(
            err,
            &cancellation,
            "the source and the destination",
            src_session.execute_sync_pipeline(Some(&mut tgt_session), &options, &cancellation),
        ))?
    } else {
        // Dry-run mode without target: verify source tables and topological ordering
        let options = crate::sync::SyncOptions {
            schema: args.schema.as_deref(),
            tables: &args.tables,
            dry_run: true,
            ..Default::default()
        };
        rt.block_on(cancel_on_ctrl_c(
            err,
            &cancellation,
            "the source",
            src_session.execute_sync_pipeline(None, &options, &cancellation),
        ))?
    };

    let rendered = match args.format {
        CliSyncFormat::Table => report.render_table(),
        CliSyncFormat::Json => report.render_json(),
        CliSyncFormat::Plain => report.render_plain(),
    };

    if let Some(ref dest) = args.output {
        let done = (!args.dry_run).then_some("the sync is committed");
        write_checked_report(dest, &rendered, done)?;
        writeln!(err, "Sync report written to {}", dest.display()).map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Output formats for the synthetic seed CLI subcommand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum CliSeedFormat {
    /// Standard executable PostgreSQL INSERT statements inside a transaction.
    #[default]
    Sql,
    /// Newline-delimited JSON (NDJSON) records.
    Jsonl,
    /// CSV formatted records per table.
    Csv,
    /// Formatted human-readable summary table.
    Table,
}

/// Arguments for the synthetic test fixture generator command.
#[derive(Debug, Clone, Args)]
pub struct SeedArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Filter table discovery to one schema.
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Filter to specific tables, as name or schema.name (can be repeated).
    /// A name must fit exactly one table.
    #[arg(short = 't', long = "table", value_name = "TABLE")]
    pub tables: Vec<String>,
    /// Number of synthetic rows to generate per table (default: 10).
    #[arg(short = 'n', long = "rows", default_value_t = 10)]
    pub rows: usize,
    /// Deterministic 64-bit PRNG seed (default: 42).
    #[arg(long = "seed", default_value_t = 42)]
    pub seed: u64,
    /// Directly execute and insert generated fixtures into the database.
    #[arg(long)]
    pub insert: bool,
    /// Confirm inserting fixtures into a production-classified target.
    #[arg(long)]
    pub confirm_production: bool,
    /// Output serialization format (sql, jsonl, csv, table).
    #[arg(short = 'f', long, value_enum, default_value_t = CliSeedFormat::Sql)]
    pub format: CliSeedFormat,
    /// Destination file for output; defaults to standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn run_seed(
    args: &SeedArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args
        .output
        .as_ref()
        .is_some_and(|destination| destination.exists())
        && !args.force
    {
        let destination = args.output.as_ref().unwrap();
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "executing seed command",
        )
        .likely_cause("the target output file already exists")
        .next_action("pass --force to overwrite the file"));
    }

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let target = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    if args.insert && target.environment.is_production() && !args.confirm_production {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "refusing to insert synthetic fixtures into a production target without confirmation",
            "checking whether seed can write to the target",
        )
        .likely_cause("the target is classified as production")
        .next_action(
            "pass --confirm-production to insert, or omit --insert to generate fixtures",
        ));
    }
    for table in &args.tables {
        parse_typed_object_name(table, "executing seed command")?;
    }
    require_writable_report(args.output.as_deref(), "executing seed command")?;
    let target = authenticate_target(target, &loaded.config)?;

    let rt = runtime()?;
    let mut session = rt.block_on(crate::postgres::session::connect(
        &target,
        std::time::Duration::from_secs(30),
    ))?;

    let selected =
        rt.block_on(session.discover_selected_tables(args.schema.as_deref(), &args.tables))?;
    let mut tables = rt.block_on(session.analyze_seed_plan(args.schema.as_deref()))?;
    tables.retain(|table| selected.nodes.iter().any(|node| node.key == table.key));
    let (report, notices) = if args.insert {
        rt.block_on(session.prepare_seed_insert(&mut tables))?;
        let (report, findings) =
            rt.block_on(session.generate_seed_insert(&tables, args.rows, args.seed))?;
        findings.refuse()?;
        (report, findings.notes)
    } else {
        let (report, findings) =
            crate::seed::generate_checked_fixtures(&tables, args.rows, args.seed);
        let notices = crate::seed::script_notices(&tables, &findings);
        (report, notices)
    };
    for notice in &notices {
        let notice = crate::query::value::sanitize_for_display(notice);
        writeln!(err, "Notice: {notice}").map_err(io_diagnostic)?;
    }

    let rendered = match args.format {
        CliSeedFormat::Sql => report.render_sql(),
        CliSeedFormat::Jsonl => report.render_jsonl(),
        CliSeedFormat::Csv => report.render_csv(),
        CliSeedFormat::Table => report.render_table(),
    };

    if args.output.is_none() {
        // Before any row is inserted, so that a refusal has changed nothing.
        refuse_unprintable_sql(&rendered, "generating synthetic fixtures")?;
    }

    if args.insert {
        let inserted = rt.block_on(session.execute_synthetic_seed(&report))?;
        writeln!(
            err,
            "Successfully inserted {inserted} synthetic rows into database"
        )
        .map_err(io_diagnostic)?;
    }

    if let Some(ref dest) = args.output {
        let done = args.insert.then_some("the rows are committed");
        write_checked_report(dest, &rendered, done)?;
        writeln!(err, "Synthetic fixtures written to {}", dest.display()).map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    Ok(ExitCode::Success)
}

/// Arguments for the snippet command.
#[derive(Debug, Args, Clone)]
pub struct SnippetArgs {
    #[command(subcommand)]
    pub action: SnippetAction,
}

/// Actions available for the snippet command.
#[derive(Debug, Subcommand, Clone)]
pub enum SnippetAction {
    /// List available built-in and user snippets.
    List {
        /// Filter by category: all, admin, performance, patterns, user.
        #[arg(short = 'c', long, value_enum, default_value = "all")]
        category: CliSnippetCategory,
        /// Output format: table or json.
        #[arg(short = 'f', long, value_enum, default_value = "table")]
        format: CliSnippetFormat,
    },
    /// Display a snippet's SQL or metadata.
    Show {
        /// Unique snippet identifier or name.
        name: String,
        /// Output format: sql or json.
        #[arg(short = 'f', long, value_enum, default_value = "sql")]
        format: CliSnippetShowFormat,
    },
    /// Save a reusable SQL snippet to disk.
    Add {
        /// Unique snippet name (alphanumeric, hyphens, underscores).
        name: String,
        /// Human-readable title.
        #[arg(short = 't', long)]
        title: Option<String>,
        /// Description of the snippet's purpose.
        #[arg(short = 'd', long)]
        description: Option<String>,
        /// Categorical domain: admin, performance, patterns, user.
        #[arg(short = 'c', long, value_enum, default_value = "user")]
        category: CliSnippetCategory,
        /// Path to SQL file to read snippet contents from. Use '-' for stdin.
        #[arg(short = 'f', long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// Inline SQL statement for the snippet.
        #[arg(short = 's', long, value_name = "SQL", conflicts_with = "file")]
        sql: Option<String>,
        /// Replace your own snippet of that name.
        #[arg(long)]
        force: bool,
    },
}

/// Categorical domain for snippet filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliSnippetCategory {
    All,
    Admin,
    Performance,
    Patterns,
    User,
}

impl From<CliSnippetCategory> for crate::snippet::SnippetCategory {
    fn from(val: CliSnippetCategory) -> Self {
        match val {
            CliSnippetCategory::All => Self::All,
            CliSnippetCategory::Admin => Self::Admin,
            CliSnippetCategory::Performance => Self::Performance,
            CliSnippetCategory::Patterns => Self::Patterns,
            CliSnippetCategory::User => Self::User,
        }
    }
}

/// Output format for snippet listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliSnippetFormat {
    Table,
    Json,
}

/// Output format for snippet display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliSnippetShowFormat {
    Sql,
    Json,
}

fn run_snippet(
    args: &SnippetArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let snippets_dir = paths.config_dir.join("snippets");
    let mut library = crate::snippet::SnippetLibrary::new();
    library.load_user_directory(&snippets_dir);

    match &args.action {
        SnippetAction::List { category, format } => {
            let cat: crate::snippet::SnippetCategory = (*category).into();
            library.category_filter = cat;
            let snippets = library.filtered_snippets();

            match format {
                CliSnippetFormat::Json => {
                    let json = serde_json::to_string_pretty(&snippets).map_err(|e| {
                        Diagnostic::new(
                            DiagnosticKind::Usage,
                            format!("failed to serialize snippets to JSON: {e}"),
                            "formatting snippet list",
                        )
                    })?;
                    writeln!(out, "{json}").map_err(io_diagnostic)?;
                }
                CliSnippetFormat::Table => {
                    if snippets.is_empty() {
                        writeln!(err, "No snippets found for the selected category.")
                            .map_err(io_diagnostic)?;
                    } else {
                        writeln!(
                            out,
                            "{:<20} {:<12} {:<8} TITLE",
                            "NAME", "CATEGORY", "BUILTIN"
                        )
                        .map_err(io_diagnostic)?;
                        writeln!(
                            out,
                            "{:<20} {:<12} {:<8} -----------------------------------",
                            "--------------------", "------------", "--------",
                        )
                        .map_err(io_diagnostic)?;
                        for s in snippets {
                            let builtin_label = if s.is_builtin { "yes" } else { "no" };
                            writeln!(
                                out,
                                "{:<20} {:<12} {:<8} {}",
                                crate::query::value::aligned(&s.name),
                                s.category.label(),
                                builtin_label,
                                s.title
                            )
                            .map_err(io_diagnostic)?;
                        }
                    }
                }
            }
        }
        SnippetAction::Show { name, format } => {
            let target_name = name.trim().to_lowercase();
            let snippet = library.snippets.iter().find(|s| {
                s.id.to_lowercase() == target_name || s.name.to_lowercase() == target_name
            });

            let Some(snippet) = snippet else {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("snippet '{name}' was not found in library"),
                    "executing snippet show",
                )
                .likely_cause("the snippet name does not exist in built-ins or user library")
                .next_action("run 'ignatius snippet list' to view available snippets"));
            };

            match format {
                CliSnippetShowFormat::Sql => {
                    writeln!(out, "{}", snippet.sql).map_err(io_diagnostic)?;
                }
                CliSnippetShowFormat::Json => {
                    let json = serde_json::to_string_pretty(snippet).map_err(|e| {
                        Diagnostic::new(
                            DiagnosticKind::Usage,
                            format!("failed to serialize snippet to JSON: {e}"),
                            "formatting snippet show",
                        )
                    })?;
                    writeln!(out, "{json}").map_err(io_diagnostic)?;
                }
            }
        }
        SnippetAction::Add {
            name,
            title,
            description,
            category,
            file,
            sql,
            force,
        } => {
            let content = if let Some(raw_sql) = sql {
                raw_sql.clone()
            } else if let Some(path) = file {
                if path.as_os_str() == "-" {
                    let mut buffer = String::new();
                    std::io::stdin()
                        .read_to_string(&mut buffer)
                        .map_err(io_diagnostic)?;
                    buffer
                } else {
                    std::fs::read_to_string(path).map_err(|e| {
                        Diagnostic::new(
                            DiagnosticKind::Usage,
                            format!("failed to read snippet SQL file {}: {e}", path.display()),
                            "reading snippet source file",
                        )
                        .likely_cause("file does not exist or permission denied")
                    })?
                }
            } else {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "either --sql or --file must be specified",
                    "adding user snippet",
                )
                .next_action(
                    "provide SQL text via '--sql <SQL>' or '--file <PATH>' (or '--file -' for stdin)",
                ));
            };

            if content.trim().is_empty() {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "snippet SQL content cannot be empty",
                    "adding user snippet",
                ));
            }

            let effective_title = title.as_deref().unwrap_or(name.as_str());
            let effective_desc = description.as_deref().unwrap_or("User-defined snippet.");
            let cat: crate::snippet::SnippetCategory = (*category).into();

            let saved = library.add_user_snippet(
                name,
                effective_title,
                effective_desc,
                cat,
                &content,
                Some(&snippets_dir),
                *force,
            )?;

            if let Some(ref path) = saved.path {
                writeln!(err, "Saved snippet '{}' to {}", saved.id, path.display())
                    .map_err(io_diagnostic)?;
            } else {
                writeln!(err, "Saved snippet '{}'", saved.id).map_err(io_diagnostic)?;
            }
        }
    }

    Ok(ExitCode::Success)
}

/// Arguments for the schema documentation generator (`046-schema-documentation-generator`).
#[derive(Debug, Args, Clone)]
pub struct DocsArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Schema to document.
    #[arg(long, value_name = "SCHEMA", default_value = "public")]
    pub schema: String,
    /// Output format: markdown, json or mermaid.
    #[arg(short = 'f', long, value_enum, default_value = "markdown")]
    pub format: CliDocsFormat,
    /// Write the document to a file instead of standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Output format for `ignatius docs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliDocsFormat {
    Markdown,
    Json,
    Mermaid,
}

fn run_docs(
    args: &DocsArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if let Some(destination) = args.output.as_deref()
        && destination.exists()
        && !args.force
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "refusing to overwrite existing file {}",
                destination.display()
            ),
            "writing schema documentation",
        )
        .likely_cause("the output file already exists")
        .next_action("pass --force to replace it"));
    }
    if let Some(destination) = args.output.as_deref() {
        crate::query::export::check_replaceable(destination)?;
    }
    require_writable_report(args.output.as_deref(), "writing schema documentation")?;
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(resolved, &loaded.config)?;
    let runtime = runtime()?;
    let document = runtime.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        session.schema_documentation(&args.schema).await
    })?;

    let rendered = match args.format {
        CliDocsFormat::Markdown => crate::dbdoc::render_markdown(&document),
        CliDocsFormat::Mermaid => crate::dbdoc::render_mermaid(&document),
        CliDocsFormat::Json => crate::dbdoc::render_json(&document).map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                format!("failed to serialize the data dictionary: {error}"),
                "formatting schema documentation",
            )
        })?,
    };
    if let Some(destination) = args.output.as_ref() {
        write_report_atomic(destination, &rendered)?;
        writeln!(
            err,
            "Wrote {} relation(s), {} column(s) to {}",
            document.relations.len(),
            document.column_count(),
            destination.display()
        )
        .map_err(io_diagnostic)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }
    Ok(ExitCode::Success)
}

/// Arguments for the retention and growth audit (`049-retention-and-growth-audit`).
#[derive(Debug, Args, Clone)]
pub struct GrowthArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Restrict every section to one schema.
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Number of relations in the size ranking, from 1 to 200.
    #[arg(long, value_name = "N", default_value_t = crate::growth::DEFAULT_TOP)]
    pub top: usize,
    /// Size at which an unpartitioned table becomes a partitioning candidate, in bytes.
    #[arg(long, value_name = "BYTES", default_value_t = crate::growth::DEFAULT_LARGE_TABLE_BYTES)]
    pub large_table_bytes: u64,
    /// Output format: table or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliActivityFormat::Table)]
    pub format: CliActivityFormat,
    /// Exit 1 when findings meet this threshold.
    #[arg(long, value_enum, default_value_t = CliGrowthFailOn::Never)]
    pub fail_on: CliGrowthFailOn,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Finding threshold that fails `ignatius growth`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliGrowthFailOn {
    /// Always exit 0 after a successful audit.
    Never,
    /// Exit 1 when a warning or critical finding is present.
    Warning,
    /// Exit 1 only when a critical finding is present.
    Critical,
}

impl CliGrowthFailOn {
    /// Maps the CLI threshold to the domain policy.
    #[must_use]
    pub const fn into_domain(self) -> crate::growth::GrowthFailOn {
        match self {
            Self::Never => crate::growth::GrowthFailOn::Never,
            Self::Warning => crate::growth::GrowthFailOn::Warning,
            Self::Critical => crate::growth::GrowthFailOn::Critical,
        }
    }
}

fn run_growth(
    args: &GrowthArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if args.top == 0 || args.top > crate::growth::MAX_RELATIONS {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "--top must be between 1 and {}",
                crate::growth::MAX_RELATIONS
            ),
            "auditing growth",
        )
        .next_action("pass a smaller --top value"));
    }
    if args.large_table_bytes == 0 {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "--large-table-bytes must be at least 1",
            "auditing growth",
        )
        .next_action("pass a byte count above zero"));
    }

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(resolved, &loaded.config)?;

    let options = crate::growth::GrowthOptions {
        schema: args.schema.clone(),
        top: args.top,
        large_table_bytes: args.large_table_bytes,
        fail_on: args.fail_on.into_domain(),
    }
    .bounded();

    let snapshot = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        let result = session.growth_snapshot(&options).await;
        drop(session);
        result
    })?;

    let rendered = match args.format {
        CliActivityFormat::Json => snapshot.render_json(&options),
        CliActivityFormat::Table => snapshot.render_table(&options),
    };
    out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;

    if let Some(threshold) = options.fail_on.threshold()
        && snapshot.has_at_or_above(threshold)
    {
        writeln!(
            err,
            "Growth audit: {} critical and {} warning finding(s); the {} threshold was met.",
            snapshot.count_at(crate::growth::GrowthSeverity::Critical),
            snapshot.count_at(crate::growth::GrowthSeverity::Warning),
            threshold.label().to_ascii_lowercase()
        )
        .map_err(io_diagnostic)?;
        return Ok(ExitCode::Findings);
    }
    Ok(ExitCode::Success)
}

/// Arguments for `ignatius partition`.
#[derive(Debug, Args, Clone)]
pub struct PartitionArgs {
    #[command(subcommand)]
    pub action: PartitionAction,
}

/// Partition subcommands.
#[derive(Debug, clap::Subcommand, Clone)]
pub enum PartitionAction {
    /// Show partitioned tables, their keys, bounds, sizes and row estimates.
    Status(PartitionStatusArgs),
    /// Generate reviewed DDL for future intervals and expired partitions.
    Plan(PartitionPlanArgs),
}

/// Arguments for `ignatius partition status`.
#[derive(Debug, Args, Clone)]
pub struct PartitionStatusArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Filter to one schema.
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Output format: table or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliActivityFormat::Table)]
    pub format: CliActivityFormat,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Arguments for `ignatius partition plan`.
#[derive(Debug, Args, Clone)]
pub struct PartitionPlanArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Partitioned table as schema.table, with quoting when needed.
    #[arg(long, value_name = "SCHEMA.TABLE")]
    pub table: String,
    /// Interval length.
    #[arg(long, value_enum)]
    pub period: CliPartitionPeriod,
    /// First interval start; must align to the period.
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub start: String,
    /// Number of intervals to generate, from 1 to 120.
    #[arg(long, value_name = "N", default_value_t = 3)]
    pub count: usize,
    /// Append detach and drop statements for partitions ending on or before this date.
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub expire_before: Option<String>,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Interval length for `ignatius partition plan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliPartitionPeriod {
    /// One day per interval.
    Daily,
    /// One ISO week per interval, starting Monday.
    Weekly,
    /// One calendar month per interval.
    Monthly,
    /// One calendar year per interval.
    Yearly,
}

impl CliPartitionPeriod {
    /// Maps the CLI period to the domain period.
    #[must_use]
    pub const fn into_domain(self) -> crate::partition::PlanPeriod {
        match self {
            Self::Daily => crate::partition::PlanPeriod::Daily,
            Self::Weekly => crate::partition::PlanPeriod::Weekly,
            Self::Monthly => crate::partition::PlanPeriod::Monthly,
            Self::Yearly => crate::partition::PlanPeriod::Yearly,
        }
    }
}

fn run_partition(
    args: &PartitionArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    match &args.action {
        PartitionAction::Status(status) => run_partition_status(status, paths, out),
        PartitionAction::Plan(plan) => run_partition_plan(plan, paths, out, err),
    }
}

fn run_partition_status(
    args: &PartitionStatusArgs,
    paths: &Paths,
    out: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(resolved, &loaded.config)?;

    let snapshot = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        let result = session
            .partition_snapshot(args.schema.as_deref(), None)
            .await;
        drop(session);
        result
    })?;

    let rendered = match args.format {
        CliActivityFormat::Json => snapshot.render_json(),
        CliActivityFormat::Table => snapshot.render_table(),
    };
    out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
    Ok(ExitCode::Success)
}

fn run_partition_plan(
    args: &PartitionPlanArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let (schema, table) = parse_qualified_name(&args.table)?;
    let start = parse_plan_date(&args.start, "--start")?;
    let expire_before = args
        .expire_before
        .as_deref()
        .map(|value| parse_plan_date(value, "--expire-before"))
        .transpose()?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(args.target.as_deref(), &args.connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(resolved, &loaded.config)?;

    let snapshot = runtime()?.block_on(async {
        let session = crate::postgres::session::connect_to_read(
            &target,
            catalogue_statement_timeout(&loaded.config),
        )
        .await
        .value?;
        let result = session
            .partition_snapshot(Some(&schema), Some(&table))
            .await;
        drop(session);
        result
    })?;
    let parent = partition_to_plan(&snapshot, &schema, &table)?;
    let plan = crate::partition::plan_partitions(
        parent,
        args.period.into_domain(),
        start,
        args.count,
        expire_before,
    )
    .map_err(partition_plan_diagnostic)?;

    let rendered = plan.render_sql();
    refuse_unprintable_sql(&rendered, "planning partition changes")?;
    out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
    writeln!(
        err,
        "Plan: {} create, {} expire statement(s); nothing was executed.",
        plan.creates.len(),
        plan.expires.len()
    )
    .map_err(io_diagnostic)?;
    Ok(ExitCode::Success)
}

/// The table that a plan is for, unless some of its partitions were left out.
fn partition_to_plan<'a>(
    snapshot: &'a crate::partition::PartitionSnapshot,
    schema: &str,
    table: &str,
) -> Result<&'a crate::partition::PartitionParent, Diagnostic> {
    let parent = snapshot.find(schema, table).ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("no partitioned table matches {schema}.{table}"),
            "planning partition changes",
        )
        .likely_cause("the table is not partitioned, is outside the schema, or the name is quoted incorrectly")
        .next_action("run `ignatius partition status` for this schema and use its qualified name")
    })?;
    if snapshot.truncated_partitions {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "{schema}.{table} has more than {} partitions, so a plan could miss some",
                crate::partition::MAX_PARTITIONS
            ),
            "planning partition changes",
        )
        .next_action("write the plan for this table by hand"));
    }
    Ok(parent)
}

fn partition_plan_diagnostic(error: crate::partition::PlanError) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        error.to_string(),
        "planning partition changes",
    )
    .likely_cause("the table shape or an existing partition does not match the requested plan")
    .next_action("choose a supported table and interval, or create the partition through a reviewed migration")
}

fn parse_plan_date(value: &str, flag: &str) -> Result<chrono::NaiveDate, Diagnostic> {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("{flag} must be a date in YYYY-MM-DD form: {value}"),
            "planning partition changes",
        )
        .next_action("pass a valid calendar date, for example 2026-12-01")
    })
}

/// Reads `--table` for the partition commands, where the schema is required.
fn parse_qualified_name(raw: &str) -> Result<(String, String), Diagnostic> {
    let doing = "planning partition changes";
    match parse_typed_object_name(raw, doing)? {
        (Some(schema), table) => Ok((schema, table)),
        (None, _) => Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("--table must be schema.table: {raw}"),
            doing,
        )
        .next_action("qualify the table, for example billing.invoices")),
    }
}

/// Arguments for the migration runner (`045-migration-runner-and-ledger`).
#[derive(Debug, Args, Clone)]
pub struct MigrateArgs {
    #[command(subcommand)]
    pub action: MigrateAction,
}

/// Migration subcommands.
#[derive(Debug, Subcommand, Clone)]
pub enum MigrateAction {
    /// Show applied, pending, drifted and missing migrations.
    Status {
        #[command(flatten)]
        target: MigrateTargetArgs,
        /// Output format: table or json.
        #[arg(short = 'f', long, value_enum, default_value = "table")]
        format: CliMigrateApplyFormat,
    },
    /// Show the pending order, optionally capped at a version.
    Plan {
        #[command(flatten)]
        target: MigrateTargetArgs,
        /// Stop after this version (inclusive).
        #[arg(long, value_name = "VERSION")]
        to: Option<u64>,
        /// Output format: table, json or sql.
        #[arg(short = 'f', long, value_enum, default_value = "table")]
        format: CliMigratePlanFormat,
    },
    /// Apply pending migrations transactionally.
    Apply {
        #[command(flatten)]
        target: MigrateTargetArgs,
        /// Stop after this version (inclusive).
        #[arg(long, value_name = "VERSION")]
        to: Option<u64>,
        /// Print the plan without writing.
        #[arg(long)]
        dry_run: bool,
        /// Allow writes when the target is classified as production.
        #[arg(long)]
        allow_production: bool,
        /// Output format: table or json.
        #[arg(short = 'f', long, value_enum, default_value = "table")]
        format: CliMigrateApplyFormat,
    },
    /// Check the ledger against the files without writing.
    Verify(MigrateTargetArgs),
}

/// Target, directory and connection options shared by migration commands.
#[derive(Debug, Args, Clone)]
pub struct MigrateTargetArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Directory containing `<version>_<name>.sql` migrations.
    #[arg(long, value_name = "DIR", default_value = "migrations")]
    pub dir: PathBuf,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Output format for `migrate plan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliMigratePlanFormat {
    Table,
    Json,
    Sql,
}

/// Output format for `migrate apply`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliMigrateApplyFormat {
    Table,
    Json,
}

fn migrate_connect(
    target: &MigrateTargetArgs,
    paths: &Paths,
    purpose: ConnectFor,
) -> Result<(tokio::runtime::Runtime, crate::postgres::Session), Diagnostic> {
    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(target.target.as_deref(), &target.connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    let target = authenticate_target(resolved, &loaded.config)?;
    let runtime = runtime()?;
    let session = runtime.block_on(purpose.connect(&target, &loaded.config))?;
    Ok((runtime, session))
}

/// Names an entry of the ledger that does not match its file.
fn name_mismatch(
    err: &mut impl Write,
    state: &str,
    entry: &crate::migrate::MigrationEntry,
) -> Result<(), Diagnostic> {
    let line = format!("{state}: {} {}", entry.raw_version(), entry.name());
    writeln!(err, "{}", crate::query::sanitize_for_display(&line)).map_err(io_diagnostic)
}

/// Names the files that look like migrations and are not read.
fn name_ignored_migrations(directory: &Path, err: &mut impl Write) -> Result<(), Diagnostic> {
    for name in crate::migrate::ignored(directory)? {
        writeln!(
            err,
            "Ignored {name}: only file names ending in .sql are read."
        )
        .map_err(io_diagnostic)?;
    }
    Ok(())
}

fn migrate_ledger_mismatch(versions: &[&str]) -> Diagnostic {
    let versions: Vec<String> = versions
        .iter()
        .map(|version| crate::query::sanitize_for_display(version))
        .collect();
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!(
            "migration ledger does not match the files: {}",
            versions.join(", ")
        ),
        "planning migrations",
    )
    .likely_cause("an applied migration was edited, or its file was removed")
    .next_action("restore the exact applied bytes before applying anything")
}

fn write_migrate_apply_table(
    out: &mut impl Write,
    applied: &[crate::migrate::AppliedMigration],
) -> Result<(), Diagnostic> {
    if applied.is_empty() {
        writeln!(out, "No pending migrations were applied.").map_err(io_diagnostic)?;
    } else {
        writeln!(out, "APPLIED  VERSION  NAME  MS").map_err(io_diagnostic)?;
        for entry in applied {
            writeln!(
                out,
                "{:<7} {:<8} {:<20} {}",
                "yes",
                crate::query::sanitize_for_display(&entry.version),
                crate::query::value::aligned(&crate::query::sanitize_for_display(&entry.name)),
                entry.execution_ms
            )
            .map_err(io_diagnostic)?;
        }
    }
    Ok(())
}

fn run_migrate(
    args: &MigrateArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    match &args.action {
        MigrateAction::Status { target, format } => {
            let (runtime, session) = migrate_connect(target, paths, ConnectFor::Reading)?;
            name_ignored_migrations(&target.dir, err)?;
            let files = crate::migrate::discover(&target.dir)?;
            let records = runtime.block_on(session.migration_records())?;
            let plan = crate::migrate::MigrationPlan::new(files, records)?;
            match format {
                CliMigrateApplyFormat::Table => {
                    write!(out, "{}", crate::migrate::render_status_table(&plan))
                        .map_err(io_diagnostic)?;
                }
                CliMigrateApplyFormat::Json => {
                    writeln!(
                        out,
                        "{}",
                        crate::migrate::render_status_json(&plan).map_err(|error| {
                            Diagnostic::new(
                                DiagnosticKind::Internal,
                                format!("failed to serialize migration status: {error}"),
                                "formatting migration status",
                            )
                        })?
                    )
                    .map_err(io_diagnostic)?;
                }
            }
        }
        MigrateAction::Plan { target, to, format } => {
            let (runtime, session) = migrate_connect(target, paths, ConnectFor::Reading)?;
            name_ignored_migrations(&target.dir, err)?;
            let files = crate::migrate::discover(&target.dir)?;
            let records = runtime.block_on(session.migration_records())?;
            let plan = crate::migrate::MigrationPlan::new(files, records)?;
            match format {
                CliMigratePlanFormat::Table => {
                    write!(out, "{}", crate::migrate::render_plan_table(&plan, *to))
                        .map_err(io_diagnostic)?
                }
                CliMigratePlanFormat::Json => {
                    writeln!(
                        out,
                        "{}",
                        crate::migrate::render_plan_json(&plan, *to).map_err(|error| {
                            Diagnostic::new(
                                DiagnosticKind::Internal,
                                format!("failed to serialize migration plan: {error}"),
                                "formatting the migration plan",
                            )
                        })?
                    )
                    .map_err(io_diagnostic)?;
                }
                CliMigratePlanFormat::Sql => {
                    write!(out, "{}", crate::migrate::render_plan_sql(&plan, *to))
                        .map_err(io_diagnostic)?;
                }
            }
        }
        MigrateAction::Apply {
            target,
            to,
            dry_run,
            allow_production,
            format,
        } => {
            // A dry run reads the ledger. The migrations themselves may take as
            // long as they need: under a limit, a longer one never applies.
            let purpose = if *dry_run {
                ConnectFor::Reading
            } else {
                ConnectFor::OwnWork
            };
            let (runtime, session) = migrate_connect(target, paths, purpose)?;
            name_ignored_migrations(&target.dir, err)?;
            let files = crate::migrate::discover(&target.dir)?;
            if *dry_run {
                let records = runtime.block_on(session.migration_records())?;
                let plan = crate::migrate::MigrationPlan::new(files, records)?;
                // A dry run bypasses the production write guard, not the
                // ledger check: printing a plan that apply would refuse is a
                // false assurance.
                if !plan.is_clean() {
                    let versions: Vec<&str> = plan
                        .drifted()
                        .iter()
                        .chain(plan.missing().iter())
                        .map(|entry| entry.raw_version())
                        .collect();
                    return Err(migrate_ledger_mismatch(&versions));
                }
                plan.refuse_transaction_control(*to)?;
                write!(out, "{}", crate::migrate::render_plan_sql(&plan, *to))
                    .map_err(io_diagnostic)?;
                writeln!(err, "Dry run: nothing was applied.").map_err(io_diagnostic)?;
                return Ok(ExitCode::Success);
            }
            let cancellation = crate::postgres::session::StatementCancellation::new();
            let apply = session.apply_migrations(files, *to, *allow_production, &cancellation);
            let report = runtime.block_on(cancel_on_ctrl_c(
                err,
                &cancellation,
                "the server",
                session.run_cancellable(&cancellation, apply),
            ))?;
            match format {
                CliMigrateApplyFormat::Table => {
                    write_migrate_apply_table(out, &report.applied)?;
                    if report.skipped > 0 {
                        writeln!(
                            err,
                            "{} pending migration(s) after --to were skipped.",
                            report.skipped
                        )
                        .map_err(io_diagnostic)?;
                    }
                }
                CliMigrateApplyFormat::Json => {
                    writeln!(
                        out,
                        "{}",
                        serde_json::to_string_pretty(&report).map_err(|error| {
                            Diagnostic::new(
                                DiagnosticKind::Internal,
                                format!("failed to serialize migration report: {error}"),
                                "formatting the migration report",
                            )
                        })?
                    )
                    .map_err(io_diagnostic)?;
                }
            }
        }
        MigrateAction::Verify(target) => {
            let (runtime, session) = migrate_connect(target, paths, ConnectFor::Reading)?;
            name_ignored_migrations(&target.dir, err)?;
            let files = crate::migrate::discover(&target.dir)?;
            let records = runtime.block_on(session.migration_records())?;
            let plan = crate::migrate::MigrationPlan::new(files, records)?;
            if plan.is_clean() {
                writeln!(out, "Migration ledger matches {} file(s).", plan.applied())
                    .map_err(io_diagnostic)?;
                let pending = plan.pending(None).len();
                if pending > 0 {
                    writeln!(out, "{pending} file(s) are pending.").map_err(io_diagnostic)?;
                }
                return Ok(ExitCode::Success);
            }
            for entry in plan.drifted() {
                name_mismatch(err, "drifted", entry)?;
            }
            for entry in plan.missing() {
                name_mismatch(err, "missing", entry)?;
            }
            return Ok(ExitCode::Findings);
        }
    }
    Ok(ExitCode::Success)
}

/// Arguments for the offline SQL linter (`044-sql-linter-and-safety-analyzer`).
#[derive(Debug, Args, Clone)]
pub struct LintArgs {
    /// Files or directories to lint. Use `-` for standard input.
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,
    /// Output format: table, json or sarif.
    #[arg(short = 'f', long, value_enum, default_value = "table")]
    pub format: CliLintFormat,
    /// Hide findings below this severity.
    #[arg(long = "min-severity", value_enum, default_value = "info")]
    pub min_severity: CliLintSeverity,
    /// Exit 1 when any finding reaches this severity.
    #[arg(long = "fail-on", value_enum, default_value = "error")]
    pub fail_on: CliLintFailOn,
    /// Write the report to a file instead of standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
}

/// Output format for `ignatius lint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliLintFormat {
    Table,
    Json,
    Sarif,
}

/// Minimum displayed severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliLintSeverity {
    Info,
    Warning,
    Error,
}

impl From<CliLintSeverity> for crate::lint::LintSeverity {
    fn from(value: CliLintSeverity) -> Self {
        match value {
            CliLintSeverity::Info => Self::Info,
            CliLintSeverity::Warning => Self::Warning,
            CliLintSeverity::Error => Self::Error,
        }
    }
}

/// When `ignatius lint` should exit 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliLintFailOn {
    Never,
    Info,
    Warning,
    Error,
}

impl CliLintFailOn {
    const fn threshold(self) -> Option<crate::lint::LintSeverity> {
        match self {
            Self::Never => None,
            Self::Info => Some(crate::lint::LintSeverity::Info),
            Self::Warning => Some(crate::lint::LintSeverity::Warning),
            Self::Error => Some(crate::lint::LintSeverity::Error),
        }
    }
}

fn run_lint(args: &LintArgs, out: &mut impl Write) -> Result<ExitCode, Diagnostic> {
    if args.paths.is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "no SQL path was provided",
            "linting SQL",
        )
        .next_action("pass a file, a directory, or `-` for standard input"));
    }

    let mut report = crate::lint::LintReport::default();
    let mut stdin_seen = false;
    let mut files = Vec::new();
    for path in &args.paths {
        if path.as_os_str() == "-" {
            if stdin_seen {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "standard input was requested more than once",
                    "linting SQL",
                ));
            }
            stdin_seen = true;
            use std::io::Read as _;
            let mut sql = String::new();
            std::io::stdin()
                .take(crate::lint::MAX_FILE_BYTES as u64 + 1)
                .read_to_string(&mut sql)
                .map_err(io_diagnostic)?;
            if sql.len() > crate::lint::MAX_FILE_BYTES {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "standard input is over the 1 MiB lint bound",
                    "linting SQL",
                ));
            }
            report.extend(crate::lint::lint_source(None, &sql));
        } else {
            files.push(path.clone());
        }
    }
    if !files.is_empty() {
        report.extend(crate::lint::lint_paths(&files)?);
    }

    let failed = args
        .fail_on
        .threshold()
        .is_some_and(|threshold| report.meets(threshold));
    let display_threshold = crate::lint::LintSeverity::from(args.min_severity);
    report.retain_at_or_above(display_threshold);
    let rendered = match args.format {
        CliLintFormat::Table => crate::lint::render_table(&report),
        CliLintFormat::Json => crate::lint::render_json(&report).map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                format!("failed to serialize lint report: {error}"),
                "formatting lint findings",
            )
        })?,
        CliLintFormat::Sarif => crate::lint::render_sarif(&report).map_err(|error| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                format!("failed to serialize SARIF report: {error}"),
                "formatting lint findings",
            )
        })?,
    };
    if let Some(destination) = args.output.as_ref() {
        if destination.exists() && !args.force {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "refusing to overwrite existing file {}",
                    destination.display()
                ),
                "writing the lint report",
            )
            .likely_cause("the output file already exists")
            .next_action("pass --force to replace it"));
        }
        write_report_atomic(destination, &rendered)?;
    } else {
        write!(out, "{rendered}").map_err(io_diagnostic)?;
    }

    if failed {
        return Ok(ExitCode::Findings);
    }
    Ok(ExitCode::Success)
}

/// Arguments for the crash recovery command (`043-session-state-and-crash-recovery`).
#[derive(Debug, Args, Clone)]
pub struct RecoveryArgs {
    #[command(subcommand)]
    pub action: RecoveryAction,
}

/// Actions available for the recovery command.
#[derive(Debug, Subcommand, Clone)]
pub enum RecoveryAction {
    /// Report whether an unrecovered session journal exists.
    Status {
        /// Output format: table or json.
        #[arg(short = 'f', long, value_enum, default_value = "table")]
        format: CliRecoveryStatusFormat,
    },
    /// Print the recovered buffers without deleting the journal.
    Restore {
        /// Output format: sql or json.
        #[arg(short = 'f', long, value_enum, default_value = "sql")]
        format: CliRecoveryRestoreFormat,
    },
    /// Delete the recovery journal when no workbench is using the slot.
    Discard,
}

/// Output representation for `recovery status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliRecoveryStatusFormat {
    Table,
    Json,
}

/// Output representation for `recovery restore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliRecoveryRestoreFormat {
    Sql,
    Json,
}

#[derive(serde::Serialize)]
struct RecoveryStatusReport<'a> {
    present: bool,
    clean_exit: bool,
    session_id: &'a str,
    started_at: &'a str,
    saved_at: &'a str,
    recoverable_buffers: usize,
    unsaved_buffers: usize,
    truncated_buffers: usize,
}

fn run_recovery(
    args: &RecoveryArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let recovery_dir = paths.data_dir.join(crate::recovery::RECOVERY_DIR_NAME);

    match &args.action {
        RecoveryAction::Status { format } => {
            let Some(journal) = crate::recovery::RecoveryJournal::load_from_disk(&recovery_dir)?
            else {
                match format {
                    CliRecoveryStatusFormat::Json => {
                        writeln!(out, r#"{{"present":false}}"#).map_err(io_diagnostic)?;
                    }
                    CliRecoveryStatusFormat::Table => {
                        writeln!(out, "No session recovery journal.").map_err(io_diagnostic)?;
                    }
                }
                return Ok(ExitCode::Success);
            };

            let report = RecoveryStatusReport {
                present: true,
                clean_exit: journal.clean_exit,
                session_id: &journal.session_id,
                started_at: &journal.started_at,
                saved_at: &journal.saved_at,
                recoverable_buffers: journal.recoverable_buffer_count(),
                unsaved_buffers: journal.unsaved_buffer_count(),
                truncated_buffers: journal.truncated_buffer_count(),
            };

            match format {
                CliRecoveryStatusFormat::Json => {
                    let json = serde_json::to_string_pretty(&report).map_err(|e| {
                        Diagnostic::new(
                            DiagnosticKind::Usage,
                            format!("failed to serialize recovery status: {e}"),
                            "formatting recovery status",
                        )
                    })?;
                    writeln!(out, "{json}").map_err(io_diagnostic)?;
                }
                CliRecoveryStatusFormat::Table => {
                    if journal.clean_exit {
                        writeln!(out, "Last session exited cleanly; nothing to recover.")
                            .map_err(io_diagnostic)?;
                    } else if journal.has_recoverable_content() {
                        writeln!(
                            out,
                            "Unrecovered session from {} ({}).",
                            journal.started_at,
                            journal.saved_when()
                        )
                        .map_err(io_diagnostic)?;
                        writeln!(
                            out,
                            "{} buffer(s), {} unsaved scratch, {} truncated.",
                            journal.recoverable_buffer_count(),
                            journal.unsaved_buffer_count(),
                            journal.truncated_buffer_count()
                        )
                        .map_err(io_diagnostic)?;
                    } else {
                        writeln!(out, "A journal exists but holds nothing worth recovering.")
                            .map_err(io_diagnostic)?;
                    }
                }
            }
        }
        RecoveryAction::Restore { format } => {
            let Some(journal) = crate::recovery::RecoveryJournal::load_from_disk(&recovery_dir)?
            else {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "no session recovery journal exists",
                    "restoring a crash session",
                )
                .likely_cause("the previous session exited cleanly or the journal was discarded")
                .next_action("run `ignatius recovery status` to confirm"));
            };
            if !journal.has_recoverable_content() {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    "the session recovery journal holds nothing worth restoring",
                    "restoring a crash session",
                )
                .likely_cause("the last session exited cleanly or the buffers were empty")
                .next_action("run `ignatius recovery discard` to remove the journal"));
            }

            match format {
                CliRecoveryRestoreFormat::Json => {
                    let json = serde_json::to_string_pretty(&journal).map_err(|e| {
                        Diagnostic::new(
                            DiagnosticKind::Usage,
                            format!("failed to serialize recovered session: {e}"),
                            "formatting recovered session",
                        )
                    })?;
                    writeln!(out, "{json}").map_err(io_diagnostic)?;
                }
                CliRecoveryRestoreFormat::Sql => {
                    let mut emitted = false;
                    for (index, buffer) in journal.buffers.iter().enumerate() {
                        if buffer.sql.trim().is_empty() {
                            continue;
                        }
                        emitted = true;
                        let location = buffer
                            .file_path
                            .as_ref()
                            .map_or_else(String::new, |path| format!(" ({})", path.display()));
                        writeln!(
                            out,
                            "-- ---- buffer {}: {}{} ----",
                            index + 1,
                            buffer.title,
                            location
                        )
                        .map_err(io_diagnostic)?;
                        if buffer.truncated {
                            writeln!(
                                out,
                                "-- recovery captured at most {} bytes from the source. The tail was not retained.",
                                crate::recovery::MAX_RECOVERED_BUFFER_BYTES
                            )
                            .map_err(io_diagnostic)?;
                        }
                        writeln!(out, "{}", buffer.sql).map_err(io_diagnostic)?;
                    }
                    if emitted {
                        writeln!(
                            err,
                            "Recovered SQL was written to standard output. The journal is still on disk."
                        )
                        .map_err(io_diagnostic)?;
                        writeln!(
                            err,
                            "After saving what you need and closing any workbench using this data directory, run `ignatius recovery discard`."
                        )
                        .map_err(io_diagnostic)?;
                    } else {
                        writeln!(
                            err,
                            "No SQL buffers were emitted. Use `ignatius recovery restore --format json` to preserve blank file-backed tabs."
                        )
                        .map_err(io_diagnostic)?;
                        writeln!(err, "The journal is still on disk.").map_err(io_diagnostic)?;
                    }
                }
            }
        }
        RecoveryAction::Discard => {
            if crate::recovery::discard_idle_journal(&recovery_dir)? {
                writeln!(out, "Discarded the session recovery journal.").map_err(io_diagnostic)?;
            } else {
                writeln!(out, "No session recovery journal to discard.").map_err(io_diagnostic)?;
            }
        }
    }

    Ok(ExitCode::Success)
}

fn write_metacommand_help(
    request: &QueryRequest<'_>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let set = crate::metacommand::help_result();
    if let Some(destination) = request.output {
        let mut writer = output::StreamWriter::new(request.options.clone())?;
        let mut export = crate::query::export::Export::create(destination, request.force)?;
        writer
            .columns(export.writer(), set.columns.clone())
            .map_err(io_diagnostic)?;
        for row in &set.rows {
            writer.row(export.writer(), row).map_err(io_diagnostic)?;
            export.count_row();
        }
        let finished = export.finish()?;
        writeln!(
            err,
            "Exported {} row(s) to {}",
            finished.rows,
            finished.path.display()
        )
        .map_err(io_diagnostic)?;
        return Ok(ExitCode::Success);
    }
    let execution = crate::query::result::Execution {
        job: crate::query::result::JobId(0),
        statements: vec![crate::query::result::StatementResult {
            result_set: Some(set),
            rows_affected: None,
            elapsed: std::time::Duration::ZERO,
            notices: Vec::new(),
        }],
        status: crate::query::result::ExecutionStatus::Succeeded,
        elapsed: std::time::Duration::ZERO,
        error: None,
        transaction: crate::query::result::TransactionState::Autocommit,
        notice_report: crate::query::result::NoticeReport::default(),
    };
    write_query_execution(out, err, &execution, &request.options)
}

/// Section filter for logical replication and slot safety reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliReplicationSection {
    /// Include publications, subscriptions, and replication slots.
    #[default]
    All,
    /// Include logical publications only.
    Publications,
    /// Include logical subscriptions only.
    Subscriptions,
    /// Include replication slots and WAL retention risk only.
    Slots,
}

impl From<CliReplicationSection> for crate::replication::ReplicationSection {
    fn from(val: CliReplicationSection) -> Self {
        match val {
            CliReplicationSection::All => Self::All,
            CliReplicationSection::Publications => Self::Publications,
            CliReplicationSection::Subscriptions => Self::Subscriptions,
            CliReplicationSection::Slots => Self::Slots,
        }
    }
}

/// Arguments for the `replication` command.
#[derive(Debug, Args, Clone)]
pub struct ReplicationArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Report section to display (all, publications, subscriptions, slots).
    #[arg(short = 's', long, value_enum, default_value_t = CliReplicationSection::All)]
    pub section: CliReplicationSection,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Section filter for server configuration, HBA, and infrastructure reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliClusterSection {
    /// Include all sections: settings, HBA rules, extensions, tablespaces, and FDWs.
    #[default]
    All,
    /// Server configuration parameters (`pg_settings`).
    Settings,
    /// Host-based authentication rules (`pg_hba_file_rules`).
    Hba,
    /// Installed and available extensions (`pg_available_extensions`).
    Extensions,
    /// Cluster tablespaces (`pg_tablespace`).
    Tablespaces,
    /// Foreign data wrappers and foreign servers.
    Fdw,
}

impl From<CliClusterSection> for crate::cluster::ClusterSection {
    fn from(val: CliClusterSection) -> Self {
        match val {
            CliClusterSection::All => Self::All,
            CliClusterSection::Settings => Self::Settings,
            CliClusterSection::Hba => Self::Hba,
            CliClusterSection::Extensions => Self::Extensions,
            CliClusterSection::Tablespaces => Self::Tablespaces,
            CliClusterSection::Fdw => Self::Fdw,
        }
    }
}

/// Arguments for the `cluster` command.
#[derive(Debug, Args, Clone)]
pub struct ClusterArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Report section to display (all, settings, hba, extensions, tablespaces, fdw).
    #[arg(short = 's', long, value_enum, default_value_t = CliClusterSection::All)]
    pub section: CliClusterSection,
    /// Show only settings modified from default or pending restart.
    #[arg(long)]
    pub modified_only: bool,
    /// Case-insensitive substring filter applied across matching entries.
    #[arg(long, value_name = "TEXT")]
    pub filter: Option<String>,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn connect_and_run<T, F, Fut>(
    target_arg: Option<&str>,
    connection: &ConnectionOptions,
    output: Option<&std::path::Path>,
    force: bool,
    paths: &Paths,
    purpose: ConnectFor,
    task: F,
) -> Result<T, Diagnostic>
where
    F: FnOnce(crate::postgres::session::Session) -> Fut,
    Fut: std::future::Future<Output = Result<T, Diagnostic>>,
{
    connect_and_run_with_config(
        target_arg,
        connection,
        output,
        force,
        paths,
        purpose,
        |session, _config| task(session),
    )
}

fn ensure_output_writable(output: Option<&Path>, force: bool) -> Result<(), Diagnostic> {
    if let Some(destination) = output
        && destination.exists()
        && !force
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("{} already exists", destination.display()),
            "opening the export destination",
        )
        .likely_cause("an export never replaces a file that is already there")
        .next_action("choose another path, or pass --force to replace it"));
    }
    output.map_or(Ok(()), |destination| {
        crate::query::export::Export::check_writable(destination, force)
    })
}

/// How a production refusal goes on after naming `--allow-write`.
const fn read_only_advice(held: bool) -> &'static str {
    if held {
        ", or --read-only to have the server refuse writes itself."
    } else {
        ". --read-only is not enough for this one: a script can switch it off, and \
         PostgreSQL runs some commands that change a server under it."
    }
}

/// Refuses statements that are not reads on a production target, unless the
/// caller allowed them, or asked for a read-only session that PostgreSQL holds
/// every one of them to.
///
/// Each of `sqls` must run once, and none after another in a session that the
/// other could have switched out of read-only. `bench` runs them repeatedly, so
/// it has [a check of its own](check_bench_production_write_guard).
fn refuse_production_write(
    target: &crate::connection::ConnectionTarget,
    allow_write: bool,
    sqls: &[&str],
) -> Result<(), Diagnostic> {
    if !target.environment.is_production() || allow_write {
        return Ok(());
    }
    let impact = sqls.iter().map(|sql| crate::query::classify_sql(sql)).max();
    let held = sqls
        .iter()
        .all(|sql| crate::query::read_only_session_binds(sql));
    match impact {
        Some(impact) if impact.needs_confirmation() && !(target.read_only && held) => Err(
            production_write_refusal(impact, &target.environment, sqls, read_only_advice(held)),
        ),
        _ => Ok(()),
    }
}

fn production_write_refusal(
    impact: crate::query::Impact,
    environment: &crate::connection::Environment,
    sqls: &[&str],
    read_only: &str,
) -> Diagnostic {
    let note =
        crate::query::legacy_only_note(sqls).map_or_else(String::new, |note| format!(". {note}"));
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!(
            "this statement {} and the target is classified as production{note}",
            impact.label()
        ),
        "checking a statement against the target's classification",
    )
    .likely_cause(
        "the connection was given --environment production, which refuses anything \
         that is not a read",
    )
    .next_action(format!(
        "pass --allow-write if that is what you meant{read_only} This check reads \
             leading keywords only and is not a security boundary: database permissions are."
    ))
    .technical("Impact", impact.label())
    .technical("Environment", environment.label())
}

fn resolve_target_for_run(
    target_arg: Option<&str>,
    connection: &ConnectionOptions,
    output: Option<&std::path::Path>,
    force: bool,
    paths: &Paths,
) -> Result<(config::Loaded, crate::connection::ConnectionTarget), Diagnostic> {
    ensure_output_writable(output, force)?;

    let loaded = config::load(paths)?;
    let (requested, conn_args) =
        resolve_target_and_profile(target_arg, connection, &loaded.config)?;
    let resolved = crate::connection::resolve(
        requested,
        &conn_args,
        &EnvSnapshot::from_process(),
        &loaded.config.connection,
    )?;
    Ok((loaded, resolved))
}

fn connect_and_run_resolved<T, F, Fut>(
    resolved: crate::connection::ConnectionTarget,
    config: config::Config,
    purpose: ConnectFor,
    task: F,
) -> Result<T, Diagnostic>
where
    F: FnOnce(crate::postgres::session::Session, config::Config) -> Fut,
    Fut: std::future::Future<Output = Result<T, Diagnostic>>,
{
    let target = authenticate_target(resolved, &config)?;

    runtime()?.block_on(async {
        let session = purpose.connect(&target, &config).await?;
        task(session, config).await
    })
}

fn connect_and_run_with_config<T, F, Fut>(
    target_arg: Option<&str>,
    connection: &ConnectionOptions,
    output: Option<&std::path::Path>,
    force: bool,
    paths: &Paths,
    purpose: ConnectFor,
    task: F,
) -> Result<T, Diagnostic>
where
    F: FnOnce(crate::postgres::session::Session, config::Config) -> Fut,
    Fut: std::future::Future<Output = Result<T, Diagnostic>>,
{
    let (loaded, resolved) = resolve_target_for_run(target_arg, connection, output, force, paths)?;
    connect_and_run_resolved(resolved, loaded.config, purpose, task)
}

fn write_report_output(
    mut rendered: String,
    output: Option<&std::path::Path>,
    force: bool,
    label: &str,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }
    if let Some(destination) = output {
        let mut export = crate::query::export::Export::create(destination, force)?;
        export
            .writer()
            .write_all(rendered.as_bytes())
            .map_err(io_diagnostic)?;
        let _ = export.finish()?;
        writeln!(err, "{label} written to {}", destination.display()).map_err(io_diagnostic)?;
    } else {
        out.write_all(rendered.as_bytes()).map_err(io_diagnostic)?;
    }
    Ok(ExitCode::Success)
}

fn filter_replication_report(
    report: &crate::replication::ReplicationReport,
    section: crate::replication::ReplicationSection,
) -> crate::replication::ReplicationReport {
    use crate::replication::ReplicationSection;
    if section == ReplicationSection::All {
        return report.clone();
    }
    crate::replication::ReplicationReport {
        publications: if section == ReplicationSection::Publications {
            report.publications.clone()
        } else {
            Vec::new()
        },
        subscriptions: if section == ReplicationSection::Subscriptions {
            report.subscriptions.clone()
        } else {
            Vec::new()
        },
        slots: if section == ReplicationSection::Slots {
            report.slots.clone()
        } else {
            Vec::new()
        },
        publications_truncated: section == ReplicationSection::Publications
            && report.publications_truncated,
        subscriptions_truncated: section == ReplicationSection::Subscriptions
            && report.subscriptions_truncated,
        slots_truncated: section == ReplicationSection::Slots && report.slots_truncated,
        subscription_access_restricted: section == ReplicationSection::Subscriptions
            && report.subscription_access_restricted,
    }
}

fn run_replication(
    args: &ReplicationArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let report = connect_and_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
        ConnectFor::Reading,
        |session| async move {
            let result = session.replication_overview().await;
            drop(session);
            result
        },
    )?;

    let section = crate::replication::ReplicationSection::from(args.section);
    let rendered = match args.format {
        CliTelemetryFormat::Table => report.render_table(section),
        CliTelemetryFormat::Plain => report.render_plain(section),
        CliTelemetryFormat::Json => filter_replication_report(&report, section).render_json(),
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Replication report",
        out,
        err,
    )
}

fn filter_cluster_report(
    report: &crate::cluster::ClusterReport,
    section: crate::cluster::ClusterSection,
    modified_only: bool,
    filter: Option<&str>,
) -> crate::cluster::ClusterReport {
    use crate::cluster::ClusterSection;
    let include = |target: ClusterSection| section == ClusterSection::All || section == target;
    crate::cluster::ClusterReport {
        settings: if include(ClusterSection::Settings) {
            report
                .filtered_settings(modified_only, filter)
                .into_iter()
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        hba_rules: if include(ClusterSection::Hba) {
            report
                .filtered_hba_rules(filter)
                .into_iter()
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        extensions: if include(ClusterSection::Extensions) {
            report
                .filtered_extensions(filter)
                .into_iter()
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        tablespaces: if include(ClusterSection::Tablespaces) {
            report
                .filtered_tablespaces(filter)
                .into_iter()
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        fdws: if include(ClusterSection::Fdw) {
            report.filtered_fdws(filter).into_iter().cloned().collect()
        } else {
            Vec::new()
        },
        truncated_settings: include(ClusterSection::Settings) && report.truncated_settings,
        truncated_hba_rules: include(ClusterSection::Hba) && report.truncated_hba_rules,
        truncated_extensions: include(ClusterSection::Extensions) && report.truncated_extensions,
        truncated_tablespaces: include(ClusterSection::Tablespaces) && report.truncated_tablespaces,
        truncated_fdws: include(ClusterSection::Fdw) && report.truncated_fdws,
        truncated_foreign_servers: include(ClusterSection::Fdw) && report.truncated_foreign_servers,
        hba_access_restricted: include(ClusterSection::Hba) && report.hba_access_restricted,
    }
}

fn run_cluster(
    args: &ClusterArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let report = connect_and_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
        ConnectFor::Reading,
        |session| async move {
            let result = session.cluster_overview().await;
            drop(session);
            result
        },
    )?;

    let section = crate::cluster::ClusterSection::from(args.section);
    let filter = args.filter.as_deref();
    let rendered = match args.format {
        CliTelemetryFormat::Table => report.render_table(section, args.modified_only, filter),
        CliTelemetryFormat::Plain => report.render_plain(section, args.modified_only, filter),
        CliTelemetryFormat::Json => {
            filter_cluster_report(&report, section, args.modified_only, filter).render_json()
        }
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Cluster report",
        out,
        err,
    )
}

/// Arguments for the `browse` command.
#[derive(Debug, Args, Clone)]
pub struct BrowseArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Target table name in `table` or `schema.table` form (defaults to `public`).
    #[arg(short = 't', long, value_name = "SCHEMA.TABLE")]
    pub table: String,
    /// Maximum rows per page (clamped to 1..=500).
    #[arg(long, value_name = "N", default_value_t = crate::crud::DEFAULT_PAGE_SIZE)]
    pub page_size: usize,
    /// Optional primary sort column applied ahead of primary-key tie-breakers.
    #[arg(long, value_name = "COLUMN")]
    pub sort: Option<String>,
    /// Sort in descending order instead of ascending.
    #[arg(long)]
    pub desc: bool,
    /// Keyset cursor primary-key value(s) to continue from.
    ///
    /// The `next_cursor` and `prev_cursor` lines print these flags, ready to paste into
    /// bash or zsh. Repeat the other flags of the command, such as `--sort`, too.
    ///
    /// Pass one `--after` per value, or join a composite key with commas. A single
    /// `--after` for a single-column key keeps commas inside the value; repeat
    /// `--after` when a value in a composite key contains a comma.
    /// Of a table with inheritance children, whose rows can share a key, pass every
    /// printed value: the key, tableoid and ctid.
    #[arg(long, value_name = "VALUE")]
    pub after: Vec<String>,
    /// Step backward from the keyset cursor (`PageDirection::Prev`).
    #[arg(long)]
    pub prev: bool,
    /// Optional validated SQL `WHERE` filter predicate.
    #[arg(long, value_name = "SQL_PREDICATE")]
    pub filter: Option<String>,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn parse_browse_table_name(raw: &str) -> Result<(String, String), Diagnostic> {
    let usage = |message: String, next: &'static str| {
        Diagnostic::new(DiagnosticKind::Usage, message, "parsing browse table name")
            .next_action(next)
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(usage(
            "table name cannot be empty".to_owned(),
            "pass --table <table> or --table <schema>.<table>",
        ));
    }

    let (schema, table) =
        crate::query::identifiers::parse_object_name(trimmed).map_err(|error| {
            usage(
                format!("--table must be <table> or <schema>.<table>: {raw} ({error})"),
                "pass a table name such as users, public.users, or \"my.table\"",
            )
        })?;

    // parse_object_name intentionally preserves stray quotes and trailing dots
    // inside unquoted names; browse requires strictly <table> or
    // <schema>.<table> with quotes enclosing any dot or double quote.
    let reject_unquoted = |part: &str| {
        if part.contains('"') || part.contains('.') {
            Err(usage(
                format!("--table must be <table> or <schema>.<table>: {raw}"),
                "quote any identifier part that contains a dot or double quote",
            ))
        } else {
            Ok(())
        }
    };
    if let Some(first) = schema.as_deref() {
        let rest = if trimmed.starts_with('"') {
            let (_, after) = crate::query::identifiers::take_quoted_part(trimmed).map_err(|e| {
                usage(
                    format!("--table must be <table> or <schema>.<table>: {raw} ({e})"),
                    "close the quoted identifier",
                )
            })?;
            after
                .trim_start()
                .strip_prefix('.')
                .map_or("", str::trim_start)
        } else {
            reject_unquoted(first)?;
            trimmed
                .split_once('.')
                .map_or("", |(_, tail)| tail.trim_start())
        };
        if !rest.starts_with('"') {
            reject_unquoted(&table)?;
        }
        Ok((first.to_owned(), table))
    } else {
        if !trimmed.starts_with('"') {
            reject_unquoted(&table)?;
        }
        Ok(("public".to_owned(), table))
    }
}

/// Splits a trailing `,tableoid,(block,item)` row address from a joined cursor.
fn split_row_address(raw: &str) -> Option<(&str, &str, &str)> {
    let without_paren = raw.strip_suffix(')')?;
    let (before_ctid, ctid_inner) = without_paren.rsplit_once(",(")?;
    let (block, item) = ctid_inner.split_once(',')?;
    if block.is_empty()
        || item.is_empty()
        || !block.bytes().all(|b| b.is_ascii_digit())
        || !item.bytes().all(|b| b.is_ascii_digit())
        || block.parse::<u32>().is_err()
        || item.parse::<u16>().is_err()
    {
        return None;
    }
    let (key, tableoid) = before_ctid.rsplit_once(',')?;
    if tableoid.is_empty()
        || !tableoid.bytes().all(|b| b.is_ascii_digit())
        || tableoid.parse::<u32>().is_err()
    {
        return None;
    }
    let ctid = &raw[before_ctid.len() + 1..];
    Some((key, tableoid, ctid))
}

/// The cursor that `--after` names: a key, or a key with the address of its row.
fn browse_cursor(
    mut pk_columns: Vec<String>,
    reach: crate::crud::KeyReach,
    after: &[String],
) -> crate::crud::KeysetCursor {
    let values = if after.len() == 1 {
        let raw = after[0].as_str();
        let addressed = if reach.is_addressed() {
            split_row_address(raw)
        } else {
            None
        };
        if let Some((key, tableoid, ctid)) = addressed {
            let mut parts = if pk_columns.len() == 1 {
                vec![key.to_owned()]
            } else {
                key.split(',').map(str::to_owned).collect()
            };
            parts.push(tableoid.to_owned());
            parts.push(ctid.to_owned());
            parts
        } else if pk_columns.len() > 1 {
            raw.split(',').map(str::to_owned).collect()
        } else {
            vec![raw.to_owned()]
        }
    } else {
        after.to_vec()
    };
    if reach.is_addressed() && values.len() == pk_columns.len() + crate::crud::ROW_ADDRESS.len() {
        pk_columns.extend(crate::crud::ROW_ADDRESS.map(str::to_owned));
    }
    crate::crud::KeysetCursor {
        pk_columns,
        pk_values: values.into_iter().map(Some).collect(),
        sort: None,
    }
}

fn run_browse(
    args: &BrowseArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let (schema, table) = parse_browse_table_name(&args.table)?;
    let sort_order = if args.desc {
        crate::crud::SortOrder::Desc
    } else {
        crate::crud::SortOrder::Asc
    };
    let direction = if args.prev {
        crate::crud::PageDirection::Prev
    } else {
        crate::crud::PageDirection::Next
    };

    let progress = &mut *err;
    let result = connect_and_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
        ConnectFor::OwnWork,
        |session| async move {
            let cancellation = crate::postgres::session::StatementCancellation::new();
            let mut req = crate::crud::BrowseRequest::new(&schema, &table);
            req.sort_column = args.sort.clone();
            req.sort_order = sort_order;
            req.page_size = args.page_size;
            req.direction = direction;
            req.filter_predicate = args.filter.clone();

            cancel_on_ctrl_c(progress, &cancellation, "the server", async {
                if !args.after.is_empty() {
                    let mut probe = crate::crud::BrowseRequest::new(&schema, &table);
                    probe.page_size = 1;
                    let probe_res = session
                        .run_cancellable(&cancellation, session.browse_table_page(&probe))
                        .await?;
                    req.columns = probe_res.page.columns;
                    req.pk_columns = probe_res.page.pk_columns.clone();
                    req.cursor = Some(browse_cursor(
                        probe_res.page.pk_columns,
                        probe_res.page.key_reach,
                        &args.after,
                    ));
                }

                session
                    .run_cancellable(&cancellation, session.browse_table_page(&req))
                    .await
            })
            .await
        },
    )?;

    let rendered = match args.format {
        CliTelemetryFormat::Table => result.page.render_table(),
        CliTelemetryFormat::Plain => result.page.render_plain(),
        CliTelemetryFormat::Json => result.page.render_json(),
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Browse page",
        out,
        err,
    )
}

/// Arguments for the `plan-diff` command.
#[derive(Debug, Args, Clone)]
pub struct PlanDiffArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Baseline SQL statement (A).
    #[arg(short = 'a', long, value_name = "SQL")]
    pub baseline: Option<String>,
    /// Read baseline SQL statement (A) from a file. Use `-` for standard input.
    #[arg(long, value_name = "PATH")]
    pub baseline_file: Option<PathBuf>,
    /// Optional candidate SQL statement (B) to compare against the baseline.
    #[arg(short = 'b', long, value_name = "SQL")]
    pub candidate: Option<String>,
    /// Optional path to read candidate SQL statement (B) from. Use `-` for standard input.
    #[arg(long, value_name = "PATH")]
    pub candidate_file: Option<PathBuf>,
    /// Run `EXPLAIN (ANALYZE, BUFFERS, WAL, SETTINGS, FORMAT JSON)` inside `BEGIN ... ROLLBACK`.
    #[arg(long)]
    pub analyze: bool,
    /// Output representation format: table (default), json, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    /// Allow --analyze of a statement that writes when the target is classified
    /// as production.
    ///
    /// ANALYZE runs the statement. It is rolled back, but holds its locks until then.
    #[arg(long)]
    pub allow_write: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn read_non_empty_sql_input(
    inline: Option<&str>,
    file: Option<&Path>,
    role: &str,
    inline_flag: &str,
    file_flag: &str,
    required: bool,
) -> Result<Option<String>, Diagnostic> {
    let sql = match (inline, file) {
        (Some(_), Some(_)) => {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!("cannot specify both {inline_flag} and {file_flag}"),
                format!("reading {role} SQL"),
            )
            .next_action(format!(
                "pass either {inline_flag} or {file_flag}, not both"
            )));
        }
        (None, None) => {
            if required {
                return Err(Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("{role} SQL is required"),
                    format!("reading {role} SQL"),
                )
                .next_action(format!("pass {inline_flag} <SQL> or {file_flag} <PATH>")));
            }
            return Ok(None);
        }
        (Some(sql), None) => sql.to_owned(),
        (None, Some(path)) => read_sql(None, Some(path))?,
    };

    if sql.trim().is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("{role} SQL cannot be empty"),
            format!("reading {role} SQL"),
        )
        .next_action(format!(
            "provide a non-empty SQL statement via {inline_flag} or {file_flag}"
        )));
    }

    Ok(Some(sql))
}

fn resolve_plan_diff_inputs(args: &PlanDiffArgs) -> Result<(String, Option<String>), Diagnostic> {
    let baseline = read_non_empty_sql_input(
        args.baseline.as_deref(),
        args.baseline_file.as_deref(),
        "baseline",
        "-a/--baseline",
        "--baseline-file",
        true,
    )?
    .ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            "baseline SQL is required",
            "reading baseline SQL",
        )
    })?;

    let candidate = read_non_empty_sql_input(
        args.candidate.as_deref(),
        args.candidate_file.as_deref(),
        "candidate",
        "-b/--candidate",
        "--candidate-file",
        false,
    )?;

    Ok((baseline, candidate))
}

enum PlanDiffOutput {
    Single(Box<crate::plandiff::PlanSnapshot>),
    Diff(Box<crate::plandiff::PlanDiffReport>),
}

fn format_opt_ms(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |ms| format!("{ms:.3}"))
}

fn format_opt_pct(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |pct| format!("{pct:.1}%"))
}

fn render_plan_snapshot_table(snapshot: &crate::plandiff::PlanSnapshot) -> String {
    use std::fmt::Write as _;

    let mut out = String::new();
    let _ = writeln!(
        out,
        "EXTENDED EXPLAIN SNAPSHOT: {}",
        crate::query::sanitize_for_display(&snapshot.label)
    );
    let _ = writeln!(
        out,
        "Mode: {}",
        if snapshot.analyzed {
            "EXPLAIN (ANALYZE, BUFFERS, WAL, SETTINGS)"
        } else {
            "EXPLAIN (ESTIMATE, VERBOSE, SETTINGS)"
        }
    );
    out.push('\n');

    let _ = writeln!(out, "{:<24}  {:>18}", "METRIC", "VALUE");
    let _ = writeln!(out, "{}", "-".repeat(44));
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Analyzed",
        if snapshot.analyzed { "yes" } else { "no" }
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Planning Time (ms)",
        format_opt_ms(snapshot.planning_time_ms)
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Execution Time (ms)",
        format_opt_ms(snapshot.execution_time_ms)
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18.2}",
        "Startup Cost", snapshot.startup_cost
    );
    let _ = writeln!(out, "{:<24}  {:>18.2}", "Total Cost", snapshot.total_cost);
    let _ = writeln!(out, "{:<24}  {:>18}", "Plan Rows", snapshot.plan_rows);
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Actual Rows",
        snapshot
            .actual_rows
            .map_or_else(|| "-".to_owned(), |v| v.to_string())
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Shared Hit Blocks", snapshot.shared_hit_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Shared Read Blocks", snapshot.shared_read_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Shared Dirtied Blocks", snapshot.shared_dirtied_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Shared Written Blocks", snapshot.shared_written_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Local Hit Blocks", snapshot.local_hit_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Local Read Blocks", snapshot.local_read_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Temp Read Blocks", snapshot.temp_read_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Temp Written Blocks", snapshot.temp_written_blocks
    );
    let _ = writeln!(
        out,
        "{:<24}  {:>18}",
        "Buffer Hit Ratio",
        format_opt_pct(snapshot.buffer_hit_ratio_pct)
    );
    let _ = writeln!(out, "{:<24}  {:>18}", "WAL Records", snapshot.wal_records);
    let _ = writeln!(out, "{:<24}  {:>18}", "WAL FPI", snapshot.wal_fpi);
    let _ = writeln!(out, "{:<24}  {:>18}", "WAL Bytes", snapshot.wal_bytes);

    if !snapshot.settings.is_empty() {
        out.push_str("\nNON-DEFAULT PLANNER SETTINGS\n");
        for (k, v) in &snapshot.settings {
            let _ = writeln!(
                out,
                "  {} = {}",
                crate::query::sanitize_for_display(k),
                crate::query::sanitize_for_display(v)
            );
        }
    }

    if !snapshot.nodes.is_empty() {
        out.push_str("\nPLAN NODES\n");
        let _ = writeln!(
            out,
            "{:<8}  {:<24}  {:<18}  {:>10}  {:>10}  {:>10}  {:>10}",
            "PATH", "NODE", "TARGET", "COST", "ROWS", "TIME(ms)", "WAL(B)"
        );
        let _ = writeln!(out, "{}", "-".repeat(100));
        for node in &snapshot.nodes {
            let target = node
                .index_name
                .as_deref()
                .or(node.relation_name.as_deref())
                .unwrap_or("-");
            let rows = node
                .actual_rows
                .map_or_else(|| node.plan_rows.to_string(), |r| r.to_string());
            let _ = writeln!(
                out,
                "{:<8}  {:<24}  {:<18}  {:>10.2}  {:>10}  {:>10}  {:>10}",
                node.path,
                crate::query::sanitize_for_display(&node.node_type),
                crate::query::value::aligned(&crate::query::sanitize_for_display(target)),
                node.total_cost,
                rows,
                format_opt_ms(node.actual_total_time_ms),
                node.wal_bytes
            );
        }
    }

    out
}

fn render_plan_snapshot_plain(snapshot: &crate::plandiff::PlanSnapshot) -> String {
    use std::fmt::Write as _;

    let mut out = String::new();
    let _ = writeln!(
        out,
        "label={}",
        crate::query::sanitize_for_display(&snapshot.label)
    );
    let _ = writeln!(out, "analyzed={}", snapshot.analyzed);
    let _ = writeln!(
        out,
        "planning_time_ms={}",
        format_opt_ms(snapshot.planning_time_ms)
    );
    let _ = writeln!(
        out,
        "execution_time_ms={}",
        format_opt_ms(snapshot.execution_time_ms)
    );
    let _ = writeln!(
        out,
        "cost: startup={:.2} total={:.2} plan_rows={} actual_rows={}",
        snapshot.startup_cost,
        snapshot.total_cost,
        snapshot.plan_rows,
        snapshot
            .actual_rows
            .map_or_else(|| "-".to_owned(), |v| v.to_string())
    );
    let _ = writeln!(
        out,
        "buffers: shared_hit={} shared_read={} shared_dirtied={} shared_written={} local_hit={} local_read={} temp_read={} temp_written={} hit_ratio={}",
        snapshot.shared_hit_blocks,
        snapshot.shared_read_blocks,
        snapshot.shared_dirtied_blocks,
        snapshot.shared_written_blocks,
        snapshot.local_hit_blocks,
        snapshot.local_read_blocks,
        snapshot.temp_read_blocks,
        snapshot.temp_written_blocks,
        format_opt_pct(snapshot.buffer_hit_ratio_pct)
    );
    let _ = writeln!(
        out,
        "wal: records={} fpi={} bytes={}",
        snapshot.wal_records, snapshot.wal_fpi, snapshot.wal_bytes
    );
    for (k, v) in &snapshot.settings {
        let _ = writeln!(
            out,
            "setting: {}={}",
            crate::query::sanitize_for_display(k),
            crate::query::sanitize_for_display(v)
        );
    }
    for node in &snapshot.nodes {
        let target = node
            .index_name
            .as_deref()
            .or(node.relation_name.as_deref())
            .unwrap_or("-");
        let _ = writeln!(
            out,
            "node[{}]: type={} target={} cost={:.2} plan_rows={} actual_rows={} time_ms={} shared_hit={} shared_read={} temp_written={} wal_bytes={}",
            node.path,
            crate::query::sanitize_for_display(&node.node_type),
            crate::query::sanitize_for_display(target),
            node.total_cost,
            node.plan_rows,
            node.actual_rows
                .map_or_else(|| "-".to_owned(), |r| r.to_string()),
            format_opt_ms(node.actual_total_time_ms),
            node.shared_hit_blocks,
            node.shared_read_blocks,
            node.temp_written_blocks,
            node.wal_bytes
        );
    }
    out
}

fn run_plan_diff(
    args: &PlanDiffArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let (base_sql, cand_sql) = resolve_plan_diff_inputs(args)?;
    let analyze = args.analyze;

    let (loaded, resolved) = resolve_target_for_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
    )?;
    if analyze {
        // One transaction holds each statement, and its rollback also undoes a
        // change of the session's own settings.
        let sqls: Vec<&str> = std::iter::once(base_sql.as_str())
            .chain(cand_sql.as_deref())
            .collect();
        refuse_production_write(&resolved, args.allow_write, &sqls)?;
    }

    let progress = &mut *err;
    let outcome = connect_and_run_resolved(
        resolved,
        loaded.config,
        ConnectFor::OwnWork,
        |session, _cfg| async move {
            let cancellation = crate::postgres::session::StatementCancellation::new();
            let explain = |sql, label| {
                let plan = session.explain_extended(sql, analyze, label);
                session.run_cancellable(&cancellation, plan)
            };
            cancel_on_ctrl_c(progress, &cancellation, "the server", async {
                let base = explain(&base_sql, "Baseline (A)").await?;
                Ok(match &cand_sql {
                    Some(cand_sql) => {
                        let cand = explain(cand_sql, "Candidate (B)").await?;
                        PlanDiffOutput::Diff(Box::new(crate::plandiff::diff_plans(base, cand)))
                    }
                    None => PlanDiffOutput::Single(Box::new(base)),
                })
            })
            .await
        },
    )?;

    let rendered = match outcome {
        PlanDiffOutput::Diff(report) => match args.format {
            CliTelemetryFormat::Table => report.render_table(),
            CliTelemetryFormat::Plain => report.render_plain(),
            CliTelemetryFormat::Json => report.render_json(),
        },
        PlanDiffOutput::Single(snapshot) => match args.format {
            CliTelemetryFormat::Table => render_plan_snapshot_table(&snapshot),
            CliTelemetryFormat::Plain => render_plan_snapshot_plain(&snapshot),
            CliTelemetryFormat::Json => snapshot.render_json(),
        },
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Plan diff report",
        out,
        err,
    )
}

/// Output representation format for result analytics and exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum CliAnalyticsFormat {
    /// Aligned plain-ASCII summary table (default).
    #[default]
    Table,
    /// Plain machine-readable text summary.
    Plain,
    /// Structured JSON analytics profile.
    Json,
    /// Self-contained interactive HTML report.
    Html,
    /// Binary Apache Parquet file (`PAR1`).
    Parquet,
}

/// Arguments for the `analytics` command.
#[derive(Debug, Args, Clone)]
pub struct AnalyticsArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// SQL query to execute and profile.
    #[arg(short = 'c', long, value_name = "SQL")]
    pub command: Option<String>,
    /// Read SQL query from a file. Use `-` for standard input.
    #[arg(short = 'f', long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Output representation format: table (default), plain, json, html, or parquet.
    #[arg(long, value_enum, default_value_t = CliAnalyticsFormat::Table)]
    pub format: CliAnalyticsFormat,
    /// Title shown when rendering an HTML analytics report.
    #[arg(long, value_name = "TEXT", default_value = "Ignatius Result Analytics")]
    pub title: String,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Overwrite destination file without prompting if it already exists.
    #[arg(long)]
    pub force: bool,
    /// Allow a statement that writes when the target is classified as
    /// production.
    ///
    /// Without it, a production target refuses anything that is not a read.
    #[arg(long)]
    pub allow_write: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn resolve_analytics_sql(command: Option<&str>, file: Option<&Path>) -> Result<String, Diagnostic> {
    read_non_empty_sql_input(command, file, "query", "-c/--command", "-f/--file", true)?.ok_or_else(
        || {
            Diagnostic::new(
                DiagnosticKind::Usage,
                "SQL input is required",
                "reading analytics SQL",
            )
        },
    )
}

fn extract_analytics_result_set(
    execution: crate::query::result::Execution,
) -> Result<crate::query::result::ResultSet, Diagnostic> {
    if let Some(error) = execution.error {
        return Err(error);
    }
    if execution.status != crate::query::result::ExecutionStatus::Succeeded {
        return Err(Diagnostic::new(
            DiagnosticKind::Query,
            execution.status.label(),
            "executing analytics query",
        ));
    }

    let mut result_sets = execution
        .statements
        .into_iter()
        .filter_map(|stmt| stmt.result_set);
    let first = result_sets.next();
    if first.is_some() && result_sets.next().is_some() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "the SQL returned more than one result set, and analytics reads one",
            "profiling query results",
        )
        .next_action("run analytics once for each query"));
    }
    first.ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            "query did not produce a result set",
            "profiling query results",
        )
        .likely_cause("the statement returned a command tag without result rows")
        .next_action("provide a SELECT query or a statement with a RETURNING clause")
    })
}

fn write_binary_output(
    bytes: &[u8],
    output: Option<&Path>,
    force: bool,
    label: &str,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    if let Some(destination) = output {
        let mut export = crate::query::export::Export::create(destination, force)?;
        export.writer().write_all(bytes).map_err(io_diagnostic)?;
        let _ = export.finish()?;
        writeln!(
            err,
            "{label} ({} bytes) written to {}",
            bytes.len(),
            destination.display()
        )
        .map_err(io_diagnostic)?;
    } else {
        out.write_all(bytes).map_err(io_diagnostic)?;
    }
    Ok(ExitCode::Success)
}

/// Parquet has no place to say that rows are missing, as the reports do, so a
/// file is only written when it would hold every row.
fn refuse_cut_parquet(set: &crate::query::result::ResultSet) -> Result<(), Diagnostic> {
    if !set.is_truncated() {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::ExportInterrupted,
        format!(
            "no Parquet file was written, because it would hold only part of the result ({})",
            set.window_label()
        ),
        "encoding Apache Parquet output",
    )
    .likely_cause("analytics keeps the result in memory, up to query.max-buffered-rows")
    .next_action(
        "raise max-buffered-rows under [query] in the configuration file, select fewer rows or \
         columns, or use query --output with --format csv, which has no row limit",
    ))
}

fn run_analytics(
    args: &AnalyticsArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let sql = resolve_analytics_sql(args.command.as_deref(), args.file.as_deref())?;

    let (loaded, resolved) = resolve_target_for_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
    )?;
    refuse_production_write(&resolved, args.allow_write, &[&sql])?;

    let progress = &mut *err;
    let execution = connect_and_run_resolved(
        resolved,
        loaded.config,
        ConnectFor::OwnWork,
        |session, cfg| async move {
            let row_cap = cfg.query.max_buffered_rows;
            let job = crate::query::result::JobId(1);
            until_answered(&session, progress, async {
                Ok(session.execute(&sql, row_cap, job).await)
            })
            .await
        },
    )?;

    write_left_behind(err, &execution.notice_report).map_err(io_diagnostic)?;
    let result_set = extract_analytics_result_set(execution)?;

    match args.format {
        CliAnalyticsFormat::Parquet => {
            refuse_cut_parquet(&result_set)?;
            let bytes = crate::analytics::export_parquet_bytes(&result_set).map_err(|error| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    error.to_string(),
                    "encoding Apache Parquet output",
                )
            })?;
            write_binary_output(
                &bytes,
                args.output.as_deref(),
                args.force,
                "Parquet analytics export",
                out,
                err,
            )
        }
        CliAnalyticsFormat::Table
        | CliAnalyticsFormat::Plain
        | CliAnalyticsFormat::Json
        | CliAnalyticsFormat::Html => {
            let profile = crate::analytics::profile_result_set(&result_set);
            let rendered = match args.format {
                CliAnalyticsFormat::Table => profile.render_table(),
                CliAnalyticsFormat::Plain => profile.render_plain(),
                CliAnalyticsFormat::Json => profile.render_json(),
                CliAnalyticsFormat::Html => {
                    crate::analytics::render_html_report(&result_set, &args.title, &profile)
                }
                CliAnalyticsFormat::Parquet => unreachable!(),
            };
            write_report_output(
                rendered,
                args.output.as_deref(),
                args.force,
                "Analytics report",
                out,
                err,
            )
        }
    }
}

/// Arguments for the `bench` command (`056-query-benchmarks-and-regression-suite`).
#[derive(Debug, Args, Clone)]
pub struct BenchArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Baseline SQL statement to benchmark.
    #[arg(short = 'c', long, value_name = "SQL")]
    pub command: Option<String>,
    /// Read baseline SQL statement from a file. Use `-` for standard input.
    #[arg(short = 'f', long, value_name = "PATH")]
    pub file: Option<PathBuf>,
    /// Optional candidate SQL statement to compare against the baseline.
    #[arg(long, value_name = "SQL")]
    pub candidate: Option<String>,
    /// Optional path to read candidate SQL statement from. Use `-` for standard input.
    #[arg(long, value_name = "PATH")]
    pub candidate_file: Option<PathBuf>,
    /// Number of unmeasured warmup iterations (clamped to 0..=20).
    #[arg(long, value_name = "N", default_value_t = crate::bench::DEFAULT_WARMUP_RUNS)]
    pub warmup: usize,
    /// Number of measured iterations (clamped to 1..=200).
    #[arg(long, value_name = "N", default_value_t = crate::bench::DEFAULT_MEASURED_RUNS)]
    pub runs: usize,
    /// Disable per-iteration BEGIN / ROLLBACK isolation (writes will persist).
    #[arg(long)]
    pub no_rollback: bool,
    /// Exit 1 when candidate p50 or p95 regresses beyond this percentage.
    #[arg(long = "fail-on-regression-pct", value_name = "PCT")]
    pub fail_on_regression_pct: Option<f64>,
    /// Output representation format: table (default), plain, or json.
    #[arg(long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    /// Allow a statement that writes when the target is classified as
    /// production.
    ///
    /// Without it, a production target refuses anything that is not a read
    /// (in either rollback mode).
    #[arg(long)]
    pub allow_write: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn validate_regression_pct(pct: Option<f64>) -> Result<Option<f64>, Diagnostic> {
    if let Some(value) = pct
        && (!value.is_finite() || value < 0.0)
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("invalid --fail-on-regression-pct value: {value}"),
            "validating benchmark regression threshold",
        )
        .next_action("pass a non-negative finite percentage such as 10 or 5.5"));
    }
    Ok(pct)
}

fn resolve_bench_inputs(args: &BenchArgs) -> Result<(String, Option<String>), Diagnostic> {
    if args.file.as_deref() == Some(Path::new("-"))
        && args.candidate_file.as_deref() == Some(Path::new("-"))
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "cannot read both baseline and candidate SQL from standard input",
            "reading benchmark SQL inputs",
        )
        .next_action("read at least one query from -c/--command, --candidate, or a file path"));
    }

    let baseline = read_non_empty_sql_input(
        args.command.as_deref(),
        args.file.as_deref(),
        "baseline",
        "-c/--command",
        "-f/--file",
        true,
    )?
    .ok_or_else(|| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            "baseline SQL is required",
            "reading baseline SQL",
        )
    })?;

    let candidate = read_non_empty_sql_input(
        args.candidate.as_deref(),
        args.candidate_file.as_deref(),
        "candidate",
        "--candidate",
        "--candidate-file",
        false,
    )?;

    Ok((baseline, candidate))
}

fn check_bench_production_write_guard(
    environment: &crate::connection::Environment,
    allow_write: bool,
    baseline_sql: &str,
    candidate_sql: Option<&str>,
) -> Result<(), Diagnostic> {
    if !environment.is_production() || allow_write {
        return Ok(());
    }
    let baseline_impact = crate::query::classify_sql(baseline_sql);
    let candidate_impact = candidate_sql
        .map(crate::query::classify_sql)
        .unwrap_or(crate::query::Impact::Read);
    let impact = baseline_impact.max(candidate_impact);
    if impact.needs_confirmation() {
        let sqls = [baseline_sql, candidate_sql.unwrap_or_default()];
        // Each run follows the last in one session, so an earlier one could have
        // switched read-only off: it is not offered here.
        return Err(production_write_refusal(impact, environment, &sqls, "."));
    }
    Ok(())
}

fn run_bench(
    args: &BenchArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let threshold_pct = validate_regression_pct(args.fail_on_regression_pct)?;
    let (base_sql, cand_sql) = resolve_bench_inputs(args)?;
    let config = crate::bench::BenchConfig::new(args.warmup, args.runs, !args.no_rollback);

    let (loaded, resolved) = resolve_target_for_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
    )?;
    check_bench_production_write_guard(
        &resolved.environment,
        args.allow_write,
        &base_sql,
        cand_sql.as_deref(),
    )?;

    let progress = &mut *err;
    let report = connect_and_run_resolved(
        resolved,
        loaded.config,
        ConnectFor::OwnWork,
        |session, _cfg| async move {
            let cancellation = crate::postgres::session::StatementCancellation::new();
            let bench =
                |sql, label| session.run_benchmark_cancellable(sql, &config, label, &cancellation);
            cancel_on_ctrl_c(progress, &cancellation, "the server", async {
                let baseline = bench(&base_sql, "Baseline (A)").await?;
                let candidate = match &cand_sql {
                    Some(sql) => Some(bench(sql, "Candidate (B)").await?),
                    None => None,
                };
                Ok(crate::bench::compare_benchmarks(
                    baseline,
                    candidate,
                    threshold_pct,
                ))
            })
            .await
        },
    )?;

    let rendered = match args.format {
        CliTelemetryFormat::Table => report.render_table(),
        CliTelemetryFormat::Plain => report.render_plain(),
        CliTelemetryFormat::Json => report.render_json(),
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Benchmark report",
        out,
        err,
    )?;

    if report.failed_gate {
        if let (Some(cmp), Some(limit)) = (&report.comparison, report.threshold_pct) {
            writeln!(
                err,
                "Benchmark regression gate failed: p50 {:+.1}%, p95 {:+.1}% (limit {:.1}%).",
                cmp.p50_delta_pct, cmp.p95_delta_pct, limit
            )
            .map_err(io_diagnostic)?;
        }
        return Ok(ExitCode::Findings);
    }

    Ok(ExitCode::Success)
}

/// Arguments for `ignatius snapshot` (`057-schema-snapshots-and-drift-guard`).
#[derive(Debug, Args, Clone)]
pub struct SnapshotArgs {
    #[command(subcommand)]
    pub action: SnapshotAction,
}

/// Subcommands for `ignatius snapshot`.
#[derive(Debug, Subcommand, Clone)]
pub enum SnapshotAction {
    /// Capture a canonical schema snapshot from a live database.
    Capture(SnapshotCaptureArgs),
    /// Compare a live database against a saved baseline snapshot JSON file.
    Check(SnapshotCheckArgs),
}

/// Arguments for `ignatius snapshot capture`.
#[derive(Debug, Args, Clone)]
pub struct SnapshotCaptureArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Restrict the snapshot to a single schema (defaults to all non-system schemas).
    /// One that does not exist is refused.
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Output representation format: json (default), table, or plain.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Json)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

/// Failure threshold for `ignatius snapshot check`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliDriftFailOn {
    /// Exit 1 when any breaking schema change is detected (default).
    #[default]
    Breaking,
    /// Exit 1 when any breaking or warning change is detected.
    Warning,
    /// Exit 1 when any drift finding (breaking, warning, or info) is detected.
    Any,
    /// Always exit 0 after producing the drift report.
    Never,
}

impl CliDriftFailOn {
    /// Maps the CLI drift fail threshold to the domain policy.
    #[must_use]
    pub const fn into_domain(self) -> crate::snapshot::DriftFailThreshold {
        match self {
            Self::Breaking => crate::snapshot::DriftFailThreshold::Breaking,
            Self::Warning => crate::snapshot::DriftFailThreshold::Warning,
            Self::Any => crate::snapshot::DriftFailThreshold::Any,
            Self::Never => crate::snapshot::DriftFailThreshold::Never,
        }
    }
}

/// Arguments for `ignatius snapshot check`.
#[derive(Debug, Args, Clone)]
pub struct SnapshotCheckArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name.
    pub target: Option<String>,
    /// Path to the expected baseline schema snapshot JSON file.
    #[arg(long, value_name = "PATH")]
    pub against: PathBuf,
    /// Compare a single schema, also with a baseline of the whole database (defaults to the
    /// schema of the baseline, or all user schemas).
    /// One that does not exist is refused, unless the baseline has objects in it: those are
    /// then reported as dropped.
    #[arg(short = 's', long, value_name = "SCHEMA")]
    pub schema: Option<String>,
    /// Exit 1 when drift findings reach this severity threshold, or when a limit left part of a schema out.
    #[arg(long = "fail-on", value_enum, default_value_t = CliDriftFailOn::Breaking)]
    pub fail_on: CliDriftFailOn,
    /// Output representation format: table (default), plain, or json.
    #[arg(short = 'f', long, value_enum, default_value_t = CliTelemetryFormat::Table)]
    pub format: CliTelemetryFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn sanitize_cli_ascii(input: &str) -> String {
    use std::fmt::Write as _;

    let safe = crate::query::value::sanitize_for_display(input);
    let mut out = String::with_capacity(safe.len());
    for ch in safe.chars() {
        if ch.is_ascii() && !ch.is_ascii_control() {
            out.push(ch);
        } else {
            let _ = write!(out, "\\u{{{:04X}}}", ch as u32);
        }
    }
    out
}

fn render_snapshot_table(snapshot: &crate::snapshot::SchemaSnapshot) -> String {
    use std::fmt::Write as _;

    let mut out = snapshot.render_summary();
    if !snapshot.tables.is_empty() {
        out.push_str("\n-- Tables --\n");
        let name_width = snapshot
            .tables
            .iter()
            .map(|t| sanitize_cli_ascii(&t.qualified_name()).len())
            .max()
            .unwrap_or(5)
            .clamp(5, 48);
        let _ = writeln!(
            out,
            "{:<name_width$}  {:>5}  {:>6}  {:>5}  {:<5}  {:>8}",
            "TABLE", "COLS", "CONST", "IDX", "RLS", "POLICIES"
        );
        let _ = writeln!(out, "{}", "-".repeat(name_width + 39));
        for table in &snapshot.tables {
            let rls = match (table.rls_enabled, table.rls_forced) {
                (true, true) => "force",
                (true, false) => "on",
                (false, _) => "off",
            };
            let _ = writeln!(
                out,
                "{:<name_width$}  {:>5}  {:>6}  {:>5}  {:<5}  {:>8}",
                sanitize_cli_ascii(&table.qualified_name()),
                table.columns.len(),
                table.constraints.len(),
                table.indexes.len(),
                rls,
                table.policies.len(),
            );
        }
    }
    if !snapshot.views.is_empty() {
        out.push_str("\n-- Views --\n");
        for view in &snapshot.views {
            let kind = if view.materialized {
                "materialized"
            } else {
                "view"
            };
            let _ = writeln!(
                out,
                "  {} ({})",
                sanitize_cli_ascii(&view.qualified_name()),
                kind
            );
        }
    }
    if !snapshot.sequences.is_empty() {
        out.push_str("\n-- Sequences --\n");
        for seq in &snapshot.sequences {
            let _ = writeln!(
                out,
                "  {} ({} start={} inc={})",
                sanitize_cli_ascii(&seq.qualified_name()),
                sanitize_cli_ascii(&seq.data_type),
                seq.start_value,
                seq.increment_by
            );
        }
    }
    if !snapshot.enums.is_empty() {
        out.push_str("\n-- Enums --\n");
        for item in &snapshot.enums {
            let labels: Vec<String> = item.labels.iter().map(|l| sanitize_cli_ascii(l)).collect();
            let _ = writeln!(
                out,
                "  {} [{}]",
                sanitize_cli_ascii(&item.qualified_name()),
                labels.join(", ")
            );
        }
    }
    out
}

fn render_snapshot_plain(snapshot: &crate::snapshot::SchemaSnapshot) -> String {
    use std::fmt::Write as _;

    let mut out = snapshot.render_summary();
    for table in &snapshot.tables {
        let _ = writeln!(
            out,
            "table={} cols={} constraints={} indexes={} rls={} forced={} policies={}",
            sanitize_cli_ascii(&table.qualified_name()),
            table.columns.len(),
            table.constraints.len(),
            table.indexes.len(),
            table.rls_enabled,
            table.rls_forced,
            table.policies.len(),
        );
    }
    for view in &snapshot.views {
        let _ = writeln!(
            out,
            "view={} materialized={} sha256={}",
            sanitize_cli_ascii(&view.qualified_name()),
            view.materialized,
            sanitize_cli_ascii(&view.definition_sha256),
        );
    }
    for seq in &snapshot.sequences {
        let _ = writeln!(
            out,
            "sequence={} type={} start={} increment={} cycle={}",
            sanitize_cli_ascii(&seq.qualified_name()),
            sanitize_cli_ascii(&seq.data_type),
            seq.start_value,
            seq.increment_by,
            seq.cycle,
        );
    }
    for item in &snapshot.enums {
        let labels: Vec<String> = item.labels.iter().map(|l| sanitize_cli_ascii(l)).collect();
        let _ = writeln!(
            out,
            "enum={} labels={}",
            sanitize_cli_ascii(&item.qualified_name()),
            labels.join(","),
        );
    }
    out
}

fn read_bounded_utf8_file(
    path: &Path,
    max_bytes: usize,
    context: &str,
) -> Result<String, Diagnostic> {
    let unreadable = |error: std::io::Error| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("could not read {}: {error}", path.display()),
            context,
        )
        .next_action("verify that the file exists and is readable")
    };
    let file = std::fs::File::open(path).map_err(unreadable)?;
    let mut raw = Vec::new();
    // A directory opens, and only the read fails.
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut raw)
        .map_err(unreadable)?;
    if raw.len() > max_bytes {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!(
                "{} exceeds the {max_bytes}-byte safety bound",
                path.display()
            ),
            context,
        )
        .next_action("provide a smaller file within the documented safety limit"));
    }
    String::from_utf8(raw).map_err(|_| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("{} is not valid UTF-8 text", path.display()),
            context,
        )
        .next_action("ensure the file is UTF-8 encoded")
    })
}

fn read_expected_snapshot(path: &Path) -> Result<crate::snapshot::SchemaSnapshot, Diagnostic> {
    let json = read_bounded_utf8_file(
        path,
        crate::snapshot::MAX_SNAPSHOT_JSON_BYTES,
        "reading expected schema snapshot",
    )?;
    crate::snapshot::SchemaSnapshot::from_json(&json)
}

fn run_snapshot(
    args: &SnapshotArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    match &args.action {
        SnapshotAction::Capture(capture) => run_snapshot_capture(capture, paths, out, err),
        SnapshotAction::Check(check) => run_snapshot_check(check, paths, out, err),
    }
}

fn run_snapshot_capture(
    args: &SnapshotCaptureArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let schema = args.schema.clone();
    let snapshot = connect_and_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
        ConnectFor::Reading,
        |session| async move {
            if let Some(schema) = &schema {
                session
                    .require_schema(schema, "capturing a schema snapshot")
                    .await?;
            }
            let result = session.capture_schema_snapshot(schema.as_deref()).await;
            drop(session);
            result
        },
    )?;

    let rendered = match args.format {
        CliTelemetryFormat::Json => snapshot.render_json(),
        CliTelemetryFormat::Table => render_snapshot_table(&snapshot),
        CliTelemetryFormat::Plain => render_snapshot_plain(&snapshot),
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Schema snapshot",
        out,
        err,
    )
}

fn run_snapshot_check(
    args: &SnapshotCheckArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let mut expected = read_expected_snapshot(&args.against)?;
    if let Some(schema) = &args.schema {
        if let Some(held) = expected
            .schema_filter
            .as_ref()
            .filter(|held| *held != schema)
        {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                format!(
                    "the snapshot holds only the schema {}",
                    crate::query::identifiers::quote_identifier(held)
                ),
                "checking for schema drift",
            )
            .next_action(
                "leave out --schema, or check against a snapshot that has the schema you name",
            ));
        }
        expected = expected.of_schema(schema);
    }
    let effective_schema = args
        .schema
        .clone()
        .or_else(|| expected.schema_filter.clone());
    // Everything in a schema that was dropped since is drift. One that the baseline
    // does not know either is a wrong name, and nothing would be compared.
    let unknown_schema = effective_schema
        .clone()
        .filter(|schema| !expected.has_objects_in(schema));

    let actual = connect_and_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
        ConnectFor::Reading,
        |session| async move {
            if let Some(schema) = &unknown_schema {
                session
                    .require_schema(schema, "checking for schema drift")
                    .await?;
            }
            let result = session
                .capture_schema_snapshot(effective_schema.as_deref())
                .await;
            drop(session);
            result
        },
    )?;

    let report = crate::snapshot::diff_snapshots(&expected, &actual);
    let rendered = match args.format {
        CliTelemetryFormat::Table => report.render_table(),
        CliTelemetryFormat::Plain => report.render_plain(),
        CliTelemetryFormat::Json => report.render_json(),
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Schema drift report",
        out,
        err,
    )?;

    if report.incomplete {
        writeln!(
            err,
            "Schema drift check is incomplete: {}. To compare everything, make a baseline for one schema with `snapshot capture --schema` and check against that.",
            crate::snapshot::INCOMPLETE_NOTE
        )
        .map_err(io_diagnostic)?;
    }
    let threshold = args.fail_on.into_domain();
    if report.exceeds_threshold(threshold) {
        writeln!(
            err,
            "Schema drift check failed: {} breaking, {} warning, {} info finding(s); threshold '{}' exceeded.",
            report.breaking_count,
            report.warning_count,
            report.info_count,
            threshold.label(),
        )
        .map_err(io_diagnostic)?;
        return Ok(ExitCode::Findings);
    }
    // A guard that did not see everything must not pass.
    if report.incomplete && !matches!(threshold, crate::snapshot::DriftFailThreshold::Never) {
        return Ok(ExitCode::Findings);
    }

    Ok(ExitCode::Success)
}

/// Output representation format for `ignatius runbook`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliRunbookFormat {
    /// Aligned plain-ASCII summary table (default).
    #[default]
    Table,
    /// Line-oriented plain-ASCII summary.
    Plain,
    /// Structured JSON runbook report.
    Json,
    /// Plain-ASCII Markdown report.
    Markdown,
}

/// Arguments for `ignatius runbook` (`058-interactive-sql-notebook-runner`).
#[derive(Debug, Args, Clone)]
pub struct RunbookArgs {
    /// Connection target: a URI, a keyword string, @profile, or a database name (optional with `--dry-run`).
    pub target: Option<String>,
    /// Markdown SQL runbook file to parse and execute, with at most 200 SQL cells.
    /// Use `-` for standard input.
    #[arg(short = 'f', long, value_name = "PATH")]
    pub file: PathBuf,
    /// Execute or plan only the cell matching this `--name` slug.
    #[arg(long, value_name = "NAME")]
    pub cell: Option<String>,
    /// Parse and print the safety execution plan without opening a database connection.
    #[arg(long)]
    pub dry_run: bool,
    /// Authorize write, DDL, or destructive cells to run (blocked by default).
    #[arg(long)]
    pub allow_writes: bool,
    /// Explicit confirmation required to run write, DDL, or destructive cells against a production target.
    #[arg(long)]
    pub confirm_production: bool,
    /// Stop executing further cells after the first cell error or expectation failure.
    #[arg(long)]
    pub stop_on_error: bool,
    /// Output representation format: table (default), plain, json, or markdown.
    #[arg(long, value_enum, default_value_t = CliRunbookFormat::Table)]
    pub format: CliRunbookFormat,
    /// Destination file to write output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub connection: ConnectionOptions,
}

fn load_markdown_runbook(
    path: &Path,
    selected_cell: Option<&str>,
) -> Result<crate::runbook::SqlRunbook, Diagnostic> {
    let (markdown, title) = if path == Path::new("-") {
        (read_stdin()?, "stdin".to_owned())
    } else {
        let text = read_bounded_utf8_file(
            path,
            crate::runbook::MAX_RUNBOOK_BYTES,
            "reading markdown SQL runbook",
        )?;
        let title = path
            .file_name()
            .and_then(|name| name.to_str())
            .map_or_else(|| path.display().to_string(), ToOwned::to_owned);
        (text, title)
    };

    let runbook = crate::runbook::parse_markdown_runbook(&markdown, &title)?;
    // Running the first cells and ending with success would hide the others.
    if runbook.truncated {
        let limit = crate::runbook::MAX_RUNBOOK_CELLS;
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("the runbook has more than {limit} SQL cells, so none was run"),
            "parsing markdown SQL runbook",
        )
        .next_action(format!("split it into files of at most {limit} cells")));
    }
    if let Some(cell_name) = selected_cell
        && runbook.find_cell(cell_name).is_none()
    {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            format!("runbook cell '{cell_name}' not found"),
            "selecting runbook cell",
        )
        .likely_cause("no SQL cell in the runbook carries that -- @name slug or default cell-N")
        .next_action(
            "check `-- @name:` directives in the runbook or omit --cell to run all cells",
        ));
    }
    Ok(runbook)
}

fn runbook_write_guard_message(cell: &crate::runbook::RunbookCell) -> String {
    let reason = if cell.is_destructive {
        "blocked by write guard: destructive SQL requires --allow-writes"
    } else {
        "blocked by write guard: write or structural SQL requires --allow-writes"
    };
    if cell.readonly_hint {
        format!("{reason} (cell also declares @readonly)")
    } else {
        reason.to_owned()
    }
}

fn evaluate_runbook_cell_execution(
    cell: &crate::runbook::RunbookCell,
    execution: &crate::query::result::Execution,
    duration_ms: u64,
) -> crate::runbook::CellExecutionRecord {
    use crate::query::result::ExecutionStatus;
    use crate::runbook::{CellExecutionRecord, CellStatus};

    let mut rows_returned: Option<u64> = None;
    let mut rows_affected: Option<u64> = None;
    for stmt in &execution.statements {
        if let Some(set) = &stmt.result_set {
            rows_returned = Some(rows_returned.unwrap_or(0).saturating_add(set.rows_seen));
        } else if let Some(affected) = stmt.rows_affected {
            rows_affected = Some(rows_affected.unwrap_or(0).saturating_add(affected));
        }
    }

    if let Some(diag) = &execution.error {
        let sqlstate = diag
            .technical
            .iter()
            .find(|field| field.label == "SQLSTATE")
            .map(|field| field.value.as_str());
        let message = match sqlstate {
            Some(code) => format!("[{code}] {}", diag.headline),
            None => diag.headline.clone(),
        };
        return CellExecutionRecord {
            index: cell.index,
            name: cell.name.clone(),
            heading: cell.heading.clone(),
            is_write: cell.is_write,
            status: CellStatus::Failed,
            rows_returned,
            rows_affected,
            duration_ms,
            message: Some(message),
        };
    }

    if execution.status != ExecutionStatus::Succeeded {
        return CellExecutionRecord {
            index: cell.index,
            name: cell.name.clone(),
            heading: cell.heading.clone(),
            is_write: cell.is_write,
            status: CellStatus::Failed,
            rows_returned,
            rows_affected,
            duration_ms,
            message: Some(execution.status.label().to_owned()),
        };
    }

    if let Some(expected) = cell.expect_rows {
        let observed = rows_returned.or(rows_affected);
        match observed {
            Some(actual) if actual == expected => {}
            Some(actual) => {
                return CellExecutionRecord {
                    index: cell.index,
                    name: cell.name.clone(),
                    heading: cell.heading.clone(),
                    is_write: cell.is_write,
                    status: CellStatus::Failed,
                    rows_returned,
                    rows_affected,
                    duration_ms,
                    message: Some(format!("expected {expected} row(s), got {actual}")),
                };
            }
            None => {
                return CellExecutionRecord {
                    index: cell.index,
                    name: cell.name.clone(),
                    heading: cell.heading.clone(),
                    is_write: cell.is_write,
                    status: CellStatus::Failed,
                    rows_returned,
                    rows_affected,
                    duration_ms,
                    message: Some(format!(
                        "expected {expected} row(s), but statement produced no row count"
                    )),
                };
            }
        }
    }

    let message = if cell.readonly_hint && cell.is_write {
        Some("warning: cell marked @readonly executed write SQL".to_owned())
    } else {
        None
    };

    CellExecutionRecord {
        index: cell.index,
        name: cell.name.clone(),
        heading: cell.heading.clone(),
        is_write: cell.is_write,
        status: CellStatus::Passed,
        rows_returned,
        rows_affected,
        duration_ms,
        message,
    }
}

/// Runs the cells in order. The flag says whether `cancellation` stopped one, or
/// kept one from starting: a runbook that finished first was not cancelled.
async fn execute_runbook_live(
    session: &crate::postgres::Session,
    runbook: &crate::runbook::SqlRunbook,
    row_cap: usize,
    allow_writes: bool,
    stop_on_error: bool,
    selected_cell: Option<&str>,
    cancellation: &crate::postgres::session::StatementCancellation,
) -> (crate::runbook::RunbookReport, bool) {
    use crate::query::result::{ExecutionStatus, JobId};
    use crate::runbook::{CellExecutionRecord, CellStatus, summarize_report};

    let mut records = Vec::with_capacity(runbook.cells.len());
    let mut aborted_reason: Option<&'static str> = None;
    let mut cancelled = false;

    for cell in &runbook.cells {
        if let Some(target) = selected_cell
            && cell.name != target
        {
            records.push(CellExecutionRecord {
                index: cell.index,
                name: cell.name.clone(),
                heading: cell.heading.clone(),
                is_write: cell.is_write,
                status: CellStatus::Skipped,
                rows_returned: None,
                rows_affected: None,
                duration_ms: 0,
                message: Some(format!(
                    "skipped (selected cell: {})",
                    sanitize_cli_ascii(target)
                )),
            });
            continue;
        }

        if aborted_reason.is_none() && cancellation.is_cancelled() {
            cancelled = true;
            aborted_reason = Some("skipped (cancelled)");
        }
        if let Some(reason) = aborted_reason {
            records.push(CellExecutionRecord {
                index: cell.index,
                name: cell.name.clone(),
                heading: cell.heading.clone(),
                is_write: cell.is_write,
                status: CellStatus::Skipped,
                rows_returned: None,
                rows_affected: None,
                duration_ms: 0,
                message: Some(reason.to_owned()),
            });
            continue;
        }

        if cell.is_write && !allow_writes {
            records.push(CellExecutionRecord {
                index: cell.index,
                name: cell.name.clone(),
                heading: cell.heading.clone(),
                is_write: cell.is_write,
                status: CellStatus::BlockedByWriteGuard,
                rows_returned: None,
                rows_affected: None,
                duration_ms: 0,
                message: Some(runbook_write_guard_message(cell)),
            });
            continue;
        }

        let job = JobId((cell.index + 1) as u64);
        let execution = session.execute(&cell.sql, row_cap, job).await;
        let duration_ms = u64::try_from(execution.elapsed.as_millis()).unwrap_or(u64::MAX);
        let mut record = evaluate_runbook_cell_execution(cell, &execution, duration_ms);
        if let Some(warning) = &execution.notice_report.left_behind {
            let before = record.message.map_or_else(String::new, |said| said + "; ");
            record.message = Some(format!("{before}warning: {warning}"));
        }

        // A statement timeout ends a cell in the same way, and the next one runs.
        cancelled |= execution.status == ExecutionStatus::Cancelled && cancellation.is_cancelled();
        if execution.status == ExecutionStatus::ConnectionLost {
            aborted_reason = Some("skipped (connection lost)");
        } else if stop_on_error && record.status == CellStatus::Failed {
            aborted_reason = Some("skipped (--stop-on-error)");
        }

        records.push(record);
    }

    let report = summarize_report(runbook.title.clone(), false, allow_writes, records);
    (report, cancelled)
}

fn render_runbook_report(
    report: &crate::runbook::RunbookReport,
    format: CliRunbookFormat,
) -> String {
    match format {
        CliRunbookFormat::Table => report.render_table(),
        CliRunbookFormat::Plain => report.render_plain(),
        CliRunbookFormat::Json => report.render_json(),
        CliRunbookFormat::Markdown => report.render_markdown(),
    }
}

fn check_runbook_production_write_guard(
    target: &crate::connection::ConnectionTarget,
    runbook: &crate::runbook::SqlRunbook,
    selected_cell: Option<&str>,
    allow_writes: bool,
    confirm_production: bool,
) -> Result<(), Diagnostic> {
    if !allow_writes || !target.environment.is_production() || confirm_production {
        return Ok(());
    }
    let mut write_cells = 0usize;
    let mut has_destructive = false;
    for cell in &runbook.cells {
        if let Some(selected) = selected_cell
            && cell.name != selected
        {
            continue;
        }
        if cell.is_write {
            write_cells += 1;
            has_destructive |= cell.is_destructive;
        }
    }
    if write_cells == 0 {
        return Ok(());
    }
    let headline = if has_destructive {
        "refusing to run destructive runbook cells against a production target without confirmation"
    } else {
        "refusing to run write or DDL runbook cells against a production target without confirmation"
    };
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        headline,
        "checking runbook cells against the target's classification",
    )
    .likely_cause(
        "the target is classified as production and --allow-writes would execute write, DDL, or destructive SQL",
    )
    .next_action(
        "pass --confirm-production alongside --allow-writes if this is intentional, omit --allow-writes to block write cells, or pass --dry-run to inspect the plan. SQL classification is advisory; database permissions are the security boundary.",
    )
    .technical("Environment", target.environment.label())
    .technical("Write cells", write_cells.to_string()))
}

fn run_runbook(
    args: &RunbookArgs,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let runbook = load_markdown_runbook(&args.file, args.cell.as_deref())?;

    if args.dry_run {
        ensure_output_writable(args.output.as_deref(), args.force)?;

        let report =
            crate::runbook::plan_dry_run(&runbook, args.allow_writes, args.cell.as_deref());
        let rendered = render_runbook_report(&report, args.format);
        return write_report_output(
            rendered,
            args.output.as_deref(),
            args.force,
            "Runbook dry-run plan",
            out,
            err,
        );
    }

    let allow_writes = args.allow_writes;
    let stop_on_error = args.stop_on_error;
    let selected_cell = args.cell.clone();

    let (loaded, resolved) = resolve_target_for_run(
        args.target.as_deref(),
        &args.connection,
        args.output.as_deref(),
        args.force,
        paths,
    )?;
    check_runbook_production_write_guard(
        &resolved,
        &runbook,
        selected_cell.as_deref(),
        allow_writes,
        args.confirm_production,
    )?;

    let progress = &mut *err;
    let (report, cancelled) = connect_and_run_resolved(
        resolved,
        loaded.config,
        ConnectFor::OwnWork,
        |session, cfg| async move {
            let cancellation = crate::postgres::session::StatementCancellation::new();
            let run = execute_runbook_live(
                &session,
                &runbook,
                cfg.query.max_buffered_rows,
                allow_writes,
                stop_on_error,
                selected_cell.as_deref(),
                &cancellation,
            );
            let run = session.run_cancellable(&cancellation, async { Ok(run.await) });
            cancel_on_ctrl_c(progress, &cancellation, "the server", run).await
        },
    )?;

    let rendered = render_runbook_report(&report, args.format);
    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Runbook report",
        out,
        err,
    )?;

    let failed = report.has_failures();
    if failed {
        writeln!(
            err,
            "Runbook '{}': {} failed, {} blocked by write guard.",
            report.title, report.failed_count, report.blocked_count
        )
        .map_err(io_diagnostic)?;
    }

    Ok(if cancelled {
        ExitCode::Cancelled
    } else if failed {
        ExitCode::Findings
    } else {
        ExitCode::Success
    })
}

/// Output format for offline `ignatius result-diff`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliResultDiffFormat {
    /// Deterministic plain text with `[+]`/`[-]`/`[~]`/`[=]` badges (default).
    #[default]
    Text,
    /// Structured JSON report (`schema_version: 1`).
    Json,
    /// Markdown summary and pipe table with `[+]`/`[-]`/`[~]`/`[=]` badges.
    Markdown,
}

/// Arguments for the offline `result-diff` command (`067` Slice 2).
#[derive(Debug, Args, Clone)]
pub struct ResultDiffArgs {
    /// Baseline result export file (JSON or NDJSON).
    #[arg(value_name = "BASELINE")]
    pub baseline: PathBuf,
    /// Current result export file (JSON or NDJSON).
    #[arg(value_name = "CURRENT")]
    pub current: PathBuf,
    /// Optional key column name for keyed row alignment.
    #[arg(short = 'k', long, value_name = "COLUMN")]
    pub key: Option<String>,
    /// Output format: text (default), json, or markdown.
    #[arg(short = 'f', long, value_enum, default_value_t = CliResultDiffFormat::Text)]
    pub format: CliResultDiffFormat,
    /// Write the diff report to a file instead of standard output.
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
    /// Replace the output file if it already exists.
    #[arg(long)]
    pub force: bool,
}

fn run_result_diff(
    args: &ResultDiffArgs,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let baseline_set = crate::result_diff::parse_result_file(&args.baseline)?;
    let current_set = crate::result_diff::parse_result_file(&args.current)?;
    let baseline_label = args.baseline.display().to_string();
    let pinned = crate::result_diff::PinnedResult::capture(
        &baseline_set,
        Some(&baseline_label),
        args.key.clone(),
        None,
    )
    .map_err(|reason| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            reason,
            "capturing baseline result for diff",
        )
        .next_action("provide an available baseline JSON or NDJSON result file")
    })?;

    let diff = crate::result_diff::diff_results(&pinned, &current_set, args.key.as_deref());
    let rendered = match args.format {
        CliResultDiffFormat::Text => diff.render_text(),
        CliResultDiffFormat::Json => diff.render_json(),
        CliResultDiffFormat::Markdown => diff.render_markdown(),
    };

    write_report_output(
        rendered,
        args.output.as_deref(),
        args.force,
        "Result diff report",
        out,
        err,
    )
}

/// Output format for `ignatius queries list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
#[clap(rename_all = "kebab-case")]
pub enum CliQueriesFormat {
    /// Human-readable table on stdout (default).
    #[default]
    Text,
    /// Structured JSON array of saved queries.
    Json,
}

/// Offline saved-query sub-commands.
#[derive(Debug, Subcommand, Clone)]
pub enum QueriesAction {
    /// List saved queries from the local library, optionally filtered by collection or tag.
    List {
        /// Filter to one single-level collection directory.
        #[arg(long, value_name = "NAME")]
        collection: Option<String>,
        /// Filter to queries carrying this `#tag`.
        #[arg(long, value_name = "TAG")]
        tag: Option<String>,
        /// Output format: text (default) or json.
        #[arg(short = 'f', long, value_enum, default_value_t = CliQueriesFormat::Text)]
        format: CliQueriesFormat,
    },
    /// Print a saved query's SQL to standard output.
    Show {
        /// Saved query name (for example `monthly-revenue` or `billing/monthly-revenue`).
        #[arg(value_name = "NAME")]
        name: String,
    },
}

fn queries_command(
    action: &QueriesAction,
    paths: &Paths,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<ExitCode, Diagnostic> {
    let library = crate::queries::Library::new(&paths.queries_dir);
    match action {
        QueriesAction::List {
            collection,
            tag,
            format,
        } => {
            let entries = library.list_filtered(collection.as_deref(), tag.as_deref())?;
            match format {
                CliQueriesFormat::Json => {
                    let json = serde_json::to_string_pretty(&entries).map_err(|error| {
                        Diagnostic::new(
                            DiagnosticKind::Usage,
                            format!("failed to serialize saved queries to JSON: {error}"),
                            "listing saved queries",
                        )
                    })?;
                    writeln!(out, "{json}").map_err(io_diagnostic)?;
                }
                CliQueriesFormat::Text => {
                    if entries.is_empty() {
                        let notice = if collection.is_some() || tag.is_some() {
                            "No saved queries matched the filter."
                        } else {
                            "No saved queries found."
                        };
                        writeln!(err, "{notice}").map_err(io_diagnostic)?;
                    } else {
                        writeln!(
                            out,
                            "{:<28} {:<16} {:<20} SUMMARY",
                            "NAME", "COLLECTION", "TAGS"
                        )
                        .map_err(io_diagnostic)?;
                        for entry in &entries {
                            let col = entry
                                .collection
                                .as_deref()
                                .map(crate::query::sanitize_for_display)
                                .unwrap_or_else(|| "-".to_owned());
                            let tags = if entry.tags.is_empty() {
                                "-".to_owned()
                            } else {
                                entry
                                    .tags
                                    .iter()
                                    .map(|t| format!("#{t}"))
                                    .collect::<Vec<_>>()
                                    .join(",")
                            };
                            let summary = entry
                                .description
                                .as_deref()
                                .filter(|d| !d.trim().is_empty())
                                .map(crate::query::sanitize_for_display)
                                .unwrap_or_else(|| entry.summary.clone());
                            writeln!(
                                out,
                                "{:<28} {:<16} {:<20} {}",
                                crate::query::value::aligned(&crate::query::sanitize_for_display(
                                    &entry.name
                                )),
                                crate::query::value::aligned(&col),
                                crate::query::value::aligned(&crate::query::sanitize_for_display(
                                    &tags
                                )),
                                summary
                            )
                            .map_err(io_diagnostic)?;
                        }
                    }
                }
            }
            Ok(ExitCode::Success)
        }
        QueriesAction::Show { name } => {
            let sql = library.load(name)?;
            write!(out, "{sql}").map_err(io_diagnostic)?;
            if !sql.ends_with('\n') {
                writeln!(out).map_err(io_diagnostic)?;
            }
            Ok(ExitCode::Success)
        }
    }
}

#[cfg(test)]
mod tests;
