//! Messages into the reducer and effects out of it.
//!
//! Input is translated into an [`Action`] by the keymap before it reaches the
//! application, so the reducer never sees a key code and the keymap can be
//! reconfigured without touching behaviour. Effects are requests, not work: the
//! reducer returns them and the runtime performs them.

use crate::app::model::ConnectingStep;
use crate::diagnostics::Diagnostic;
use crate::platform::ReviewedRemoval;
use crate::postgres::SessionInfo;
use crate::postgres::session::CatalogueDeferral;
use crate::query::plan::PlanDocument;
use crate::query::result::{Execution, JobId, TransactionState};
use std::time::Duration;

/// A user intent, produced by the keymap or the command palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Run every statement in the buffer.
    RunBuffer,
    /// Run only the statement under the cursor.
    RunStatement,
    /// Show the estimated PostgreSQL plan for the statement under the cursor.
    ExplainPlan,
    /// Execute the statement under the cursor while collecting plan metrics.
    AnalyzePlan,
    /// Jump directly to the highest-cost or slowest hotspot node in the active query plan.
    PlanJumpHotspot,
    /// Cycle to the next node with a row-estimate mismatch (`>= 10x`) in the active query plan.
    PlanJumpEstimateMismatch,
    /// Cycle depth-first to the next `Seq Scan` node in the active query plan.
    PlanJumpSeqScan,
    /// Cycle depth-first to the next `Nested Loop` join node in the active query plan.
    PlanJumpNestedLoop,
    /// Cycle depth-first to the next index scan node in the active query plan.
    PlanJumpIndexScan,
    /// Cycle depth-first to the next parallel execution node in the active query plan.
    PlanJumpParallel,
    /// Cycle depth-first to the next `Sort` or `Incremental Sort` node in the active query plan.
    PlanJumpSort,
    /// Cycle depth-first to the next hash operation node in the active query plan.
    PlanJumpHash,
    /// Cycle depth-first to the next node reporting physical, local, or temp buffer reads.
    PlanJumpBufferRead,
    /// Cycle depth-first to the next CTE, worktable, or subquery scan node in the active query plan.
    PlanJumpCte,
    /// Cycle depth-first to the next bitmap scan node in the active query plan.
    PlanJumpBitmapScan,
    /// Cycle depth-first to the next aggregate, group, window, or set-op node in the active query plan.
    PlanJumpAggregate,
    /// Cycle depth-first to the next `Merge Join` node in the active query plan.
    PlanJumpMergeJoin,
    /// Cycle depth-first to the next `Materialize` or `Memoize` node in the active query plan.
    PlanJumpMaterialize,
    /// Cycle depth-first to the next `Append`, `Merge Append`, or `Recursive Union` node in the active query plan.
    PlanJumpAppend,
    /// Cycle depth-first to the next `Limit` node in the active query plan.
    PlanJumpLimit,
    /// Cycle depth-first to the next `ModifyTable` or `LockRows` node in the active query plan.
    PlanJumpModifyTable,
    /// Cycle depth-first to the next `Function Scan`, `Values Scan`, `Table Function Scan`, or `ProjectSet` node.
    PlanJumpFunctionScan,
    /// Cycle depth-first to the next `Tid Scan` or `Tid Range Scan` node in the active query plan.
    PlanJumpTidScan,
    /// Cycle depth-first to the next `WindowAgg` node in the active query plan.
    PlanJumpWindow,
    /// Cycle depth-first to the next multi-loop node (`Actual Loops > 1`) in the active query plan.
    PlanJumpMultiLoop,
    /// Cycle depth-first to the next `Subquery Scan` node in the active query plan.
    PlanJumpSubqueryScan,
    /// Cycle depth-first to the next `SetOp` node in the active query plan.
    PlanJumpSetOp,
    /// Cycle depth-first to the next `LockRows` node in the active query plan.
    PlanJumpLockRows,
    /// Cycle depth-first to the next `Values Scan` node in the active query plan.
    PlanJumpValuesScan,
    /// Cycle depth-first to the next `Unique` node in the active query plan.
    PlanJumpUnique,
    /// Cycle depth-first to the next `Result` node in the active query plan.
    PlanJumpResult,
    /// Cycle depth-first to the next `ProjectSet` node in the active query plan.
    PlanJumpProjectSet,
    /// Cycle depth-first to the next `Recursive Union` node in the active query plan.
    PlanJumpRecursiveUnion,
    /// Cycle depth-first to the next `WorkTable Scan` node in the active query plan.
    PlanJumpWorkTableScan,
    /// Cycle depth-first to the next `Sample Scan` node in the active query plan.
    PlanJumpSampleScan,
    /// Cycle depth-first to the next `Table Function Scan` node in the active query plan.
    PlanJumpTableFunction,
    /// Cycle depth-first to the next `Group` node in the active query plan.
    PlanJumpGroup,
    /// Cycle depth-first to the next `Memoize` node in the active query plan.
    PlanJumpMemoize,
    /// Cycle depth-first to the next `Incremental Sort` node in the active query plan.
    PlanJumpIncrementalSort,
    /// Cycle depth-first to the next correlated `SubPlan` or `InitPlan` node in the active query plan.
    PlanJumpSubplan,
    /// Cycle depth-first to the next `Index Only Scan` node in the active query plan.
    PlanJumpIndexOnlyScan,
    /// Cycle depth-first to the next `Gather` or `Gather Merge` node in the active query plan.
    PlanJumpGather,
    /// Cycle depth-first to the next `Merge Append` node in the active query plan.
    PlanJumpMergeAppend,
    /// Cycle depth-first to the next Anti Join (`Anti` / `Right Anti`) node in the active query plan.
    PlanJumpAntiJoin,
    /// Cycle depth-first to the next Semi Join (`Semi` / `Right Semi`) node in the active query plan.
    PlanJumpSemiJoin,
    /// Cycle depth-first to the next Outer Join (`Left` / `Right` / `Full`) node in the active query plan.
    PlanJumpOuterJoin,
    /// Jump to the next Index Only Scan node with heap fetches in the active query plan.
    PlanJumpHeapFetches,
    /// Jump to the next Bitmap Heap Scan node with lossy heap blocks in the active query plan.
    PlanJumpLossyBitmap,
    /// Jump to the next Gather node that launched fewer workers than planned in the active query plan.
    PlanJumpWorkerShortfall,
    /// Jump to the next never-executed node (Actual Loops 0) in the active query plan.
    PlanJumpNeverExecuted,
    /// Cycle depth-first to the next disk-spilling node in the active query plan.
    PlanJumpDiskSpill,
    /// Cycle depth-first to the next node discarding rows via Filter or Index Recheck.
    PlanJumpFilterDiscard,
    /// Expand all collapsed branches in the active query plan.
    PlanExpandAll,
    /// Collapse nested branches in the active query plan.
    PlanCollapseAll,
    /// Copy the sanitized active query plan summary via opt-in value-free OSC 52 review.
    CopyPlanSummary,
    /// Copy the sanitized selected query plan node detail block via opt-in OSC 52 review.
    CopyPlanNode,
    /// Copy the sanitized active query plan as a Markdown table via opt-in OSC 52 review.
    CopyPlanMarkdown,
    /// Copy the active query plan as a structured JSON report through the terminal.
    CopyPlanJson,
    /// Copy the sanitized active query plan as RFC 4180 CSV via opt-in OSC 52 review.
    CopyPlanCsv,
    /// Copy the sanitized active query plan as TSV via opt-in OSC 52 review.
    CopyPlanTsv,
    /// Copy the sanitized active query plan as a YAML 1.2 document via opt-in OSC 52 review.
    CopyPlanYaml,
    /// Copy the sanitized active query plan as NDJSON via opt-in OSC 52 review.
    CopyPlanNdjson,
    /// Copy the sanitized active query plan as a Mermaid flowchart via opt-in OSC 52 review.
    CopyPlanMermaid,
    /// Copy the sanitized active query plan as Graphviz DOT via opt-in OSC 52 review.
    CopyPlanDot,
    /// Copy the sanitized active query plan as TOML 1.0 via opt-in OSC 52 review.
    CopyPlanToml,
    /// Copy the sanitized active query plan as an XML document via opt-in OSC 52 review.
    CopyPlanXml,
    /// Copy the sanitized active query plan as an HTML table via opt-in OSC 52 review.
    CopyPlanHtml,
    /// Copy the sanitized active query plan as a fixed-width ASCII box table via opt-in OSC 52 review.
    CopyPlanAscii,
    /// Copy the sanitized active query plan as an indented ASCII tree via opt-in OSC 52 review.
    CopyPlanTree,
    /// Copy the selected retained result value through the configured terminal transport.
    CopyValue,
    /// Generate a reviewed one-row UPDATE from the selected retained result cell.
    GenerateCellUpdate,
    /// Explicitly rerun the one retained read result.
    RefreshResult,
    /// Format the SQL buffer locally without contacting the server.
    FormatBuffer,
    /// Cycle the active theme for this session.
    SwitchTheme,
    /// Open the interactive Studio Preference Tuner (`icons`, `theme`, `density`).
    OpenSetup,
    /// Open the searchable connection picker.
    OpenConnectionPicker,
    /// Ask the server to cancel the running statement.
    Cancel,
    /// Leave the application.
    Quit,
    /// Show or hide help.
    ToggleHelp,
    /// Move focus to the next pane.
    FocusNext,
    /// Shrink the sidebar or editor share by its documented step.
    ShrinkPane,
    /// Grow the sidebar or editor share by its documented step.
    GrowPane,
    /// Zoom the focused pane over the body, or restore the saved layout.
    ZoomPane,
    /// Expand or collapse the technical section of an error.
    ToggleErrorDetail,
    /// Dismiss the error or the help overlay.
    Dismiss,
    /// Move the selection or cursor.
    Move(Direction),
    /// Show or hide the object tree.
    ToggleSidebar,
    /// Open the command palette.
    OpenPalette,
    /// Open the contextual controls for the focused result grid.
    OpenResultControls,
    /// Narrow the selected result column by the documented step.
    NarrowColumn,
    /// Widen the selected result column by the documented step.
    WidenColumn,
    /// Begin a two-key chord and show the continuations.
    BeginPrefix,
    /// Filter the object tree.
    StartFilter,
    /// Reload the object tree from the server.
    ReloadObjects,
    /// Open schema-aware completion at the editor cursor.
    Complete,
    /// Enter: a line break, opening a node, or confirming, depending on focus.
    Activate,
    /// Show or hide the expanded view of the selected row.
    ToggleExpandedRow,
    /// Open the inspector on the selected cell, or close it.
    ToggleInspector,
    /// Type a character into the editor.
    Insert(char),
    /// Delete backwards in the editor.
    Backspace,
    /// Delete the character after the cursor.
    DeleteForward,
    /// Delete back to the start of the previous word.
    DeleteWordLeft,
    /// Move by a word.
    MoveWord(Direction),
    /// Move to the start of the line.
    MoveLineStart,
    /// Move past the end of the line.
    MoveLineEnd,
    /// Move to the start of the buffer.
    MoveBufferStart,
    /// Move to the end of the buffer.
    MoveBufferEnd,
    /// Move by a screenful.
    MovePage(Direction),
    /// Save the buffer as a named query.
    SaveQuery,
    /// Write the rows on screen to a file.
    ExportRows,
    /// Open a saved query in the editor.
    OpenQuery,
    /// Search supported psql commands and prepare an editor draft.
    PreparePsqlCommand,
    /// Edit the optional argument of an existing psql directive.
    EditPsqlArguments,
    /// Preview removing the existing psql directive from the editor.
    RemovePsqlCommand,
    /// Search saved queries to review a recoverable file removal.
    RemoveSavedQuery,
    /// Show the definition of the selected object.
    ShowDefinition,
    /// Show what the selected object depends on, and what depends on it.
    ShowDependencies,
    /// Search the statements that have run and reuse one.
    OpenHistory,
    /// Stop or resume recording statements for this session.
    ToggleHistoryRecording,
    /// Take back the last change.
    Undo,
    /// Put back what undo took away.
    Redo,
    /// Open the interactive schema entity-relationship (ER) diagram overlay.
    SchemaDiagram,
    /// Open the interactive server activity and lock blocker tree dashboard overlay.
    ServerActivity,
    /// Open the interactive roles, privilege grants, and Row-Level Security (RLS) auditor overlay.
    SecurityAudit,
    /// Compare schemas and generate reviewable transactional SQL migrations.
    SchemaDiff,
    /// Open the bulk data import and transfer wizard.
    ImportData,
    /// Open the interactive routine runner and PL/pgSQL profiler overlay.
    RoutineRunner,
    /// Open the maintenance runner and pub/sub notification monitor overlay.
    MaintenanceOps,
    /// Open the query performance and pg_stat_statements forensics overlay.
    QueryPerformance,
    /// Open the index advisor, bloat forensics, and hypothetical indexing overlay.
    IndexAdvisor,
    /// Open the transaction, WAL, checkpointer, and replication telemetry overlay.
    WalObservability,
    /// Open the connection pool and PgBouncer telemetry overlay.
    ConnectionPool,
    /// Open the data masking and anonymization rules overlay.
    DataMasking,
    /// Open the cross-database copy and sync pipelines overlay.
    DataSync,
    /// Open the synthetic test fixture generator overlay.
    SyntheticSeed,
    /// Create a new SQL editor buffer.
    NewEditorBuffer,
    /// Close the currently active SQL editor buffer.
    CloseEditorBuffer,
    /// Open the searchable editor buffer switcher without losing unsaved edits.
    SwitchEditorBuffer,
    /// Duplicate the active SQL editor buffer into a new unpinned scratch tab.
    DuplicateEditorBuffer,
    /// Close all non-active unpinned editor buffers while preserving pinned tabs.
    CloseOtherEditorBuffers,
    /// Switch to the next SQL editor buffer.
    NextEditorBuffer,
    /// Switch to the previous SQL editor buffer.
    PrevEditorBuffer,
    /// Toggle editor split layout (None, Vertical, Horizontal).
    ToggleEditorSplit,
    /// Pin or unpin the currently active SQL editor buffer.
    TogglePinEditorBuffer,
    /// Rename the currently active SQL editor buffer tab.
    RenameEditorBuffer,
    /// Open the persistent scratchpad and snippet library overlay.
    SnippetLibrary,
    /// Restore crash-recovered session buffers into the editor.
    RestoreSession,
    /// Discard and purge unrecovered crash session journal.
    DiscardRecovery,
    /// Lint the active editor buffer without contacting a server.
    LintBuffer,
    /// Open the logical replication and replication slots manager overlay.
    LogicalReplication,
    /// Open server configuration, HBA, extensions, tablespaces, and FDW catalog overlay.
    ClusterConfig,
    /// Stop an active psql `\watch` periodic polling loop.
    StopWatch,
    /// Open the keyset-paginated live data browser and batch CRUD overlay.
    DataBrowser,
    /// Open extended EXPLAIN (BUFFERS, WAL, SETTINGS) and A/B plan diff overlay.
    PlanDiff,
    /// Open the zero-query result analytics profiler and HTML/Parquet export overlay.
    ResultAnalytics,
    /// Open the query latency benchmark and A/B regression suite overlay.
    QueryBench,
    /// Open the canonical schema snapshot and drift guard overlay.
    SchemaSnapshot,
    /// Open the interactive SQL Markdown runbook overlay.
    SqlRunbook,
    /// Pin the currently retained result set as an in-memory A/B diff baseline.
    PinResultSnapshot,
    /// Compare the pinned baseline snapshot against the currently retained result set.
    CompareResultSnapshot,
    /// Open the in-buffer literal Find bar.
    FindInBuffer,
    /// Open the in-buffer literal Find & Replace bar.
    ReplaceInBuffer,
    /// Jump to the next literal match in the active editor buffer.
    FindNextMatch,
    /// Jump to the previous literal match in the active editor buffer.
    FindPrevMatch,
    /// Toggle case sensitivity inside the Find & Replace bar.
    FindToggleCase,
    /// Replace the active match inside the Find & Replace bar.
    FindReplaceCurrent,
    /// Replace all matches inside the Find & Replace bar as one undo step.
    FindReplaceAll,
    /// Toggle a `-- ` SQL comment on the current editor line.
    ToggleLineComment,
    /// Duplicate the current editor line immediately below.
    DuplicateLine,
    /// Swap the current editor line with the line above.
    MoveLineUp,
    /// Swap the current editor line with the line below.
    MoveLineDown,
    /// Open a prompt to jump the editor caret to a 1-based line number.
    JumpToLine,
    /// Jump the editor caret to the start of the next SQL statement without running SQL.
    NextStatement,
    /// Jump the editor caret to the start of the previous SQL statement without running SQL.
    PrevStatement,
    /// Delete the current SQL editor line as one atomic undo step.
    DeleteLine,
    /// Open the offline SQL statement outline and quick-jump palette.
    StatementOutline,
    /// Format only the SQL statement under the cursor offline as one undo step.
    FormatStatement,
    /// Toggle `-- ` SQL comments across the active statement (or uncomment comment block).
    ToggleStatementComment,
    /// Wrap the active `SELECT` or `VALUES` statement in a `WITH base AS (...)` CTE.
    WrapStatementInCte,
    /// Wrap the active `SELECT`, `VALUES`, or `WITH` statement in `SELECT count(*)`.
    WrapStatementInCount,
    /// Append `LIMIT 100` to or remove a trailing simple `LIMIT` from the active query.
    ToggleStatementLimit,
    /// Toggle `EXPLAIN (ANALYZE, BUFFERS)` on or strip `EXPLAIN` prefixes from the active statement.
    ToggleStatementExplain,
    /// Toggle `DISTINCT` on the active `SELECT` statement.
    ToggleStatementDistinct,
    /// Toggle trailing `RETURNING *` on the active `INSERT`/`UPDATE`/`DELETE`/`MERGE` statement.
    ToggleStatementReturning,
    /// Wrap the active query in `SELECT * FROM (...) AS sub`.
    WrapStatementInSubquery,
    /// Wrap the active query in `CREATE TEMP TABLE tmp_result AS ...`.
    WrapStatementInTempTable,
    /// Wrap the active query in `COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb)`.
    WrapStatementInJsonAgg,
    /// Wrap the active statement in a PL/pgSQL `DO` block.
    WrapStatementInDoBlock,
    /// Wrap the active query in `SELECT EXISTS (...) AS has_rows`.
    WrapStatementInExists,
    /// Wrap the active query in `CREATE OR REPLACE TEMP VIEW tmp_view AS ...`.
    WrapStatementInTempView,
    /// Wrap the active query in `WITH base AS MATERIALIZED (...) SELECT * FROM base`.
    WrapStatementInMaterializedCte,
    /// Toggle a trailing `FOR UPDATE SKIP LOCKED` clause on the active query.
    ToggleStatementForUpdate,
    /// Wrap the active query in `WITH base AS NOT MATERIALIZED (...) SELECT * FROM base`.
    WrapStatementInNotMaterializedCte,
    /// Wrap the active query with `SELECT row_number() OVER () AS row_num, sub.* FROM (...) AS sub`.
    WrapStatementInRowNumber,
    /// Wrap the active query or DML statement in `PREPARE ignatius_stmt AS ...`.
    WrapStatementInPrepare,
    /// Toggle `ON CONFLICT DO NOTHING` on the active `INSERT` statement.
    ToggleStatementOnConflictDoNothing,
    /// Wrap the active query in `SELECT NOT EXISTS (...) AS is_empty`.
    WrapStatementInNotExists,
    /// Wrap the active query in `SELECT jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb))`.
    WrapStatementInJsonPretty,
    /// Wrap the active SQL statement in `EXPLAIN (FORMAT JSON)`.
    WrapStatementInExplainJson,
    /// Toggle `FETCH FIRST 100 ROWS ONLY` on the active SQL query.
    ToggleStatementFetchFirst,
    /// Wrap the active SQL statement in `EXPLAIN (ANALYZE, BUFFERS)`.
    WrapStatementInExplainAnalyzeBuffers,
    /// Wrap the active SQL query in `SELECT to_jsonb(sub.*) AS row_json`.
    WrapStatementInRowJson,
    /// Wrap the active SQL query in `SELECT count(DISTINCT sub.*) AS distinct_rows, count(*) AS total_rows`.
    WrapStatementInDistinctCount,
    /// Toggle `OFFSET 100` on the active SQL query.
    ToggleStatementOffset,
    /// Wrap the active SQL statement in `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)`.
    WrapStatementInExplainAnalyzeJson,
    /// Wrap the active SQL query in an order-independent MD5 result checksum query.
    WrapStatementInResultChecksum,
    /// Wrap the active SQL query in `DECLARE ignatius_cur CURSOR FOR ...`.
    WrapStatementInDeclareCursor,
    /// Toggle `FOR SHARE` on the active SQL query.
    ToggleStatementForShare,
    /// Wrap the active SQL statement in `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)`.
    WrapStatementInExplainVerboseSettings,
    /// Wrap the active SQL query to surface duplicate rows and counts.
    WrapStatementInDuplicateRows,
    /// Wrap the active SQL query in `CREATE TEMP TABLE tmp_result ON COMMIT DROP AS`.
    WrapStatementInTempTableDrop,
    /// Toggle `FOR NO KEY UPDATE` on the active SQL query.
    ToggleStatementForNoKeyUpdate,
    /// Wrap the active SQL statement in `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)`.
    WrapStatementInExplainAnalyzeVerbose,
    /// Wrap the active SQL query in an `ORDER BY random() LIMIT 20` sample query.
    WrapStatementInSampleRows,
    /// Wrap the active SQL query in `SELECT DISTINCT * FROM (...) AS sub`.
    WrapStatementInDistinctRows,
    /// Toggle `FOR KEY SHARE` on the active SQL query.
    ToggleStatementForKeyShare,
    /// Wrap the active SQL statement in `EXPLAIN (COSTS OFF)`.
    WrapStatementInExplainCostsOff,
    /// Wrap the active SQL statement in `EXPLAIN (ANALYZE, BUFFERS, WAL)`.
    WrapStatementInExplainWal,
    /// Wrap the active SQL query in `SELECT * FROM (...) AS sub LIMIT 1`.
    WrapStatementInFirstRow,
    /// Toggle top-level `UNION` and `UNION ALL` in the active SQL query.
    ToggleStatementUnionAll,
    /// Wrap the active SQL statement in `EXPLAIN (FORMAT YAML)`.
    WrapStatementInExplainYaml,
    /// Wrap the active SQL statement in `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)`.
    WrapStatementInExplainNoTiming,
    /// Wrap the active SQL statement in `EXPLAIN (FORMAT XML)`.
    WrapStatementInExplainXml,
    /// Toggle `NOWAIT` on a trailing row-locking `FOR` clause in the active SQL query.
    ToggleStatementNowait,
    /// Wrap the active SQL statement in `EXPLAIN (SUMMARY ON)`.
    WrapStatementInExplainSummary,
    /// Wrap the active SQL statement in `EXPLAIN (SETTINGS ON)`.
    WrapStatementInExplainSettings,
    /// Wrap the active SQL statement in `EXPLAIN (VERBOSE)`.
    WrapStatementInExplainVerbose,
    /// Toggle `SKIP LOCKED` on a trailing row-locking `FOR` clause in the active SQL query.
    ToggleStatementSkipLocked,
    /// Wrap the active SQL statement in `EXPLAIN (BUFFERS)`.
    WrapStatementInExplainBuffers,
    /// Wrap the active SQL query in a per-column NULL profile.
    WrapStatementInColumnNulls,
    /// Toggle top-level `INTERSECT` and `INTERSECT ALL` in the active SQL query.
    ToggleStatementIntersectAll,
    /// Toggle top-level `EXCEPT` and `EXCEPT ALL` in the active SQL query.
    ToggleStatementExceptAll,
    /// Toggle `CONCURRENTLY` in the active index or materialized view statement.
    ToggleStatementConcurrently,
    /// Toggle `NOT VALID` on the active `ALTER TABLE` constraint statement.
    ToggleStatementNotValid,
    /// Toggle `IF EXISTS` on the active `DROP` statement.
    ToggleStatementIfExists,
    /// Toggle `IF NOT EXISTS` on the active `CREATE` statement.
    ToggleStatementIfNotExists,
    /// Wrap the active statement in `BEGIN; ... ROLLBACK;`.
    WrapStatementInTransaction,
    /// Delete only the active SQL statement under the cursor cleanly.
    DeleteStatement,
    /// Remove `--` line comments and nested `/* ... */` block comments from the active statement.
    StripStatementComments,
    /// Collapse the active statement onto a single clean line.
    MinifyStatement,
    /// Uppercase lexer-recognized SQL keywords in the active statement.
    UppercaseStatementKeywords,
    /// Lowercase lexer-recognized SQL keywords in the active statement.
    LowercaseStatementKeywords,
    /// Duplicate the active SQL statement immediately below itself.
    DuplicateStatement,
    /// Copy the active editor SQL statement via opt-in value-free OSC 52 review.
    CopyStatementSql,
    /// Show or hide the live column quick-stats summary bar in Results.
    ToggleColumnStats,
    /// Open the searchable result column jump palette without rerunning SQL.
    JumpToResultColumn,
    /// Open a 1-based visible result row jump prompt without rerunning SQL.
    JumpToResultRow,
    /// Sort the currently selected result column in the retained Results view.
    SortResultColumn,
    /// Freeze or unfreeze the first visible column in the retained Results view.
    ToggleFreezeFirstColumn,
    /// Restore default result grid widths, hidden columns, and server row order.
    ResetResultView,
    /// Hide the currently selected visible column in Results.
    HideResultColumn,
    /// Restore all hidden columns in Results without resetting sort, widths, or freeze.
    ShowAllResultColumns,
    /// Paste the PostgreSQL-quoted name of the selected Results column into the editor.
    InsertResultColumnName,
    /// Paste the comma-separated PostgreSQL-quoted list of visible Results columns into the editor.
    InsertVisibleColumnList,
    /// Insert a query-ready `WHERE` clause for the selected result cell into the active editor.
    InsertCellWhereClause,
    /// Draft a negated `WHERE` clause (`<>` or `IS NOT NULL`) for the selected result cell.
    InsertCellNotEqualClause,
    /// Draft a case-insensitive `WHERE ... ILIKE '%...%' ESCAPE '\'` predicate for the selected result cell.
    InsertCellIlikeClause,
    /// Draft a negated case-insensitive `WHERE ... NOT ILIKE '%...%' ESCAPE '\'` predicate for the selected result cell.
    InsertCellNotIlikeClause,
    /// Draft a NULL-safe `WHERE "col" IS NOT DISTINCT FROM ...` predicate for the selected result cell.
    InsertCellIsNotDistinctClause,
    /// Draft a NULL-safe `WHERE "col" IS DISTINCT FROM ...` predicate for the selected result cell.
    InsertCellIsDistinctClause,
    /// Draft a lower-bound `WHERE "col" >= 'escaped'` predicate for the selected non-NULL result cell.
    InsertCellGteClause,
    /// Draft an upper-bound `WHERE "col" <= 'escaped'` predicate for the selected non-NULL result cell.
    InsertCellLteClause,
    /// Draft a strict lower-bound `WHERE "col" > 'escaped'` predicate for the selected non-NULL result cell.
    InsertCellGtClause,
    /// Draft a strict upper-bound `WHERE "col" < 'escaped'` predicate for the selected non-NULL result cell.
    InsertCellLtClause,
    /// Draft a case-sensitive `WHERE "col" LIKE '%...%' ESCAPE '\'` predicate for the selected result cell.
    InsertCellLikeClause,
    /// Draft a case-sensitive negated `WHERE "col" NOT LIKE '%...%' ESCAPE '\'` predicate for the selected result cell.
    InsertCellNotLikeClause,
    /// Draft a case-sensitive prefix `WHERE "col" LIKE '...%' ESCAPE '\'` predicate for the selected result cell.
    InsertCellPrefixClause,
    /// Draft a case-sensitive suffix `WHERE "col" LIKE '%...' ESCAPE '\'` predicate for the selected result cell.
    InsertCellSuffixClause,
    /// Draft a case-insensitive prefix `WHERE "col" ILIKE '...%' ESCAPE '\'` predicate for the selected result cell.
    InsertCellIprefixClause,
    /// Draft a case-insensitive suffix `WHERE "col" ILIKE '%...' ESCAPE '\'` predicate for the selected result cell.
    InsertCellIsuffixClause,
    /// Draft a composite `WHERE` clause over visible columns for the selected result row.
    InsertRowWhereClause,
    /// Draft the selected result row over visible columns as a PostgreSQL `jsonb` literal.
    InsertRowJsonbLiteral,
    /// Copy visible retained result rows as NDJSON lines via OSC 52 confirmation review.
    CopyTableAsNdjson,
    /// Copy visible retained result rows as multi-row SQL VALUES via OSC 52 confirmation review.
    CopyTableAsInsertSql,
    /// Draft a PostgreSQL `ARRAY[...]` literal from distinct visible column values.
    InsertColumnArrayLiteral,
    /// Draft a PostgreSQL `"col" = ANY(ARRAY[...])` predicate from distinct column values.
    InsertColumnAnyClause,
    /// Draft a PostgreSQL `"col" <> ALL(ARRAY[...])` predicate from distinct column values.
    InsertColumnNotAnyClause,
    /// Draft a PostgreSQL `WITH vals("col") AS (SELECT * FROM unnest(ARRAY[...]))` CTE from distinct column values.
    InsertColumnUnnestCte,
    /// Draft a PostgreSQL `WITH vals("col") AS (VALUES ...)` CTE from distinct column values.
    InsertColumnValuesCte,
    /// Draft a `WHERE "col" BETWEEN ... AND ...` predicate across distinct non-NULL column values.
    InsertColumnBetweenClause,
    /// Draft a negated `WHERE "col" NOT BETWEEN ... AND ...` predicate across distinct non-NULL column values.
    InsertColumnNotBetweenClause,
    /// Draft a SQL `"col" NOT IN (...)` predicate from distinct column values.
    InsertColumnNotInList,
    /// Draft a PostgreSQL `UPDATE` statement for the selected result row.
    InsertRowUpdateSql,
    /// Draft a keyed single-row `DELETE` statement for the selected result row.
    InsertRowDeleteSql,
    /// Draft a keyed PostgreSQL `ON CONFLICT` upsert statement for the selected result row.
    InsertRowUpsertSql,
    /// Draft a query-ready `WHERE` clause from the active Results filter in the editor.
    InsertFilterWhereClause,
    /// Draft a query-ready `ORDER BY` clause from the active Results sort in the editor.
    InsertResultOrderBy,
    /// Paste the selected Results cell as an escaped SQL literal or `NULL`.
    InsertCellSqlLiteral,
    /// Insert a query-ready `IN (...)` predicate over visible distinct non-NULL values of the selected column.
    InsertColumnInList,
    /// Copy visible distinct non-NULL `IN (...)` predicate for the selected column via OSC 52 review.
    CopyColumnInList,
    /// Copy the selected result row as compact JSON via the opt-in OSC 52 confirmation review.
    CopyRowAsJson,
    /// Insert a query-ready `INSERT INTO ... VALUES (...)` statement for the selected row.
    InsertRowSql,
    /// Copy the selected result row as RFC 4180 CSV via the opt-in OSC 52 confirmation review.
    CopyRowAsCsv,
    /// Copy the selected result row as sanitized TSV via the opt-in OSC 52 confirmation review.
    CopyRowAsTsv,
    /// Copy the selected result row as a Markdown table via the opt-in OSC 52 confirmation review.
    CopyRowAsMarkdown,
    /// Copy visible retained result rows as a bounded Markdown table via the opt-in OSC 52 confirmation review.
    CopyTableAsMarkdown,
    /// Copy visible retained result rows as bounded RFC 4180 CSV via the opt-in OSC 52 confirmation review.
    CopyTableAsCsv,
    /// Copy visible retained result rows as a bounded JSON array via the opt-in OSC 52 confirmation review.
    CopyTableAsJson,
    /// Copy visible retained result rows as bounded TSV via the opt-in OSC 52 confirmation review.
    CopyTableAsTsv,
    /// Copy newline-separated visible non-NULL values from the selected column via the opt-in OSC 52 review.
    CopyColumnValues,
    /// Copy deduplicated visible non-NULL values from the selected column via the opt-in OSC 52 review.
    CopyColumnDistinctValues,
    /// Copy the selected Results column quick-stats summary via opt-in OSC 52 review.
    CopyColumnStats,
    /// Copy visible retained result rows as a PostgreSQL `WITH sample (VALUES ...)` CTE via OSC 52 review.
    CopyTableValuesCte,
    /// Copy the selected result row as YAML mapping via the opt-in OSC 52 confirmation review.
    CopyRowAsYaml,
    /// Copy the selected result row as a vertical HTML table via the opt-in OSC 52 confirmation review.
    CopyRowHtml,
    /// Copy the selected result row as a TOML 1.0 key-value document via the opt-in OSC 52 confirmation review.
    CopyRowToml,
    /// Copy the selected result row as an XML `<row>` element via the opt-in OSC 52 confirmation review.
    CopyRowXml,
    /// Copy the selected result row as an escaped SQL `VALUES (...)` tuple via the opt-in OSC 52 confirmation review.
    CopyRowSqlValues,
    /// Copy the selected result row as a vertical 2-column ASCII box table via the opt-in OSC 52 confirmation review.
    CopyRowAscii,
    /// Copy the selected result row as PostgreSQL `psql \x` expanded output via the opt-in OSC 52 review.
    CopyRowPsqlExpanded,
    /// Copy the selected result row as a PostgreSQL `COPY ... FROM STDIN;` block via the opt-in OSC 52 review.
    CopyRowCopyStdin,
    /// Copy visible retained result rows as a bounded YAML 1.2 sequence via OSC 52 confirmation review.
    CopyTableAsYaml,
    /// Copy visible retained result rows as a compact columnar JSON object via OSC 52 confirmation review.
    CopyTableColumnarJson,
    /// Copy visible retained result rows as an HTML-escaped table via OSC 52 confirmation review.
    CopyTableHtml,
    /// Copy visible retained result rows as standalone PostgreSQL `VALUES (...), (...)` tuples via OSC 52 review.
    CopyTableSqlValues,
    /// Copy visible retained result rows as a TOML 1.0 `[[rows]]` array of tables via OSC 52 review.
    CopyTableToml,
    /// Copy visible retained result rows as a bounded XML `<table>` document via OSC 52 review.
    CopyTableXml,
    /// Copy visible retained result rows as a bounded plain ASCII box table via OSC 52 review.
    CopyTableAscii,
    /// Copy visible retained result rows as a classic aligned `psql` table via OSC 52 review.
    CopyTablePsql,
    /// Copy visible retained result rows as PostgreSQL `psql \x` expanded records via OSC 52 review.
    CopyTablePsqlExpanded,
    /// Copy visible retained result rows as a PostgreSQL `COPY ... FROM STDIN;` block via OSC 52 review.
    CopyTableCopyStdin,
    /// Copy visible retained result rows as a keyed `INSERT ... ON CONFLICT` upsert via OSC 52 review.
    CopyTableUpsertSql,
    /// Copy visible retained result rows as a `VALUES` CTE typed by server column types via OSC 52 review.
    CopyTableTypedValuesCte,
    /// Copy the visible result shape as a `CREATE TABLE` statement via OSC 52 review.
    CopyTableCreateTableSql,
    /// Copy visible cells of the selected column as a compact JSON array via OSC 52 review.
    CopyColumnJsonArray,
    /// Copy distinct escaped non-NULL values of the selected column as SQL literals via OSC 52 review.
    CopyColumnSqlLiterals,
    /// Copy distinct non-NULL values of the selected column as a Markdown list via OSC 52 review.
    CopyColumnMarkdownList,
    /// Insert a standalone PostgreSQL `WITH sample (...) AS (VALUES ...)` CTE from visible retained rows.
    InsertValuesCte,
    /// Open a prompt to update the active PostgreSQL session `search_path`.
    SetSearchPath,
    /// Open a prompt to update PostgreSQL session `statement_timeout` live.
    SetStatementTimeout,
    /// Open a prompt to update PostgreSQL session `lock_timeout` live.
    SetLockTimeout,
    /// Open a prompt to update PostgreSQL session `idle_in_transaction_session_timeout` live.
    SetIdleInTxTimeout,
    /// Open a prompt to update PostgreSQL session `TimeZone` live.
    SetSessionTimezone,
    /// Open a prompt to update PostgreSQL session `application_name` live.
    SetApplicationName,
    /// Open a prompt to update or reset PostgreSQL session `ROLE` live.
    SetSessionRole,
    /// Open a prompt to update or reset PostgreSQL session `work_mem` live.
    SetWorkMem,
    /// Open a prompt to update or reset PostgreSQL session `jit` (`on`/`off`) live.
    SetSessionJit,
    /// Open a prompt to update or reset PostgreSQL session `enable_seqscan` (`on`/`off`) live.
    SetEnableSeqscan,
    /// Open a prompt to update or reset PostgreSQL session `enable_indexscan` (`on`/`off`) live.
    SetEnableIndexscan,
    /// Open a prompt to update or reset PostgreSQL session `enable_indexonlyscan` (`on`/`off`) live.
    SetEnableIndexonlyscan,
    /// Open a prompt to update or reset PostgreSQL session `enable_bitmapscan` (`on`/`off`) live.
    SetEnableBitmapscan,
    /// Open a prompt to update or reset PostgreSQL session `enable_sort` (`on`/`off`) live.
    SetEnableSort,
    /// Open a prompt to update or reset PostgreSQL session `enable_hashagg` (`on`/`off`) live.
    SetEnableHashagg,
    /// Open a prompt to update or reset PostgreSQL session `enable_hashjoin` (`on`/`off`) live.
    SetEnableHashjoin,
    /// Open a prompt to update or reset PostgreSQL session `enable_nestloop` (`on`/`off`) live.
    SetEnableNestloop,
    /// Open a prompt to update or reset PostgreSQL session `enable_mergejoin` (`on`/`off`) live.
    SetEnableMergejoin,
    /// Open a prompt to update or reset PostgreSQL session `enable_material` (`on`/`off`) live.
    SetEnableMaterial,
    /// Open a prompt to update or reset PostgreSQL session `enable_memoize` (`on`/`off`) live.
    SetEnableMemoize,
    /// Open a prompt to update or reset PostgreSQL session `enable_incremental_sort` (`on`/`off`) live.
    SetEnableIncrementalSort,
    /// Open a prompt to update or reset PostgreSQL session `enable_gathermerge` (`on`/`off`) live.
    SetEnableGathermerge,
    /// Open a prompt to update or reset PostgreSQL session `enable_parallel_hash` (`on`/`off`) live.
    SetEnableParallelHash,
    /// Open a prompt to update or reset PostgreSQL session `enable_partition_pruning` (`on`/`off`) live.
    SetEnablePartitionPruning,
    /// Open a prompt to update or reset PostgreSQL session `max_parallel_workers_per_gather` live.
    SetParallelWorkers,
    /// Open a prompt to update or reset PostgreSQL session `join_collapse_limit` (`1..=1000`) live.
    SetJoinCollapseLimit,
    /// Open a prompt to update or reset PostgreSQL session `from_collapse_limit` (`1..=1000`) live.
    SetFromCollapseLimit,
    /// Open a prompt to update or reset PostgreSQL session `enable_parallel_append` (`on`/`off`) live.
    SetEnableParallelAppend,
    /// Open a prompt to update or reset PostgreSQL session `enable_partitionwise_join` (`on`/`off`) live.
    SetEnablePartitionwiseJoin,
    /// Open a prompt to update or reset PostgreSQL session `enable_partitionwise_aggregate` (`on`/`off`) live.
    SetEnablePartitionwiseAggregate,
    /// Open a prompt to update or reset PostgreSQL session `geqo_threshold` (`2..=1000`) live.
    SetGeqoThreshold,
    /// Open a prompt to update or reset PostgreSQL session `enable_tidscan` (`on`/`off`) live.
    SetEnableTidscan,
    /// Open a prompt to update or reset PostgreSQL session `enable_async_append` (`on`/`off`) live.
    SetEnableAsyncAppend,
    /// Open a prompt to update or reset PostgreSQL session `geqo` (`on`/`off`) live.
    SetGeqo,
    /// Open a prompt to update or reset PostgreSQL session `default_statistics_target` (`1..=10000`) live.
    SetDefaultStatisticsTarget,
    /// Open a prompt to update or reset PostgreSQL session `seq_page_cost` live.
    SetSeqPageCost,
    /// Open a prompt to update or reset PostgreSQL session `random_page_cost` live.
    SetRandomPageCost,
    /// Open a prompt to update or reset PostgreSQL session `maintenance_work_mem` live.
    SetMaintenanceWorkMem,
    /// Open a prompt to update or reset PostgreSQL session `effective_cache_size` live.
    SetEffectiveCacheSize,
    /// Open a prompt to update or reset PostgreSQL session `plan_cache_mode` live.
    SetPlanCacheMode,
    /// Open a prompt to update or reset PostgreSQL session `constraint_exclusion` live.
    SetConstraintExclusion,
    /// Open a prompt to update or reset PostgreSQL session `parallel_leader_participation` (`on`/`off`) live.
    SetParallelLeaderParticipation,
    /// Open a prompt to update or reset PostgreSQL session `hash_mem_multiplier` (`1.0..=1000.0`) live.
    SetHashMemMultiplier,
    /// Open a prompt to update or reset PostgreSQL session `cpu_tuple_cost` (`0.0..=100.0`) live.
    SetCpuTupleCost,
    /// Open a prompt to update or reset PostgreSQL session `parallel_setup_cost` (`0.0..=1000000.0`) live.
    SetParallelSetupCost,
    /// Open a prompt to update or reset PostgreSQL session `parallel_tuple_cost` (`0.0..=100.0`) live.
    SetParallelTupleCost,
    /// Open a prompt to update or reset PostgreSQL session `jit_above_cost` (`-1` or `0.0..=10000000.0`) live.
    SetJitAboveCost,
    /// Open a prompt to update or reset PostgreSQL session `cpu_index_tuple_cost` (`0.0..=100.0`) live.
    SetCpuIndexTupleCost,
    /// Open a prompt to update or reset PostgreSQL session `cpu_operator_cost` (`0.0..=100.0`) live.
    SetCpuOperatorCost,
    /// Open a prompt to update or reset PostgreSQL session `jit_inline_above_cost` (`-1` or `0.0..=10000000.0`) live.
    SetJitInlineAboveCost,
    /// Open a prompt to update or reset PostgreSQL session `jit_optimize_above_cost` (`-1` or `0.0..=10000000.0`) live.
    SetJitOptimizeAboveCost,
    /// Open a prompt to update or reset PostgreSQL session `min_parallel_table_scan_size` (`0` or `8kB..=64GB`) live.
    SetMinParallelTableScanSize,
    /// Open a prompt to update or reset PostgreSQL session `min_parallel_index_scan_size` (`0` or `8kB..=64GB`) live.
    SetMinParallelIndexScanSize,
    /// Open a prompt to update or reset PostgreSQL session `cursor_tuple_fraction` (`0.0..=1.0`) live.
    SetCursorTupleFraction,
    /// Open a prompt to update or reset PostgreSQL session `geqo_effort` (`1..=10`) live.
    SetGeqoEffort,
    /// Open a prompt to toggle or reset PostgreSQL session `jit_expressions` (`on`/`off`) live.
    SetJitExpressions,
    /// Open a prompt to toggle or reset PostgreSQL session `jit_tuple_deforming` (`on`/`off`) live.
    SetJitTupleDeforming,
    /// Open a prompt to update or reset PostgreSQL session `geqo_selection_bias` (`1.5..=2.0`) live.
    SetGeqoSelectionBias,
    /// Open a prompt to update or reset PostgreSQL session `geqo_seed` (`0.0..=1.0`) live.
    SetGeqoSeed,
    /// Open a prompt to update or reset PostgreSQL session `synchronous_commit` (`on`/`off`/`local`/`remote_write`/`remote_apply`) live.
    SetSynchronousCommit,
    /// Open a prompt to update or reset PostgreSQL session `bytea_output` (`hex`/`escape`) live.
    SetByteaOutput,
    /// Open a prompt to update or reset PostgreSQL session `intervalstyle` (`postgres`/`postgres_verbose`/`sql_standard`/`iso_8601`) live.
    SetIntervalStyle,
    /// Open a prompt to update or reset PostgreSQL session `extra_float_digits` (`-15..=3`) live.
    SetExtraFloatDigits,
    /// Open a prompt to update or reset PostgreSQL session `client_min_messages` (`debug5`..`debug1`/`log`/`notice`/`warning`/`error`) live.
    SetClientMinMessages,
    /// Open a prompt to toggle or reset PostgreSQL session `quote_all_identifiers` (`on`/`off`) live.
    SetQuoteAllIdentifiers,
    /// Open a prompt to toggle or reset PostgreSQL session `check_function_bodies` (`on`/`off`) live.
    SetCheckFunctionBodies,
    /// Open a prompt to toggle or reset PostgreSQL session `row_security` (`on`/`off`) live.
    SetRowSecurity,
    /// Open a prompt to set or reset PostgreSQL session `DateStyle` live.
    SetDatestyleOrder,
    /// Open a prompt to set or reset PostgreSQL session `max_parallel_maintenance_workers` live.
    SetParallelMaintenanceWorkers,
    /// Open a prompt to set or reset PostgreSQL session `effective_io_concurrency` live.
    SetEffectiveIoConcurrency,
    /// Open a prompt to set or reset PostgreSQL session `vacuum_cost_delay` live.
    SetVacuumCostDelay,
    /// Toggle PostgreSQL session read-only mode (`READ ONLY` / `READ WRITE`) in autocommit.
    ToggleReadOnly,
    /// Open picker to update PostgreSQL session default transaction isolation level.
    SetSessionIsolation,
    /// Start an explicit PostgreSQL transaction (`BEGIN`).
    BeginTransaction,
    /// Open picker to start an explicit PostgreSQL transaction with a chosen isolation level.
    BeginTransactionWithIsolation,
    /// Commit the active PostgreSQL transaction (`COMMIT`).
    CommitTransaction,
    /// Roll back the active or failed PostgreSQL transaction (`ROLLBACK`).
    RollbackTransaction,
    /// Create a named PostgreSQL savepoint (`SAVEPOINT "..."`).
    CreateSavepoint,
    /// Roll back to a named PostgreSQL savepoint (`ROLLBACK TO SAVEPOINT "..."`).
    RollbackToSavepoint,
    /// Release a named PostgreSQL savepoint (`RELEASE SAVEPOINT "..."`).
    ReleaseSavepoint,
    /// Apply a structured equality/null filter in Results matching the selected cell.
    FilterBySelectedCell,
    /// Exclude the selected cell value from Results without rerunning SQL.
    ExcludeBySelectedCell,
    /// Filter Results to rows where the selected column is NULL.
    FilterColumnNull,
    /// Filter Results to rows where the selected column is NOT NULL.
    FilterColumnNotNull,
    /// Clear the active Results filter while preserving the selected source row.
    ClearResultFilter,
    /// Insert a `SELECT ... LIMIT 100` preview query for the selected Object Tree relation.
    ObjectSelectPreview,
    /// Insert a `SELECT ... ORDER BY ... DESC LIMIT 100` latest-rows query for the selected relation.
    ObjectSelectLatest,
    /// Insert a `GROUP BY` value-distribution query for the selected Object Tree column.
    ObjectColumnDistribution,
    /// Insert a `SELECT DISTINCT` query for the selected Object Tree column.
    ObjectColumnDistinct,
    /// Insert a `pg_size_pretty(...)` relation storage-size query for the selected table or materialized view.
    ObjectTableSize,
    /// Draft a `pg_stat_user_tables` health query for the selected table or materialized view.
    ObjectTableStats,
    /// Draft a `pg_stat_user_indexes` scan/size query for the selected table or materialized view.
    ObjectIndexUsage,
    /// Draft a NULL coverage query for the selected Object Tree column.
    ObjectColumnNullCheck,
    /// Draft an `ANALYZE VERBOSE` statement for the selected table or materialized view.
    ObjectAnalyzeTemplate,
    /// Collapse all expanded branches in the Objects tree.
    ObjectCollapseAll,
    /// Clear the active Objects tree filter while keeping selection centered.
    ClearObjectFilter,
    /// Draft a duplicate-values `GROUP BY ... HAVING count(*) > 1` query for the selected column.
    ObjectColumnDuplicates,
    /// Draft a `pg_locks` active locks query for the selected table or materialized view.
    ObjectTableLocks,
    /// Draft a `pg_catalog.pg_constraint` definitions query for the selected table.
    ObjectTableConstraints,
    /// Draft a non-internal `pg_catalog.pg_trigger` definitions query for the selected table or view.
    ObjectTableTriggers,
    /// Draft a `pg_catalog.pg_policies` RLS policy inspection query for the selected table.
    ObjectTablePolicies,
    /// Draft a `pg_class` effective ACL grants query for the selected relation.
    ObjectTableGrants,
    /// Draft a `pg_statio_user_tables` I/O buffer hit ratio query for the selected relation.
    ObjectTableIoStats,
    /// Draft a `pg_inherits` child partitions and bounds query for the selected table.
    ObjectTablePartitions,
    /// Draft a `pg_stats` planner statistics query for the selected column.
    ObjectColumnStats,
    /// Draft an outgoing and incoming foreign keys query for the selected table.
    ObjectTableForeignKeys,
    /// Draft a `pg_class` options, persistence, replica identity, and tablespace query.
    ObjectTableOptions,
    /// Draft a TOAST table size and page/tuple breakdown query.
    ObjectTableToast,
    /// Draft a `min` / `max` / `count(DISTINCT ...)` summary query for the selected column.
    ObjectColumnMinMax,
    /// Draft a `pg_index` index definitions and validity query for the selected relation.
    ObjectTableIndexes,
    /// Draft a `pg_stat_user_tables` vacuum, dead-tuple, and XID age query for the selected table.
    ObjectTableVacuumStatus,
    /// Draft a `pg_attribute` ordered column metadata query for the selected relation.
    ObjectTableColumns,
    /// Draft a text length, byte size, and empty-string query for the selected column.
    ObjectColumnLengthStats,
    /// Draft a `pg_rewrite` query listing rewrite rules on the selected relation.
    ObjectTableRules,
    /// Draft a `pg_depend` + `pg_sequence` query listing owned/identity sequences for the selected table.
    ObjectTableSequences,
    /// Draft a `pg_depend` query listing dependent views and relations referencing the selected relation.
    ObjectTableDependencies,
    /// Draft a discrete percentile distribution query for the selected column.
    ObjectColumnPercentiles,
    /// Draft a `pg_publication_tables` query listing logical replication publications for the selected table.
    ObjectTablePublications,
    /// Draft a `pg_statistic_ext` query listing extended planner statistics for the selected relation.
    ObjectTableExtendedStats,
    /// Draft a `pg_statio_user_indexes` query listing per-index buffer I/O hit ratios for the selected relation.
    ObjectTableIndexIo,
    /// Draft a leading/trailing whitespace, control character, and non-ASCII check query for the selected column.
    ObjectColumnWhitespaceCheck,
    /// Draft a `pg_inherits` hierarchy query listing parent and child tables for the selected table.
    ObjectTableInheritance,
    /// Draft a `pg_description` query listing relation and column comments for the selected relation.
    ObjectTableComments,
    /// Draft a `pg_depend` / `pg_rewrite` query listing views and materialized views referencing the selected relation.
    ObjectTableReferencingViews,
    /// Draft a case-only string collision audit query (`lower(col::text)`) for the selected column.
    ObjectColumnCaseConflicts,
    /// Draft a `pg_class` / `pg_index` replica identity, persistence, and RLS query for the selected table.
    ObjectTableReplicaIdentity,
    /// Draft a `pg_attribute` / `pg_attrdef` column defaults and identity query for the selected relation.
    ObjectTableColumnDefaults,
    /// Draft a `pg_class` / `pg_stat_all_tables` heap bloat and dead-tuple estimate query for the selected relation.
    ObjectTableBloatEstimate,
    /// Draft a column cardinality, selectivity, uniqueness, and duplicate-row audit query for the selected column.
    ObjectColumnCardinality,
    /// Draft a per-table effective autovacuum and autoanalyze tuple threshold query for the selected table.
    ObjectTableAutovacuumThresholds,
    /// Draft a `pg_index` unused non-primary, non-unique index audit query for the selected relation.
    ObjectTableUnusedIndexes,
    /// Draft a `pg_attribute` / `aclexplode(attacl)` explicit column-level grants query for the selected relation.
    ObjectTableColumnGrants,
    /// Draft a `regexp_replace` value-shape pattern frequency profile query for the selected column.
    ObjectColumnPatternProfile,
    /// Draft an XID and multixact freeze age audit query for the selected relation.
    ObjectTableFreezeAge,
    /// Draft a duplicate and prefix-redundant index audit query for the selected relation.
    ObjectTableDuplicateIndexes,
    /// Draft an unindexed foreign key constraint audit query for the selected table.
    ObjectTableUnindexedFks,
    /// Draft a NULL vs empty string vs whitespace breakdown query for the selected column.
    ObjectColumnEmptyVsNull,
    /// Draft an invalid/unready/dead index audit query for the selected relation.
    ObjectTableInvalidIndexes,
    /// Draft a HOT update ratio and fillfactor inspection query for the selected table.
    ObjectTableHotUpdates,
    /// Draft a TOAST storage, compression, and type alignment query for the selected relation.
    ObjectTableColumnStorage,
    /// Draft a non-ASCII and control-character audit query for the selected column.
    ObjectColumnNonAscii,
    /// Draft a `NOT VALID` constraints audit query for the selected table.
    ObjectTableNotValidConstraints,
    /// Draft a disabled/replica/always trigger audit query for the selected table.
    ObjectTableDisabledTriggers,
    /// Draft a sequential vs index scan ratio query for the selected table.
    ObjectTableSeqVsIdxScans,
    /// Draft a least-frequent column values audit query for the selected column.
    ObjectColumnRareValues,
    /// Draft a `CHECK` constraints audit query for the selected table.
    ObjectTableCheckConstraints,
    /// Draft an insert/update/delete DML activity query for the selected table.
    ObjectTableDmlActivity,
    /// Draft a per-column collation provider and determinism audit query for the selected table.
    ObjectTableColumnCollations,
    /// Draft a longest column values audit query by character/octet length for the selected column.
    ObjectColumnTopLengths,
    /// Draft an `EXCLUDE` constraints audit query for the selected table.
    ObjectTableExclusionConstraints,
    /// Draft a generated and identity columns audit query for the selected table.
    ObjectTableGeneratedColumns,
    /// Draft a partial and expression indexes audit query for the selected table.
    ObjectTablePartialIndexes,
    /// Draft a 3-char prefix distribution audit query for the selected column.
    ObjectColumnPrefixDistribution,
    /// Draft a block-sampled `SELECT` for the selected table or materialized view.
    ObjectSelectSample,
    /// Draft an audit of the indexes that use the selected column.
    ObjectColumnIndexes,
    /// Draft a visibility map estimate query for the selected table.
    ObjectTableVisibilityMap,
    /// Draft a rows-per-day query for the selected date or timestamp column.
    ObjectColumnTimeBuckets,
    /// Draft a `VACUUM (VERBOSE, ANALYZE)` statement for the selected table or materialized view.
    ObjectVacuumTemplate,
    /// Draft a PostgreSQL `CREATE INDEX [CONCURRENTLY]` template for the selected column.
    ObjectCreateIndexTemplate,
    /// Insert a `SELECT count(*)` query for the selected Object Tree relation.
    ObjectCountRows,
    /// Insert an `INSERT INTO ... VALUES (:...)` template for the selected Object Tree table.
    ObjectInsertTemplate,
    /// Insert a parameterized `UPDATE ... SET ... WHERE ...` template for the selected Object Tree table.
    ObjectUpdateTemplate,
    /// Insert a parameterized `DELETE FROM ... WHERE ...` template for the selected Object Tree table.
    ObjectDeleteTemplate,
    /// Insert a quoted comma-separated column list for the selected Object Tree relation.
    ObjectColumnList,
    /// Insert a double-quoted `"schema"."object"` name at the active editor caret.
    ObjectInsertQualifiedName,
    /// Copy a double-quoted `"schema"."object"` name via opt-in OSC 52 review.
    ObjectCopyQualifiedName,
}

