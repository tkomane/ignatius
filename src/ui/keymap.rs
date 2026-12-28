//! Key bindings.
//!
//! Bindings are data, not a match arm buried in the event loop, so they can be
//! listed in help, shown as hints, checked for conflicts, and later replaced from
//! configuration without touching behaviour.
//!
//! No binding assumes prior knowledge of a modal editor. Every action is
//! reachable with a named key, and every default is listed in
//! `docs/design/keymap.md`.
//!
//! Bindings can be replaced from configuration. Three things are errors rather
//! than things to ignore: an action name this build does not know, a key it
//! cannot parse, and two actions on one key. A file whose whole purpose is to
//! say what the keyboard does must not contain a line that quietly does
//! nothing.

use crate::app::discovery::{KeyBindingSnapshot, KeyChordSnapshot, KeymapSnapshot};
use crate::app::message::{Action, Direction};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// One key binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// The key that triggers it.
    pub code: KeyCode,
    /// Modifiers that must be held.
    pub modifiers: KeyModifiers,
    /// What it does.
    pub action: Action,
    /// How it is described in help and hints.
    pub description: &'static str,
    /// Whether it appears in the footer hint line.
    pub is_hint: bool,
    /// Prefer the portable chord to this built-in alias in discovery.
    after_chord: bool,
}

impl Binding {
    /// The key as a person would write it, for example `Ctrl+C`.
    #[must_use]
    pub fn key_label(&self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            parts.push("Ctrl".to_owned());
        }
        if self.modifiers.contains(KeyModifiers::ALT) {
            parts.push("Alt".to_owned());
        }
        if self.modifiers.contains(KeyModifiers::SHIFT) {
            parts.push("Shift".to_owned());
        }
        parts.push(match self.code {
            KeyCode::F(n) => format!("F{n}"),
            KeyCode::Char(' ') => "Space".to_owned(),
            KeyCode::Char(c) => c.to_ascii_uppercase().to_string(),
            KeyCode::Esc => "Esc".to_owned(),
            KeyCode::Tab => "Tab".to_owned(),
            KeyCode::Enter => "Enter".to_owned(),
            KeyCode::Backspace => "Backspace".to_owned(),
            KeyCode::Up => "Up".to_owned(),
            KeyCode::Down => "Down".to_owned(),
            KeyCode::Left => "Left".to_owned(),
            KeyCode::Right => "Right".to_owned(),
            other => format!("{other:?}"),
        });
        parts.join("+")
    }
}

