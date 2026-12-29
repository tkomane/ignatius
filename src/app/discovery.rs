//! Derived guidance for the interactive workbench.
//!
//! Discovery is deliberately a view of the application, not another state
//! machine. The current model and the active keymap are the only facts it uses;
//! opening a hint rail or palette cannot perform work by itself.

use crate::app::message::{Action, Direction};
use crate::app::model::{ConnectionState, Focus, Model};
use crate::app::palette::Purpose;
use crate::query::classify::{Impact, classify};
use crate::query::object_sql::{self, ObjectSqlError};
use crate::query::result::TransactionState;
use crate::query::statements;

/// The maximum number of actions the footer may teach at once.
pub const MAX_CONTEXTUAL_HINTS: usize = crate::app::model::SPACING_TABLE[0].footer_hint_cap;

/// A binding copied from the active keymap into the application boundary.
///
/// The application does not need terminal event types to build palette entries,
/// but it does need the exact key the runtime will resolve. Keeping this small
/// snapshot avoids duplicating defaults in the palette and keeps the app layer
/// independent of crossterm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyBindingSnapshot {
    /// The action the key invokes.
    pub action: Action,
    /// The human-readable active key.
    pub key: String,
    /// The user-facing description of the action.
    pub description: String,
    /// Whether a working chord takes precedence over this alias in hints.
    pub after_chord: bool,
}

/// A chord continuation copied from the active keymap boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyChordSnapshot {
    /// The second key of the chord.
    pub key: char,
    /// The action the chord invokes.
    pub action: Action,
    /// The user-facing description of the action.
    pub description: String,
}

/// The active keys used by discovery surfaces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeymapSnapshot {
    /// Direct bindings in the order the keymap prefers them.
    pub bindings: Vec<KeyBindingSnapshot>,
    /// Chord continuations supported by the runtime.
    pub chords: Vec<KeyChordSnapshot>,
    /// The active first key of a chord, when one is available.
    pub prefix: Option<String>,
}

impl KeymapSnapshot {
    /// Whether the snapshot has not been attached to an interactive model yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty() && self.chords.is_empty()
    }
}

/// Connection wording used by discovery decisions and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionPosture {
    /// No connection attempt is active.
    Disconnected,
    /// A connection attempt is in flight.
    Connecting,
    /// Statements can be sent.
    Connected,
    /// A previously usable connection dropped.
    Lost,
    /// The latest connection attempt failed.
    Failed,
}

impl ConnectionPosture {
    /// Plain-language state text.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Not connected",
            Self::Connecting => "Connecting",
            Self::Connected => "Connected",
            Self::Lost => "Connection lost",
            Self::Failed => "Connection failed",
        }
    }
}

/// State of the result surface from a discovery perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultPosture {
    /// No completed result set is retained.
    None,
    /// A query is still running or cancellation is not confirmed.
    Running,
    /// The essential description was not retained; this is not an empty answer.
    Unavailable,
    /// A completed result set has no retained rows.
    NoRows,
    /// A completed result set has rows and the current filter admits some.
    Rows,
    /// The filter excludes every retained row.
    FilteredEmpty,
    /// The transaction must be rolled back before another query can run.
    FailedTransaction,
}

/// State of the object tree from a discovery perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectPosture {
    /// The sidebar is hidden.
    Hidden,
    /// The first catalogue read is still in flight.
    Loading,
    /// The tree reported an error.
    Failed,
    /// No object rows are available.
    Empty,
    /// A filter is active but admits no rows.
    FilteredEmpty,
    /// At least one object-tree row is visible.
    Populated,
}

/// State of session history relevant to command discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryPosture {
    /// History is disabled in configuration.
    Disabled,
    /// History is configured but paused for this session.
    Paused,
    /// History is enabled but has no entries yet.
    Empty,
    /// At least one statement is available.
    Available,
}

/// The facts that determine useful discovery copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoveryContext {
    /// The pane receiving the next key.
    pub focus: Focus,
    /// The current connection posture.
    pub connection: ConnectionPosture,
    /// Whether the editor contains non-whitespace SQL.
    pub editor_has_text: bool,
    /// The current query/result posture.
    pub result: ResultPosture,
    /// The current object-tree posture.
    pub objects: ObjectPosture,
    /// The current history posture.
    pub history: HistoryPosture,
    /// Whether schema completion can be requested from the editor.
    pub completion_enabled: bool,
    /// Whether an object is selected for definition/dependency actions.
    pub has_selected_object: bool,
}

/// Derives the current discovery context without changing the model.
#[must_use]
pub fn context(model: &Model) -> DiscoveryContext {
    DiscoveryContext {
        focus: model.focus,
        connection: connection_posture(&model.connection),
        editor_has_text: !model.editor.text().trim().is_empty(),
        result: result_posture(model),
        objects: object_posture(model),
        history: history_posture(model),
        completion_enabled: model.completion.enabled,
        has_selected_object: has_selected_object(model),
    }
}

/// Returns the action candidates for the contextual footer, ordered by use.
///
/// Availability is checked after ordering so the bounded rail cannot become a
/// list of labels for actions that would silently do nothing.
#[must_use]
pub fn hint_actions(model: &Model) -> Vec<Action> {
    hint_actions_for(model, &model.presentation)
}

/// Uses the rendering presentation, including an explicit test override.
///
/// While an overlay owns input this is empty: every workbench action would be
/// swallowed by the overlay, and [`overlay_hint_actions`] says what the
/// overlay's own keys do instead.
#[must_use]
pub fn hint_actions_for(
    model: &Model,
    presentation: &crate::app::model::Presentation,
) -> Vec<Action> {
    if overlay_hint_actions(model).is_some() {
        return Vec::new();
    }
    let ctx = context(model);
    let mut candidates = match ctx.focus {
        Focus::Editor if model.phase.is_busy() => vec![
            Action::Cancel,
            Action::FormatBuffer,
            Action::FocusNext,
            Action::OpenPalette,
            Action::Quit,
        ],
        Focus::Editor if ctx.connection == ConnectionPosture::Connected && ctx.editor_has_text => {
            vec![
                Action::FormatBuffer,
                Action::RunBuffer,
                Action::ExplainPlan,
                Action::Complete,
                Action::OpenPalette,
            ]
        }
        Focus::Editor if ctx.connection == ConnectionPosture::Connected => vec![
            Action::Complete,
            Action::FocusNext,
            Action::OpenPalette,
            Action::ToggleHelp,
            Action::Quit,
        ],
        Focus::Editor => vec![
            Action::RunBuffer,
            Action::OpenConnectionPicker,
            Action::FormatBuffer,
            Action::FocusNext,
            Action::OpenPalette,
            Action::ToggleHelp,
            Action::Quit,
        ],
        Focus::Results if model.phase.is_busy() => vec![
            Action::Cancel,
            Action::FocusNext,
            Action::OpenPalette,
            Action::ToggleHelp,
            Action::Quit,
        ],
        Focus::Results if model.plan.document().is_some() => vec![
            Action::Move(Direction::Down),
            Action::Activate,
            Action::Dismiss,
            Action::FocusNext,
            Action::OpenPalette,
        ],
        Focus::Results if model.visible_result().is_some() => {
            let mut list = vec![
                Action::RefreshResult,
                Action::Move(Direction::Down),
                Action::CopyValue,
                Action::GenerateCellUpdate,
                Action::ToggleInspector,
                Action::StartFilter,
                Action::OpenResultControls,
                Action::NarrowColumn,
                Action::WidenColumn,
            ];
            if model.pinned_result.is_some() {
                list.push(Action::CompareResultSnapshot);
            }
            list.push(Action::PinResultSnapshot);
            list
        }
        Focus::Results => vec![
            Action::FocusNext,
            Action::OpenPalette,
            Action::ToggleHelp,
            Action::Quit,
            Action::ToggleSidebar,
        ],
        Focus::Objects if ctx.objects == ObjectPosture::Populated => vec![
            Action::Activate,
            Action::StartFilter,
            Action::ShowDefinition,
            Action::FocusNext,
            Action::OpenPalette,
        ],
        Focus::Objects if ctx.objects == ObjectPosture::Loading => vec![
            Action::FocusNext,
            Action::OpenPalette,
            Action::ToggleHelp,
            Action::Quit,
        ],
        Focus::Objects => vec![
            Action::ReloadObjects,
            Action::StartFilter,
            Action::FocusNext,
            Action::OpenPalette,
            Action::ToggleHelp,
        ],
    };
    if model.splits.zoomed {
        candidates.insert(0, Action::ZoomPane);
    } else if !model.phase.is_busy() {
        candidates.push(Action::ZoomPane);
    }
    candidates
        .into_iter()
        .filter(|action| action_is_available(model, action))
        .take(presentation.spacing().footer_hint_cap)
        .collect()
}

/// The keys the footer offers while an overlay owns input, each with what it
/// does there, or `None` while the workbench owns input.
///
/// Surfaces are checked in the order the reducer peels them, so the rail
/// names the surface a key would actually reach, and each lists only keys its
/// handler acts on. A prompt, confirmation or review offers only its way out:
/// Enter there may wait for a typed word or a finished review, or may run or
/// write, and the wording for accepting belongs on the surface itself, beside
/// what is being accepted. The keymap supplies each key; the label is the
/// overlay's own word for it.
#[must_use]
pub fn overlay_hint_actions(model: &Model) -> Option<Vec<(Action, &'static str)>> {
    let cancel = vec![(Action::Dismiss, "Cancel")];
    let close = vec![(Action::Dismiss, "Close")];
    if model.password_prompt.is_some()
        || model.parameter_prompt.is_some()
        || model.name_prompt.is_some()
    {
        return Some(cancel);
    }
    if model.connection_details {
        return Some(close);
    }
    if model.prefix_pending
        || model.pending_import.is_some()
        || model.pending_operation.is_some()
        || model.pending_run.is_some()
        || model.pending_plan.is_some()
        || model.pending_copy.is_some()
        || model.update_prompt.is_some()
        || model.pending_update.is_some()
    {
        return Some(cancel);
    }
    if let Some(palette) = &model.palette {
        // The guided panels show acceptance beside the edit when it is available.
        return Some(match palette.purpose {
            Purpose::PreparePsql => vec![
                (Action::Move(Direction::Down), "Move"),
                (Action::Dismiss, "Close"),
            ],
            Purpose::RemovePsql => vec![
                (Action::Move(Direction::Down), "Scroll"),
                (Action::Dismiss, "Keep"),
            ],
            Purpose::ConfirmSavedRemoval if palette.only_keeps_saved_query() => {
                if palette.selected_entry().is_some() {
                    vec![(Action::Activate, "Keep"), (Action::Dismiss, "Close")]
                } else {
                    close
                }
            }
            Purpose::Commands if palette.selected_command_is_unavailable() => vec![
                (Action::Move(Direction::Down), "Move"),
                (Action::Dismiss, "Close"),
            ],
            purpose if purpose.lists_saved_queries() && !palette.has_saved_query_match() => close,
            _ => vec![
                (Action::Activate, "Choose"),
                (Action::Move(Direction::Down), "Move"),
                (Action::Dismiss, "Close"),
            ],
        });
    }
    if let Some(setup) = &model.setup {
        if setup.saving {
            return Some(vec![(Action::Quit, "Quit")]);
        }
        let label = match setup.phase {
            crate::app::setup::SetupPhase::SkippedSaved { .. } => "Start",
            crate::app::setup::SetupPhase::Tuning { .. } if setup.first_run => "Write defaults",
            crate::app::setup::SetupPhase::Tuning { .. } => "Cancel",
        };
        return Some(vec![(Action::Dismiss, label), (Action::Quit, "Quit")]);
    }
    if model.notice_details.is_some() || model.help_open {
        return Some(close);
    }
    if let Some(menu) = &model.completion.menu {
        if menu.result.scope == crate::query::completion::CompletionScope::PsqlCommands
            && menu.result.candidates.is_empty()
        {
            return Some(cancel);
        }
        return Some(vec![
            (Action::Activate, "Accept"),
            (Action::Move(Direction::Down), "Move"),
            (Action::Dismiss, "Cancel"),
        ]);
    }
    if model.find_replace.is_some() {
        return Some(vec![
            (Action::FindNextMatch, "Next"),
            (Action::FindPrevMatch, "Prev"),
            (Action::Dismiss, "Close"),
        ]);
    }
    // A running benchmark, live routine call or maintenance command cannot be
    // closed yet; cancelling and quitting stay available.
    if model.overlay_holds_session() {
        return Some(vec![(Action::Cancel, "Cancel"), (Action::Quit, "Quit")]);
    }
    // Escape drops the value being typed and leaves the screen open.
    if model
        .routine_runner
        .as_ref()
        .is_some_and(|runner| runner.arg_input.is_some())
    {
        return Some(vec![
            (Action::Activate, "Keep"),
            (Action::Dismiss, "Discard"),
        ]);
    }
    let dashboard = model.inspector.is_some()
        || model.definition.is_some()
        || model.schema_diagram.is_some()
        || model.server_activity.is_some()
        || model.security_audit.is_some()
        || model.schema_diff.is_some()
        || model.import_wizard.is_some()
        || model.routine_runner.is_some()
        || model.maintenance_ops.is_some()
        || model.query_performance.is_some()
        || model.index_advisor.is_some()
        || model.wal_observability.is_some()
        || model.connection_pool.is_some()
        || model.data_masking.is_some()
        || model.data_sync.is_some()
        || model.synthetic_seed.is_some()
        || model.snippet_library.is_some()
        || model.lint_findings.is_some()
        || model.logical_replication.is_some()
        || model.cluster_config.is_some()
        || model.data_browser.is_some()
        || model.plan_diff.is_some()
        || model.result_analytics.is_some()
        || model.result_diff.is_some()
        || model.query_bench.is_some()
        || model.schema_snapshot.is_some()
        || model.sql_runbook.is_some();
    // Any other surface that hides the panes owns input too, so a new overlay
    // gets at least its way out rather than workbench keys it would swallow.
    (dashboard || crate::ui::widgets::overlay_blocks_panes(model)).then_some(close)
}