/// Slot targeted by an extended EXPLAIN load for A/B plan comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanDiffTarget {
    /// Baseline query plan (Plan A).
    Baseline,
    /// Candidate query plan (Plan B).
    Candidate,
}

/// Slot targeted by a query benchmark execution for A/B comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BenchTarget {
    /// Baseline query benchmark (Query A).
    Baseline,
    /// Candidate query benchmark (Query B).
    Candidate,
}

/// A password on its way from the prompt to a connection attempt.
///
/// A newtype rather than a `String` so that `Debug` on an [`Effect`] - in a
/// test failure, a panic, a log - cannot print it.
#[derive(Clone, PartialEq, Eq)]
pub struct TypedPassword(String);

impl TypedPassword {
    /// Wraps what the user typed.
    #[must_use]
    pub const fn new(password: String) -> Self {
        Self(password)
    }

    /// Hands it to the connection attempt, consuming it.
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for TypedPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TypedPassword(<hidden>)")
    }
}

impl Action {
    /// Every action this build has.
    ///
    /// Written out rather than derived, so that adding a variant forces a
    /// decision here, and so a test can ask the question that matters about all
    /// of them at once: is there any way to reach it. Five actions once shipped
    /// with no key and no palette entry at all, and every test agreed with the
    /// mistake because each of them iterated a list that was missing the same
    /// five.
    #[must_use]
    pub fn all() -> Vec<Self> {
        vec![
            Self::RunBuffer,
            Self::RunStatement,
            Self::ExplainPlan,
            Self::AnalyzePlan,
            Self::PlanJumpHotspot,
            Self::PlanJumpEstimateMismatch,
            Self::PlanJumpSeqScan,
            Self::PlanJumpNestedLoop,
            Self::PlanJumpIndexScan,
            Self::PlanJumpParallel,
            Self::PlanJumpSort,
            Self::PlanJumpHash,
            Self::PlanJumpBufferRead,
            Self::PlanJumpCte,
            Self::PlanJumpBitmapScan,
            Self::PlanJumpAggregate,
            Self::PlanJumpMergeJoin,
            Self::PlanJumpMaterialize,
            Self::PlanJumpAppend,
            Self::PlanJumpLimit,
            Self::PlanJumpModifyTable,
            Self::PlanJumpFunctionScan,
            Self::PlanJumpTidScan,
            Self::PlanJumpWindow,
            Self::PlanJumpMultiLoop,
            Self::PlanJumpSubqueryScan,
            Self::PlanJumpSetOp,
            Self::PlanJumpLockRows,
            Self::PlanJumpValuesScan,
            Self::PlanJumpUnique,
            Self::PlanJumpResult,
            Self::PlanJumpProjectSet,
            Self::PlanJumpRecursiveUnion,
            Self::PlanJumpWorkTableScan,
            Self::PlanJumpSampleScan,
            Self::PlanJumpTableFunction,
            Self::PlanJumpGroup,
            Self::PlanJumpMemoize,
            Self::PlanJumpIncrementalSort,
            Self::PlanJumpSubplan,
            Self::PlanJumpIndexOnlyScan,
            Self::PlanJumpGather,
            Self::PlanJumpMergeAppend,
            Self::PlanJumpAntiJoin,
            Self::PlanJumpSemiJoin,
            Self::PlanJumpOuterJoin,
            Self::PlanJumpHeapFetches,
            Self::PlanJumpLossyBitmap,
            Self::PlanJumpWorkerShortfall,
            Self::PlanJumpNeverExecuted,
            Self::PlanJumpDiskSpill,
            Self::PlanJumpFilterDiscard,
            Self::PlanExpandAll,
            Self::PlanCollapseAll,
            Self::CopyPlanSummary,
            Self::CopyPlanNode,
            Self::CopyPlanMarkdown,
            Self::CopyPlanJson,
            Self::CopyPlanCsv,
            Self::CopyPlanTsv,
            Self::CopyPlanYaml,
            Self::CopyPlanNdjson,
            Self::CopyPlanMermaid,
            Self::CopyPlanDot,
            Self::CopyPlanToml,
            Self::CopyPlanXml,
            Self::CopyPlanHtml,
            Self::CopyPlanAscii,
            Self::CopyPlanTree,
            Self::CopyValue,
            Self::GenerateCellUpdate,
            Self::RefreshResult,
            Self::FormatBuffer,
            Self::SwitchTheme,
            Self::OpenSetup,
            Self::OpenConnectionPicker,
            Self::Cancel,
            Self::Quit,
            Self::ToggleHelp,
            Self::FocusNext,
            Self::ShrinkPane,
            Self::GrowPane,
            Self::ZoomPane,
            Self::ToggleErrorDetail,
            Self::Dismiss,
            Self::Move(Direction::Up),
            Self::Move(Direction::Down),
            Self::Move(Direction::Left),
            Self::Move(Direction::Right),
            Self::ToggleSidebar,
            Self::OpenPalette,
            Self::OpenResultControls,
            Self::NarrowColumn,
            Self::WidenColumn,
            Self::BeginPrefix,
            Self::StartFilter,
            Self::ReloadObjects,
            Self::Complete,
            Self::Activate,
            Self::ToggleExpandedRow,
            Self::ToggleInspector,
            Self::Insert('a'),
            Self::Backspace,
            Self::DeleteForward,
            Self::DeleteWordLeft,
            Self::MoveWord(Direction::Left),
            Self::MoveWord(Direction::Right),
            Self::MoveLineStart,
            Self::MoveLineEnd,
            Self::MoveBufferStart,
            Self::MoveBufferEnd,
            Self::MovePage(Direction::Up),
            Self::MovePage(Direction::Down),
            Self::SaveQuery,
            Self::ExportRows,
            Self::OpenQuery,
            Self::PreparePsqlCommand,
            Self::EditPsqlArguments,
            Self::RemovePsqlCommand,
            Self::RemoveSavedQuery,
            Self::ShowDefinition,
            Self::ShowDependencies,
            Self::OpenHistory,
            Self::ToggleHistoryRecording,
            Self::Undo,
            Self::Redo,
            Self::SchemaDiagram,
            Self::ServerActivity,
            Self::SecurityAudit,
            Self::SchemaDiff,
            Self::ImportData,
            Self::RoutineRunner,
            Self::MaintenanceOps,
            Self::QueryPerformance,
            Self::IndexAdvisor,
            Self::WalObservability,
            Self::ConnectionPool,
            Self::DataMasking,
            Self::DataSync,
            Self::SyntheticSeed,
            Self::NewEditorBuffer,
            Self::CloseEditorBuffer,
            Self::SwitchEditorBuffer,
            Self::DuplicateEditorBuffer,
            Self::CloseOtherEditorBuffers,
            Self::NextEditorBuffer,
            Self::PrevEditorBuffer,
            Self::ToggleEditorSplit,
            Self::TogglePinEditorBuffer,
            Self::RenameEditorBuffer,
            Self::SnippetLibrary,
            Self::RestoreSession,
            Self::DiscardRecovery,
            Self::LintBuffer,
            Self::LogicalReplication,
            Self::ClusterConfig,
            Self::StopWatch,
            Self::DataBrowser,
            Self::PlanDiff,
            Self::ResultAnalytics,
            Self::QueryBench,
            Self::SchemaSnapshot,
            Self::SqlRunbook,
            Self::PinResultSnapshot,
            Self::CompareResultSnapshot,
            Self::FindInBuffer,
            Self::ReplaceInBuffer,
            Self::FindNextMatch,
            Self::FindPrevMatch,
            Self::FindToggleCase,
            Self::FindReplaceCurrent,
            Self::FindReplaceAll,
            Self::ToggleLineComment,
            Self::DuplicateLine,
            Self::MoveLineUp,
            Self::MoveLineDown,
            Self::JumpToLine,
            Self::NextStatement,
            Self::PrevStatement,
            Self::DeleteLine,
            Self::StatementOutline,
            Self::FormatStatement,
            Self::ToggleStatementComment,
            Self::WrapStatementInCte,
            Self::WrapStatementInCount,
            Self::ToggleStatementLimit,
            Self::ToggleStatementExplain,
            Self::ToggleStatementDistinct,
            Self::ToggleStatementReturning,
            Self::WrapStatementInSubquery,
            Self::WrapStatementInTempTable,
            Self::WrapStatementInJsonAgg,
            Self::WrapStatementInDoBlock,
            Self::WrapStatementInExists,
            Self::WrapStatementInTempView,
            Self::WrapStatementInMaterializedCte,
            Self::ToggleStatementForUpdate,
            Self::WrapStatementInNotMaterializedCte,
            Self::WrapStatementInRowNumber,
            Self::WrapStatementInPrepare,
            Self::ToggleStatementOnConflictDoNothing,
            Self::WrapStatementInNotExists,
            Self::WrapStatementInJsonPretty,
            Self::WrapStatementInExplainJson,
            Self::ToggleStatementFetchFirst,
            Self::WrapStatementInExplainAnalyzeBuffers,
            Self::WrapStatementInRowJson,
            Self::WrapStatementInDistinctCount,
            Self::ToggleStatementOffset,
            Self::WrapStatementInExplainAnalyzeJson,
            Self::WrapStatementInResultChecksum,
            Self::WrapStatementInDeclareCursor,
            Self::ToggleStatementForShare,
            Self::WrapStatementInExplainVerboseSettings,
            Self::WrapStatementInDuplicateRows,
            Self::WrapStatementInTempTableDrop,
            Self::ToggleStatementForNoKeyUpdate,
            Self::WrapStatementInExplainAnalyzeVerbose,
            Self::WrapStatementInSampleRows,
            Self::WrapStatementInDistinctRows,
            Self::ToggleStatementForKeyShare,
            Self::WrapStatementInExplainCostsOff,
            Self::WrapStatementInExplainWal,
            Self::WrapStatementInFirstRow,
            Self::ToggleStatementUnionAll,
            Self::WrapStatementInExplainYaml,
            Self::WrapStatementInExplainNoTiming,
            Self::WrapStatementInExplainXml,
            Self::ToggleStatementNowait,
            Self::WrapStatementInExplainSummary,
            Self::WrapStatementInExplainSettings,
            Self::WrapStatementInExplainVerbose,
            Self::ToggleStatementSkipLocked,
            Self::WrapStatementInExplainBuffers,
            Self::WrapStatementInColumnNulls,
            Self::ToggleStatementIntersectAll,
            Self::ToggleStatementExceptAll,
            Self::ToggleStatementConcurrently,
            Self::ToggleStatementNotValid,
            Self::ToggleStatementIfExists,
            Self::ToggleStatementIfNotExists,
            Self::WrapStatementInTransaction,
            Self::DeleteStatement,
            Self::StripStatementComments,
            Self::MinifyStatement,
            Self::UppercaseStatementKeywords,
            Self::LowercaseStatementKeywords,
            Self::DuplicateStatement,
            Self::CopyStatementSql,
            Self::ToggleColumnStats,
            Self::JumpToResultColumn,
            Self::JumpToResultRow,
            Self::SortResultColumn,
            Self::ToggleFreezeFirstColumn,
            Self::ResetResultView,
            Self::HideResultColumn,
            Self::ShowAllResultColumns,
            Self::InsertResultColumnName,
            Self::InsertVisibleColumnList,
            Self::InsertCellWhereClause,
            Self::InsertCellNotEqualClause,
            Self::InsertCellIlikeClause,
            Self::InsertCellNotIlikeClause,
            Self::InsertCellIsNotDistinctClause,
            Self::InsertCellIsDistinctClause,
            Self::InsertCellGteClause,
            Self::InsertCellLteClause,
            Self::InsertCellGtClause,
            Self::InsertCellLtClause,
            Self::InsertCellLikeClause,
            Self::InsertCellNotLikeClause,
            Self::InsertCellPrefixClause,
            Self::InsertCellSuffixClause,
            Self::InsertCellIprefixClause,
            Self::InsertCellIsuffixClause,
            Self::InsertRowWhereClause,
            Self::InsertRowJsonbLiteral,
            Self::CopyTableAsNdjson,
            Self::CopyTableAsInsertSql,
            Self::InsertColumnArrayLiteral,
            Self::InsertColumnAnyClause,
            Self::InsertColumnNotAnyClause,
            Self::InsertColumnUnnestCte,
            Self::InsertColumnValuesCte,
            Self::InsertColumnBetweenClause,
            Self::InsertColumnNotBetweenClause,
            Self::InsertColumnNotInList,
            Self::InsertRowUpdateSql,
            Self::InsertRowDeleteSql,
            Self::InsertRowUpsertSql,
            Self::InsertFilterWhereClause,
            Self::InsertResultOrderBy,
            Self::InsertCellSqlLiteral,
            Self::InsertColumnInList,
            Self::CopyColumnInList,
            Self::CopyRowAsJson,
            Self::InsertRowSql,
            Self::CopyRowAsCsv,
            Self::CopyRowAsTsv,
            Self::CopyRowAsMarkdown,
            Self::CopyTableAsMarkdown,
            Self::CopyTableAsCsv,
            Self::CopyTableAsJson,
            Self::CopyTableAsTsv,
            Self::CopyColumnValues,
            Self::CopyColumnDistinctValues,
            Self::CopyColumnStats,
            Self::CopyTableValuesCte,
            Self::CopyRowAsYaml,
            Self::CopyRowHtml,
            Self::CopyRowToml,
            Self::CopyRowXml,
            Self::CopyRowSqlValues,
            Self::CopyRowAscii,
            Self::CopyRowPsqlExpanded,
            Self::CopyRowCopyStdin,
            Self::CopyTableAsYaml,
            Self::CopyTableColumnarJson,
            Self::CopyTableHtml,
            Self::CopyTableSqlValues,
            Self::CopyTableToml,
            Self::CopyTableXml,
            Self::CopyTableAscii,
            Self::CopyTablePsql,
            Self::CopyTablePsqlExpanded,
            Self::CopyTableCopyStdin,
            Self::CopyTableUpsertSql,
            Self::CopyTableTypedValuesCte,
            Self::CopyTableCreateTableSql,
            Self::CopyColumnJsonArray,
            Self::CopyColumnSqlLiterals,
            Self::CopyColumnMarkdownList,
            Self::InsertValuesCte,
            Self::SetSearchPath,
            Self::SetStatementTimeout,
            Self::SetLockTimeout,
            Self::SetIdleInTxTimeout,
            Self::SetSessionTimezone,
            Self::SetApplicationName,
            Self::SetSessionRole,
            Self::SetWorkMem,
            Self::SetSessionJit,
            Self::SetEnableSeqscan,
            Self::SetEnableIndexscan,
            Self::SetEnableIndexonlyscan,
            Self::SetEnableBitmapscan,
            Self::SetEnableSort,
            Self::SetEnableHashagg,
            Self::SetEnableHashjoin,
            Self::SetEnableNestloop,
            Self::SetEnableMergejoin,
            Self::SetEnableMaterial,
            Self::SetEnableMemoize,
            Self::SetEnableIncrementalSort,
            Self::SetEnableGathermerge,
            Self::SetEnableParallelHash,
            Self::SetEnablePartitionPruning,
            Self::SetParallelWorkers,
            Self::SetJoinCollapseLimit,
            Self::SetFromCollapseLimit,
            Self::SetEnableParallelAppend,
            Self::SetEnablePartitionwiseJoin,
            Self::SetEnablePartitionwiseAggregate,
            Self::SetGeqoThreshold,
            Self::SetEnableTidscan,
            Self::SetEnableAsyncAppend,
            Self::SetGeqo,
            Self::SetDefaultStatisticsTarget,
            Self::SetSeqPageCost,
            Self::SetRandomPageCost,
            Self::SetMaintenanceWorkMem,
            Self::SetEffectiveCacheSize,
            Self::SetPlanCacheMode,
            Self::SetConstraintExclusion,
            Self::SetParallelLeaderParticipation,
            Self::SetHashMemMultiplier,
            Self::SetCpuTupleCost,
            Self::SetParallelSetupCost,
            Self::SetParallelTupleCost,
            Self::SetJitAboveCost,
            Self::SetCpuIndexTupleCost,
            Self::SetCpuOperatorCost,
            Self::SetJitInlineAboveCost,
            Self::SetJitOptimizeAboveCost,
            Self::SetMinParallelTableScanSize,
            Self::SetMinParallelIndexScanSize,
            Self::SetCursorTupleFraction,
            Self::SetGeqoEffort,
            Self::SetJitExpressions,
            Self::SetJitTupleDeforming,
            Self::SetGeqoSelectionBias,
            Self::SetGeqoSeed,
            Self::SetSynchronousCommit,
            Self::SetByteaOutput,
            Self::SetIntervalStyle,
            Self::SetExtraFloatDigits,
            Self::SetClientMinMessages,
            Self::SetQuoteAllIdentifiers,
            Self::SetCheckFunctionBodies,
            Self::SetRowSecurity,
            Self::SetDatestyleOrder,
            Self::SetParallelMaintenanceWorkers,
            Self::SetEffectiveIoConcurrency,
            Self::SetVacuumCostDelay,
            Self::ToggleReadOnly,
            Self::SetSessionIsolation,
            Self::BeginTransaction,
            Self::BeginTransactionWithIsolation,
            Self::CommitTransaction,
            Self::RollbackTransaction,
            Self::CreateSavepoint,
            Self::RollbackToSavepoint,
            Self::ReleaseSavepoint,
            Self::FilterBySelectedCell,
            Self::ExcludeBySelectedCell,
            Self::FilterColumnNull,
            Self::FilterColumnNotNull,
            Self::ClearResultFilter,
            Self::ObjectSelectPreview,
            Self::ObjectSelectLatest,
            Self::ObjectColumnDistribution,
            Self::ObjectColumnDistinct,
            Self::ObjectTableSize,
            Self::ObjectTableStats,
            Self::ObjectIndexUsage,
            Self::ObjectColumnNullCheck,
            Self::ObjectAnalyzeTemplate,
            Self::ObjectCollapseAll,
            Self::ClearObjectFilter,
            Self::ObjectColumnDuplicates,
            Self::ObjectTableLocks,
            Self::ObjectTableConstraints,
            Self::ObjectTableTriggers,
            Self::ObjectTablePolicies,
            Self::ObjectTableGrants,
            Self::ObjectTableIoStats,
            Self::ObjectTablePartitions,
            Self::ObjectColumnStats,
            Self::ObjectTableForeignKeys,
            Self::ObjectTableOptions,
            Self::ObjectTableToast,
            Self::ObjectColumnMinMax,
            Self::ObjectTableIndexes,
            Self::ObjectTableVacuumStatus,
            Self::ObjectTableColumns,
            Self::ObjectColumnLengthStats,
            Self::ObjectTableRules,
            Self::ObjectTableSequences,
            Self::ObjectTableDependencies,
            Self::ObjectColumnPercentiles,
            Self::ObjectTablePublications,
            Self::ObjectTableExtendedStats,
            Self::ObjectTableIndexIo,
            Self::ObjectColumnWhitespaceCheck,
            Self::ObjectTableInheritance,
            Self::ObjectTableComments,
            Self::ObjectTableReferencingViews,
            Self::ObjectColumnCaseConflicts,
            Self::ObjectTableReplicaIdentity,
            Self::ObjectTableColumnDefaults,
            Self::ObjectTableBloatEstimate,
            Self::ObjectColumnCardinality,
            Self::ObjectTableAutovacuumThresholds,
            Self::ObjectTableUnusedIndexes,
            Self::ObjectTableColumnGrants,
            Self::ObjectColumnPatternProfile,
            Self::ObjectTableFreezeAge,
            Self::ObjectTableDuplicateIndexes,
            Self::ObjectTableUnindexedFks,
            Self::ObjectColumnEmptyVsNull,
            Self::ObjectTableInvalidIndexes,
            Self::ObjectTableHotUpdates,
            Self::ObjectTableColumnStorage,
            Self::ObjectColumnNonAscii,
            Self::ObjectTableNotValidConstraints,
            Self::ObjectTableDisabledTriggers,
            Self::ObjectTableSeqVsIdxScans,
            Self::ObjectColumnRareValues,
            Self::ObjectTableCheckConstraints,
            Self::ObjectTableDmlActivity,
            Self::ObjectTableColumnCollations,
            Self::ObjectColumnTopLengths,
            Self::ObjectTableExclusionConstraints,
            Self::ObjectTableGeneratedColumns,
            Self::ObjectTablePartialIndexes,
            Self::ObjectColumnPrefixDistribution,
            Self::ObjectSelectSample,
            Self::ObjectColumnIndexes,
            Self::ObjectTableVisibilityMap,
            Self::ObjectColumnTimeBuckets,
            Self::ObjectVacuumTemplate,
            Self::ObjectCreateIndexTemplate,
            Self::ObjectCountRows,
            Self::ObjectInsertTemplate,
            Self::ObjectUpdateTemplate,
            Self::ObjectDeleteTemplate,
            Self::ObjectColumnList,
            Self::ObjectInsertQualifiedName,
            Self::ObjectCopyQualifiedName,
        ]
    }
}