/// Actions that can be bound from configuration, by the name used there.
///
/// One table, used to parse the file, to report an unknown name with the list
/// of real ones, and to generate the documentation. Direction/page movement
/// keeps its pane-relative defaults; line and buffer boundaries can be rebound.
pub const CONFIGURABLE: &[(&str, Action)] = &[
    ("run-buffer", Action::RunBuffer),
    ("run-statement", Action::RunStatement),
    ("refresh-result", Action::RefreshResult),
    ("format-buffer", Action::FormatBuffer),
    ("switch-theme", Action::SwitchTheme),
    ("tune-preferences", Action::OpenSetup),
    ("cancel", Action::Cancel),
    ("quit", Action::Quit),
    ("toggle-help", Action::ToggleHelp),
    ("focus-next", Action::FocusNext),
    ("toggle-error-detail", Action::ToggleErrorDetail),
    ("dismiss", Action::Dismiss),
    ("toggle-sidebar", Action::ToggleSidebar),
    ("shrink-pane", Action::ShrinkPane),
    ("grow-pane", Action::GrowPane),
    ("zoom-pane", Action::ZoomPane),
    ("open-palette", Action::OpenPalette),
    ("open-result-grid", Action::OpenResultControls),
    ("narrow-column", Action::NarrowColumn),
    ("widen-column", Action::WidenColumn),
    ("begin-prefix", Action::BeginPrefix),
    ("start-filter", Action::StartFilter),
    ("reload-objects", Action::ReloadObjects),
    ("complete", Action::Complete),
    ("show-definition", Action::ShowDefinition),
    ("show-dependencies", Action::ShowDependencies),
    ("save-query", Action::SaveQuery),
    ("export-rows", Action::ExportRows),
    ("open-query", Action::OpenQuery),
    ("prepare-psql-command", Action::PreparePsqlCommand),
    ("edit-psql-arguments", Action::EditPsqlArguments),
    ("remove-psql-command", Action::RemovePsqlCommand),
    ("remove-saved-query", Action::RemoveSavedQuery),
    ("open-history", Action::OpenHistory),
    ("toggle-history-recording", Action::ToggleHistoryRecording),
    ("toggle-expanded-row", Action::ToggleExpandedRow),
    ("toggle-inspector", Action::ToggleInspector),
    ("undo", Action::Undo),
    ("redo", Action::Redo),
    ("delete-forward", Action::DeleteForward),
    ("delete-word-left", Action::DeleteWordLeft),
    ("move-line-start", Action::MoveLineStart),
    ("move-line-end", Action::MoveLineEnd),
    ("move-buffer-start", Action::MoveBufferStart),
    ("move-buffer-end", Action::MoveBufferEnd),
    ("schema-diagram", Action::SchemaDiagram),
    ("server-activity", Action::ServerActivity),
    ("security-audit", Action::SecurityAudit),
    ("schema-diff", Action::SchemaDiff),
    ("import-data", Action::ImportData),
    ("routine-runner", Action::RoutineRunner),
    ("maintenance-ops", Action::MaintenanceOps),
    ("query-performance", Action::QueryPerformance),
    ("index-advisor", Action::IndexAdvisor),
    ("wal-observability", Action::WalObservability),
    ("connection-pool", Action::ConnectionPool),
    ("data-masking", Action::DataMasking),
    ("data-sync", Action::DataSync),
    ("synthetic-seed", Action::SyntheticSeed),
    ("new-buffer", Action::NewEditorBuffer),
    ("close-buffer", Action::CloseEditorBuffer),
    ("next-buffer", Action::NextEditorBuffer),
    ("prev-buffer", Action::PrevEditorBuffer),
    ("split-buffer", Action::ToggleEditorSplit),
    ("pin-buffer", Action::TogglePinEditorBuffer),
    ("rename-buffer", Action::RenameEditorBuffer),
    ("snippet-library", Action::SnippetLibrary),
    ("restore-session", Action::RestoreSession),
    ("discard-recovery", Action::DiscardRecovery),
    ("lint-sql", Action::LintBuffer),
    ("logical-replication", Action::LogicalReplication),
    ("cluster-config", Action::ClusterConfig),
    ("stop-watch", Action::StopWatch),
    ("data-browser", Action::DataBrowser),
    ("plan-diff", Action::PlanDiff),
    ("result-analytics", Action::ResultAnalytics),
    ("query-bench", Action::QueryBench),
    ("schema-snapshot", Action::SchemaSnapshot),
    ("sql-runbook", Action::SqlRunbook),
    ("pin-result", Action::PinResultSnapshot),
    ("compare-result", Action::CompareResultSnapshot),
    ("find-in-buffer", Action::FindInBuffer),
    ("replace-in-buffer", Action::ReplaceInBuffer),
    ("find-next", Action::FindNextMatch),
    ("find-prev", Action::FindPrevMatch),
    ("toggle-comment", Action::ToggleLineComment),
    ("duplicate-line", Action::DuplicateLine),
    ("move-line-up", Action::MoveLineUp),
    ("move-line-down", Action::MoveLineDown),
    ("jump-to-line", Action::JumpToLine),
    ("switch-buffer", Action::SwitchEditorBuffer),
    ("duplicate-buffer", Action::DuplicateEditorBuffer),
    ("close-other-buffers", Action::CloseOtherEditorBuffers),
    ("next-statement", Action::NextStatement),
    ("prev-statement", Action::PrevStatement),
    ("delete-line", Action::DeleteLine),
    ("statement-outline", Action::StatementOutline),
    ("format-statement", Action::FormatStatement),
    ("toggle-statement-comment", Action::ToggleStatementComment),
    ("wrap-statement-in-cte", Action::WrapStatementInCte),
    ("wrap-statement-in-count", Action::WrapStatementInCount),
    ("toggle-statement-limit", Action::ToggleStatementLimit),
    ("toggle-statement-explain", Action::ToggleStatementExplain),
    ("toggle-statement-distinct", Action::ToggleStatementDistinct),
    (
        "toggle-statement-returning",
        Action::ToggleStatementReturning,
    ),
    (
        "wrap-statement-in-subquery",
        Action::WrapStatementInSubquery,
    ),
    (
        "wrap-statement-in-temp-table",
        Action::WrapStatementInTempTable,
    ),
    ("wrap-statement-in-json-agg", Action::WrapStatementInJsonAgg),
    ("wrap-statement-in-do-block", Action::WrapStatementInDoBlock),
    ("wrap-statement-in-exists", Action::WrapStatementInExists),
    (
        "wrap-statement-in-temp-view",
        Action::WrapStatementInTempView,
    ),
    (
        "wrap-statement-in-materialized-cte",
        Action::WrapStatementInMaterializedCte,
    ),
    (
        "toggle-statement-for-update",
        Action::ToggleStatementForUpdate,
    ),
    (
        "wrap-statement-in-not-materialized-cte",
        Action::WrapStatementInNotMaterializedCte,
    ),
    (
        "wrap-statement-in-row-number",
        Action::WrapStatementInRowNumber,
    ),
    ("wrap-statement-in-prepare", Action::WrapStatementInPrepare),
    (
        "toggle-statement-on-conflict-do-nothing",
        Action::ToggleStatementOnConflictDoNothing,
    ),
    (
        "wrap-statement-in-not-exists",
        Action::WrapStatementInNotExists,
    ),
    (
        "wrap-statement-in-json-pretty",
        Action::WrapStatementInJsonPretty,
    ),
    (
        "wrap-statement-in-explain-json",
        Action::WrapStatementInExplainJson,
    ),
    (
        "toggle-statement-fetch-first",
        Action::ToggleStatementFetchFirst,
    ),
    (
        "wrap-statement-in-explain-analyze-buffers",
        Action::WrapStatementInExplainAnalyzeBuffers,
    ),
    ("wrap-statement-in-row-json", Action::WrapStatementInRowJson),
    (
        "wrap-statement-in-distinct-count",
        Action::WrapStatementInDistinctCount,
    ),
    ("toggle-statement-offset", Action::ToggleStatementOffset),
    (
        "wrap-statement-in-explain-analyze-json",
        Action::WrapStatementInExplainAnalyzeJson,
    ),
    (
        "wrap-statement-in-result-checksum",
        Action::WrapStatementInResultChecksum,
    ),
    (
        "wrap-statement-in-declare-cursor",
        Action::WrapStatementInDeclareCursor,
    ),
    (
        "toggle-statement-for-share",
        Action::ToggleStatementForShare,
    ),
    (
        "wrap-statement-in-explain-verbose-settings",
        Action::WrapStatementInExplainVerboseSettings,
    ),
    (
        "wrap-statement-in-duplicate-rows",
        Action::WrapStatementInDuplicateRows,
    ),
    (
        "wrap-statement-in-temp-table-drop",
        Action::WrapStatementInTempTableDrop,
    ),
    (
        "toggle-statement-for-no-key-update",
        Action::ToggleStatementForNoKeyUpdate,
    ),
    (
        "wrap-statement-in-explain-analyze-verbose",
        Action::WrapStatementInExplainAnalyzeVerbose,
    ),
    (
        "wrap-statement-in-sample-rows",
        Action::WrapStatementInSampleRows,
    ),
    (
        "wrap-statement-in-distinct-rows",
        Action::WrapStatementInDistinctRows,
    ),
    (
        "toggle-statement-for-key-share",
        Action::ToggleStatementForKeyShare,
    ),
    (
        "wrap-statement-in-explain-costs-off",
        Action::WrapStatementInExplainCostsOff,
    ),
    (
        "wrap-statement-in-explain-wal",
        Action::WrapStatementInExplainWal,
    ),
    (
        "wrap-statement-in-first-row",
        Action::WrapStatementInFirstRow,
    ),
    (
        "toggle-statement-union-all",
        Action::ToggleStatementUnionAll,
    ),
    (
        "wrap-statement-in-explain-yaml",
        Action::WrapStatementInExplainYaml,
    ),
    (
        "wrap-statement-in-explain-no-timing",
        Action::WrapStatementInExplainNoTiming,
    ),
    (
        "wrap-statement-in-explain-xml",
        Action::WrapStatementInExplainXml,
    ),
    ("toggle-statement-nowait", Action::ToggleStatementNowait),
    (
        "wrap-statement-in-explain-summary",
        Action::WrapStatementInExplainSummary,
    ),
    (
        "wrap-statement-in-explain-settings",
        Action::WrapStatementInExplainSettings,
    ),
    (
        "wrap-statement-in-explain-verbose",
        Action::WrapStatementInExplainVerbose,
    ),
    (
        "toggle-statement-skip-locked",
        Action::ToggleStatementSkipLocked,
    ),
    (
        "wrap-statement-in-explain-buffers",
        Action::WrapStatementInExplainBuffers,
    ),
    (
        "wrap-statement-in-column-nulls",
        Action::WrapStatementInColumnNulls,
    ),
    (
        "toggle-statement-intersect-all",
        Action::ToggleStatementIntersectAll,
    ),
    (
        "toggle-statement-except-all",
        Action::ToggleStatementExceptAll,
    ),
    (
        "toggle-statement-concurrently",
        Action::ToggleStatementConcurrently,
    ),
    (
        "toggle-statement-not-valid",
        Action::ToggleStatementNotValid,
    ),
    (
        "toggle-statement-if-exists",
        Action::ToggleStatementIfExists,
    ),
    (
        "toggle-statement-if-not-exists",
        Action::ToggleStatementIfNotExists,
    ),
    (
        "wrap-statement-in-transaction",
        Action::WrapStatementInTransaction,
    ),
    ("delete-statement", Action::DeleteStatement),
    ("strip-statement-comments", Action::StripStatementComments),
    ("minify-statement", Action::MinifyStatement),
    (
        "uppercase-statement-keywords",
        Action::UppercaseStatementKeywords,
    ),
    (
        "lowercase-statement-keywords",
        Action::LowercaseStatementKeywords,
    ),
    ("duplicate-statement", Action::DuplicateStatement),
    ("copy-statement-sql", Action::CopyStatementSql),
    ("toggle-column-stats", Action::ToggleColumnStats),
    ("insert-where-clause", Action::InsertCellWhereClause),
    (
        "insert-cell-not-equal-clause",
        Action::InsertCellNotEqualClause,
    ),
    ("insert-cell-ilike-clause", Action::InsertCellIlikeClause),
    (
        "insert-cell-not-ilike-clause",
        Action::InsertCellNotIlikeClause,
    ),
    (
        "insert-cell-is-not-distinct-clause",
        Action::InsertCellIsNotDistinctClause,
    ),
    (
        "insert-cell-is-distinct-clause",
        Action::InsertCellIsDistinctClause,
    ),
    ("insert-cell-gte-clause", Action::InsertCellGteClause),
    ("insert-cell-lte-clause", Action::InsertCellLteClause),
    ("insert-cell-gt-clause", Action::InsertCellGtClause),
    ("insert-cell-lt-clause", Action::InsertCellLtClause),
    ("insert-cell-like-clause", Action::InsertCellLikeClause),
    (
        "insert-cell-not-like-clause",
        Action::InsertCellNotLikeClause,
    ),
    ("insert-cell-prefix-clause", Action::InsertCellPrefixClause),
    ("insert-cell-suffix-clause", Action::InsertCellSuffixClause),
    (
        "insert-cell-iprefix-clause",
        Action::InsertCellIprefixClause,
    ),
    (
        "insert-cell-isuffix-clause",
        Action::InsertCellIsuffixClause,
    ),
    ("insert-row-where-clause", Action::InsertRowWhereClause),
    ("insert-row-jsonb-literal", Action::InsertRowJsonbLiteral),
    ("copy-table-ndjson", Action::CopyTableAsNdjson),
    ("copy-table-insert-sql", Action::CopyTableAsInsertSql),
    (
        "insert-column-array-literal",
        Action::InsertColumnArrayLiteral,
    ),
    ("insert-column-any-clause", Action::InsertColumnAnyClause),
    (
        "insert-column-not-any-clause",
        Action::InsertColumnNotAnyClause,
    ),
    ("insert-column-unnest-cte", Action::InsertColumnUnnestCte),
    ("insert-column-values-cte", Action::InsertColumnValuesCte),
    (
        "insert-column-between-clause",
        Action::InsertColumnBetweenClause,
    ),
    (
        "insert-column-not-between-clause",
        Action::InsertColumnNotBetweenClause,
    ),
    ("insert-column-not-in-list", Action::InsertColumnNotInList),
    ("insert-row-update-sql", Action::InsertRowUpdateSql),
    ("insert-row-delete-sql", Action::InsertRowDeleteSql),
    ("insert-row-upsert-sql", Action::InsertRowUpsertSql),
    (
        "insert-filter-where-clause",
        Action::InsertFilterWhereClause,
    ),
    ("insert-result-order-by", Action::InsertResultOrderBy),
    ("insert-cell-sql-literal", Action::InsertCellSqlLiteral),
    ("insert-in-list", Action::InsertColumnInList),
    ("copy-column-in-list", Action::CopyColumnInList),
    ("copy-row-json", Action::CopyRowAsJson),
    ("insert-row-sql", Action::InsertRowSql),
    ("copy-row-csv", Action::CopyRowAsCsv),
    ("copy-row-tsv", Action::CopyRowAsTsv),
    ("copy-row-markdown", Action::CopyRowAsMarkdown),
    ("copy-table-markdown", Action::CopyTableAsMarkdown),
    ("copy-table-csv", Action::CopyTableAsCsv),
    ("copy-table-json", Action::CopyTableAsJson),
    ("copy-table-tsv", Action::CopyTableAsTsv),
    ("copy-column-values", Action::CopyColumnValues),
    ("copy-column-stats", Action::CopyColumnStats),
    ("copy-table-values-cte", Action::CopyTableValuesCte),
    ("copy-row-yaml", Action::CopyRowAsYaml),
    ("copy-row-html", Action::CopyRowHtml),
    ("copy-row-toml", Action::CopyRowToml),
    ("copy-row-xml", Action::CopyRowXml),
    ("copy-row-sql-values", Action::CopyRowSqlValues),
    ("copy-row-ascii", Action::CopyRowAscii),
    ("copy-row-psql-expanded", Action::CopyRowPsqlExpanded),
    ("copy-row-copy-stdin", Action::CopyRowCopyStdin),
    ("copy-table-yaml", Action::CopyTableAsYaml),
    ("copy-table-columnar-json", Action::CopyTableColumnarJson),
    ("copy-table-html", Action::CopyTableHtml),
    ("copy-table-sql-values", Action::CopyTableSqlValues),
    ("copy-table-toml", Action::CopyTableToml),
    ("copy-table-xml", Action::CopyTableXml),
    ("copy-table-ascii", Action::CopyTableAscii),
    ("copy-table-psql", Action::CopyTablePsql),
    ("copy-table-psql-expanded", Action::CopyTablePsqlExpanded),
    ("copy-table-copy-stdin", Action::CopyTableCopyStdin),
    ("copy-table-upsert-sql", Action::CopyTableUpsertSql),
    (
        "copy-table-typed-values-cte",
        Action::CopyTableTypedValuesCte,
    ),
    (
        "copy-table-create-table-sql",
        Action::CopyTableCreateTableSql,
    ),
    ("copy-column-json-array", Action::CopyColumnJsonArray),
    ("copy-column-sql-literals", Action::CopyColumnSqlLiterals),
    ("copy-column-markdown-list", Action::CopyColumnMarkdownList),
    ("insert-values-cte", Action::InsertValuesCte),
    ("set-search-path", Action::SetSearchPath),
    ("set-statement-timeout", Action::SetStatementTimeout),
    ("set-lock-timeout", Action::SetLockTimeout),
    ("set-idle-in-tx-timeout", Action::SetIdleInTxTimeout),
    ("set-session-timezone", Action::SetSessionTimezone),
    ("set-application-name", Action::SetApplicationName),
    ("set-session-role", Action::SetSessionRole),
    ("set-work-mem", Action::SetWorkMem),
    ("set-session-jit", Action::SetSessionJit),
    ("set-enable-seqscan", Action::SetEnableSeqscan),
    ("set-enable-indexscan", Action::SetEnableIndexscan),
    ("set-enable-indexonlyscan", Action::SetEnableIndexonlyscan),
    ("set-enable-bitmapscan", Action::SetEnableBitmapscan),
    ("set-enable-sort", Action::SetEnableSort),
    ("set-enable-hashagg", Action::SetEnableHashagg),
    ("set-enable-hashjoin", Action::SetEnableHashjoin),
    ("set-enable-nestloop", Action::SetEnableNestloop),
    ("set-enable-mergejoin", Action::SetEnableMergejoin),
    ("set-enable-material", Action::SetEnableMaterial),
    ("set-enable-memoize", Action::SetEnableMemoize),
    (
        "set-enable-incremental-sort",
        Action::SetEnableIncrementalSort,
    ),
    ("set-enable-gathermerge", Action::SetEnableGathermerge),
    ("set-enable-parallel-hash", Action::SetEnableParallelHash),
    (
        "set-enable-partition-pruning",
        Action::SetEnablePartitionPruning,
    ),
    ("set-parallel-workers", Action::SetParallelWorkers),
    ("set-join-collapse-limit", Action::SetJoinCollapseLimit),
    ("set-from-collapse-limit", Action::SetFromCollapseLimit),
    (
        "set-enable-parallel-append",
        Action::SetEnableParallelAppend,
    ),
    (
        "set-enable-partitionwise-join",
        Action::SetEnablePartitionwiseJoin,
    ),
    (
        "set-enable-partitionwise-aggregate",
        Action::SetEnablePartitionwiseAggregate,
    ),
    ("set-geqo-threshold", Action::SetGeqoThreshold),
    ("set-enable-tidscan", Action::SetEnableTidscan),
    ("set-enable-async-append", Action::SetEnableAsyncAppend),
    ("set-geqo", Action::SetGeqo),
    (
        "set-default-statistics-target",
        Action::SetDefaultStatisticsTarget,
    ),
    ("set-seq-page-cost", Action::SetSeqPageCost),
    ("set-random-page-cost", Action::SetRandomPageCost),
    ("set-maintenance-work-mem", Action::SetMaintenanceWorkMem),
    ("set-effective-cache-size", Action::SetEffectiveCacheSize),
    ("set-plan-cache-mode", Action::SetPlanCacheMode),
    ("set-constraint-exclusion", Action::SetConstraintExclusion),
    (
        "set-parallel-leader-participation",
        Action::SetParallelLeaderParticipation,
    ),
    ("set-hash-mem-multiplier", Action::SetHashMemMultiplier),
    ("set-cpu-tuple-cost", Action::SetCpuTupleCost),
    ("set-parallel-setup-cost", Action::SetParallelSetupCost),
    ("set-parallel-tuple-cost", Action::SetParallelTupleCost),
    ("set-jit-above-cost", Action::SetJitAboveCost),
    ("set-cpu-index-tuple-cost", Action::SetCpuIndexTupleCost),
    ("set-cpu-operator-cost", Action::SetCpuOperatorCost),
    ("set-jit-inline-above-cost", Action::SetJitInlineAboveCost),
    (
        "set-jit-optimize-above-cost",
        Action::SetJitOptimizeAboveCost,
    ),
    (
        "set-min-parallel-table-scan-size",
        Action::SetMinParallelTableScanSize,
    ),
    (
        "set-min-parallel-index-scan-size",
        Action::SetMinParallelIndexScanSize,
    ),
    ("set-cursor-tuple-fraction", Action::SetCursorTupleFraction),
    ("set-geqo-effort", Action::SetGeqoEffort),
    ("set-jit-expressions", Action::SetJitExpressions),
    ("set-jit-tuple-deforming", Action::SetJitTupleDeforming),
    ("set-geqo-selection-bias", Action::SetGeqoSelectionBias),
    ("set-geqo-seed", Action::SetGeqoSeed),
    ("set-synchronous-commit", Action::SetSynchronousCommit),
    ("set-bytea-output", Action::SetByteaOutput),
    ("set-intervalstyle", Action::SetIntervalStyle),
    ("set-extra-float-digits", Action::SetExtraFloatDigits),
    ("set-client-min-messages", Action::SetClientMinMessages),
    ("set-quote-all-identifiers", Action::SetQuoteAllIdentifiers),
    ("set-check-function-bodies", Action::SetCheckFunctionBodies),
    ("set-row-security", Action::SetRowSecurity),
    ("set-datestyle-order", Action::SetDatestyleOrder),
    (
        "set-parallel-maintenance-workers",
        Action::SetParallelMaintenanceWorkers,
    ),
    (
        "set-effective-io-concurrency",
        Action::SetEffectiveIoConcurrency,
    ),
    ("set-vacuum-cost-delay", Action::SetVacuumCostDelay),
    ("toggle-read-only", Action::ToggleReadOnly),
    ("set-session-isolation", Action::SetSessionIsolation),
    ("begin-transaction", Action::BeginTransaction),
    (
        "begin-transaction-isolation",
        Action::BeginTransactionWithIsolation,
    ),
    ("commit-transaction", Action::CommitTransaction),
    ("rollback-transaction", Action::RollbackTransaction),
    ("create-savepoint", Action::CreateSavepoint),
    ("rollback-to-savepoint", Action::RollbackToSavepoint),
    ("release-savepoint", Action::ReleaseSavepoint),
    ("filter-by-cell", Action::FilterBySelectedCell),
    ("exclude-by-cell", Action::ExcludeBySelectedCell),
    ("filter-column-null", Action::FilterColumnNull),
    ("filter-column-not-null", Action::FilterColumnNotNull),
    ("clear-result-filter", Action::ClearResultFilter),
    ("jump-to-column", Action::JumpToResultColumn),
    ("jump-to-row", Action::JumpToResultRow),
    ("sort-result-column", Action::SortResultColumn),
    ("toggle-freeze-column", Action::ToggleFreezeFirstColumn),
    ("reset-result-view", Action::ResetResultView),
    ("plan-jump-hotspot", Action::PlanJumpHotspot),
    ("plan-jump-mismatch", Action::PlanJumpEstimateMismatch),
    ("plan-jump-seq-scan", Action::PlanJumpSeqScan),
    ("plan-jump-nested-loop", Action::PlanJumpNestedLoop),
    ("plan-jump-index-scan", Action::PlanJumpIndexScan),
    ("plan-jump-parallel", Action::PlanJumpParallel),
    ("plan-jump-sort", Action::PlanJumpSort),
    ("plan-jump-hash", Action::PlanJumpHash),
    ("plan-jump-buffer-read", Action::PlanJumpBufferRead),
    ("plan-jump-cte", Action::PlanJumpCte),
    ("plan-jump-bitmap-scan", Action::PlanJumpBitmapScan),
    ("plan-jump-aggregate", Action::PlanJumpAggregate),
    ("plan-jump-merge-join", Action::PlanJumpMergeJoin),
    ("plan-jump-materialize", Action::PlanJumpMaterialize),
    ("plan-jump-append", Action::PlanJumpAppend),
    ("plan-jump-limit", Action::PlanJumpLimit),
    ("plan-jump-modify-table", Action::PlanJumpModifyTable),
    ("plan-jump-function-scan", Action::PlanJumpFunctionScan),
    ("plan-jump-tid-scan", Action::PlanJumpTidScan),
    ("plan-jump-window", Action::PlanJumpWindow),
    ("plan-jump-multi-loop", Action::PlanJumpMultiLoop),
    ("plan-jump-subquery-scan", Action::PlanJumpSubqueryScan),
    ("plan-jump-setop", Action::PlanJumpSetOp),
    ("plan-jump-lock-rows", Action::PlanJumpLockRows),
    ("plan-jump-values-scan", Action::PlanJumpValuesScan),
    ("plan-jump-unique", Action::PlanJumpUnique),
    ("plan-jump-result", Action::PlanJumpResult),
    ("plan-jump-project-set", Action::PlanJumpProjectSet),
    ("plan-jump-recursive-union", Action::PlanJumpRecursiveUnion),
    ("plan-jump-worktable-scan", Action::PlanJumpWorkTableScan),
    ("plan-jump-sample-scan", Action::PlanJumpSampleScan),
    ("plan-jump-table-function", Action::PlanJumpTableFunction),
    ("plan-jump-group", Action::PlanJumpGroup),
    ("plan-jump-memoize", Action::PlanJumpMemoize),
    (
        "plan-jump-incremental-sort",
        Action::PlanJumpIncrementalSort,
    ),
    ("plan-jump-subplan", Action::PlanJumpSubplan),
    ("plan-jump-index-only-scan", Action::PlanJumpIndexOnlyScan),
    ("plan-jump-gather", Action::PlanJumpGather),
    ("plan-jump-merge-append", Action::PlanJumpMergeAppend),
    ("plan-jump-anti-join", Action::PlanJumpAntiJoin),
    ("plan-jump-semi-join", Action::PlanJumpSemiJoin),
    ("plan-jump-outer-join", Action::PlanJumpOuterJoin),
    ("plan-jump-heap-fetches", Action::PlanJumpHeapFetches),
    ("plan-jump-lossy-bitmap", Action::PlanJumpLossyBitmap),
    (
        "plan-jump-worker-shortfall",
        Action::PlanJumpWorkerShortfall,
    ),
    ("plan-jump-never-executed", Action::PlanJumpNeverExecuted),
    ("plan-jump-disk-spill", Action::PlanJumpDiskSpill),
    ("plan-jump-filter-discard", Action::PlanJumpFilterDiscard),
    ("plan-expand-all", Action::PlanExpandAll),
    ("plan-collapse-all", Action::PlanCollapseAll),
    ("copy-plan-summary", Action::CopyPlanSummary),
    ("copy-plan-node", Action::CopyPlanNode),
    ("copy-plan-markdown", Action::CopyPlanMarkdown),
    ("copy-plan-json", Action::CopyPlanJson),
    ("copy-plan-csv", Action::CopyPlanCsv),
    ("copy-plan-tsv", Action::CopyPlanTsv),
    ("copy-plan-yaml", Action::CopyPlanYaml),
    ("copy-plan-ndjson", Action::CopyPlanNdjson),
    ("copy-plan-mermaid", Action::CopyPlanMermaid),
    ("copy-plan-dot", Action::CopyPlanDot),
    ("copy-plan-toml", Action::CopyPlanToml),
    ("copy-plan-xml", Action::CopyPlanXml),
    ("copy-plan-html", Action::CopyPlanHtml),
    ("copy-plan-ascii", Action::CopyPlanAscii),
    ("copy-plan-tree", Action::CopyPlanTree),
    ("hide-result-column", Action::HideResultColumn),
    ("show-all-result-columns", Action::ShowAllResultColumns),
    ("insert-result-column-name", Action::InsertResultColumnName),
    (
        "insert-visible-column-list",
        Action::InsertVisibleColumnList,
    ),
    ("object-select-preview", Action::ObjectSelectPreview),
    ("object-select-latest", Action::ObjectSelectLatest),
    (
        "object-column-distribution",
        Action::ObjectColumnDistribution,
    ),
    ("object-column-distinct", Action::ObjectColumnDistinct),
    ("object-table-size", Action::ObjectTableSize),
    ("object-table-stats", Action::ObjectTableStats),
    ("object-index-usage", Action::ObjectIndexUsage),
    ("object-column-null-check", Action::ObjectColumnNullCheck),
    ("object-analyze-template", Action::ObjectAnalyzeTemplate),
    ("object-collapse-all", Action::ObjectCollapseAll),
    ("clear-object-filter", Action::ClearObjectFilter),
    ("object-column-duplicates", Action::ObjectColumnDuplicates),
    ("object-table-locks", Action::ObjectTableLocks),
    ("object-table-constraints", Action::ObjectTableConstraints),
    ("object-table-triggers", Action::ObjectTableTriggers),
    ("object-table-policies", Action::ObjectTablePolicies),
    ("object-table-grants", Action::ObjectTableGrants),
    ("object-table-io-stats", Action::ObjectTableIoStats),
    ("object-table-partitions", Action::ObjectTablePartitions),
    ("object-column-stats", Action::ObjectColumnStats),
    ("object-table-foreign-keys", Action::ObjectTableForeignKeys),
    ("object-table-options", Action::ObjectTableOptions),
    ("object-table-toast", Action::ObjectTableToast),
    ("object-column-minmax", Action::ObjectColumnMinMax),
    ("object-table-indexes", Action::ObjectTableIndexes),
    (
        "object-table-vacuum-status",
        Action::ObjectTableVacuumStatus,
    ),
    ("object-table-columns", Action::ObjectTableColumns),
    (
        "object-column-length-stats",
        Action::ObjectColumnLengthStats,
    ),
    ("object-table-rules", Action::ObjectTableRules),
    ("object-table-sequences", Action::ObjectTableSequences),
    ("object-table-dependencies", Action::ObjectTableDependencies),
    ("object-column-percentiles", Action::ObjectColumnPercentiles),
    ("object-table-publications", Action::ObjectTablePublications),
    (
        "object-table-extended-stats",
        Action::ObjectTableExtendedStats,
    ),
    ("object-table-index-io", Action::ObjectTableIndexIo),
    (
        "object-column-whitespace-check",
        Action::ObjectColumnWhitespaceCheck,
    ),
    ("object-table-inheritance", Action::ObjectTableInheritance),
    ("object-table-comments", Action::ObjectTableComments),
    (
        "object-table-referencing-views",
        Action::ObjectTableReferencingViews,
    ),
    (
        "object-column-case-conflicts",
        Action::ObjectColumnCaseConflicts,
    ),
    (
        "object-table-replica-identity",
        Action::ObjectTableReplicaIdentity,
    ),
    (
        "object-table-column-defaults",
        Action::ObjectTableColumnDefaults,
    ),
    (
        "object-table-bloat-estimate",
        Action::ObjectTableBloatEstimate,
    ),
    ("object-column-cardinality", Action::ObjectColumnCardinality),
    (
        "object-table-autovacuum-thresholds",
        Action::ObjectTableAutovacuumThresholds,
    ),
    (
        "object-table-unused-indexes",
        Action::ObjectTableUnusedIndexes,
    ),
    (
        "object-table-column-grants",
        Action::ObjectTableColumnGrants,
    ),
    (
        "object-column-pattern-profile",
        Action::ObjectColumnPatternProfile,
    ),
    ("object-table-freeze-age", Action::ObjectTableFreezeAge),
    (
        "object-table-duplicate-indexes",
        Action::ObjectTableDuplicateIndexes,
    ),
    (
        "object-table-unindexed-fks",
        Action::ObjectTableUnindexedFks,
    ),
    (
        "object-column-empty-vs-null",
        Action::ObjectColumnEmptyVsNull,
    ),
    (
        "object-table-invalid-indexes",
        Action::ObjectTableInvalidIndexes,
    ),
    ("object-table-hot-updates", Action::ObjectTableHotUpdates),
    (
        "object-table-column-storage",
        Action::ObjectTableColumnStorage,
    ),
    ("object-column-non-ascii", Action::ObjectColumnNonAscii),
    (
        "object-table-not-valid-constraints",
        Action::ObjectTableNotValidConstraints,
    ),
    (
        "object-table-disabled-triggers",
        Action::ObjectTableDisabledTriggers,
    ),
    (
        "object-table-seq-vs-idx-scans",
        Action::ObjectTableSeqVsIdxScans,
    ),
    ("object-column-rare-values", Action::ObjectColumnRareValues),
    (
        "object-table-check-constraints",
        Action::ObjectTableCheckConstraints,
    ),
    ("object-table-dml-activity", Action::ObjectTableDmlActivity),
    (
        "object-table-column-collations",
        Action::ObjectTableColumnCollations,
    ),
    ("object-column-top-lengths", Action::ObjectColumnTopLengths),
    (
        "object-table-exclusion-constraints",
        Action::ObjectTableExclusionConstraints,
    ),
    (
        "object-table-generated-columns",
        Action::ObjectTableGeneratedColumns,
    ),
    (
        "object-table-partial-indexes",
        Action::ObjectTablePartialIndexes,
    ),
    (
        "object-column-prefix-distribution",
        Action::ObjectColumnPrefixDistribution,
    ),
    ("object-select-sample", Action::ObjectSelectSample),
    ("object-column-indexes", Action::ObjectColumnIndexes),
    (
        "object-table-visibility-map",
        Action::ObjectTableVisibilityMap,
    ),
    (
        "object-column-time-buckets",
        Action::ObjectColumnTimeBuckets,
    ),
    ("object-vacuum-template", Action::ObjectVacuumTemplate),
    (
        "object-create-index-template",
        Action::ObjectCreateIndexTemplate,
    ),
    ("object-count-rows", Action::ObjectCountRows),
    ("object-insert-template", Action::ObjectInsertTemplate),
    ("object-update-template", Action::ObjectUpdateTemplate),
    ("object-delete-template", Action::ObjectDeleteTemplate),
    ("object-column-list", Action::ObjectColumnList),
    ("object-insert-name", Action::ObjectInsertQualifiedName),
    ("object-copy-name", Action::ObjectCopyQualifiedName),
];