/// Returns the actions offered by the general command palette.
#[must_use]
pub fn palette_actions(model: &Model) -> Vec<Action> {
    [
        Action::RunBuffer,
        Action::RunStatement,
        Action::ExplainPlan,
        Action::AnalyzePlan,
        Action::PlanJumpHotspot,
        Action::PlanJumpEstimateMismatch,
        Action::PlanJumpSeqScan,
        Action::PlanJumpNestedLoop,
        Action::PlanJumpIndexScan,
        Action::PlanJumpParallel,
        Action::PlanJumpSort,
        Action::PlanJumpHash,
        Action::PlanJumpBufferRead,
        Action::PlanJumpCte,
        Action::PlanJumpBitmapScan,
        Action::PlanJumpAggregate,
        Action::PlanJumpMergeJoin,
        Action::PlanJumpMaterialize,
        Action::PlanJumpAppend,
        Action::PlanJumpLimit,
        Action::PlanJumpModifyTable,
        Action::PlanJumpFunctionScan,
        Action::PlanJumpTidScan,
        Action::PlanJumpWindow,
        Action::PlanJumpMultiLoop,
        Action::PlanJumpSubqueryScan,
        Action::PlanJumpSetOp,
        Action::PlanJumpLockRows,
        Action::PlanJumpValuesScan,
        Action::PlanJumpUnique,
        Action::PlanJumpResult,
        Action::PlanJumpProjectSet,
        Action::PlanJumpRecursiveUnion,
        Action::PlanJumpWorkTableScan,
        Action::PlanJumpSampleScan,
        Action::PlanJumpTableFunction,
        Action::PlanJumpGroup,
        Action::PlanJumpMemoize,
        Action::PlanJumpIncrementalSort,
        Action::PlanJumpSubplan,
        Action::PlanJumpIndexOnlyScan,
        Action::PlanJumpGather,
        Action::PlanJumpMergeAppend,
        Action::PlanJumpAntiJoin,
        Action::PlanJumpSemiJoin,
        Action::PlanJumpOuterJoin,
        Action::PlanJumpHeapFetches,
        Action::PlanJumpLossyBitmap,
        Action::PlanJumpWorkerShortfall,
        Action::PlanJumpNeverExecuted,
        Action::PlanJumpDiskSpill,
        Action::PlanJumpFilterDiscard,
        Action::PlanExpandAll,
        Action::PlanCollapseAll,
        Action::CopyPlanSummary,
        Action::CopyPlanNode,
        Action::CopyPlanMarkdown,
        Action::CopyPlanJson,
        Action::CopyPlanCsv,
        Action::CopyPlanTsv,
        Action::CopyPlanYaml,
        Action::CopyPlanNdjson,
        Action::CopyPlanMermaid,
        Action::CopyPlanDot,
        Action::CopyPlanToml,
        Action::CopyPlanXml,
        Action::CopyPlanHtml,
        Action::CopyPlanAscii,
        Action::CopyPlanTree,
        Action::CopyValue,
        Action::CopyRowAsJson,
        Action::InsertRowSql,
        Action::CopyRowAsCsv,
        Action::CopyRowAsTsv,
        Action::CopyRowAsMarkdown,
        Action::CopyTableAsMarkdown,
        Action::CopyTableAsCsv,
        Action::CopyTableAsJson,
        Action::CopyTableAsTsv,
        Action::CopyTableAsNdjson,
        Action::CopyTableAsInsertSql,
        Action::CopyColumnValues,
        Action::CopyColumnDistinctValues,
        Action::CopyColumnStats,
        Action::CopyTableValuesCte,
        Action::CopyTableAsYaml,
        Action::CopyTableColumnarJson,
        Action::CopyTableHtml,
        Action::CopyTableSqlValues,
        Action::CopyTableToml,
        Action::CopyTableXml,
        Action::CopyTableAscii,
        Action::CopyTablePsql,
        Action::CopyTablePsqlExpanded,
        Action::CopyTableCopyStdin,
        Action::CopyTableUpsertSql,
        Action::CopyTableTypedValuesCte,
        Action::CopyTableCreateTableSql,
        Action::CopyColumnJsonArray,
        Action::CopyColumnSqlLiterals,
        Action::CopyColumnMarkdownList,
        Action::CopyRowAsYaml,
        Action::CopyRowHtml,
        Action::CopyRowToml,
        Action::CopyRowXml,
        Action::CopyRowSqlValues,
        Action::CopyRowAscii,
        Action::CopyRowPsqlExpanded,
        Action::CopyRowCopyStdin,
        Action::InsertValuesCte,
        Action::InsertResultColumnName,
        Action::InsertVisibleColumnList,
        Action::FilterBySelectedCell,
        Action::ExcludeBySelectedCell,
        Action::FilterColumnNull,
        Action::FilterColumnNotNull,
        Action::ClearResultFilter,
        Action::InsertCellWhereClause,
        Action::InsertCellNotEqualClause,
        Action::InsertCellIlikeClause,
        Action::InsertCellNotIlikeClause,
        Action::InsertCellIsNotDistinctClause,
        Action::InsertCellIsDistinctClause,
        Action::InsertCellGteClause,
        Action::InsertCellLteClause,
        Action::InsertCellGtClause,
        Action::InsertCellLtClause,
        Action::InsertCellLikeClause,
        Action::InsertCellNotLikeClause,
        Action::InsertCellPrefixClause,
        Action::InsertCellSuffixClause,
        Action::InsertCellIprefixClause,
        Action::InsertCellIsuffixClause,
        Action::InsertRowWhereClause,
        Action::InsertRowJsonbLiteral,
        Action::InsertRowUpdateSql,
        Action::InsertRowDeleteSql,
        Action::InsertRowUpsertSql,
        Action::InsertFilterWhereClause,
        Action::InsertResultOrderBy,
        Action::InsertCellSqlLiteral,
        Action::InsertColumnInList,
        Action::InsertColumnArrayLiteral,
        Action::InsertColumnAnyClause,
        Action::InsertColumnNotAnyClause,
        Action::InsertColumnUnnestCte,
        Action::InsertColumnValuesCte,
        Action::InsertColumnBetweenClause,
        Action::InsertColumnNotBetweenClause,
        Action::InsertColumnNotInList,
        Action::CopyColumnInList,
        Action::GenerateCellUpdate,
        Action::RefreshResult,
        Action::FormatBuffer,
        Action::Undo,
        Action::Redo,
        Action::ToggleLineComment,
        Action::DuplicateLine,
        Action::MoveLineUp,
        Action::MoveLineDown,
        Action::JumpToLine,
        Action::NextStatement,
        Action::PrevStatement,
        Action::DeleteLine,
        Action::SwitchEditorBuffer,
        Action::DuplicateEditorBuffer,
        Action::CloseOtherEditorBuffers,
        Action::StatementOutline,
        Action::FormatStatement,
        Action::ToggleStatementComment,
        Action::WrapStatementInCte,
        Action::WrapStatementInCount,
        Action::ToggleStatementLimit,
        Action::ToggleStatementExplain,
        Action::ToggleStatementDistinct,
        Action::ToggleStatementReturning,
        Action::WrapStatementInSubquery,
        Action::WrapStatementInTempTable,
        Action::WrapStatementInJsonAgg,
        Action::WrapStatementInDoBlock,
        Action::WrapStatementInExists,
        Action::WrapStatementInTempView,
        Action::WrapStatementInMaterializedCte,
        Action::ToggleStatementForUpdate,
        Action::WrapStatementInNotMaterializedCte,
        Action::WrapStatementInRowNumber,
        Action::WrapStatementInPrepare,
        Action::ToggleStatementOnConflictDoNothing,
        Action::WrapStatementInNotExists,
        Action::WrapStatementInJsonPretty,
        Action::WrapStatementInExplainJson,
        Action::ToggleStatementFetchFirst,
        Action::WrapStatementInExplainAnalyzeBuffers,
        Action::WrapStatementInRowJson,
        Action::WrapStatementInDistinctCount,
        Action::ToggleStatementOffset,
        Action::WrapStatementInExplainAnalyzeJson,
        Action::WrapStatementInResultChecksum,
        Action::WrapStatementInDeclareCursor,
        Action::ToggleStatementForShare,
        Action::WrapStatementInExplainVerboseSettings,
        Action::WrapStatementInDuplicateRows,
        Action::WrapStatementInTempTableDrop,
        Action::ToggleStatementForNoKeyUpdate,
        Action::WrapStatementInExplainAnalyzeVerbose,
        Action::WrapStatementInSampleRows,
        Action::WrapStatementInDistinctRows,
        Action::ToggleStatementForKeyShare,
        Action::WrapStatementInExplainCostsOff,
        Action::WrapStatementInExplainWal,
        Action::WrapStatementInFirstRow,
        Action::ToggleStatementUnionAll,
        Action::WrapStatementInExplainYaml,
        Action::WrapStatementInExplainNoTiming,
        Action::WrapStatementInExplainXml,
        Action::ToggleStatementNowait,
        Action::WrapStatementInExplainSummary,
        Action::WrapStatementInExplainSettings,
        Action::WrapStatementInExplainVerbose,
        Action::ToggleStatementSkipLocked,
        Action::WrapStatementInExplainBuffers,
        Action::WrapStatementInColumnNulls,
        Action::ToggleStatementIntersectAll,
        Action::ToggleStatementExceptAll,
        Action::ToggleStatementConcurrently,
        Action::ToggleStatementNotValid,
        Action::ToggleStatementIfExists,
        Action::ToggleStatementIfNotExists,
        Action::WrapStatementInTransaction,
        Action::DeleteStatement,
        Action::StripStatementComments,
        Action::MinifyStatement,
        Action::UppercaseStatementKeywords,
        Action::LowercaseStatementKeywords,
        Action::DuplicateStatement,
        Action::CopyStatementSql,
        Action::SwitchTheme,
        Action::OpenSetup,
        Action::OpenConnectionPicker,
        Action::SetSearchPath,
        Action::SetStatementTimeout,
        Action::SetLockTimeout,
        Action::SetIdleInTxTimeout,
        Action::SetSessionTimezone,
        Action::SetApplicationName,
        Action::SetSessionRole,
        Action::SetWorkMem,
        Action::SetSessionJit,
        Action::SetEnableSeqscan,
        Action::SetEnableIndexscan,
        Action::SetEnableIndexonlyscan,
        Action::SetEnableBitmapscan,
        Action::SetEnableSort,
        Action::SetEnableHashagg,
        Action::SetEnableMergejoin,
        Action::SetEnableHashjoin,
        Action::SetEnableNestloop,
        Action::SetEnableMaterial,
        Action::SetEnableMemoize,
        Action::SetEnableIncrementalSort,
        Action::SetEnableGathermerge,
        Action::SetEnableParallelHash,
        Action::SetEnablePartitionPruning,
        Action::SetParallelWorkers,
        Action::SetJoinCollapseLimit,
        Action::SetFromCollapseLimit,
        Action::SetEnableParallelAppend,
        Action::SetEnablePartitionwiseJoin,
        Action::SetEnablePartitionwiseAggregate,
        Action::SetGeqoThreshold,
        Action::SetEnableTidscan,
        Action::SetEnableAsyncAppend,
        Action::SetGeqo,
        Action::SetDefaultStatisticsTarget,
        Action::SetMaintenanceWorkMem,
        Action::SetEffectiveCacheSize,
        Action::SetSeqPageCost,
        Action::SetRandomPageCost,
        Action::SetPlanCacheMode,
        Action::SetConstraintExclusion,
        Action::SetParallelLeaderParticipation,
        Action::SetHashMemMultiplier,
        Action::SetCpuTupleCost,
        Action::SetParallelSetupCost,
        Action::SetParallelTupleCost,
        Action::SetJitAboveCost,
        Action::SetCpuIndexTupleCost,
        Action::SetCpuOperatorCost,
        Action::SetJitInlineAboveCost,
        Action::SetJitOptimizeAboveCost,
        Action::SetMinParallelTableScanSize,
        Action::SetMinParallelIndexScanSize,
        Action::SetCursorTupleFraction,
        Action::SetGeqoEffort,
        Action::SetJitExpressions,
        Action::SetJitTupleDeforming,
        Action::SetGeqoSelectionBias,
        Action::SetGeqoSeed,
        Action::SetSynchronousCommit,
        Action::SetByteaOutput,
        Action::SetIntervalStyle,
        Action::SetExtraFloatDigits,
        Action::SetClientMinMessages,
        Action::SetQuoteAllIdentifiers,
        Action::SetCheckFunctionBodies,
        Action::SetRowSecurity,
        Action::SetDatestyleOrder,
        Action::SetParallelMaintenanceWorkers,
        Action::SetEffectiveIoConcurrency,
        Action::SetVacuumCostDelay,
        Action::ToggleReadOnly,
        Action::SetSessionIsolation,
        Action::BeginTransaction,
        Action::BeginTransactionWithIsolation,
        Action::CommitTransaction,
        Action::RollbackTransaction,
        Action::CreateSavepoint,
        Action::RollbackToSavepoint,
        Action::ReleaseSavepoint,
        Action::Cancel,
        Action::ToggleHelp,
        Action::FocusNext,
        Action::ToggleSidebar,
        Action::ShrinkPane,
        Action::GrowPane,
        Action::ZoomPane,
        Action::StartFilter,
        Action::ReloadObjects,
        Action::ObjectCollapseAll,
        Action::ClearObjectFilter,
        Action::Complete,
        Action::OpenResultControls,
        Action::JumpToResultColumn,
        Action::JumpToResultRow,
        Action::SortResultColumn,
        Action::ToggleFreezeFirstColumn,
        Action::ResetResultView,
        Action::HideResultColumn,
        Action::ShowAllResultColumns,
        Action::ToggleColumnStats,
        Action::ToggleExpandedRow,
        Action::ToggleInspector,
        Action::ShowDefinition,
        Action::ShowDependencies,
        Action::ObjectSelectPreview,
        Action::ObjectSelectLatest,
        Action::ObjectColumnDistribution,
        Action::ObjectColumnDistinct,
        Action::ObjectTableSize,
        Action::ObjectTableStats,
        Action::ObjectIndexUsage,
        Action::ObjectColumnNullCheck,
        Action::ObjectAnalyzeTemplate,
        Action::ObjectColumnDuplicates,
        Action::ObjectTableLocks,
        Action::ObjectTableConstraints,
        Action::ObjectTableTriggers,
        Action::ObjectTablePolicies,
        Action::ObjectTableGrants,
        Action::ObjectTableIoStats,
        Action::ObjectTablePartitions,
        Action::ObjectColumnStats,
        Action::ObjectTableForeignKeys,
        Action::ObjectTableOptions,
        Action::ObjectTableToast,
        Action::ObjectColumnMinMax,
        Action::ObjectTableIndexes,
        Action::ObjectTableVacuumStatus,
        Action::ObjectTableColumns,
        Action::ObjectColumnLengthStats,
        Action::ObjectTableRules,
        Action::ObjectTableSequences,
        Action::ObjectTableDependencies,
        Action::ObjectColumnPercentiles,
        Action::ObjectTablePublications,
        Action::ObjectTableExtendedStats,
        Action::ObjectTableIndexIo,
        Action::ObjectColumnWhitespaceCheck,
        Action::ObjectTableInheritance,
        Action::ObjectTableComments,
        Action::ObjectTableReferencingViews,
        Action::ObjectColumnCaseConflicts,
        Action::ObjectTableReplicaIdentity,
        Action::ObjectTableColumnDefaults,
        Action::ObjectTableBloatEstimate,
        Action::ObjectColumnCardinality,
        Action::ObjectTableAutovacuumThresholds,
        Action::ObjectTableUnusedIndexes,
        Action::ObjectTableColumnGrants,
        Action::ObjectColumnPatternProfile,
        Action::ObjectTableFreezeAge,
        Action::ObjectTableDuplicateIndexes,
        Action::ObjectTableUnindexedFks,
        Action::ObjectColumnEmptyVsNull,
        Action::ObjectTableInvalidIndexes,
        Action::ObjectTableHotUpdates,
        Action::ObjectTableColumnStorage,
        Action::ObjectColumnNonAscii,
        Action::ObjectTableNotValidConstraints,
        Action::ObjectTableDisabledTriggers,
        Action::ObjectTableSeqVsIdxScans,
        Action::ObjectColumnRareValues,
        Action::ObjectTableCheckConstraints,
        Action::ObjectTableDmlActivity,
        Action::ObjectTableColumnCollations,
        Action::ObjectColumnTopLengths,
        Action::ObjectTableExclusionConstraints,
        Action::ObjectTableGeneratedColumns,
        Action::ObjectTablePartialIndexes,
        Action::ObjectColumnPrefixDistribution,
        Action::ObjectSelectSample,
        Action::ObjectColumnIndexes,
        Action::ObjectTableVisibilityMap,
        Action::ObjectColumnTimeBuckets,
        Action::ObjectVacuumTemplate,
        Action::ObjectCreateIndexTemplate,
        Action::ObjectCountRows,
        Action::ObjectInsertTemplate,
        Action::ObjectUpdateTemplate,
        Action::ObjectDeleteTemplate,
        Action::ObjectColumnList,
        Action::ObjectInsertQualifiedName,
        Action::ObjectCopyQualifiedName,
        Action::SchemaDiagram,
        Action::ServerActivity,
        Action::SecurityAudit,
        Action::SaveQuery,
        Action::ExportRows,
        Action::OpenQuery,
        Action::PreparePsqlCommand,
        Action::EditPsqlArguments,
        Action::RemovePsqlCommand,
        Action::RemoveSavedQuery,
        Action::OpenHistory,
        Action::ToggleHistoryRecording,
        Action::PinResultSnapshot,
        Action::CompareResultSnapshot,
        Action::FindInBuffer,
        Action::ReplaceInBuffer,
        Action::FindNextMatch,
        Action::FindPrevMatch,
        Action::Quit,
    ]
    .into_iter()
    .filter(|action| action_is_available(model, action))
    .collect()
}

/// Returns the exact retained source when an explicit refresh is safe to offer.
///
/// This is intentionally shared by discovery and the reducer. A visible result
/// can outlive the editor text that produced it, so the editor is never a
/// fallback source. The statement impact check is advisory, as it is everywhere
/// else in the client; PostgreSQL remains the authority.
pub fn retained_result_refresh_source(model: &Model) -> Result<String, String> {
    if model.focus != Focus::Results {
        return Err("focus the Results pane before refreshing".to_owned());
    }
    if model.phase.is_busy() {
        return Err("wait for the current query or cancellation to finish".to_owned());
    }
    if model.plan.is_visible() {
        return Err("close the query plan before refreshing a retained result".to_owned());
    }
    if model.transaction == TransactionState::Failed {
        return Err("recover the failed transaction before refreshing".to_owned());
    }
    if !model.connection.is_usable() {
        return Err("reconnect before refreshing the retained result".to_owned());
    }
    if model.visible_result().is_none() {
        return Err("a completed retained result is required".to_owned());
    }
    let Some(source) = model.last_sql.clone() else {
        return Err("the retained result has no source SQL to refresh".to_owned());
    };
    let Some(statement) = statements::single_statement(&source) else {
        return Err(
            "refresh is limited to one retained statement; run a single statement explicitly"
                .to_owned(),
        );
    };
    let impact = classify(&statement);
    if impact != Impact::Read {
        let note = crate::query::legacy_only_note(&[&source])
            .map_or_else(String::new, |note| format!(". {note}"));
        return Err(format!(
            "the retained source {} and will not be replayed as a refresh{note}",
            impact.label()
        ));
    }
    Ok(source)
}