/// A movement direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Up.
    Up,
    /// Down.
    Down,
    /// Left.
    Left,
    /// Right.
    Right,
}

/// The result of a plan-specific database request.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanExecution {
    /// Identity used to reject a late response.
    pub job: JobId,
    /// Whether the target was executed for observed metrics.
    pub analyzed: bool,
    /// Client-measured duration of the plan request.
    pub elapsed: Duration,
    /// Transaction state read after the request, when the connection remained usable.
    pub transaction: TransactionState,
    /// A parsed bounded plan, or a truthful failure.
    pub result: Result<PlanDocument, Diagnostic>,
    /// Whether the session reported that the connection was lost.
    pub connection_lost: bool,
    /// Bounded observed notices and client accounting for the plan request.
    pub notice_report: crate::query::result::NoticeReport,
}

/// Which mouse button produced an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// The primary button.
    Left,
    /// The secondary button.
    Right,
    /// The middle button.
    Middle,
}

/// What a mouse event did.
///
/// This is the application's own vocabulary rather than the terminal library's,
/// so the reducer never depends on a platform event type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    /// A button was pressed.
    Down(MouseButton),
    /// A button was released.
    Up(MouseButton),
    /// A button was held while the pointer moved.
    Drag(MouseButton),
    /// The pointer moved with no button held.
    Moved,
    /// The wheel scrolled down one notch.
    ScrollDown,
    /// The wheel scrolled up one notch.
    ScrollUp,
    /// The wheel scrolled left.
    ScrollLeft,
    /// The wheel scrolled right.
    ScrollRight,
}