/// The action a configuration name means.
#[must_use]
pub fn action_named(name: &str) -> Option<Action> {
    CONFIGURABLE
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, action)| action.clone())
}

/// Parses a key as written in configuration, for example `ctrl+r` or `f5`.
///
/// Deliberately small and case-insensitive. Everything it accepts is listed in
/// `docs/design/keymap.md`, and everything it does not accept is an error that
/// names what it saw.
pub fn parse_key(text: &str) -> Result<(KeyCode, KeyModifiers), String> {
    let mut modifiers = KeyModifiers::NONE;
    let mut code = None;
    for part in text.split('+') {
        let part = part.trim().to_ascii_lowercase();
        match part.as_str() {
            "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
            "alt" | "option" | "meta" => modifiers |= KeyModifiers::ALT,
            "shift" => modifiers |= KeyModifiers::SHIFT,
            "" => return Err(format!("{text:?} has an empty part")),
            other => {
                if code.is_some() {
                    return Err(format!("{text:?} names more than one key"));
                }
                code = Some(parse_code(other)?);
            }
        }
    }
    let code = code.ok_or_else(|| format!("{text:?} names modifiers but no key"))?;
    if modifiers == KeyModifiers::SHIFT
        && let KeyCode::Char(character) = code
        && !has_a_capital(character)
    {
        return Err(format!(
            "a terminal sends the character that {text:?} types, not the key: bind that \
             character, or add ctrl+ or alt+"
        ));
    }
    Ok((code, modifiers))
}

fn parse_code(text: &str) -> Result<KeyCode, String> {
    Ok(match text {
        "esc" | "escape" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "enter" | "return" => KeyCode::Enter,
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "insert" | "ins" => KeyCode::Insert,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" | "page-up" => KeyCode::PageUp,
        "pagedown" | "page-down" => KeyCode::PageDown,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "space" => KeyCode::Char(' '),
        other => {
            if let Some(number) = other.strip_prefix('f')
                && let Ok(n) = number.parse::<u8>()
                && (1..=24).contains(&n)
            {
                return Ok(KeyCode::F(n));
            }
            let mut chars = other.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) => KeyCode::Char(ch),
                _ => return Err(format!("{other:?} is not a key this build knows")),
            }
        }
    })
}

/// Whether a letter has a capital that `fires` reads back as that letter. A digit
/// has none, and neither has the German sharp s, whose key types a question mark.
fn has_a_capital(character: char) -> bool {
    let capital: Vec<char> = character.to_uppercase().collect();
    matches!(capital[..], [capital] if capital != character
        && capital.to_lowercase().eq([character]))
}

/// Whether an event is the key of a binding.
fn fires(binding: &Binding, event: &KeyEvent) -> bool {
    if binding.code == event.code && binding.modifiers == event.modifiers {
        return true;
    }
    let shift = event.modifiers.contains(KeyModifiers::SHIFT);
    match (binding.code, event.code) {
        // A terminal has a code of its own for Shift+Tab.
        (KeyCode::Tab, KeyCode::BackTab) => shift && binding.modifiers == event.modifiers,
        (KeyCode::Char(bound), KeyCode::Char(sent)) if shift => {
            // With Shift it sends the capital letter. For another character some
            // add the Shift that typed it.
            (binding.modifiers == event.modifiers && sent.to_lowercase().eq([bound]))
                || (event.modifiers == KeyModifiers::SHIFT
                    && binding.modifiers.is_empty()
                    && bound == sent
                    && !bound.is_alphabetic())
        }
        _ => false,
    }
}

/// The set of active bindings.
#[derive(Debug, Clone)]
pub struct Keymap {
    bindings: Vec<Binding>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::new()
    }
}

impl Keymap {
    /// The built-in bindings.
    #[must_use]
    pub fn new() -> Self {
        use KeyCode as K;
        let ctrl = KeyModifiers::CONTROL;
        let none = KeyModifiers::NONE;
        let alt = KeyModifiers::ALT;
        let bindings = vec![
            // Run is bound three ways on purpose. Ctrl+R is the one advertised,
            // because function keys are routinely claimed by the operating
            // system or another application before a terminal program ever sees
            // them. Ctrl+Enter is only distinguishable in terminals that speak
            // the Kitty keyboard protocol; elsewhere it arrives as plain Enter
            // and this binding simply never fires. F5 stays for muscle memory.
            binding(
                K::Char('r'),
                ctrl,
                Action::RunBuffer,
                "Run the whole buffer",
                true,
            ),
            binding(
                K::Enter,
                ctrl,
                Action::RunBuffer,
                "Run the whole buffer (terminals with the Kitty keyboard protocol)",
                false,
            ),
            binding(
                K::F(5),
                none,
                Action::RunBuffer,
                "Run the whole buffer (if your system has not claimed F5)",
                false,
            ),
            binding(
                K::Char('t'),
                ctrl,
                Action::RunStatement,
                "Run the statement at the cursor",
                true,
            ),
            // Traditional terminals can encode Ctrl+Shift+R as the same
            // control byte as Ctrl+R. F6 is the advertised portable direct
            // key, while the shifted-control alias remains useful where the
            // terminal preserves enhanced keyboard modifiers.
            binding(
                K::F(6),
                none,
                Action::RefreshResult,
                "Refresh the retained result",
                true,
            ),
            binding(
                K::Char('r'),
                ctrl | KeyModifiers::SHIFT,
                Action::RefreshResult,
                "Refresh the retained result (enhanced terminal modifiers)",
                false,
            ),
            binding(
                K::F(9),
                none,
                Action::RunStatement,
                "Run the statement at the cursor (if your system has not claimed F9)",
                false,
            ),
            // Many terminals keep Ctrl+Shift+F for their own search, and the
            // rest send it as Ctrl+F unless they speak the Kitty keyboard
            // protocol. The chord works everywhere, so it is shown first.
            Binding {
                after_chord: true,
                ..binding(
                    K::Char('f'),
                    ctrl | KeyModifiers::SHIFT,
                    Action::FormatBuffer,
                    "Format the SQL buffer (enhanced terminal modifiers)",
                    false,
                )
            },
            binding(
                K::Char('c'),
                ctrl,
                Action::Cancel,
                "Cancel the running statement",
                true,
            ),
            binding(K::Char('q'), ctrl, Action::Quit, "Quit", true),
            binding(
                K::Char('p'),
                ctrl,
                Action::OpenPalette,
                "Open the command palette",
                true,
            ),
            Binding {
                after_chord: true,
                ..binding(
                    K::Char(' '),
                    ctrl,
                    Action::Complete,
                    "Show schema completion",
                    false,
                )
            },
            binding(
                K::Char('b'),
                ctrl,
                Action::ToggleSidebar,
                "Show or hide the object tree",
                false,
            ),
            binding(
                K::Char('k'),
                ctrl,
                Action::BeginPrefix,
                "Start a chord and list what follows it",
                false,
            ),
            binding(K::F(1), none, Action::ToggleHelp, "Show or hide help", true),
            binding(
                K::Char('g'),
                ctrl,
                Action::ToggleHelp,
                "Show or hide help, when F1 is unavailable",
                false,
            ),
            binding(
                K::Tab,
                none,
                Action::FocusNext,
                "Move focus between panes",
                false,
            ),
            binding(
                K::Esc,
                none,
                Action::Dismiss,
                "Dismiss help or the current error",
                false,
            ),
            binding(
                K::Char('d'),
                ctrl,
                Action::ToggleErrorDetail,
                "Expand or collapse error detail",
                false,
            ),
            binding(K::Up, none, Action::Move(Direction::Up), "Move up", false),
            binding(
                K::Down,
                none,
                Action::Move(Direction::Down),
                "Move down",
                false,
            ),
            binding(
                K::Left,
                none,
                Action::Move(Direction::Left),
                "Move left",
                false,
            ),
            binding(
                K::Right,
                none,
                Action::Move(Direction::Right),
                "Move right",
                false,
            ),
            binding(
                K::Backspace,
                none,
                Action::Backspace,
                "Delete the character before the cursor",
                false,
            ),
            binding(
                K::Enter,
                none,
                Action::Activate,
                "Insert a line break, open a node, or confirm",
                false,
            ),
            // Editing keys. Two modifiers are bound for word movement because
            // terminals disagree: Windows Terminal and most Linux emulators send
            // Ctrl, while macOS terminals conventionally send Alt for the same
            // gesture. Binding both means the key works where the user is.
            binding(
                K::Left,
                ctrl,
                Action::MoveWord(Direction::Left),
                "Move a word left",
                false,
            ),
            binding(
                K::Right,
                ctrl,
                Action::MoveWord(Direction::Right),
                "Move a word right",
                false,
            ),
            binding(
                K::Left,
                alt,
                Action::MoveWord(Direction::Left),
                "Move a word left (macOS terminals)",
                false,
            ),
            binding(
                K::Right,
                alt,
                Action::MoveWord(Direction::Right),
                "Move a word right (macOS terminals)",
                false,
            ),
            binding(
                K::Home,
                none,
                Action::MoveLineStart,
                "Move to the start of the line",
                false,
            ),
            binding(
                K::End,
                none,
                Action::MoveLineEnd,
                "Move to the end of the line",
                false,
            ),
            binding(
                K::Home,
                ctrl,
                Action::MoveBufferStart,
                "Move to the start of the buffer",
                false,
            ),
            binding(
                K::End,
                ctrl,
                Action::MoveBufferEnd,
                "Move to the end of the buffer",
                false,
            ),
            binding(
                K::PageUp,
                none,
                Action::MovePage(Direction::Up),
                "Move up a screenful",
                false,
            ),
            binding(
                K::PageDown,
                none,
                Action::MovePage(Direction::Down),
                "Move down a screenful",
                false,
            ),
            binding(
                K::Delete,
                none,
                Action::DeleteForward,
                "Delete the character after the cursor",
                false,
            ),
            binding(
                K::Backspace,
                alt,
                Action::DeleteWordLeft,
                "Delete the word before the cursor",
                false,
            ),
            binding(
                K::Char('w'),
                ctrl,
                Action::DeleteWordLeft,
                "Delete the word before the cursor",
                false,
            ),
            binding(K::Char('z'), ctrl, Action::Undo, "Undo", false),
            binding(K::Char('y'), ctrl, Action::Redo, "Redo", false),
            binding(
                K::Char('f'),
                ctrl,
                Action::FindInBuffer,
                "Find in the SQL buffer",
                false,
            ),
            binding(
                K::Char('h'),
                ctrl,
                Action::ReplaceInBuffer,
                "Find and replace in the SQL buffer",
                false,
            ),
            binding(
                K::F(3),
                none,
                Action::FindNextMatch,
                "Jump to next find match",
                false,
            ),
            binding(
                K::F(3),
                KeyModifiers::SHIFT,
                Action::FindPrevMatch,
                "Jump to previous find match",
                false,
            ),
            binding(
                K::Char('c'),
                alt,
                Action::FindToggleCase,
                "Toggle case sensitivity in Find/Replace",
                false,
            ),
            binding(
                K::Char('r'),
                alt,
                Action::FindReplaceCurrent,
                "Replace current match in Find/Replace",
                false,
            ),
            binding(
                K::Char('a'),
                alt,
                Action::FindReplaceAll,
                "Replace all matches in Find/Replace",
                false,
            ),
            binding(
                K::Char('/'),
                ctrl,
                Action::ToggleLineComment,
                "Toggle line comment",
                false,
            ),
            binding(
                K::Char('d'),
                ctrl | KeyModifiers::SHIFT,
                Action::DuplicateLine,
                "Duplicate the current line (enhanced terminal modifiers)",
                false,
            ),
            binding(
                K::Up,
                alt,
                Action::MoveLineUp,
                "Move the current line up",
                false,
            ),
            binding(
                K::Down,
                alt,
                Action::MoveLineDown,
                "Move the current line down",
                false,
            ),
            binding(
                K::Char('l'),
                ctrl,
                Action::JumpToLine,
                "Jump to a line number",
                false,
            ),
        ];
        Self { bindings }
    }

    /// The built-in bindings with the user's replacements applied.
    ///
    /// A named action loses its default keys entirely when the file binds it, so
    /// what the file says is what the keyboard does. Anything wrong with the
    /// file is an error naming the line, never a binding that quietly does
    /// nothing.
    pub fn from_config(
        keys: &std::collections::BTreeMap<String, crate::config::schema::KeySpec>,
    ) -> Result<Self, crate::diagnostics::Diagnostic> {
        use crate::diagnostics::{Diagnostic, DiagnosticKind};
        let mut keymap = Self::new();

        for (name, spec) in keys {
            let Some(action) = action_named(name) else {
                let known: Vec<&str> = CONFIGURABLE.iter().map(|(name, _)| *name).collect();
                return Err(Diagnostic::new(
                    DiagnosticKind::Config,
                    format!("keys.{name} is not an action this build knows"),
                    "reading key bindings from the configuration file",
                )
                .likely_cause(format!("the actions are: {}", known.join(", ")))
                .next_action("correct the name, or remove the line"));
            };

            // The defaults for this action go, so the file is the whole answer
            // for it rather than an addition nobody can predict.
            keymap.bindings.retain(|binding| binding.action != action);

            for key in spec.keys() {
                let (code, modifiers) = parse_key(key).map_err(|reason| {
                    Diagnostic::new(
                        DiagnosticKind::Config,
                        format!("keys.{name} is not a key this build can read"),
                        "reading key bindings from the configuration file",
                    )
                    .likely_cause(reason)
                    .next_action(
                        "write it as ctrl+r, alt+left, f5, esc, tab, enter, home, pageup, or a \
                         single character",
                    )
                })?;
                keymap.bindings.push(Binding {
                    code,
                    modifiers,
                    action: action.clone(),
                    description: CONFIGURABLE
                        .iter()
                        .find(|(known, _)| known == name)
                        .map_or("configured binding", |_| description_of(&action)),
                    is_hint: false,
                    after_chord: false,
                });
            }
        }

        let conflicts = keymap.conflicts();
        if !conflicts.is_empty() {
            return Err(Diagnostic::new(
                DiagnosticKind::Config,
                "two actions are bound to the same key",
                "reading key bindings from the configuration file",
            )
            .likely_cause(conflicts.join("; "))
            .next_action("bind one of them to a different key, or remove it"));
        }

        Ok(keymap)
    }