/// Whether an existing action can do useful work in the current model.
#[must_use]
pub fn action_is_available(model: &Model, action: &Action) -> bool {
    if grid_command_waits_for(model, action).is_some() {
        return false;
    }
    let ctx = context(model);
    match action {
        Action::RunBuffer => {
            // A local directive needs no session, so transaction control does not hold it up.
            !model.phase.is_busy()
                && ctx.editor_has_text
                && ((ctx.connection == ConnectionPosture::Connected
                    && !model.is_tx_or_query_busy())
                    || crate::metacommand::can_run_offline(
                        model.editor.text(),
                        model.watch.is_some(),
                    ))
        }
        Action::RunStatement => {
            ctx.connection == ConnectionPosture::Connected
                && !model.is_tx_or_query_busy()
                && crate::query::statements::statement_at(
                    model.editor.text(),
                    model.editor.cursor(),
                )
                .is_some()
        }
        Action::ExplainPlan => plan_action_is_available(model, false),
        Action::AnalyzePlan => plan_action_is_available(model, true),
        Action::PlanJumpHotspot
        | Action::PlanCollapseAll
        | Action::CopyPlanSummary
        | Action::CopyPlanMarkdown
        | Action::CopyPlanJson
        | Action::CopyPlanCsv
        | Action::CopyPlanTsv
        | Action::CopyPlanYaml
        | Action::CopyPlanNdjson
        | Action::CopyPlanMermaid
        | Action::CopyPlanDot
        | Action::CopyPlanToml
        | Action::CopyPlanXml
        | Action::CopyPlanHtml
        | Action::CopyPlanAscii
        | Action::CopyPlanTree => model.plan.document().is_some(),
        Action::CopyPlanNode => model.plan.selected_node().is_some(),
        Action::PlanExpandAll => {
            model.plan.document().is_some() && !model.plan.collapsed.is_empty()
        }
        Action::PlanJumpEstimateMismatch => model
            .plan
            .document()
            .is_some_and(|doc| !doc.estimate_mismatch_paths().is_empty()),
        Action::PlanJumpSeqScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.seq_scan_paths().is_empty()),
        Action::PlanJumpNestedLoop => model
            .plan
            .document()
            .is_some_and(|doc| !doc.nested_loop_paths().is_empty()),
        Action::PlanJumpIndexScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.index_scan_paths().is_empty()),
        Action::PlanJumpParallel => model
            .plan
            .document()
            .is_some_and(|doc| !doc.parallel_node_paths().is_empty()),
        Action::PlanJumpSort => model
            .plan
            .document()
            .is_some_and(|doc| !doc.sort_node_paths().is_empty()),
        Action::PlanJumpHash => model
            .plan
            .document()
            .is_some_and(|doc| !doc.hash_node_paths().is_empty()),
        Action::PlanJumpBufferRead => model
            .plan
            .document()
            .is_some_and(|doc| !doc.buffer_read_paths().is_empty()),
        Action::PlanJumpCte => model
            .plan
            .document()
            .is_some_and(|doc| !doc.cte_node_paths().is_empty()),
        Action::PlanJumpBitmapScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.bitmap_scan_paths().is_empty()),
        Action::PlanJumpAggregate => model
            .plan
            .document()
            .is_some_and(|doc| !doc.aggregate_node_paths().is_empty()),
        Action::PlanJumpMergeJoin => model
            .plan
            .document()
            .is_some_and(|doc| !doc.merge_join_paths().is_empty()),
        Action::PlanJumpMaterialize => model
            .plan
            .document()
            .is_some_and(|doc| !doc.materialize_node_paths().is_empty()),
        Action::PlanJumpAppend => model
            .plan
            .document()
            .is_some_and(|doc| !doc.append_node_paths().is_empty()),
        Action::PlanJumpLimit => model
            .plan
            .document()
            .is_some_and(|doc| !doc.limit_node_paths().is_empty()),
        Action::PlanJumpModifyTable => model
            .plan
            .document()
            .is_some_and(|doc| !doc.modify_table_paths().is_empty()),
        Action::PlanJumpFunctionScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.function_scan_paths().is_empty()),
        Action::PlanJumpTidScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.tid_scan_paths().is_empty()),
        Action::PlanJumpWindow => model
            .plan
            .document()
            .is_some_and(|doc| !doc.window_node_paths().is_empty()),
        Action::PlanJumpMultiLoop => model
            .plan
            .document()
            .is_some_and(|doc| !doc.multi_loop_paths().is_empty()),
        Action::PlanJumpSubqueryScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.subquery_scan_paths().is_empty()),
        Action::PlanJumpSetOp => model
            .plan
            .document()
            .is_some_and(|doc| !doc.setop_node_paths().is_empty()),
        Action::PlanJumpLockRows => model
            .plan
            .document()
            .is_some_and(|doc| !doc.lock_rows_paths().is_empty()),
        Action::PlanJumpValuesScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.values_scan_paths().is_empty()),
        Action::PlanJumpUnique => model
            .plan
            .document()
            .is_some_and(|doc| !doc.unique_node_paths().is_empty()),
        Action::PlanJumpResult => model
            .plan
            .document()
            .is_some_and(|doc| !doc.result_node_paths().is_empty()),
        Action::PlanJumpProjectSet => model
            .plan
            .document()
            .is_some_and(|doc| !doc.project_set_node_paths().is_empty()),
        Action::PlanJumpRecursiveUnion => model
            .plan
            .document()
            .is_some_and(|doc| !doc.recursive_union_node_paths().is_empty()),
        Action::PlanJumpWorkTableScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.worktable_scan_node_paths().is_empty()),
        Action::PlanJumpSampleScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.sample_scan_paths().is_empty()),
        Action::PlanJumpTableFunction => model
            .plan
            .document()
            .is_some_and(|doc| !doc.table_function_scan_paths().is_empty()),
        Action::PlanJumpGroup => model
            .plan
            .document()
            .is_some_and(|doc| !doc.group_node_paths().is_empty()),
        Action::PlanJumpMemoize => model
            .plan
            .document()
            .is_some_and(|doc| !doc.memoize_paths().is_empty()),
        Action::PlanJumpIncrementalSort => model
            .plan
            .document()
            .is_some_and(|doc| !doc.incremental_sort_paths().is_empty()),
        Action::PlanJumpSubplan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.subplan_paths().is_empty()),
        Action::PlanJumpIndexOnlyScan => model
            .plan
            .document()
            .is_some_and(|doc| !doc.index_only_scan_paths().is_empty()),
        Action::PlanJumpGather => model
            .plan
            .document()
            .is_some_and(|doc| !doc.gather_paths().is_empty()),
        Action::PlanJumpMergeAppend => model
            .plan
            .document()
            .is_some_and(|doc| !doc.merge_append_paths().is_empty()),
        Action::PlanJumpAntiJoin => model
            .plan
            .document()
            .is_some_and(|doc| !doc.anti_join_paths().is_empty()),
        Action::PlanJumpSemiJoin => model
            .plan
            .document()
            .is_some_and(|doc| !doc.semi_join_paths().is_empty()),
        Action::PlanJumpOuterJoin => model
            .plan
            .document()
            .is_some_and(|doc| !doc.outer_join_paths().is_empty()),
        Action::PlanJumpHeapFetches => model
            .plan
            .document()
            .is_some_and(|doc| !doc.heap_fetch_paths().is_empty()),
        Action::PlanJumpLossyBitmap => model
            .plan
            .document()
            .is_some_and(|doc| !doc.lossy_bitmap_paths().is_empty()),
        Action::PlanJumpWorkerShortfall => model
            .plan
            .document()
            .is_some_and(|doc| !doc.worker_shortfall_paths().is_empty()),
        Action::PlanJumpNeverExecuted => model
            .plan
            .document()
            .is_some_and(|doc| !doc.never_executed_paths().is_empty()),
        Action::PlanJumpDiskSpill => model
            .plan
            .document()
            .is_some_and(|doc| !doc.disk_spill_paths().is_empty()),
        Action::PlanJumpFilterDiscard => model
            .plan
            .document()
            .is_some_and(|doc| !doc.filter_discard_paths().is_empty()),
        Action::CopyValue
        | Action::InsertCellWhereClause
        | Action::InsertCellNotEqualClause
        | Action::InsertCellIlikeClause
        | Action::InsertCellNotIlikeClause
        | Action::InsertCellIsNotDistinctClause
        | Action::InsertCellIsDistinctClause
        | Action::InsertCellGteClause
        | Action::InsertCellLteClause
        | Action::InsertCellGtClause
        | Action::InsertCellLtClause
        | Action::InsertCellLikeClause
        | Action::InsertCellNotLikeClause
        | Action::InsertCellPrefixClause
        | Action::InsertCellSuffixClause
        | Action::InsertCellIprefixClause
        | Action::InsertCellIsuffixClause
        | Action::InsertCellSqlLiteral
        | Action::FilterBySelectedCell
        | Action::ExcludeBySelectedCell => copy_action_is_available(model),
        Action::InsertFilterWhereClause => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && !model.result_filter.trim().is_empty()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| !set.columns.is_empty())
        }
        Action::InsertResultOrderBy => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| {
                        model
                            .result_grid
                            .sort
                            .is_some_and(|sort| sort.column < set.columns.len())
                    })
        }
        Action::FilterColumnNull | Action::FilterColumnNotNull => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| {
                        model
                            .result_grid
                            .visible_columns(set.columns.len())
                            .contains(&model.selected_column)
                    })
        }
        Action::ClearResultFilter => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && !model.result_filter.is_empty()
        }
        Action::InsertColumnInList
        | Action::InsertColumnArrayLiteral
        | Action::InsertColumnAnyClause
        | Action::InsertColumnNotAnyClause
        | Action::InsertColumnUnnestCte
        | Action::InsertColumnValuesCte
        | Action::InsertColumnBetweenClause
        | Action::InsertColumnNotBetweenClause
        | Action::InsertColumnNotInList
        | Action::CopyColumnInList
        | Action::CopyColumnValues
        | Action::CopyColumnDistinctValues
        | Action::CopyColumnJsonArray
        | Action::CopyColumnSqlLiterals
        | Action::CopyColumnMarkdownList
        | Action::CopyColumnStats => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && !model.displayed_rows().is_empty()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| {
                        model
                            .result_grid
                            .visible_columns(set.columns.len())
                            .contains(&model.selected_column)
                    })
        }
        Action::InsertRowUpdateSql | Action::InsertRowDeleteSql | Action::InsertRowUpsertSql => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && model.selected_source_row().is_some()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| {
                        model
                            .result_grid
                            .visible_columns(set.columns.len())
                            .contains(&model.selected_column)
                    })
        }
        Action::InsertRowSql
        | Action::InsertRowWhereClause
        | Action::InsertRowJsonbLiteral
        | Action::CopyRowAsJson
        | Action::CopyRowAsCsv
        | Action::CopyRowAsTsv
        | Action::CopyRowAsMarkdown
        | Action::CopyRowAsYaml
        | Action::CopyRowHtml
        | Action::CopyRowToml
        | Action::CopyRowXml
        | Action::CopyRowSqlValues
        | Action::CopyRowAscii
        | Action::CopyRowPsqlExpanded
        | Action::CopyRowCopyStdin => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && model.selected_source_row().is_some()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| !set.columns.is_empty())
        }
        Action::CopyTableAsMarkdown
        | Action::CopyTableAsCsv
        | Action::CopyTableAsJson
        | Action::CopyTableAsTsv
        | Action::CopyTableAsNdjson
        | Action::CopyTableAsInsertSql
        | Action::CopyTableValuesCte
        | Action::CopyTableAsYaml
        | Action::CopyTableColumnarJson
        | Action::CopyTableHtml
        | Action::CopyTableSqlValues
        | Action::CopyTableToml
        | Action::CopyTableXml
        | Action::CopyTableAscii
        | Action::CopyTablePsql
        | Action::CopyTablePsqlExpanded
        | Action::CopyTableCopyStdin
        | Action::CopyTableUpsertSql
        | Action::CopyTableTypedValuesCte
        | Action::CopyTableCreateTableSql
        | Action::InsertValuesCte => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && !model.displayed_rows().is_empty()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| {
                        !model
                            .result_grid
                            .visible_columns(set.columns.len())
                            .is_empty()
                    })
        }
        Action::InsertResultColumnName | Action::InsertVisibleColumnList => {
            model.focus == Focus::Results
                && !model.phase.is_busy()
                && !model.plan.is_visible()
                && model
                    .visible_result()
                    .filter(|set| set.is_available())
                    .is_some_and(|set| {
                        !model
                            .result_grid
                            .visible_columns(set.columns.len())
                            .is_empty()
                    })
        }
        Action::GenerateCellUpdate => cell_update_action_is_available(model),
        Action::RefreshResult => retained_result_refresh_source(model).is_ok(),
        Action::FormatBuffer => ctx.editor_has_text,
        Action::OpenConnectionPicker => {
            !model.connection_profiles.is_empty()
                && !model.phase.is_busy()
                && !model.overlay_holds_session()
                && !matches!(model.connection, ConnectionState::Connecting { .. })
        }
        Action::Cancel => {
            matches!(model.phase, crate::app::model::QueryPhase::Running { .. })
                || model.overlay_holds_session()
        }
        Action::ToggleHelp
        | Action::FocusNext
        | Action::ToggleSidebar
        | Action::ShrinkPane
        | Action::GrowPane
        | Action::ZoomPane
        | Action::OpenPalette
        | Action::SwitchTheme
        | Action::OpenSetup
        | Action::Quit
        | Action::NewEditorBuffer
        | Action::CloseEditorBuffer
        | Action::NextEditorBuffer
        | Action::PrevEditorBuffer
        | Action::ToggleEditorSplit
        | Action::TogglePinEditorBuffer
        | Action::RenameEditorBuffer
        | Action::SnippetLibrary
        | Action::FindInBuffer
        | Action::ReplaceInBuffer
        | Action::SwitchEditorBuffer => true,
        Action::DuplicateEditorBuffer => model.buffers.count() < crate::buffer::MAX_EDITOR_BUFFERS,
        Action::CloseOtherEditorBuffers => model
            .buffers
            .buffers
            .iter()
            .enumerate()
            .any(|(i, buf)| i != model.buffers.active_idx && !buf.pinned),
        Action::FindNextMatch | Action::FindPrevMatch => {
            model
                .find_replace
                .as_ref()
                .is_some_and(|fr| !fr.query.is_empty())
                || model
                    .last_find
                    .as_ref()
                    .is_some_and(|last| !last.query.is_empty())
        }
        Action::FindToggleCase | Action::FindReplaceCurrent | Action::FindReplaceAll => {
            model.find_replace.is_some()
        }
        Action::RestoreSession | Action::DiscardRecovery => model.recovery_banner.is_some(),
        Action::LintBuffer | Action::StatementOutline | Action::ToggleStatementComment => {
            !model.editor.text().trim().is_empty()
        }
        Action::FormatStatement
        | Action::WrapStatementInCte
        | Action::WrapStatementInCount
        | Action::ToggleStatementLimit
        | Action::ToggleStatementExplain
        | Action::ToggleStatementDistinct
        | Action::ToggleStatementReturning
        | Action::WrapStatementInSubquery
        | Action::WrapStatementInTempTable
        | Action::WrapStatementInJsonAgg
        | Action::WrapStatementInDoBlock
        | Action::WrapStatementInExists
        | Action::WrapStatementInTempView
        | Action::WrapStatementInMaterializedCte
        | Action::ToggleStatementForUpdate
        | Action::WrapStatementInNotMaterializedCte
        | Action::WrapStatementInRowNumber
        | Action::WrapStatementInPrepare
        | Action::ToggleStatementOnConflictDoNothing
        | Action::WrapStatementInNotExists
        | Action::WrapStatementInJsonPretty
        | Action::WrapStatementInExplainJson
        | Action::ToggleStatementFetchFirst
        | Action::WrapStatementInExplainAnalyzeBuffers
        | Action::WrapStatementInRowJson
        | Action::WrapStatementInDistinctCount
        | Action::ToggleStatementOffset
        | Action::WrapStatementInExplainAnalyzeJson
        | Action::WrapStatementInResultChecksum
        | Action::WrapStatementInDeclareCursor
        | Action::ToggleStatementForShare
        | Action::WrapStatementInExplainVerboseSettings
        | Action::WrapStatementInDuplicateRows
        | Action::WrapStatementInTempTableDrop
        | Action::ToggleStatementForNoKeyUpdate
        | Action::WrapStatementInExplainAnalyzeVerbose
        | Action::WrapStatementInSampleRows
        | Action::WrapStatementInDistinctRows
        | Action::ToggleStatementForKeyShare
        | Action::WrapStatementInExplainCostsOff
        | Action::WrapStatementInExplainWal
        | Action::WrapStatementInFirstRow
        | Action::ToggleStatementUnionAll
        | Action::WrapStatementInExplainYaml
        | Action::WrapStatementInExplainNoTiming
        | Action::WrapStatementInExplainXml
        | Action::ToggleStatementNowait
        | Action::WrapStatementInExplainSummary
        | Action::WrapStatementInExplainSettings
        | Action::WrapStatementInExplainVerbose
        | Action::ToggleStatementSkipLocked
        | Action::WrapStatementInExplainBuffers
        | Action::WrapStatementInColumnNulls
        | Action::ToggleStatementIntersectAll
        | Action::ToggleStatementExceptAll
        | Action::ToggleStatementConcurrently
        | Action::ToggleStatementNotValid
        | Action::ToggleStatementIfExists
        | Action::ToggleStatementIfNotExists
        | Action::WrapStatementInTransaction
        | Action::DeleteStatement
        | Action::StripStatementComments
        | Action::MinifyStatement
        | Action::UppercaseStatementKeywords
        | Action::LowercaseStatementKeywords
        | Action::DuplicateStatement
        | Action::CopyStatementSql => {
            !model.editor.text().trim().is_empty()
                && crate::query::statements::statement_at(
                    model.editor.text(),
                    model.editor.cursor(),
                )
                .is_some()
        }
        Action::Undo => ctx.focus == Focus::Editor && model.editor.can_undo(),
        Action::Redo => ctx.focus == Focus::Editor && model.editor.can_redo(),
        Action::ToggleLineComment
        | Action::DuplicateLine
        | Action::MoveLineUp
        | Action::MoveLineDown
        | Action::JumpToLine
        | Action::DeleteLine => ctx.focus == Focus::Editor,
        Action::NextStatement | Action::PrevStatement => {
            ctx.focus == Focus::Editor && ctx.editor_has_text
        }
        Action::BeginPrefix => false,
        Action::ToggleErrorDetail => model.error.is_some(),
        Action::Dismiss => {
            model.help_open
                || model.tree.filtering
                || !model.tree.filter.is_empty()
                || model.result_filtering
                || (model.focus == Focus::Results && !model.result_filter.is_empty())
                || model.watch.is_some()
                || (model.plan.is_visible() && !model.plan.is_loading())
                || model.error.is_some()
        }
        Action::Move(_) => match ctx.focus {
            Focus::Editor => true,
            Focus::Results => model.plan.document().is_some() || ctx.result == ResultPosture::Rows,
            Focus::Objects => ctx.objects == ObjectPosture::Populated,
        },
        Action::Activate => {
            model.plan.document().is_some()
                || (ctx.focus == Focus::Objects && ctx.objects == ObjectPosture::Populated)
        }
        Action::Insert(_) | Action::Backspace => false,
        Action::StartFilter => match ctx.focus {
            Focus::Results => {
                matches!(
                    ctx.result,
                    ResultPosture::Rows | ResultPosture::FilteredEmpty
                ) && !model.phase.is_busy()
                    && !model.plan.is_visible()
            }
            Focus::Objects => model.sidebar_visible && !model.tree.loading,
            Focus::Editor => false,
        },
        Action::ReloadObjects => {
            model.sidebar_visible
                && ctx.connection == ConnectionPosture::Connected
                && !model.tree.loading
        }
        Action::Complete => ctx.focus == Focus::Editor,
        Action::ToggleExpandedRow | Action::ToggleInspector => {
            ctx.focus == Focus::Results
                && ctx.result == ResultPosture::Rows
                && !model.plan.is_visible()
        }
        Action::OpenResultControls
        | Action::NarrowColumn
        | Action::WidenColumn
        | Action::ToggleColumnStats
        | Action::JumpToResultColumn
        | Action::SortResultColumn
        | Action::ToggleFreezeFirstColumn
        | Action::ResetResultView => {
            ctx.focus == Focus::Results
                && !model.plan.is_visible()
                && model
                    .visible_result()
                    .is_some_and(|set| set.is_available() && !set.columns.is_empty())
        }
        Action::HideResultColumn => {
            ctx.focus == Focus::Results
                && !model.plan.is_visible()
                && model.visible_result().is_some_and(|set| {
                    set.is_available()
                        && model.result_grid.visible_columns(set.columns.len()).len() > 1
                })
        }
        Action::ShowAllResultColumns => {
            ctx.focus == Focus::Results
                && !model.plan.is_visible()
                && !model.result_grid.hidden_columns.is_empty()
                && model
                    .visible_result()
                    .is_some_and(|set| set.is_available() && !set.columns.is_empty())
        }
        Action::JumpToResultRow => {
            ctx.focus == Focus::Results
                && !model.plan.is_visible()
                && !model.displayed_rows().is_empty()
        }
        Action::SaveQuery => ctx.editor_has_text,
        Action::ExportRows => {
            ctx.focus == Focus::Results
                && !model.plan.is_visible()
                && !model.displayed_rows().is_empty()
        }
        Action::OpenQuery | Action::RemoveSavedQuery | Action::PreparePsqlCommand => true,
        Action::EditPsqlArguments => {
            crate::metacommand::editable_argument(model.editor.text()).is_some()
        }
        Action::RemovePsqlCommand => {
            crate::metacommand::removable_command_span(model.editor.text()).is_some()
        }
        Action::ShowDefinition | Action::ShowDependencies => {
            ctx.focus == Focus::Objects && ctx.has_selected_object
        }
        Action::ObjectCollapseAll => {
            ctx.focus == Focus::Objects && model.sidebar_visible && model.tree.has_expanded_nodes()
        }
        Action::ClearObjectFilter => {
            ctx.focus == Focus::Objects && model.sidebar_visible && !model.tree.filter.is_empty()
        }
        Action::ObjectSelectPreview | Action::ObjectCountRows => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, _)| {
                        crate::query::object_sql::is_queryable_relation(obj.kind)
                    })
        }
        Action::ObjectSelectLatest => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, cols)| {
                        crate::query::object_sql::is_queryable_relation(obj.kind)
                            && !cols.is_empty()
                    })
        }
        Action::ObjectColumnDistribution
        | Action::ObjectColumnDistinct
        | Action::ObjectColumnNullCheck
        | Action::ObjectColumnDuplicates
        | Action::ObjectColumnMinMax
        | Action::ObjectColumnLengthStats
        | Action::ObjectColumnPercentiles
        | Action::ObjectColumnWhitespaceCheck
        | Action::ObjectColumnCaseConflicts
        | Action::ObjectColumnCardinality
        | Action::ObjectColumnPatternProfile
        | Action::ObjectColumnEmptyVsNull
        | Action::ObjectColumnNonAscii
        | Action::ObjectColumnRareValues
        | Action::ObjectColumnTopLengths
        | Action::ObjectColumnPrefixDistribution
        | Action::ObjectColumnIndexes => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_column_with_parent()
                    .is_some_and(|(obj, _)| {
                        crate::query::object_sql::is_queryable_relation(obj.kind)
                    })
        }
        Action::ObjectTableVisibilityMap => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, _)| crate::query::object_sql::has_visibility_map(obj.kind))
        }
        Action::ObjectColumnTimeBuckets => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_column_with_parent()
                    .is_some_and(|(obj, column)| {
                        crate::query::object_sql::is_queryable_relation(obj.kind)
                            && crate::query::object_sql::is_temporal_column_type(&column.data_type)
                    })
        }
        Action::ObjectTableSize
        | Action::ObjectSelectSample
        | Action::ObjectTableStats
        | Action::ObjectIndexUsage
        | Action::ObjectAnalyzeTemplate
        | Action::ObjectTableLocks
        | Action::ObjectTableIoStats
        | Action::ObjectTableOptions
        | Action::ObjectTableToast
        | Action::ObjectTableIndexes
        | Action::ObjectTableExtendedStats
        | Action::ObjectTableIndexIo
        | Action::ObjectTableBloatEstimate
        | Action::ObjectTableUnusedIndexes
        | Action::ObjectTableFreezeAge
        | Action::ObjectTableDuplicateIndexes
        | Action::ObjectTableInvalidIndexes
        | Action::ObjectTableColumnStorage
        | Action::ObjectVacuumTemplate => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, _)| crate::query::object_sql::is_sized_relation(obj.kind))
        }
        Action::ObjectTableGrants
        | Action::ObjectTableColumns
        | Action::ObjectTableRules
        | Action::ObjectTableDependencies
        | Action::ObjectTableComments
        | Action::ObjectTableReferencingViews
        | Action::ObjectTableColumnDefaults
        | Action::ObjectTableColumnGrants => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, _)| {
                        crate::query::object_sql::is_queryable_relation(obj.kind)
                    })
        }
        Action::ObjectTableConstraints
        | Action::ObjectTablePolicies
        | Action::ObjectTablePartitions
        | Action::ObjectTableForeignKeys
        | Action::ObjectTableVacuumStatus
        | Action::ObjectTableSequences
        | Action::ObjectTablePublications
        | Action::ObjectTableInheritance
        | Action::ObjectTableReplicaIdentity
        | Action::ObjectTableAutovacuumThresholds
        | Action::ObjectTableUnindexedFks
        | Action::ObjectTableHotUpdates
        | Action::ObjectTableNotValidConstraints
        | Action::ObjectTableDisabledTriggers
        | Action::ObjectTableSeqVsIdxScans
        | Action::ObjectTableCheckConstraints
        | Action::ObjectTableDmlActivity
        | Action::ObjectTableColumnCollations
        | Action::ObjectTableExclusionConstraints
        | Action::ObjectTableGeneratedColumns
        | Action::ObjectTablePartialIndexes => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, _)| crate::query::object_sql::is_table_relation(obj.kind))
        }
        Action::ObjectTableTriggers => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, _)| crate::query::object_sql::is_trigger_relation(obj.kind))
        }
        Action::ObjectCreateIndexTemplate | Action::ObjectColumnStats => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_column_with_parent()
                    .is_some_and(|(obj, _)| crate::query::object_sql::is_sized_relation(obj.kind))
        }
        Action::ObjectInsertTemplate => {
            insert_template_availability(model).is_some_and(|available| available.is_ok())
        }
        Action::ObjectUpdateTemplate => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, cols)| {
                        crate::query::object_sql::is_insertable_relation(obj.kind)
                            && cols
                                .iter()
                                .any(|c| !c.primary_key && !c.requires_default_on_insert)
                    })
        }
        Action::ObjectDeleteTemplate => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(obj, _)| {
                        crate::query::object_sql::is_insertable_relation(obj.kind)
                    })
        }
        Action::ObjectColumnList => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model
                    .tree
                    .selected_object_with_columns()
                    .is_some_and(|(_, cols)| !cols.is_empty())
        }
        Action::ObjectInsertQualifiedName | Action::ObjectCopyQualifiedName => {
            ctx.focus == Focus::Objects
                && !model.phase.is_busy()
                && model.tree.selected_object_with_columns().is_some()
        }
        Action::OpenHistory | Action::ToggleHistoryRecording => {
            ctx.history != HistoryPosture::Disabled
        }
        Action::SchemaDiagram => {
            model.connection.is_ready() || model.completion.catalog().is_some()
        }
        Action::ServerActivity => model.connection.is_ready(),
        Action::SecurityAudit
        | Action::SchemaDiff
        | Action::ImportData
        | Action::RoutineRunner
        | Action::MaintenanceOps
        | Action::QueryPerformance
        | Action::IndexAdvisor
        | Action::WalObservability
        | Action::ConnectionPool
        | Action::DataMasking
        | Action::DataSync
        | Action::SyntheticSeed
        | Action::LogicalReplication
        | Action::ClusterConfig => model.connection.is_ready(),
        Action::DataBrowser => {
            model.connection.is_ready() && crate::app::update::browsable_relation(model).is_some()
        }
        Action::PlanDiff => model.connection.is_ready() && !model.editor.text().trim().is_empty(),
        Action::ResultAnalytics => model.visible_result().is_some(),
        Action::PinResultSnapshot => model
            .visible_result()
            .is_some_and(crate::query::result::ResultSet::is_available),
        Action::CompareResultSnapshot => {
            model.pinned_result.is_some()
                && model
                    .visible_result()
                    .is_some_and(crate::query::result::ResultSet::is_available)
        }
        Action::QueryBench => model.connection.is_ready() && !model.editor.text().trim().is_empty(),
        Action::SchemaSnapshot => model.connection.is_ready(),
        Action::SetSearchPath
        | Action::SetStatementTimeout
        | Action::SetLockTimeout
        | Action::SetIdleInTxTimeout
        | Action::SetSessionTimezone
        | Action::SetApplicationName
        | Action::SetSessionRole
        | Action::SetWorkMem
        | Action::SetSessionJit
        | Action::SetEnableSeqscan
        | Action::SetEnableIndexscan
        | Action::SetEnableIndexonlyscan
        | Action::SetEnableBitmapscan
        | Action::SetEnableSort
        | Action::SetEnableHashagg
        | Action::SetEnableMergejoin
        | Action::SetEnableHashjoin
        | Action::SetEnableNestloop
        | Action::SetEnableMaterial
        | Action::SetEnableMemoize
        | Action::SetEnableIncrementalSort
        | Action::SetEnableGathermerge
        | Action::SetEnableParallelHash
        | Action::SetEnablePartitionPruning
        | Action::SetParallelWorkers
        | Action::SetJoinCollapseLimit
        | Action::SetFromCollapseLimit
        | Action::SetEnableParallelAppend
        | Action::SetEnablePartitionwiseJoin
        | Action::SetEnablePartitionwiseAggregate
        | Action::SetGeqoThreshold
        | Action::SetEnableTidscan
        | Action::SetEnableAsyncAppend
        | Action::SetGeqo
        | Action::SetDefaultStatisticsTarget
        | Action::SetMaintenanceWorkMem
        | Action::SetEffectiveCacheSize
        | Action::SetSeqPageCost
        | Action::SetRandomPageCost
        | Action::SetPlanCacheMode
        | Action::SetConstraintExclusion
        | Action::SetParallelLeaderParticipation
        | Action::SetHashMemMultiplier
        | Action::SetCpuTupleCost
        | Action::SetParallelSetupCost
        | Action::SetParallelTupleCost
        | Action::SetJitAboveCost
        | Action::SetCpuIndexTupleCost
        | Action::SetCpuOperatorCost
        | Action::SetJitInlineAboveCost
        | Action::SetJitOptimizeAboveCost
        | Action::SetMinParallelTableScanSize
        | Action::SetMinParallelIndexScanSize
        | Action::SetCursorTupleFraction
        | Action::SetGeqoEffort
        | Action::SetJitExpressions
        | Action::SetJitTupleDeforming
        | Action::SetGeqoSelectionBias
        | Action::SetGeqoSeed
        | Action::SetSynchronousCommit
        | Action::SetByteaOutput
        | Action::SetIntervalStyle
        | Action::SetExtraFloatDigits
        | Action::SetClientMinMessages
        | Action::SetQuoteAllIdentifiers
        | Action::SetCheckFunctionBodies
        | Action::SetRowSecurity
        | Action::SetDatestyleOrder
        | Action::SetParallelMaintenanceWorkers
        | Action::SetEffectiveIoConcurrency
        | Action::SetVacuumCostDelay
        | Action::ToggleReadOnly
        | Action::SetSessionIsolation
        | Action::BeginTransaction
        | Action::BeginTransactionWithIsolation => {
            model.connection.is_usable()
                && !model.is_tx_or_query_busy()
                && model.transaction == TransactionState::Autocommit
        }
        Action::CommitTransaction => {
            model.connection.is_usable()
                && !model.is_tx_or_query_busy()
                && model.transaction == TransactionState::Open
        }
        Action::RollbackTransaction => {
            model.connection.is_usable()
                && !model.is_tx_or_query_busy()
                && matches!(
                    model.transaction,
                    TransactionState::Open | TransactionState::Failed
                )
        }
        Action::CreateSavepoint => {
            model.connection.is_usable()
                && !model.is_tx_or_query_busy()
                && model.transaction == TransactionState::Open
                && model.savepoints.len() < crate::query::tx::MAX_SAVEPOINTS
        }
        Action::RollbackToSavepoint => {
            model.connection.is_usable()
                && !model.is_tx_or_query_busy()
                && matches!(
                    model.transaction,
                    TransactionState::Open | TransactionState::Failed
                )
        }
        Action::ReleaseSavepoint => {
            model.connection.is_usable()
                && !model.is_tx_or_query_busy()
                && model.transaction == TransactionState::Open
        }
        Action::SqlRunbook => !model.editor.text().trim().is_empty(),
        Action::StopWatch => model.watch.is_some(),
        Action::DeleteForward
        | Action::DeleteWordLeft
        | Action::MoveWord(_)
        | Action::MoveLineStart
        | Action::MoveLineEnd
        | Action::MoveBufferStart
        | Action::MoveBufferEnd
        | Action::MovePage(_) => false,
    }
}