/// Modifier keys held during a mouse event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseModifiers {
    /// Shift is held.
    pub shift: bool,
    /// Control is held.
    pub control: bool,
    /// Alt is held.
    pub alt: bool,
}

/// An interactive import failed before or during execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportFailure {
    /// The previewed source could no longer be read. A fresh preview is required.
    Source(Diagnostic),
    /// The import could not be executed with the admitted options and session.
    Execution(Diagnostic),
}

/// Independent root-tree and completion results from one catalogue reload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogueRefresh {
    /// The schema list result.
    pub schemas: Result<Vec<crate::postgres::metadata::SchemaSummary>, Diagnostic>,
    /// The complete snapshot result.
    pub completion: Result<crate::query::completion::CompletionCatalog, Diagnostic>,
    /// Time label observed by the runtime.
    pub loaded_at: String,
}

/// Everything that can change the model.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// A message produced by a server-bound task, scoped to one connection
    /// generation. The runtime wraps asynchronous results before enqueueing
    /// them so a message that was already queued cannot restore facts from a
    /// connection that the user has since replaced.
    ForConnection {
        /// The connection generation that produced the message.
        generation: u64,
        /// The server-bound message.
        message: Box<Self>,
    },
    /// A user intent.
    Action(Action),
    /// The operating system requested termination of the Unix workbench.
    #[cfg(unix)]
    TerminalTermination,
    /// Another program interrupted a client without Unix signals. It is not a
    /// key, so it leaves without asking.
    InterruptSignal,
    /// A user intent accompanied by the runtime's fresh terminal dimensions.
    InputAtSize {
        /// The existing intent resolved by the active keymap.
        action: Action,
        /// Currently observed terminal columns.
        columns: u16,
        /// Currently observed terminal rows.
        rows: u16,
    },
    /// The terminal was resized.
    Resized(u16, u16),
    /// A mouse event, with zero-based screen coordinates.
    Mouse {
        /// What the pointer did.
        kind: MouseKind,
        /// Screen column.
        column: u16,
        /// Screen row.
        row: u16,
        /// Modifiers held during the event.
        modifiers: MouseModifiers,
        /// Elapsed time at the terminal reader. Synthetic events may use the
        /// model's current mouse clock.
        observed_at: Option<Duration>,
    },
    /// Text pasted into the terminal.
    Pasted(String),
    /// A connection attempt succeeded.
    Connected(Box<SessionInfo>),
    /// These settings are not in force, because a proxy lends the server session
    /// to other clients too.
    SettingsHeldBack(Vec<&'static str>),
    /// Typed SQL left something for other clients of a proxy, as the text says.
    SharedSessionWarning(String),
    /// The target of the next attempt is resolved, and the user classified it so.
    TargetClassified(crate::connection::Environment),
    /// The runtime reports the connecting stage now in progress.
    ///
    /// Stages the runtime cannot honestly observe are never sent; the reducer
    /// stores only what it is told.
    ConnectingStep {
        /// The stage in progress.
        step: ConnectingStep,
        /// A display-safe target, such as a profile name or `user@host:port/db`.
        target: String,
    },
    /// A connection attempt failed.
    ConnectionFailed(Box<Diagnostic>),
    /// The connection dropped after being established.
    ConnectionLost,
    /// A background task panicked, so the answer that it owed never comes.
    WorkerStopped {
        /// The place in the source, for a report.
        place: String,
    },
    /// The thread that reads the keys ended by itself. The event loop ends the client.
    InputStopped,
    /// An execution finished. Carries its job identity so a stale result from a
    /// superseded query can be recognised and discarded.
    ExecutionFinished(Box<Execution>),
    /// A plan request finished. It is separate from ordinary execution so a
    /// generated EXPLAIN never enters result, history, or export state.
    PlanFinished(Box<PlanExecution>),
    /// One clipboard sequence was written and flushed. Terminal acceptance is
    /// still unconfirmed, so only safe metadata is carried back.
    ClipboardSent {
        /// Raw UTF-8 bytes sent to the terminal boundary.
        bytes: usize,
        /// Unicode scalar values represented by those bytes.
        characters: usize,
    },
    /// A retained-data effect was refused locally before any I/O.
    RetainedDataUnavailable,
    /// The terminal clipboard write or flush failed.
    ClipboardFailed(Box<Diagnostic>),
    /// The runtime finished discarding the pending recovery journal.
    RecoveryDiscardFinished(Result<(), Box<Diagnostic>>),
    /// The cancellation request was delivered to the server.
    CancellationDelivered(JobId),
    /// The job was withdrawn while waiting for the SQL gate.
    CancelledBeforeSubmission(JobId),
    /// The cancellation request could not be delivered.
    CancellationFailed {
        /// The query for which cancellation was requested.
        job: JobId,
        /// The delivery failure reported by the cancellation connection.
        diagnostic: Box<Diagnostic>,
    },
    /// A physical source was installed for this captured generation.
    NoticeSourceInstalled {
        /// Fixed runtime route.
        source: crate::app::model::NoticeSource,
        /// Opaque local physical identity.
        session_id: crate::app::model::NoticeSessionId,
    },
    /// Committed client accounting, independently of a possibly stale query job.
    NoticeStatus {
        /// Fixed runtime route.
        source: crate::app::model::NoticeSource,
        /// Physical source identity.
        session_id: crate::app::model::NoticeSessionId,
        /// Fixed committed accounting.
        checkpoint: crate::query::result::NoticeCheckpoint,
        /// Latest value-free client summary.
        latest: Option<crate::app::model::NoticeSummary>,
    },
    /// Fixed accounting from a failed connection attempt, not current session facts.
    NoticeAttemptReport {
        /// Fixed connection route.
        source: crate::app::model::NoticeSource,
        /// One delivery identity, not a server value.
        attempt_id: crate::app::model::NoticeSessionId,
        /// Client-only summary from the reported connect failure.
        summary: crate::app::model::NoticeSummary,
    },
    /// Opens one bounded handoff for locally available uninstalled attempts.
    NoticeUninstalledRetirementStarted(u64),
    /// Known counts from a current-generation opened but uninstalled session.
    NoticeUninstalledRetired {
        /// Captured generation; stale attempts are rejected.
        generation: u64,
        /// Opaque local physical/attempt identity.
        session_id: crate::app::model::NoticeSessionId,
        /// Nonmutating observed retirement counts, never current SQL facts.
        counts: crate::query::result::NoticeCounts,
    },
    /// Ends the bounded uninstalled-attempt handoff authority.
    NoticeUninstalledRetirementFinished(u64),
    /// Explicit retirement starts before physical replacement; no SQL is implied.
    NoticeRetirementStarted(u64),
    /// Synchronizes a current physical slot whose Model install event lagged.
    NoticeRetiringSourceInstalled {
        /// Still-owned retiring generation, never relabelled as current.
        generation: u64,
        /// Fixed runtime route.
        source: crate::app::model::NoticeSource,
        /// Runtime-observed opaque identity.
        session_id: crate::app::model::NoticeSessionId,
    },
    /// Actual retirement projection can transfer previous debt only, exactly once.
    NoticeRetired {
        /// Captured retiring generation.
        generation: u64,
        /// Fixed runtime route.
        source: crate::app::model::NoticeSource,
        /// Still-owned opaque physical identity.
        session_id: crate::app::model::NoticeSessionId,
        /// Observed committed plus uncommitted counts at retirement.
        counts: crate::query::result::NoticeCounts,
    },
    /// Ends explicit retirement authority.
    NoticeRetirementFinished(u64),
    /// The schema list finished loading.
    SchemasLoaded(Box<Result<Vec<crate::postgres::metadata::SchemaSummary>, Diagnostic>>),
    /// The root-tree and completion reload finished or the shared read was deferred.
    CatalogueReloaded {
        /// Identity of the reload that requested it.
        request: u64,
        /// Independent read results, or why neither read was admitted.
        result: Box<Result<CatalogueRefresh, CatalogueDeferral>>,
    },
    /// An observed change to the current backend's user SQL revision.
    UserSqlEpoch(u64),
    /// The idle query backend proved the current source identities.
    EffectiveNamespaceObserved {
        /// Identity of the catalogue used to request names.
        request: u64,
        /// SQL revision of the observed backend.
        epoch: u64,
        /// Verified source identities and the declared path.
        namespace: Box<crate::query::completion::EffectiveNamespace>,
    },
    /// A node's children finished loading. Carries the request identity so a
    /// stale answer can be discarded.
    MetadataLoaded {
        /// Which load this answers.
        request: crate::app::tree::RequestId,
        /// The node that asked.
        path: crate::app::tree::NodePath,
        /// What came back.
        payload: Box<Result<crate::app::tree::MetadataPayload, Diagnostic>>,
    },
    /// A node could not load on the shared connection yet.
    MetadataDeferred {
        /// Which load this answers.
        request: crate::app::tree::RequestId,
        /// The node that asked.
        path: crate::app::tree::NodePath,
    },
    /// Live relation metadata finished loading for a pending cell update.
    UpdateTargetLoaded {
        /// Which lookup this answers.
        request: u64,
        /// The resolved relation, or why it could not be read.
        result: Box<Result<crate::postgres::metadata::UpdateRelation, Diagnostic>>,
        /// The query backend's transaction state, observed after a lookup error.
        transaction: Option<TransactionState>,
    },
    /// The saved queries were listed, or the directory could not be read.
    QueriesListed {
        /// Picker request this outcome answers.
        request: u64,
        /// Saved files or the reason listing failed.
        result: Box<Result<Vec<crate::queries::SavedQuery>, Diagnostic>>,
    },
    /// The rows on screen were written to a file, or could not be.
    RowsExported(Box<Result<String, Diagnostic>>),
    /// A saved query was written, or could not be.
    QuerySaved {
        /// Name submitted in the save prompt.
        name: String,
        /// Editor revision represented by the saved SQL.
        source: crate::app::model::SubmissionSource,
        /// Write request that owns any resulting confirmation prompt.
        request: u64,
        /// Outcome of creating, reviewing, or updating the named file.
        result: Box<Result<crate::queries::SavedQueryWrite, Diagnostic>>,
    },
    /// A saved query was read, or could not be.
    QueryLoaded {
        /// Name selected from the library.
        name: String,
        /// The editor that was current when the open was requested.
        source: crate::app::model::SubmissionSource,
        /// The path and raw bytes reviewed by the Open request.
        revision: crate::queries::SavedQueryRevision,
        /// Loaded SQL, a changed review (`None`), or a diagnostic.
        result: Box<Result<Option<String>, Diagnostic>>,
    },
    /// Outcome of moving a confirmed saved query to its recovery sibling.
    QueryRemoved(Box<Result<ReviewedRemoval, Diagnostic>>),
    /// The snippet library was read for this overlay.
    SnippetsListed {
        /// Overlay request.
        request: u64,
        /// Built-in and persisted snippets.
        library: Box<crate::snippet::SnippetLibrary>,
    },
    /// A captured snippet was saved, or storage refused it.
    SnippetCaptured {
        /// Overlay request.
        request: u64,
        /// The created snippet or save failure.
        result: Box<Result<crate::snippet::Snippet, Diagnostic>>,
    },
    /// Outcome of confirming a reviewed snippet removal.
    SnippetRemoved {
        /// Overlay request.
        request: u64,
        /// Identity of the reviewed snippet.
        id: String,
        /// The confirmed removal outcome or a storage diagnostic.
        result: Box<Result<ReviewedRemoval, Diagnostic>>,
    },
    /// An object's dependencies finished loading.
    DependenciesLoaded {
        /// Which request this answers.
        request: crate::app::tree::RequestId,
        /// What was found, or why it could not be.
        result: Box<Result<crate::postgres::metadata::Dependencies, Diagnostic>>,
    },
    /// The tree's own connection is now open, or could not be opened.
    ///
    /// Not opening one is not a failure of the session: the tree falls back to
    /// the connection that is already there, and says which it is using.
    MetadataConnection(crate::app::model::MetadataLink),
    /// An object's definition finished loading.
    DefinitionLoaded {
        /// Which request this answers, so a stale answer is discarded.
        request: crate::app::tree::RequestId,
        /// The definition, or why there is not one.
        result: Box<Result<crate::postgres::metadata::Definition, Diagnostic>>,
    },
    /// The statement history finished loading from disk.
    HistoryLoaded(Vec<crate::history::Entry>),
    /// A statement was offered to the history.
    ///
    /// Carries the entry when one was written, and nothing when it was not, so
    /// the interface never shows a statement as recorded that is not on disk.
    /// It also carries why, because a silently missing entry is a mystery.
    HistoryRecorded {
        /// The entry, when one reached the file.
        entry: Box<Option<crate::history::Entry>>,
        /// What happened to it.
        recorded: crate::history::Recorded,
    },
    /// A frame of elapsed time.
    ///
    /// The reducer reads no clock, so the runtime measures how long the current
    /// statement has been running and passes it in. That keeps every animated
    /// state reproducible in a test.
    Tick {
        /// How long the statement in flight has been running, when one is.
        running_for: Option<std::time::Duration>,
    },
    /// A motion frame, sent only while a short transition is active.
    ///
    /// It advances the motion clock and nothing else: the spinner frame, the
    /// boot reveal and the mouse clock still move only with [`Message::Tick`].
    MotionFrame {
        /// Time since the previous motion frame, measured by the runtime.
        elapsed: std::time::Duration,
    },
    /// The schema ER diagram graph finished loading from pg_catalog.
    SchemaDiagramLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// The loaded schema graph, or why it could not be read.
        result: Box<Result<crate::diagram::SchemaGraph, Diagnostic>>,
    },
    /// The live server activity and lock contention snapshot finished loading.
    ServerActivityLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// The loaded server activity snapshot, or why it could not be read.
        result: Box<Result<crate::activity::ServerActivitySnapshot, Diagnostic>>,
    },
    /// The live security audit (roles, RLS posture/policies, and grants) finished loading.
    SecurityAuditLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// The loaded security audit snapshot, or why it could not be read.
        result: Box<Result<crate::audit::SecurityAuditSnapshot, Diagnostic>>,
    },
    /// The live schema diff finished loading.
    SchemaDiffLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// The loaded schema diff, or why it could not be read.
        result: Box<Result<crate::migration::SchemaDiff, Diagnostic>>,
    },
    /// A source file import preview and inferred column mappings finished loading.
    ImportPreviewLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// The loaded preview, or why it could not be prepared.
        result: Box<Result<crate::transfer::ImportPreview, Diagnostic>>,
    },
    /// A bulk data import execution finished.
    ImportExecuted {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Result summary, or why the import failed.
        result: Box<Result<crate::transfer::ImportResult, ImportFailure>>,
    },
    /// Routine signatures finished loading from catalog.
    RoutinesLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Routine signatures, or error.
        result: Box<Result<Vec<crate::routine::RoutineSignature>, Diagnostic>>,
    },
    /// Routine execution finished.
    RoutineExecuted {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Execution result, or error.
        result: Box<Result<crate::routine::RoutineExecutionResult, Diagnostic>>,
    },
    /// Delivering a cancellation request for the running routine call failed.
    RoutineCancelFailed {
        /// Which call was being cancelled.
        request: u64,
        /// Why the request could not be delivered.
        detail: String,
    },
    /// Routine profiling finished.
    RoutineProfiled {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Profiling report, or error.
        result: Box<Result<crate::routine::RoutineProfileReport, Diagnostic>>,
    },
    /// Maintenance live progress entries loaded from pg_stat_progress_*.
    MaintenanceProgressLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Progress entries, or error.
        result: Box<Result<Vec<crate::ops::MaintenanceProgressEntry>, Diagnostic>>,
    },
    /// Maintenance operation executed.
    MaintenanceExecuted {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Execution result, or error.
        result: Box<Result<crate::ops::MaintenanceResult, Diagnostic>>,
    },
    /// The time limits a maintenance run would have, or why they are unknown.
    MaintenanceLimitsLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// The limits, or a reason fit for the screen.
        result: Result<crate::ops::MaintenanceLimits, String>,
    },
    /// The request to cancel a maintenance run could not be delivered.
    MaintenanceCancelFailed {
        /// The run that was to be cancelled.
        request: u64,
        /// Why it was not delivered.
        reason: String,
    },
    /// Channel subscription registered.
    ChannelSubscribed {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Channel name.
        channel: String,
        /// Result.
        result: Box<Result<(), Diagnostic>>,
    },
    /// Answer to an UNLISTEN.
    ChannelUnsubscribed {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Channel name.
        channel: String,
        /// Result.
        result: Box<Result<(), Diagnostic>>,
    },
    /// Query performance telemetry loaded from pg_stat_statements.
    QueryPerformanceLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Snapshot or error.
        result: Box<Result<crate::perf::QueryPerformanceSnapshot, Diagnostic>>,
    },
    /// Query performance statistics reset executed.
    QueryPerformanceReset {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Result or error.
        result: Box<Result<(), Diagnostic>>,
    },
    /// Index advisor findings and bloat metrics loaded from catalog.
    IndexAdvisorLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Advisor report or error.
        result: Box<Result<crate::advisor::AdvisorReport, Diagnostic>>,
    },
    /// Transaction, WAL, checkpointer, and replication telemetry loaded from catalog.
    WalObservabilityLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Telemetry report or error.
        result: Box<Result<crate::telemetry::TelemetryReport, Diagnostic>>,
    },
    /// Connection pool and PgBouncer telemetry loaded from catalog or pooler.
    ConnectionPoolLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Pool telemetry report or error.
        result: Box<Result<crate::pool::PoolReport, Diagnostic>>,
    },
    /// Data masking analysis and candidate policies loaded from catalog.
    DataMaskingLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Data masking report or error.
        result: Box<Result<crate::mask::MaskReport, Diagnostic>>,
    },
    /// Cross-database table dependencies and topological graph loaded from catalog.
    DataSyncLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Dependency graph or error.
        result: Box<Result<crate::sync::DependencyGraph, Diagnostic>>,
    },
    /// Synthetic fixture seeding plan loaded from catalog.
    SyntheticSeedLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Table generator plan or error.
        result: Box<Result<Vec<crate::seed::TableGenerator>, Diagnostic>>,
    },
    /// Logical replication and replication slot report loaded from catalog.
    LogicalReplicationLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Replication report or error.
        result: Box<Result<crate::replication::ReplicationReport, Diagnostic>>,
    },
    /// Server settings, HBA rules, extensions, tablespaces, and FDW report loaded.
    ClusterConfigLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Cluster report or error.
        result: Box<Result<crate::cluster::ClusterReport, Diagnostic>>,
    },
    /// Timer tick for an active `\watch` polling loop.
    WatchTick,
    /// Keyset-paginated data browser page loaded from PostgreSQL.
    BrowsePageLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Browse result or error.
        result: Box<Result<crate::postgres::crud::BrowsePageResult, Diagnostic>>,
    },
    /// Extended EXPLAIN snapshot loaded for Baseline (A) or Candidate (B).
    ExtendedExplainLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Plan slot (`Baseline` or `Candidate`).
        target: PlanDiffTarget,
        /// Captured snapshot or error.
        result: Box<Result<crate::plandiff::PlanSnapshot, Diagnostic>>,
    },
    /// Hypothetical index test executed via HypoPG.
    HypoIndexTested {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Test result or error.
        result: Box<Result<crate::advisor::HypoIndexTestResult, Diagnostic>>,
    },
    /// Pub/Sub notification dispatched.
    NotificationDispatched {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Channel name.
        channel: String,
        /// Result.
        result: Box<Result<(), Diagnostic>>,
    },
    /// Pub/Sub notifications polled from session buffer.
    NotificationsPolled {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// All that the session holds, and how many it dropped before those.
        notifications: crate::ops::TakenNotifications,
        /// The channels it listens on, or `None` when the server did not say.
        channels: Option<Vec<String>>,
    },
    /// Query benchmark statistics loaded for Baseline (A) or Candidate (B).
    QueryBenchLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Benchmark slot (`Baseline` or `Candidate`).
        target: BenchTarget,
        /// Measured benchmark statistics or error.
        result: Box<Result<crate::bench::BenchStats, Diagnostic>>,
    },
    /// Delivering a cancellation request for the active benchmark run failed.
    QueryBenchCancelFailed(String),
    /// Canonical schema snapshot captured from PostgreSQL catalog.
    SchemaSnapshotLoaded {
        /// Which request this answers, so a late answer is discarded.
        request: u64,
        /// Captured schema snapshot or error.
        result: Box<Result<crate::snapshot::SchemaSnapshot, Diagnostic>>,
    },
    /// Session `search_path` update finished on PostgreSQL.
    SearchPathUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Authoritative server `current_setting('search_path')`, or diagnostic.
        result: Box<Result<String, Diagnostic>>,
    },
    /// Session `ROLE` update finished on PostgreSQL.
    SessionRoleUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Authoritative server `current_user`, or diagnostic.
        result: Box<Result<String, Diagnostic>>,
    },
    /// Session `work_mem` update finished on PostgreSQL.
    WorkMemUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Authoritative server `SHOW work_mem`, or diagnostic.
        result: Box<Result<String, Diagnostic>>,
    },
    /// Session planner diagnostic GUC update finished on PostgreSQL.
    PlannerGucUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Which planner GUC was updated.
        kind: crate::connection::SessionPlannerGuc,
        /// Authoritative server `SHOW <guc>`, or diagnostic.
        result: Box<Result<String, Diagnostic>>,
    },
    /// Updating `statement_timeout`, `lock_timeout`, or `idle_in_transaction_session_timeout` finished.
    SessionTimeoutUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Which timeout setting was updated.
        kind: crate::connection::SessionTimeoutKind,
        /// Validated duration applied to PostgreSQL.
        duration: std::time::Duration,
        /// Server-reported `SHOW` value or diagnostic error.
        result: Box<Result<String, Diagnostic>>,
    },
    /// Updating session `default_transaction_read_only` finished.
    SessionReadOnlyUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Requested read-only state (`true` for READ ONLY, `false` for READ WRITE).
        requested: bool,
        /// Effective server-reported read-only state (including replicas in recovery), or diagnostic.
        result: Box<Result<bool, Diagnostic>>,
    },
    /// Updating session `default_transaction_isolation` finished.
    SessionIsolationUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Requested PostgreSQL isolation level.
        level: crate::query::tx::IsolationLevel,
        /// Server-reported `SHOW default_transaction_isolation` string or diagnostic.
        result: Box<Result<String, Diagnostic>>,
    },
    /// Updating session `TimeZone` finished on PostgreSQL.
    SessionTimezoneUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Server-confirmed `SHOW TimeZone` string or diagnostic.
        result: Box<Result<String, Diagnostic>>,
    },
    /// Updating session `application_name` finished on PostgreSQL.
    ApplicationNameUpdated {
        /// Connection generation that issued the request.
        generation: u64,
        /// Server-confirmed `SHOW application_name` string or diagnostic.
        result: Box<Result<String, Diagnostic>>,
    },
    /// An explicit transaction or savepoint control statement finished on PostgreSQL.
    TransactionControlFinished {
        /// Connection generation that issued the request.
        generation: u64,
        /// The operation that was executed.
        operation: crate::query::tx::TxOperation,
        /// Truthful server-reported transaction state after the attempt.
        transaction: crate::query::result::TransactionState,
        /// Server-confirmed isolation level when a transaction opened cleanly.
        isolation: Option<crate::query::tx::IsolationLevel>,
        /// Diagnostic when the control statement failed or was refused.
        error: Option<Box<Diagnostic>>,
    },
    /// Bundled offline Nerd Font Symbols installation finished.
    FontInstallFinished(Box<Result<crate::platform::font::FontInstallOutcome, Diagnostic>>),
    /// Saving studio preferences to `config.toml` finished.
    PreferencesSaved {
        /// Target configuration file path.
        path: std::path::PathBuf,
        /// True when triggered by first-run Skip writing defaults.
        skipped: bool,
        /// Success or diagnostic error.
        result: Box<Result<(), Diagnostic>>,
    },
}