    /// Every binding, for help and documentation.
    #[must_use]
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// A rebound plain Space or Palette continuation reaches the prefix
    /// reducer as its bound action instead of a printable second key.
    pub(crate) fn chords(&self) -> impl Iterator<Item = &'static (char, Action, &'static str)> {
        let space_bound = self
            .bindings
            .iter()
            .any(|binding| binding.code == KeyCode::Char(' ') && binding.modifiers.is_empty());
        CHORDS.iter().filter(move |(key, action, _)| match action {
            Action::OpenPalette => {
                self.resolve(&KeyEvent::new(KeyCode::Char(*key), KeyModifiers::NONE))
                    == Some(Action::Insert(*key))
            }
            _ => *key != ' ' || !space_bound,
        })
    }

    /// The keys that scroll one row up and down, such as `Up/Down`.
    pub(crate) fn scroll_keys(&self) -> String {
        [Direction::Up, Direction::Down]
            .into_iter()
            .filter_map(|direction| {
                self.bindings
                    .iter()
                    .find(|binding| binding.action == Action::Move(direction))
                    .map(Binding::key_label)
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Copies the active human-readable keys across the application boundary.
    ///
    /// The reducer and palette do not need crossterm event values. They do need
    /// the exact configured labels, including a configured chord prefix, so a
    /// discovery surface can never fall back to a stale default in production.
    #[must_use]
    pub fn snapshot(&self) -> KeymapSnapshot {
        KeymapSnapshot {
            bindings: self
                .bindings
                .iter()
                .map(|binding| KeyBindingSnapshot {
                    action: binding.action.clone(),
                    key: binding.key_label(),
                    description: binding.description.to_owned(),
                    after_chord: binding.after_chord,
                })
                .collect(),
            chords: self
                .chords()
                .map(|(key, action, description)| KeyChordSnapshot {
                    key: *key,
                    action: action.clone(),
                    description: (*description).to_owned(),
                })
                .collect(),
            prefix: self
                .bindings
                .iter()
                .find(|binding| binding.action == Action::BeginPrefix)
                .map(Binding::key_label),
        }
    }

    /// Returns the key and short label for an action in the active keymap.
    ///
    /// Movement is one discoverable action even though it has four bindings;
    /// grouping them keeps the footer useful without hiding any direction.
    #[must_use]
    pub fn contextual_hint(&self, action: &Action) -> Option<(String, &'static str)> {
        if *action == Action::OpenPalette {
            return self.fitting_shortcut_hint(action, |_, _| true);
        }
        if matches!(action, Action::Move(_)) {
            let keys: Vec<String> = [
                Action::Move(Direction::Up),
                Action::Move(Direction::Down),
                Action::Move(Direction::Left),
                Action::Move(Direction::Right),
            ]
            .iter()
            .filter_map(|candidate| {
                self.bindings
                    .iter()
                    .find(|binding| binding.action == *candidate)
                    .map(Binding::key_label)
            })
            .collect();
            if keys.is_empty() {
                return None;
            }
            return Some((keys.join("/"), "Move"));
        }
        let direct = self
            .bindings
            .iter()
            .find(|binding| binding.action == *action);
        if let Some(binding) = direct.filter(|binding| !binding.after_chord) {
            return Some((binding.key_label(), short_label(action)));
        }
        if let Some(prefix) = self
            .bindings
            .iter()
            .find(|binding| binding.action == Action::BeginPrefix)
            && let Some((key, _, _)) = self.chords().find(|(_, chord, _)| chord == action)
        {
            let label = format!("{} {}", prefix.key_label(), chord_key_label(*key));
            return Some((label, short_label(action)));
        }
        direct.map(|binding| (binding.key_label(), short_label(action)))
    }

    /// The first active shortcut that fits, with direct aliases before chords.
    pub(crate) fn fitting_shortcut_hint(
        &self,
        action: &Action,
        fits: impl Fn(&str, &str) -> bool,
    ) -> Option<(String, &'static str)> {
        let label = short_label(action);
        let direct = self
            .bindings
            .iter()
            .filter(|binding| &binding.action == action)
            .map(Binding::key_label)
            .find(|key| fits(key, label));
        let key = direct.or_else(|| {
            let (key, _, _) = self.chords().find(|(_, chord, _)| chord == action)?;
            let continuation = chord_key_label(*key);
            self.bindings
                .iter()
                .filter(|binding| binding.action == Action::BeginPrefix)
                .map(|prefix| format!("{} {continuation}", prefix.key_label()))
                .find(|key| fits(key, label))
        })?;
        Some((key, label))
    }

    /// Bindings shown in the footer, in order.
    #[must_use]
    pub fn hints(&self) -> Vec<(String, &'static str)> {
        self.bindings
            .iter()
            .filter(|b| b.is_hint)
            .map(|b| (b.key_label(), short_label(&b.action)))
            .collect()
    }

    /// Translates a key event into an action.
    ///
    /// Unbound printable keys become editor input, which is why typing works
    /// without a binding for every character.
    #[must_use]
    pub fn resolve(&self, event: &KeyEvent) -> Option<Action> {
        // Key release events are delivered by terminals that speak the Kitty
        // protocol. Acting on both would run every statement twice.
        if event.kind == KeyEventKind::Release {
            return None;
        }
        for binding in &self.bindings {
            if fires(binding, event) {
                return Some(binding.action.clone());
            }
        }
        // Without the Kitty keyboard protocol a terminal sends Ctrl+/ as the
        // byte 0x1F, which is read as Ctrl+7.
        if event.code == KeyCode::Char('7') && event.modifiers == KeyModifiers::CONTROL {
            return self.resolve(&KeyEvent::new(KeyCode::Char('/'), event.modifiers));
        }
        if (event.modifiers == (KeyModifiers::ALT | KeyModifiers::SHIFT)
            || event.modifiers == (KeyModifiers::CONTROL | KeyModifiers::SHIFT)
            || event.modifiers == KeyModifiers::CONTROL)
            && let KeyCode::Char(ch) = event.code
            && ch.is_ascii_uppercase()
        {
            let target_modifiers = match event.modifiers {
                m if m == (KeyModifiers::ALT | KeyModifiers::SHIFT) => KeyModifiers::ALT,
                m => m,
            };
            let lower = KeyCode::Char(ch.to_ascii_lowercase());
            for binding in &self.bindings {
                if binding.code == lower && binding.modifiers == target_modifiers {
                    return Some(binding.action.clone());
                }
            }
            if target_modifiers == (KeyModifiers::CONTROL | KeyModifiers::SHIFT) {
                for binding in &self.bindings {
                    if binding.code == lower && binding.modifiers == KeyModifiers::CONTROL {
                        return Some(binding.action.clone());
                    }
                }
            }
        }
        match event.code {
            KeyCode::Char(ch)
                if event.modifiers.is_empty() || event.modifiers == KeyModifiers::SHIFT =>
            {
                Some(Action::Insert(ch))
            }
            _ => None,
        }
    }

    /// Reports bindings that would shadow each other.
    ///
    /// Returned as data rather than rejected outright, so configuration can be
    /// validated with a clear message instead of failing to start.
    #[must_use]
    pub fn conflicts(&self) -> Vec<String> {
        let mut conflicts = Vec::new();
        for (i, a) in self.bindings.iter().enumerate() {
            for b in self.bindings.iter().skip(i + 1) {
                if a.code == b.code && a.modifiers == b.modifiers {
                    conflicts.push(format!(
                        "{} is bound to both \"{}\" and \"{}\"",
                        a.key_label(),
                        a.description,
                        b.description
                    ));
                }
            }
        }
        conflicts
    }
}

/// The second key of a chord, and what it does.
///
/// Kept as data so the popup that lists them cannot drift from what they do.
pub const CHORDS: &[(char, Action, &str)] = &[
    (' ', Action::Complete, "Show schema completion"),
    (
        ',',
        Action::ShrinkPane,
        "Shrink the sidebar or editor share",
    ),
    ('.', Action::GrowPane, "Grow the sidebar or editor share"),
    (
        'z',
        Action::ZoomPane,
        "Zoom the focused pane or restore the layout",
    ),
    ('b', Action::ToggleSidebar, "Show or hide the object tree"),
    ('p', Action::OpenPalette, "Open the command palette"),
    ('c', Action::CopyValue, "Copy the selected result value"),
    (
        'u',
        Action::GenerateCellUpdate,
        "Generate a reviewed UPDATE from the selected cell",
    ),
    ('q', Action::FormatBuffer, "Format the SQL buffer"),
    ('n', Action::OpenConnectionPicker, "Choose a connection"),
    ('g', Action::OpenResultControls, "Open result grid controls"),
    (
        '[',
        Action::NarrowColumn,
        "Narrow the selected result column by 2 cells",
    ),
    (
        ']',
        Action::WidenColumn,
        "Widen the selected result column by 2 cells",
    ),
    ('l', Action::ExplainPlan, "Show the estimated query plan"),
    (
        'a',
        Action::AnalyzePlan,
        "Measure the query plan (executes the statement)",
    ),
    ('f', Action::StartFilter, "Filter the object tree"),
    ('r', Action::ReloadObjects, "Reload the object tree"),
    ('h', Action::ToggleHelp, "Show or hide help"),
    (
        'x',
        Action::ToggleExpandedRow,
        "Expand the selected row down the screen",
    ),
    ('i', Action::ToggleInspector, "Inspect the selected cell"),
    (
        's',
        Action::OpenHistory,
        "Search the statements that have run",
    ),
    (
        'v',
        Action::ToggleHistoryRecording,
        "Pause or resume recording statements",
    ),
    (
        'd',
        Action::ShowDefinition,
        "Show the selected object's definition",
    ),
    (
        'y',
        Action::ShowDependencies,
        "Show what depends on the selected object",
    ),
    ('w', Action::SaveQuery, "Save the buffer as a named query"),
    ('o', Action::OpenQuery, "Open a saved query"),
    (
        'e',
        Action::ExportRows,
        "Write the rows on screen to a file",
    ),
    ('m', Action::SchemaDiagram, "Open the schema ER diagram"),
    (
        'j',
        Action::ServerActivity,
        "Open the server activity and locks dashboard",
    ),
    (
        't',
        Action::SecurityAudit,
        "Open the roles, privileges, and RLS auditor",
    ),
    (
        'k',
        Action::SchemaDiff,
        "Open the schema diff and migration designer",
    ),
    ('<', Action::ImportData, "Open the data import wizard"),
    (
        '(',
        Action::RoutineRunner,
        "Open the routine runner and profiler",
    ),
    (
        '>',
        Action::MaintenanceOps,
        "Open maintenance operations and pub-sub monitor",
    ),
    (
        '%',
        Action::QueryPerformance,
        "Open query performance and stat forensics",
    ),
    (
        '^',
        Action::IndexAdvisor,
        "Open index advisor and bloat forensics",
    ),
    (
        '&',
        Action::WalObservability,
        "Open transaction, WAL, and checkpointer observability",
    ),
    (
        '*',
        Action::ConnectionPool,
        "Open connection pool and pgbouncer telemetry",
    ),
    (
        ')',
        Action::DataMasking,
        "Open data masking and anonymization rules",
    ),
    (
        '|',
        Action::DataSync,
        "Open cross-database copy and sync pipelines",
    ),
    (
        '+',
        Action::SyntheticSeed,
        "Open synthetic test fixture generator",
    ),
    ('=', Action::NewEditorBuffer, "Create new SQL editor buffer"),
    (
        '-',
        Action::CloseEditorBuffer,
        "Close current SQL editor buffer",
    ),
    (
        '}',
        Action::NextEditorBuffer,
        "Switch to next SQL editor buffer",
    ),
    (
        '{',
        Action::PrevEditorBuffer,
        "Switch to previous SQL editor buffer",
    ),
    (
        '\\',
        Action::ToggleEditorSplit,
        "Toggle editor buffer split mode",
    ),
    (
        ';',
        Action::SnippetLibrary,
        "Open snippet and scratchpad library",
    ),
    ('!', Action::LintBuffer, "Lint the active SQL buffer"),
    (
        '#',
        Action::LogicalReplication,
        "Open logical replication and slots manager",
    ),
    (
        '@',
        Action::ClusterConfig,
        "Open server config, HBA, extensions, and FDWs",
    ),
    (':', Action::StopWatch, "Stop active psql watch loop"),
    (
        '_',
        Action::DataBrowser,
        "Open live data browser and batch CRUD",
    ),
    (
        '/',
        Action::PlanDiff,
        "Open extended EXPLAIN and A/B plan diff",
    ),
    (
        '$',
        Action::ResultAnalytics,
        "Open result profiler and HTML/Parquet export",
    ),
    (
        '\'',
        Action::QueryBench,
        "Run query latency benchmark and A/B suite",
    ),
    (
        '"',
        Action::SchemaSnapshot,
        "Inspect schema snapshot and drift guard",
    ),
    (
        '?',
        Action::SqlRunbook,
        "Open interactive SQL Markdown runbook",
    ),
    (
        '9',
        Action::TogglePinEditorBuffer,
        "Pin or unpin the active buffer",
    ),
    ('0', Action::RenameEditorBuffer, "Rename the active buffer"),
];

/// Visible name for the plain second key in a chord.
pub(crate) fn chord_key_label(key: char) -> String {
    if key == ' ' {
        "Space".to_owned()
    } else {
        key.to_string()
    }
}

/// The contextual second keys offered while the crash recovery capsule is on
/// screen.
///
/// These letters are ordinary chords everywhere else (`r` reloads the object
/// tree, `d` shows a definition), so they are deliberately not part of
/// [`CHORDS`]. The capsule is the only place they are advertised, and the
/// reducer only consults them while `model.recovery_banner` is visible.
pub const RECOVERY_CHORDS: &[(char, Action, &str)] = &[
    (
        'r',
        Action::RestoreSession,
        "Restore crash-recovered session buffers",
    ),
    (
        'd',
        Action::DiscardRecovery,
        "Discard crash recovery journal",
    ),
];

/// Resolves the second key of a chord.
#[must_use]
pub fn chord_action(key: char) -> Option<Action> {
    CHORDS
        .iter()
        .find(|(candidate, _, _)| *candidate == key.to_ascii_lowercase())
        .map(|(_, action, _)| action.clone())
}

/// Resolves the second key while the crash recovery capsule is on screen.
///
/// The recovery letters shadow their ordinary chord meanings only for the
/// lifetime of the banner; without it `r` and `d` keep their usual actions.
#[must_use]
pub fn recovery_chord_action(key: char) -> Option<Action> {
    RECOVERY_CHORDS
        .iter()
        .find(|(candidate, _, _)| *candidate == key.to_ascii_lowercase())
        .map(|(_, action, _)| action.clone())
}

/// The built-in description of an action, so a configured binding still reads
/// correctly in help. A condition of the default key is not part of it.
pub(crate) fn description_of(action: &Action) -> &'static str {
    if matches!(action, Action::FormatBuffer) {
        return "Format the SQL buffer";
    }
    if matches!(action, Action::DuplicateLine) {
        return "Duplicate the current line";
    }
    if matches!(action, Action::SwitchTheme) {
        return "Switch theme";
    }
    if matches!(action, Action::PinResultSnapshot) {
        return "Pin the current result set as an A/B baseline snapshot";
    }
    if matches!(action, Action::CompareResultSnapshot) {
        return "Compare the pinned baseline against the current result set";
    }
    if matches!(action, Action::ToggleColumnStats) {
        return "Show or hide column quick-stats";
    }
    if matches!(action, Action::JumpToResultColumn) {
        return "Jump to a result column in the retained Results view";
    }
    if matches!(action, Action::JumpToResultRow) {
        return "Jump to a visible row in the retained Results view";
    }
    if matches!(action, Action::SortResultColumn) {
        return "Sort the selected result column";
    }
    if matches!(action, Action::ToggleFreezeFirstColumn) {
        return "Freeze or unfreeze the first visible result column";
    }
    if matches!(action, Action::ResetResultView) {
        return "Reset result grid widths, hidden columns, and order";
    }
    if matches!(action, Action::PlanJumpHotspot) {
        return "Jump to the highest-cost or slowest hotspot node in the query plan";
    }
    if matches!(action, Action::PlanJumpEstimateMismatch) {
        return "Jump to the next row-estimate mismatch in the query plan";
    }
    if matches!(action, Action::PlanJumpSeqScan) {
        return "Jump to the next Seq Scan node in the query plan";
    }
    if matches!(action, Action::PlanJumpNestedLoop) {
        return "Jump to the next Nested Loop node in the active query plan";
    }
    if matches!(action, Action::PlanJumpIndexScan) {
        return "Jump to the next index scan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpParallel) {
        return "Jump to the next parallel execution node in the active query plan";
    }
    if matches!(action, Action::PlanJumpSort) {
        return "Jump to the next Sort or Incremental Sort node in the active query plan";
    }
    if matches!(action, Action::PlanJumpHash) {
        return "Jump to the next Hash, Hash Join, or HashAggregate node in the active query plan";
    }
    if matches!(action, Action::PlanJumpBufferRead) {
        return "Jump to the next query plan node with physical, local, or temp buffer reads";
    }
    if matches!(action, Action::PlanJumpCte) {
        return "Jump to the next CTE or subplan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpBitmapScan) {
        return "Jump to the next bitmap scan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpAggregate) {
        return "Jump to the next aggregate or window node in the active query plan";
    }
    if matches!(action, Action::PlanJumpMergeJoin) {
        return "Jump to the next merge join node in the active query plan";
    }
    if matches!(action, Action::PlanJumpMaterialize) {
        return "Jump to the next materialize or memoize node in the active query plan";
    }
    if matches!(action, Action::PlanJumpAppend) {
        return "Jump to the next append or recursive union node in the active query plan";
    }
    if matches!(action, Action::PlanJumpLimit) {
        return "Jump to the next Limit node in the query plan";
    }
    if matches!(action, Action::PlanJumpModifyTable) {
        return "Jump to the next ModifyTable or LockRows node in the query plan";
    }
    if matches!(action, Action::PlanJumpFunctionScan) {
        return "Jump to the next Function/Values/ProjectSet scan in the query plan";
    }
    if matches!(action, Action::PlanJumpTidScan) {
        return "Jump to the next Tid Scan or Tid Range Scan node in the query plan";
    }
    if matches!(action, Action::PlanJumpWindow) {
        return "Jump to the next WindowAgg node in the query plan";
    }
    if matches!(action, Action::PlanJumpMultiLoop) {
        return "Jump to the next multi-loop node in the query plan";
    }
    if matches!(action, Action::PlanJumpSubqueryScan) {
        return "Jump to the next Subquery Scan node in the query plan";
    }
    if matches!(action, Action::PlanJumpSetOp) {
        return "Jump to the next SetOp node in the query plan";
    }
    if matches!(action, Action::PlanJumpLockRows) {
        return "Jump to the next LockRows node in the query plan";
    }
    if matches!(action, Action::PlanJumpValuesScan) {
        return "Jump to the next Values Scan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpUnique) {
        return "Jump to the next Unique node in the active query plan";
    }
    if matches!(action, Action::PlanJumpResult) {
        return "Jump to the next Result node in the active query plan";
    }
    if matches!(action, Action::PlanJumpProjectSet) {
        return "Jump to the next ProjectSet node in the active query plan";
    }
    if matches!(action, Action::PlanJumpRecursiveUnion) {
        return "Jump to the next Recursive Union node in the active query plan";
    }
    if matches!(action, Action::PlanJumpWorkTableScan) {
        return "Jump to the next WorkTable Scan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpSampleScan) {
        return "Jump to the next Sample Scan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpTableFunction) {
        return "Jump to the next Table Function Scan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpGroup) {
        return "Jump to the next Group node in the active query plan";
    }
    if matches!(action, Action::PlanJumpMemoize) {
        return "Jump to the next Memoize node in the active query plan";
    }
    if matches!(action, Action::PlanJumpIncrementalSort) {
        return "Jump to the next Incremental Sort node in the active query plan";
    }
    if matches!(action, Action::PlanJumpSubplan) {
        return "Jump to the next SubPlan or InitPlan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpIndexOnlyScan) {
        return "Jump to the next Index Only Scan node in the active query plan";
    }
    if matches!(action, Action::PlanJumpGather) {
        return "Jump to the next Gather or Gather Merge node in the active query plan";
    }
    if matches!(action, Action::PlanJumpMergeAppend) {
        return "Jump to the next Merge Append node in the active query plan";
    }
    if matches!(action, Action::PlanJumpAntiJoin) {
        return "Jump to the next Anti Join node in the active query plan";
    }
    if matches!(action, Action::PlanJumpSemiJoin) {
        return "Jump to the next Semi Join node in the active query plan";
    }
    if matches!(action, Action::PlanJumpOuterJoin) {
        return "Jump to the next Outer Join (Left/Right/Full) node in the active query plan";
    }
    if matches!(action, Action::PlanJumpHeapFetches) {
        return "Jump to the next Index Only Scan node with heap fetches in the active query plan";
    }
    if matches!(action, Action::PlanJumpLossyBitmap) {
        return "Jump to the next Bitmap Heap Scan node with lossy heap blocks in the active query plan";
    }
    if matches!(action, Action::PlanJumpWorkerShortfall) {
        return "Jump to the next Gather node that launched fewer workers than planned in the active query plan";
    }
    if matches!(action, Action::PlanJumpNeverExecuted) {
        return "Jump to the next never-executed node (Actual Loops 0) in the active query plan";
    }
    if matches!(action, Action::PlanJumpDiskSpill) {
        return "Jump to the next disk-spilling sort, hash, or temp-block node in the query plan";
    }
    if matches!(action, Action::PlanJumpFilterDiscard) {
        return "Jump to the next node discarding rows via Filter or Index Recheck in the query plan";
    }
    if matches!(action, Action::PlanExpandAll) {
        return "Expand all collapsed branches in the query plan";
    }
    if matches!(action, Action::PlanCollapseAll) {
        return "Collapse nested branches in the query plan";
    }
    if matches!(action, Action::CopyPlanSummary) {
        return "Copy the active query plan summary via OSC 52 review";
    }
    if matches!(action, Action::CopyPlanNode) {
        return "Copy the selected query plan node details via OSC 52 review";
    }
    if matches!(action, Action::CopyPlanMarkdown) {
        return "Copy the active query plan as a Markdown table via OSC 52";
    }
    if matches!(action, Action::CopyPlanJson) {
        return "Copy the active query plan as a structured JSON report through the terminal";
    }
    if matches!(action, Action::CopyPlanCsv) {
        return "Copy the active query plan as RFC 4180 CSV (requires OSC 52 opt-in)";
    }
    if matches!(action, Action::CopyPlanTsv) {
        return "Copy the active query plan as TSV (requires OSC 52 opt-in)";
    }
    if matches!(action, Action::CopyPlanYaml) {
        return "Copy the active query plan as a YAML document via OSC 52";
    }
    if matches!(action, Action::CopyPlanNdjson) {
        return "Copy the active query plan as NDJSON via OSC 52";
    }
    if matches!(action, Action::CopyPlanMermaid) {
        return "Copy the active query plan as a Mermaid flowchart via OSC 52";
    }
    if matches!(action, Action::CopyPlanDot) {
        return "Copy the active query plan as Graphviz DOT via OSC 52";
    }
    if matches!(action, Action::CopyPlanToml) {
        return "Copy the active query plan as TOML via OSC 52";
    }
    if matches!(action, Action::CopyPlanXml) {
        return "Copy the active query plan as XML via OSC 52";
    }
    if matches!(action, Action::CopyPlanHtml) {
        return "Copy the active query plan as an HTML table via OSC 52";
    }
    if matches!(action, Action::CopyPlanAscii) {
        return "Copy the active query plan as an ASCII box table via OSC 52";
    }
    if matches!(action, Action::CopyPlanTree) {
        return "Copy the active query plan as an indented ASCII tree via OSC 52";
    }
    if matches!(action, Action::HideResultColumn) {
        return "Hide the selected column in Results";
    }
    if matches!(action, Action::ShowAllResultColumns) {
        return "Show all hidden columns in Results";
    }
    if matches!(action, Action::InsertResultColumnName) {
        return "Paste quoted selected column name into SQL editor";
    }
    if matches!(action, Action::InsertVisibleColumnList) {
        return "Paste visible Results column list into SQL editor";
    }
    if matches!(action, Action::InsertCellWhereClause) {
        return "Insert WHERE clause for selected cell into SQL editor";
    }
    if matches!(action, Action::InsertCellNotEqualClause) {
        return "Draft negated WHERE clause (<> or IS NOT NULL) for selected cell in SQL editor";
    }
    if matches!(action, Action::InsertCellIlikeClause) {
        return "Draft case-insensitive ILIKE WHERE clause for selected cell in SQL editor";
    }
    if matches!(action, Action::InsertCellNotIlikeClause) {
        return "Draft negated case-insensitive NOT ILIKE WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertCellIsNotDistinctClause) {
        return "Draft NULL-safe IS NOT DISTINCT FROM WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertCellIsDistinctClause) {
        return "Insert NULL-safe WHERE IS DISTINCT FROM clause for selected Results cell";
    }
    if matches!(action, Action::InsertCellGteClause) {
        return "Insert a WHERE >= clause from the selected result cell into the editor";
    }
    if matches!(action, Action::InsertCellLteClause) {
        return "Insert a WHERE <= clause from the selected result cell into the editor";
    }
    if matches!(action, Action::InsertCellGtClause) {
        return "Insert a WHERE > clause from the selected result cell into the editor";
    }
    if matches!(action, Action::InsertCellLtClause) {
        return "Insert a WHERE < clause from the selected result cell into the editor";
    }
    if matches!(action, Action::InsertCellLikeClause) {
        return "Insert case-sensitive LIKE WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertCellNotLikeClause) {
        return "Insert case-sensitive NOT LIKE WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertCellPrefixClause) {
        return "Insert case-sensitive prefix LIKE WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertCellSuffixClause) {
        return "Insert case-sensitive suffix LIKE WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertCellIprefixClause) {
        return "Insert case-insensitive prefix ILIKE WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertCellIsuffixClause) {
        return "Insert case-insensitive suffix ILIKE WHERE clause for selected cell";
    }
    if matches!(action, Action::InsertRowWhereClause) {
        return "Draft a composite WHERE clause for the selected result row";
    }
    if matches!(action, Action::InsertRowJsonbLiteral) {
        return "Draft the selected result row as a PostgreSQL jsonb literal";
    }
    if matches!(action, Action::CopyTableAsNdjson) {
        return "Copy visible retained result rows as NDJSON lines via OSC 52";
    }
    if matches!(action, Action::CopyTableAsInsertSql) {
        return "Copy visible retained result rows as multi-row SQL VALUES via OSC 52";
    }
    if matches!(action, Action::InsertColumnArrayLiteral) {
        return "Draft a PostgreSQL ARRAY[...] literal from distinct column values";
    }
    if matches!(action, Action::InsertColumnAnyClause) {
        return "Draft selected column = ANY(ARRAY[...]) predicate in SQL editor";
    }
    if matches!(action, Action::InsertColumnNotAnyClause) {
        return "Draft selected column <> ALL(ARRAY[...]) predicate in SQL editor";
    }
    if matches!(action, Action::InsertColumnUnnestCte) {
        return "Draft selected column unnest(ARRAY[...]) CTE query in SQL editor";
    }
    if matches!(action, Action::InsertColumnValuesCte) {
        return "Draft selected column WITH vals (VALUES ...) CTE query in SQL editor";
    }
    if matches!(action, Action::InsertColumnBetweenClause) {
        return "Draft selected column BETWEEN min AND max WHERE predicate in SQL editor";
    }
    if matches!(action, Action::InsertColumnNotBetweenClause) {
        return "Insert WHERE NOT BETWEEN clause from visible Results column values";
    }
    if matches!(action, Action::InsertColumnNotInList) {
        return "Draft selected column NOT IN (...) predicate in SQL editor";
    }
    if matches!(action, Action::CopyTableValuesCte) {
        return "Copy visible Results rows as WITH sample (VALUES ...) CTE via OSC 52";
    }
    if matches!(action, Action::CopyRowAsYaml) {
        return "Copy selected Results row as YAML mapping via OSC 52";
    }
    if matches!(action, Action::CopyRowHtml) {
        return "Copy selected Results row as a vertical HTML table via OSC 52";
    }
    if matches!(action, Action::CopyRowToml) {
        return "Copy selected Results row as TOML document via OSC 52";
    }
    if matches!(action, Action::CopyRowXml) {
        return "Copy the selected retained result row as XML via OSC 52";
    }
    if matches!(action, Action::CopyRowSqlValues) {
        return "Copy the selected retained result row as SQL VALUES via OSC 52";
    }
    if matches!(action, Action::CopyRowAscii) {
        return "Copy selected row as vertical ASCII box table (opt-in OSC 52)";
    }
    if matches!(action, Action::CopyRowPsqlExpanded) {
        return "Copy selected row as psql \\x expanded record (opt-in OSC 52)";
    }
    if matches!(action, Action::CopyRowCopyStdin) {
        return "Copy selected row as PostgreSQL COPY FROM STDIN block via OSC 52";
    }
    if matches!(action, Action::CopyTableAsYaml) {
        return "Copy visible Results rows as YAML sequence via OSC 52";
    }
    if matches!(action, Action::CopyTableColumnarJson) {
        return "Copy visible Results rows as columnar JSON object via OSC 52";
    }
    if matches!(action, Action::CopyTableHtml) {
        return "Copy visible Results rows as an HTML table via OSC 52";
    }
    if matches!(action, Action::CopyTableSqlValues) {
        return "Copy visible Results rows as standalone SQL VALUES tuples via OSC 52";
    }
    if matches!(action, Action::CopyTableToml) {
        return "Copy visible Results rows as TOML array of tables via OSC 52";
    }
    if matches!(action, Action::CopyTableXml) {
        return "Copy visible retained result rows as an XML table via OSC 52";
    }
    if matches!(action, Action::CopyTableAscii) {
        return "Copy visible retained result rows as a plain ASCII box table via OSC 52";
    }
    if matches!(action, Action::CopyTablePsql) {
        return "Copy visible rows as psql aligned table (opt-in OSC 52)";
    }
    if matches!(action, Action::CopyTablePsqlExpanded) {
        return "Copy visible rows as psql \\x expanded records (opt-in OSC 52)";
    }
    if matches!(action, Action::CopyTableCopyStdin) {
        return "Copy visible rows as PostgreSQL COPY FROM STDIN block via OSC 52";
    }
    if matches!(action, Action::CopyTableUpsertSql) {
        return "Copy visible rows as keyed INSERT ... ON CONFLICT upsert (cursor column is the key) via OSC 52";
    }
    if matches!(action, Action::CopyTableTypedValuesCte) {
        return "Copy visible rows as a VALUES CTE typed by server column types via OSC 52";
    }
    if matches!(action, Action::CopyTableCreateTableSql) {
        return "Copy result shape as CREATE TABLE with server column types (no constraints) via OSC 52";
    }
    if matches!(action, Action::CopyColumnJsonArray) {
        return "Copy visible Results column values as JSON array via OSC 52";
    }
    if matches!(action, Action::CopyColumnSqlLiterals) {
        return "Copy distinct non-NULL column values as SQL literals via OSC 52";
    }
    if matches!(action, Action::CopyColumnMarkdownList) {
        return "Copy distinct non-NULL column values as a Markdown list via OSC 52";
    }
    if matches!(action, Action::InsertRowUpdateSql) {
        return "Draft a PostgreSQL UPDATE statement for the selected result row";
    }
    if matches!(action, Action::InsertRowDeleteSql) {
        return "Draft DELETE statement for the selected Results row keyed by the selected column";
    }
    if matches!(action, Action::InsertRowUpsertSql) {
        return "Draft PostgreSQL ON CONFLICT upsert for the selected Results row";
    }
    if matches!(action, Action::CopyColumnDistinctValues) {
        return "Copy unique non-NULL values from the selected Results column via OSC 52";
    }
    if matches!(action, Action::CopyRowAsTsv) {
        return "Copy the selected Results row as TSV through the terminal";
    }
    if matches!(action, Action::InsertFilterWhereClause) {
        return "Draft WHERE clause from active Results filter in SQL editor";
    }
    if matches!(action, Action::InsertResultOrderBy) {
        return "Draft ORDER BY clause from active Results sort in SQL editor";
    }
    if matches!(action, Action::InsertCellSqlLiteral) {
        return "Paste selected Results cell as escaped SQL literal or NULL";
    }
    if matches!(action, Action::InsertColumnInList) {
        return "Insert IN (...) list for selected column into SQL editor";
    }
    if matches!(action, Action::CopyColumnInList) {
        return "Copy visible distinct non-NULL IN (...) list for the selected column via OSC 52 review";
    }
    if matches!(action, Action::CopyRowAsJson) {
        return "Copy selected result row as JSON";
    }
    if matches!(action, Action::InsertRowSql) {
        return "Stage SQL INSERT for the selected result row";
    }
    if matches!(action, Action::CopyRowAsCsv) {
        return "Copy selected result row as CSV via OSC 52 review";
    }
    if matches!(action, Action::CopyRowAsMarkdown) {
        return "Copy selected result row as Markdown table via OSC 52 review";
    }
    if matches!(action, Action::CopyTableAsMarkdown) {
        return "Copy visible retained result rows as Markdown table via OSC 52 review";
    }
    if matches!(action, Action::CopyTableAsCsv) {
        return "Copy visible retained result rows as CSV via OSC 52 review";
    }
    if matches!(action, Action::CopyTableAsJson) {
        return "Copy visible retained result rows as JSON via OSC 52 review";
    }
    if matches!(action, Action::CopyTableAsTsv) {
        return "Copy visible retained rows as bounded TSV via OSC 52 review";
    }
    if matches!(action, Action::CopyColumnValues) {
        return "Copy visible non-NULL column values via OSC 52 review";
    }
    if matches!(action, Action::CopyColumnStats) {
        return "Copy selected column quick-stats summary via OSC 52 review";
    }
    if matches!(action, Action::InsertValuesCte) {
        return "Draft VALUES CTE query from visible Results rows";
    }
    if matches!(action, Action::SetSearchPath) {
        return "Set PostgreSQL session search_path";
    }
    if matches!(action, Action::SetStatementTimeout) {
        return "Set PostgreSQL session statement_timeout live";
    }
    if matches!(action, Action::SetLockTimeout) {
        return "Set PostgreSQL session lock_timeout live";
    }
    if matches!(action, Action::SetIdleInTxTimeout) {
        return "Set PostgreSQL session idle_in_transaction_session_timeout live";
    }
    if matches!(action, Action::ToggleReadOnly) {
        return "Toggle PostgreSQL session read-only mode in autocommit";
    }
    if matches!(action, Action::BeginTransaction) {
        return "Start an explicit PostgreSQL transaction (BEGIN)";
    }
    if matches!(action, Action::CommitTransaction) {
        return "Commit the active PostgreSQL transaction (COMMIT)";
    }
    if matches!(action, Action::RollbackTransaction) {
        return "Roll back the active or failed PostgreSQL transaction (ROLLBACK)";
    }
    if matches!(action, Action::CreateSavepoint) {
        return "Create a named PostgreSQL savepoint (SAVEPOINT)";
    }
    if matches!(action, Action::RollbackToSavepoint) {
        return "Roll back to a named PostgreSQL savepoint (ROLLBACK TO SAVEPOINT)";
    }
    if matches!(action, Action::ReleaseSavepoint) {
        return "Release a named PostgreSQL savepoint (RELEASE SAVEPOINT)";
    }
    if matches!(action, Action::SetSessionIsolation) {
        return "Set session default transaction isolation level (autocommit)";
    }
    if matches!(action, Action::SetSessionTimezone) {
        return "Set or reset live PostgreSQL session TimeZone";
    }
    if matches!(action, Action::SetApplicationName) {
        return "Set or reset live PostgreSQL session application_name";
    }
    if matches!(action, Action::SetSessionRole) {
        return "Set or reset live PostgreSQL effective session ROLE";
    }
    if matches!(action, Action::SetWorkMem) {
        return "Set or reset live PostgreSQL session work_mem";
    }
    if matches!(action, Action::SetSessionJit) {
        return "Set PostgreSQL session jit (on/off) live";
    }
    if matches!(action, Action::SetEnableSeqscan) {
        return "Set PostgreSQL session enable_seqscan (on/off) live";
    }
    if matches!(action, Action::SetEnableIndexscan) {
        return "Toggle or reset PostgreSQL session enable_indexscan live";
    }
    if matches!(action, Action::SetEnableIndexonlyscan) {
        return "Set or reset PostgreSQL session enable_indexonlyscan live";
    }
    if matches!(action, Action::SetEnableBitmapscan) {
        return "Toggle or reset PostgreSQL session enable_bitmapscan live";
    }
    if matches!(action, Action::SetEnableSort) {
        return "Set or reset PostgreSQL session enable_sort live";
    }
    if matches!(action, Action::SetEnableHashagg) {
        return "Set or reset PostgreSQL session enable_hashagg live";
    }
    if matches!(action, Action::SetEnableHashjoin) {
        return "Toggle or reset PostgreSQL session enable_hashjoin live";
    }
    if matches!(action, Action::SetEnableNestloop) {
        return "Toggle or reset PostgreSQL session enable_nestloop live";
    }
    if matches!(action, Action::SetEnableMergejoin) {
        return "Toggle or reset PostgreSQL session enable_mergejoin live";
    }
    if matches!(action, Action::SetEnableMaterial) {
        return "Toggle PostgreSQL session enable_material";
    }
    if matches!(action, Action::SetEnableMemoize) {
        return "Toggle PostgreSQL session enable_memoize";
    }
    if matches!(action, Action::SetEnableIncrementalSort) {
        return "Toggle PostgreSQL session enable_incremental_sort";
    }
    if matches!(action, Action::SetEnableGathermerge) {
        return "Toggle PostgreSQL session enable_gathermerge";
    }
    if matches!(action, Action::SetEnableParallelHash) {
        return "Toggle PostgreSQL session enable_parallel_hash";
    }
    if matches!(action, Action::SetEnablePartitionPruning) {
        return "Toggle PostgreSQL session enable_partition_pruning";
    }
    if matches!(action, Action::SetParallelWorkers) {
        return "Set PostgreSQL session max_parallel_workers_per_gather live";
    }
    if matches!(action, Action::SetJoinCollapseLimit) {
        return "Set PostgreSQL session join_collapse_limit";
    }
    if matches!(action, Action::SetFromCollapseLimit) {
        return "Set PostgreSQL session from_collapse_limit";
    }
    if matches!(action, Action::SetEnableParallelAppend) {
        return "Set or reset PostgreSQL session enable_parallel_append (on/off)";
    }
    if matches!(action, Action::SetEnablePartitionwiseJoin) {
        return "Set or reset PostgreSQL session enable_partitionwise_join (on/off)";
    }
    if matches!(action, Action::SetEnablePartitionwiseAggregate) {
        return "Set or reset PostgreSQL session enable_partitionwise_aggregate (on/off)";
    }
    if matches!(action, Action::SetGeqoThreshold) {
        return "Set or reset PostgreSQL session geqo_threshold (2..=1000)";
    }
    if matches!(action, Action::SetEnableTidscan) {
        return "Set or reset PostgreSQL session enable_tidscan (on/off)";
    }
    if matches!(action, Action::SetEnableAsyncAppend) {
        return "Set or reset PostgreSQL session enable_async_append (on/off)";
    }
    if matches!(action, Action::SetGeqo) {
        return "Set or reset PostgreSQL session geqo (on/off)";
    }
    if matches!(action, Action::SetDefaultStatisticsTarget) {
        return "Set or reset PostgreSQL session default_statistics_target (1..=10000)";
    }
    if matches!(action, Action::SetSeqPageCost) {
        return "Set or reset PostgreSQL session seq_page_cost live";
    }
    if matches!(action, Action::SetRandomPageCost) {
        return "Set or reset PostgreSQL session random_page_cost live";
    }
    if matches!(action, Action::SetMaintenanceWorkMem) {
        return "Set or reset PostgreSQL session maintenance_work_mem live";
    }
    if matches!(action, Action::SetEffectiveCacheSize) {
        return "Set or reset PostgreSQL session effective_cache_size live";
    }
    if matches!(action, Action::SetPlanCacheMode) {
        return "Set or reset PostgreSQL session plan_cache_mode (auto/force_generic_plan/force_custom_plan)";
    }
    if matches!(action, Action::SetConstraintExclusion) {
        return "Set or reset PostgreSQL session constraint_exclusion (partition/on/off)";
    }
    if matches!(action, Action::SetParallelLeaderParticipation) {
        return "Set or reset PostgreSQL session parallel_leader_participation (on/off)";
    }
    if matches!(action, Action::SetHashMemMultiplier) {
        return "Set or reset PostgreSQL session hash_mem_multiplier (1..=1000)";
    }
    if matches!(action, Action::SetCpuTupleCost) {
        return "Set or reset PostgreSQL session cpu_tuple_cost (0..=100)";
    }
    if matches!(action, Action::SetParallelSetupCost) {
        return "Set or reset PostgreSQL session parallel_setup_cost (0..=1000000)";
    }
    if matches!(action, Action::SetParallelTupleCost) {
        return "Set or reset PostgreSQL session parallel_tuple_cost (0..=100)";
    }
    if matches!(action, Action::SetJitAboveCost) {
        return "Set or reset PostgreSQL session jit_above_cost (-1 or 0..=10000000)";
    }
    if matches!(action, Action::SetCpuIndexTupleCost) {
        return "Set or reset PostgreSQL session cpu_index_tuple_cost (0..=100)";
    }
    if matches!(action, Action::SetCpuOperatorCost) {
        return "Set or reset PostgreSQL session cpu_operator_cost (0..=100)";
    }
    if matches!(action, Action::SetJitInlineAboveCost) {
        return "Set or reset PostgreSQL session jit_inline_above_cost (-1 or 0..=10000000)";
    }
    if matches!(action, Action::SetJitOptimizeAboveCost) {
        return "Set or reset PostgreSQL session jit_optimize_above_cost (-1 or 0..=10000000)";
    }
    if matches!(action, Action::SetMinParallelTableScanSize) {
        return "Set or reset PostgreSQL session min_parallel_table_scan_size (0 or 8kB..=64GB)";
    }
    if matches!(action, Action::SetMinParallelIndexScanSize) {
        return "Set or reset PostgreSQL session min_parallel_index_scan_size (0 or 8kB..=64GB)";
    }
    if matches!(action, Action::SetCursorTupleFraction) {
        return "Set or reset PostgreSQL session cursor_tuple_fraction (0..=1)";
    }
    if matches!(action, Action::SetGeqoEffort) {
        return "Set or reset PostgreSQL session geqo_effort (1..=10)";
    }
    if matches!(action, Action::SetJitExpressions) {
        return "Set or reset PostgreSQL session jit_expressions (on/off)";
    }
    if matches!(action, Action::SetJitTupleDeforming) {
        return "Set or reset PostgreSQL session jit_tuple_deforming (on/off)";
    }
    if matches!(action, Action::SetGeqoSelectionBias) {
        return "Set or reset PostgreSQL session geqo_selection_bias (1.5..=2.0)";
    }
    if matches!(action, Action::SetGeqoSeed) {
        return "Set or reset PostgreSQL session geqo_seed (0.0..=1.0)";
    }
    if matches!(action, Action::SetSynchronousCommit) {
        return "Set session synchronous_commit (on, off, local, remote_write, remote_apply)";
    }
    if matches!(action, Action::SetByteaOutput) {
        return "Set session bytea_output (hex or escape)";
    }
    if matches!(action, Action::SetIntervalStyle) {
        return "Set session intervalstyle (postgres, postgres_verbose, sql_standard, iso_8601)";
    }
    if matches!(action, Action::SetExtraFloatDigits) {
        return "Set session extra_float_digits (-15..=3)";
    }
    if matches!(action, Action::SetClientMinMessages) {
        return "Set session client_min_messages (debug5..debug1, log, notice, warning, error)";
    }
    if matches!(action, Action::SetQuoteAllIdentifiers) {
        return "Set session quote_all_identifiers (on or off)";
    }
    if matches!(action, Action::SetCheckFunctionBodies) {
        return "Set session check_function_bodies (on or off)";
    }
    if matches!(action, Action::SetRowSecurity) {
        return "Set session row_security (on or off)";
    }
    if matches!(action, Action::SetDatestyleOrder) {
        return "Set session DateStyle input order (MDY, DMY, or YMD; ISO output)";
    }
    if matches!(action, Action::SetParallelMaintenanceWorkers) {
        return "Set session max_parallel_maintenance_workers (0 to 1024)";
    }
    if matches!(action, Action::SetEffectiveIoConcurrency) {
        return "Set session effective_io_concurrency (0 to 1000)";
    }
    if matches!(action, Action::SetVacuumCostDelay) {
        return "Set session vacuum_cost_delay in milliseconds (0 to 100)";
    }
    if matches!(action, Action::BeginTransactionWithIsolation) {
        return "Begin PostgreSQL transaction with chosen isolation level";
    }
    if matches!(action, Action::StatementOutline) {
        return "Open the offline SQL statement outline and jump to a statement";
    }
    if matches!(action, Action::SwitchEditorBuffer) {
        return "Switch between open SQL editor buffers";
    }
    if matches!(action, Action::DuplicateEditorBuffer) {
        return "Duplicate the active editor buffer into a new scratch tab";
    }
    if matches!(action, Action::CloseOtherEditorBuffers) {
        return "Close other unpinned SQL editor buffers";
    }
    if matches!(action, Action::NextStatement) {
        return "Jump the caret to the start of the next SQL statement";
    }
    if matches!(action, Action::PrevStatement) {
        return "Jump the caret to the start of the previous SQL statement";
    }
    if matches!(action, Action::DeleteLine) {
        return "Delete the current SQL editor line";
    }
    if matches!(action, Action::FormatStatement) {
        return "Format only the SQL statement under the cursor";
    }
    if matches!(action, Action::ToggleStatementComment) {
        return "Toggle line comments across the active SQL statement";
    }
    if matches!(action, Action::WrapStatementInCte) {
        return "Wrap the active SELECT or VALUES statement in a CTE";
    }
    if matches!(action, Action::WrapStatementInCount) {
        return "Wrap the active SELECT, VALUES, or WITH query in SELECT count(*)";
    }
    if matches!(action, Action::ToggleStatementLimit) {
        return "Add or remove LIMIT 100 on the active SQL statement";
    }
    if matches!(action, Action::ToggleStatementExplain) {
        return "Toggle EXPLAIN (ANALYZE, BUFFERS) on the active SQL statement";
    }
    if matches!(action, Action::ToggleStatementDistinct) {
        return "Toggle DISTINCT on the active SELECT statement";
    }
    if matches!(action, Action::ToggleStatementReturning) {
        return "Toggle RETURNING * on the active DML statement";
    }
    if matches!(action, Action::WrapStatementInSubquery) {
        return "Wrap the active query in SELECT * FROM (...) AS sub";
    }
    if matches!(action, Action::WrapStatementInTempTable) {
        return "Wrap the active query in CREATE TEMP TABLE tmp_result AS";
    }
    if matches!(action, Action::WrapStatementInJsonAgg) {
        return "Wrap the active query in jsonb_agg(to_jsonb(sub.*))";
    }
    if matches!(action, Action::WrapStatementInDoBlock) {
        return "Wrap the active statement in a PL/pgSQL DO block";
    }
    if matches!(action, Action::WrapStatementInExists) {
        return "Wrap the active query in SELECT EXISTS (...)";
    }
    if matches!(action, Action::WrapStatementInTempView) {
        return "Wrap the active query in a temporary view";
    }
    if matches!(action, Action::WrapStatementInMaterializedCte) {
        return "Wrap the active query in a materialized CTE";
    }
    if matches!(action, Action::ToggleStatementForUpdate) {
        return "Toggle FOR UPDATE SKIP LOCKED on the active query";
    }
    if matches!(action, Action::WrapStatementInNotMaterializedCte) {
        return "Wrap the active query in a NOT MATERIALIZED CTE";
    }
    if matches!(action, Action::WrapStatementInRowNumber) {
        return "Wrap the active query with row_number() OVER ()";
    }
    if matches!(action, Action::WrapStatementInPrepare) {
        return "Wrap the active statement in PREPARE ignatius_stmt AS";
    }
    if matches!(action, Action::ToggleStatementOnConflictDoNothing) {
        return "Toggle ON CONFLICT DO NOTHING on the active INSERT";
    }
    if matches!(action, Action::WrapStatementInNotExists) {
        return "Wrap active SQL query in SELECT NOT EXISTS (...) AS is_empty";
    }
    if matches!(action, Action::WrapStatementInJsonPretty) {
        return "Wrap active SQL query in jsonb_pretty(jsonb_agg(...))";
    }
    if matches!(action, Action::WrapStatementInExplainJson) {
        return "Wrap active SQL statement in EXPLAIN (FORMAT JSON)";
    }
    if matches!(action, Action::ToggleStatementFetchFirst) {
        return "Toggle FETCH FIRST 100 ROWS ONLY on active SQL query";
    }
    if matches!(action, Action::WrapStatementInExplainAnalyzeBuffers) {
        return "Wrap active SQL statement in EXPLAIN (ANALYZE, BUFFERS)";
    }
    if matches!(action, Action::WrapStatementInRowJson) {
        return "Wrap active SQL query in SELECT to_jsonb(sub.*) AS row_json";
    }
    if matches!(action, Action::WrapStatementInDistinctCount) {
        return "Wrap active SQL query in count(DISTINCT sub.*) and total row count";
    }
    if matches!(action, Action::ToggleStatementOffset) {
        return "Toggle OFFSET 100 on active SQL query";
    }
    if matches!(action, Action::WrapStatementInExplainAnalyzeJson) {
        return "Wrap active SQL statement in EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)";
    }
    if matches!(action, Action::WrapStatementInResultChecksum) {
        return "Wrap active SQL query in an MD5 result checksum query";
    }
    if matches!(action, Action::WrapStatementInDeclareCursor) {
        return "Wrap active SQL query in DECLARE ignatius_cur CURSOR FOR";
    }
    if matches!(action, Action::ToggleStatementForShare) {
        return "Toggle FOR SHARE on active SQL query";
    }
    if matches!(action, Action::WrapStatementInExplainVerboseSettings) {
        return "Wrap active SQL statement in EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)";
    }
    if matches!(action, Action::WrapStatementInDuplicateRows) {
        return "Wrap active SQL query to surface duplicate rows and counts";
    }
    if matches!(action, Action::WrapStatementInTempTableDrop) {
        return "Wrap active SQL query in CREATE TEMP TABLE tmp_result ON COMMIT DROP AS";
    }
    if matches!(action, Action::ToggleStatementForNoKeyUpdate) {
        return "Toggle FOR NO KEY UPDATE on active SQL query";
    }
    if matches!(action, Action::WrapStatementInExplainAnalyzeVerbose) {
        return "Wrap active statement in EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)";
    }
    if matches!(action, Action::WrapStatementInSampleRows) {
        return "Wrap active query in ORDER BY random() LIMIT 20 sample query";
    }
    if matches!(action, Action::WrapStatementInDistinctRows) {
        return "Wrap active query in SELECT DISTINCT * subquery";
    }
    if matches!(action, Action::ToggleStatementForKeyShare) {
        return "Toggle FOR KEY SHARE row lock on active query";
    }
    if matches!(action, Action::WrapStatementInExplainCostsOff) {
        return "Wrap active statement in EXPLAIN (COSTS OFF)";
    }
    if matches!(action, Action::WrapStatementInExplainWal) {
        return "Wrap active statement in EXPLAIN (ANALYZE, BUFFERS, WAL)";
    }
    if matches!(action, Action::WrapStatementInFirstRow) {
        return "Wrap active query in SELECT * FROM (...) LIMIT 1";
    }
    if matches!(action, Action::ToggleStatementUnionAll) {
        return "Toggle top-level UNION and UNION ALL on active query";
    }
    if matches!(action, Action::WrapStatementInExplainYaml) {
        return "Wrap active statement in EXPLAIN (FORMAT YAML)";
    }
    if matches!(action, Action::WrapStatementInExplainNoTiming) {
        return "Wrap active statement in EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)";
    }
    if matches!(action, Action::WrapStatementInExplainXml) {
        return "Wrap active statement in EXPLAIN (FORMAT XML)";
    }
    if matches!(action, Action::ToggleStatementNowait) {
        return "Toggle NOWAIT on trailing row-lock clause in active query";
    }
    if matches!(action, Action::WrapStatementInExplainSummary) {
        return "Wrap active statement in EXPLAIN (SUMMARY ON)";
    }
    if matches!(action, Action::WrapStatementInExplainSettings) {
        return "Wrap active statement in EXPLAIN (SETTINGS ON)";
    }
    if matches!(action, Action::WrapStatementInExplainVerbose) {
        return "Wrap active statement in EXPLAIN (VERBOSE)";
    }
    if matches!(action, Action::ToggleStatementSkipLocked) {
        return "Toggle SKIP LOCKED on the active row-lock clause";
    }
    if matches!(action, Action::WrapStatementInExplainBuffers) {
        return "Wrap active statement in EXPLAIN (BUFFERS)";
    }
    if matches!(action, Action::WrapStatementInColumnNulls) {
        return "Wrap active query in per-column NULL profile";
    }
    if matches!(action, Action::ToggleStatementIntersectAll) {
        return "Toggle top-level INTERSECT and INTERSECT ALL in active query";
    }
    if matches!(action, Action::ToggleStatementExceptAll) {
        return "Toggle top-level EXCEPT and EXCEPT ALL in active query";
    }
    if matches!(action, Action::ToggleStatementConcurrently) {
        return "Toggle CONCURRENTLY on the active CREATE INDEX, DROP INDEX, REINDEX, or REFRESH MATERIALIZED VIEW";
    }
    if matches!(action, Action::ToggleStatementNotValid) {
        return "Toggle NOT VALID on the active ALTER TABLE ... ADD CHECK or FOREIGN KEY constraint";
    }
    if matches!(action, Action::ToggleStatementIfExists) {
        return "Toggle IF EXISTS on the active DROP statement";
    }
    if matches!(action, Action::ToggleStatementIfNotExists) {
        return "Toggle IF NOT EXISTS on the active CREATE statement";
    }
    if matches!(action, Action::WrapStatementInTransaction) {
        return "Wrap the active SQL statement in BEGIN ... ROLLBACK";
    }
    if matches!(action, Action::DeleteStatement) {
        return "Delete the active SQL statement under the cursor";
    }
    if matches!(action, Action::StripStatementComments) {
        return "Remove SQL comments from the active statement";
    }
    if matches!(action, Action::MinifyStatement) {
        return "Collapse the active SQL statement onto one line";
    }
    if matches!(action, Action::UppercaseStatementKeywords) {
        return "Uppercase SQL keywords in the active statement";
    }
    if matches!(action, Action::LowercaseStatementKeywords) {
        return "Lowercase SQL keywords in the active statement";
    }
    if matches!(action, Action::DuplicateStatement) {
        return "Duplicate the active SQL statement below";
    }
    if matches!(action, Action::CopyStatementSql) {
        return "Copy the active editor SQL statement via OSC 52 review";
    }
    if matches!(action, Action::FilterBySelectedCell) {
        return "Filter Results by the selected cell value";
    }
    if matches!(action, Action::ExcludeBySelectedCell) {
        return "Exclude the selected cell value from Results";
    }
    if matches!(action, Action::FilterColumnNull) {
        return "Filter Results where selected column is NULL";
    }
    if matches!(action, Action::FilterColumnNotNull) {
        return "Filter Results where selected column is NOT NULL";
    }
    if matches!(action, Action::ClearResultFilter) {
        return "Clear the active Results filter";
    }
    if matches!(action, Action::ObjectSelectPreview) {
        return "Insert SELECT ... LIMIT 100 for selected object";
    }
    if matches!(action, Action::ObjectSelectLatest) {
        return "Draft SELECT ... ORDER BY DESC LIMIT 100 for selected object";
    }
    if matches!(action, Action::ObjectColumnDistribution) {
        return "Draft GROUP BY value distribution SQL for selected column";
    }
    if matches!(action, Action::ObjectColumnDistinct) {
        return "Draft SELECT DISTINCT SQL for selected column";
    }
    if matches!(action, Action::ObjectTableSize) {
        return "Draft table/relation storage size SQL for selected object";
    }
    if matches!(action, Action::ObjectTableStats) {
        return "Draft pg_stat_user_tables health query for selected relation";
    }
    if matches!(action, Action::ObjectIndexUsage) {
        return "Draft pg_stat_user_indexes usage query for selected relation";
    }
    if matches!(action, Action::ObjectColumnNullCheck) {
        return "Draft NULL coverage check query for selected column";
    }
    if matches!(action, Action::ObjectAnalyzeTemplate) {
        return "Draft ANALYZE VERBOSE statement for selected relation";
    }
    if matches!(action, Action::ObjectCollapseAll) {
        return "Collapse all expanded branches in Objects";
    }
    if matches!(action, Action::ClearObjectFilter) {
        return "Clear the active Objects tree filter";
    }
    if matches!(action, Action::ObjectColumnDuplicates) {
        return "Draft duplicate values query for selected column";
    }
    if matches!(action, Action::ObjectTableLocks) {
        return "Draft pg_locks active locks query for selected table";
    }
    if matches!(action, Action::ObjectTableConstraints) {
        return "Draft pg_constraint definitions query for selected table";
    }
    if matches!(action, Action::ObjectTableTriggers) {
        return "Draft pg_trigger definitions query for selected table or view";
    }
    if matches!(action, Action::ObjectTablePolicies) {
        return "Draft pg_policies RLS query for selected table";
    }
    if matches!(action, Action::ObjectTableGrants) {
        return "Draft pg_class ACL grants query for the selected relation";
    }
    if matches!(action, Action::ObjectTableIoStats) {
        return "Draft pg_statio_user_tables buffer hit ratio query for the selected relation";
    }
    if matches!(action, Action::ObjectTablePartitions) {
        return "Draft pg_inherits child partitions and bounds query for the selected table";
    }
    if matches!(action, Action::ObjectColumnStats) {
        return "Draft pg_stats planner statistics query for the selected column";
    }
    if matches!(action, Action::ObjectTableForeignKeys) {
        return "Draft outgoing and incoming foreign keys query for the selected table";
    }
    if matches!(action, Action::ObjectTableOptions) {
        return "Draft reloptions, persistence, replica identity, and tablespace query";
    }
    if matches!(action, Action::ObjectTableToast) {
        return "Draft TOAST table size and page/tuple breakdown query";
    }
    if matches!(action, Action::ObjectColumnMinMax) {
        return "Draft min, max, distinct, and non-NULL summary query for the selected column";
    }
    if matches!(action, Action::ObjectTableIndexes) {
        return "Draft index definitions and validity query for the selected relation";
    }
    if matches!(action, Action::ObjectTableVacuumStatus) {
        return "Draft vacuum, dead-tuple, and XID age query for the selected table";
    }
    if matches!(action, Action::ObjectTableColumns) {
        return "Draft catalog column metadata query for the selected relation";
    }
    if matches!(action, Action::ObjectColumnLengthStats) {
        return "Draft text length and empty-string query for the selected column";
    }
    if matches!(action, Action::ObjectTableRules) {
        return "Draft rewrite rules query for the selected relation";
    }
    if matches!(action, Action::ObjectTableSequences) {
        return "Draft owned and identity sequences query for the selected table";
    }
    if matches!(action, Action::ObjectTableDependencies) {
        return "Draft dependent objects query for the selected relation";
    }
    if matches!(action, Action::ObjectColumnPercentiles) {
        return "Draft discrete percentile distribution query for the selected column";
    }
    if matches!(action, Action::ObjectTablePublications) {
        return "Draft logical replication publications query for the selected table";
    }
    if matches!(action, Action::ObjectTableExtendedStats) {
        return "Draft extended planner statistics query for the selected relation";
    }
    if matches!(action, Action::ObjectTableIndexIo) {
        return "Draft per-index buffer I/O hit ratio query for the selected relation";
    }
    if matches!(action, Action::ObjectColumnWhitespaceCheck) {
        return "Draft leading/trailing whitespace and non-ASCII check for the selected column";
    }
    if matches!(action, Action::ObjectTableInheritance) {
        return "Draft parent and child table inheritance query for the selected table";
    }
    if matches!(action, Action::ObjectTableComments) {
        return "Draft relation and column comments query for the selected relation";
    }
    if matches!(action, Action::ObjectTableReferencingViews) {
        return "Draft referencing views and materialized views query for the selected relation";
    }
    if matches!(action, Action::ObjectColumnCaseConflicts) {
        return "Draft case-only collision check query for the selected column";
    }
    if matches!(action, Action::ObjectTableReplicaIdentity) {
        return "Draft replica identity, persistence, and RLS metadata query for the selected table";
    }
    if matches!(action, Action::ObjectTableColumnDefaults) {
        return "Draft column defaults, identity, and generated expression query for the selected relation";
    }
    if matches!(action, Action::ObjectTableBloatEstimate) {
        return "Draft heap bloat, dead-tuple percentage, and vacuum recency query for the selected relation";
    }
    if matches!(action, Action::ObjectColumnCardinality) {
        return "Draft distinct count, selectivity percentage, and duplicate-row audit query for the selected column";
    }
    if matches!(action, Action::ObjectTableAutovacuumThresholds) {
        return "Draft effective autovacuum and autoanalyze threshold query for the selected table";
    }
    if matches!(action, Action::ObjectTableUnusedIndexes) {
        return "Draft unused non-unique index audit query for the selected relation";
    }
    if matches!(action, Action::ObjectTableColumnGrants) {
        return "Draft column-level privilege grants query for the selected relation";
    }
    if matches!(action, Action::ObjectColumnPatternProfile) {
        return "Draft value shape pattern profile query for the selected column";
    }
    if matches!(action, Action::ObjectTableFreezeAge) {
        return "Draft XID and multixact freeze age audit query for the selected relation";
    }
    if matches!(action, Action::ObjectTableDuplicateIndexes) {
        return "Draft duplicate and prefix-redundant index audit query for the selected relation";
    }
    if matches!(action, Action::ObjectTableUnindexedFks) {
        return "Draft unindexed foreign key constraint audit query for the selected table";
    }
    if matches!(action, Action::ObjectColumnEmptyVsNull) {
        return "Draft NULL vs empty string vs whitespace breakdown query for the selected column";
    }
    if matches!(action, Action::ObjectTableInvalidIndexes) {
        return "Draft invalid, unready, and dead index audit query for the selected relation";
    }
    if matches!(action, Action::ObjectTableHotUpdates) {
        return "Draft HOT update ratio and fillfactor inspection query for the selected table";
    }
    if matches!(action, Action::ObjectTableColumnStorage) {
        return "Draft column TOAST storage, compression, and alignment query for the selected relation";
    }
    if matches!(action, Action::ObjectColumnNonAscii) {
        return "Draft non-ASCII and control-character audit query for the selected column";
    }
    if matches!(action, Action::ObjectTableNotValidConstraints) {
        return "Insert NOT VALID table constraints audit SQL";
    }
    if matches!(action, Action::ObjectTableDisabledTriggers) {
        return "Insert disabled or non-origin table triggers SQL";
    }
    if matches!(action, Action::ObjectTableSeqVsIdxScans) {
        return "Insert table sequential vs index scan ratio SQL";
    }
    if matches!(action, Action::ObjectColumnRareValues) {
        return "Insert rare column values audit SQL";
    }
    if matches!(action, Action::ObjectTableCheckConstraints) {
        return "Insert CHECK constraints audit SQL for selected table";
    }
    if matches!(action, Action::ObjectTableDmlActivity) {
        return "Insert insert/update/delete DML activity SQL for selected table";
    }
    if matches!(action, Action::ObjectTableColumnCollations) {
        return "Insert per-column collation metadata SQL for selected table";
    }
    if matches!(action, Action::ObjectColumnTopLengths) {
        return "Insert longest column values audit SQL";
    }
    if matches!(action, Action::ObjectTableExclusionConstraints) {
        return "Insert EXCLUDE constraints audit SQL for selected table";
    }
    if matches!(action, Action::ObjectTableGeneratedColumns) {
        return "Insert generated and identity columns audit SQL for selected table";
    }
    if matches!(action, Action::ObjectTablePartialIndexes) {
        return "Insert partial and expression indexes audit SQL for selected table";
    }
    if matches!(action, Action::ObjectColumnPrefixDistribution) {
        return "Insert 3-char prefix distribution audit SQL for selected column";
    }
    if matches!(action, Action::ObjectSelectSample) {
        return "Draft SELECT ... TABLESAMPLE SYSTEM (1) LIMIT 100 for selected table (small tables can return no rows)";
    }
    if matches!(action, Action::ObjectColumnIndexes) {
        return "Insert indexes-using-this-column audit SQL for selected column";
    }
    if matches!(action, Action::ObjectTableVisibilityMap) {
        return "Insert visibility map and page estimate SQL for selected table (as of last VACUUM, ANALYZE or DDL)";
    }
    if matches!(action, Action::ObjectColumnTimeBuckets) {
        return "Insert rows-per-day buckets SQL for selected date or timestamp column (reads the whole table)";
    }
    if matches!(action, Action::ObjectVacuumTemplate) {
        return "Draft VACUUM (VERBOSE, ANALYZE) statement for selected table";
    }
    if matches!(action, Action::ObjectCreateIndexTemplate) {
        return "Draft CREATE INDEX template for selected column";
    }
    if matches!(action, Action::ObjectCountRows) {
        return "Insert SELECT count(*) for selected object";
    }
    if matches!(action, Action::ObjectInsertTemplate) {
        return "Insert INSERT INTO ... VALUES template for selected table";
    }
    if matches!(action, Action::ObjectUpdateTemplate) {
        return "Draft UPDATE ... SET ... WHERE template for selected table";
    }
    if matches!(action, Action::ObjectDeleteTemplate) {
        return "Draft DELETE FROM ... WHERE template for selected table";
    }
    if matches!(action, Action::ObjectColumnList) {
        return "Insert quoted column list for selected object";
    }
    if matches!(action, Action::ObjectInsertQualifiedName) {
        return "Insert qualified object name at editor caret";
    }
    if matches!(action, Action::ObjectCopyQualifiedName) {
        return "Copy qualified object name via OSC 52 review";
    }
    Keymap::new()
        .bindings
        .iter()
        .find(|binding| &binding.action == action)
        .map_or_else(
            || {
                CHORDS
                    .iter()
                    .find(|(_, chord, _)| chord == action)
                    .map_or("configured binding", |(_, _, description)| *description)
            },
            |binding| binding.description,
        )
}

fn binding(
    code: KeyCode,
    modifiers: KeyModifiers,
    action: Action,
    description: &'static str,
    is_hint: bool,
) -> Binding {
    Binding {
        code,
        modifiers,
        action,
        description,
        is_hint,
        after_chord: false,
    }
}

const fn short_label(action: &Action) -> &'static str {
    // Exhaustive, so a new action stops the build here. When it does: add it to
    // `Action::all()` as well, or the test that asks whether every action can be
    // reached will not be asking about the new one.
    match action {
        Action::ToggleSidebar => "Objects",
        Action::OpenPalette => "Palette",
        Action::OpenResultControls => "Grid controls",
        Action::NarrowColumn => "Narrow column",
        Action::WidenColumn => "Widen column",
        Action::BeginPrefix => "Chord",
        Action::StartFilter => "Filter",
        Action::ReloadObjects => "Reload",
        Action::Complete => "Complete",
        Action::Activate => "Open",
        Action::ToggleExpandedRow => "Expand row",
        Action::ToggleInspector => "Inspect",
        Action::RunBuffer => "Run",
        Action::RunStatement => "Run statement",
        Action::ExplainPlan => "Plan",
        Action::AnalyzePlan => "Analyze plan",
        Action::PlanJumpHotspot => "Plan hotspot",
        Action::PlanJumpEstimateMismatch => "Plan mismatch",
        Action::PlanJumpSeqScan => "Plan seq scan",
        Action::PlanJumpNestedLoop => "Plan nested loop",
        Action::PlanJumpIndexScan => "Plan index scan",
        Action::PlanJumpParallel => "Plan parallel",
        Action::PlanJumpSort => "Next sort",
        Action::PlanJumpHash => "Next hash",
        Action::PlanJumpBufferRead => "Next buffer read",
        Action::PlanJumpCte => "Next CTE",
        Action::PlanJumpBitmapScan => "Next bitmap",
        Action::PlanJumpAggregate => "Next agg",
        Action::PlanJumpMergeJoin => "Next merge",
        Action::PlanJumpMaterialize => "Next mat",
        Action::PlanJumpAppend => "Next append",
        Action::PlanJumpLimit => "Next limit",
        Action::PlanJumpModifyTable => "Next DML node",
        Action::PlanJumpFunctionScan => "Next func scan",
        Action::PlanJumpTidScan => "Next TID scan",
        Action::PlanJumpWindow => "Next window",
        Action::PlanJumpMultiLoop => "Next multi-loop",
        Action::PlanJumpSubqueryScan => "Next subquery",
        Action::PlanJumpSetOp => "Next set op",
        Action::PlanJumpLockRows => "Next lock rows",
        Action::PlanJumpValuesScan => "Values Scan",
        Action::PlanJumpUnique => "Unique node",
        Action::PlanJumpResult => "Result node",
        Action::PlanJumpProjectSet => "ProjectSet",
        Action::PlanJumpRecursiveUnion => "Recursive Union",
        Action::PlanJumpWorkTableScan => "WorkTable Scan",
        Action::PlanJumpSampleScan => "Next sample scan",
        Action::PlanJumpTableFunction => "Next table func",
        Action::PlanJumpGroup => "Next group",
        Action::PlanJumpMemoize => "Next memoize",
        Action::PlanJumpIncrementalSort => "Next inc sort",
        Action::PlanJumpSubplan => "Next subplan",
        Action::PlanJumpIndexOnlyScan => "Next index-only",
        Action::PlanJumpGather => "Next gather",
        Action::PlanJumpMergeAppend => "Next merge app",
        Action::PlanJumpAntiJoin => "Next anti join",
        Action::PlanJumpSemiJoin => "Next semi join",
        Action::PlanJumpOuterJoin => "Next outer join",
        Action::PlanJumpHeapFetches => "Next heap fetches",
        Action::PlanJumpLossyBitmap => "Next lossy bitmap",
        Action::PlanJumpWorkerShortfall => "Next worker shortfall",
        Action::PlanJumpNeverExecuted => "Next never executed",
        Action::PlanJumpDiskSpill => "Plan disk spill",
        Action::PlanJumpFilterDiscard => "Plan filter",
        Action::PlanExpandAll => "Expand plan",
        Action::PlanCollapseAll => "Collapse plan",
        Action::CopyPlanSummary => "Copy plan",
        Action::CopyPlanNode => "Copy plan node",
        Action::CopyPlanMarkdown => "Copy plan MD",
        Action::CopyPlanJson => "Copy plan JSON",
        Action::CopyPlanCsv => "Copy plan CSV",
        Action::CopyPlanTsv => "Copy plan TSV",
        Action::CopyPlanYaml => "Copy plan YAML",
        Action::CopyPlanNdjson => "Copy plan NDJSON",
        Action::CopyPlanMermaid => "Copy plan Mermaid",
        Action::CopyPlanDot => "Copy plan DOT",
        Action::CopyPlanToml => "Copy plan TOML",
        Action::CopyPlanXml => "Copy plan XML",
        Action::CopyPlanHtml => "Copy plan HTML",
        Action::CopyPlanAscii => "Copy plan ASCII",
        Action::CopyPlanTree => "Copy plan tree",
        Action::CopyValue => "Copy",
        Action::GenerateCellUpdate => "Update",
        Action::RefreshResult => "Refresh",
        Action::FormatBuffer => "Format",
        Action::SwitchTheme => "Theme",
        Action::OpenSetup => "Preferences",
        Action::OpenConnectionPicker => "Connections",
        Action::Cancel => "Cancel",
        Action::Quit => "Quit",
        Action::ToggleHelp => "Help",
        Action::FocusNext => "Focus",
        Action::ShrinkPane => "Shrink pane",
        Action::GrowPane => "Grow pane",
        Action::ZoomPane => "Zoom/restore",
        Action::Dismiss => "Dismiss",
        Action::ToggleErrorDetail => "Detail",
        Action::Move(_) => "Move",
        Action::Insert(_) => "Type",
        Action::Backspace | Action::DeleteForward | Action::DeleteWordLeft => "Delete",
        Action::MoveWord(_)
        | Action::MoveLineStart
        | Action::MoveLineEnd
        | Action::MoveBufferStart
        | Action::MoveBufferEnd
        | Action::MovePage(_) => "Move",
        Action::Undo => "Undo",
        Action::OpenHistory => "History",
        Action::ShowDefinition => "Definition",
        Action::ShowDependencies => "Dependencies",
        Action::SaveQuery => "Save",
        Action::ExportRows => "Write",
        Action::OpenQuery => "Open",
        Action::PreparePsqlCommand => "Prepare psql command",
        Action::EditPsqlArguments => "Edit psql arguments",
        Action::RemovePsqlCommand => "Remove psql command",
        Action::RemoveSavedQuery => "Remove saved query",
        Action::ToggleHistoryRecording => "Private",
        Action::Redo => "Redo",
        Action::SchemaDiagram => "ER diagram",
        Action::ServerActivity => "Activity",
        Action::SecurityAudit => "Security audit",
        Action::SchemaDiff => "Schema diff",
        Action::ImportData => "Import data",
        Action::RoutineRunner => "Routine runner",
        Action::MaintenanceOps => "Maintenance ops",
        Action::QueryPerformance => "Query performance",
        Action::IndexAdvisor => "Index advisor",
        Action::WalObservability => "WAL stats",
        Action::ConnectionPool => "Connection pool",
        Action::DataMasking => "Data masking",
        Action::DataSync => "Data sync",
        Action::SyntheticSeed => "Synthetic seed",
        Action::NewEditorBuffer => "New buffer",
        Action::CloseEditorBuffer => "Close buffer",
        Action::NextEditorBuffer => "Next buffer",
        Action::PrevEditorBuffer => "Previous buffer",
        Action::ToggleEditorSplit => "Toggle split",
        Action::TogglePinEditorBuffer => "Pin buffer",
        Action::RenameEditorBuffer => "Rename buffer",
        Action::SnippetLibrary => "Snippet library",
        Action::RestoreSession => "Restore",
        Action::DiscardRecovery => "Discard",
        Action::LintBuffer => "Lint",
        Action::LogicalReplication => "Replication",
        Action::ClusterConfig => "Cluster",
        Action::StopWatch => "Stop watch",
        Action::DataBrowser => "Data browser",
        Action::PlanDiff => "Plan diff",
        Action::ResultAnalytics => "Analytics",
        Action::QueryBench => "Bench",
        Action::SchemaSnapshot => "Snapshot",
        Action::SqlRunbook => "Runbook",
        Action::PinResultSnapshot => "Pin result",
        Action::CompareResultSnapshot => "Compare result",
        Action::FindInBuffer => "Find",
        Action::ReplaceInBuffer => "Replace",
        Action::FindNextMatch => "Find next",
        Action::FindPrevMatch => "Find prev",
        Action::FindToggleCase => "Match case",
        Action::FindReplaceCurrent => "Replace one",
        Action::FindReplaceAll => "Replace all",
        Action::ToggleLineComment => "Comment",
        Action::DuplicateLine => "Duplicate line",
        Action::MoveLineUp => "Move line up",
        Action::MoveLineDown => "Move line down",
        Action::JumpToLine => "Jump to line",
        Action::SwitchEditorBuffer => "Switch buffer",
        Action::DuplicateEditorBuffer => "Duplicate buffer",
        Action::CloseOtherEditorBuffers => "Close others",
        Action::NextStatement => "Next stmt",
        Action::PrevStatement => "Prev stmt",
        Action::DeleteLine => "Delete line",
        Action::StatementOutline => "Outline",
        Action::FormatStatement => "Format stmt",
        Action::ToggleStatementComment => "Comment stmt",
        Action::WrapStatementInCte => "Wrap CTE",
        Action::WrapStatementInCount => "Wrap count(*)",
        Action::ToggleStatementLimit => "Toggle LIMIT",
        Action::ToggleStatementExplain => "Toggle EXPLAIN",
        Action::ToggleStatementDistinct => "Toggle DISTINCT",
        Action::ToggleStatementReturning => "Toggle RETURNING",
        Action::WrapStatementInSubquery => "Wrap subquery",
        Action::WrapStatementInTempTable => "Wrap temp tbl",
        Action::WrapStatementInJsonAgg => "Wrap JSONB agg",
        Action::WrapStatementInDoBlock => "Wrap DO block",
        Action::WrapStatementInExists => "Wrap EXISTS",
        Action::WrapStatementInTempView => "Wrap temp view",
        Action::WrapStatementInMaterializedCte => "Wrap mat CTE",
        Action::ToggleStatementForUpdate => "Toggle lock",
        Action::WrapStatementInNotMaterializedCte => "Wrap inlined CTE",
        Action::WrapStatementInRowNumber => "Wrap row_number",
        Action::WrapStatementInPrepare => "Wrap PREPARE",
        Action::ToggleStatementOnConflictDoNothing => "Toggle conflict",
        Action::WrapStatementInNotExists => "Wrap NOT EXISTS",
        Action::WrapStatementInJsonPretty => "Wrap pretty JSON",
        Action::WrapStatementInExplainJson => "Wrap EXPLAIN JSON",
        Action::ToggleStatementFetchFirst => "Toggle FETCH",
        Action::WrapStatementInExplainAnalyzeBuffers => "EXPLAIN ANALYZE",
        Action::WrapStatementInRowJson => "Wrap row JSON",
        Action::WrapStatementInDistinctCount => "Distinct count",
        Action::ToggleStatementOffset => "Toggle OFFSET",
        Action::WrapStatementInExplainAnalyzeJson => "EXPLAIN JSON+",
        Action::WrapStatementInResultChecksum => "Result MD5",
        Action::WrapStatementInDeclareCursor => "Declare cursor",
        Action::ToggleStatementForShare => "Toggle FOR SHARE",
        Action::WrapStatementInExplainVerboseSettings => "EXPLAIN VERBOSE",
        Action::WrapStatementInDuplicateRows => "Duplicate rows",
        Action::WrapStatementInTempTableDrop => "Temp table drop",
        Action::ToggleStatementForNoKeyUpdate => "Toggle NO KEY UPD",
        Action::WrapStatementInExplainAnalyzeVerbose => "EXPLAIN FULL",
        Action::WrapStatementInSampleRows => "Sample rows",
        Action::WrapStatementInDistinctRows => "Distinct rows",
        Action::ToggleStatementForKeyShare => "Toggle KEY SHARE",
        Action::WrapStatementInExplainCostsOff => "EXPLAIN COSTS OFF",
        Action::WrapStatementInExplainWal => "EXPLAIN WAL",
        Action::WrapStatementInFirstRow => "First row",
        Action::ToggleStatementUnionAll => "UNION ALL",
        Action::WrapStatementInExplainYaml => "EXPLAIN YAML",
        Action::WrapStatementInExplainNoTiming => "EXPLAIN no timing",
        Action::WrapStatementInExplainXml => "EXPLAIN XML",
        Action::ToggleStatementNowait => "NOWAIT",
        Action::WrapStatementInExplainSummary => "EXPLAIN SUMMARY",
        Action::WrapStatementInExplainSettings => "EXPLAIN SETTINGS",
        Action::WrapStatementInExplainVerbose => "EXPLAIN VERBOSE",
        Action::ToggleStatementSkipLocked => "SKIP LOCKED",
        Action::WrapStatementInExplainBuffers => "EXPLAIN BUFFERS",
        Action::WrapStatementInColumnNulls => "Column NULLs",
        Action::ToggleStatementIntersectAll => "INTERSECT ALL",
        Action::ToggleStatementExceptAll => "EXCEPT ALL",
        Action::ToggleStatementConcurrently => "CONCURRENTLY",
        Action::ToggleStatementNotValid => "NOT VALID",
        Action::ToggleStatementIfExists => "IF EXISTS",
        Action::ToggleStatementIfNotExists => "IF NOT EXISTS",
        Action::WrapStatementInTransaction => "Wrap in tx",
        Action::DeleteStatement => "Delete stmt",
        Action::StripStatementComments => "Strip comments",
        Action::MinifyStatement => "Minify stmt",
        Action::UppercaseStatementKeywords => "UPPER keywords",
        Action::LowercaseStatementKeywords => "lower keywords",
        Action::DuplicateStatement => "Dup stmt",
        Action::CopyStatementSql => "Copy stmt",
        Action::ToggleColumnStats => "Column stats",
        Action::JumpToResultColumn => "Jump to column",
        Action::JumpToResultRow => "Jump to row",
        Action::SortResultColumn => "Sort column",
        Action::ToggleFreezeFirstColumn => "Freeze column",
        Action::ResetResultView => "Reset grid view",
        Action::HideResultColumn => "Hide column",
        Action::ShowAllResultColumns => "Show all cols",
        Action::InsertResultColumnName => "Paste col name",
        Action::InsertVisibleColumnList => "Paste col list",
        Action::InsertCellWhereClause => "Insert WHERE",
        Action::InsertCellNotEqualClause => "Insert WHERE <>",
        Action::InsertCellIlikeClause => "ILIKE WHERE",
        Action::InsertCellNotIlikeClause => "NOT ILIKE",
        Action::InsertCellIsNotDistinctClause => "IS NOT DISTINCT",
        Action::InsertCellIsDistinctClause => "IS DISTINCT",
        Action::InsertCellGteClause => "Insert >=",
        Action::InsertCellLteClause => "Insert <=",
        Action::InsertCellGtClause => "Insert >",
        Action::InsertCellLtClause => "Insert <",
        Action::InsertCellLikeClause => "Insert LIKE",
        Action::InsertCellNotLikeClause => "Insert NOT LIKE",
        Action::InsertCellPrefixClause => "Cell prefix SQL",
        Action::InsertCellSuffixClause => "Cell suffix SQL",
        Action::InsertCellIprefixClause => "Cell iprefix SQL",
        Action::InsertCellIsuffixClause => "Cell isuffix SQL",
        Action::InsertRowWhereClause => "Row WHERE",
        Action::InsertRowJsonbLiteral => "Row JSONB",
        Action::CopyTableAsNdjson => "Table NDJSON",
        Action::CopyTableAsInsertSql => "Table INSERT",
        Action::InsertColumnArrayLiteral => "Column ARRAY",
        Action::InsertColumnAnyClause => "Column = ANY",
        Action::InsertColumnNotAnyClause => "Column <> ALL",
        Action::InsertColumnUnnestCte => "Unnest CTE",
        Action::InsertColumnValuesCte => "Col VALUES CTE",
        Action::InsertColumnBetweenClause => "Col BETWEEN",
        Action::InsertColumnNotBetweenClause => "Col NOT BETWEEN",
        Action::InsertColumnNotInList => "Column NOT IN",
        Action::CopyTableValuesCte => "Copy VALUES CTE",
        Action::CopyRowAsYaml => "Copy row YAML",
        Action::CopyRowHtml => "Row HTML",
        Action::CopyRowToml => "Row TOML",
        Action::CopyRowXml => "Copy row XML",
        Action::CopyRowSqlValues => "Copy row VALUES",
        Action::CopyRowAscii => "Copy row ASCII",
        Action::CopyRowPsqlExpanded => "Copy row \\x",
        Action::CopyRowCopyStdin => "Row COPY SQL",
        Action::CopyTableAsYaml => "Copy table YAML",
        Action::CopyTableColumnarJson => "Columnar JSON",
        Action::CopyTableHtml => "Table HTML",
        Action::CopyTableSqlValues => "Table VALUES",
        Action::CopyTableToml => "Table TOML",
        Action::CopyTableXml => "Copy table XML",
        Action::CopyTableAscii => "Copy table ASCII",
        Action::CopyTablePsql => "Copy table psql",
        Action::CopyTablePsqlExpanded => "Copy table \\x",
        Action::CopyTableCopyStdin => "Table COPY SQL",
        Action::CopyTableUpsertSql => "Table UPSERT SQL",
        Action::CopyTableTypedValuesCte => "Typed VALUES CTE",
        Action::CopyTableCreateTableSql => "CREATE TABLE SQL",
        Action::CopyColumnJsonArray => "Copy col JSON",
        Action::CopyColumnSqlLiterals => "Copy literals",
        Action::CopyColumnMarkdownList => "Col MD list",
        Action::InsertRowUpdateSql => "Row UPDATE",
        Action::InsertRowDeleteSql => "Row DELETE",
        Action::InsertRowUpsertSql => "Row UPSERT",
        Action::InsertFilterWhereClause => "Filter WHERE",
        Action::InsertResultOrderBy => "Sort ORDER BY",
        Action::InsertCellSqlLiteral => "Paste literal",
        Action::InsertColumnInList => "Insert IN list",
        Action::CopyColumnInList => "Copy IN list",
        Action::CopyRowAsJson => "Copy row JSON",
        Action::InsertRowSql => "Insert row SQL",
        Action::CopyRowAsCsv => "Copy row CSV",
        Action::CopyRowAsTsv => "Row TSV",
        Action::CopyRowAsMarkdown => "Copy row Markdown",
        Action::CopyTableAsMarkdown => "Copy table Markdown",
        Action::CopyTableAsCsv => "Copy table CSV",
        Action::CopyTableAsJson => "Copy table JSON",
        Action::CopyTableAsTsv => "Table TSV",
        Action::CopyColumnValues => "Copy col values",
        Action::CopyColumnDistinctValues => "Copy distinct",
        Action::CopyColumnStats => "Copy col stats",
        Action::InsertValuesCte => "VALUES CTE",
        Action::SetSearchPath => "Search path",
        Action::SetStatementTimeout => "Statement timeout",
        Action::SetLockTimeout => "Lock timeout",
        Action::SetIdleInTxTimeout => "Idle-tx timeout",
        Action::SetSessionTimezone => "Session TimeZone",
        Action::SetApplicationName => "App name",
        Action::SetSessionRole => "Session role",
        Action::SetWorkMem => "work_mem",
        Action::SetSessionJit => "Session JIT",
        Action::SetEnableSeqscan => "Seq scan",
        Action::SetEnableIndexscan => "Index scan",
        Action::SetEnableIndexonlyscan => "Index-only scan",
        Action::SetEnableBitmapscan => "Bitmap scan",
        Action::SetEnableSort => "Sort",
        Action::SetEnableHashagg => "Hash agg",
        Action::SetEnableHashjoin => "Hash join",
        Action::SetEnableNestloop => "Nested loop",
        Action::SetEnableMergejoin => "Merge join",
        Action::SetEnableMaterial => "Materialize",
        Action::SetEnableMemoize => "Memoize",
        Action::SetEnableIncrementalSort => "Incr sort",
        Action::SetEnableGathermerge => "Gather merge",
        Action::SetEnableParallelHash => "Parallel hash",
        Action::SetEnablePartitionPruning => "Part pruning",
        Action::SetParallelWorkers => "Parallel workers",
        Action::SetJoinCollapseLimit => "Join collapse",
        Action::SetFromCollapseLimit => "From collapse",
        Action::SetEnableParallelAppend => "Parallel append",
        Action::SetEnablePartitionwiseJoin => "Partwise join",
        Action::SetEnablePartitionwiseAggregate => "Partwise agg",
        Action::SetGeqoThreshold => "GEQO threshold",
        Action::SetEnableTidscan => "TID scan",
        Action::SetEnableAsyncAppend => "Async append",
        Action::SetGeqo => "Session GEQO",
        Action::SetDefaultStatisticsTarget => "Stats target",
        Action::SetSeqPageCost => "Seq page cost",
        Action::SetRandomPageCost => "Random page cost",
        Action::SetMaintenanceWorkMem => "Maint work_mem",
        Action::SetEffectiveCacheSize => "Effective cache",
        Action::SetPlanCacheMode => "Plan cache mode",
        Action::SetConstraintExclusion => "Constraint excl",
        Action::SetParallelLeaderParticipation => "Parallel leader",
        Action::SetHashMemMultiplier => "Hash mem mult",
        Action::SetCpuTupleCost => "CPU tuple cost",
        Action::SetParallelSetupCost => "Par setup cost",
        Action::SetParallelTupleCost => "Par tuple cost",
        Action::SetJitAboveCost => "JIT above cost",
        Action::SetCpuIndexTupleCost => "CPU idx cost",
        Action::SetCpuOperatorCost => "CPU op cost",
        Action::SetJitInlineAboveCost => "JIT inline",
        Action::SetJitOptimizeAboveCost => "JIT optimize",
        Action::SetMinParallelTableScanSize => "Min par table",
        Action::SetMinParallelIndexScanSize => "Min par index",
        Action::SetCursorTupleFraction => "Cursor fraction",
        Action::SetGeqoEffort => "GEQO effort",
        Action::SetJitExpressions => "JIT exprs",
        Action::SetJitTupleDeforming => "JIT deform",
        Action::SetGeqoSelectionBias => "GEQO bias",
        Action::SetGeqoSeed => "GEQO seed",
        Action::SetSynchronousCommit => "Sync commit",
        Action::SetByteaOutput => "Bytea output",
        Action::SetIntervalStyle => "Interval style",
        Action::SetExtraFloatDigits => "Float digits",
        Action::SetClientMinMessages => "Client msgs",
        Action::SetQuoteAllIdentifiers => "Quote idents",
        Action::SetCheckFunctionBodies => "Check fn bodies",
        Action::SetRowSecurity => "Row security",
        Action::SetDatestyleOrder => "Date style",
        Action::SetParallelMaintenanceWorkers => "Par maint workers",
        Action::SetEffectiveIoConcurrency => "IO concurrency",
        Action::SetVacuumCostDelay => "Vacuum delay",
        Action::ToggleReadOnly => "Read-only mode",
        Action::SetSessionIsolation => "Session isolation",
        Action::BeginTransaction => "Begin tx",
        Action::BeginTransactionWithIsolation => "Begin isolation tx",
        Action::CommitTransaction => "Commit tx",
        Action::RollbackTransaction => "Rollback tx",
        Action::CreateSavepoint => "Savepoint",
        Action::RollbackToSavepoint => "Rollback sp",
        Action::ReleaseSavepoint => "Release sp",
        Action::FilterBySelectedCell => "Filter by cell",
        Action::ExcludeBySelectedCell => "Exclude cell",
        Action::FilterColumnNull => "Filter NULL",
        Action::FilterColumnNotNull => "Filter NOT NULL",
        Action::ClearResultFilter => "Clear filter",
        Action::ObjectSelectPreview => "Select preview",
        Action::ObjectSelectLatest => "Latest rows",
        Action::ObjectColumnDistribution => "Value counts",
        Action::ObjectColumnDistinct => "Distinct vals",
        Action::ObjectTableSize => "Relation size",
        Action::ObjectTableStats => "Table stats",
        Action::ObjectIndexUsage => "Index usage",
        Action::ObjectColumnNullCheck => "NULL check",
        Action::ObjectAnalyzeTemplate => "Analyze SQL",
        Action::ObjectCollapseAll => "Collapse tree",
        Action::ClearObjectFilter => "Clear tree filter",
        Action::ObjectColumnDuplicates => "Duplicate vals",
        Action::ObjectTableLocks => "Table locks",
        Action::ObjectTableConstraints => "Constraints",
        Action::ObjectTableTriggers => "Triggers",
        Action::ObjectTablePolicies => "RLS policies",
        Action::ObjectTableGrants => "Grants",
        Action::ObjectTableIoStats => "I/O stats",
        Action::ObjectTablePartitions => "Partitions",
        Action::ObjectColumnStats => "Col stats",
        Action::ObjectTableForeignKeys => "Foreign keys",
        Action::ObjectTableOptions => "Table options",
        Action::ObjectTableToast => "TOAST size",
        Action::ObjectColumnMinMax => "Col min/max",
        Action::ObjectTableIndexes => "Table indexes",
        Action::ObjectTableVacuumStatus => "Vacuum status",
        Action::ObjectTableColumns => "Table columns",
        Action::ObjectColumnLengthStats => "Col lengths",
        Action::ObjectTableRules => "Table rules",
        Action::ObjectTableSequences => "Table seqs",
        Action::ObjectTableDependencies => "Table deps",
        Action::ObjectColumnPercentiles => "Col percentiles",
        Action::ObjectTablePublications => "Table pubs",
        Action::ObjectTableExtendedStats => "Ext stats",
        Action::ObjectTableIndexIo => "Index I/O",
        Action::ObjectColumnWhitespaceCheck => "Col whitespace",
        Action::ObjectTableInheritance => "Table inherits",
        Action::ObjectTableComments => "Table comments",
        Action::ObjectTableReferencingViews => "Ref views",
        Action::ObjectColumnCaseConflicts => "Col case clash",
        Action::ObjectTableReplicaIdentity => "Replica identity",
        Action::ObjectTableColumnDefaults => "Col defaults",
        Action::ObjectTableBloatEstimate => "Table bloat",
        Action::ObjectColumnCardinality => "Col cardinality",
        Action::ObjectTableAutovacuumThresholds => "Autovacuum thr",
        Action::ObjectTableUnusedIndexes => "Unused indexes",
        Action::ObjectTableColumnGrants => "Col grants",
        Action::ObjectColumnPatternProfile => "Col patterns",
        Action::ObjectTableFreezeAge => "Freeze age",
        Action::ObjectTableDuplicateIndexes => "Dup indexes",
        Action::ObjectTableUnindexedFks => "Unindexed FKs",
        Action::ObjectColumnEmptyVsNull => "Empty vs NULL",
        Action::ObjectTableInvalidIndexes => "Invalid indexes",
        Action::ObjectTableHotUpdates => "HOT updates",
        Action::ObjectTableColumnStorage => "Column storage",
        Action::ObjectColumnNonAscii => "Non-ASCII check",
        Action::ObjectTableNotValidConstraints => "Not-valid checks",
        Action::ObjectTableDisabledTriggers => "Disabled triggers",
        Action::ObjectTableSeqVsIdxScans => "Seq vs idx scans",
        Action::ObjectColumnRareValues => "Rare values",
        Action::ObjectTableCheckConstraints => "Check constraints",
        Action::ObjectTableDmlActivity => "DML activity",
        Action::ObjectTableColumnCollations => "Column collations",
        Action::ObjectColumnTopLengths => "Top value lengths",
        Action::ObjectTableExclusionConstraints => "Exclusion constraints",
        Action::ObjectTableGeneratedColumns => "Generated columns",
        Action::ObjectTablePartialIndexes => "Partial indexes",
        Action::ObjectColumnPrefixDistribution => "Prefix buckets",
        Action::ObjectSelectSample => "Sample rows",
        Action::ObjectColumnIndexes => "Column indexes",
        Action::ObjectTableVisibilityMap => "Visibility map",
        Action::ObjectColumnTimeBuckets => "Day buckets",
        Action::ObjectVacuumTemplate => "Vacuum SQL",
        Action::ObjectCreateIndexTemplate => "Create index",
        Action::ObjectCountRows => "Count rows SQL",
        Action::ObjectInsertTemplate => "Insert template",
        Action::ObjectUpdateTemplate => "Update template",
        Action::ObjectDeleteTemplate => "Delete template",
        Action::ObjectColumnList => "Column list",
        Action::ObjectInsertQualifiedName => "Insert name",
        Action::ObjectCopyQualifiedName => "Copy name",
    }
}

#[cfg(test)]
mod tests;