/// The INSERT parameter limit for a selected table with loaded columns.
pub(crate) fn insert_template_availability(model: &Model) -> Option<Result<(), ObjectSqlError>> {
    if model.focus != Focus::Objects || model.phase.is_busy() {
        return None;
    }
    let (object, columns) = model.tree.selected_object_with_columns()?;
    if !object_sql::is_insertable_relation(object.kind) || columns.is_empty() {
        return None;
    }
    // Keep the builder's raw catalogue limit ahead of the prompt limit.
    if columns.len() > object_sql::MAX_OBJECT_SQL_COLUMNS {
        return Some(Ok(()));
    }
    Some(object_sql::insert_template_parameter_count(&columns).map(|_| ()))
}

/// Explains why a currently unavailable action is not listed as immediately
/// actionable. This is used for chord entries that remain searchable so a
/// person can learn the prerequisite instead of meeting a silent no-op.
#[must_use]
pub fn action_prerequisite(model: &Model, action: &Action) -> Option<String> {
    if action_is_available(model, action) {
        return None;
    }
    if let Some(reason) = grid_command_waits_for(model, action) {
        return Some(reason.to_owned());
    }
    let ctx = context(model);
    let connection = match ctx.connection {
        ConnectionPosture::Disconnected => Some("connect first"),
        ConnectionPosture::Connecting => Some("wait for the connection"),
        ConnectionPosture::Lost => Some("reconnect first"),
        ConnectionPosture::Failed => Some("resolve the connection failure first"),
        ConnectionPosture::Connected => None,
    };
    Some(match action {
        Action::RunBuffer | Action::RunStatement => connection
            .map(str::to_owned)
            .or_else(|| (!ctx.editor_has_text).then(|| "type SQL in the editor".to_owned()))
            .or_else(|| {
                model
                    .phase
                    .is_busy()
                    .then(|| "wait for the current query".to_owned())
            })
            .unwrap_or_else(|| {
                if model.is_tx_or_query_busy() {
                    "wait for the current operation to finish"
                } else if crate::query::statements::split(model.editor.text()).is_empty() {
                    "write a SQL statement in the editor first"
                } else {
                    "place the cursor in a SQL statement"
                }
                .to_owned()
            }),
        Action::ExplainPlan | Action::AnalyzePlan => {
            plan_action_prerequisite(model, matches!(action, Action::AnalyzePlan), connection)
        }
        Action::PlanJumpHotspot
        | Action::PlanCollapseAll
        | Action::CopyPlanSummary
        | Action::CopyPlanNode
        | Action::CopyPlanMarkdown
        | Action::CopyPlanJson
        | Action::CopyPlanCsv
        | Action::CopyPlanTsv
        | Action::CopyPlanYaml
        | Action::CopyPlanNdjson
        | Action::CopyPlanMermaid
        | Action::CopyPlanDot
        | Action::CopyPlanToml
        | Action::CopyPlanXml
        | Action::CopyPlanHtml
        | Action::CopyPlanAscii
        | Action::CopyPlanTree => "a ready query plan".to_owned(),
        Action::PlanExpandAll => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "at least one collapsed query plan branch".to_owned()
            }
        }
        Action::PlanJumpEstimateMismatch => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node with a row-estimate mismatch".to_owned()
            }
        }
        Action::PlanJumpSeqScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node performing a Seq Scan".to_owned()
            }
        }
        Action::PlanJumpNestedLoop => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node performing a Nested Loop".to_owned()
            }
        }
        Action::PlanJumpIndexScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node performing an index scan".to_owned()
            }
        }
        Action::PlanJumpParallel => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a parallel query plan node".to_owned()
            }
        }
        Action::PlanJumpSort => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Sort or Incremental Sort query plan node".to_owned()
            }
        }
        Action::PlanJumpHash => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Hash, Hash Join, or HashAggregate query plan node".to_owned()
            }
        }
        Action::PlanJumpBufferRead => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node with buffer reads".to_owned()
            }
        }
        Action::PlanJumpCte => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a CTE or subplan query plan node".to_owned()
            }
        }
        Action::PlanJumpBitmapScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a bitmap scan query plan node".to_owned()
            }
        }
        Action::PlanJumpAggregate => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "an aggregate or window query plan node".to_owned()
            }
        }
        Action::PlanJumpMergeJoin => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Merge Join query plan node".to_owned()
            }
        }
        Action::PlanJumpMaterialize => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Materialize or Memoize query plan node".to_owned()
            }
        }
        Action::PlanJumpAppend => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "an Append or Recursive Union query plan node".to_owned()
            }
        }
        Action::PlanJumpLimit => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Limit query plan node".to_owned()
            }
        }
        Action::PlanJumpModifyTable => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a ModifyTable or LockRows query plan node".to_owned()
            }
        }
        Action::PlanJumpFunctionScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Function Scan, Values Scan, or ProjectSet query plan node".to_owned()
            }
        }
        Action::PlanJumpTidScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Tid Scan or Tid Range Scan query plan node".to_owned()
            }
        }
        Action::PlanJumpWindow => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a WindowAgg query plan node".to_owned()
            }
        }
        Action::PlanJumpMultiLoop => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node with Actual Loops > 1".to_owned()
            }
        }
        Action::PlanJumpSubqueryScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Subquery Scan query plan node".to_owned()
            }
        }
        Action::PlanJumpSetOp => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a SetOp query plan node".to_owned()
            }
        }
        Action::PlanJumpLockRows => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a LockRows query plan node".to_owned()
            }
        }
        Action::PlanJumpValuesScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Values Scan query plan node".to_owned()
            }
        }
        Action::PlanJumpUnique => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Unique query plan node".to_owned()
            }
        }
        Action::PlanJumpResult => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Result query plan node".to_owned()
            }
        }
        Action::PlanJumpProjectSet => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a ProjectSet query plan node".to_owned()
            }
        }
        Action::PlanJumpRecursiveUnion => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Recursive Union query plan node".to_owned()
            }
        }
        Action::PlanJumpWorkTableScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a WorkTable Scan query plan node".to_owned()
            }
        }
        Action::PlanJumpSampleScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Sample Scan query plan node".to_owned()
            }
        }
        Action::PlanJumpTableFunction => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Table Function Scan query plan node".to_owned()
            }
        }
        Action::PlanJumpGroup => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Group query plan node".to_owned()
            }
        }
        Action::PlanJumpMemoize => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Memoize query plan node".to_owned()
            }
        }
        Action::PlanJumpIncrementalSort => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "an Incremental Sort query plan node".to_owned()
            }
        }
        Action::PlanJumpSubplan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a SubPlan or InitPlan query plan node".to_owned()
            }
        }
        Action::PlanJumpIndexOnlyScan => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "an Index Only Scan query plan node".to_owned()
            }
        }
        Action::PlanJumpGather => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Gather or Gather Merge query plan node".to_owned()
            }
        }
        Action::PlanJumpMergeAppend => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Merge Append query plan node".to_owned()
            }
        }
        Action::PlanJumpAntiJoin => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "an Anti Join query plan node".to_owned()
            }
        }
        Action::PlanJumpSemiJoin => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Semi Join query plan node".to_owned()
            }
        }
        Action::PlanJumpOuterJoin => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "an Outer Join query plan node".to_owned()
            }
        }
        Action::PlanJumpHeapFetches => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "an Index Only Scan node with heap fetches (EXPLAIN ANALYZE)".to_owned()
            }
        }
        Action::PlanJumpLossyBitmap => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Bitmap Heap Scan node with lossy heap blocks (EXPLAIN ANALYZE)".to_owned()
            }
        }
        Action::PlanJumpWorkerShortfall => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a Gather node that launched fewer workers than planned (EXPLAIN ANALYZE)"
                    .to_owned()
            }
        }
        Action::PlanJumpNeverExecuted => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a never-executed query plan node (EXPLAIN ANALYZE)".to_owned()
            }
        }
        Action::PlanJumpDiskSpill => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node spilling to disk".to_owned()
            }
        }
        Action::PlanJumpFilterDiscard => {
            if model.plan.document().is_none() {
                "a ready query plan".to_owned()
            } else {
                "a query plan node discarding rows by filter".to_owned()
            }
        }
        Action::FormatBuffer => "SQL in the editor".to_owned(),
        Action::OpenConnectionPicker => {
            if model.connection_profiles.is_empty() {
                "add a named profile to config.toml first".to_owned()
            } else if model
                .query_bench
                .as_ref()
                .is_some_and(|bench| bench.loading)
            {
                "the current benchmark to finish".to_owned()
            } else if model
                .maintenance_ops
                .as_ref()
                .is_some_and(|ops| ops.run.is_some())
            {
                "the current maintenance command to finish".to_owned()
            } else if model.overlay_holds_session() {
                "the current routine call to finish".to_owned()
            } else if model.phase.is_busy() {
                "the current query or plan to finish".to_owned()
            } else {
                "the connection attempt to finish".to_owned()
            }
        }
        Action::Cancel => {
            "a query, benchmark, maintenance command or live routine call must be running"
                .to_owned()
        }
        Action::ToggleErrorDetail => "an error must be visible".to_owned(),
        Action::Dismiss => "a help, filter, or error surface must be open".to_owned(),
        Action::StartFilter => match ctx.focus {
            Focus::Results => "a completed result must be retained".to_owned(),
            Focus::Objects => "the object tree must finish loading".to_owned(),
            Focus::Editor => "focus the Results or Objects pane".to_owned(),
        },
        Action::ReloadObjects => connection
            .map(str::to_owned)
            .unwrap_or_else(|| "the object tree must not already be loading".to_owned()),
        Action::Complete => "focus the editor".to_owned(),
        Action::OpenResultControls
        | Action::ToggleColumnStats
        | Action::JumpToResultColumn
        | Action::SortResultColumn
        | Action::ToggleFreezeFirstColumn
        | Action::ResetResultView => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a retained result with columns".to_owned()
            }
        }
        Action::HideResultColumn => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "at least two visible result columns".to_owned()
            }
        }
        Action::ShowAllResultColumns => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "at least one hidden result column".to_owned()
            }
        }
        Action::JumpToResultRow => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a retained result with visible rows".to_owned()
            }
        }
        Action::NarrowColumn | Action::WidenColumn => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else {
                "a retained result column to resize".to_owned()
            }
        }
        Action::CopyValue
        | Action::InsertCellWhereClause
        | Action::InsertCellNotEqualClause
        | Action::InsertCellIlikeClause
        | Action::InsertCellNotIlikeClause
        | Action::InsertCellIsNotDistinctClause
        | Action::InsertCellIsDistinctClause
        | Action::InsertCellGteClause
        | Action::InsertCellLteClause
        | Action::InsertCellGtClause
        | Action::InsertCellLtClause
        | Action::InsertCellLikeClause
        | Action::InsertCellNotLikeClause
        | Action::InsertCellPrefixClause
        | Action::InsertCellSuffixClause
        | Action::InsertCellIprefixClause
        | Action::InsertCellIsuffixClause
        | Action::InsertCellSqlLiteral
        | Action::FilterBySelectedCell
        | Action::ExcludeBySelectedCell => {
            if ctx.focus != Focus::Results {
                "focus Results on a retained cell".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a selected retained result cell".to_owned()
            }
        }
        Action::FilterColumnNull | Action::FilterColumnNotNull => {
            if ctx.focus != Focus::Results {
                "focus Results on a retained column".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a retained result with visible columns".to_owned()
            }
        }
        Action::ClearResultFilter => {
            if ctx.focus != Focus::Results {
                "focus Results to clear an active filter".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "an active Results filter".to_owned()
            }
        }
        Action::InsertFilterWhereClause => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "an active Results filter".to_owned()
            }
        }
        Action::InsertResultOrderBy => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "an active Results column sort".to_owned()
            }
        }
        Action::InsertColumnInList
        | Action::InsertColumnArrayLiteral
        | Action::InsertColumnAnyClause
        | Action::InsertColumnNotAnyClause
        | Action::InsertColumnUnnestCte
        | Action::InsertColumnValuesCte
        | Action::InsertColumnBetweenClause
        | Action::InsertColumnNotBetweenClause
        | Action::InsertColumnNotInList
        | Action::CopyColumnInList
        | Action::CopyColumnValues
        | Action::CopyColumnDistinctValues
        | Action::CopyColumnJsonArray
        | Action::CopyColumnSqlLiterals
        | Action::CopyColumnMarkdownList
        | Action::CopyColumnStats => {
            if ctx.focus != Focus::Results {
                "focus Results on a retained column".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a retained result column with visible rows".to_owned()
            }
        }
        Action::InsertRowSql
        | Action::InsertRowWhereClause
        | Action::InsertRowJsonbLiteral
        | Action::InsertRowUpdateSql
        | Action::InsertRowDeleteSql
        | Action::InsertRowUpsertSql
        | Action::CopyRowAsJson
        | Action::CopyRowAsCsv
        | Action::CopyRowAsTsv
        | Action::CopyRowAsMarkdown
        | Action::CopyRowAsYaml
        | Action::CopyRowHtml
        | Action::CopyRowToml
        | Action::CopyRowXml
        | Action::CopyRowSqlValues
        | Action::CopyRowAscii
        | Action::CopyRowPsqlExpanded
        | Action::CopyRowCopyStdin => {
            if ctx.focus != Focus::Results {
                "focus Results on a retained row".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a selected retained result row".to_owned()
            }
        }
        Action::CopyTableAsMarkdown
        | Action::CopyTableAsCsv
        | Action::CopyTableAsJson
        | Action::CopyTableAsTsv
        | Action::CopyTableAsNdjson
        | Action::CopyTableAsInsertSql
        | Action::CopyTableValuesCte
        | Action::CopyTableAsYaml
        | Action::CopyTableColumnarJson
        | Action::CopyTableHtml
        | Action::CopyTableSqlValues
        | Action::CopyTableToml
        | Action::CopyTableXml
        | Action::CopyTableAscii
        | Action::CopyTablePsql
        | Action::CopyTablePsqlExpanded
        | Action::CopyTableCopyStdin
        | Action::CopyTableUpsertSql
        | Action::CopyTableTypedValuesCte
        | Action::CopyTableCreateTableSql
        | Action::InsertValuesCte => {
            if ctx.focus != Focus::Results {
                "focus Results on retained rows".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a retained result with visible rows".to_owned()
            }
        }
        Action::InsertResultColumnName | Action::InsertVisibleColumnList => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else {
                "a retained result with columns".to_owned()
            }
        }
        Action::GenerateCellUpdate => {
            if ctx.focus != Focus::Results {
                "focus the Results pane".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if model.plan.is_visible() {
                plan_in_the_way(model).to_owned()
            } else if !model.connection.is_usable() {
                "connect to PostgreSQL first".to_owned()
            } else if model.transaction == TransactionState::Failed {
                "run ROLLBACK first".to_owned()
            } else if model.environment().is_production() {
                "a connection not classified as production".to_owned()
            } else if model.connection.info().is_some_and(|info| info.read_only) {
                "a read-write session".to_owned()
            } else if model.last_sql.is_none() {
                "a retained result with its SELECT source".to_owned()
            } else {
                "a selected retained result cell".to_owned()
            }
        }
        Action::RefreshResult => retained_result_refresh_source(model)
            .err()
            .unwrap_or_else(|| "an eligible retained result".to_owned()),
        Action::ToggleExpandedRow | Action::ToggleInspector => rows_prerequisite(model),
        Action::SaveQuery => "write SQL in the editor first".to_owned(),
        Action::ExportRows => rows_prerequisite(model),
        Action::OpenQuery => "a saved query to open".to_owned(),
        Action::RemoveSavedQuery => "a saved query to remove".to_owned(),
        Action::PreparePsqlCommand => "an available command picker".to_owned(),
        Action::EditPsqlArguments => crate::app::palette::ambiguous_watch_notice(model)
            .unwrap_or("a psql directive with an editable argument")
            .to_owned(),
        Action::RemovePsqlCommand => crate::app::palette::ambiguous_watch_notice(model)
            .unwrap_or(crate::app::palette::PSQL_REMOVAL_UNAVAILABLE)
            .to_owned(),
        Action::ShowDefinition | Action::ShowDependencies => {
            "select an object in the tree first".to_owned()
        }
        Action::ObjectSelectPreview | Action::ObjectCountRows => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a table or view".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table or view in Objects".to_owned()
            }
        }
        Action::ObjectSelectLatest => {
            if ctx.focus != Focus::Objects {
                "focus Objects on an expanded relation".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select an expanded table or view with loaded columns".to_owned()
            }
        }
        Action::ObjectColumnDistribution
        | Action::ObjectColumnDistinct
        | Action::ObjectColumnNullCheck
        | Action::ObjectColumnDuplicates
        | Action::ObjectColumnMinMax
        | Action::ObjectColumnLengthStats
        | Action::ObjectColumnPercentiles
        | Action::ObjectColumnWhitespaceCheck
        | Action::ObjectColumnCaseConflicts
        | Action::ObjectColumnCardinality
        | Action::ObjectColumnPatternProfile
        | Action::ObjectColumnEmptyVsNull
        | Action::ObjectColumnNonAscii
        | Action::ObjectColumnRareValues
        | Action::ObjectColumnTopLengths
        | Action::ObjectColumnPrefixDistribution
        | Action::ObjectColumnIndexes => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a relation column".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a column inside an expanded table or view".to_owned()
            }
        }
        Action::ObjectTableVisibilityMap => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a table or materialized view".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table, partition or materialized view in Objects".to_owned()
            }
        }
        Action::ObjectColumnTimeBuckets => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a relation column".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a date or timestamp column inside an expanded table or view".to_owned()
            }
        }
        Action::ObjectTableSize
        | Action::ObjectSelectSample
        | Action::ObjectTableStats
        | Action::ObjectIndexUsage
        | Action::ObjectAnalyzeTemplate
        | Action::ObjectTableLocks
        | Action::ObjectTableIoStats
        | Action::ObjectTableOptions
        | Action::ObjectTableToast
        | Action::ObjectTableIndexes
        | Action::ObjectTableExtendedStats
        | Action::ObjectTableIndexIo
        | Action::ObjectTableBloatEstimate
        | Action::ObjectTableUnusedIndexes
        | Action::ObjectTableFreezeAge
        | Action::ObjectTableDuplicateIndexes
        | Action::ObjectTableInvalidIndexes
        | Action::ObjectTableColumnStorage
        | Action::ObjectVacuumTemplate => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a table or materialized view".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table or materialized view in Objects".to_owned()
            }
        }
        Action::ObjectTableGrants
        | Action::ObjectTableColumns
        | Action::ObjectTableRules
        | Action::ObjectTableDependencies
        | Action::ObjectTableComments
        | Action::ObjectTableReferencingViews
        | Action::ObjectTableColumnDefaults
        | Action::ObjectTableColumnGrants => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a relation".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table, view, or materialized view in Objects".to_owned()
            }
        }
        Action::ObjectTableConstraints
        | Action::ObjectTablePolicies
        | Action::ObjectTablePartitions
        | Action::ObjectTableForeignKeys
        | Action::ObjectTableVacuumStatus
        | Action::ObjectTableSequences
        | Action::ObjectTablePublications
        | Action::ObjectTableInheritance
        | Action::ObjectTableReplicaIdentity
        | Action::ObjectTableAutovacuumThresholds
        | Action::ObjectTableUnindexedFks
        | Action::ObjectTableHotUpdates
        | Action::ObjectTableNotValidConstraints
        | Action::ObjectTableDisabledTriggers
        | Action::ObjectTableSeqVsIdxScans
        | Action::ObjectTableCheckConstraints
        | Action::ObjectTableDmlActivity
        | Action::ObjectTableColumnCollations
        | Action::ObjectTableExclusionConstraints
        | Action::ObjectTableGeneratedColumns
        | Action::ObjectTablePartialIndexes => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a table or partitioned table".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table or partitioned table in Objects".to_owned()
            }
        }
        Action::ObjectTableTriggers => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a table or view".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table or view in Objects".to_owned()
            }
        }
        Action::ObjectCreateIndexTemplate | Action::ObjectColumnStats => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a table column".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a column inside an expanded table or materialized view".to_owned()
            }
        }
        Action::ObjectCollapseAll => {
            if !model.sidebar_visible {
                "show the Objects tree sidebar".to_owned()
            } else if ctx.focus != Focus::Objects {
                "focus the Objects pane".to_owned()
            } else {
                "at least one expanded branch in Objects".to_owned()
            }
        }
        Action::ClearObjectFilter => {
            if !model.sidebar_visible {
                "show the Objects tree sidebar".to_owned()
            } else if ctx.focus != Focus::Objects {
                "focus the Objects pane".to_owned()
            } else {
                "an active Objects tree filter".to_owned()
            }
        }
        Action::ObjectInsertTemplate => {
            if ctx.focus != Focus::Objects {
                "focus Objects on an expanded table".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else if let Some(Err(reason)) = insert_template_availability(model) {
                format!("{reason}.")
            } else {
                "select an insertable table with loaded columns".to_owned()
            }
        }
        Action::ObjectColumnList => {
            if ctx.focus != Focus::Objects {
                "focus Objects on an expanded relation".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select an expanded table or view with loaded columns".to_owned()
            }
        }
        Action::ObjectUpdateTemplate => {
            if ctx.focus != Focus::Objects {
                "focus Objects on an expanded table".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table with loaded updatable columns".to_owned()
            }
        }
        Action::ObjectDeleteTemplate => {
            if ctx.focus != Focus::Objects {
                "focus Objects on a table".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select a table in Objects".to_owned()
            }
        }
        Action::ObjectInsertQualifiedName | Action::ObjectCopyQualifiedName => {
            if ctx.focus != Focus::Objects {
                "focus Objects on an object".to_owned()
            } else if model.phase.is_busy() {
                "wait for the current query".to_owned()
            } else {
                "select an object in Objects".to_owned()
            }
        }
        Action::OpenHistory | Action::ToggleHistoryRecording => {
            "statement history is off in config.toml".to_owned()
        }
        Action::OpenPalette
        | Action::SwitchTheme
        | Action::OpenSetup
        | Action::ToggleHelp
        | Action::FocusNext
        | Action::ToggleSidebar
        | Action::ShrinkPane
        | Action::GrowPane
        | Action::ZoomPane
        | Action::Quit
        | Action::NewEditorBuffer
        | Action::CloseEditorBuffer
        | Action::NextEditorBuffer
        | Action::PrevEditorBuffer
        | Action::ToggleEditorSplit
        | Action::TogglePinEditorBuffer
        | Action::RenameEditorBuffer
        | Action::SnippetLibrary
        | Action::FindInBuffer
        | Action::ReplaceInBuffer
        | Action::SwitchEditorBuffer => "this surface to close first".to_owned(),
        Action::DuplicateEditorBuffer => {
            format!(
                "close a tab below {} open tabs first",
                crate::buffer::MAX_EDITOR_BUFFERS
            )
        }
        Action::CloseOtherEditorBuffers => "another unpinned editor tab must be open".to_owned(),
        Action::FindNextMatch | Action::FindPrevMatch => {
            "open Find in buffer and enter a query first".to_owned()
        }
        Action::FindToggleCase | Action::FindReplaceCurrent | Action::FindReplaceAll => {
            "open Find or Replace in the editor first".to_owned()
        }
        Action::RestoreSession | Action::DiscardRecovery => {
            "an unrecovered crash session journal".to_owned()
        }
        Action::LintBuffer | Action::StatementOutline | Action::ToggleStatementComment => {
            "write SQL in the editor first".to_owned()
        }
        Action::FormatStatement
        | Action::WrapStatementInCte
        | Action::WrapStatementInCount
        | Action::ToggleStatementLimit
        | Action::ToggleStatementExplain
        | Action::ToggleStatementDistinct
        | Action::ToggleStatementReturning
        | Action::WrapStatementInSubquery
        | Action::WrapStatementInTempTable
        | Action::WrapStatementInJsonAgg
        | Action::WrapStatementInDoBlock
        | Action::WrapStatementInExists
        | Action::WrapStatementInTempView
        | Action::WrapStatementInMaterializedCte
        | Action::ToggleStatementForUpdate
        | Action::WrapStatementInNotMaterializedCte
        | Action::WrapStatementInRowNumber
        | Action::WrapStatementInPrepare
        | Action::ToggleStatementOnConflictDoNothing
        | Action::WrapStatementInNotExists
        | Action::WrapStatementInJsonPretty
        | Action::WrapStatementInExplainJson
        | Action::ToggleStatementFetchFirst
        | Action::WrapStatementInExplainAnalyzeBuffers
        | Action::WrapStatementInRowJson
        | Action::WrapStatementInDistinctCount
        | Action::ToggleStatementOffset
        | Action::WrapStatementInExplainAnalyzeJson
        | Action::WrapStatementInResultChecksum
        | Action::WrapStatementInDeclareCursor
        | Action::ToggleStatementForShare
        | Action::WrapStatementInExplainVerboseSettings
        | Action::WrapStatementInDuplicateRows
        | Action::WrapStatementInTempTableDrop
        | Action::ToggleStatementForNoKeyUpdate
        | Action::WrapStatementInExplainAnalyzeVerbose
        | Action::WrapStatementInSampleRows
        | Action::WrapStatementInDistinctRows
        | Action::ToggleStatementForKeyShare
        | Action::WrapStatementInExplainCostsOff
        | Action::WrapStatementInExplainWal
        | Action::WrapStatementInFirstRow
        | Action::ToggleStatementUnionAll
        | Action::WrapStatementInExplainYaml
        | Action::WrapStatementInExplainNoTiming
        | Action::WrapStatementInExplainXml
        | Action::ToggleStatementNowait
        | Action::WrapStatementInExplainSummary
        | Action::WrapStatementInExplainSettings
        | Action::WrapStatementInExplainVerbose
        | Action::ToggleStatementSkipLocked
        | Action::WrapStatementInExplainBuffers
        | Action::WrapStatementInColumnNulls
        | Action::ToggleStatementIntersectAll
        | Action::ToggleStatementExceptAll
        | Action::ToggleStatementConcurrently
        | Action::ToggleStatementNotValid
        | Action::ToggleStatementIfExists
        | Action::ToggleStatementIfNotExists
        | Action::WrapStatementInTransaction
        | Action::DeleteStatement
        | Action::StripStatementComments
        | Action::MinifyStatement
        | Action::UppercaseStatementKeywords
        | Action::LowercaseStatementKeywords
        | Action::DuplicateStatement
        | Action::CopyStatementSql => "a SQL statement under the cursor".to_owned(),
        Action::Undo | Action::Redo if ctx.focus != Focus::Editor => "focus the editor".to_owned(),
        Action::Undo => "make an edit in this buffer first".to_owned(),
        Action::Redo => "undo an edit in this buffer first".to_owned(),
        Action::ToggleLineComment
        | Action::DuplicateLine
        | Action::MoveLineUp
        | Action::MoveLineDown
        | Action::JumpToLine
        | Action::DeleteLine => "focus the editor".to_owned(),
        Action::NextStatement | Action::PrevStatement => {
            if ctx.focus != Focus::Editor {
                "focus the editor".to_owned()
            } else {
                "write at least one SQL statement in the editor".to_owned()
            }
        }
        Action::Move(_) => "focus a pane with something to move through".to_owned(),
        Action::Activate => {
            if ctx.focus == Focus::Results {
                "a ready plan or retained result".to_owned()
            } else {
                "focus a populated object tree".to_owned()
            }
        }
        Action::SchemaDiagram => "connect to a database first".to_owned(),
        Action::ServerActivity => "connect to a database first".to_owned(),
        Action::SecurityAudit
        | Action::SchemaDiff
        | Action::ImportData
        | Action::RoutineRunner
        | Action::MaintenanceOps
        | Action::QueryPerformance
        | Action::IndexAdvisor
        | Action::WalObservability
        | Action::ConnectionPool
        | Action::DataMasking
        | Action::DataSync
        | Action::SyntheticSeed
        | Action::LogicalReplication
        | Action::ClusterConfig
        | Action::SchemaSnapshot => "connect to a database first".to_owned(),
        Action::DataBrowser => if model.connection.is_ready() {
            "select a table or view in the tree first"
        } else {
            "connect to a database first"
        }
        .to_owned(),
        Action::SetSearchPath
        | Action::SetStatementTimeout
        | Action::SetLockTimeout
        | Action::SetIdleInTxTimeout
        | Action::SetSessionTimezone
        | Action::SetApplicationName
        | Action::SetSessionRole
        | Action::SetWorkMem
        | Action::SetSessionJit
        | Action::SetEnableSeqscan
        | Action::SetEnableIndexscan
        | Action::SetEnableIndexonlyscan
        | Action::SetEnableBitmapscan
        | Action::SetEnableSort
        | Action::SetEnableHashagg
        | Action::SetEnableMergejoin
        | Action::SetEnableHashjoin
        | Action::SetEnableNestloop
        | Action::SetEnableMaterial
        | Action::SetEnableMemoize
        | Action::SetEnableIncrementalSort
        | Action::SetEnableGathermerge
        | Action::SetEnableParallelHash
        | Action::SetEnablePartitionPruning
        | Action::SetParallelWorkers
        | Action::SetJoinCollapseLimit
        | Action::SetFromCollapseLimit
        | Action::SetEnableParallelAppend
        | Action::SetEnablePartitionwiseJoin
        | Action::SetEnablePartitionwiseAggregate
        | Action::SetGeqoThreshold
        | Action::SetEnableTidscan
        | Action::SetEnableAsyncAppend
        | Action::SetGeqo
        | Action::SetDefaultStatisticsTarget
        | Action::SetMaintenanceWorkMem
        | Action::SetEffectiveCacheSize
        | Action::SetSeqPageCost
        | Action::SetRandomPageCost
        | Action::SetPlanCacheMode
        | Action::SetConstraintExclusion
        | Action::SetParallelLeaderParticipation
        | Action::SetHashMemMultiplier
        | Action::SetCpuTupleCost
        | Action::SetParallelSetupCost
        | Action::SetParallelTupleCost
        | Action::SetJitAboveCost
        | Action::SetCpuIndexTupleCost
        | Action::SetCpuOperatorCost
        | Action::SetJitInlineAboveCost
        | Action::SetJitOptimizeAboveCost
        | Action::SetMinParallelTableScanSize
        | Action::SetMinParallelIndexScanSize
        | Action::SetCursorTupleFraction
        | Action::SetGeqoEffort
        | Action::SetJitExpressions
        | Action::SetJitTupleDeforming
        | Action::SetGeqoSelectionBias
        | Action::SetGeqoSeed
        | Action::SetSynchronousCommit
        | Action::SetByteaOutput
        | Action::SetIntervalStyle
        | Action::SetExtraFloatDigits
        | Action::SetClientMinMessages
        | Action::SetQuoteAllIdentifiers
        | Action::SetCheckFunctionBodies
        | Action::SetRowSecurity
        | Action::SetDatestyleOrder
        | Action::SetParallelMaintenanceWorkers
        | Action::SetEffectiveIoConcurrency
        | Action::SetVacuumCostDelay
        | Action::ToggleReadOnly
        | Action::SetSessionIsolation => {
            if let Some(reason) = connection {
                reason.to_owned()
            } else if model.is_tx_or_query_busy() {
                "wait for the current operation to finish".to_owned()
            } else if model.transaction == TransactionState::Failed {
                "transaction failed; run ROLLBACK first".to_owned()
            } else if model.transaction == TransactionState::Unknown {
                "transaction state not confirmed; run any statement first".to_owned()
            } else {
                "end the active transaction (COMMIT or ROLLBACK) first".to_owned()
            }
        }
        Action::BeginTransaction | Action::BeginTransactionWithIsolation => {
            if let Some(reason) = connection {
                reason.to_owned()
            } else if model.is_tx_or_query_busy() {
                "wait for the current operation to finish".to_owned()
            } else if model.transaction == TransactionState::Failed {
                "run ROLLBACK or Rollback to savepoint first".to_owned()
            } else {
                "already inside a transaction (or state unknown)".to_owned()
            }
        }
        Action::CommitTransaction => {
            if let Some(reason) = connection {
                reason.to_owned()
            } else if model.is_tx_or_query_busy() {
                "wait for the current operation to finish".to_owned()
            } else if model.transaction == TransactionState::Failed {
                "transaction failed; run ROLLBACK or Rollback to savepoint".to_owned()
            } else {
                "start a transaction with BEGIN first".to_owned()
            }
        }
        Action::RollbackTransaction => {
            if let Some(reason) = connection {
                reason.to_owned()
            } else if model.is_tx_or_query_busy() {
                "wait for the current operation to finish".to_owned()
            } else {
                "no open or failed transaction to roll back".to_owned()
            }
        }
        Action::CreateSavepoint => {
            if let Some(reason) = connection {
                reason.to_owned()
            } else if model.is_tx_or_query_busy() {
                "wait for the current operation to finish".to_owned()
            } else if model.transaction == TransactionState::Failed {
                "transaction failed; run ROLLBACK or Rollback to savepoint first".to_owned()
            } else if model.transaction != TransactionState::Open {
                "start a transaction with BEGIN before creating a savepoint".to_owned()
            } else {
                format!(
                    "savepoint stack is full ({} maximum)",
                    crate::query::tx::MAX_SAVEPOINTS
                )
            }
        }
        Action::RollbackToSavepoint => {
            if let Some(reason) = connection {
                reason.to_owned()
            } else if model.is_tx_or_query_busy() {
                "wait for the current operation to finish".to_owned()
            } else {
                "start a transaction with BEGIN before rolling back to a savepoint".to_owned()
            }
        }
        Action::ReleaseSavepoint => {
            if let Some(reason) = connection {
                reason.to_owned()
            } else if model.is_tx_or_query_busy() {
                "wait for the current operation to finish".to_owned()
            } else if model.transaction == TransactionState::Failed {
                "transaction failed; run ROLLBACK or Rollback to savepoint first".to_owned()
            } else {
                "start a transaction with BEGIN before releasing a savepoint".to_owned()
            }
        }
        Action::PlanDiff | Action::QueryBench => {
            if !model.connection.is_ready() {
                "connect to a database first".to_owned()
            } else {
                "write at least one SQL query in the editor first".to_owned()
            }
        }
        Action::SqlRunbook => "write SQL in the editor first".to_owned(),
        Action::ResultAnalytics => "run a query that produces rows first".to_owned(),
        Action::PinResultSnapshot => {
            "run a query that produces an available retained result first".to_owned()
        }
        Action::CompareResultSnapshot => {
            if model.pinned_result.is_none() {
                "pin a baseline result snapshot first".to_owned()
            } else {
                "run a query that produces an available retained result to compare".to_owned()
            }
        }
        Action::StopWatch => "no psql \\watch loop is running".to_owned(),
        Action::BeginPrefix
        | Action::Insert(_)
        | Action::Backspace
        | Action::DeleteForward
        | Action::DeleteWordLeft
        | Action::MoveWord(_)
        | Action::MoveLineStart
        | Action::MoveLineEnd
        | Action::MoveBufferStart
        | Action::MoveBufferEnd
        | Action::MovePage(_) => "a different active surface".to_owned(),
    })
}