/// Work the runtime should perform on the application's behalf.
///
/// Effects carry everything the executor needs. The reducer never performs I/O,
/// which is what lets the whole state machine be tested without a database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Open the connection.
    Connect,
    /// Try the connection again with a password the user has just typed.
    ///
    /// The password travels no further than the connection attempt: it is not
    /// stored in the model, in configuration, or anywhere on disk.
    Reconnect {
        /// What was typed. Its `Debug` never prints it.
        password: TypedPassword,
    },
    /// Resolve and open the selected named profile, or the default route.
    ///
    /// Only the profile name crosses the reducer/runtime boundary. The runtime
    /// resolves targets and holds credentials outside the application model.
    ConnectProfile {
        /// `Some` selects that profile; `None` uses normal defaults.
        profile: Option<String>,
    },
    /// Resolve and open what the command line named, with the same flags.
    ///
    /// The address stays in the runtime, because it may hold a password.
    ConnectAsStarted,
    /// Run SQL under a job identity.
    Execute {
        /// Identity to report back with the result.
        job: JobId,
        /// The SQL to run.
        sql: String,
    },
    /// Run a named-parameter template with secret values held only for this job.
    ExecuteParameterized {
        /// Identity to report back with the result.
        job: JobId,
        /// The original SQL template, retained for history and diagnostics.
        sql: String,
        /// Values to bind at the PostgreSQL simple-query boundary.
        parameters: crate::query::ParameterBindings,
    },
    /// Ask PostgreSQL for a structured EXPLAIN plan under a job identity.
    Explain {
        /// Identity to report back with the plan.
        job: JobId,
        /// The one statement selected by the reducer.
        sql: String,
        /// Whether to execute the target to collect observed metrics.
        analyze: bool,
    },
    /// Send one already-confirmed result value through the terminal as OSC 52.
    ///
    /// The payload's Debug representation is redacted and it is created only
    /// after the reducer has revalidated the retained result cell.
    CopyValue {
        /// Exact selected text, consumed by the interactive runtime.
        payload: crate::clipboard::ClipboardPayload,
    },
    /// Ask the server to cancel a job.
    Cancel {
        /// Identity of the job being cancelled.
        job: JobId,
    },
    /// Leave the application.
    Quit,
    /// Leave after external termination and preserve the recovery checkpoint.
    ShutdownAfterSignal,
    /// Delete the pending journal with the workbench's recovery slot held.
    DiscardRecoveryJournal,
    /// Load the root tree and local completion catalogue together.
    ReloadCatalogue {
        /// Identity used to discard a late response after another reload.
        request: u64,
    },
    /// Read an object's definition.
    LoadDefinition {
        /// Identity to report back with.
        request: crate::app::tree::RequestId,
        /// The object to describe.
        object: Box<crate::postgres::metadata::ObjectSummary>,
    },
    /// List the saved queries for this picker request.
    ListQueries(u64),
    /// Write the buffer to a named file in the saved queries directory.
    SaveQuery {
        /// The name, which is checked before it reaches the filesystem.
        name: String,
        /// The SQL to write.
        sql: String,
        /// Editor revision represented by this SQL.
        source: crate::app::model::SubmissionSource,
        /// Request that owns the Save prompt and any collision review.
        request: u64,
        /// Expected association or explicit replacement review.
        intent: crate::queries::SavedQueryWriteIntent,
    },
    /// Write the rows on screen to a file.
    ///
    /// The rows themselves are not carried: they are in the model, which the
    /// runtime has, and copying ten thousand of them to ask for them to be
    /// written would be a strange way to save memory.
    ExportRows {
        /// Where to write, as the user typed it.
        path: String,
        /// Which shape the user selected before naming the destination.
        format: crate::app::model::ExportFormat,
    },
    /// Read the saved query version shown in the picker.
    LoadQuery {
        /// The reviewed library name.
        name: String,
        /// The exact path that supplied the listing.
        path: std::path::PathBuf,
        /// Identity of the raw bytes shown in the listing and preview.
        version: crate::platform::FileVersion,
        /// The editor that requested the open.
        source: crate::app::model::SubmissionSource,
    },
    /// Move an explicitly reviewed saved query to its recovery sibling.
    RemoveSavedQuery {
        /// Library name that was reviewed.
        name: String,
        /// Exact reviewed path associated with that name.
        path: std::path::PathBuf,
        /// Exact raw file contents captured when the listing was read.
        version: crate::platform::FileVersion,
    },
    /// Read snippets from the configured library for this request.
    ListSnippets(u64),
    /// Persist a new snippet from the editor.
    CaptureSnippet {
        /// Overlay request.
        request: u64,
        /// Editor SQL to capture.
        sql: String,
    },
    /// Move one reviewed user snippet out of the configured library.
    RemoveSnippet {
        /// Overlay request.
        request: u64,
        /// Identity of the reviewed snippet.
        id: String,
        /// Exact reviewed source path.
        path: std::path::PathBuf,
        /// Exact raw file contents captured when the snippet was loaded or saved.
        version: crate::platform::FileVersion,
    },
    /// Read what an object depends on and what depends on it.
    LoadDependencies {
        /// Identity to report back with.
        request: crate::app::tree::RequestId,
        /// The object to ask about.
        object: Box<crate::postgres::metadata::ObjectSummary>,
    },
    /// Read the statement history from disk.
    LoadHistory,
    /// Offer a statement to the history.
    RecordHistory {
        /// The SQL that ran.
        sql: String,
        /// How it ended.
        outcome: crate::history::Outcome,
        /// How long it took.
        elapsed: std::time::Duration,
    },
    /// Observe name resolution on the idle query backend for this snapshot.
    ObserveEffectiveNamespace {
        /// Identity of the published catalogue.
        request: u64,
        /// Canonical relation names to resolve on the query backend.
        names: Vec<String>,
    },
    /// Load a node's children.
    LoadMetadata {
        /// Identity to report back with.
        request: crate::app::tree::RequestId,
        /// The node that asked.
        path: crate::app::tree::NodePath,
        /// What to fetch.
        query: crate::app::tree::MetadataQuery,
    },
    /// Resolve a result source relation and read its update metadata.
    LoadUpdateTarget {
        /// Identity used to reject a late response.
        request: u64,
        /// The source relation named by the retained SELECT.
        relation: crate::query::RelationReference,
    },
    /// Read the same metadata for a statement that is only drafted, so a read-only
    /// session may ask too. Answered by [`Message::UpdateTargetLoaded`].
    LoadRowKey {
        /// Identity used to reject a late response.
        request: u64,
        /// The source relation named by the retained SELECT.
        relation: crate::query::RelationReference,
    },
    /// Read the schema entity-relationship diagram graph from pg_catalog.
    LoadSchemaDiagram {
        /// Identity used to reject a late response.
        request: u64,
        /// Optional schema filter. None includes all user schemas.
        schema: Option<String>,
    },
    /// Read the live server activity and lock blocker tree from pg_stat_activity and pg_locks.
    LoadServerActivity {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Read the live roles, Row-Level Security posture/policies, and privilege grants.
    LoadSecurityAudit {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Read the schema diff between two schemas.
    LoadSchemaDiff {
        /// Identity used to reject a late response.
        request: u64,
        /// Source schema name.
        source_schema: String,
        /// Target schema name.
        target_schema: String,
    },
    /// Load a source file preview and infer column mappings for bulk import.
    LoadImportPreview {
        /// Identity used to reject a late response.
        request: u64,
        /// Source file path.
        file_path: String,
        /// Target schema name.
        schema: String,
        /// Target table name.
        table: String,
    },
    /// Execute a bulk data import into the database.
    ExecuteImport {
        /// Query session on which this exact configuration was admitted.
        connection: crate::app::model::ImportConnection,
        /// Identity used to reject a late response.
        request: u64,
        /// Import options.
        options: crate::transfer::ImportOptions,
        /// Raw file bytes to stream.
        data: Vec<u8>,
    },
    /// Discover available routine signatures from pg_proc.
    LoadRoutines {
        /// Identity used to reject a late response.
        request: u64,
        /// Optional schema filter.
        schema: Option<String>,
    },
    /// Call one routine, rolling its changes back or keeping them.
    ExecuteRoutine {
        /// Identity used to reject a late response.
        request: u64,
        /// Connection generation the call was accepted on.
        generation: u64,
        /// The routine as it was shown, and how to call it.
        call: Box<crate::routine::RoutineCall>,
    },
    /// Cancel the routine call that is running on the user's session.
    CancelRoutine,
    /// Profile a routine.
    ProfileRoutine {
        /// Identity used to reject a late response.
        request: u64,
        /// The routine as it was shown.
        routine: Box<crate::routine::RoutineSignature>,
        /// The values set for its sample call.
        args: std::collections::BTreeMap<String, crate::routine::RoutineArgument>,
    },
    /// Load maintenance live progress from pg_stat_progress_*.
    LoadMaintenanceProgress {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Execute maintenance operation (vacuum, analyze, reindex) on the query
    /// connection, under that connection's own time limits.
    ExecuteMaintenance {
        /// Identity used to reject a late response.
        request: u64,
        /// Maintenance options.
        options: crate::ops::MaintenanceOptions,
    },
    /// Ask the server to cancel a running maintenance operation.
    CancelMaintenance {
        /// The run to cancel.
        request: u64,
    },
    /// Read the time limits the query connection puts on maintenance.
    LoadMaintenanceLimits {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Subscribe to a pub/sub channel using LISTEN.
    SubscribeChannel {
        /// Identity used to reject a late response.
        request: u64,
        /// Channel name.
        channel: String,
    },
    /// Unsubscribe from a pub/sub channel using UNLISTEN.
    UnsubscribeChannel {
        /// Identity used to reject a late response.
        request: u64,
        /// Channel name.
        channel: String,
    },
    /// Dispatch a pub/sub notification using NOTIFY.
    DispatchNotification {
        /// Identity used to reject a late response.
        request: u64,
        /// Channel name.
        channel: String,
        /// Optional payload string.
        payload: Option<String>,
    },
    /// Read the notifications that the session holds, which stay there.
    PollNotifications {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Forget the notifications that the screen showed, and read what is left.
    ClearNotifications {
        /// Identity used to reject a late response.
        request: u64,
        /// How many the session had received when the screen last read them.
        received: u64,
    },
    /// Load query performance snapshot from pg_stat_statements.
    LoadQueryPerformance {
        /// Identity used to reject a late response.
        request: u64,
        /// Desired sort order.
        sort_order: crate::perf::PerformanceSortOrder,
        /// Maximum number of statements to return.
        limit: usize,
    },
    /// Reset query performance statistics in pg_stat_statements.
    ResetQueryPerformance {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Load index advisor, bloat metrics, and unindexed foreign keys.
    LoadIndexAdvisor {
        /// Identity used to reject a late response.
        request: u64,
        /// Minimum table or index size threshold in bytes.
        min_size_bytes: u64,
    },
    /// Test a proposed index against a query using HypoPG.
    TestHypoIndex {
        /// Identity used to reject a late response.
        request: u64,
        /// Evaluated query statement.
        query: String,
        /// Proposed index definition SQL.
        create_index_sql: String,
    },
    /// Load transaction, WAL, checkpointer, and replication telemetry.
    LoadWalObservability {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Load connection pool and PgBouncer telemetry.
    LoadConnectionPool {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Load data masking analysis and candidate policies.
    LoadDataMasking {
        /// Identity used to reject a late response.
        request: u64,
        /// Optional schema name to analyze.
        schema: Option<String>,
    },
    /// Load cross-database table dependencies and topological graph.
    LoadDataSync {
        /// Identity used to reject a late response.
        request: u64,
        /// Optional schema name to inspect.
        schema: Option<String>,
    },
    /// Load synthetic fixture seeding plan.
    LoadSyntheticSeed {
        /// Identity used to reject a late response.
        request: u64,
        /// Optional schema name to inspect.
        schema: Option<String>,
    },
    /// Load logical replication publications, subscriptions, and slots report.
    LoadLogicalReplication {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Load server settings, HBA, extensions, tablespaces, and FDWs report.
    LoadClusterConfig {
        /// Identity used to reject a late response.
        request: u64,
    },
    /// Load one keyset-paginated data browser page for a table.
    LoadBrowsePage {
        /// Identity used to reject a late response.
        request: u64,
        /// Keyset browse parameters.
        browse: crate::crud::BrowseRequest,
    },
    /// Capture an extended `EXPLAIN (FORMAT JSON, ...)` plan snapshot.
    LoadExtendedExplain {
        /// Identity used to reject a late response.
        request: u64,
        /// Plan slot (`Baseline` or `Candidate`).
        target: PlanDiffTarget,
        /// SQL statement to explain.
        sql: String,
        /// Whether to execute `ANALYZE, BUFFERS, WAL` inside a rollback transaction.
        analyze: bool,
    },
    /// Execute warmup and measured benchmark iterations for one SQL statement.
    RunQueryBench {
        /// Identity used to reject a late response.
        request: u64,
        /// Benchmark slot (`Baseline` or `Candidate`).
        target: BenchTarget,
        /// SQL statement to benchmark.
        sql: String,
        /// Warmup, measured iteration, and rollback isolation configuration.
        config: crate::bench::BenchConfig,
    },
    /// Request cancellation of the active benchmark run without blocking its gate.
    CancelQueryBench,
    /// Capture a bounded canonical schema snapshot from PostgreSQL catalog.
    CaptureSchemaSnapshot {
        /// Identity used to reject a late response.
        request: u64,
        /// Optional single schema filter.
        schema: Option<String>,
    },
    /// Update the active PostgreSQL session's `search_path`.
    SetSearchPath {
        /// Connection generation that issued the request.
        generation: u64,
        /// Validated schema names in order.
        schemas: Vec<String>,
    },
    /// Update one live PostgreSQL session timeout (`statement_timeout`, `lock_timeout`, or `idle_in_transaction_session_timeout`).
    SetSessionTimeout {
        /// Connection generation that issued the request.
        generation: u64,
        /// Which timeout setting to change.
        kind: crate::connection::SessionTimeoutKind,
        /// Validated duration (`0` disables the timeout).
        duration: std::time::Duration,
    },
    /// Update `SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY | READ WRITE`.
    SetSessionReadOnly {
        /// Connection generation that issued the request.
        generation: u64,
        /// Whether subsequent transactions should default to READ ONLY.
        read_only: bool,
    },
    /// Update `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL ...`.
    SetSessionIsolation {
        /// Connection generation that issued the request.
        generation: u64,
        /// Requested isolation level for subsequent transactions.
        level: crate::query::tx::IsolationLevel,
    },
    /// Update or reset `TimeZone` on the active PostgreSQL session.
    SetSessionTimezone {
        /// Connection generation that issued the request.
        generation: u64,
        /// Validated time zone name, or `None` to run `RESET TimeZone`.
        timezone: Option<String>,
    },
    /// Update or reset `application_name` on the active PostgreSQL session.
    SetApplicationName {
        /// Connection generation that issued the request.
        generation: u64,
        /// Validated printable ASCII name, or `None` to run `RESET application_name`.
        name: Option<String>,
    },
    /// Switch or reset effective session `ROLE` on the active PostgreSQL session.
    SetSessionRole {
        /// Connection generation that issued the request.
        generation: u64,
        /// Validated role identifier, or `None` to run `RESET ROLE`.
        role: Option<String>,
    },
    /// Update or reset session `work_mem` on the active PostgreSQL session.
    SetWorkMem {
        /// Connection generation that issued the request.
        generation: u64,
        /// Normalized memory string (e.g. `"64MB"`), or `None` to run `RESET work_mem`.
        work_mem: Option<String>,
    },
    /// Update or reset one session planner diagnostic GUC on PostgreSQL.
    SetPlannerGuc {
        /// Connection generation that issued the request.
        generation: u64,
        /// Which planner GUC to update or reset.
        kind: crate::connection::SessionPlannerGuc,
        /// Normalized GUC value, or `None` to run `RESET <guc>`.
        value: Option<String>,
    },
    /// Execute an explicit transaction or savepoint control statement on PostgreSQL.
    ExecuteTransactionControl {
        /// Connection generation that issued the request.
        generation: u64,
        /// Transaction or savepoint operation to execute.
        operation: crate::query::tx::TxOperation,
    },
    /// Install bundled offline `SymbolsNerdFontMono-Regular.ttf` into the user font directory.
    InstallNerdFontSymbols,
    /// Persist `[ui]` preferences atomically into `config.toml`.
    SavePreferences {
        /// `[ui]` fields to persist.
        patch: crate::app::setup::UiPreferencesPatch,
        /// True when writing defaults because the user skipped first-run setup.
        skipped: bool,
    },
    /// Toggle terminal mouse capture dynamically while full-screen is open.
    SetMouseCapture(bool),
}