/// Groups an action by the intent a person would search for.
#[must_use]
pub const fn palette_group(action: &Action) -> &'static str {
    match action {
        Action::RunBuffer
        | Action::RunStatement
        | Action::ExplainPlan
        | Action::AnalyzePlan
        | Action::FormatBuffer
        | Action::Undo
        | Action::Redo
        | Action::Complete
        | Action::SaveQuery
        | Action::PreparePsqlCommand
        | Action::EditPsqlArguments
        | Action::RemovePsqlCommand
        | Action::NewEditorBuffer
        | Action::CloseEditorBuffer
        | Action::NextEditorBuffer
        | Action::PrevEditorBuffer
        | Action::ToggleEditorSplit
        | Action::TogglePinEditorBuffer
        | Action::RenameEditorBuffer
        | Action::FindInBuffer
        | Action::ReplaceInBuffer
        | Action::FindNextMatch
        | Action::FindPrevMatch
        | Action::FindToggleCase
        | Action::FindReplaceCurrent
        | Action::FindReplaceAll
        | Action::ToggleLineComment
        | Action::DuplicateLine
        | Action::MoveLineUp
        | Action::MoveLineDown
        | Action::JumpToLine
        | Action::NextStatement
        | Action::PrevStatement
        | Action::DeleteLine
        | Action::SwitchEditorBuffer
        | Action::DuplicateEditorBuffer
        | Action::CloseOtherEditorBuffers
        | Action::StatementOutline
        | Action::FormatStatement
        | Action::ToggleStatementComment
        | Action::WrapStatementInCte
        | Action::WrapStatementInCount
        | Action::ToggleStatementLimit
        | Action::ToggleStatementExplain
        | Action::ToggleStatementDistinct
        | Action::ToggleStatementReturning
        | Action::WrapStatementInSubquery
        | Action::WrapStatementInTempTable
        | Action::WrapStatementInJsonAgg
        | Action::WrapStatementInDoBlock
        | Action::WrapStatementInExists
        | Action::WrapStatementInTempView
        | Action::WrapStatementInMaterializedCte
        | Action::ToggleStatementForUpdate
        | Action::WrapStatementInNotMaterializedCte
        | Action::WrapStatementInRowNumber
        | Action::WrapStatementInPrepare
        | Action::ToggleStatementOnConflictDoNothing
        | Action::WrapStatementInNotExists
        | Action::WrapStatementInJsonPretty
        | Action::WrapStatementInExplainJson
        | Action::ToggleStatementFetchFirst
        | Action::WrapStatementInExplainAnalyzeBuffers
        | Action::WrapStatementInRowJson
        | Action::WrapStatementInDistinctCount
        | Action::ToggleStatementOffset
        | Action::WrapStatementInExplainAnalyzeJson
        | Action::WrapStatementInResultChecksum
        | Action::WrapStatementInDeclareCursor
        | Action::ToggleStatementForShare
        | Action::WrapStatementInExplainVerboseSettings
        | Action::WrapStatementInDuplicateRows
        | Action::WrapStatementInTempTableDrop
        | Action::ToggleStatementForNoKeyUpdate
        | Action::WrapStatementInExplainAnalyzeVerbose
        | Action::WrapStatementInSampleRows
        | Action::WrapStatementInDistinctRows
        | Action::ToggleStatementForKeyShare
        | Action::WrapStatementInExplainCostsOff
        | Action::WrapStatementInExplainWal
        | Action::WrapStatementInFirstRow
        | Action::ToggleStatementUnionAll
        | Action::WrapStatementInExplainYaml
        | Action::WrapStatementInExplainNoTiming
        | Action::WrapStatementInExplainXml
        | Action::ToggleStatementNowait
        | Action::WrapStatementInExplainSummary
        | Action::WrapStatementInExplainSettings
        | Action::WrapStatementInExplainVerbose
        | Action::ToggleStatementSkipLocked
        | Action::WrapStatementInExplainBuffers
        | Action::WrapStatementInColumnNulls
        | Action::ToggleStatementIntersectAll
        | Action::ToggleStatementExceptAll
        | Action::ToggleStatementConcurrently
        | Action::ToggleStatementNotValid
        | Action::ToggleStatementIfExists
        | Action::ToggleStatementIfNotExists
        | Action::WrapStatementInTransaction
        | Action::DeleteStatement
        | Action::StripStatementComments
        | Action::MinifyStatement
        | Action::UppercaseStatementKeywords
        | Action::LowercaseStatementKeywords
        | Action::DuplicateStatement
        | Action::CopyStatementSql
        | Action::SqlRunbook => "Editor",
        Action::OpenResultControls
        | Action::JumpToResultColumn
        | Action::JumpToResultRow
        | Action::SortResultColumn
        | Action::ToggleFreezeFirstColumn
        | Action::ResetResultView
        | Action::HideResultColumn
        | Action::ShowAllResultColumns
        | Action::ToggleColumnStats
        | Action::NarrowColumn
        | Action::WidenColumn
        | Action::CopyValue
        | Action::CopyRowAsJson
        | Action::InsertRowSql
        | Action::CopyRowAsCsv
        | Action::CopyRowAsTsv
        | Action::CopyRowAsMarkdown
        | Action::CopyTableAsMarkdown
        | Action::CopyTableAsCsv
        | Action::CopyTableAsJson
        | Action::CopyTableAsTsv
        | Action::CopyTableAsNdjson
        | Action::CopyTableAsInsertSql
        | Action::CopyColumnValues
        | Action::CopyColumnDistinctValues
        | Action::CopyColumnStats
        | Action::CopyTableValuesCte
        | Action::CopyTableAsYaml
        | Action::CopyTableColumnarJson
        | Action::CopyTableHtml
        | Action::CopyTableSqlValues
        | Action::CopyTableToml
        | Action::CopyTableXml
        | Action::CopyTableAscii
        | Action::CopyTablePsql
        | Action::CopyTablePsqlExpanded
        | Action::CopyTableCopyStdin
        | Action::CopyTableUpsertSql
        | Action::CopyTableTypedValuesCte
        | Action::CopyTableCreateTableSql
        | Action::CopyColumnJsonArray
        | Action::CopyColumnSqlLiterals
        | Action::CopyColumnMarkdownList
        | Action::CopyRowAsYaml
        | Action::CopyRowHtml
        | Action::CopyRowToml
        | Action::CopyRowXml
        | Action::CopyRowSqlValues
        | Action::CopyRowAscii
        | Action::CopyRowPsqlExpanded
        | Action::CopyRowCopyStdin
        | Action::InsertValuesCte
        | Action::InsertResultColumnName
        | Action::InsertVisibleColumnList
        | Action::FilterBySelectedCell
        | Action::ExcludeBySelectedCell
        | Action::FilterColumnNull
        | Action::FilterColumnNotNull
        | Action::ClearResultFilter
        | Action::InsertCellWhereClause
        | Action::InsertCellNotEqualClause
        | Action::InsertCellIlikeClause
        | Action::InsertCellNotIlikeClause
        | Action::InsertCellIsNotDistinctClause
        | Action::InsertCellIsDistinctClause
        | Action::InsertCellGteClause
        | Action::InsertCellLteClause
        | Action::InsertCellGtClause
        | Action::InsertCellLtClause
        | Action::InsertCellLikeClause
        | Action::InsertCellNotLikeClause
        | Action::InsertCellPrefixClause
        | Action::InsertCellSuffixClause
        | Action::InsertCellIprefixClause
        | Action::InsertCellIsuffixClause
        | Action::InsertRowWhereClause
        | Action::InsertRowJsonbLiteral
        | Action::InsertRowUpdateSql
        | Action::InsertRowDeleteSql
        | Action::InsertRowUpsertSql
        | Action::InsertFilterWhereClause
        | Action::InsertResultOrderBy
        | Action::InsertCellSqlLiteral
        | Action::InsertColumnInList
        | Action::InsertColumnArrayLiteral
        | Action::InsertColumnAnyClause
        | Action::InsertColumnNotAnyClause
        | Action::InsertColumnUnnestCte
        | Action::InsertColumnValuesCte
        | Action::InsertColumnBetweenClause
        | Action::InsertColumnNotBetweenClause
        | Action::InsertColumnNotInList
        | Action::CopyColumnInList
        | Action::GenerateCellUpdate
        | Action::RefreshResult
        | Action::ToggleExpandedRow
        | Action::ToggleInspector
        | Action::PlanJumpHotspot
        | Action::PlanJumpEstimateMismatch
        | Action::PlanJumpSeqScan
        | Action::PlanJumpNestedLoop
        | Action::PlanJumpIndexScan
        | Action::PlanJumpParallel
        | Action::PlanJumpSort
        | Action::PlanJumpHash
        | Action::PlanJumpBufferRead
        | Action::PlanJumpCte
        | Action::PlanJumpBitmapScan
        | Action::PlanJumpAggregate
        | Action::PlanJumpMergeJoin
        | Action::PlanJumpMaterialize
        | Action::PlanJumpAppend
        | Action::PlanJumpLimit
        | Action::PlanJumpModifyTable
        | Action::PlanJumpFunctionScan
        | Action::PlanJumpTidScan
        | Action::PlanJumpWindow
        | Action::PlanJumpMultiLoop
        | Action::PlanJumpSubqueryScan
        | Action::PlanJumpSetOp
        | Action::PlanJumpLockRows
        | Action::PlanJumpValuesScan
        | Action::PlanJumpUnique
        | Action::PlanJumpResult
        | Action::PlanJumpProjectSet
        | Action::PlanJumpRecursiveUnion
        | Action::PlanJumpWorkTableScan
        | Action::PlanJumpSampleScan
        | Action::PlanJumpTableFunction
        | Action::PlanJumpGroup
        | Action::PlanJumpMemoize
        | Action::PlanJumpIncrementalSort
        | Action::PlanJumpSubplan
        | Action::PlanJumpIndexOnlyScan
        | Action::PlanJumpGather
        | Action::PlanJumpMergeAppend
        | Action::PlanJumpAntiJoin
        | Action::PlanJumpSemiJoin
        | Action::PlanJumpOuterJoin
        | Action::PlanJumpHeapFetches
        | Action::PlanJumpLossyBitmap
        | Action::PlanJumpWorkerShortfall
        | Action::PlanJumpNeverExecuted
        | Action::PlanJumpDiskSpill
        | Action::PlanJumpFilterDiscard
        | Action::PlanExpandAll
        | Action::PlanCollapseAll
        | Action::CopyPlanSummary
        | Action::CopyPlanNode
        | Action::CopyPlanMarkdown
        | Action::CopyPlanJson
        | Action::CopyPlanCsv
        | Action::CopyPlanTsv
        | Action::CopyPlanYaml
        | Action::CopyPlanNdjson
        | Action::CopyPlanMermaid
        | Action::CopyPlanDot
        | Action::CopyPlanToml
        | Action::CopyPlanXml
        | Action::CopyPlanHtml
        | Action::CopyPlanAscii
        | Action::CopyPlanTree
        | Action::ExportRows => "Results",
        Action::StartFilter
        | Action::ReloadObjects
        | Action::ObjectCollapseAll
        | Action::ClearObjectFilter
        | Action::ShowDefinition
        | Action::ShowDependencies
        | Action::ObjectSelectPreview
        | Action::ObjectSelectLatest
        | Action::ObjectColumnDistribution
        | Action::ObjectColumnDistinct
        | Action::ObjectTableSize
        | Action::ObjectTableStats
        | Action::ObjectIndexUsage
        | Action::ObjectColumnNullCheck
        | Action::ObjectAnalyzeTemplate
        | Action::ObjectColumnDuplicates
        | Action::ObjectTableLocks
        | Action::ObjectTableConstraints
        | Action::ObjectTableTriggers
        | Action::ObjectTablePolicies
        | Action::ObjectTableGrants
        | Action::ObjectTableIoStats
        | Action::ObjectTablePartitions
        | Action::ObjectColumnStats
        | Action::ObjectTableForeignKeys
        | Action::ObjectTableOptions
        | Action::ObjectTableToast
        | Action::ObjectColumnMinMax
        | Action::ObjectTableIndexes
        | Action::ObjectTableVacuumStatus
        | Action::ObjectTableColumns
        | Action::ObjectColumnLengthStats
        | Action::ObjectTableRules
        | Action::ObjectTableSequences
        | Action::ObjectTableDependencies
        | Action::ObjectColumnPercentiles
        | Action::ObjectTablePublications
        | Action::ObjectTableExtendedStats
        | Action::ObjectTableIndexIo
        | Action::ObjectColumnWhitespaceCheck
        | Action::ObjectTableInheritance
        | Action::ObjectTableComments
        | Action::ObjectTableReferencingViews
        | Action::ObjectColumnCaseConflicts
        | Action::ObjectTableReplicaIdentity
        | Action::ObjectTableColumnDefaults
        | Action::ObjectTableBloatEstimate
        | Action::ObjectColumnCardinality
        | Action::ObjectTableAutovacuumThresholds
        | Action::ObjectTableUnusedIndexes
        | Action::ObjectTableColumnGrants
        | Action::ObjectColumnPatternProfile
        | Action::ObjectTableFreezeAge
        | Action::ObjectTableDuplicateIndexes
        | Action::ObjectTableUnindexedFks
        | Action::ObjectColumnEmptyVsNull
        | Action::ObjectTableInvalidIndexes
        | Action::ObjectTableHotUpdates
        | Action::ObjectTableColumnStorage
        | Action::ObjectColumnNonAscii
        | Action::ObjectTableNotValidConstraints
        | Action::ObjectTableDisabledTriggers
        | Action::ObjectTableSeqVsIdxScans
        | Action::ObjectColumnRareValues
        | Action::ObjectTableCheckConstraints
        | Action::ObjectTableDmlActivity
        | Action::ObjectTableColumnCollations
        | Action::ObjectColumnTopLengths
        | Action::ObjectTableExclusionConstraints
        | Action::ObjectTableGeneratedColumns
        | Action::ObjectTablePartialIndexes
        | Action::ObjectColumnPrefixDistribution
        | Action::ObjectSelectSample
        | Action::ObjectColumnIndexes
        | Action::ObjectTableVisibilityMap
        | Action::ObjectColumnTimeBuckets
        | Action::ObjectVacuumTemplate
        | Action::ObjectCreateIndexTemplate
        | Action::ObjectCountRows
        | Action::ObjectInsertTemplate
        | Action::ObjectUpdateTemplate
        | Action::ObjectDeleteTemplate
        | Action::ObjectColumnList
        | Action::ObjectInsertQualifiedName
        | Action::ObjectCopyQualifiedName
        | Action::SchemaDiagram => "Objects",
        Action::OpenQuery
        | Action::RemoveSavedQuery
        | Action::OpenHistory
        | Action::ToggleHistoryRecording
        | Action::SnippetLibrary
        | Action::RestoreSession
        | Action::DiscardRecovery
        | Action::LintBuffer => "Files/History",
        Action::OpenConnectionPicker
        | Action::SwitchTheme
        | Action::OpenSetup
        | Action::ServerActivity
        | Action::SecurityAudit
        | Action::SchemaDiff
        | Action::ImportData
        | Action::RoutineRunner
        | Action::MaintenanceOps
        | Action::QueryPerformance
        | Action::IndexAdvisor
        | Action::WalObservability
        | Action::ConnectionPool
        | Action::DataMasking
        | Action::DataSync
        | Action::SyntheticSeed
        | Action::LogicalReplication
        | Action::ClusterConfig
        | Action::DataBrowser
        | Action::PlanDiff
        | Action::QueryBench
        | Action::SchemaSnapshot => "Data",
        Action::StopWatch
        | Action::ResultAnalytics
        | Action::PinResultSnapshot
        | Action::CompareResultSnapshot => "Results",
        Action::Cancel
        | Action::ToggleHelp
        | Action::FocusNext
        | Action::ToggleSidebar
        | Action::ShrinkPane
        | Action::GrowPane
        | Action::ZoomPane
        | Action::Quit
        | Action::OpenPalette
        | Action::BeginPrefix
        | Action::ToggleErrorDetail
        | Action::Dismiss
        | Action::Move(_)
        | Action::Insert(_)
        | Action::Backspace
        | Action::Activate
        | Action::DeleteForward
        | Action::DeleteWordLeft
        | Action::MoveWord(_)
        | Action::MoveLineStart
        | Action::MoveLineEnd
        | Action::MoveBufferStart
        | Action::MoveBufferEnd
        | Action::MovePage(_) => "Session",
        Action::SetSearchPath
        | Action::SetStatementTimeout
        | Action::SetLockTimeout
        | Action::SetIdleInTxTimeout
        | Action::SetSessionTimezone
        | Action::SetApplicationName
        | Action::SetSessionRole
        | Action::SetWorkMem
        | Action::SetSessionJit
        | Action::SetEnableSeqscan
        | Action::SetEnableIndexscan
        | Action::SetEnableIndexonlyscan
        | Action::SetEnableBitmapscan
        | Action::SetEnableSort
        | Action::SetEnableHashagg
        | Action::SetEnableMergejoin
        | Action::SetEnableHashjoin
        | Action::SetEnableNestloop
        | Action::SetEnableMaterial
        | Action::SetEnableMemoize
        | Action::SetEnableIncrementalSort
        | Action::SetEnableGathermerge
        | Action::SetEnableParallelHash
        | Action::SetEnablePartitionPruning
        | Action::SetParallelWorkers
        | Action::SetJoinCollapseLimit
        | Action::SetFromCollapseLimit
        | Action::SetEnableParallelAppend
        | Action::SetEnablePartitionwiseJoin
        | Action::SetEnablePartitionwiseAggregate
        | Action::SetGeqoThreshold
        | Action::SetEnableTidscan
        | Action::SetEnableAsyncAppend
        | Action::SetGeqo
        | Action::SetDefaultStatisticsTarget
        | Action::SetMaintenanceWorkMem
        | Action::SetEffectiveCacheSize
        | Action::SetSeqPageCost
        | Action::SetRandomPageCost
        | Action::SetPlanCacheMode
        | Action::SetConstraintExclusion
        | Action::SetParallelLeaderParticipation
        | Action::SetHashMemMultiplier
        | Action::SetCpuTupleCost
        | Action::SetParallelSetupCost
        | Action::SetParallelTupleCost
        | Action::SetJitAboveCost
        | Action::SetCpuIndexTupleCost
        | Action::SetCpuOperatorCost
        | Action::SetJitInlineAboveCost
        | Action::SetJitOptimizeAboveCost
        | Action::SetMinParallelTableScanSize
        | Action::SetMinParallelIndexScanSize
        | Action::SetCursorTupleFraction
        | Action::SetGeqoEffort
        | Action::SetJitExpressions
        | Action::SetJitTupleDeforming
        | Action::SetGeqoSelectionBias
        | Action::SetGeqoSeed
        | Action::SetSynchronousCommit
        | Action::SetByteaOutput
        | Action::SetIntervalStyle
        | Action::SetExtraFloatDigits
        | Action::SetClientMinMessages
        | Action::SetQuoteAllIdentifiers
        | Action::SetCheckFunctionBodies
        | Action::SetRowSecurity
        | Action::SetDatestyleOrder
        | Action::SetParallelMaintenanceWorkers
        | Action::SetEffectiveIoConcurrency
        | Action::SetVacuumCostDelay
        | Action::ToggleReadOnly
        | Action::SetSessionIsolation
        | Action::BeginTransaction
        | Action::CommitTransaction
        | Action::RollbackTransaction
        | Action::CreateSavepoint
        | Action::RollbackToSavepoint
        | Action::ReleaseSavepoint => "Session",
        Action::BeginTransactionWithIsolation => "Transaction",
    }
}

/// Explains the prerequisites behind an empty or narrowed command palette.
#[must_use]
pub fn palette_note(model: &Model) -> String {
    let ctx = context(model);
    let mut notes = vec![format!("Focus: {}.", ctx.focus.label())];
    match ctx.connection {
        ConnectionPosture::Disconnected => notes.push("Connect before running SQL.".to_owned()),
        ConnectionPosture::Connecting => {
            notes.push("Wait for the connection before running SQL.".to_owned())
        }
        ConnectionPosture::Lost => notes.push("Reconnect before running SQL.".to_owned()),
        ConnectionPosture::Failed => {
            notes.push("Resolve the connection failure before running SQL.".to_owned())
        }
        ConnectionPosture::Connected => {}
    }
    if !ctx.editor_has_text {
        notes.push("Run and save actions need SQL in the editor.".to_owned());
    }
    if matches!(
        ctx.result,
        ResultPosture::None | ResultPosture::NoRows | ResultPosture::FilteredEmpty
    ) {
        notes.push("Result actions need retained rows.".to_owned());
    }
    if ctx.result == ResultPosture::Unavailable {
        notes.push(format!(
            "{}. {}",
            crate::query::result::RETAINED_DATA_UNAVAILABLE,
            crate::query::result::RETAINED_DATA_GUIDANCE
        ));
    }
    if ctx.result == ResultPosture::FailedTransaction {
        notes.push("Run ROLLBACK before sending another query.".to_owned());
    }
    if matches!(
        ctx.objects,
        ObjectPosture::Loading | ObjectPosture::Empty | ObjectPosture::FilteredEmpty
    ) {
        notes.push("Object actions appear after the catalogue has rows.".to_owned());
    }
    if ctx.history == HistoryPosture::Empty {
        notes.push("No history is available until a statement finishes.".to_owned());
    }
    notes.join(" ")
}

fn plan_action_is_available(model: &Model, _analyze: bool) -> bool {
    model.connection.is_usable()
        && !model.is_tx_or_query_busy()
        && model.transaction != TransactionState::Failed
        && current_statement(model).is_some_and(|sql| !is_explain_statement(&sql))
}

fn copy_action_is_available(model: &Model) -> bool {
    if model.focus != Focus::Results || model.phase.is_busy() || model.plan.is_visible() {
        return false;
    }
    let Some(source_row) = model.selected_source_row() else {
        return false;
    };
    model
        .visible_result()
        .filter(|set| set.is_available())
        .is_some_and(|set| {
            model
                .result_grid
                .visible_columns(set.columns.len())
                .contains(&model.selected_column)
                && set
                    .rows
                    .get(source_row)
                    .and_then(|row| row.get(model.selected_column))
                    .is_some()
        })
}

fn cell_update_action_is_available(model: &Model) -> bool {
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.environment().is_production()
        || model.connection.info().is_some_and(|info| info.read_only)
        || !model.connection.is_usable()
        || model.transaction == TransactionState::Failed
        || model.last_sql.is_none()
    {
        return false;
    }
    let Some(source_row) = model.selected_source_row() else {
        return false;
    };
    model
        .visible_result()
        .filter(|set| set.is_available())
        .is_some_and(|set| {
            model
                .result_grid
                .visible_columns(set.columns.len())
                .contains(&model.selected_column)
                && set
                    .rows
                    .get(source_row)
                    .and_then(|row| row.get(model.selected_column))
                    .is_some()
        })
}

/// Whether an action opens, changes or reads the drawing of the result grid.
const fn works_on_result_grid(action: &Action) -> bool {
    matches!(
        action,
        Action::OpenResultControls
            | Action::JumpToResultColumn
            | Action::JumpToResultRow
            | Action::SortResultColumn
            | Action::ToggleFreezeFirstColumn
            | Action::ResetResultView
            | Action::HideResultColumn
            | Action::ShowAllResultColumns
            | Action::ToggleColumnStats
            | Action::NarrowColumn
            | Action::WidenColumn
            | Action::ToggleExpandedRow
    )
}

/// What has to happen before the effect of a grid command can be seen.
pub(crate) fn grid_command_waits_for(model: &Model, action: &Action) -> Option<&'static str> {
    if !works_on_result_grid(action) {
        return None;
    }
    // Expanded rows have no column widths, no frozen column and no summary bar.
    let table_only = matches!(
        action,
        Action::NarrowColumn
            | Action::WidenColumn
            | Action::ToggleFreezeFirstColumn
            | Action::ToggleColumnStats
    );
    hides_result_grid(model).or_else(|| {
        (table_only && model.expanded_row && model.visible_result().is_some())
            .then_some("show the rows as a table first")
    })
}

/// How to get past a query plan on screen. `Esc` does not close one that loads.
fn plan_in_the_way(model: &Model) -> &'static str {
    if model.plan.is_loading() {
        "wait for the query plan"
    } else {
        "close the query plan first"
    }
}

/// What has to happen before the result grid is on screen again.
pub(crate) fn hides_result_grid(model: &Model) -> Option<&'static str> {
    use crate::ui::layout::{pane_geometry, usable_terminal_size};

    let (width, height) = model.size;
    // Rows of the query before stay on screen while the next one runs.
    if model.phase.is_busy() && !model.plan.is_visible() && model.visible_result().is_none() {
        Some("wait for the current query")
    } else if model.plan.is_visible() {
        Some(plan_in_the_way(model))
    } else if model.transaction == TransactionState::Failed && model.is_tx_or_query_busy() {
        Some("wait for the current operation to finish")
    } else if model.transaction == TransactionState::Failed {
        Some("run ROLLBACK first")
    } else if model.error.is_some() {
        Some("close the error first")
    } else if usable_terminal_size(width, height)
        && pane_geometry(model, ratatui::layout::Rect::new(0, 0, width, height))
            .results
            .is_none()
    {
        Some("focus the Results pane")
    } else {
        None
    }
}

/// What a command on the rows of the Results pane still needs.
fn rows_prerequisite(model: &Model) -> String {
    if model.plan.is_visible() {
        plan_in_the_way(model)
    } else if model.visible_result().is_none_or(|set| set.rows.is_empty()) {
        "run a query that returns rows first"
    } else if model.displayed_rows().is_empty() {
        "no row matches the filter"
    } else {
        "focus the Results pane"
    }
    .to_owned()
}

fn plan_action_prerequisite(
    model: &Model,
    analyze: bool,
    connection: Option<&'static str>,
) -> String {
    if let Some(connection) = connection {
        return connection.to_owned();
    }
    if model.phase.is_busy() {
        return "wait for the current query or plan".to_owned();
    }
    if model.is_tx_or_query_busy() {
        return "wait for the current operation to finish".to_owned();
    }
    if model.transaction == TransactionState::Failed {
        return "run ROLLBACK before asking for a plan".to_owned();
    }
    let Some(sql) = current_statement(model) else {
        return "place the cursor in one SQL statement".to_owned();
    };
    if is_explain_statement(&sql) {
        return "place the cursor in the target statement, not an EXPLAIN".to_owned();
    }
    if analyze {
        "the statement must be ready; Analyze plan will ask for confirmation".to_owned()
    } else {
        "the statement must be ready for PostgreSQL".to_owned()
    }
}

fn current_statement(model: &Model) -> Option<String> {
    let source =
        crate::query::error_location::source_at_cursor(model.editor.text(), model.editor.cursor())?;
    let sql = model.editor.text()[source.start..source.end]
        .trim()
        .to_owned();
    (!sql.is_empty() && crate::query::statements::single_statement(&sql).is_some()).then_some(sql)
}

/// Whether the statement is an EXPLAIN already, `EXPLAIN(ANALYZE)` included.
pub(crate) fn is_explain_statement(sql: &str) -> bool {
    let uncommented = crate::query::statements::strip_comments(sql);
    uncommented
        .split(|c: char| c.is_whitespace() || c == '(')
        .find(|word| !word.is_empty())
        .is_some_and(|word| word.eq_ignore_ascii_case("explain"))
}

fn connection_posture(connection: &ConnectionState) -> ConnectionPosture {
    match connection {
        ConnectionState::Disconnected => ConnectionPosture::Disconnected,
        ConnectionState::Connecting { .. } => ConnectionPosture::Connecting,
        ConnectionState::Connected(_) => ConnectionPosture::Connected,
        ConnectionState::Lost { .. } => ConnectionPosture::Lost,
        ConnectionState::Failed(_) => ConnectionPosture::Failed,
    }
}

fn result_posture(model: &Model) -> ResultPosture {
    if model.transaction == TransactionState::Failed {
        return ResultPosture::FailedTransaction;
    }
    if model.phase.is_busy() {
        return ResultPosture::Running;
    }
    let Some(set) = model.visible_result() else {
        return ResultPosture::None;
    };
    if !set.is_available() {
        return ResultPosture::Unavailable;
    }
    if set.rows.is_empty() {
        return ResultPosture::NoRows;
    }
    if !model.result_filter.trim().is_empty() && model.displayed_rows().is_empty() {
        ResultPosture::FilteredEmpty
    } else {
        ResultPosture::Rows
    }
}

fn object_posture(model: &Model) -> ObjectPosture {
    if !model.sidebar_visible {
        return ObjectPosture::Hidden;
    }
    if model.tree.error.is_some() {
        return ObjectPosture::Failed;
    }
    if model.tree.loading && model.tree.roots.is_empty() {
        return ObjectPosture::Loading;
    }
    let rows = model.tree.rows();
    if rows.is_empty() && !model.tree.filter.trim().is_empty() {
        ObjectPosture::FilteredEmpty
    } else if rows.is_empty() {
        ObjectPosture::Empty
    } else {
        ObjectPosture::Populated
    }
}

fn history_posture(model: &Model) -> HistoryPosture {
    if model.history_disabled {
        HistoryPosture::Disabled
    } else if model.history_paused {
        HistoryPosture::Paused
    } else if model.history.is_empty() {
        HistoryPosture::Empty
    } else {
        HistoryPosture::Available
    }
}

fn has_selected_object(model: &Model) -> bool {
    let Some(row) = model.tree.selected_row() else {
        return false;
    };
    model
        .tree
        .node(&row.path)
        .is_some_and(|node| matches!(node.kind, crate::app::tree::NodeKind::Object(_)))
}

#[cfg(test)]
mod tests;
