//! The reducer.
//!
//! One pure function owns every state transition. It performs no I/O, takes no
//! locks, and reads no clock, so every rule below is testable in microseconds and
//! stays true regardless of timing:
//!
//! - A result whose job identity is not the one in flight is discarded. A slow
//!   query that finishes after a newer one cannot overwrite the newer result.
//! - A submitted statement remains cancellation-requested until the server
//!   replies. The runtime can also confirm that it withdrew a queued job.
//! - Statements are never sent on a connection that is not usable.
//! - Nothing is ever re-run automatically.

use crate::app::grid::GridCommand;
use crate::app::list_window;
use crate::app::message::{Action, Direction, Effect, ImportFailure, Message};
use crate::app::palette::Purpose;
mod guided_commands;
mod saved_queries;
use crate::app::model::{
    ConnectingStep, ConnectionState, ExportFormat, Focus, KeyedRowSqlKind, LayoutNotice,
    MetadataLink, Model, ParameterPrompt, PasteNotice, PendingUpdate, QueryPhase, QuitQuestion,
    RowDraft, ScreenOperation, SubmissionSource, UpdateCandidate, UpdateLookup, UpdatePrompt,
};
use crate::platform::ReviewedRemoval;
use crate::query::completion::CompletionScope;
use crate::query::error_location::{self, StatementSource};
use crate::query::result::ExecutionStatus;
use crate::query::statements;

const FILE_CHANGED_REVIEW_NOTE: &str = "File changed. Reopen.";

/// Retire server-bound work after the connection has ended.
///
/// The caller must capture any accepted execution context before calling this:
/// a `ConnectionLost` result may still carry completed prefix statements that
/// belong in the retained result.
fn connection_lost_cleanup(model: &mut Model) {
    let cell_update_in_flight = model.running_cell_update
        || model.update_lookup.is_some()
        || model.update_prompt.is_some()
        || model.pending_update.is_some();
    let refresh_in_flight = model.running_refresh || model.refresh_pending;
    if let Some(info) = model.connection.info() {
        model.connection = ConnectionState::Lost {
            info: Box::new(info.clone()),
        };
    }
    if model.plan.is_loading() {
        let analyzed = model.plan.analyzed();
        model.plan.failed(
            analyzed,
            "the connection was lost while reading the query plan",
            "reconnect and check the session before trying again; nothing was retried",
        );
        model.transaction = crate::query::result::TransactionState::Unknown;
        model.focus = Focus::Results;
    }
    // A benchmark run's report never arrives after the connection is gone, so
    // the overlay stops waiting for it and says why.
    if let Some(bench) = &mut model.query_bench
        && bench.loading
    {
        model.query_bench_request = model.query_bench_request.wrapping_add(1);
        bench.loading = false;
        bench.cancelling = false;
        bench.queued_candidate = None;
        bench.status_message = Some(
            "The connection was lost during the benchmark; its outcome is unknown.".to_owned(),
        );
    }
    // The routine runner's answer may not arrive either. A late one is no
    // longer this request's, so it cannot replace what is said here.
    if let Some(runner) = &mut model.routine_runner
        && runner.executing
    {
        model.routine_runner_request = model.routine_runner_request.wrapping_add(1);
        let status = if runner.live_call {
            "The connection was lost during the routine call, so whether its changes were kept is unknown. Check the data before calling it again."
        } else {
            "The connection was lost before the routine runner got an answer."
        };
        runner.finish(Some(status.to_owned()));
    }
    model.phase = QueryPhase::Idle;
    model.running_for = None;
    model.transaction = crate::query::result::TransactionState::Unknown;
    model.savepoints.clear();
    model.active_tx_isolation = None;
    model.session_isolation = None;
    model.session_timezone = None;
    model.session_application_name = None;
    model.session_role = None;
    model.session_work_mem = None;
    model.session_jit = None;
    model.session_enable_seqscan = None;
    model.session_enable_indexscan = None;
    model.session_enable_hashjoin = None;
    model.session_enable_nestloop = None;
    model.session_parallel_workers = None;
    model.session_random_page_cost = None;
    model.session_enable_bitmapscan = None;
    model.session_enable_mergejoin = None;
    model.session_maintenance_work_mem = None;
    model.session_effective_cache_size = None;
    model.session_enable_indexonlyscan = None;
    model.session_enable_sort = None;
    model.session_enable_hashagg = None;
    model.session_seq_page_cost = None;
    model.session_enable_material = None;
    model.session_enable_memoize = None;
    model.session_enable_incremental_sort = None;
    model.session_join_collapse_limit = None;
    model.session_enable_gathermerge = None;
    model.session_enable_parallel_hash = None;
    model.session_enable_partition_pruning = None;
    model.session_from_collapse_limit = None;
    model.session_enable_parallel_append = None;
    model.session_enable_partitionwise_join = None;
    model.session_enable_partitionwise_aggregate = None;
    model.session_geqo_threshold = None;
    model.session_enable_tidscan = None;
    model.session_enable_async_append = None;
    model.session_geqo = None;
    model.session_default_statistics_target = None;
    model.session_plan_cache_mode = None;
    model.session_constraint_exclusion = None;
    model.session_parallel_leader_participation = None;
    model.session_hash_mem_multiplier = None;
    model.session_cpu_tuple_cost = None;
    model.session_parallel_setup_cost = None;
    model.session_parallel_tuple_cost = None;
    model.session_jit_above_cost = None;
    model.session_cpu_index_tuple_cost = None;
    model.session_cpu_operator_cost = None;
    model.session_jit_inline_above_cost = None;
    model.session_jit_optimize_above_cost = None;
    model.session_min_parallel_table_scan_size = None;
    model.session_min_parallel_index_scan_size = None;
    model.session_cursor_tuple_fraction = None;
    model.session_geqo_effort = None;
    model.session_jit_expressions = None;
    model.session_jit_tuple_deforming = None;
    model.session_geqo_selection_bias = None;
    model.session_geqo_seed = None;
    model.session_synchronous_commit = None;
    model.session_bytea_output = None;
    model.session_intervalstyle = None;
    model.session_extra_float_digits = None;
    model.session_client_min_messages = None;
    model.session_quote_all_identifiers = None;
    model.session_check_function_bodies = None;
    model.session_row_security = None;
    model.session_datestyle = None;
    model.session_parallel_maintenance_workers = None;
    model.session_effective_io_concurrency = None;
    model.session_vacuum_cost_delay = None;
    model.session_isolation_in_flight = false;
    model.tx_control_in_flight = None;
    model.pending_tx_commit = false;
    model.pending_read_only_disable = false;
    model.completion.menu = None;
    model.retire_import();
    model.pending_run = None;
    model.parameter_prompt = None;
    model.pending_plan = None;
    model.running_sql = None;
    model.running_parameterized = false;
    model.running_cell_update = false;
    model.running_source = None;
    model.update_lookup = None;
    model.update_prompt = None;
    model.pending_update = None;
    model.running_refresh = false;
    model.refresh_pending = false;
    model.watch = None;
    model.cell_update_notice = cell_update_in_flight
        .then(|| "The connection was lost; no cell update was retried.".to_owned());
    if refresh_in_flight && !cell_update_in_flight {
        model.refresh_notice = Some(
            "The connection was lost while refreshing; the outcome is unknown and nothing was retried."
                .to_owned(),
        );
    }
}

/// Applies a message to the model and returns the effects to perform.
///
/// Motion is handled around the reduction rather than inside it, so no arm has
/// to remember the input rule. Input settles every transition first, so a key
/// is never delayed or swallowed by one and is still applied in this same
/// reduction. Afterwards, anywhere motion may not play, or while a surface is
/// open that must be painted exactly as it is, everything is settled.
pub fn update(model: &mut Model, message: Message) -> Vec<Effect> {
    if settles_motion(&message) {
        model.motion.settle();
        list_window::settle(model);
    }
    let answers_quit = answers_quit_question(&message);
    if answers_quit && model.quit_question == QuitQuestion::Asked {
        model.quit_question = QuitQuestion::Answering;
    }
    let asked_to_close = model.close_question;
    let said = footer_words(model);
    let answers = result_answers(model);
    let effects = reduce(model, message);
    model.quit_question = match model.quit_question {
        QuitQuestion::Asked if model.quit_stakes().is_none() => QuitQuestion::Outrun,
        QuitQuestion::Answering | QuitQuestion::Outrun if answers_quit => QuitQuestion::Unasked,
        unchanged => unchanged,
    };
    // Only the way back to the command, by its chord or the palette, keeps the question.
    if answers_quit
        && model.close_question == asked_to_close
        && !model.prefix_pending
        && model.palette.is_none()
    {
        model.close_question = None;
    }
    say_new_answers(model, &answers);
    // The footer has room for one message, and draws a paste or a format result
    // before the words of a later key. The newest one is the one to read.
    let says = footer_words(model);
    if says.iter().any(Option::is_some) && says != said {
        model.paste_notice = None;
        model.format_notice = None;
    }
    if !model.allows_motion() || model.holds_motion_still() {
        model.motion.settle();
    }
    effects
}

/// Whether a message is a key, a paste or a click, which answers the question
/// that quitting asked or takes it away.
const fn answers_quit_question(message: &Message) -> bool {
    matches!(
        message,
        Message::Action(_)
            | Message::InputAtSize { .. }
            | Message::Pasted(_)
            | Message::Mouse {
                kind: crate::app::message::MouseKind::Down(_),
                ..
            }
    )
}

/// Asks before the first quit while the user's own work still runs or a draft
/// would be lost, and says whether it asked. The next quit always leaves,
/// whatever the server does.
fn asked_before_quitting(model: &mut Model) -> bool {
    let asks = model.quit_question == QuitQuestion::Unasked && model.quit_stakes().is_some();
    if asks {
        model.quit_question = QuitQuestion::Asked;
    }
    asks
}

/// Lets a quit wait while the only thing at stake is a query being saved, and
/// says whether it waits. If the file cannot be written the client is still there
/// to say so. Quitting again leaves at once.
fn quit_waits_for_save(model: &mut Model) -> bool {
    let Some(saving) = model.saving_query else {
        return false;
    };
    let saved = match saving.source {
        crate::app::model::SubmissionSource::Editor {
            buffer_id,
            revision,
            ..
        } => Some((buffer_id, revision)),
        _ => None,
    };
    if saving.then_quit
        || model.quit_question != QuitQuestion::Unasked
        || model.unfinished_work().is_some()
        || model.unkept_drafts_among(|_, _| true, saved).tabs > 0
    {
        return false;
    }
    model.saving_query = Some(crate::app::model::SavingQuery {
        then_quit: true,
        ..saving
    });
    if let Some(prompt) = &mut model.name_prompt {
        prompt.note = "Saving query, then leaving...".to_owned();
    }
    true
}

/// Asks before tabs with drafts are closed, and says whether it asked. The same
/// command closes them next, unless the user did something else first.
fn asked_before_closing(model: &mut Model, others: bool) -> bool {
    let question = crate::app::model::CloseQuestion {
        others,
        buffer_id: model.buffers.active_buffer().id,
        revision: model.editor.revision(),
    };
    if model.close_question.take() == Some(question) {
        return false;
    }
    let drafts = model
        .unkept_drafts_among(|tab, open| open != others && !tab.pinned, None)
        .tabs;
    if drafts == 0 {
        return false;
    }
    model.close_question = Some(question);
    model.buffer_notice = Some(if drafts == 1 {
        "1 draft is not saved. Close again to drop it.".to_owned()
    } else {
        format!("{drafts} drafts are not saved. Close again to drop them.")
    });
    true
}

/// The answers that have a place in the Results pane: cell update, copy, refresh, comparison.
fn result_answers(model: &Model) -> [Option<String>; 4] {
    let clipboard = model.clipboard_notice.as_ref();
    [
        model.cell_update_notice.clone(),
        clipboard.map(|notice| notice.message()),
        model.refresh_notice.clone(),
        model.result_diff_notice.clone(),
    ]
}

/// Says each new answer in the footer when the Results pane does not draw it, and takes
/// away the one that it replaces. An answer can arrive long after the key.
fn say_new_answers(model: &mut Model, before: &[Option<String>; 4]) {
    let answers = result_answers(model);
    for (old, new) in before.iter().zip(&answers) {
        if old != new && old.is_some() && model.buffer_notice == old.as_deref().and_then(sentence) {
            model.buffer_notice = None;
        }
    }
    for (index, (old, new)) in before.iter().zip(answers).enumerate() {
        if old == &new || new.is_none() || model.buffer_notice.is_some() {
            continue;
        }
        if index == 1 {
            say_unseen_copy_notice(model);
        } else {
            say_unseen(model, new);
        }
    }
}

/// The words that a key can leave in the footer.
fn footer_words(model: &Model) -> [Option<String>; 3] {
    [
        model.insert_template_notice.clone(),
        model.find_notice.clone(),
        model.buffer_notice.clone(),
    ]
}

/// Whether a message is input that must win over any transition.
///
/// A pointer moving without a button is not an intent, so it lets a
/// transition finish.
const fn settles_motion(message: &Message) -> bool {
    match message {
        Message::Action(_) | Message::InputAtSize { .. } | Message::Pasted(_) => true,
        #[cfg(unix)]
        Message::TerminalTermination => true,
        Message::Mouse { kind, .. } => !matches!(kind, crate::app::message::MouseKind::Moved),
        _ => false,
    }
}

/// The reduction itself, with no motion bookkeeping.
fn reduce(model: &mut Model, message: Message) -> Vec<Effect> {
    let effects = match message {
        Message::ForConnection {
            generation,
            message,
        } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            reduce(model, *message)
        }
        Message::Action(action) => {
            model.banner.finish();
            model.mouse.drag = None;
            model.mouse.last_click = None;
            apply_action(model, action)
        }
        #[cfg(unix)]
        Message::TerminalTermination => {
            prepare_to_quit(model);
            vec![Effect::ShutdownAfterSignal]
        }
        Message::InterruptSignal => quit(model),
        Message::InputAtSize {
            action,
            columns,
            rows,
        } => {
            model.banner.finish();
            model.mouse.drag = None;
            model.mouse.last_click = None;
            let changed = model.size != (columns, rows);
            let accepting_palette = model.palette.as_ref().is_some_and(|palette| match action {
                Action::Activate => {
                    palette.purpose.is_saved_file_review()
                        || matches!(palette.purpose, Purpose::PreparePsql | Purpose::RemovePsql)
                        || !crate::ui::layout::usable_terminal_size(model.size.0, model.size.1)
                }
                Action::FocusNext => palette.purpose == Purpose::PreparePsql,
                _ => false,
            });
            let accepting_review = (matches!(action, Action::Activate | Action::RunBuffer)
                && (crate::ui::review::active_kind(model).is_some()
                    || model
                        .name_prompt
                        .as_ref()
                        .is_some_and(crate::app::model::NamePrompt::requires_usable_geometry)))
                || (action == Action::Activate
                    && model
                        .snippet_library
                        .as_ref()
                        .is_some_and(|state| state.pending_remove.is_some()));
            let accepting_completion = action == Action::Activate
                && model
                    .completion
                    .menu
                    .as_ref()
                    .is_some_and(|menu| menu.selected_candidate().is_some());
            if changed {
                reduce(model, Message::Resized(columns, rows));
            }
            if changed && (accepting_review || accepting_palette || accepting_completion) {
                // The newly observed geometry has not been painted yet. A
                // second explicit action follows the next frame and its gate.
                Vec::new()
            } else {
                apply_action(model, action)
            }
        }
        Message::Resized(columns, rows) => {
            let was_dragging = model.mouse.drag.take().is_some();
            model.mouse.last_click = None;
            let too_small = !crate::ui::layout::usable_terminal_size(columns, rows);
            if model.size != (columns, rows) {
                if model.size.0 != columns {
                    model.editor.held_column = None;
                }
                model.size = (columns, rows);
                model.review_scroll = 0;
                model.help_scroll = 0;
                if let Some(palette) = model.palette.as_mut() {
                    palette.review_scroll = 0;
                    palette.reset_window();
                }
                if let Some(details) = model.notice_details.as_mut() {
                    details.scroll = 0;
                }
            }
            if too_small {
                // The minimum-size warning replaces the workbench, so do not
                // retain a hidden chord owner across the unsupported viewport.
                model.prefix_pending = false;
            }
            if was_dragging {
                clamp_splits(model);
            }
            Vec::new()
        }
        Message::Mouse {
            kind,
            column,
            row,
            modifiers,
            observed_at,
        } => {
            if let Some(observed_at) = observed_at {
                model.mouse.clock = model.mouse.clock.max(observed_at);
            }
            model.banner.finish();
            handle_mouse(model, kind, column, row, modifiers)
        }
        Message::Pasted(text) => {
            model.mouse.drag = None;
            model.mouse.last_click = None;
            model.layout_notice = None;
            model.buffer_notice = None;
            paste_action(model, text)
        }
        Message::Connected(info) => {
            let was_connecting = matches!(model.connection, ConnectionState::Connecting { .. });
            model.banner.finish();
            model.retire_import();
            if let Some(target) = model
                .pinned_result
                .as_ref()
                .and_then(|pinned| pinned.connection_target.as_deref())
                && target != info.target
            {
                model.pinned_result = None;
                model.result_diff = None;
                model.result_diff_notice = None;
            }
            model.connection = ConnectionState::Connected(info);
            // This message is only sent for a newly opened session, and it
            // carries no transaction status. Setup runs `SET` statements and a
            // read outside any transaction block, so the backend is idle.
            // Leaving `Unknown` here would refuse every control that needs
            // autocommit until a statement had run.
            model.transaction = crate::query::result::TransactionState::Autocommit;
            model.error = None;
            model.connecting_step = None;
            // The first connected frame after a real attempt is productive:
            // focus the editor and open the tree's first level as soon as the
            // catalogue arrives. A connection established by other means (a
            // test fixture or a restored session) does not steal focus.
            if was_connecting {
                model.focus = Focus::Editor;
                model.expand_first_schema_on_load = true;
            }
            clear_error_location(model);
            Vec::new()
        }
        Message::SettingsHeldBack(names) => {
            model.buffer_notice = Some(crate::postgres::session::held_back_note(&names));
            Vec::new()
        }
        Message::SharedSessionWarning(warning) => {
            // The Results pane has room for all of it, and the status line may not.
            if let Some(last) = &mut model.last_execution {
                last.notice_report.left_behind = Some(warning.clone());
            }
            model.buffer_notice = Some(warning);
            Vec::new()
        }
        Message::TargetClassified(environment) => {
            model.target_environment = Some(environment);
            Vec::new()
        }
        Message::ConnectingStep { step, target } => {
            if !model.banner_played {
                model.banner_played = true;
                model.banner = crate::ui::widgets::banner::BannerState::new(
                    model.reduced_motion || model.presentation.reduced_motion,
                );
            }
            model.retire_import();
            model.connection = ConnectionState::Connecting { step, target };
            model.connecting_step = Some(step);
            Vec::new()
        }
        Message::ConnectionFailed(diagnostic) => {
            model.banner.finish();
            model.phase = QueryPhase::Idle;
            model.update_lookup = None;
            model.update_prompt = None;
            model.pending_update = None;
            model.retire_import();
            // The server was reached and said no about credentials. That is the
            // one connection failure a person can answer from here, so it is
            // asked rather than merely reported.
            if diagnostic.kind == crate::diagnostics::DiagnosticKind::Authentication
                && model.credential_provider.is_none()
            {
                model.password_prompt = Some(crate::app::model::PasswordPrompt::new(
                    model
                        .connection
                        .info()
                        .map_or_else(|| diagnostic.attempted.clone(), |info| info.target.clone()),
                    diagnostic.headline.clone(),
                ));
            }
            model.error = Some((*diagnostic).clone());
            clear_error_location(model);
            model.connection = ConnectionState::Failed(diagnostic);
            Vec::new()
        }
        Message::ConnectionLost => {
            // Between two runs nothing else on screen says that they ended.
            let watched = model.watch.is_some();
            connection_lost_cleanup(model);
            if watched {
                model.buffer_notice = Some("The watch stopped.".to_owned());
            }
            Vec::new()
        }
        Message::WorkerStopped { place } => {
            // Only without a statement under way is it known what became of a
            // transaction: the server ends it with the connection.
            let rolled_back = model.unfinished_work().is_none()
                && matches!(
                    model.transaction,
                    crate::query::result::TransactionState::Open
                        | crate::query::result::TransactionState::Failed
                );
            let diagnostic = worker_stopped(place, rolled_back);
            if matches!(model.connection, ConnectionState::Connecting { .. }) {
                model.connection = ConnectionState::Failed(Box::new(diagnostic.clone()));
            } else if model.connection.info().is_some() {
                // Nobody knows which answer is missing or what the session did
                // last, so nothing more is sent on it.
                connection_lost_cleanup(model);
                stop_waiting(model, &diagnostic.headline);
            }
            model.error = Some(diagnostic);
            model.error_expanded = false;
            clear_error_location(model);
            Vec::new()
        }
        // The event loop ends the client before this could be reduced.
        Message::InputStopped => Vec::new(),
        Message::ExecutionFinished(execution) => {
            // A result only counts if it belongs to the job still in flight.
            if model.phase.job() != Some(execution.job) {
                return Vec::new();
            }
            let running_source = model.running_source.take();
            let running_parameterized = model.running_parameterized;
            let running_cell_update = model.running_cell_update;
            let running_refresh = model.running_refresh;
            let completed_sql = model.running_sql.take();
            let retained_execution = running_cell_update
                .then(|| model.last_execution.take())
                .flatten();
            let retained_sql = running_cell_update.then(|| model.last_sql.take()).flatten();
            let connection_lost = execution.status == ExecutionStatus::ConnectionLost;
            // Only a statement that returned rows is taken for one that changed nothing.
            if execution
                .statements
                .iter()
                .any(|statement| statement.result_set.is_none())
            {
                model.tree.note_possible_change();
            }
            // Read before a lost connection forgets the tracked setting.
            let floats_rounded = model.extra_float_digits_rounds();
            // A lost refresh has no confirmed replacement for the retained snapshot.
            let replace_result = !(running_cell_update || running_refresh && connection_lost);
            if connection_lost {
                connection_lost_cleanup(model);
            }
            model.running_parameterized = false;
            model.running_cell_update = false;
            model.running_refresh = false;
            model.refresh_pending = false;
            let (location, location_note) = map_error_location(
                model,
                execution.error.as_ref(),
                running_source,
                running_parameterized,
            );
            model.phase = QueryPhase::Idle;
            model.running_for = None;
            model.transaction = execution.transaction;
            if matches!(
                model.transaction,
                crate::query::result::TransactionState::Autocommit
                    | crate::query::result::TransactionState::Unknown
            ) {
                model.savepoints.clear();
                model.active_tx_isolation = None;
            }
            model.last_elapsed = Some(execution.elapsed);
            if let Some(warning) = &execution.notice_report.left_behind {
                model.buffer_notice = Some(warning.clone());
            }
            model.error = execution.error.clone();
            model.error_expanded = false;
            model.error_location = location;
            model.error_location_note = location_note;
            if let Some(location) = model.error_location.as_ref() {
                model.editor.set_cursor(location.cursor);
                model.focus = Focus::Editor;
            }
            model.notices.clear();
            if execution.status != ExecutionStatus::Succeeded {
                model.watch = None;
            }
            if replace_result {
                model.selected_row = 0;
                model.selected_column = 0;
                // A filter belongs to the rows it was typed against. Carrying it
                // into a different result would hide rows the user never filtered.
                model.result_filter.clear();
                model.result_filtering = false;
                // The cell it was showing belongs to a result that no longer exists.
                // Leaving it open would show a value from one query labelled as
                // though it came from another.
                model.inspector = None;
            }
            model.pending_copy = None;
            model.clipboard_notice = None;
            model.update_lookup = None;
            model.update_prompt = None;
            model.pending_update = None;
            let outcome = crate::history::Outcome::from_status(&execution.status);
            let elapsed = execution.elapsed;
            // Only a complete, successful result settles. A failure, a
            // cancellation, a lost connection or a limited result keeps its
            // static colours, because fading any of them toward calm would
            // soften news that is not calm. A generated cell update leaves the
            // earlier result on screen, so it has nothing of its own to settle,
            // and a `\watch` loop repeats unattended, where a pulse on every
            // iteration would be motion while nothing new is being asked.
            if model.allows_motion()
                && execution.status == ExecutionStatus::Succeeded
                && !execution.any_truncated()
                && !running_cell_update
                && model.watch.is_none()
            {
                model.motion.begin_result_settle(execution.job);
            }
            if running_cell_update {
                // A generated UPDATE is a write against the retained result,
                // not a replacement result. Keep the source snapshot and its
                // identity available so the notice can honestly say that a
                // deliberate SELECT is needed to read fresh data.
                model.last_execution = retained_execution;
                model.last_sql = retained_sql;
                model.cell_update_notice = Some(match outcome {
                    crate::history::Outcome::Succeeded => {
                        let affected = execution
                            .statements
                            .first()
                            .and_then(|statement| statement.rows_affected);
                        match affected {
                            Some(0) => "UPDATE matched 0 rows: the row was deleted, the observed cell value changed, or a child table was attached concurrently. Nothing was retried; refresh (F6) to read current data.".to_owned(),
                            Some(affected) => format!(
                                "UPDATE completed once; PostgreSQL reported {affected} row(s) affected. The prior result is a snapshot; run the SELECT again to read fresh data."
                            ),
                            None => "UPDATE completed once; PostgreSQL did not report an affected-row count. The prior result is a snapshot; run the SELECT again to read fresh data.".to_owned(),
                        }
                    }
                    crate::history::Outcome::Cancelled => {
                        "The generated UPDATE was cancelled; nothing was retried.".to_owned()
                    }
                    crate::history::Outcome::Failed | crate::history::Outcome::RolledBack => {
                        "The generated UPDATE failed; nothing was retried. Read the error for details.".to_owned()
                    }
                    crate::history::Outcome::Unknown => {
                        "The connection was lost while sending the generated UPDATE; the outcome is unknown and nothing was retried.".to_owned()
                    }
                });
            } else if replace_result {
                model.retained_data_loss =
                    crate::query::result::RetentionLossSummary::from_execution(&execution);
                model.last_execution = Some(*execution);
                model.last_sql = completed_sql.clone();
                model.result_floats_rounded = floats_rounded;
                if !connection_lost {
                    model.cell_update_notice = None;
                }
                model.result_diff_notice = None;
                model.refresh_notice = running_refresh.then(|| match outcome {
                    crate::history::Outcome::Succeeded => {
                        "Retained result refreshed once; no follow-up query was run.".to_owned()
                    }
                    crate::history::Outcome::Cancelled => {
                        "Retained result refresh was cancelled; nothing was retried.".to_owned()
                    }
                    crate::history::Outcome::Failed | crate::history::Outcome::RolledBack => {
                        "Retained result refresh failed; nothing was retried. Read the error for details."
                            .to_owned()
                    }
                    crate::history::Outcome::Unknown => {
                        "The connection was lost while refreshing; the outcome is unknown and nothing was retried."
                            .to_owned()
                    }
                });
                let columns = model
                    .visible_result()
                    .map_or_else(Vec::new, |set| set.columns.clone());
                model.result_grid.reset_for_result(&columns);
            }
            // The statement is recorded once it has an outcome, so what the
            // history holds is what really ran rather than what was submitted.
            match completed_sql {
                Some(sql) if model.records_history() => {
                    model.history_pending.push_back(sql.clone());
                    vec![Effect::RecordHistory {
                        sql,
                        outcome,
                        elapsed,
                    }]
                }
                _ => Vec::new(),
            }
        }
        Message::PlanFinished(execution) => finish_plan(model, *execution),
        Message::ClipboardSent { bytes, characters } => {
            model.pending_copy = None;
            model.clipboard_notice =
                Some(crate::app::model::ClipboardNotice::Sent { bytes, characters });
            Vec::new()
        }
        Message::RetainedDataUnavailable => {
            refuse_unavailable_result(model);
            Vec::new()
        }
        Message::ClipboardFailed(diagnostic) => {
            model.pending_copy = None;
            model.error_expanded = false;
            clear_error_location(model);
            model.error = Some(*diagnostic);
            Vec::new()
        }
        Message::RecoveryDiscardFinished(result) => {
            match result {
                Ok(()) => {
                    model.recovery_banner = None;
                    if model.error.as_ref().is_some_and(|diagnostic| {
                        diagnostic.attempted == crate::recovery::DISCARD_OPERATION
                    }) {
                        model.error = None;
                    }
                }
                Err(diagnostic) => {
                    model.error_expanded = false;
                    clear_error_location(model);
                    model.error = Some(*diagnostic);
                }
            }
            Vec::new()
        }
        Message::CancellationDelivered(_) => Vec::new(),
        Message::CancelledBeforeSubmission(job) => {
            if model.phase == (QueryPhase::CancellationRequested { job }) {
                const WITHDRAWN: &str = "Query cancelled before submission";
                model.phase = QueryPhase::Idle;
                model.running_for = None;
                model.running_sql = None;
                model.running_source = None;
                model.running_parameterized = false;
                model.running_cell_update = false;
                model.running_refresh = false;
                model.refresh_pending = false;
                model.refresh_notice = None;
                if model.plan.job() == Some(job) {
                    model.plan.failed(
                        model.plan.analyzed(),
                        WITHDRAWN,
                        "run the plan again when ready",
                    );
                } else {
                    model.error_expanded = false;
                    clear_error_location(model);
                    model.error = Some(crate::diagnostics::Diagnostic::new(
                        crate::diagnostics::DiagnosticKind::Cancelled,
                        WITHDRAWN,
                        "waiting for the query connection",
                    ));
                }
            }
            Vec::new()
        }
        Message::CancellationFailed { job, diagnostic } => {
            if model.phase == (QueryPhase::CancellationRequested { job }) {
                model.error = Some(*diagnostic);
                clear_error_location(model);
            }
            Vec::new()
        }
        Message::NoticeSourceInstalled { source, session_id } => {
            if source == crate::app::model::NoticeSource::User
                && model.notice_state.sources[source.index()]
                    .as_ref()
                    .is_some_and(|old| old.session_id != session_id)
            {
                model.retire_import();
            }
            model
                .notice_state
                .install(source, model.connection_generation, session_id);
            Vec::new()
        }
        Message::NoticeStatus {
            source,
            session_id,
            checkpoint,
            latest,
        } => {
            model.notice_state.observe(
                source,
                model.connection_generation,
                &session_id,
                checkpoint,
                latest,
            );
            Vec::new()
        }
        Message::NoticeAttemptReport {
            source,
            attempt_id,
            summary,
        } => {
            let index = source.index();
            if model.notice_state.last_attempt[index].as_ref() != Some(&attempt_id) {
                model.notice_state.last_attempt[index] = Some(attempt_id);
                model.notice_state.pending = model.notice_state.pending.plus(summary.counts);
                model.notice_state.previous = model.notice_state.previous.plus(summary.counts);
                if summary.counts.needs_report() {
                    model.notice_state.revision = model.notice_state.revision.saturating_add(1);
                }
            }
            Vec::new()
        }
        Message::NoticeUninstalledRetirementStarted(generation) => {
            if generation == model.connection_generation
                || model.notice_state.retiring_generation == Some(generation)
            {
                if model.notice_state.uninstalled_token_generation != Some(generation) {
                    model.notice_state.uninstalled_tokens = [None, None, None, None];
                    model.notice_state.uninstalled_token_generation = Some(generation);
                }
                model.notice_state.uninstalled_retirement = Some(generation);
            }
            Vec::new()
        }
        Message::NoticeUninstalledRetired {
            generation,
            session_id,
            counts,
        } => {
            if (generation == model.connection_generation
                || model.notice_state.retiring_generation == Some(generation))
                && model.notice_state.uninstalled_retirement == Some(generation)
                && !model
                    .notice_state
                    .uninstalled_tokens
                    .iter()
                    .flatten()
                    .any(|known| *known == session_id)
            {
                if let Some(empty) = model
                    .notice_state
                    .uninstalled_tokens
                    .iter_mut()
                    .find(|slot| slot.is_none())
                {
                    *empty = Some(session_id);
                    model.notice_state.pending = model.notice_state.pending.plus(counts);
                    model.notice_state.previous = model.notice_state.previous.plus(counts);
                    if counts.needs_report() {
                        model.notice_state.revision = model.notice_state.revision.saturating_add(1);
                    }
                } else {
                    model.notice_state.pending = crate::query::result::NoticeCounts::UNKNOWN;
                    model.notice_state.previous = crate::query::result::NoticeCounts::UNKNOWN;
                    model.notice_state.revision = model.notice_state.revision.saturating_add(1);
                }
            }
            Vec::new()
        }
        Message::NoticeUninstalledRetirementFinished(generation) => {
            if model.notice_state.uninstalled_retirement == Some(generation) {
                model.notice_state.uninstalled_retirement = None;
            }
            Vec::new()
        }
        Message::NoticeRetirementStarted(generation) => {
            if generation == model.connection_generation {
                model.notice_state.begin_retirement(generation);
            }
            Vec::new()
        }
        Message::NoticeRetiringSourceInstalled {
            generation,
            source,
            session_id,
        } => {
            if model.notice_state.retiring_generation == Some(generation)
                && model.notice_state.retirement_open[source.index()]
            {
                model.notice_state.install(source, generation, session_id);
            }
            Vec::new()
        }
        Message::NoticeRetired {
            generation,
            source,
            session_id,
            counts,
        } => {
            if source == crate::app::model::NoticeSource::User
                && generation == model.connection_generation
                && model.notice_state.sources[source.index()]
                    .as_ref()
                    .is_some_and(|installed| {
                        installed.generation == generation && installed.session_id == session_id
                    })
            {
                model.retire_import();
            }
            model
                .notice_state
                .retire(source, generation, &session_id, counts);
            Vec::new()
        }
        Message::NoticeRetirementFinished(generation) => {
            model.notice_state.finish_retirement(generation);
            Vec::new()
        }
        Message::SchemasLoaded(result) => {
            match *result {
                Ok(schemas) => model.tree.set_schemas(schemas),
                Err(error) => model.tree.set_error(error),
            }
            // Consume the one-shot only when there is a first level to open, so
            // a failed first load does not burn the promise.
            if model.expand_first_schema_on_load && !model.tree.roots.is_empty() {
                model.expand_first_schema_on_load = false;
                let _ = model.tree.expand_schema(&[0]);
            }
            // The fresh tree has nothing in it that a filter in use could find.
            if model.tree.filtering || !model.tree.filter.is_empty() {
                return read_groups_for_filter(model);
            }
            Vec::new()
        }
        Message::CatalogueReloaded { request, result } => {
            if !model.completion.accepts(request) {
                return Vec::new();
            }
            let effects = match *result {
                Ok(refresh) => {
                    let mut effects =
                        reduce(model, Message::SchemasLoaded(Box::new(refresh.schemas)));
                    model.completion.catalog = match refresh.completion {
                        Ok(catalog) => crate::app::completion::CatalogStatus::Ready {
                            catalog,
                            loaded_at: refresh.loaded_at,
                        },
                        Err(error) => crate::app::completion::CatalogStatus::Unavailable {
                            message: error.headline,
                        },
                    };
                    model.completion.observe_namespace_for(request);
                    let names = model
                        .completion
                        .catalog()
                        .map_or_else(Vec::new, crate::app::completion::namespace_names);
                    effects.push(Effect::ObserveEffectiveNamespace { request, names });
                    effects
                }
                Err(reason) => {
                    model.tree.loading = false;
                    model.completion.defer(reason);
                    Vec::new()
                }
            };
            refresh_sql_completion_menu(model);
            effects
        }
        Message::UserSqlEpoch(epoch) => {
            if model.completion.invalidate_namespace(epoch) {
                refresh_sql_completion_menu(model);
            }
            Vec::new()
        }
        Message::EffectiveNamespaceObserved {
            request,
            epoch,
            namespace,
        } => {
            let declared_path = namespace.declared_path.clone();
            if model
                .completion
                .accept_namespace(request, epoch, *namespace)
            {
                if let ConnectionState::Connected(info) = &mut model.connection {
                    info.search_path = declared_path;
                }
                refresh_sql_completion_menu(model);
            }
            Vec::new()
        }
        Message::MetadataLoaded {
            request,
            path,
            payload,
        } => {
            match *payload {
                Ok(loaded) => {
                    model.tree.apply(request, &path, loaded);
                }
                Err(error) => {
                    // The reason belongs in the tree, next to the node that
                    // could not be opened, rather than in a modal somewhere else.
                    model.tree.apply_failure(request, &path, &error.headline);
                }
            }
            Vec::new()
        }
        Message::MetadataDeferred { request, path } => {
            model.tree.defer_node(request, &path);
            Vec::new()
        }
        Message::UpdateTargetLoaded {
            request,
            result,
            transaction,
        } => {
            if let Some(draft) = model.row_draft.take_if(|draft| draft.request == request) {
                finish_row_draft(model, &draft, *result, transaction);
                return Vec::new();
            }
            finish_update_target(model, request, *result, transaction)
        }
        Message::QueriesListed { request, result } => {
            saved_queries::finish_listing(model, request, *result);
            Vec::new()
        }
        Message::RowsExported(result) => {
            match *result {
                Ok(message) => {
                    model.buffer_notice = Some(message.clone());
                    model.notices.push(crate::query::result::Notice {
                        severity: "WROTE".to_owned(),
                        message,
                        code: None,
                        ..crate::query::result::Notice::default()
                    });
                    if model.allows_motion() {
                        model.motion.begin_notice_settle();
                    }
                }
                Err(error) => model.error = Some(error),
            }
            Vec::new()
        }
        Message::QuerySaved {
            name,
            source,
            request,
            result,
        } => saved_queries::finish_save(model, name, source, request, *result),
        Message::QueryLoaded {
            name,
            source,
            revision,
            result,
        } => {
            saved_queries::finish_open(model, name, source, revision, *result);
            Vec::new()
        }
        Message::QueryRemoved(result) => {
            saved_queries::finish_removal(model, *result);
            Vec::new()
        }
        Message::SnippetsListed { request, library } => {
            if let Some(state) = finish_snippet_request(model, request) {
                state.library = *library;
                state.status_message = None;
            }
            Vec::new()
        }
        Message::SnippetCaptured { request, result } => {
            if let Some(state) = finish_snippet_request(model, request) {
                state.status_message = Some(match *result {
                    Ok(snippet) => {
                        let notice = format!("Saved buffer as snippet '{}'", snippet.id);
                        state.library.snippets.push(snippet);
                        notice
                    }
                    Err(error) => error.headline,
                });
            }
            Vec::new()
        }
        Message::SnippetRemoved {
            request,
            id,
            result,
        } => {
            if let Some(state) = finish_snippet_request(model, request) {
                match *result {
                    Ok(ReviewedRemoval::Moved(_)) => {
                        state.library.snippets.retain(|snippet| snippet.id != id);
                        state.library.move_selection(0);
                        state.status_message = Some(format!(
                            "Moved '{id}' to recovery. Rename its .removed sibling to restore."
                        ));
                    }
                    Ok(ReviewedRemoval::Changed) => {
                        state.status_message = Some(FILE_CHANGED_REVIEW_NOTE.to_owned());
                    }
                    Err(error) => {
                        state.status_message = Some(error.headline.clone());
                        // An unresolved recovery includes both paths in the diagnostic details.
                        if !error.technical.is_empty() {
                            model.error = Some(error);
                        }
                    }
                }
            }
            Vec::new()
        }
        Message::DependenciesLoaded { request, result } => {
            // The palette is only filled when it is still the answer to what was
            // asked, so a slow lookup cannot replace a list the user has moved on
            // to something else in.
            if model.pending_dependencies != Some(request) {
                return Vec::new();
            }
            model.pending_dependencies = None;
            match *result {
                Ok(dependencies) => {
                    model.palette = Some(crate::app::palette::Palette::over_dependencies(
                        dependency_entries(&dependencies),
                    ));
                }
                Err(error) => {
                    // The waiting palette goes with the answer that never came.
                    model.palette = None;
                    model.error = Some(error);
                }
            }
            Vec::new()
        }
        Message::MetadataConnection(link) => {
            let finished_opening = model.metadata_link == MetadataLink::Opening
                && matches!(link, MetadataLink::Dedicated | MetadataLink::Unavailable(_));
            model.metadata_link = link;
            if finished_opening && model.connection.is_usable() {
                reload_effects(model)
            } else {
                Vec::new()
            }
        }
        Message::DefinitionLoaded { request, result } => {
            // A definition that is not the one being waited for is discarded,
            // exactly as a stale tree load or a stale result is.
            let Some(open) = model.definition.as_mut() else {
                return Vec::new();
            };
            if open.pending != Some(request) {
                return Vec::new();
            }
            open.pending = None;
            match *result {
                Ok(definition) => {
                    open.heading = definition.heading();
                    open.definition = Some(definition);
                }
                Err(error) => open.error = Some(error.headline),
            }
            Vec::new()
        }
        Message::HistoryLoaded(mut entries) => {
            entries.truncate(crate::history::IN_MEMORY_LIMIT);
            model.history = entries;
            Vec::new()
        }
        Message::HistoryRecorded { entry, recorded } => {
            // They are answered in the order in which they were sent.
            model.history_pending.pop_front();
            // Only what actually reached the file appears here. A statement the
            // history refused must not be offered back as though it were kept.
            model.history_note = recorded.note();
            if let Some(entry) = *entry {
                model.history.insert(0, entry);
                // The bound is enforced here as well as at load, so a long
                // session cannot walk past it one statement at a time.
                model.history.truncate(crate::history::IN_MEMORY_LIMIT);
            }
            Vec::new()
        }
        Message::Tick { running_for } => {
            model.frame = model.frame.wrapping_add(1);
            model.running_for = running_for;
            if matches!(model.connection, ConnectionState::Connecting { .. }) {
                if model.reduced_motion || model.presentation.reduced_motion {
                    model.banner.finish();
                } else {
                    model.banner.advance();
                }
            }
            Vec::new()
        }
        Message::MotionFrame { elapsed } => {
            // Only the motion clock moves. The spinner frame, the boot reveal
            // and the mouse clock keep the busy ticker's timing exactly.
            model.motion.advance(elapsed);
            Vec::new()
        }
        Message::SchemaDiagramLoaded { request, result } => {
            if request != model.schema_diagram_request {
                return Vec::new();
            }
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.loading = false;
                match *result {
                    Ok(graph) => {
                        diagram.graph = graph;
                        if diagram.selected_table >= diagram.graph.tables.len() {
                            diagram.selected_table = diagram.graph.tables.len().saturating_sub(1);
                        }
                        diagram.rebuild_rendered(!model.presentation.glyphs.is_ascii());
                    }
                    Err(diagnostic) => {
                        diagram.error = Some(diagnostic.headline);
                    }
                }
            }
            Vec::new()
        }
        Message::ServerActivityLoaded { request, result } => {
            if request != model.server_activity_request {
                return Vec::new();
            }
            if let Some(activity) = &mut model.server_activity {
                activity.loading = false;
                match *result {
                    Ok(snapshot) => {
                        activity.snapshot = snapshot;
                        if activity.selected_backend >= activity.snapshot.backends.len() {
                            activity.selected_backend =
                                activity.snapshot.backends.len().saturating_sub(1);
                        }
                        activity.rebuild_rendered(!model.presentation.glyphs.is_ascii());
                    }
                    Err(diagnostic) => {
                        activity.error = Some(diagnostic.headline);
                    }
                }
            }
            Vec::new()
        }
        Message::SecurityAuditLoaded { request, result } => {
            if request != model.security_audit_request {
                return Vec::new();
            }
            if let Some(audit) = &mut model.security_audit {
                audit.loading = false;
                match *result {
                    Ok(snapshot) => {
                        audit.snapshot = snapshot;
                        let count = audit.item_count();
                        if audit.selected_index >= count {
                            audit.selected_index = count.saturating_sub(1);
                        }
                        audit.rebuild_rendered(!model.presentation.glyphs.is_ascii());
                    }
                    Err(diagnostic) => {
                        audit.error = Some(diagnostic.headline);
                    }
                }
            }
            Vec::new()
        }
        Message::SchemaDiffLoaded { request, result } => {
            if request != model.schema_diff_request {
                return Vec::new();
            }
            if let Some(diff_state) = &mut model.schema_diff {
                diff_state.loading = false;
                match *result {
                    Ok(diff) => {
                        diff_state.diff = Some(diff);
                        diff_state.error = None;
                        diff_state.rebuild(!model.presentation.glyphs.is_ascii());
                    }
                    Err(diagnostic) => {
                        diff_state.error = Some(diagnostic.headline);
                    }
                }
            }
            Vec::new()
        }
        Message::ImportPreviewLoaded { request, result } => {
            if request != model.import_wizard_request || model.import_in_flight.is_some() {
                return Vec::new();
            }
            if let Some(wizard) = model.import_wizard.as_mut().filter(|wizard| wizard.loading) {
                wizard.loading = false;
                match *result {
                    Ok(prev) => {
                        // COPY must split the file as the preview did.
                        wizard.delimiter = prev.delimiter;
                        wizard.preview = Some(prev);
                        wizard.error = None;
                        wizard.rebuild_sql();
                    }
                    Err(diagnostic) => {
                        wizard.invalidate_preview();
                        wizard.step = crate::app::model::ImportWizardStep::SourceFile;
                        wizard.error = Some(diagnostic.headline);
                    }
                }
            }
            Vec::new()
        }
        Message::ImportExecuted { request, result } => {
            if model.import_in_flight != Some(request) {
                return Vec::new();
            }
            model.import_in_flight = None;
            model.tree.note_possible_change();
            if request != model.import_wizard_request {
                return Vec::new();
            }
            if let Some(wizard) = &mut model.import_wizard {
                wizard.loading = false;
                match *result {
                    Ok(res) => {
                        wizard.result = Some(res);
                        wizard.error = None;
                    }
                    Err(ImportFailure::Source(diagnostic)) => {
                        wizard.invalidate_preview();
                        wizard.step = crate::app::model::ImportWizardStep::SourceFile;
                        wizard.error =
                            Some(format!("No COPY was started. {}", diagnostic.headline));
                    }
                    Err(ImportFailure::Execution(diagnostic)) => {
                        wizard.result = None;
                        wizard.error = Some(diagnostic.headline);
                    }
                }
            }
            Vec::new()
        }
        Message::RoutinesLoaded { request, result } => {
            if request != model.routine_runner_request {
                return Vec::new();
            }
            if let Some(runner) = &mut model.routine_runner {
                match *result {
                    Ok(routines) => {
                        runner.routines = routines;
                        runner.finish(None);
                    }
                    Err(diagnostic) => {
                        runner.finish(Some(format!(
                            "Could not load the routines: {}. Close this screen and open it again to retry.",
                            diagnostic.headline
                        )));
                    }
                }
            }
            Vec::new()
        }
        Message::RoutineExecuted { request, result } => {
            model.tree.note_possible_change();
            if request != model.routine_runner_request {
                return Vec::new();
            }
            if let Some(runner) = &mut model.routine_runner {
                match *result {
                    Ok(res) => {
                        let status = runner.cancelling.then(|| {
                            "The routine finished before the cancellation reached it.".to_owned()
                        });
                        runner.finish(status);
                        runner.last_result = Some(res);
                        runner.outcome_scroll = 0;
                        runner.step = crate::app::model::RoutineRunnerStep::Arguments;
                    }
                    Err(diagnostic) => {
                        let status = routine_failure(&diagnostic, runner.live_call);
                        runner.finish(Some(status));
                    }
                }
            }
            Vec::new()
        }
        Message::RoutineCancelFailed { request, detail } => {
            if request == model.routine_runner_request
                && let Some(runner) = &mut model.routine_runner
                && runner.live_call
                && runner.cancelling
            {
                runner.status_message = Some(format!(
                    "Could not deliver the cancellation: {detail}. The routine may still be running; press Ctrl+C to retry."
                ));
            }
            Vec::new()
        }
        Message::RoutineProfiled { request, result } => {
            if request != model.routine_runner_request {
                return Vec::new();
            }
            if let Some(runner) = &mut model.routine_runner {
                match *result {
                    Ok(report) => {
                        runner.finish(None);
                        runner.last_profile = Some(report);
                        runner.profile_scroll = 0;
                        runner.step = crate::app::model::RoutineRunnerStep::Profile;
                    }
                    Err(diagnostic) => {
                        runner.finish(Some(format!("Profiling failed: {}", diagnostic.headline)));
                    }
                }
            }
            Vec::new()
        }
        Message::MaintenanceProgressLoaded { request, result } => {
            if request != model.maintenance_ops_request {
                return Vec::new();
            }
            if let Some(ops) = &mut model.maintenance_ops {
                ops.executing = false;
                match *result {
                    Ok(progress) => {
                        ops.progress = progress;
                        ops.status_message = Some("Progress updated".to_owned());
                    }
                    Err(diag) => {
                        ops.status_message = Some(format!("Error: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::MaintenanceExecuted { request, result } => {
            use crate::diagnostics::DiagnosticKind;
            // Matched against the run itself: refreshing the progress tab
            // meanwhile moves the shared counter on.
            if let Some(ops) = &mut model.maintenance_ops
                && ops.run.as_ref().is_some_and(|run| run.request == request)
            {
                ops.run = None;
                ops.executing = false;
                match *result {
                    Ok(res) => {
                        ops.status_message = Some(res.message.clone());
                        ops.last_result = Some(res);
                    }
                    Err(diag) => {
                        let outcome = match diag.kind {
                            DiagnosticKind::Cancelled => "Stopped",
                            DiagnosticKind::Connection => "Not confirmed",
                            _ => "Execution failed",
                        };
                        ops.status_message = Some(format!("{outcome}: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::MaintenanceLimitsLoaded { request, result } => {
            if request == model.maintenance_limits_request
                && let Some(ops) = &mut model.maintenance_ops
            {
                ops.limits = Some(result);
            }
            Vec::new()
        }
        Message::MaintenanceCancelFailed { request, reason } => {
            if let Some(ops) = &mut model.maintenance_ops
                && let Some(run) = ops.run.as_mut().filter(|run| run.request == request)
            {
                run.cancelling = false;
                ops.status_message = Some(format!("Still running: {reason}"));
            }
            Vec::new()
        }
        Message::ChannelSubscribed {
            request,
            channel,
            result,
        } => {
            if request != model.maintenance_ops_request {
                return Vec::new();
            }
            if let Some(ops) = &mut model.maintenance_ops {
                ops.executing = false;
                match *result {
                    Ok(()) => {
                        let channels = ops.channels.get_or_insert_default();
                        if !channels.contains(&channel) {
                            channels.push(channel.clone());
                        }
                        ops.status_message = Some(format!("Subscribed to \"{channel}\""));
                    }
                    Err(diag) => {
                        ops.status_message = Some(format!("Subscribe failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::NotificationDispatched {
            request,
            channel,
            result,
        } => {
            if request != model.maintenance_ops_request {
                return Vec::new();
            }
            if let Some(ops) = &mut model.maintenance_ops {
                ops.executing = false;
                match *result {
                    Ok(()) => {
                        ops.status_message = Some(format!("Notification sent to \"{channel}\""));
                    }
                    Err(diag) => {
                        ops.status_message = Some(format!("Notify failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::ChannelUnsubscribed {
            request,
            channel,
            result,
        } => {
            if request != model.maintenance_ops_request {
                return Vec::new();
            }
            if let Some(ops) = &mut model.maintenance_ops {
                ops.executing = false;
                ops.status_message = Some(match *result {
                    Ok(()) => {
                        if let Some(channels) = &mut ops.channels {
                            // `UNLISTEN *` ends every subscription.
                            channels.retain(|c| channel != "*" && c != &channel);
                        }
                        format!("Unsubscribed from \"{channel}\"")
                    }
                    Err(diag) => format!("Unsubscribe failed: {}", diag.headline),
                });
            }
            Vec::new()
        }
        Message::NotificationsPolled {
            request,
            notifications,
            channels,
        } => {
            if request != model.maintenance_ops_request {
                return Vec::new();
            }
            if let Some(ops) = &mut model.maintenance_ops {
                ops.executing = false;
                ops.show_notifications(notifications);
                ops.channels = channels;
            }
            Vec::new()
        }
        Message::QueryPerformanceLoaded { request, result } => {
            if request != model.query_performance_request {
                return Vec::new();
            }
            if let Some(perf) = &mut model.query_performance {
                perf.loading = false;
                match *result {
                    Ok(snapshot) => {
                        perf.snapshot = Some(snapshot);
                        perf.selected_idx = 0;
                    }
                    Err(diag) => {
                        perf.status_message = Some(format!(
                            "Failed to load performance telemetry: {}",
                            diag.headline
                        ));
                    }
                }
            }
            Vec::new()
        }
        Message::QueryPerformanceReset { request, result } => {
            if request != model.query_performance_request {
                return Vec::new();
            }
            if let Some(perf) = &mut model.query_performance {
                perf.loading = false;
                perf.confirm_reset = false;
                match *result {
                    Ok(()) => {
                        perf.status_message =
                            Some("Execution statistics reset successfully".to_owned());
                        model.query_performance_request =
                            model.query_performance_request.wrapping_add(1);
                        let req = model.query_performance_request;
                        let sort_order = perf.sort_order;
                        perf.loading = true;
                        return vec![Effect::LoadQueryPerformance {
                            request: req,
                            sort_order,
                            limit: crate::perf::DEFAULT_PERFORMANCE_LIMIT,
                        }];
                    }
                    Err(diag) => {
                        perf.status_message = Some(format!("Reset failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::IndexAdvisorLoaded { request, result } => {
            if model.index_advisor_request != request {
                return Vec::new();
            }
            if let Some(advisor) = &mut model.index_advisor {
                advisor.loading = false;
                match *result {
                    Ok(report) => {
                        advisor.report = Some(report);
                        advisor.status_message = None;
                    }
                    Err(diag) => {
                        advisor.status_message =
                            Some(format!("Catalog analysis failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::HypoIndexTested { request, result } => {
            if model.index_advisor_request != request {
                return Vec::new();
            }
            if let Some(advisor) = &mut model.index_advisor {
                advisor.loading = false;
                match *result {
                    Ok(hypo_result) => {
                        if let Some(report) = &mut advisor.report {
                            report.hypo_tests.push(hypo_result);
                        }
                        advisor.status_message = Some("Hypothetical index evaluated".to_owned());
                    }
                    Err(diag) => {
                        advisor.status_message =
                            Some(format!("HypoPG test failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::WalObservabilityLoaded { request, result } => {
            if model.wal_observability_request != request {
                return Vec::new();
            }
            if let Some(wal) = &mut model.wal_observability {
                wal.loading = false;
                match *result {
                    Ok(report) => {
                        wal.report = Some(report);
                        wal.move_selection(0);
                        wal.status_message = None;
                    }
                    Err(diag) => {
                        wal.status_message =
                            Some(format!("Telemetry fetch failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::ConnectionPoolLoaded { request, result } => {
            if model.connection_pool_request != request {
                return Vec::new();
            }
            if let Some(pool) = &mut model.connection_pool {
                pool.loading = false;
                match *result {
                    Ok(report) => {
                        pool.report = Some(report);
                        pool.move_selection(0);
                        pool.status_message = None;
                    }
                    Err(diag) => {
                        pool.status_message =
                            Some(format!("Pool telemetry fetch failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::DataMaskingLoaded { request, result } => {
            if model.data_masking_request != request {
                return Vec::new();
            }
            if let Some(mask) = &mut model.data_masking {
                mask.loading = false;
                match *result {
                    Ok(report) => {
                        mask.report = Some(report);
                        mask.move_selection(0);
                        mask.status_message = None;
                    }
                    Err(diag) => {
                        mask.status_message =
                            Some(format!("Mask analysis failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::DataSyncLoaded { request, result } => {
            if model.data_sync_request != request {
                return Vec::new();
            }
            if let Some(sync) = &mut model.data_sync {
                sync.loading = false;
                match *result {
                    Ok(graph) => {
                        let plan = graph.compute_sync_plan();
                        sync.plan = Some(plan);
                        sync.graph = Some(graph);
                        sync.move_selection(0);
                        sync.status_message = None;
                    }
                    Err(diag) => {
                        sync.status_message = Some(format!(
                            "Sync dependency discovery failed: {}",
                            diag.headline
                        ));
                    }
                }
            }
            Vec::new()
        }
        Message::SyntheticSeedLoaded { request, result } => {
            if model.synthetic_seed_request != request {
                return Vec::new();
            }
            if let Some(seed_state) = &mut model.synthetic_seed {
                seed_state.loading = false;
                match *result {
                    Ok(tables) => {
                        seed_state.tables = tables;
                        seed_state.regenerate();
                        seed_state.move_selection(0);
                        seed_state.status_message = None;
                    }
                    Err(diag) => {
                        seed_state.status_message = Some(format!(
                            "Synthetic seed plan discovery failed: {}",
                            diag.headline
                        ));
                    }
                }
            }
            Vec::new()
        }
        Message::LogicalReplicationLoaded { request, result } => {
            if model.logical_replication_request != request {
                return Vec::new();
            }
            if let Some(rep) = &mut model.logical_replication {
                rep.loading = false;
                match *result {
                    Ok(report) => {
                        rep.report = Some(report);
                        rep.move_selection(0);
                        rep.status_message = None;
                    }
                    Err(diag) => {
                        rep.status_message = Some(format!(
                            "Replication catalog fetch failed: {}",
                            diag.headline
                        ));
                    }
                }
            }
            Vec::new()
        }
        Message::ClusterConfigLoaded { request, result } => {
            if model.cluster_config_request != request {
                return Vec::new();
            }
            if let Some(cfg) = &mut model.cluster_config {
                cfg.loading = false;
                match *result {
                    Ok(report) => {
                        cfg.report = Some(report);
                        cfg.move_selection(0);
                        cfg.status_message = None;
                    }
                    Err(diag) => {
                        cfg.status_message =
                            Some(format!("Cluster config fetch failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::BrowsePageLoaded { request, result } => {
            if model.data_browser_request != request {
                return Vec::new();
            }
            if let Some(browser) = &mut model.data_browser {
                browser.loading = false;
                match *result {
                    Ok(res) => {
                        browser.request.columns = res.page.columns.clone();
                        browser.request.pk_columns = res.page.pk_columns.clone();
                        browser.page_column_types = res.result_set.column_types.clone();
                        browser.page_rounded = browser.requested_rounded;
                        browser.page = Some(res.page);
                        browser.selected_row = 0;
                        browser.selected_col = browser
                            .selected_col
                            .min(browser.request.columns.len().saturating_sub(1));
                        browser.status_message = None;
                        browser.loaded_request = Some(browser.request.clone());
                    }
                    Err(diag) => {
                        // The rows on screen are still those of the last page that
                        // loaded, so its sort and cursors must stay with them.
                        if let Some(loaded) = &browser.loaded_request {
                            browser.request = loaded.clone();
                        }
                        browser.status_message =
                            Some(format!("Browse load failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::ExtendedExplainLoaded {
            request,
            target,
            result,
        } => {
            if model.plan_diff_request != request {
                return Vec::new();
            }
            if let Some(diff) = &mut model.plan_diff {
                diff.loading = false;
                match *result {
                    Ok(snapshot) => {
                        match target {
                            crate::app::message::PlanDiffTarget::Baseline => {
                                diff.baseline = Some(snapshot);
                                diff.status_message =
                                    Some("Captured Baseline (A) plan snapshot".to_owned());
                            }
                            crate::app::message::PlanDiffTarget::Candidate => {
                                diff.candidate = Some(snapshot);
                                diff.status_message =
                                    Some("Captured Candidate (B) plan snapshot".to_owned());
                            }
                        }
                        diff.recompute_diff();
                    }
                    Err(diag) => {
                        diff.status_message =
                            Some(format!("Extended EXPLAIN failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::QueryBenchLoaded {
            request,
            target,
            result,
        } => {
            if model.query_bench_request != request {
                return Vec::new();
            }
            let mut next = Vec::new();
            let mut settle_bench = false;
            if let Some(bench) = &mut model.query_bench {
                bench.loading = false;
                let was_cancelling = bench.cancelling;
                bench.cancelling = false;
                let queued = if target == crate::app::message::BenchTarget::Baseline {
                    bench.queued_candidate.take()
                } else {
                    None
                };
                let mut finished_cleanly = false;
                match *result {
                    Ok(stats) => {
                        match target {
                            crate::app::message::BenchTarget::Baseline => {
                                bench.baseline = Some(stats);
                                // A has finished with the session. Skip B if
                                // cancellation was requested or the connection
                                // is no longer ready.
                                if was_cancelling {
                                    bench.status_message = Some(if queued.is_some() {
                                        "Captured Baseline (A); benchmark cancelled before Query B."
                                            .to_owned()
                                    } else {
                                        "Captured Baseline (A) before cancellation reached the server."
                                            .to_owned()
                                    });
                                } else if queued.is_some() && !model.connection.is_ready() {
                                    bench.status_message = Some(
                                        "Captured Baseline (A). Query B was not run: the connection is not ready."
                                            .to_owned(),
                                    );
                                } else if let Some(config) = queued {
                                    bench.loading = true;
                                    bench.status_message = Some(
                                        "Captured Baseline (A); running Candidate (B)..."
                                            .to_owned(),
                                    );
                                    next.push(Effect::RunQueryBench {
                                        request,
                                        target: crate::app::message::BenchTarget::Candidate,
                                        sql: bench.candidate_sql.clone(),
                                        config,
                                    });
                                } else {
                                    bench.status_message =
                                        Some("Captured Baseline (A) benchmark".to_owned());
                                    finished_cleanly = true;
                                }
                            }
                            crate::app::message::BenchTarget::Candidate => {
                                bench.candidate = Some(stats);
                                bench.status_message = Some(if was_cancelling {
                                    "Captured Candidate (B) before cancellation reached the server."
                                        .to_owned()
                                } else {
                                    "Captured Candidate (B) benchmark".to_owned()
                                });
                                finished_cleanly = !was_cancelling;
                            }
                        }
                        bench.recompute_report();
                        settle_bench = finished_cleanly
                            && bench.report.as_ref().is_some_and(|report| {
                                !report.failed_gate
                                    && report.comparison.as_ref().is_none_or(|cmp| {
                                        cmp.verdict != crate::bench::BenchVerdict::Slower
                                    })
                            });
                    }
                    Err(diag) if diag.kind == crate::diagnostics::DiagnosticKind::Cancelled => {
                        bench.status_message = Some(if bench.config.rollback {
                            "Benchmark cancelled. Nothing was committed.".to_owned()
                        } else {
                            "Benchmark cancelled.".to_owned()
                        });
                    }
                    Err(diag) => {
                        bench.status_message = Some(if queued.is_some() {
                            format!(
                                "Query benchmark failed: {}. Query B was not run.",
                                diag.headline
                            )
                        } else {
                            format!("Query benchmark failed: {}", diag.headline)
                        });
                    }
                }
            }
            if settle_bench && model.allows_motion() {
                model.motion.begin_bench_settle();
            }
            next
        }
        Message::QueryBenchCancelFailed(detail) => {
            if let Some(bench) = &mut model.query_bench
                && bench.loading
                && bench.cancelling
            {
                bench.status_message = Some(format!(
                    "Could not deliver benchmark cancellation: {detail}. The server may still be running; press Ctrl+C to retry."
                ));
            }
            Vec::new()
        }
        Message::SchemaSnapshotLoaded { request, result } => {
            if model.schema_snapshot_request != request {
                return Vec::new();
            }
            if let Some(snap) = &mut model.schema_snapshot {
                snap.loading = false;
                match *result {
                    Ok(snapshot) => {
                        let table_count = snapshot.tables.len();
                        snap.current = Some(snapshot);
                        snap.recompute_diff();
                        snap.status_message = Some(if let Some(diff) = &snap.diff {
                            if diff.has_drift() {
                                let partial = if diff.incomplete {
                                    "; not every object was compared"
                                } else {
                                    ""
                                };
                                format!(
                                    "Captured {table_count} table(s); drift: {} breaking, {} warning, {} info{partial}",
                                    diff.breaking_count, diff.warning_count, diff.info_count
                                )
                            } else if diff.incomplete {
                                format!(
                                    "Captured {table_count} table(s); not every object was compared"
                                )
                            } else {
                                format!(
                                    "Captured {table_count} table(s); no drift vs pinned baseline"
                                )
                            }
                        } else {
                            format!("Captured snapshot of {table_count} table(s)")
                        });
                    }
                    Err(diag) => {
                        snap.status_message =
                            Some(format!("Schema snapshot failed: {}", diag.headline));
                    }
                }
            }
            Vec::new()
        }
        Message::SearchPathUpdated { generation, result } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(server_path) => {
                    if let ConnectionState::Connected(info) | ConnectionState::Lost { info } =
                        &mut model.connection
                    {
                        info.search_path = server_path.clone();
                    }
                    let tx_note =
                        if model.transaction == crate::query::result::TransactionState::Open {
                            " (inside active transaction; ROLLBACK will revert it)"
                        } else {
                            ""
                        };
                    model.buffer_notice = Some(format!(
                        "Session search_path updated to {server_path}.{tx_note}"
                    ));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::SessionTimeoutUpdated {
            generation,
            kind,
            duration,
            result,
        } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(reported) => {
                    if let ConnectionState::Connected(info) | ConnectionState::Lost { info } =
                        &mut model.connection
                    {
                        match kind {
                            crate::connection::SessionTimeoutKind::Statement => {
                                info.statement_timeout = Some(duration);
                            }
                            crate::connection::SessionTimeoutKind::Lock => {
                                info.lock_timeout = Some(duration);
                            }
                            crate::connection::SessionTimeoutKind::IdleInTransaction => {
                                info.idle_in_transaction_session_timeout = Some(duration);
                            }
                        }
                    }
                    let formatted = crate::connection::format_timeout_duration(duration);
                    let tx_note =
                        if model.transaction == crate::query::result::TransactionState::Open {
                            " (inside active transaction; ROLLBACK will revert it)"
                        } else {
                            ""
                        };
                    let detail = if reported.is_empty() {
                        formatted
                    } else {
                        format!("{formatted} (server: {reported})")
                    };
                    model.buffer_notice = Some(format!(
                        "Session {} set to {detail}.{tx_note}",
                        kind.setting_name()
                    ));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::SessionReadOnlyUpdated {
            generation,
            requested,
            result,
        } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(effective_read_only) => {
                    if let ConnectionState::Connected(info) | ConnectionState::Lost { info } =
                        &mut model.connection
                    {
                        info.read_only = effective_read_only;
                    }
                    model.buffer_notice = Some(if !requested && effective_read_only {
                        "PostgreSQL kept this session read-only (server or replica enforced)."
                            .to_owned()
                    } else if effective_read_only {
                        "Session switched to READ ONLY.".to_owned()
                    } else {
                        "Session switched to READ WRITE.".to_owned()
                    });
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::SessionIsolationUpdated {
            generation,
            level,
            result,
        } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            model.session_isolation_in_flight = false;
            match *result {
                Ok(confirmed) => {
                    let resolved = crate::query::tx::IsolationLevel::from_pg_setting(&confirmed)
                        .unwrap_or(level);
                    model.session_isolation = Some(resolved);
                    let display = if confirmed.trim().is_empty() {
                        resolved.label().to_owned()
                    } else {
                        crate::query::value::sanitize_for_display(confirmed.trim())
                    };
                    model.buffer_notice =
                        Some(format!("Session default isolation set to {display}."));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::SessionTimezoneUpdated { generation, result } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(confirmed) => {
                    let clean = crate::query::value::sanitize_for_display(&confirmed);
                    model.session_timezone = Some(confirmed);
                    model.buffer_notice = Some(format!("Session TimeZone set to {clean}."));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::ApplicationNameUpdated { generation, result } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(confirmed) => {
                    let display = if confirmed.is_empty() {
                        "<empty>".to_owned()
                    } else {
                        crate::query::value::sanitize_for_display(&confirmed)
                    };
                    model.session_application_name = Some(confirmed);
                    model.buffer_notice =
                        Some(format!("Session application_name set to {display}."));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::SessionRoleUpdated { generation, result } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(confirmed) => {
                    let clean = crate::query::value::sanitize_for_display(&confirmed);
                    model.session_role = Some(confirmed);
                    model.buffer_notice = Some(format!("Session ROLE set to {clean}."));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::WorkMemUpdated { generation, result } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(confirmed) => {
                    let clean = crate::query::value::sanitize_for_display(&confirmed);
                    model.session_work_mem = Some(confirmed);
                    model.buffer_notice = Some(format!("Session work_mem set to {clean}."));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::PlannerGucUpdated {
            generation,
            kind,
            result,
        } => {
            if model.connection_generation != generation {
                return Vec::new();
            }
            match *result {
                Ok(confirmed) => {
                    let clean = crate::query::value::sanitize_for_display(&confirmed);
                    match kind {
                        crate::connection::SessionPlannerGuc::Jit => {
                            model.session_jit = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableSeqscan => {
                            model.session_enable_seqscan = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableIndexscan => {
                            model.session_enable_indexscan = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableIndexonlyscan => {
                            model.session_enable_indexonlyscan = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableBitmapscan => {
                            model.session_enable_bitmapscan = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableSort => {
                            model.session_enable_sort = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableHashagg => {
                            model.session_enable_hashagg = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableHashjoin => {
                            model.session_enable_hashjoin = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableNestloop => {
                            model.session_enable_nestloop = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableMergejoin => {
                            model.session_enable_mergejoin = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableMaterial => {
                            model.session_enable_material = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableMemoize => {
                            model.session_enable_memoize = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableIncrementalSort => {
                            model.session_enable_incremental_sort = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableGathermerge => {
                            model.session_enable_gathermerge = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableParallelHash => {
                            model.session_enable_parallel_hash = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnablePartitionPruning => {
                            model.session_enable_partition_pruning = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ParallelWorkers => {
                            model.session_parallel_workers = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::JoinCollapseLimit => {
                            model.session_join_collapse_limit = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::FromCollapseLimit => {
                            model.session_from_collapse_limit = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableParallelAppend => {
                            model.session_enable_parallel_append = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnablePartitionwiseJoin => {
                            model.session_enable_partitionwise_join = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnablePartitionwiseAggregate => {
                            model.session_enable_partitionwise_aggregate = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::GeqoThreshold => {
                            model.session_geqo_threshold = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableTidscan => {
                            model.session_enable_tidscan = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EnableAsyncAppend => {
                            model.session_enable_async_append = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::Geqo => {
                            model.session_geqo = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::DefaultStatisticsTarget => {
                            model.session_default_statistics_target = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::SeqPageCost => {
                            model.session_seq_page_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::RandomPageCost => {
                            model.session_random_page_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::MaintenanceWorkMem => {
                            model.session_maintenance_work_mem = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EffectiveCacheSize => {
                            model.session_effective_cache_size = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::PlanCacheMode => {
                            model.session_plan_cache_mode = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ConstraintExclusion => {
                            model.session_constraint_exclusion = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ParallelLeaderParticipation => {
                            model.session_parallel_leader_participation = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::HashMemMultiplier => {
                            model.session_hash_mem_multiplier = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::CpuTupleCost => {
                            model.session_cpu_tuple_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ParallelSetupCost => {
                            model.session_parallel_setup_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ParallelTupleCost => {
                            model.session_parallel_tuple_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::JitAboveCost => {
                            model.session_jit_above_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::CpuIndexTupleCost => {
                            model.session_cpu_index_tuple_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::CpuOperatorCost => {
                            model.session_cpu_operator_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::JitInlineAboveCost => {
                            model.session_jit_inline_above_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::JitOptimizeAboveCost => {
                            model.session_jit_optimize_above_cost = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::MinParallelTableScanSize => {
                            model.session_min_parallel_table_scan_size = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::MinParallelIndexScanSize => {
                            model.session_min_parallel_index_scan_size = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::CursorTupleFraction => {
                            model.session_cursor_tuple_fraction = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::GeqoEffort => {
                            model.session_geqo_effort = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::JitExpressions => {
                            model.session_jit_expressions = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::JitTupleDeforming => {
                            model.session_jit_tuple_deforming = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::GeqoSelectionBias => {
                            model.session_geqo_selection_bias = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::GeqoSeed => {
                            model.session_geqo_seed = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::SynchronousCommit => {
                            model.session_synchronous_commit = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ByteaOutput => {
                            model.session_bytea_output = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::IntervalStyle => {
                            model.session_intervalstyle = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ExtraFloatDigits => {
                            model.session_extra_float_digits = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ClientMinMessages => {
                            model.session_client_min_messages = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::QuoteAllIdentifiers => {
                            model.session_quote_all_identifiers = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::CheckFunctionBodies => {
                            model.session_check_function_bodies = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::RowSecurity => {
                            model.session_row_security = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::DateStyle => {
                            model.session_datestyle = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::ParallelMaintenanceWorkers => {
                            model.session_parallel_maintenance_workers = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::EffectiveIoConcurrency => {
                            model.session_effective_io_concurrency = Some(confirmed);
                        }
                        crate::connection::SessionPlannerGuc::VacuumCostDelay => {
                            model.session_vacuum_cost_delay = Some(confirmed);
                        }
                    }
                    model.buffer_notice =
                        Some(format!("Session {} set to {clean}.", kind.guc_name()));
                }
                Err(diagnostic) => apply_session_setting_error(model, diagnostic),
            }
            Vec::new()
        }
        Message::TransactionControlFinished {
            generation,
            operation,
            transaction,
            isolation,
            error,
        } => finish_tx_control(model, generation, operation, transaction, isolation, error),
        Message::WatchTick => watch_tick(model),
        Message::FontInstallFinished(result) => {
            use crate::app::setup::FontInstallStatus;
            use crate::platform::font::FontInstallOutcome;

            if !std::mem::take(&mut model.setup_font_installing) {
                return Vec::new();
            }
            let status = match *result {
                Ok(outcome) => {
                    let path = outcome.path().to_path_buf();
                    model.detected_symbols_font = Some(path.clone());
                    FontInstallStatus::Installed {
                        path,
                        restart_hint: outcome.restart_hint().to_owned(),
                        already_present: matches!(
                            outcome,
                            FontInstallOutcome::AlreadyInstalled { .. }
                        ),
                    }
                }
                Err(diagnostic) => FontInstallStatus::Failed(diagnostic.headline),
            };
            if let Some(setup) = &mut model.setup {
                setup.font_install = status;
            }
            Vec::new()
        }
        Message::PreferencesSaved {
            path,
            skipped,
            result,
        } => {
            use crate::app::setup::SetupPhase;

            let Some(setup) = model.setup.as_mut().filter(|setup| {
                setup.saving && skipped == matches!(setup.phase, SetupPhase::SkippedSaved { .. })
            }) else {
                return Vec::new();
            };
            setup.saving = false;
            match *result {
                Ok(()) => {
                    model.config_has_file = true;
                    model.config_path = Some(path.clone());
                    model.active_theme_selection = setup.theme;
                    model.active_glyph_mode = setup.glyph_mode;
                    model.mouse_enabled = setup.mouse;
                    if skipped {
                        setup.phase = SetupPhase::SkippedSaved { path, error: None };
                    } else {
                        model.setup = None;
                        model.buffer_notice = Some(format!(
                            "Preferences saved to {} - choose Tune preferences in the command palette or run `ignatius setup`.",
                            path.display()
                        ));
                    }
                }
                Err(diagnostic) => {
                    if skipped {
                        setup.phase = SetupPhase::SkippedSaved {
                            path,
                            error: Some(diagnostic.headline),
                        };
                    } else {
                        setup.save_error = Some(diagnostic.headline);
                    }
                }
            }
            Vec::new()
        }
    };
    if crate::ui::widgets::overlay_blocks_panes(model) {
        model.mouse.drag = None;
    }
    if effects
        .iter()
        .any(|effect| matches!(effect, Effect::Quit | Effect::ShutdownAfterSignal))
    {
        model
            .notice_state
            .begin_retirement(model.connection_generation);
    }
    // All diagnostic origins share this safety boundary. Restore the saved
    // shape without stealing editor focus or changing transaction semantics.
    if model.focus != Focus::Results && needs_safety_details(model) {
        model.splits.zoomed = false;
    }
    effects
}

fn needs_safety_details(model: &Model) -> bool {
    model.error.is_some() || model.transaction == crate::query::result::TransactionState::Failed
}

/// Maps a server error only when its source buffer is still the one on screen.
fn map_error_location(
    model: &Model,
    error: Option<&crate::diagnostics::Diagnostic>,
    source: Option<SubmissionSource>,
    running_parameterized: bool,
) -> (
    Option<crate::query::error_location::ErrorLocation>,
    Option<String>,
) {
    let Some(error) = error else {
        return (None, None);
    };
    if error.kind != crate::diagnostics::DiagnosticKind::Query {
        return (None, None);
    }
    let Some(position) = error.position else {
        return (
            None,
            Some("PostgreSQL did not report an editor position for this error.".to_owned()),
        );
    };
    let statement = match source {
        Some(SubmissionSource::WatchedQuery) => {
            return (
                None,
                Some("The reported position belongs to the watched query.".to_owned()),
            );
        }
        Some(SubmissionSource::RetainedResult) => {
            return (
                None,
                Some("The reported position belongs to the retained query.".to_owned()),
            );
        }
        Some(SubmissionSource::Editor {
            buffer_id,
            revision,
            ..
        }) if buffer_id != model.buffers.active_buffer().id
            || revision != model.editor.revision() =>
        {
            return (
                None,
                Some(
                    "The buffer changed while this statement was running; the reported position \
                     belongs to the previous submission."
                        .to_owned(),
                ),
            );
        }
        _ if running_parameterized => {
            return (
                None,
                Some(
                    "This statement used prompted parameters; the server position belongs to the \
                     expanded request, so no editor location was guessed."
                        .to_owned(),
                ),
            );
        }
        Some(SubmissionSource::Editor { statement, .. }) => statement,
        None => {
            return (
                None,
                Some("There is no editor source for the reported position.".to_owned()),
            );
        }
    };
    let Some(statement_number) = statement
        .map(|source| source.number)
        .or(error.statement_number)
        .filter(|number| *number > 0)
    else {
        return (
            None,
            Some(
                "The failed statement number is unavailable, so no editor location was guessed."
                    .to_owned(),
            ),
        );
    };
    match error_location::locate(model.editor.text(), statement, statement_number, position) {
        Some(location) => (Some(location), None),
        None => (
            None,
            Some(
                "The server position is outside the submitted statement, so no editor location \
                 was guessed."
                    .to_owned(),
            ),
        ),
    }
}

/// Clears the transient marker and its explanation.
fn clear_error_location(model: &mut Model) {
    model.error_location = None;
    model.error_location_note = None;
}

/// Retires a mapped location while keeping its server diagnostic visible.
fn retire_error_location(model: &mut Model, note: &str) {
    if model.error_location.take().is_some() {
        model.error_location_note = Some(note.to_owned());
    }
}

fn sync_editor_after_buffer_change(model: &mut Model, previous_buffer_id: u64) {
    model.sync_editor_from_active_buffer();
    if model.buffers.active_buffer().id != previous_buffer_id {
        retire_error_location(
            model,
            "The editor tab changed. This error location belongs to the previous submission.",
        );
        clear_find_replace(model);
    }
}

fn clear_find_replace(model: &mut Model) {
    model.find_replace = None;
    model.last_find = None;
    model.find_notice = None;
}

/// Applies an editor text mutation and invalidates an old server marker if it
/// actually changed the buffer.
fn edit_editor<F, R>(model: &mut Model, edit: F) -> R
where
    F: FnOnce(&mut crate::app::editor::Editor) -> R,
{
    let before = model.editor.revision();
    let result = edit(&mut model.editor);
    if model.editor.revision() != before {
        retire_error_location(
            model,
            "The buffer changed. This error location belongs to the previous submission.",
        );
        model.format_notice = None;
        model.paste_notice = None;
    }
    model.sync_active_buffer_from_editor();
    result
}

/// Formats the editor as one local, undoable edit.
fn format_buffer(model: &mut Model) {
    model.paste_notice = None;
    let source = model.editor.text().to_owned();
    if source.trim().is_empty() || crate::query::format::is_comment_only(&source) {
        model.format_notice = Some(crate::app::model::FormatNotice::Empty);
        return;
    }

    let cursor = model.editor.cursor();
    let formatted = match crate::query::format_sql(&source, cursor) {
        Ok(formatted) => formatted,
        Err(error) => {
            model.format_notice = Some(crate::app::model::FormatNotice::Refused {
                message: error.message(&source),
            });
            return;
        }
    };

    if formatted.text == source {
        model.format_notice = Some(crate::app::model::FormatNotice::AlreadyFormatted);
        return;
    }

    let before_lines = source.matches('\n').count() + 1;
    let after_lines = formatted.text.matches('\n').count() + 1;
    let mapped_cursor = formatted.cursor;
    let replacement = formatted.text;
    edit_editor(model, |editor| {
        editor.replace_range(0..source.len(), &replacement)
    });
    model.editor.set_cursor(mapped_cursor);
    model.format_notice = Some(crate::app::model::FormatNotice::Applied {
        before_lines,
        after_lines,
    });
    if model.allows_motion() {
        model.motion.begin_format_ripple();
        model.motion.begin_notice_settle();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatementTransformKind {
    Format,
    ToggleComment,
    WrapInCte,
    WrapInCount,
    ToggleLimit,
    ToggleExplain,
    ToggleDistinct,
    ToggleReturning,
    WrapInSubquery,
    WrapInTempTable,
    WrapInJsonAgg,
    WrapInDoBlock,
    WrapInExists,
    WrapInTempView,
    WrapInMaterializedCte,
    ToggleForUpdate,
    WrapInNotMaterializedCte,
    WrapInRowNumber,
    WrapInPrepare,
    ToggleOnConflictDoNothing,
    WrapInNotExists,
    WrapInJsonPretty,
    WrapInExplainJson,
    ToggleFetchFirst,
    WrapInExplainAnalyzeBuffers,
    WrapInRowJson,
    WrapInDistinctCount,
    ToggleOffset,
    WrapInExplainAnalyzeJson,
    WrapInResultChecksum,
    WrapInDeclareCursor,
    ToggleForShare,
    WrapInExplainVerboseSettings,
    WrapInDuplicateRows,
    WrapInTempTableDrop,
    ToggleForNoKeyUpdate,
    WrapInExplainAnalyzeVerbose,
    WrapInSampleRows,
    WrapInDistinctRows,
    ToggleForKeyShare,
    WrapInExplainCostsOff,
    WrapInExplainWal,
    WrapInFirstRow,
    ToggleUnionAll,
    WrapInExplainYaml,
    WrapInExplainNoTiming,
    WrapInExplainXml,
    ToggleNowait,
    WrapInExplainSummary,
    WrapInExplainSettings,
    WrapInExplainVerbose,
    ToggleSkipLocked,
    WrapInExplainBuffers,
    WrapInColumnNulls,
    ToggleIntersectAll,
    ToggleExceptAll,
    ToggleConcurrently,
    ToggleNotValid,
    ToggleIfExists,
    ToggleIfNotExists,
    WrapInTransaction,
    DeleteStatement,
    StripComments,
    Minify,
    UppercaseKeywords,
    LowercaseKeywords,
    Duplicate,
}

/// What the toggled `CONCURRENTLY` statement now does to other sessions.
fn concurrently_notice(statement: &str, added: bool) -> String {
    use crate::query::statement_ops::{ConcurrentlyTarget, concurrently_target};

    let target = concurrently_target(statement);
    if added {
        // A concurrent refresh is allowed inside a transaction block.
        return if target == Some(ConcurrentlyTarget::RefreshMaterializedView) {
            "Added CONCURRENTLY to active statement (not executed).".to_owned()
        } else {
            "Added CONCURRENTLY to active statement (not executed); it cannot run inside a transaction block."
                .to_owned()
        };
    }
    let plain = match target {
        Some(ConcurrentlyTarget::CreateIndex) => "CREATE INDEX blocks writes to the table",
        Some(ConcurrentlyTarget::DropIndex) => "DROP INDEX blocks reads and writes on the table",
        Some(ConcurrentlyTarget::Reindex) => "REINDEX blocks writes to the table and most reads",
        Some(ConcurrentlyTarget::RefreshMaterializedView) => {
            "refresh blocks reads of the materialized view"
        }
        None => return "Removed CONCURRENTLY from active statement (not executed).".to_owned(),
    };
    format!("Removed CONCURRENTLY from active statement (not executed); a plain {plain}.")
}

fn apply_statement_transform(model: &mut Model, kind: StatementTransformKind) -> Vec<Effect> {
    let source = model.editor.text();
    let cursor = model.editor.cursor();
    let outcome = match kind {
        StatementTransformKind::Format => {
            crate::query::statement_ops::format_statement_at(source, cursor)
        }
        StatementTransformKind::ToggleComment => {
            crate::query::statement_ops::toggle_statement_comment_at(source, cursor)
        }
        StatementTransformKind::WrapInCte => {
            crate::query::statement_ops::wrap_statement_in_cte_at(source, cursor)
        }
        StatementTransformKind::WrapInCount => {
            crate::query::statement_ops::wrap_statement_in_count_at(source, cursor)
        }
        StatementTransformKind::ToggleLimit => {
            crate::query::statement_ops::toggle_statement_limit_at(source, cursor)
        }
        StatementTransformKind::ToggleExplain => {
            crate::query::statement_ops::toggle_statement_explain_at(source, cursor)
        }
        StatementTransformKind::ToggleDistinct => {
            crate::query::statement_ops::toggle_statement_distinct_at(source, cursor)
        }
        StatementTransformKind::ToggleReturning => {
            crate::query::statement_ops::toggle_statement_returning_at(source, cursor)
        }
        StatementTransformKind::WrapInSubquery => {
            crate::query::statement_ops::wrap_statement_in_subquery_at(source, cursor)
        }
        StatementTransformKind::WrapInTempTable => {
            crate::query::statement_ops::wrap_statement_in_temp_table_at(source, cursor)
        }
        StatementTransformKind::WrapInJsonAgg => {
            crate::query::statement_ops::wrap_statement_in_json_agg_at(source, cursor)
        }
        StatementTransformKind::WrapInDoBlock => {
            crate::query::statement_ops::wrap_statement_in_do_block_at(source, cursor)
        }
        StatementTransformKind::WrapInExists => {
            crate::query::statement_ops::wrap_statement_in_exists_at(source, cursor)
        }
        StatementTransformKind::WrapInTempView => {
            crate::query::statement_ops::wrap_statement_in_temp_view_at(source, cursor)
        }
        StatementTransformKind::WrapInMaterializedCte => {
            crate::query::statement_ops::wrap_statement_in_materialized_cte_at(source, cursor)
        }
        StatementTransformKind::ToggleForUpdate => {
            crate::query::statement_ops::toggle_statement_for_update_at(source, cursor)
        }
        StatementTransformKind::WrapInNotMaterializedCte => {
            crate::query::statement_ops::wrap_statement_in_not_materialized_cte_at(source, cursor)
        }
        StatementTransformKind::WrapInRowNumber => {
            crate::query::statement_ops::wrap_statement_in_row_number_at(source, cursor)
        }
        StatementTransformKind::WrapInPrepare => {
            crate::query::statement_ops::wrap_statement_in_prepare_at(source, cursor)
        }
        StatementTransformKind::ToggleOnConflictDoNothing => {
            crate::query::statement_ops::toggle_statement_on_conflict_do_nothing_at(source, cursor)
        }
        StatementTransformKind::WrapInNotExists => {
            crate::query::statement_ops::wrap_statement_in_not_exists_at(source, cursor)
        }
        StatementTransformKind::WrapInJsonPretty => {
            crate::query::statement_ops::wrap_statement_in_json_pretty_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainJson => {
            crate::query::statement_ops::wrap_statement_in_explain_json_at(source, cursor)
        }
        StatementTransformKind::ToggleFetchFirst => {
            crate::query::statement_ops::toggle_statement_fetch_first_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainAnalyzeBuffers => {
            crate::query::statement_ops::wrap_statement_in_explain_analyze_buffers_at(
                source, cursor,
            )
        }
        StatementTransformKind::WrapInRowJson => {
            crate::query::statement_ops::wrap_statement_in_row_json_at(source, cursor)
        }
        StatementTransformKind::WrapInDistinctCount => {
            crate::query::statement_ops::wrap_statement_in_distinct_count_at(source, cursor)
        }
        StatementTransformKind::ToggleOffset => {
            crate::query::statement_ops::toggle_statement_offset_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainAnalyzeJson => {
            crate::query::statement_ops::wrap_statement_in_explain_analyze_json_at(source, cursor)
        }
        StatementTransformKind::WrapInResultChecksum => {
            crate::query::statement_ops::wrap_statement_in_result_checksum_at(source, cursor)
        }
        StatementTransformKind::WrapInDeclareCursor => {
            crate::query::statement_ops::wrap_statement_in_declare_cursor_at(source, cursor)
        }
        StatementTransformKind::ToggleForShare => {
            crate::query::statement_ops::toggle_statement_for_share_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainVerboseSettings => {
            crate::query::statement_ops::wrap_statement_in_explain_verbose_settings_at(
                source, cursor,
            )
        }
        StatementTransformKind::WrapInDuplicateRows => {
            crate::query::statement_ops::wrap_statement_in_duplicate_rows_at(source, cursor)
        }
        StatementTransformKind::WrapInTempTableDrop => {
            crate::query::statement_ops::wrap_statement_in_temp_table_drop_at(source, cursor)
        }
        StatementTransformKind::ToggleForNoKeyUpdate => {
            crate::query::statement_ops::toggle_statement_for_no_key_update_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainAnalyzeVerbose => {
            crate::query::statement_ops::wrap_statement_in_explain_analyze_verbose_at(
                source, cursor,
            )
        }
        StatementTransformKind::WrapInSampleRows => {
            crate::query::statement_ops::wrap_statement_in_sample_rows_at(source, cursor)
        }
        StatementTransformKind::WrapInDistinctRows => {
            crate::query::statement_ops::wrap_statement_in_distinct_rows_at(source, cursor)
        }
        StatementTransformKind::ToggleForKeyShare => {
            crate::query::statement_ops::toggle_statement_for_key_share_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainCostsOff => {
            crate::query::statement_ops::wrap_statement_in_explain_costs_off_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainWal => {
            crate::query::statement_ops::wrap_statement_in_explain_wal_at(source, cursor)
        }
        StatementTransformKind::WrapInFirstRow => {
            crate::query::statement_ops::wrap_statement_in_first_row_at(source, cursor)
        }
        StatementTransformKind::ToggleUnionAll => {
            crate::query::statement_ops::toggle_statement_union_all_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainYaml => {
            crate::query::statement_ops::wrap_statement_in_explain_yaml_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainNoTiming => {
            crate::query::statement_ops::wrap_statement_in_explain_no_timing_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainXml => {
            crate::query::statement_ops::wrap_statement_in_explain_xml_at(source, cursor)
        }
        StatementTransformKind::ToggleNowait => {
            crate::query::statement_ops::toggle_statement_nowait_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainSummary => {
            crate::query::statement_ops::wrap_statement_in_explain_summary_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainSettings => {
            crate::query::statement_ops::wrap_statement_in_explain_settings_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainVerbose => {
            crate::query::statement_ops::wrap_statement_in_explain_verbose_at(source, cursor)
        }
        StatementTransformKind::ToggleSkipLocked => {
            crate::query::statement_ops::toggle_statement_skip_locked_at(source, cursor)
        }
        StatementTransformKind::WrapInExplainBuffers => {
            crate::query::statement_ops::wrap_statement_in_explain_buffers_at(source, cursor)
        }
        StatementTransformKind::WrapInColumnNulls => {
            crate::query::statement_ops::wrap_statement_in_column_nulls_at(source, cursor)
        }
        StatementTransformKind::ToggleIntersectAll => {
            crate::query::statement_ops::toggle_statement_intersect_all_at(source, cursor)
        }
        StatementTransformKind::ToggleExceptAll => {
            crate::query::statement_ops::toggle_statement_except_all_at(source, cursor)
        }
        StatementTransformKind::ToggleConcurrently => {
            crate::query::statement_ops::toggle_statement_concurrently_at(source, cursor)
        }
        StatementTransformKind::ToggleNotValid => {
            crate::query::statement_ops::toggle_statement_not_valid_at(source, cursor)
        }
        StatementTransformKind::ToggleIfExists => {
            crate::query::statement_ops::toggle_statement_if_exists_at(source, cursor)
        }
        StatementTransformKind::ToggleIfNotExists => {
            crate::query::statement_ops::toggle_statement_if_not_exists_at(source, cursor)
        }
        StatementTransformKind::WrapInTransaction => {
            crate::query::statement_ops::wrap_statement_in_transaction_at(source, cursor)
        }
        StatementTransformKind::DeleteStatement => {
            crate::query::statement_ops::delete_statement_at(source, cursor)
        }
        StatementTransformKind::StripComments => {
            crate::query::statement_ops::strip_statement_comments_at(source, cursor)
        }
        StatementTransformKind::Minify => {
            crate::query::statement_ops::minify_statement_at(source, cursor)
        }
        StatementTransformKind::UppercaseKeywords => {
            crate::query::statement_ops::uppercase_statement_keywords_at(source, cursor)
        }
        StatementTransformKind::LowercaseKeywords => {
            crate::query::statement_ops::lowercase_statement_keywords_at(source, cursor)
        }
        StatementTransformKind::Duplicate => {
            crate::query::statement_ops::duplicate_statement_at(source, cursor)
        }
    };
    let edit = match outcome {
        Ok(edit) => edit,
        Err(err) => {
            model.buffer_notice = Some(err.message());
            return Vec::new();
        }
    };
    if !edit.changed {
        model.buffer_notice = Some(
            match kind {
                StatementTransformKind::Format => "Statement is already formatted.",
                StatementTransformKind::UppercaseKeywords => {
                    "Statement keywords are already uppercase."
                }
                StatementTransformKind::LowercaseKeywords => {
                    "Statement keywords are already lowercase."
                }
                StatementTransformKind::StripComments => {
                    "Active SQL statement has no comments to strip."
                }
                StatementTransformKind::Minify => "Active SQL statement is already single-line.",
                _ => "Active SQL statement is already unchanged.",
            }
            .to_owned(),
        );
        return Vec::new();
    }
    let added_limit = edit.replacement.trim_end().ends_with("LIMIT 100");
    let added_fetch = edit
        .replacement
        .trim_end()
        .ends_with("FETCH FIRST 100 ROWS ONLY");
    let added_offset = edit.replacement.trim_end().ends_with("OFFSET 100");
    let added_union_all = matches!(kind, StatementTransformKind::ToggleUnionAll)
        && edit.replacement.len() > edit.range.len();
    let added_nowait = matches!(kind, StatementTransformKind::ToggleNowait)
        && edit.replacement.ends_with("NOWAIT");
    let added_skip_locked = matches!(kind, StatementTransformKind::ToggleSkipLocked)
        && edit.replacement.ends_with("SKIP LOCKED");
    let added_intersect_all = matches!(kind, StatementTransformKind::ToggleIntersectAll)
        && edit.replacement.len() > edit.range.len();
    let added_except_all = matches!(kind, StatementTransformKind::ToggleExceptAll)
        && edit.replacement.len() > edit.range.len();
    let added_ddl_keywords = edit.replacement.len() > edit.range.len();
    let added_distinct = edit.replacement.len() > edit.range.len();
    let replacement = edit.replacement;
    let range = edit.range;
    let mapped_cursor = edit.cursor;
    edit_editor(model, |editor| editor.replace_range(range, &replacement));
    model.editor.set_cursor(mapped_cursor);
    model.sync_active_buffer_from_editor();
    model.buffer_notice = Some(match kind {
        StatementTransformKind::Format => {
            "Formatted active SQL statement (not executed).".to_owned()
        }
        StatementTransformKind::ToggleComment => {
            "Toggled line comments on active SQL statement.".to_owned()
        }
        StatementTransformKind::WrapInCte => {
            "Wrapped active SQL query in WITH base CTE (not executed).".to_owned()
        }
        StatementTransformKind::WrapInCount => {
            "Wrapped active SQL query in SELECT count(*) (not executed).".to_owned()
        }
        StatementTransformKind::ToggleLimit => {
            if added_limit {
                "Added LIMIT 100 to active SQL statement (not executed).".to_owned()
            } else {
                "Removed trailing LIMIT clause from active SQL statement (not executed).".to_owned()
            }
        }
        StatementTransformKind::ToggleExplain => {
            if replacement.contains("EXPLAIN (ANALYZE, BUFFERS)") {
                "Added EXPLAIN (ANALYZE, BUFFERS) to active SQL statement (not executed)."
                    .to_owned()
            } else {
                "Removed EXPLAIN prefix from active SQL statement (not executed).".to_owned()
            }
        }
        StatementTransformKind::ToggleDistinct => {
            if added_distinct {
                "Added DISTINCT to active SELECT statement (not executed).".to_owned()
            } else {
                "Removed DISTINCT from active SELECT statement (not executed).".to_owned()
            }
        }
        StatementTransformKind::ToggleReturning => {
            if replacement.trim_end().ends_with("RETURNING *") {
                "Added RETURNING * to active DML statement (not executed).".to_owned()
            } else {
                "Removed trailing RETURNING * clause (not executed).".to_owned()
            }
        }
        StatementTransformKind::WrapInSubquery => {
            "Wrapped active SQL query in SELECT * FROM (...) AS sub (not executed).".to_owned()
        }
        StatementTransformKind::WrapInTempTable => {
            "Wrapped active SQL query in CREATE TEMP TABLE tmp_result (not executed).".to_owned()
        }
        StatementTransformKind::WrapInJsonAgg => {
            "Wrapped active SQL query in jsonb_agg(to_jsonb(sub.*)) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInDoBlock => {
            "Wrapped active SQL statement in PL/pgSQL DO block (not executed).".to_owned()
        }
        StatementTransformKind::WrapInExists => {
            "Wrapped active SQL query in SELECT EXISTS (...) AS has_rows (not executed).".to_owned()
        }
        StatementTransformKind::WrapInTempView => {
            "Wrapped active SQL query in CREATE OR REPLACE TEMP VIEW tmp_view (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInMaterializedCte => {
            "Wrapped active SQL query in WITH base AS MATERIALIZED (not executed).".to_owned()
        }
        StatementTransformKind::ToggleForUpdate => {
            if replacement.contains("FOR UPDATE SKIP LOCKED") {
                "Added FOR UPDATE SKIP LOCKED to active SQL query (not executed).".to_owned()
            } else {
                "Removed trailing FOR UPDATE clause from active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInNotMaterializedCte => {
            "Wrapped active SQL query in WITH base AS NOT MATERIALIZED (not executed).".to_owned()
        }
        StatementTransformKind::WrapInRowNumber => {
            "Wrapped active SQL query with row_number() OVER () AS row_num (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInPrepare => {
            "Wrapped active SQL statement in PREPARE ignatius_stmt AS (not executed).".to_owned()
        }
        StatementTransformKind::ToggleOnConflictDoNothing => {
            if !replacement.is_empty() {
                "Added ON CONFLICT DO NOTHING to active INSERT statement (not executed).".to_owned()
            } else {
                "Removed ON CONFLICT DO NOTHING from active INSERT statement (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInNotExists => {
            "Wrapped active SQL query in SELECT NOT EXISTS (...) AS is_empty (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInJsonPretty => {
            "Wrapped active SQL query in jsonb_pretty(jsonb_agg(...)) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInExplainJson => {
            "Wrapped active SQL statement in EXPLAIN (FORMAT JSON) (not executed).".to_owned()
        }
        StatementTransformKind::ToggleFetchFirst => {
            if added_fetch {
                "Added FETCH FIRST 100 ROWS ONLY to active SQL query (not executed).".to_owned()
            } else {
                "Removed trailing FETCH clause from active SQL query (not executed).".to_owned()
            }
        }
        StatementTransformKind::WrapInExplainAnalyzeBuffers => {
            "Wrapped active SQL statement in EXPLAIN (ANALYZE, BUFFERS) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInRowJson => {
            "Wrapped active SQL query in SELECT to_jsonb(sub.*) AS row_json (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInDistinctCount => {
            "Wrapped active SQL query in count(DISTINCT sub.*) and count(*) (not executed)."
                .to_owned()
        }
        StatementTransformKind::ToggleOffset => {
            if added_offset {
                "Added OFFSET 100 to active SQL query (not executed).".to_owned()
            } else {
                "Removed trailing OFFSET clause from active SQL query (not executed).".to_owned()
            }
        }
        StatementTransformKind::WrapInExplainAnalyzeJson => {
            "Wrapped active SQL statement in EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInResultChecksum => {
            "Wrapped active SQL query in an MD5 result checksum query (not executed).".to_owned()
        }
        StatementTransformKind::WrapInDeclareCursor => {
            "Wrapped active SQL query in DECLARE ignatius_cur CURSOR FOR (not executed)."
                .to_owned()
        }
        StatementTransformKind::ToggleForShare => {
            if replacement.contains("FOR SHARE") {
                "Added FOR SHARE to active SQL query (not executed).".to_owned()
            } else {
                "Removed trailing FOR SHARE clause from active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInExplainVerboseSettings => {
            "Wrapped active SQL statement in EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON) (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInDuplicateRows => {
            "Wrapped active SQL query to surface duplicate rows (not executed).".to_owned()
        }
        StatementTransformKind::WrapInTempTableDrop => {
            "Wrapped active SQL query in CREATE TEMP TABLE tmp_result ON COMMIT DROP AS (not executed)."
                .to_owned()
        }
        StatementTransformKind::ToggleForNoKeyUpdate => {
            if replacement.contains("FOR NO KEY UPDATE") {
                "Added FOR NO KEY UPDATE to active SQL query (not executed).".to_owned()
            } else {
                "Removed trailing FOR NO KEY UPDATE clause from active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInExplainAnalyzeVerbose => {
            "Wrapped active statement in EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON) (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInSampleRows => {
            "Wrapped active query in ORDER BY random() LIMIT 20 sample query (not executed).".to_owned()
        }
        StatementTransformKind::WrapInDistinctRows => {
            "Wrapped active query in SELECT DISTINCT * subquery (not executed).".to_owned()
        }
        StatementTransformKind::ToggleForKeyShare => {
            if replacement.contains("FOR KEY SHARE") {
                "Added FOR KEY SHARE to active SQL query (not executed).".to_owned()
            } else {
                "Removed trailing FOR KEY SHARE clause from active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInExplainCostsOff => {
            "Wrapped active statement in EXPLAIN (COSTS OFF) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInExplainWal => {
            "Wrapped active statement in EXPLAIN (ANALYZE, BUFFERS, WAL) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInFirstRow => {
            "Wrapped active query in first-row LIMIT 1 subquery (not executed).".to_owned()
        }
        StatementTransformKind::ToggleUnionAll => {
            if added_union_all {
                "Switched top-level UNION to UNION ALL in active SQL query (not executed)."
                    .to_owned()
            } else {
                "Switched top-level UNION ALL to UNION in active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInExplainYaml => {
            "Wrapped active statement in EXPLAIN (FORMAT YAML) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInExplainNoTiming => {
            "Wrapped active statement in EXPLAIN (ANALYZE, BUFFERS, TIMING OFF) (not executed)."
                .to_owned()
        }
        StatementTransformKind::WrapInExplainXml => {
            "Wrapped active statement in EXPLAIN (FORMAT XML) (not executed).".to_owned()
        }
        StatementTransformKind::ToggleNowait => {
            if added_nowait {
                "Added NOWAIT to row-lock clause in active SQL query (not executed).".to_owned()
            } else {
                "Removed NOWAIT from row-lock clause in active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInExplainSummary => {
            "Wrapped active statement in EXPLAIN (SUMMARY ON) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInExplainSettings => {
            "Wrapped active statement in EXPLAIN (SETTINGS ON) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInExplainVerbose => {
            "Wrapped active statement in EXPLAIN (VERBOSE) (not executed).".to_owned()
        }
        StatementTransformKind::ToggleSkipLocked => {
            if added_skip_locked {
                "Added SKIP LOCKED to row-lock clause in active SQL query (not executed)."
                    .to_owned()
            } else {
                "Removed SKIP LOCKED from row-lock clause in active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::WrapInExplainBuffers => {
            "Wrapped active SQL statement in EXPLAIN (BUFFERS) (not executed).".to_owned()
        }
        StatementTransformKind::WrapInColumnNulls => {
            "Wrapped active SQL query in per-column NULL profile (not executed).".to_owned()
        }
        StatementTransformKind::ToggleIntersectAll => {
            if added_intersect_all {
                "Switched top-level INTERSECT to INTERSECT ALL in active SQL query (not executed)."
                    .to_owned()
            } else {
                "Switched top-level INTERSECT ALL to INTERSECT in active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::ToggleExceptAll => {
            if added_except_all {
                "Switched top-level EXCEPT to EXCEPT ALL in active SQL query (not executed)."
                    .to_owned()
            } else {
                "Switched top-level EXCEPT ALL to EXCEPT in active SQL query (not executed)."
                    .to_owned()
            }
        }
        StatementTransformKind::ToggleConcurrently => {
            concurrently_notice(&replacement, added_ddl_keywords)
        }
        StatementTransformKind::ToggleNotValid => {
            if added_ddl_keywords {
                "Added NOT VALID to active ALTER TABLE statement (not executed); existing rows stay unchecked until VALIDATE CONSTRAINT."
                    .to_owned()
            } else {
                "Removed NOT VALID from active ALTER TABLE statement (not executed); every existing row is now checked while the lock is held."
                    .to_owned()
            }
        }
        StatementTransformKind::ToggleIfExists => {
            if added_ddl_keywords {
                "Added IF EXISTS to active DROP statement (not executed)."
                    .to_owned()
            } else {
                "Removed IF EXISTS from active DROP statement (not executed).".to_owned()
            }
        }
        StatementTransformKind::ToggleIfNotExists => {
            if added_ddl_keywords {
                "Added IF NOT EXISTS to active CREATE statement (not executed); an existing object is kept as is, not compared."
                    .to_owned()
            } else {
                "Removed IF NOT EXISTS from active CREATE statement (not executed).".to_owned()
            }
        }
        StatementTransformKind::WrapInTransaction => {
            "Wrapped active SQL statement in BEGIN ... ROLLBACK (not executed).".to_owned()
        }
        StatementTransformKind::DeleteStatement => {
            "Deleted active SQL statement (not executed).".to_owned()
        }
        StatementTransformKind::StripComments => {
            "Stripped SQL comments from active statement (not executed).".to_owned()
        }
        StatementTransformKind::Minify => {
            "Collapsed active SQL statement onto one line (not executed).".to_owned()
        }
        StatementTransformKind::UppercaseKeywords => {
            "Uppercased SQL keywords in active statement (not executed).".to_owned()
        }
        StatementTransformKind::LowercaseKeywords => {
            "Lowercased SQL keywords in active statement (not executed).".to_owned()
        }
        StatementTransformKind::Duplicate => {
            "Duplicated active SQL statement (not executed).".to_owned()
        }
    });
    Vec::new()
}

fn begin_copy_statement_sql(model: &mut Model) -> Vec<Effect> {
    let extracted = match crate::query::statement_ops::extract_statement_for_copy(
        model.editor.text(),
        model.editor.cursor(),
    ) {
        Ok(stmt) => stmt,
        Err(crate::query::statement_ops::StatementOpError::TooLarge) => {
            model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
            return Vec::new();
        }
        Err(err) => {
            model.buffer_notice = Some(err.message());
            return Vec::new();
        }
    };
    if !model.clipboard_osc52 {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Disabled);
        return Vec::new();
    }
    let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(extracted.text) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    let bytes = payload.len();
    let characters = payload.characters();
    drop(payload);

    model.clipboard_notice = None;
    model.review_scroll = 0;
    model.pending_copy_kind = crate::app::model::CopyKind::StatementSql;
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: crate::query::JobId(model.editor.revision()),
        source_row: extracted.start_line,
        column: extracted.end_line,
        bytes,
        characters,
    });
    Vec::new()
}

/// Help owns reading/navigation, while explicit commands reveal their target
/// surface before using the existing handler and its safety checks.
fn help_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let view = crate::ui::help::build(
        model,
        &model.presentation,
        ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1),
    );
    if let Some(offset) = view.navigate(&action) {
        model.help_scroll = offset;
        return Vec::new();
    }
    match action {
        Action::ToggleHelp | Action::Dismiss | Action::Activate => {
            model.help_open = false;
            Vec::new()
        }
        Action::OpenPalette => {
            model.palette = Some(crate::app::palette::Palette::over_commands(
                palette_entries(model),
                crate::app::discovery::palette_note(model),
            ));
            Vec::new()
        }
        Action::OpenSetup => open_setup_overlay(model, false),
        Action::BeginPrefix => {
            // Retain help until the continuation identifies the command.
            // Pane chords must still respect their existing modal no-op rule.
            begin_prefix(model);
            Vec::new()
        }
        Action::Insert(_)
        | Action::Backspace
        | Action::DeleteForward
        | Action::DeleteWordLeft
        | Action::ToggleLineComment
        | Action::DuplicateLine
        | Action::MoveLineUp
        | Action::MoveLineDown
        | Action::Undo
        | Action::Redo
        | Action::Move(_)
        | Action::MovePage(_)
        | Action::MoveWord(_)
        | Action::FocusNext
        | Action::ShrinkPane
        | Action::GrowPane
        | Action::ZoomPane => Vec::new(),
        other => {
            model.help_open = false;
            apply_action(model, other)
        }
    }
}

fn switch_theme_action(model: &mut Model) -> Vec<Effect> {
    if model.password_prompt.is_some()
        || model.parameter_prompt.is_some()
        || model.name_prompt.is_some()
        || model.connection_details
        || model.prefix_pending
        || model.pending_import.is_some()
        || model.pending_operation.is_some()
        || model.pending_run.is_some()
        || model.pending_plan.is_some()
        || model.pending_copy.is_some()
        || model.update_prompt.is_some()
        || model.pending_update.is_some()
        || model.setup.is_some()
        || model.palette.is_some()
        || model.help_open
        || theme_switch_blocked_by_overlay(model)
    {
        return Vec::new();
    }
    match model.theme_catalog.cycle(&model.presentation.theme) {
        Ok(theme) => {
            let outgoing = std::mem::replace(&mut model.presentation.theme, theme);
            if model.allows_motion() {
                model.motion.begin_theme_curtain(outgoing);
            }
        }
        Err(reason) => {
            let diagnostic = crate::diagnostics::Diagnostic::new(
                crate::diagnostics::DiagnosticKind::Internal,
                "the theme could not be switched",
                "switching the session theme",
            )
            .likely_cause(reason.to_string())
            .next_action("continue in the current theme, or save your SQL before restarting");
            if let Some(existing) = model.error.as_mut() {
                let note = crate::diagnostics::TechnicalField {
                    label: "Theme switching".into(),
                    value: diagnostic.headline,
                };
                if let Some(field) = existing
                    .technical
                    .iter_mut()
                    .find(|field| field.label == note.label)
                {
                    *field = note;
                } else {
                    existing.technical.push(note);
                }
            } else {
                model.error = Some(diagnostic);
            }
        }
    }
    Vec::new()
}

fn theme_switch_blocked_by_overlay(model: &Model) -> bool {
    model.notice_details.is_some()
        || model.inspector.is_some()
        || model.definition.is_some()
        || model.schema_diagram.is_some()
        || model.server_activity.is_some()
        || model.security_audit.is_some()
        || model.schema_diff.is_some()
        || model.import_wizard.is_some()
        || model.routine_runner.is_some()
        || model.maintenance_ops.is_some()
        || model.completion.menu.is_some()
        || model.find_replace.is_some()
        || model.tree.filtering
        || model.result_filtering
}

fn pane_input_owned(model: &Model) -> bool {
    theme_switch_blocked_by_overlay(model)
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
        || model.sql_runbook.is_some()
}

fn quit(model: &mut Model) -> Vec<Effect> {
    prepare_to_quit(model);
    vec![Effect::Quit]
}

fn prepare_to_quit(model: &mut Model) {
    model.pinned_result = None;
    model.result_diff = None;
    model.result_diff_notice = None;
    model.should_quit = true;
}

fn apply_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if let Some(saving) = &mut model.saving_query {
        if saving.then_quit && action == Action::Quit {
            return quit(model);
        }
        if matches!(action, Action::Dismiss | Action::Cancel) {
            saving.then_quit = false;
        }
    }
    if action == Action::Quit && (quit_waits_for_save(model) || asked_before_quitting(model)) {
        return Vec::new();
    }
    if model.quit_question == QuitQuestion::Answering {
        match action {
            // It closes one layer, and the question is the top one.
            Action::Dismiss => return Vec::new(),
            // The question says that this key cancels, so it does, even where
            // the screen or the key guide underneath keeps it for itself.
            Action::Cancel if matches!(model.phase, QueryPhase::Running { .. }) => {
                return cancel_query(model);
            }
            Action::Cancel => model.prefix_pending = false,
            _ => {}
        }
    }
    if matches!(action, Action::SwitchTheme) {
        return switch_theme_action(model);
    }
    model.layout_notice = None;
    model.buffer_notice = None;
    model.insert_template_notice = None;
    model.find_notice = None;
    if action == Action::BeginPrefix
        && !crate::ui::layout::usable_terminal_size(model.size.0, model.size.1)
    {
        return Vec::new();
    }
    // Reshaping a pane must not dismiss an input owner and act underneath it.
    if (model.help_open || pane_input_owned(model))
        && matches!(
            action,
            Action::ShrinkPane | Action::GrowPane | Action::ZoomPane
        )
    {
        return Vec::new();
    }
    // Modes are peeled in a fixed order, highest first. Getting this wrong is
    // how typing in the editor starts doing surprising things, so the order is
    // stated once here and tested directly.
    // The password prompt is peeled first. Nothing else can be done until the
    // connection is open, and a character typed into it must not reach anything
    // that could keep it.
    if model.password_prompt.is_some() {
        return reconnect_prompt_action(model, action);
    }
    if model.setup.is_some() {
        return handle_setup_action(model, action);
    }
    if model.parameter_prompt.is_some() {
        return parameter_action(model, action);
    }
    if model.name_prompt.is_some() {
        return name_action(model, action);
    }
    if model.connection_details {
        return connection_details_action(model, action);
    }
    if model.prefix_pending {
        return resolve_prefix(model, action);
    }
    if model.pending_import.is_some() {
        return import_confirmation_action(model, action);
    }
    if model.pending_operation.is_some() {
        return operation_confirmation_action(model, action);
    }
    if model.pending_run.is_some() {
        return confirmation_action(model, action);
    }
    if model.pending_plan.is_some() {
        return plan_confirmation_action(model, action);
    }
    if model.pending_copy.is_some() {
        return copy_confirmation_action(model, action);
    }
    if model.update_prompt.is_some() {
        return update_prompt_action(model, action);
    }
    if model.pending_update.is_some() {
        return pending_update_action(model, action);
    }
    if model.palette.is_some() {
        return palette_action(model, action);
    }
    if model.notice_details.is_some() {
        return notice_details_action(model, action);
    }
    if model.help_open {
        return help_action(model, action);
    }
    // Keep the owner until the continuation identifies the command. Layout
    // actions then remain no-ops; other commands retain their normal handler.
    if matches!(action, Action::BeginPrefix) && pane_input_owned(model) {
        begin_prefix(model);
        return Vec::new();
    }
    if model.completion.menu.is_some() {
        return completion_action(model, action);
    }
    if model.find_replace.is_some() {
        return find_replace_action(model, action);
    }
    if model.tree.filtering {
        return filter_action(model, action);
    }
    if model.result_filtering {
        return result_filter_action(model, action);
    }
    if model.inspector.is_some() {
        return inspector_action(model, action);
    }
    if model.definition.is_some() {
        return definition_action(model, action);
    }
    if model.schema_diagram.is_some() {
        return schema_diagram_action(model, action);
    }
    if model.server_activity.is_some() {
        return server_activity_action(model, action);
    }
    if model.security_audit.is_some() {
        return security_audit_action(model, action);
    }
    if model.schema_diff.is_some() {
        return schema_diff_action(model, action);
    }
    if model.import_wizard.is_some() {
        return import_wizard_action(model, action);
    }
    if model.routine_runner.is_some() {
        return routine_runner_action(model, action);
    }
    if model.maintenance_ops.is_some() {
        return maintenance_ops_action(model, action);
    }
    if model.query_performance.is_some() {
        return query_performance_action(model, action);
    }
    if model.index_advisor.is_some() {
        return index_advisor_action(model, action);
    }
    if model.wal_observability.is_some() {
        return wal_observability_action(model, action);
    }
    if model.connection_pool.is_some() {
        return connection_pool_action(model, action);
    }
    if model.data_masking.is_some() {
        return data_masking_action(model, action);
    }
    if model.data_sync.is_some() {
        return data_sync_action(model, action);
    }
    if model.synthetic_seed.is_some() {
        return synthetic_seed_action(model, action);
    }
    if model.snippet_library.is_some() {
        return snippet_library_action(model, action);
    }
    if model.lint_findings.is_some() {
        return lint_findings_action(model, action);
    }
    if model.logical_replication.is_some() {
        return logical_replication_action(model, action);
    }
    if model.cluster_config.is_some() {
        return cluster_config_action(model, action);
    }
    if model.data_browser.is_some() {
        return data_browser_action(model, action);
    }
    if model.plan_diff.is_some() {
        return plan_diff_action(model, action);
    }
    if model.result_analytics.is_some() {
        return result_analytics_action(model, action);
    }
    if model.result_diff.is_some() {
        return result_diff_action(model, action);
    }
    if model.query_bench.is_some() {
        return query_bench_action(model, action);
    }
    if model.schema_snapshot.is_some() {
        return schema_snapshot_action(model, action);
    }
    if model.sql_runbook.is_some() {
        return sql_runbook_action(model, action);
    }
    if model.focus == Focus::Objects
        && !matches!(action, Action::Quit | Action::ToggleHelp)
        && let Some(effects) = objects_action(model, &action)
    {
        return effects;
    }

    match action {
        Action::Quit => quit(model),
        Action::SwitchTheme => switch_theme_action(model),
        Action::ToggleHelp => {
            model.help_open = !model.help_open;
            if model.help_open {
                model.help_scroll = 0;
            }
            Vec::new()
        }
        Action::Dismiss => {
            // One layer at a time, in the order they were opened. Dismissing an
            // error the user has not read is the more expensive mistake, so it
            // goes last.
            if model.plan.is_visible() && !model.plan.is_loading() {
                model.plan.clear();
            } else if model.help_open {
                model.help_open = false;
            } else if model.focus == Focus::Results && !model.result_filter.is_empty() {
                model.result_filter.clear();
            } else if !model.tree.filter.is_empty() {
                model.tree.filter.clear();
            } else if model.error.is_some() {
                model.error = None;
                model.error_expanded = false;
                clear_error_location(model);
            } else if model.watch.is_some() {
                model.watch = None;
            } else {
                model.error = None;
                model.error_expanded = false;
                clear_error_location(model);
            }
            Vec::new()
        }
        Action::ToggleErrorDetail => {
            model.error_expanded = !model.error_expanded;
            Vec::new()
        }
        Action::FocusNext => {
            let previous = model.focus;
            model.focus = model.focus.next(model.sidebar_visible);
            if model.focus != previous && model.allows_motion() {
                model.motion.begin_focus_pulse();
            }
            Vec::new()
        }
        Action::ShrinkPane | Action::GrowPane | Action::ZoomPane => {
            adjust_panes(model, &action);
            Vec::new()
        }
        Action::ToggleSidebar => {
            let previous = model.focus;
            let shown = objects_pane_drawn(model);
            model.sidebar_visible = !model.sidebar_visible;
            if !model.sidebar_visible && model.focus == Focus::Objects {
                model.focus = Focus::Editor;
            }
            // A zoomed pane or a narrow terminal shows one pane at a time.
            if objects_pane_drawn(model) == shown {
                model.buffer_notice = Some(
                    if model.sidebar_visible {
                        "The object tree is on, but out of sight."
                    } else {
                        "The object tree is off."
                    }
                    .to_owned(),
                );
            }
            if model.focus != previous && model.allows_motion() {
                model.motion.begin_focus_pulse();
            }
            // The tree loads the first time it is shown, not at startup, so a
            // user who never opens it never pays for it.
            if model.sidebar_visible
                && model.connection.is_usable()
                && model.tree.roots.is_empty()
                && !model.tree.loading
            {
                return reload_effects(model);
            }
            Vec::new()
        }
        Action::OpenPalette => {
            model.palette = Some(crate::app::palette::Palette::over_commands(
                palette_entries(model),
                crate::app::discovery::palette_note(model),
            ));
            Vec::new()
        }
        Action::OpenSetup => open_setup_overlay(model, false),
        Action::OpenConnectionPicker => {
            if crate::app::discovery::action_is_available(model, &Action::OpenConnectionPicker) {
                let mut picker =
                    crate::app::palette::Palette::over_connections(connection_entries(model));
                if matches!(
                    model.transaction,
                    crate::query::result::TransactionState::Open
                        | crate::query::result::TransactionState::Failed
                ) {
                    picker.context_note = Some(
                        "A transaction is open. Connecting rolls it back, also to the same server."
                            .to_owned(),
                    );
                }
                model.palette = Some(picker);
                Vec::new()
            } else {
                refuse(model, &Action::OpenConnectionPicker)
            }
        }
        // What the command changes is out of sight, so the change could not be seen.
        ref grid if crate::app::discovery::grid_command_waits_for(model, grid).is_some() => {
            let reason =
                crate::app::discovery::grid_command_waits_for(model, grid).unwrap_or_default();
            say(model, reason)
        }
        Action::OpenResultControls => open_result_controls(model),
        Action::JumpToResultColumn => apply_grid_command(model, GridCommand::JumpToColumn),
        Action::JumpToResultRow => apply_grid_command(model, GridCommand::JumpToRow),
        Action::SortResultColumn => apply_grid_command(model, GridCommand::SortSelected),
        Action::ToggleFreezeFirstColumn => {
            apply_grid_command(model, GridCommand::ToggleFreezeFirst)
        }
        Action::ResetResultView => apply_grid_command(model, GridCommand::Reset),
        Action::HideResultColumn => apply_grid_command(model, GridCommand::HideSelected),
        Action::ShowAllResultColumns => apply_grid_command(model, GridCommand::ShowAllColumns),
        Action::ToggleColumnStats => apply_grid_command(model, GridCommand::ToggleColumnStats),
        Action::NarrowColumn => apply_grid_command(model, GridCommand::NarrowSelected),
        Action::WidenColumn => apply_grid_command(model, GridCommand::WidenSelected),
        Action::BeginPrefix => {
            begin_prefix(model);
            Vec::new()
        }
        // The filter key belongs to whatever is being looked at. In the results
        // that means the rows; anywhere else it means the object tree.
        Action::StartFilter if model.plan.is_visible() => {
            let reason = crate::app::discovery::hides_result_grid(model).unwrap_or_default();
            say(model, reason)
        }
        Action::StartFilter if model.focus == Focus::Results => {
            if model.phase.is_busy() {
                model.buffer_notice =
                    Some("Query running; cancel or wait before filtering results.".to_string());
            } else if model.transaction == crate::query::result::TransactionState::Failed {
                model.buffer_notice =
                    Some("Transaction failed; run ROLLBACK before filtering results.".to_string());
            } else if model.visible_result().is_none() {
                model.buffer_notice =
                    Some("Run a query with rows before filtering results.".to_string());
            } else {
                model.result_filtering = true;
            }
            Vec::new()
        }
        // The same key as in the object tree. A plan has no rows to filter.
        Action::Insert('/') if model.focus == Focus::Results => {
            apply_action(model, Action::StartFilter)
        }
        Action::StartFilter => {
            let previous = model.focus;
            model.focus = Focus::Objects;
            model.sidebar_visible = true;
            if model.focus != previous && model.allows_motion() {
                model.motion.begin_focus_pulse();
            }
            begin_tree_filter(model)
        }
        Action::ReloadObjects => {
            if !model.connection.is_usable() {
                return refuse(model, &Action::ReloadObjects);
            }
            reload_effects(model)
        }
        Action::Complete if model.focus == Focus::Editor => {
            open_completion(model, true);
            Vec::new()
        }
        Action::Complete => refuse(model, &Action::Complete),
        // Enter in the editor is a line break that keeps the indentation of the
        // line it left. It must go through `insert_newline` rather than
        // `insert('\n')`: the indentation rule lives there, and this is the only
        // path a key press ever takes to reach it.
        Action::Activate if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.insert_newline());
            Vec::new()
        }
        // In the results pane, Enter means "show me this value in full", which
        // is the only thing there is to do to a cell.
        Action::Activate if model.focus == Focus::Results => {
            if model.plan.document().is_some() {
                model.plan.toggle_selected();
            } else {
                toggle_inspector(model);
            }
            Vec::new()
        }
        Action::Activate => Vec::new(),
        Action::SaveQuery => {
            if model.editor.text().trim().is_empty() {
                return refuse(model, &Action::SaveQuery);
            }
            model.name_prompt = Some(crate::app::model::NamePrompt::for_query(
                model
                    .buffers
                    .active_buffer()
                    .saved_query_name
                    .clone()
                    .unwrap_or_default(),
                model.editor_submission(None),
            ));
            Vec::new()
        }
        Action::ExportRows => {
            if refuse_unavailable_result(model) {
                return Vec::new();
            }
            if model.plan.is_visible() {
                return refuse(model, &Action::ExportRows);
            }
            // Only what is on screen can be written, so there has to be
            // something on screen.
            let Some(set) = model.visible_result() else {
                return refuse(model, &Action::ExportRows);
            };
            let matching = model.displayed_rows().len();
            if matching == 0 {
                return refuse(model, &Action::ExportRows);
            }
            model.palette = Some(crate::app::palette::Palette::over_export_formats(
                export_format_entries(),
                export_note(model, set, matching),
            ));
            Vec::new()
        }
        Action::OpenQuery => saved_queries::open_picker(model, Purpose::SavedQueries),
        Action::RemoveSavedQuery => saved_queries::open_picker(model, Purpose::RemoveSavedQueries),
        Action::PreparePsqlCommand => {
            guided_commands::prepare(model);
            Vec::new()
        }
        Action::EditPsqlArguments => {
            guided_commands::open_arguments(model);
            Vec::new()
        }
        Action::RemovePsqlCommand => {
            guided_commands::review_removal(model);
            Vec::new()
        }
        Action::ShowDefinition => show_definition(model),
        Action::ShowDependencies => show_dependencies(model),
        Action::SchemaDiagram => schema_diagram_open(model),
        Action::ServerActivity => server_activity_open(model),
        Action::SecurityAudit => security_audit_open(model),
        Action::SchemaDiff => schema_diff_open(model),
        Action::ImportData => import_wizard_open(model),
        Action::RoutineRunner => routine_runner_open(model),
        Action::MaintenanceOps => maintenance_ops_open(model),
        Action::QueryPerformance => query_performance_open(model),
        Action::IndexAdvisor => index_advisor_open(model),
        Action::WalObservability => wal_observability_open(model),
        Action::ConnectionPool => connection_pool_open(model),
        Action::DataMasking => data_masking_open(model),
        Action::DataSync => data_sync_open(model),
        Action::SyntheticSeed => synthetic_seed_open(model),
        Action::NewEditorBuffer => {
            clear_find_replace(model);
            let previous_count = model.buffers.count();
            let previous_focus = model.focus;
            let previous_buffer_id = model.buffers.active_buffer().id;
            model.sync_active_buffer_from_editor();
            model.buffers.new_buffer(None, None);
            sync_editor_after_buffer_change(model, previous_buffer_id);
            model.focus = Focus::Editor;
            if model.allows_motion() {
                if model.buffers.count() > previous_count {
                    model.motion.begin_tab_glide();
                }
                if model.focus != previous_focus {
                    model.motion.begin_focus_pulse();
                }
            }
            Vec::new()
        }
        Action::CloseEditorBuffer => {
            clear_find_replace(model);
            if asked_before_closing(model, false) {
                return Vec::new();
            }
            let previous_count = model.buffers.count();
            let previous_buffer_id = model.buffers.active_buffer().id;
            let nothing_to_close = previous_count == 1 && model.editor.text().is_empty();
            if model.buffers.close_active() {
                if nothing_to_close {
                    only_buffer_notice(model);
                } else {
                    unseen_editor_notice(model, "Closed the editor buffer.".to_owned());
                }
                sync_editor_after_buffer_change(model, previous_buffer_id);
                if previous_count > 1 && model.allows_motion() {
                    model.motion.begin_tab_glide();
                }
            } else {
                model.buffer_notice = Some("Buffer is pinned; unpin it before closing.".to_owned());
            }
            Vec::new()
        }
        Action::NextEditorBuffer => {
            clear_find_replace(model);
            let previous_idx = model.buffers.active_idx;
            let previous_buffer_id = model.buffers.active_buffer().id;
            model.sync_active_buffer_from_editor();
            model.buffers.next_buffer();
            let title = model.buffers.active_buffer().title.clone();
            unseen_editor_notice(model, format!("The editor holds {title} now."));
            only_buffer_notice(model);
            sync_editor_after_buffer_change(model, previous_buffer_id);
            if model.buffers.active_idx != previous_idx && model.allows_motion() {
                model.motion.begin_tab_glide();
            }
            Vec::new()
        }
        Action::PrevEditorBuffer => {
            clear_find_replace(model);
            let previous_idx = model.buffers.active_idx;
            let previous_buffer_id = model.buffers.active_buffer().id;
            model.sync_active_buffer_from_editor();
            model.buffers.prev_buffer();
            let title = model.buffers.active_buffer().title.clone();
            unseen_editor_notice(model, format!("The editor holds {title} now."));
            only_buffer_notice(model);
            sync_editor_after_buffer_change(model, previous_buffer_id);
            if model.buffers.active_idx != previous_idx && model.allows_motion() {
                model.motion.begin_tab_glide();
            }
            Vec::new()
        }
        Action::SwitchEditorBuffer => {
            clear_find_replace(model);
            model.sync_active_buffer_from_editor();
            let entries = editor_buffer_entries(model);
            model.palette = Some(crate::app::palette::Palette::over_editor_buffers(
                entries,
                model.buffers.active_idx,
            ));
            Vec::new()
        }
        Action::DuplicateEditorBuffer => {
            clear_find_replace(model);
            let previous_buffer_id = model.buffers.active_buffer().id;
            model.sync_active_buffer_from_editor();
            if model.buffers.duplicate_active().is_some() {
                sync_editor_after_buffer_change(model, previous_buffer_id);
                model.focus = Focus::Editor;
                model.buffer_notice = None;
                if model.allows_motion() {
                    model.motion.begin_tab_glide();
                }
            } else {
                model.buffer_notice = Some(format!(
                    "Close a tab before duplicating. {} tabs are open.",
                    crate::buffer::MAX_EDITOR_BUFFERS
                ));
            }
            Vec::new()
        }
        Action::CloseOtherEditorBuffers => {
            clear_find_replace(model);
            model.sync_active_buffer_from_editor();
            if asked_before_closing(model, true) {
                return Vec::new();
            }
            let (closed, kept_pinned) = model.buffers.close_others();
            model.buffer_notice = if closed == 0 && kept_pinned == 0 {
                Some("Only the active editor buffer is open.".to_owned())
            } else if closed == 0 {
                Some(format!(
                    "No unpinned other buffers to close; kept {kept_pinned} pinned tab{}.",
                    if kept_pinned == 1 { "" } else { "s" }
                ))
            } else if kept_pinned > 0 {
                Some(format!(
                    "Closed {closed} buffer{}; kept {kept_pinned} pinned tab{}.",
                    if closed == 1 { "" } else { "s" },
                    if kept_pinned == 1 { "" } else { "s" }
                ))
            } else {
                Some(format!(
                    "Closed {closed} other buffer{}.",
                    if closed == 1 { "" } else { "s" }
                ))
            };
            if closed > 0 && model.allows_motion() {
                model.motion.begin_tab_glide();
            }
            Vec::new()
        }
        Action::ToggleEditorSplit => {
            model.sync_active_buffer_from_editor();
            model.buffers.cycle_split_mode();
            let split = match model.buffers.split_mode {
                crate::buffer::EditorSplitMode::None => "The editor is not split now.",
                _ => "The editor is split now.",
            };
            unseen_editor_notice(model, split.to_owned());
            only_buffer_notice(model);
            Vec::new()
        }
        Action::TogglePinEditorBuffer => {
            model.sync_active_buffer_from_editor();
            // A lone buffer has no tab to carry the pin.
            model.buffer_notice = Some(
                if model.buffers.toggle_pin_active() {
                    "Pinned this buffer."
                } else {
                    "Unpinned this buffer."
                }
                .to_owned(),
            );
            if model.allows_motion() {
                model.motion.begin_tab_glide();
            }
            Vec::new()
        }
        Action::RenameEditorBuffer => {
            model.sync_active_buffer_from_editor();
            let current_title = model.buffers.active_buffer().title.clone();
            model.name_prompt = Some(crate::app::model::NamePrompt::for_buffer_rename(
                &current_title,
            ));
            Vec::new()
        }
        Action::SnippetLibrary => snippet_library_open(model),
        Action::RestoreSession => restore_session_action(model),
        Action::DiscardRecovery => discard_recovery_action(model),
        Action::LintBuffer => lint_buffer_open(model),
        Action::LogicalReplication => logical_replication_open(model),
        Action::ClusterConfig => cluster_config_open(model),
        Action::DataBrowser => data_browser_open(model),
        Action::PlanDiff => plan_diff_open(model),
        Action::ResultAnalytics => result_analytics_open(model),
        Action::PinResultSnapshot => {
            let effects = pin_result_snapshot(model);
            say_unseen(model, model.result_diff_notice.clone());
            effects
        }
        Action::CompareResultSnapshot => {
            let effects = compare_result_snapshot(model);
            say_unseen(model, model.result_diff_notice.clone());
            effects
        }
        Action::QueryBench => query_bench_open(model),
        Action::SchemaSnapshot => schema_snapshot_open(model),
        Action::SqlRunbook => sql_runbook_open(model),
        Action::StopWatch => {
            if model.watch.take().is_none() {
                return refuse(model, &Action::StopWatch);
            }
            Vec::new()
        }
        Action::OpenHistory => {
            if model.history_disabled {
                model.buffer_notice = Some(
                    "History is disabled in configuration (history.enabled = false).".to_owned(),
                );
            } else {
                model.palette = Some(crate::app::palette::Palette::from_history_entries(
                    &model.history,
                ));
            }
            Vec::new()
        }
        Action::StatementOutline => open_statement_outline(model),
        Action::ToggleHistoryRecording => {
            // Configuration wins: a session cannot turn on something the user
            // has switched off in their own file.
            if model.history_disabled {
                return refuse(model, &Action::ToggleHistoryRecording);
            }
            model.history_paused = !model.history_paused;
            // The header drops its mark in a narrow terminal.
            model.buffer_notice = Some(
                if model.history_paused {
                    "Recording of statements paused."
                } else {
                    "Recording of statements resumed."
                }
                .to_owned(),
            );
            Vec::new()
        }
        Action::ToggleExpandedRow => {
            model.expanded_row = !model.expanded_row;
            if model.visible_result().is_none() {
                row_layout_notice(model);
            }
            Vec::new()
        }
        Action::ToggleInspector => {
            toggle_inspector(model);
            Vec::new()
        }
        Action::ExplainPlan => begin_plan(model, false),
        Action::AnalyzePlan => begin_plan(model, true),
        Action::PlanJumpHotspot => plan_jump_hotspot(model),
        Action::PlanJumpEstimateMismatch => plan_jump_mismatch(model),
        Action::PlanJumpSeqScan => plan_jump_seq_scan(model),
        Action::PlanJumpNestedLoop => plan_jump_nested_loop(model),
        Action::PlanJumpIndexScan => plan_jump_index_scan(model),
        Action::PlanJumpParallel => plan_jump_parallel(model),
        Action::PlanJumpSort => plan_jump_sort(model),
        Action::PlanJumpHash => plan_jump_hash(model),
        Action::PlanJumpBufferRead => plan_jump_buffer_read(model),
        Action::PlanJumpCte => plan_jump_cte(model),
        Action::PlanJumpBitmapScan => plan_jump_bitmap_scan(model),
        Action::PlanJumpAggregate => plan_jump_aggregate(model),
        Action::PlanJumpMergeJoin => plan_jump_merge_join(model),
        Action::PlanJumpMaterialize => plan_jump_materialize(model),
        Action::PlanJumpAppend => plan_jump_append(model),
        Action::PlanJumpLimit => plan_jump_limit(model),
        Action::PlanJumpModifyTable => plan_jump_modify_table(model),
        Action::PlanJumpFunctionScan => plan_jump_function_scan(model),
        Action::PlanJumpTidScan => plan_jump_tid_scan(model),
        Action::PlanJumpWindow => plan_jump_window(model),
        Action::PlanJumpMultiLoop => plan_jump_multi_loop(model),
        Action::PlanJumpSubqueryScan => plan_jump_subquery_scan(model),
        Action::PlanJumpSetOp => plan_jump_setop(model),
        Action::PlanJumpLockRows => plan_jump_lock_rows(model),
        Action::PlanJumpValuesScan => plan_jump_values_scan(model),
        Action::PlanJumpUnique => plan_jump_unique(model),
        Action::PlanJumpResult => plan_jump_result(model),
        Action::PlanJumpProjectSet => plan_jump_project_set(model),
        Action::PlanJumpRecursiveUnion => plan_jump_recursive_union(model),
        Action::PlanJumpWorkTableScan => plan_jump_worktable_scan(model),
        Action::PlanJumpSampleScan => plan_jump_sample_scan(model),
        Action::PlanJumpTableFunction => plan_jump_table_function(model),
        Action::PlanJumpGroup => plan_jump_group(model),
        Action::PlanJumpMemoize => plan_jump_memoize(model),
        Action::PlanJumpIncrementalSort => plan_jump_incremental_sort(model),
        Action::PlanJumpSubplan => plan_jump_subplan(model),
        Action::PlanJumpIndexOnlyScan => plan_jump_index_only_scan(model),
        Action::PlanJumpGather => plan_jump_gather(model),
        Action::PlanJumpMergeAppend => plan_jump_merge_append(model),
        Action::PlanJumpAntiJoin => plan_jump_anti_join(model),
        Action::PlanJumpSemiJoin => plan_jump_semi_join(model),
        Action::PlanJumpOuterJoin => plan_jump_outer_join(model),
        Action::PlanJumpHeapFetches => plan_jump_heap_fetches(model),
        Action::PlanJumpLossyBitmap => plan_jump_lossy_bitmap(model),
        Action::PlanJumpWorkerShortfall => plan_jump_worker_shortfall(model),
        Action::PlanJumpNeverExecuted => plan_jump_never_executed(model),
        Action::PlanJumpDiskSpill => plan_jump_disk_spill(model),
        Action::PlanJumpFilterDiscard => plan_jump_filter_discard(model),
        Action::PlanExpandAll => plan_expand_all(model),
        Action::PlanCollapseAll => plan_collapse_all(model),
        Action::CopyPlanSummary => answer_copy(model, begin_copy_plan_summary),
        Action::CopyPlanNode => answer_copy(model, begin_copy_plan_node),
        Action::CopyPlanMarkdown => answer_copy(model, begin_copy_plan_markdown),
        Action::CopyPlanJson => answer_copy(model, begin_copy_plan_json),
        Action::CopyPlanCsv => answer_copy(model, begin_copy_plan_csv),
        Action::CopyPlanTsv => answer_copy(model, begin_copy_plan_tsv),
        Action::CopyPlanYaml => answer_copy(model, begin_copy_plan_yaml),
        Action::CopyPlanNdjson => answer_copy(model, begin_copy_plan_ndjson),
        Action::CopyPlanMermaid => answer_copy(model, begin_copy_plan_mermaid),
        Action::CopyPlanDot => answer_copy(model, begin_copy_plan_dot),
        Action::CopyPlanToml => answer_copy(model, begin_copy_plan_toml),
        Action::CopyPlanXml => answer_copy(model, begin_copy_plan_xml),
        Action::CopyPlanHtml => answer_copy(model, begin_copy_plan_html),
        Action::CopyPlanAscii => answer_copy(model, begin_copy_plan_ascii),
        Action::CopyPlanTree => answer_copy(model, begin_copy_plan_tree),
        Action::CopyValue => answer_copy(model, begin_copy),
        Action::CopyRowAsJson => begin_copy_retained(model, crate::app::model::CopyKind::RowJson),
        Action::InsertRowSql => insert_row_sql(model),
        Action::CopyRowAsCsv => begin_copy_retained(model, crate::app::model::CopyKind::RowCsv),
        Action::CopyRowAsTsv => begin_copy_retained(model, crate::app::model::CopyKind::RowTsv),
        Action::CopyRowAsMarkdown => {
            begin_copy_retained(model, crate::app::model::CopyKind::RowMarkdown)
        }
        Action::CopyTableAsMarkdown => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableMarkdown)
        }
        Action::CopyTableAsCsv => begin_copy_retained(model, crate::app::model::CopyKind::TableCsv),
        Action::CopyTableAsJson => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableJson)
        }
        Action::CopyTableAsTsv => begin_copy_retained(model, crate::app::model::CopyKind::TableTsv),
        Action::CopyTableAsNdjson => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableNdjson)
        }
        Action::CopyTableAsInsertSql => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableInsertSql)
        }
        Action::CopyColumnValues => {
            begin_copy_retained(model, crate::app::model::CopyKind::ColumnValues)
        }
        Action::CopyColumnDistinctValues => {
            begin_copy_retained(model, crate::app::model::CopyKind::ColumnDistinctValues)
        }
        Action::CopyColumnInList => {
            begin_copy_retained(model, crate::app::model::CopyKind::ColumnInList)
        }
        Action::CopyColumnStats => {
            begin_copy_retained(model, crate::app::model::CopyKind::ColumnStats)
        }
        Action::CopyTableValuesCte => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableValuesCte)
        }
        Action::CopyTableAsYaml => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableYaml)
        }
        Action::CopyTableColumnarJson => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableColumnarJson)
        }
        Action::CopyTableHtml => begin_copy_retained(model, crate::app::model::CopyKind::TableHtml),
        Action::CopyTableSqlValues => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableSqlValues)
        }
        Action::CopyTableToml => begin_copy_retained(model, crate::app::model::CopyKind::TableToml),
        Action::CopyTableXml => begin_copy_retained(model, crate::app::model::CopyKind::TableXml),
        Action::CopyTableAscii => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableAscii)
        }
        Action::CopyTablePsql => begin_copy_retained(model, crate::app::model::CopyKind::TablePsql),
        Action::CopyTablePsqlExpanded => {
            begin_copy_retained(model, crate::app::model::CopyKind::TablePsqlExpanded)
        }
        Action::CopyTableCopyStdin => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableCopyStdin)
        }
        Action::CopyTableUpsertSql => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableUpsertSql)
        }
        Action::CopyTableTypedValuesCte => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableTypedValuesCte)
        }
        Action::CopyTableCreateTableSql => {
            begin_copy_retained(model, crate::app::model::CopyKind::TableCreateTableSql)
        }
        Action::CopyColumnJsonArray => {
            begin_copy_retained(model, crate::app::model::CopyKind::ColumnJsonArray)
        }
        Action::CopyColumnSqlLiterals => {
            begin_copy_retained(model, crate::app::model::CopyKind::ColumnSqlLiterals)
        }
        Action::CopyColumnMarkdownList => {
            begin_copy_retained(model, crate::app::model::CopyKind::ColumnMarkdownList)
        }
        Action::CopyRowAsYaml => begin_copy_retained(model, crate::app::model::CopyKind::RowYaml),
        Action::CopyRowHtml => begin_copy_retained(model, crate::app::model::CopyKind::RowHtml),
        Action::CopyRowToml => begin_copy_retained(model, crate::app::model::CopyKind::RowToml),
        Action::CopyRowXml => begin_copy_retained(model, crate::app::model::CopyKind::RowXml),
        Action::CopyRowSqlValues => {
            begin_copy_retained(model, crate::app::model::CopyKind::RowSqlValues)
        }
        Action::CopyRowAscii => begin_copy_retained(model, crate::app::model::CopyKind::RowAscii),
        Action::CopyRowPsqlExpanded => {
            begin_copy_retained(model, crate::app::model::CopyKind::RowPsqlExpanded)
        }
        Action::CopyRowCopyStdin => {
            begin_copy_retained(model, crate::app::model::CopyKind::RowCopyStdin)
        }
        Action::InsertValuesCte => insert_values_cte(model),
        Action::InsertResultColumnName => insert_result_column_sql(model, false),
        Action::InsertVisibleColumnList => insert_result_column_sql(model, true),
        Action::FilterBySelectedCell => filter_by_selected_cell(model),
        Action::ExcludeBySelectedCell => exclude_by_selected_cell(model),
        Action::FilterColumnNull => filter_selected_column_null(model, true),
        Action::FilterColumnNotNull => filter_selected_column_null(model, false),
        Action::ClearResultFilter => clear_result_filter(model),
        Action::InsertCellWhereClause => {
            insert_cell_where_predicate(model, CellWherePredicate::Equal)
        }
        Action::InsertCellNotEqualClause => {
            insert_cell_where_predicate(model, CellWherePredicate::NotEqual)
        }
        Action::InsertCellIlikeClause => {
            insert_cell_where_predicate(model, CellWherePredicate::Ilike)
        }
        Action::InsertCellNotIlikeClause => {
            insert_cell_where_predicate(model, CellWherePredicate::NotIlike)
        }
        Action::InsertCellIsNotDistinctClause => {
            insert_cell_where_predicate(model, CellWherePredicate::IsNotDistinctFrom)
        }
        Action::InsertCellIsDistinctClause => {
            insert_cell_where_predicate(model, CellWherePredicate::IsDistinctFrom)
        }
        Action::InsertCellGteClause => {
            insert_cell_where_predicate(model, CellWherePredicate::GreaterThanOrEqual)
        }
        Action::InsertCellLteClause => {
            insert_cell_where_predicate(model, CellWherePredicate::LessThanOrEqual)
        }
        Action::InsertCellGtClause => {
            insert_cell_where_predicate(model, CellWherePredicate::GreaterThan)
        }
        Action::InsertCellLtClause => {
            insert_cell_where_predicate(model, CellWherePredicate::LessThan)
        }
        Action::InsertCellLikeClause => {
            insert_cell_where_predicate(model, CellWherePredicate::Like)
        }
        Action::InsertCellNotLikeClause => {
            insert_cell_where_predicate(model, CellWherePredicate::NotLike)
        }
        Action::InsertCellPrefixClause => {
            insert_cell_where_predicate(model, CellWherePredicate::Prefix)
        }
        Action::InsertCellSuffixClause => {
            insert_cell_where_predicate(model, CellWherePredicate::Suffix)
        }
        Action::InsertCellIprefixClause => {
            insert_cell_where_predicate(model, CellWherePredicate::Iprefix)
        }
        Action::InsertCellIsuffixClause => {
            insert_cell_where_predicate(model, CellWherePredicate::Isuffix)
        }
        Action::InsertRowWhereClause => insert_row_where_clause(model),
        Action::InsertRowJsonbLiteral => insert_row_jsonb_literal(model),
        Action::InsertRowUpdateSql => insert_row_keyed_sql(model, KeyedRowSqlKind::Update),
        Action::InsertRowDeleteSql => insert_row_keyed_sql(model, KeyedRowSqlKind::Delete),
        Action::InsertRowUpsertSql => insert_row_keyed_sql(model, KeyedRowSqlKind::Upsert),
        Action::InsertFilterWhereClause => insert_filter_where_clause(model),
        Action::InsertResultOrderBy => insert_result_order_by(model),
        Action::InsertCellSqlLiteral => insert_cell_sql_literal(model),
        Action::InsertColumnInList => insert_column_in_list(model),
        Action::InsertColumnArrayLiteral => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::ArrayLiteral)
        }
        Action::InsertColumnAnyClause => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::AnyClause)
        }
        Action::InsertColumnNotAnyClause => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::NotAnyClause)
        }
        Action::InsertColumnUnnestCte => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::UnnestCte)
        }
        Action::InsertColumnValuesCte => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::ValuesCte)
        }
        Action::InsertColumnBetweenClause => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::BetweenClause)
        }
        Action::InsertColumnNotBetweenClause => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::NotBetweenClause)
        }
        Action::InsertColumnNotInList => {
            insert_column_collection_sql(model, ColumnCollectionSqlKind::NotInList)
        }
        Action::ObjectSelectPreview => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::SelectPreview)
        }
        Action::ObjectSelectLatest => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::SelectLatest)
        }
        Action::ObjectColumnDistribution => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnDistribution)
        }
        Action::ObjectColumnDistinct => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnDistinct)
        }
        Action::ObjectTableSize => insert_object_quick_sql(model, ObjectQuickSqlKind::TableSize),
        Action::ObjectTableStats => insert_object_quick_sql(model, ObjectQuickSqlKind::TableStats),
        Action::ObjectIndexUsage => insert_object_quick_sql(model, ObjectQuickSqlKind::IndexUsage),
        Action::ObjectColumnNullCheck => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnNullCheck)
        }
        Action::ObjectAnalyzeTemplate => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::AnalyzeTemplate)
        }
        Action::ObjectCollapseAll => object_collapse_all(model),
        Action::ClearObjectFilter => clear_object_filter(model),
        Action::ObjectColumnDuplicates => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnDuplicates)
        }
        Action::ObjectTableLocks => insert_object_quick_sql(model, ObjectQuickSqlKind::TableLocks),
        Action::ObjectTableConstraints => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableConstraints)
        }
        Action::ObjectTableTriggers => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableTriggers)
        }
        Action::ObjectTablePolicies => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TablePolicies)
        }
        Action::ObjectTableGrants => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableGrants)
        }
        Action::ObjectTableIoStats => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableIoStats)
        }
        Action::ObjectTablePartitions => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TablePartitions)
        }
        Action::ObjectColumnStats => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnStats)
        }
        Action::ObjectTableForeignKeys => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableForeignKeys)
        }
        Action::ObjectTableOptions => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableOptions)
        }
        Action::ObjectTableToast => insert_object_quick_sql(model, ObjectQuickSqlKind::TableToast),
        Action::ObjectColumnMinMax => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnMinMax)
        }
        Action::ObjectTableIndexes => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableIndexes)
        }
        Action::ObjectTableVacuumStatus => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableVacuumStatus)
        }
        Action::ObjectTableColumns => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableColumns)
        }
        Action::ObjectColumnLengthStats => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnLengthStats)
        }
        Action::ObjectTableRules => insert_object_quick_sql(model, ObjectQuickSqlKind::TableRules),
        Action::ObjectTableSequences => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableSequences)
        }
        Action::ObjectTableDependencies => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableDependencies)
        }
        Action::ObjectColumnPercentiles => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnPercentiles)
        }
        Action::ObjectTablePublications => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TablePublications)
        }
        Action::ObjectTableExtendedStats => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableExtendedStats)
        }
        Action::ObjectTableIndexIo => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableIndexIo)
        }
        Action::ObjectColumnWhitespaceCheck => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnWhitespaceCheck)
        }
        Action::ObjectTableInheritance => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableInheritance)
        }
        Action::ObjectTableComments => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableComments)
        }
        Action::ObjectTableReferencingViews => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableReferencingViews)
        }
        Action::ObjectColumnCaseConflicts => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnCaseConflicts)
        }
        Action::ObjectTableReplicaIdentity => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableReplicaIdentity)
        }
        Action::ObjectTableColumnDefaults => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableColumnDefaults)
        }
        Action::ObjectTableBloatEstimate => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableBloatEstimate)
        }
        Action::ObjectColumnCardinality => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnCardinality)
        }
        Action::ObjectTableAutovacuumThresholds => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableAutovacuumThresholds)
        }
        Action::ObjectTableUnusedIndexes => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableUnusedIndexes)
        }
        Action::ObjectTableColumnGrants => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableColumnGrants)
        }
        Action::ObjectColumnPatternProfile => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnPatternProfile)
        }
        Action::ObjectTableFreezeAge => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableFreezeAge)
        }
        Action::ObjectTableDuplicateIndexes => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableDuplicateIndexes)
        }
        Action::ObjectTableUnindexedFks => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableUnindexedFks)
        }
        Action::ObjectColumnEmptyVsNull => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnEmptyVsNull)
        }
        Action::ObjectTableInvalidIndexes => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableInvalidIndexes)
        }
        Action::ObjectTableHotUpdates => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableHotUpdates)
        }
        Action::ObjectTableColumnStorage => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableColumnStorage)
        }
        Action::ObjectColumnNonAscii => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnNonAscii)
        }
        Action::ObjectTableNotValidConstraints => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableNotValidConstraints)
        }
        Action::ObjectTableDisabledTriggers => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableDisabledTriggers)
        }
        Action::ObjectTableSeqVsIdxScans => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableSeqVsIdxScans)
        }
        Action::ObjectColumnRareValues => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnRareValues)
        }
        Action::ObjectTableCheckConstraints => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableCheckConstraints)
        }
        Action::ObjectTableDmlActivity => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableDmlActivity)
        }
        Action::ObjectTableColumnCollations => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableColumnCollations)
        }
        Action::ObjectColumnTopLengths => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnTopLengths)
        }
        Action::ObjectTableExclusionConstraints => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableExclusionConstraints)
        }
        Action::ObjectTableGeneratedColumns => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableGeneratedColumns)
        }
        Action::ObjectTablePartialIndexes => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TablePartialIndexes)
        }
        Action::ObjectColumnPrefixDistribution => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnPrefixDistribution)
        }
        Action::ObjectSelectSample => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::SelectSample)
        }
        Action::ObjectColumnIndexes => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnIndexes)
        }
        Action::ObjectTableVisibilityMap => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::TableVisibilityMap)
        }
        Action::ObjectColumnTimeBuckets => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnTimeBuckets)
        }
        Action::ObjectVacuumTemplate => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::VacuumTemplate)
        }
        Action::ObjectCreateIndexTemplate => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::CreateIndexTemplate)
        }
        Action::ObjectCountRows => insert_object_quick_sql(model, ObjectQuickSqlKind::CountRows),
        Action::ObjectInsertTemplate => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::InsertTemplate)
        }
        Action::ObjectUpdateTemplate => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::UpdateTemplate)
        }
        Action::ObjectDeleteTemplate => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::DeleteTemplate)
        }
        Action::ObjectColumnList => insert_object_quick_sql(model, ObjectQuickSqlKind::ColumnList),
        Action::ObjectInsertQualifiedName => {
            insert_object_quick_sql(model, ObjectQuickSqlKind::QualifiedName)
        }
        Action::ObjectCopyQualifiedName => answer_copy(model, begin_copy_object_qualified_name),
        Action::GenerateCellUpdate => {
            let effects = begin_cell_update(model);
            say_unseen(model, model.cell_update_notice.clone());
            effects
        }
        Action::RefreshResult => begin_refresh_result(model),
        Action::FormatBuffer => {
            format_buffer(model);
            Vec::new()
        }
        Action::FormatStatement => apply_statement_transform(model, StatementTransformKind::Format),
        Action::ToggleStatementComment => {
            apply_statement_transform(model, StatementTransformKind::ToggleComment)
        }
        Action::WrapStatementInCte => {
            apply_statement_transform(model, StatementTransformKind::WrapInCte)
        }
        Action::WrapStatementInCount => {
            apply_statement_transform(model, StatementTransformKind::WrapInCount)
        }
        Action::ToggleStatementLimit => {
            apply_statement_transform(model, StatementTransformKind::ToggleLimit)
        }
        Action::ToggleStatementExplain => {
            apply_statement_transform(model, StatementTransformKind::ToggleExplain)
        }
        Action::ToggleStatementDistinct => {
            apply_statement_transform(model, StatementTransformKind::ToggleDistinct)
        }
        Action::ToggleStatementReturning => {
            apply_statement_transform(model, StatementTransformKind::ToggleReturning)
        }
        Action::WrapStatementInSubquery => {
            apply_statement_transform(model, StatementTransformKind::WrapInSubquery)
        }
        Action::WrapStatementInTempTable => {
            apply_statement_transform(model, StatementTransformKind::WrapInTempTable)
        }
        Action::WrapStatementInJsonAgg => {
            apply_statement_transform(model, StatementTransformKind::WrapInJsonAgg)
        }
        Action::WrapStatementInDoBlock => {
            apply_statement_transform(model, StatementTransformKind::WrapInDoBlock)
        }
        Action::WrapStatementInExists => {
            apply_statement_transform(model, StatementTransformKind::WrapInExists)
        }
        Action::WrapStatementInTempView => {
            apply_statement_transform(model, StatementTransformKind::WrapInTempView)
        }
        Action::WrapStatementInMaterializedCte => {
            apply_statement_transform(model, StatementTransformKind::WrapInMaterializedCte)
        }
        Action::ToggleStatementForUpdate => {
            apply_statement_transform(model, StatementTransformKind::ToggleForUpdate)
        }
        Action::WrapStatementInNotMaterializedCte => {
            apply_statement_transform(model, StatementTransformKind::WrapInNotMaterializedCte)
        }
        Action::WrapStatementInRowNumber => {
            apply_statement_transform(model, StatementTransformKind::WrapInRowNumber)
        }
        Action::WrapStatementInPrepare => {
            apply_statement_transform(model, StatementTransformKind::WrapInPrepare)
        }
        Action::ToggleStatementOnConflictDoNothing => {
            apply_statement_transform(model, StatementTransformKind::ToggleOnConflictDoNothing)
        }
        Action::WrapStatementInNotExists => {
            apply_statement_transform(model, StatementTransformKind::WrapInNotExists)
        }
        Action::WrapStatementInJsonPretty => {
            apply_statement_transform(model, StatementTransformKind::WrapInJsonPretty)
        }
        Action::WrapStatementInExplainJson => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainJson)
        }
        Action::ToggleStatementFetchFirst => {
            apply_statement_transform(model, StatementTransformKind::ToggleFetchFirst)
        }
        Action::WrapStatementInExplainAnalyzeBuffers => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainAnalyzeBuffers)
        }
        Action::WrapStatementInRowJson => {
            apply_statement_transform(model, StatementTransformKind::WrapInRowJson)
        }
        Action::WrapStatementInDistinctCount => {
            apply_statement_transform(model, StatementTransformKind::WrapInDistinctCount)
        }
        Action::ToggleStatementOffset => {
            apply_statement_transform(model, StatementTransformKind::ToggleOffset)
        }
        Action::WrapStatementInExplainAnalyzeJson => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainAnalyzeJson)
        }
        Action::WrapStatementInResultChecksum => {
            apply_statement_transform(model, StatementTransformKind::WrapInResultChecksum)
        }
        Action::WrapStatementInDeclareCursor => {
            apply_statement_transform(model, StatementTransformKind::WrapInDeclareCursor)
        }
        Action::ToggleStatementForShare => {
            apply_statement_transform(model, StatementTransformKind::ToggleForShare)
        }
        Action::WrapStatementInExplainVerboseSettings => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainVerboseSettings)
        }
        Action::WrapStatementInDuplicateRows => {
            apply_statement_transform(model, StatementTransformKind::WrapInDuplicateRows)
        }
        Action::WrapStatementInTempTableDrop => {
            apply_statement_transform(model, StatementTransformKind::WrapInTempTableDrop)
        }
        Action::ToggleStatementForNoKeyUpdate => {
            apply_statement_transform(model, StatementTransformKind::ToggleForNoKeyUpdate)
        }
        Action::WrapStatementInExplainAnalyzeVerbose => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainAnalyzeVerbose)
        }
        Action::WrapStatementInSampleRows => {
            apply_statement_transform(model, StatementTransformKind::WrapInSampleRows)
        }
        Action::WrapStatementInDistinctRows => {
            apply_statement_transform(model, StatementTransformKind::WrapInDistinctRows)
        }
        Action::ToggleStatementForKeyShare => {
            apply_statement_transform(model, StatementTransformKind::ToggleForKeyShare)
        }
        Action::WrapStatementInExplainCostsOff => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainCostsOff)
        }
        Action::WrapStatementInExplainWal => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainWal)
        }
        Action::WrapStatementInFirstRow => {
            apply_statement_transform(model, StatementTransformKind::WrapInFirstRow)
        }
        Action::ToggleStatementUnionAll => {
            apply_statement_transform(model, StatementTransformKind::ToggleUnionAll)
        }
        Action::WrapStatementInExplainYaml => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainYaml)
        }
        Action::WrapStatementInExplainNoTiming => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainNoTiming)
        }
        Action::WrapStatementInExplainXml => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainXml)
        }
        Action::ToggleStatementNowait => {
            apply_statement_transform(model, StatementTransformKind::ToggleNowait)
        }
        Action::WrapStatementInExplainSummary => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainSummary)
        }
        Action::WrapStatementInExplainSettings => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainSettings)
        }
        Action::WrapStatementInExplainVerbose => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainVerbose)
        }
        Action::ToggleStatementSkipLocked => {
            apply_statement_transform(model, StatementTransformKind::ToggleSkipLocked)
        }
        Action::WrapStatementInExplainBuffers => {
            apply_statement_transform(model, StatementTransformKind::WrapInExplainBuffers)
        }
        Action::WrapStatementInColumnNulls => {
            apply_statement_transform(model, StatementTransformKind::WrapInColumnNulls)
        }
        Action::ToggleStatementIntersectAll => {
            apply_statement_transform(model, StatementTransformKind::ToggleIntersectAll)
        }
        Action::ToggleStatementExceptAll => {
            apply_statement_transform(model, StatementTransformKind::ToggleExceptAll)
        }
        Action::ToggleStatementConcurrently => {
            apply_statement_transform(model, StatementTransformKind::ToggleConcurrently)
        }
        Action::ToggleStatementNotValid => {
            apply_statement_transform(model, StatementTransformKind::ToggleNotValid)
        }
        Action::ToggleStatementIfExists => {
            apply_statement_transform(model, StatementTransformKind::ToggleIfExists)
        }
        Action::ToggleStatementIfNotExists => {
            apply_statement_transform(model, StatementTransformKind::ToggleIfNotExists)
        }
        Action::WrapStatementInTransaction => {
            apply_statement_transform(model, StatementTransformKind::WrapInTransaction)
        }
        Action::DeleteStatement => {
            apply_statement_transform(model, StatementTransformKind::DeleteStatement)
        }
        Action::StripStatementComments => {
            apply_statement_transform(model, StatementTransformKind::StripComments)
        }
        Action::MinifyStatement => apply_statement_transform(model, StatementTransformKind::Minify),
        Action::UppercaseStatementKeywords => {
            apply_statement_transform(model, StatementTransformKind::UppercaseKeywords)
        }
        Action::LowercaseStatementKeywords => {
            apply_statement_transform(model, StatementTransformKind::LowercaseKeywords)
        }
        Action::DuplicateStatement => {
            apply_statement_transform(model, StatementTransformKind::Duplicate)
        }
        Action::CopyStatementSql => answer_copy(model, begin_copy_statement_sql),
        Action::RunBuffer => {
            let sql = model.editor.text().to_owned();
            run(model, sql, None)
        }
        Action::RunStatement => run_statement(model),
        Action::Cancel => cancel_query(model),
        Action::Insert(ch) if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.insert(ch));
            open_completion(model, false);
            Vec::new()
        }
        Action::Backspace if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.backspace());
            open_completion(model, false);
            Vec::new()
        }
        Action::Insert(_) | Action::Backspace => Vec::new(),
        Action::Move(direction) => {
            move_selection(model, direction);
            Vec::new()
        }
        // Editing keys belong to the editor. Elsewhere they do nothing rather
        // than doing something that looks like an edit somewhere else.
        Action::DeleteForward if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.delete_forward());
            Vec::new()
        }
        Action::DeleteWordLeft if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.delete_word_left());
            Vec::new()
        }
        Action::ToggleLineComment if model.focus == Focus::Editor => {
            edit_editor(model, |editor| {
                editor.toggle_line_comment();
            });
            Vec::new()
        }
        Action::DuplicateLine if model.focus == Focus::Editor => {
            edit_editor(model, |editor| {
                editor.duplicate_line();
            });
            Vec::new()
        }
        line_move @ (Action::MoveLineUp | Action::MoveLineDown) if model.focus == Focus::Editor => {
            let upward = line_move == Action::MoveLineUp;
            let moved = edit_editor(model, |editor| {
                if upward {
                    editor.move_line_up()
                } else {
                    editor.move_line_down()
                }
            });
            if !moved {
                let (line, _) = model.editor.position();
                let at_boundary = if upward {
                    line == 1
                } else {
                    line == model.editor.line_count()
                };
                if !at_boundary {
                    model.buffer_notice = Some("CR would join LF.".to_owned());
                }
            }
            Vec::new()
        }
        Action::JumpToLine if model.focus == Focus::Editor => {
            model.sync_active_buffer_from_editor();
            let (current_line, _) = model.editor.position();
            let total_lines = model.editor.line_count();
            model.name_prompt = Some(crate::app::model::NamePrompt::for_jump_to_line(
                current_line,
                total_lines,
            ));
            Vec::new()
        }
        Action::NextStatement if model.focus == Focus::Editor => {
            if let Some(offset) = crate::query::statements::next_statement_start(
                model.editor.text(),
                model.editor.cursor(),
            ) {
                model.editor.set_cursor(offset);
                model.sync_active_buffer_from_editor();
                model.buffer_notice = None;
            } else {
                model.buffer_notice = Some("Already at the last SQL statement.".to_owned());
            }
            Vec::new()
        }
        Action::PrevStatement if model.focus == Focus::Editor => {
            if let Some(offset) = crate::query::statements::prev_statement_start(
                model.editor.text(),
                model.editor.cursor(),
            ) {
                model.editor.set_cursor(offset);
                model.sync_active_buffer_from_editor();
                model.buffer_notice = None;
            } else {
                model.buffer_notice = Some("Already at the first SQL statement.".to_owned());
            }
            Vec::new()
        }
        Action::DeleteLine if model.focus == Focus::Editor => {
            edit_editor(model, |editor| {
                editor.delete_line();
            });
            Vec::new()
        }
        Action::SetSearchPath => begin_set_search_path(model),
        Action::SetStatementTimeout => {
            begin_set_session_timeout(model, crate::connection::SessionTimeoutKind::Statement)
        }
        Action::SetLockTimeout => {
            begin_set_session_timeout(model, crate::connection::SessionTimeoutKind::Lock)
        }
        Action::SetIdleInTxTimeout => begin_set_session_timeout(
            model,
            crate::connection::SessionTimeoutKind::IdleInTransaction,
        ),
        Action::SetSessionTimezone => begin_set_session_timezone(model),
        Action::SetApplicationName => begin_set_application_name(model),
        Action::SetSessionRole => begin_set_session_role(model),
        Action::SetWorkMem => begin_set_work_mem(model),
        Action::SetSessionJit => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::Jit)
        }
        Action::SetEnableSeqscan => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableSeqscan)
        }
        Action::SetEnableIndexscan => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableIndexscan)
        }
        Action::SetEnableIndexonlyscan => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnableIndexonlyscan,
        ),
        Action::SetEnableBitmapscan => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnableBitmapscan,
        ),
        Action::SetEnableSort => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableSort)
        }
        Action::SetEnableHashagg => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableHashagg)
        }
        Action::SetEnableHashjoin => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableHashjoin)
        }
        Action::SetEnableNestloop => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableNestloop)
        }
        Action::SetEnableMergejoin => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableMergejoin)
        }
        Action::SetEnableMaterial => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableMaterial)
        }
        Action::SetEnableMemoize => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableMemoize)
        }
        Action::SetEnableIncrementalSort => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnableIncrementalSort,
        ),
        Action::SetEnableGathermerge => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnableGathermerge,
        ),
        Action::SetEnableParallelHash => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnableParallelHash,
        ),
        Action::SetEnablePartitionPruning => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnablePartitionPruning,
        ),
        Action::SetParallelWorkers => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::ParallelWorkers)
        }
        Action::SetJoinCollapseLimit => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::JoinCollapseLimit,
        ),
        Action::SetFromCollapseLimit => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::FromCollapseLimit,
        ),
        Action::SetEnableParallelAppend => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnableParallelAppend,
        ),
        Action::SetEnablePartitionwiseJoin => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnablePartitionwiseJoin,
        ),
        Action::SetEnablePartitionwiseAggregate => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnablePartitionwiseAggregate,
        ),
        Action::SetGeqoThreshold => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::GeqoThreshold)
        }
        Action::SetEnableTidscan => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::EnableTidscan)
        }
        Action::SetEnableAsyncAppend => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EnableAsyncAppend,
        ),
        Action::SetGeqo => begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::Geqo),
        Action::SetDefaultStatisticsTarget => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::DefaultStatisticsTarget,
        ),
        Action::SetSeqPageCost => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::SeqPageCost)
        }
        Action::SetRandomPageCost => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::RandomPageCost)
        }
        Action::SetMaintenanceWorkMem => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::MaintenanceWorkMem,
        ),
        Action::SetEffectiveCacheSize => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EffectiveCacheSize,
        ),
        Action::SetPlanCacheMode => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::PlanCacheMode)
        }
        Action::SetConstraintExclusion => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::ConstraintExclusion,
        ),
        Action::SetParallelLeaderParticipation => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::ParallelLeaderParticipation,
        ),
        Action::SetHashMemMultiplier => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::HashMemMultiplier,
        ),
        Action::SetCpuTupleCost => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::CpuTupleCost)
        }
        Action::SetParallelSetupCost => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::ParallelSetupCost,
        ),
        Action::SetParallelTupleCost => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::ParallelTupleCost,
        ),
        Action::SetJitAboveCost => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::JitAboveCost)
        }
        Action::SetCpuIndexTupleCost => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::CpuIndexTupleCost,
        ),
        Action::SetCpuOperatorCost => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::CpuOperatorCost)
        }
        Action::SetJitInlineAboveCost => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::JitInlineAboveCost,
        ),
        Action::SetJitOptimizeAboveCost => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::JitOptimizeAboveCost,
        ),
        Action::SetMinParallelTableScanSize => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::MinParallelTableScanSize,
        ),
        Action::SetMinParallelIndexScanSize => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::MinParallelIndexScanSize,
        ),
        Action::SetCursorTupleFraction => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::CursorTupleFraction,
        ),
        Action::SetGeqoEffort => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::GeqoEffort)
        }
        Action::SetJitExpressions => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::JitExpressions)
        }
        Action::SetJitTupleDeforming => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::JitTupleDeforming,
        ),
        Action::SetGeqoSelectionBias => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::GeqoSelectionBias,
        ),
        Action::SetGeqoSeed => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::GeqoSeed)
        }
        Action::SetSynchronousCommit => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::SynchronousCommit,
        ),
        Action::SetByteaOutput => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::ByteaOutput)
        }
        Action::SetIntervalStyle => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::IntervalStyle)
        }
        Action::SetExtraFloatDigits => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::ExtraFloatDigits,
        ),
        Action::SetClientMinMessages => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::ClientMinMessages,
        ),
        Action::SetQuoteAllIdentifiers => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::QuoteAllIdentifiers,
        ),
        Action::SetCheckFunctionBodies => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::CheckFunctionBodies,
        ),
        Action::SetRowSecurity => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::RowSecurity)
        }
        Action::SetDatestyleOrder => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::DateStyle)
        }
        Action::SetParallelMaintenanceWorkers => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::ParallelMaintenanceWorkers,
        ),
        Action::SetEffectiveIoConcurrency => begin_set_planner_guc(
            model,
            crate::connection::SessionPlannerGuc::EffectiveIoConcurrency,
        ),
        Action::SetVacuumCostDelay => {
            begin_set_planner_guc(model, crate::connection::SessionPlannerGuc::VacuumCostDelay)
        }
        Action::ToggleReadOnly => begin_toggle_read_only(model),
        Action::SetSessionIsolation => begin_set_session_isolation(model),
        Action::BeginTransaction => begin_tx_action(model, Action::BeginTransaction),
        Action::BeginTransactionWithIsolation => {
            begin_tx_action(model, Action::BeginTransactionWithIsolation)
        }
        Action::CommitTransaction => begin_tx_action(model, Action::CommitTransaction),
        Action::RollbackTransaction => begin_tx_action(model, Action::RollbackTransaction),
        Action::CreateSavepoint => begin_tx_action(model, Action::CreateSavepoint),
        Action::RollbackToSavepoint => begin_tx_action(model, Action::RollbackToSavepoint),
        Action::ReleaseSavepoint => begin_tx_action(model, Action::ReleaseSavepoint),
        Action::MoveWord(direction) if model.focus == Focus::Editor => {
            match direction {
                Direction::Left => model.editor.move_word_left(),
                Direction::Right => model.editor.move_word_right(),
                Direction::Up | Direction::Down => {}
            }
            Vec::new()
        }
        Action::MoveLineStart if model.focus == Focus::Editor => {
            model.editor.move_line_start();
            Vec::new()
        }
        Action::MoveLineEnd if model.focus == Focus::Editor => {
            model.editor.move_line_end();
            Vec::new()
        }
        Action::Undo if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.undo());
            Vec::new()
        }
        Action::Redo if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.redo());
            Vec::new()
        }
        // These two are useful in every pane, so they are not editor-only.
        Action::MoveBufferStart => {
            match model.focus {
                Focus::Editor => model.editor.move_buffer_start(),
                Focus::Results => {
                    if model.plan.document().is_some() {
                        model.plan.selected_path.clear();
                    } else {
                        model.selected_row = 0;
                    }
                }
                Focus::Objects => model.tree.move_selection(isize::MIN / 2),
            }
            Vec::new()
        }
        Action::MoveBufferEnd => {
            match model.focus {
                Focus::Editor => model.editor.move_buffer_end(),
                Focus::Results => {
                    if model.plan.document().is_some() {
                        model.plan.move_selection(isize::MAX / 2);
                    } else {
                        model.selected_row = model.displayed_rows().len().saturating_sub(1);
                    }
                }
                Focus::Objects => model.tree.move_selection(isize::MAX / 2),
            }
            Vec::new()
        }
        Action::MovePage(direction) => {
            page(model, direction);
            Vec::new()
        }
        Action::FindInBuffer => {
            open_find_replace(model, false);
            Vec::new()
        }
        Action::ReplaceInBuffer => {
            open_find_replace(model, true);
            Vec::new()
        }
        Action::FindNextMatch => {
            find_next_match(model);
            Vec::new()
        }
        Action::FindPrevMatch => {
            find_prev_match(model);
            Vec::new()
        }
        Action::FindToggleCase | Action::FindReplaceCurrent | Action::FindReplaceAll => Vec::new(),
        Action::DeleteForward
        | Action::DeleteWordLeft
        | Action::ToggleLineComment
        | Action::DuplicateLine
        | Action::MoveLineUp
        | Action::MoveLineDown
        | Action::JumpToLine
        | Action::NextStatement
        | Action::PrevStatement
        | Action::DeleteLine
        | Action::MoveWord(_)
        | Action::MoveLineStart
        | Action::MoveLineEnd
        | Action::Undo
        | Action::Redo => Vec::new(),
    }
}

fn open_find_replace(model: &mut Model, show_replace: bool) {
    model.tree.filtering = false;
    model.result_filtering = false;
    model.completion.menu = None;
    model.focus = Focus::Editor;
    model.find_notice = None;
    if let Some(fr) = model.find_replace.as_mut() {
        fr.show_replace = show_replace;
        fr.active_field = if show_replace && !fr.query.is_empty() {
            crate::app::model::FindReplaceField::Replace
        } else {
            crate::app::model::FindReplaceField::Find
        };
        recalc_find_active_match(model);
    } else {
        model.find_replace = Some(crate::app::model::FindReplaceState {
            show_replace,
            active_field: crate::app::model::FindReplaceField::Find,
            ..crate::app::model::FindReplaceState::default()
        });
    }
}

fn save_last_find(model: &mut Model) {
    if let Some(fr) = model.find_replace.as_ref()
        && !fr.query.is_empty()
    {
        model.last_find = Some(crate::app::model::LastFindQuery {
            query: fr.query.clone(),
            case_sensitive: fr.case_sensitive,
        });
    }
}

fn recalc_find_active_match(model: &mut Model) {
    let Some(fr) = model.find_replace.as_mut() else {
        return;
    };
    if fr.query.is_empty() {
        fr.active_match = 0;
        return;
    }
    let (matches, _) = model.editor.find_matches(&fr.query, fr.case_sensitive);
    if matches.is_empty() {
        fr.active_match = 0;
    } else {
        let cursor = model.editor.cursor();
        fr.active_match = matches
            .iter()
            .position(|range| range.start >= cursor)
            .unwrap_or(0);
    }
}

fn find_next_match(model: &mut Model) {
    let (query, case_sensitive) = if let Some(fr) = model.find_replace.as_ref() {
        (fr.query.clone(), fr.case_sensitive)
    } else if let Some(last) = model.last_find.as_ref() {
        (last.query.clone(), last.case_sensitive)
    } else {
        return;
    };
    if query.is_empty() {
        if let Some(fr) = model.find_replace.as_mut() {
            fr.active_match = 0;
        }
        return;
    }
    let (matches, _) = model.editor.find_matches(&query, case_sensitive);
    if matches.is_empty() {
        if let Some(fr) = model.find_replace.as_mut() {
            fr.active_match = 0;
        }
        return;
    }
    let cursor = model.editor.cursor();
    let next_idx = if let Some(fr) = model.find_replace.as_ref()
        && matches
            .get(fr.active_match)
            .is_some_and(|range| range.start == cursor)
    {
        (fr.active_match + 1) % matches.len()
    } else {
        let after_cursor = if matches.iter().any(|range| range.start == cursor) {
            matches.iter().position(|range| range.start > cursor)
        } else {
            matches.iter().position(|range| range.start >= cursor)
        };
        after_cursor.unwrap_or(0)
    };
    if let Some(fr) = model.find_replace.as_mut() {
        fr.active_match = next_idx;
    }
    model.last_find = Some(crate::app::model::LastFindQuery {
        query,
        case_sensitive,
    });
    model.editor.set_cursor(matches[next_idx].start);
    model.sync_active_buffer_from_editor();
}

fn find_prev_match(model: &mut Model) {
    let (query, case_sensitive) = if let Some(fr) = model.find_replace.as_ref() {
        (fr.query.clone(), fr.case_sensitive)
    } else if let Some(last) = model.last_find.as_ref() {
        (last.query.clone(), last.case_sensitive)
    } else {
        return;
    };
    if query.is_empty() {
        if let Some(fr) = model.find_replace.as_mut() {
            fr.active_match = 0;
        }
        return;
    }
    let (matches, _) = model.editor.find_matches(&query, case_sensitive);
    if matches.is_empty() {
        if let Some(fr) = model.find_replace.as_mut() {
            fr.active_match = 0;
        }
        return;
    }
    let cursor = model.editor.cursor();
    let prev_idx = if let Some(fr) = model.find_replace.as_ref()
        && matches
            .get(fr.active_match)
            .is_some_and(|range| range.start == cursor)
    {
        if fr.active_match == 0 {
            matches.len() - 1
        } else {
            fr.active_match - 1
        }
    } else {
        matches
            .iter()
            .rposition(|range| range.start < cursor)
            .unwrap_or(matches.len() - 1)
    };
    if let Some(fr) = model.find_replace.as_mut() {
        fr.active_match = prev_idx;
    }
    model.last_find = Some(crate::app::model::LastFindQuery {
        query,
        case_sensitive,
    });
    model.editor.set_cursor(matches[prev_idx].start);
    model.sync_active_buffer_from_editor();
}

fn find_replace_action(model: &mut Model, action: Action) -> Vec<Effect> {
    use crate::app::model::FindReplaceField;

    match action {
        Action::Dismiss => {
            save_last_find(model);
            model.find_replace = None;
            model.find_notice = None;
        }
        Action::Quit => {
            model.find_replace = None;
            model.find_notice = None;
            return quit(model);
        }
        Action::Insert(ch) => {
            if let Some(fr) = model.find_replace.as_mut() {
                match fr.active_field {
                    FindReplaceField::Find => {
                        fr.query.push(ch);
                        recalc_find_active_match(model);
                    }
                    FindReplaceField::Replace => {
                        fr.replacement.push(ch);
                    }
                }
            }
        }
        Action::Backspace => {
            if let Some(fr) = model.find_replace.as_mut() {
                match fr.active_field {
                    FindReplaceField::Find => {
                        fr.query.pop();
                        recalc_find_active_match(model);
                    }
                    FindReplaceField::Replace => {
                        fr.replacement.pop();
                    }
                }
            }
        }
        Action::FocusNext => {
            if let Some(fr) = model.find_replace.as_mut() {
                if !fr.show_replace {
                    fr.show_replace = true;
                    fr.active_field = FindReplaceField::Replace;
                } else {
                    fr.active_field = match fr.active_field {
                        FindReplaceField::Find => FindReplaceField::Replace,
                        FindReplaceField::Replace => FindReplaceField::Find,
                    };
                }
            }
        }
        Action::FindToggleCase => {
            if let Some(fr) = model.find_replace.as_mut() {
                fr.case_sensitive = !fr.case_sensitive;
                recalc_find_active_match(model);
            }
        }
        Action::Activate | Action::FindNextMatch | Action::Move(Direction::Down) => {
            find_next_match(model);
        }
        Action::Move(Direction::Up) | Action::FindPrevMatch => {
            find_prev_match(model);
        }
        Action::Cancel if model.phase.is_busy() => return cancel_query(model),
        Action::FindReplaceCurrent => {
            let Some((show_replace, query, replacement, case_sensitive, active_match)) =
                model.find_replace.as_ref().map(|fr| {
                    (
                        fr.show_replace,
                        fr.query.clone(),
                        fr.replacement.clone(),
                        fr.case_sensitive,
                        fr.active_match,
                    )
                })
            else {
                return Vec::new();
            };
            if !show_replace || query.is_empty() {
                return Vec::new();
            }
            let (matches, _) = model.editor.find_matches(&query, case_sensitive);
            if matches.is_empty() {
                if let Some(fr) = model.find_replace.as_mut() {
                    fr.active_match = 0;
                }
                return Vec::new();
            }
            let idx = active_match.min(matches.len() - 1);
            let range = matches[idx].clone();
            edit_editor(model, |editor| {
                editor.replace_match(range, &replacement);
            });
            let (after_matches, _) = model.editor.find_matches(&query, case_sensitive);
            if after_matches.is_empty() {
                if let Some(fr) = model.find_replace.as_mut() {
                    fr.active_match = 0;
                }
            } else {
                let cursor = model.editor.cursor();
                let next_idx = after_matches
                    .iter()
                    .position(|r| r.start >= cursor)
                    .unwrap_or(0);
                if let Some(fr) = model.find_replace.as_mut() {
                    fr.active_match = next_idx;
                }
                model.editor.set_cursor(after_matches[next_idx].start);
                model.sync_active_buffer_from_editor();
            }
        }
        Action::FindReplaceAll => {
            let Some((show_replace, query, replacement, case_sensitive)) =
                model.find_replace.as_ref().map(|fr| {
                    (
                        fr.show_replace,
                        fr.query.clone(),
                        fr.replacement.clone(),
                        fr.case_sensitive,
                    )
                })
            else {
                return Vec::new();
            };
            if !show_replace || query.is_empty() {
                return Vec::new();
            }
            let (_, capped) = model.editor.find_matches(&query, case_sensitive);
            let mut count = 0usize;
            edit_editor(model, |editor| {
                count = editor.replace_all(&query, &replacement, case_sensitive);
            });
            if let Some(fr) = model.find_replace.as_mut() {
                fr.active_match = 0;
            }
            model.find_notice = Some(if capped && count > 0 {
                format!("Replaced the first {count} occurrences. There are more.")
            } else {
                format!("Replaced {count} occurrence(s).")
            });
        }
        Action::FindInBuffer => {
            open_find_replace(model, false);
        }
        Action::ReplaceInBuffer => {
            open_find_replace(model, true);
        }
        Action::Undo => {
            edit_editor(model, |editor| editor.undo());
            recalc_find_active_match(model);
        }
        Action::Redo => {
            edit_editor(model, |editor| editor.redo());
            recalc_find_active_match(model);
        }
        other @ (Action::NewEditorBuffer
        | Action::CloseEditorBuffer
        | Action::SwitchEditorBuffer
        | Action::DuplicateEditorBuffer
        | Action::CloseOtherEditorBuffers
        | Action::NextEditorBuffer
        | Action::PrevEditorBuffer
        | Action::OpenQuery) => {
            clear_find_replace(model);
            return apply_action(model, other);
        }
        other @ (Action::OpenPalette | Action::ToggleHelp) => {
            save_last_find(model);
            model.find_replace = None;
            return apply_action(model, other);
        }
        _ => {}
    }
    Vec::new()
}

/// Starts the tree and completion reads as one visible refresh operation.
fn reload_effects(model: &mut Model) -> Vec<Effect> {
    model.tree.begin_loading();
    let request = model.completion.begin_loading();
    vec![Effect::ReloadCatalogue { request }]
}

/// Opens completion at the current editor cursor.
fn open_completion(model: &mut Model, explicit: bool) {
    if model.focus != Focus::Editor {
        model.completion.menu = None;
        return;
    }
    if !explicit && !model.completion.enabled {
        model.completion.menu = None;
        return;
    }
    let result = model
        .completion
        .candidates_at(model.editor.text(), model.editor.cursor());
    if !explicit && !automatic_completion_should_open(&result) {
        model.completion.menu = None;
        return;
    }
    model.completion.menu = Some(crate::app::completion::CompletionMenu::new(
        result, explicit,
    ));
}

fn refresh_sql_completion_menu(model: &mut Model) {
    if model
        .completion
        .menu
        .as_ref()
        .is_some_and(|menu| menu.result.scope != CompletionScope::PsqlCommands)
    {
        refresh_completion_menu(model);
    }
}

/// Recomputes a menu after a relevant change.
fn refresh_completion_menu(model: &mut Model) {
    let Some(menu) = model.completion.menu.take() else {
        return;
    };
    cancel_completion_click(model);
    let result = model
        .completion
        .candidates_at(model.editor.text(), model.editor.cursor());
    if menu.result.scope == CompletionScope::PsqlCommands
        && (result.scope != CompletionScope::PsqlCommands || result.prefix.is_empty())
    {
        return;
    }
    if !menu.explicit && !automatic_completion_should_open(&result) {
        return;
    }
    model.completion.menu = Some(menu.refreshed(result));
}

fn cancel_completion_click(model: &mut Model) {
    if model.mouse.last_click.is_some_and(|click| {
        matches!(
            click.region,
            crate::ui::widgets::Region::CompletionCandidate { .. }
        )
    }) {
        model.mouse.last_click = None;
    }
}

/// Automatic completion must not steal Enter after the user has already typed
/// one complete, unambiguous candidate. Explicit completion still shows it.
fn automatic_completion_should_open(result: &crate::query::completion::CompletionResult) -> bool {
    if result.scope == CompletionScope::PsqlCommands
        || result.prefix.trim().chars().count() < 2
        || result.candidates.is_empty()
    {
        return false;
    }
    !(result.matching_count == 1
        && result.candidates[0]
            .label
            .eq_ignore_ascii_case(result.prefix.trim()))
}

/// The existing cancellation transition, also used by read-only notice recovery.
fn cancel_query(model: &mut Model) -> Vec<Effect> {
    model.watch = None;
    match model.phase {
        QueryPhase::Running { job, .. } => {
            model.phase = QueryPhase::CancellationRequested { job };
            vec![Effect::Cancel { job }]
        }
        QueryPhase::CancellationRequested { .. } | QueryPhase::Idle => Vec::new(),
    }
}

/// Handles input while the completion menu is open.
fn completion_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Insert(ch) if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.insert(ch));
            refresh_completion_menu(model);
            Vec::new()
        }
        Action::Backspace if model.focus == Focus::Editor => {
            edit_editor(model, |editor| editor.backspace());
            refresh_completion_menu(model);
            Vec::new()
        }
        Action::Move(Direction::Up) => {
            if let Some(menu) = model.completion.menu.as_mut() {
                menu.move_selection(-1);
            }
            Vec::new()
        }
        Action::Move(Direction::Down) => {
            if let Some(menu) = model.completion.menu.as_mut() {
                menu.move_selection(1);
            }
            Vec::new()
        }
        Action::Activate => {
            if model.completion.menu.as_ref().is_some_and(|menu| {
                menu.selected_candidate().is_some()
                    && !crate::ui::widgets::editor::completion_candidate_visible(model, menu)
            }) {
                return Vec::new();
            }
            let accepted = model.completion.menu.take().and_then(|menu| {
                menu.selected_candidate().map(|candidate| {
                    (
                        menu.result.replacement.clone(),
                        candidate.insert_text.clone(),
                    )
                })
            });
            if let Some((range, replacement)) = accepted {
                edit_editor(model, |editor| editor.replace_range(range, &replacement));
            }
            Vec::new()
        }
        Action::Dismiss => {
            model.completion.menu = None;
            Vec::new()
        }
        Action::Complete => {
            open_completion(model, true);
            Vec::new()
        }
        Action::Quit => {
            model.completion.menu = None;
            model.should_quit = true;
            vec![Effect::Quit]
        }
        other => {
            // The menu is a transient layer. A key with another meaning closes
            // it and then performs that meaning, so Ctrl+R and pane navigation
            // never feel swallowed by an invisible popup state.
            model.completion.menu = None;
            apply_action(model, other)
        }
    }
}

/// Opens the definition of whatever object is selected.
///
/// Only an object has a definition. On anything else this does nothing rather
/// than opening an empty panel, and the tree is where the user can see what is
/// selected.
fn show_definition(model: &mut Model) -> Vec<Effect> {
    if model.definition.is_some() {
        model.definition = None;
        return Vec::new();
    }
    let Some(object) = selected_object(model) else {
        return refuse(model, &Action::ShowDefinition);
    };
    let request = model.tree.allocate_request();
    model.definition = Some(crate::app::model::Definition {
        pending: Some(request),
        heading: format!(
            "{} {}",
            object.kind.singular(),
            crate::postgres::metadata::quote_identifier(&object.name)
        ),
        definition: None,
        error: None,
        scroll: 0,
        include_drop: false,
    });
    vec![Effect::LoadDefinition {
        request,
        object: Box::new(object),
    }]
}

/// Asks what the selected object depends on, and what depends on it.
fn show_dependencies(model: &mut Model) -> Vec<Effect> {
    let Some(object) = selected_object(model) else {
        return refuse(model, &Action::ShowDependencies);
    };
    let request = model.tree.allocate_request();
    model.pending_dependencies = Some(request);
    // Opened now, filled when the answer arrives. A key that appears to do
    // nothing for a second is a key people press twice.
    model.palette = Some(crate::app::palette::Palette::awaiting_dependencies());
    vec![Effect::LoadDependencies {
        request,
        object: Box::new(object),
    }]
}

/// Says that there is no other editor buffer to switch to, split with or close.
fn only_buffer_notice(model: &mut Model) {
    if model.buffers.count() == 1 {
        model.buffer_notice = Some("Only the active editor buffer is open.".to_owned());
    }
}

/// Says in the footer why a command did nothing, and does nothing else.
///
/// The words are the prerequisite that the command palette shows beside the same
/// command, so the two cannot disagree. A key that silently does nothing looks
/// like a broken key.
fn refuse(model: &mut Model, action: &Action) -> Vec<Effect> {
    if let Some(reason) = crate::app::discovery::action_prerequisite(model, action) {
        say(model, &reason);
    }
    Vec::new()
}

/// Puts a reason in the footer as a sentence.
fn say(model: &mut Model, reason: &str) -> Vec<Effect> {
    model.buffer_notice = sentence(reason);
    Vec::new()
}

/// A reason as a sentence: a capital first and one full stop last.
fn sentence(reason: &str) -> Option<String> {
    let mut letters = reason.trim_end_matches('.').chars();
    letters
        .next()
        .map(|first| format!("{}{}.", first.to_uppercase(), letters.as_str()))
}

/// Says how rows are shown, for when the screen itself cannot show it.
fn row_layout_notice(model: &mut Model) {
    model.buffer_notice = Some(
        if model.expanded_row {
            "Rows show expanded."
        } else {
            "Rows show as a table."
        }
        .to_owned(),
    );
}

/// Says what changed in the editor when another pane has its place.
fn unseen_editor_notice(model: &mut Model, message: String) {
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    if crate::ui::layout::pane_geometry(model, area)
        .editor
        .is_none()
    {
        model.buffer_notice = Some(message);
    }
}

/// Whether the object tree has a place on screen.
fn objects_pane_drawn(model: &Model) -> bool {
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    crate::ui::layout::pane_geometry(model, area)
        .objects
        .is_some()
}

/// What is open over the panes, and which pane a key would reach.
fn open_surface(model: &Model) -> impl PartialEq + use<> {
    let screens = [
        model.help_open,
        model.notice_details.is_some(),
        model.inspector.is_some(),
        model.definition.is_some(),
        model.schema_diagram.is_some(),
        model.server_activity.is_some(),
        model.security_audit.is_some(),
        model.schema_diff.is_some(),
        model.import_wizard.is_some(),
        model.routine_runner.is_some(),
        model.maintenance_ops.is_some(),
        model.completion.menu.is_some(),
        model.find_replace.is_some(),
        model.tree.filtering,
        model.result_filtering,
        model.query_performance.is_some(),
        model.index_advisor.is_some(),
        model.wal_observability.is_some(),
        model.connection_pool.is_some(),
        model.data_masking.is_some(),
        model.data_sync.is_some(),
        model.synthetic_seed.is_some(),
        model.snippet_library.is_some(),
        model.lint_findings.is_some(),
        model.logical_replication.is_some(),
        model.cluster_config.is_some(),
        model.data_browser.is_some(),
        model.plan_diff.is_some(),
        model.result_analytics.is_some(),
        model.result_diff.is_some(),
        model.query_bench.is_some(),
        model.schema_snapshot.is_some(),
        model.sql_runbook.is_some(),
        model.palette.is_some(),
        model.name_prompt.is_some(),
    ];
    (screens, model.focus)
}

/// Says why SQL was not sent. A refresh says it in words of its own.
fn refuse_run(model: &mut Model) -> Vec<Effect> {
    if !model.refresh_pending {
        model.buffer_notice = Some("There is no SQL statement here to run.".to_owned());
        refuse(model, &Action::RunStatement);
    }
    Vec::new()
}

/// The object the tree has selected, when it has one.
fn selected_object(model: &Model) -> Option<crate::postgres::metadata::ObjectSummary> {
    let row = model.tree.selected_row()?;
    let node = model.tree.node(&row.path)?;
    match &node.kind {
        crate::app::tree::NodeKind::Object(object) => Some(object.clone()),
        _ => None,
    }
}

/// An object's dependencies, as palette entries in both directions.
fn dependency_entries(
    dependencies: &crate::postgres::metadata::Dependencies,
) -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};
    let entry = |object: &crate::postgres::metadata::ObjectSummary, group| PaletteEntry {
        label: object.qualified_sql(),
        detail: format!(
            "{} {}",
            object.kind.singular(),
            object.detail.clone().unwrap_or_default()
        ),
        group,
        command: PaletteCommand::Insert(object.qualified_sql()),
    };
    dependencies
        .used_by
        .iter()
        .map(|object| entry(object, "Used by"))
        .chain(
            dependencies
                .depends_on
                .iter()
                .map(|object| entry(object, "Depends on")),
        )
        .collect()
}

/// Handles input while a definition is on screen.
fn definition_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let height = crate::ui::layout::definition_viewport(model.size, &model.presentation).1;
    match action {
        Action::Move(Direction::Down) | Action::MovePage(Direction::Down) => {
            let step = if matches!(action, Action::MovePage(_)) {
                height.max(1)
            } else {
                1
            };
            if let Some(open) = model.definition.as_mut() {
                let max = open.line_count().saturating_sub(height);
                open.scroll = open.scroll.min(max);
                for _ in 0..step {
                    open.scroll_down(height);
                }
            }
        }
        Action::Move(Direction::Up) | Action::MovePage(Direction::Up) => {
            let step = if matches!(action, Action::MovePage(_)) {
                height.max(1)
            } else {
                1
            };
            if let Some(open) = model.definition.as_mut() {
                let max = open.line_count().saturating_sub(height);
                open.scroll = open.scroll.min(max);
                for _ in 0..step {
                    open.scroll_up();
                }
            }
        }
        Action::Insert('d' | 'D') => {
            if let Some(open) = model.definition.as_mut()
                && open.definition.is_some()
            {
                open.include_drop = !open.include_drop;
                open.scroll = 0;
            }
        }
        Action::Activate | Action::Insert('e' | 'E') => {
            if model
                .definition
                .as_ref()
                .is_some_and(|open| open.definition.is_some())
            {
                let Some(open) = model.definition.take() else {
                    return Vec::new();
                };
                if let Some(definition) = open.definition {
                    let script = definition.full_script(open.include_drop);
                    edit_editor(model, |editor| {
                        editor.replace_text(script);
                    });
                    model.focus = Focus::Editor;
                }
            }
        }
        Action::Dismiss | Action::ShowDefinition => {
            model.definition = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Insert(_) | Action::Backspace => {}
        other => {
            model.definition = None;
            return apply_action(model, other);
        }
    }
    Vec::new()
}

/// Opens the schema entity-relationship (ER) diagram overlay.
fn schema_diagram_open(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_ready() && model.completion.catalog().is_none() {
        return refuse(model, &Action::SchemaDiagram);
    }
    let unicode = !model.presentation.glyphs.is_ascii();
    let initial_graph = if let Some(catalog) = model.completion.catalog() {
        crate::diagram::SchemaGraph::from_completion_catalog(catalog)
    } else {
        crate::diagram::SchemaGraph::default()
    };
    model.schema_diagram_request = model.schema_diagram_request.wrapping_add(1);
    let request = model.schema_diagram_request;
    let mut state = crate::app::model::SchemaDiagramState::new(initial_graph, unicode);
    if model.connection.is_ready() {
        state.loading = true;
        model.schema_diagram = Some(state);
        vec![Effect::LoadSchemaDiagram {
            request,
            schema: None,
        }]
    } else {
        state.loading = false;
        model.schema_diagram = Some(state);
        Vec::new()
    }
}

/// Handles input while the schema ER diagram overlay is on screen.
fn schema_diagram_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let unicode = !model.presentation.glyphs.is_ascii();
    match action {
        Action::Dismiss | Action::SchemaDiagram => {
            model.schema_diagram = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.select_prev(unicode);
            }
        }
        Action::Move(Direction::Down) => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.select_next(unicode);
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.scroll_up(10);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.scroll_down(10);
            }
        }
        Action::Move(Direction::Left) => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.scroll_left(4);
            }
        }
        Action::Move(Direction::Right) => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.scroll_right(4);
            }
        }
        Action::Insert('1') => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.set_depth(crate::diagram::DiagramHopDepth::OneHop, unicode);
            }
        }
        Action::Insert('2') => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.set_depth(crate::diagram::DiagramHopDepth::TwoHops, unicode);
            }
        }
        Action::Insert('a' | 'A') => {
            if let Some(diagram) = &mut model.schema_diagram {
                diagram.set_depth(crate::diagram::DiagramHopDepth::AllSchema, unicode);
            }
        }
        Action::Insert('m' | 'M') => {
            if let Some(diagram) = &mut model.schema_diagram {
                let next_format = if diagram.format == crate::diagram::DiagramFormat::Mermaid {
                    if unicode {
                        crate::diagram::DiagramFormat::Unicode
                    } else {
                        crate::diagram::DiagramFormat::Ascii
                    }
                } else {
                    crate::diagram::DiagramFormat::Mermaid
                };
                diagram.set_format(next_format, unicode);
            }
        }
        Action::Insert('u' | 'U') => {
            if let Some(diagram) = &mut model.schema_diagram {
                let format = if unicode {
                    crate::diagram::DiagramFormat::Unicode
                } else {
                    crate::diagram::DiagramFormat::Ascii
                };
                diagram.set_format(format, unicode);
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the server activity and locks dashboard overlay.
fn server_activity_open(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_ready() {
        return refuse(model, &Action::ServerActivity);
    }
    let unicode = !model.presentation.glyphs.is_ascii();
    model.server_activity_request = model.server_activity_request.wrapping_add(1);
    let request = model.server_activity_request;
    let mut state = crate::app::model::ServerActivityState::new(
        crate::activity::ServerActivitySnapshot::default(),
        unicode,
    );
    state.loading = true;
    model.server_activity = Some(state);
    vec![Effect::LoadServerActivity { request }]
}

/// Handles input while the server activity and locks dashboard overlay is on screen.
fn server_activity_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let unicode = !model.presentation.glyphs.is_ascii();
    match action {
        Action::Dismiss | Action::ServerActivity => {
            model.server_activity = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) => {
            if let Some(act) = &mut model.server_activity {
                act.select_prev();
            }
        }
        Action::Move(Direction::Down) => {
            if let Some(act) = &mut model.server_activity {
                act.select_next();
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(act) = &mut model.server_activity {
                act.scroll_up(10);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(act) = &mut model.server_activity {
                act.scroll_down(10);
            }
        }
        Action::Move(Direction::Left) => {
            if let Some(act) = &mut model.server_activity {
                act.scroll_left(4);
            }
        }
        Action::Move(Direction::Right) => {
            if let Some(act) = &mut model.server_activity {
                act.scroll_right(4);
            }
        }
        Action::Insert('l' | 'L') => {
            if let Some(act) = &mut model.server_activity {
                act.toggle_mode(unicode);
            }
        }
        Action::Insert('r' | 'R') | Action::ReloadObjects | Action::RefreshResult => {
            if model.connection.is_ready() {
                model.server_activity_request = model.server_activity_request.wrapping_add(1);
                let request = model.server_activity_request;
                if let Some(act) = &mut model.server_activity {
                    act.loading = true;
                    act.error = None;
                }
                return vec![Effect::LoadServerActivity { request }];
            }
        }
        Action::Insert('c' | 'C') | Action::Activate => {
            let sql = model
                .server_activity
                .as_ref()
                .and_then(|act| act.selected_process())
                .map(|proc| {
                    crate::activity::ServerActivitySnapshot::reviewed_backend_signal_sql(
                        proc, false,
                    )
                });
            if let Some(sql) = sql {
                edit_editor(model, |editor| {
                    editor.replace_text(sql);
                });
                model.server_activity = None;
                model.focus = Focus::Editor;
            }
        }
        Action::Insert('x' | 'X') => {
            let sql = model
                .server_activity
                .as_ref()
                .and_then(|act| act.selected_process())
                .map(|proc| {
                    crate::activity::ServerActivitySnapshot::reviewed_backend_signal_sql(proc, true)
                });
            if let Some(sql) = sql {
                edit_editor(model, |editor| {
                    editor.replace_text(sql);
                });
                model.server_activity = None;
                model.focus = Focus::Editor;
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the roles, privilege grants, and RLS auditor overlay.
fn security_audit_open(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_ready() {
        return refuse(model, &Action::SecurityAudit);
    }
    let unicode = !model.presentation.glyphs.is_ascii();
    model.security_audit_request = model.security_audit_request.wrapping_add(1);
    let request = model.security_audit_request;
    let mut state = crate::app::model::SecurityAuditState::new(
        crate::audit::SecurityAuditSnapshot::default(),
        unicode,
    );
    state.loading = true;
    model.security_audit = Some(state);
    vec![Effect::LoadSecurityAudit { request }]
}

/// Handles input while the roles, privilege grants, and RLS auditor overlay is on screen.
fn security_audit_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let unicode = !model.presentation.glyphs.is_ascii();
    match action {
        Action::Dismiss | Action::SecurityAudit => {
            model.security_audit = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) => {
            if let Some(audit) = &mut model.security_audit {
                audit.select_prev();
            }
        }
        Action::Move(Direction::Down) => {
            if let Some(audit) = &mut model.security_audit {
                audit.select_next();
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(audit) = &mut model.security_audit {
                audit.scroll_up(10);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(audit) = &mut model.security_audit {
                audit.scroll_down(10);
            }
        }
        Action::Move(Direction::Left) => {
            if let Some(audit) = &mut model.security_audit {
                audit.scroll_left(4);
            }
        }
        Action::Move(Direction::Right) => {
            if let Some(audit) = &mut model.security_audit {
                audit.scroll_right(4);
            }
        }
        Action::Insert('s' | 'S') | Action::FocusNext => {
            if let Some(audit) = &mut model.security_audit {
                audit.cycle_section(unicode);
            }
        }
        Action::Insert('1') => {
            if let Some(audit) = &mut model.security_audit {
                audit.set_section(crate::audit::AuditSection::Roles, unicode);
            }
        }
        Action::Insert('2') => {
            if let Some(audit) = &mut model.security_audit {
                audit.set_section(crate::audit::AuditSection::RlsPolicies, unicode);
            }
        }
        Action::Insert('3') => {
            if let Some(audit) = &mut model.security_audit {
                audit.set_section(crate::audit::AuditSection::Grants, unicode);
            }
        }
        Action::Insert('r' | 'R') | Action::ReloadObjects | Action::RefreshResult => {
            if model.connection.is_ready() {
                model.security_audit_request = model.security_audit_request.wrapping_add(1);
                let request = model.security_audit_request;
                if let Some(audit) = &mut model.security_audit {
                    audit.loading = true;
                    audit.error = None;
                }
                return vec![Effect::LoadSecurityAudit { request }];
            }
        }
        Action::Insert('e' | 'E') | Action::Activate => {
            let sql = model
                .security_audit
                .as_ref()
                .and_then(crate::app::model::SecurityAuditState::drafted_sql);
            if let Some(sql) = sql {
                edit_editor(model, |editor| {
                    editor.replace_text(sql);
                });
                model.security_audit = None;
                model.focus = Focus::Editor;
            }
        }
        _ => {}
    }
    Vec::new()
}

fn available_diff_schemas(model: &Model) -> Vec<String> {
    let mut schemas = Vec::new();
    for root in &model.tree.roots {
        if let crate::app::tree::NodeKind::Schema(summary) = &root.kind
            && !schemas.contains(&summary.name)
        {
            schemas.push(summary.name.clone());
        }
    }
    if schemas.is_empty() {
        schemas.push("public".to_owned());
    }
    schemas
}

fn schema_diff_open(model: &mut Model) -> Vec<Effect> {
    if model.schema_diff.is_some() {
        model.schema_diff = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::SchemaDiff);
    }
    let unicode = !model.presentation.glyphs.is_ascii();
    let schemas = available_diff_schemas(model);
    let selected_schema = model
        .tree
        .selected_row()
        .and_then(|row| row.path.first().copied())
        .and_then(|idx| model.tree.roots.get(idx))
        .and_then(|node| match &node.kind {
            crate::app::tree::NodeKind::Schema(summary) => Some(summary.name.as_str()),
            _ => None,
        });
    let source_schema = selected_schema
        .map(ToOwned::to_owned)
        .or_else(|| {
            schemas
                .iter()
                .find(|name| name.as_str() == "public")
                .cloned()
        })
        .unwrap_or_else(|| schemas[0].clone());
    let target_schema = schemas
        .iter()
        .find(|name| name.as_str() != source_schema.as_str())
        .cloned()
        .unwrap_or_else(|| source_schema.clone());
    model.schema_diff_request = model.schema_diff_request.wrapping_add(1);
    let request = model.schema_diff_request;
    let mut state = crate::app::model::SchemaDiffState::new(
        None,
        source_schema.clone(),
        target_schema.clone(),
        unicode,
    )
    .with_available_schemas(schemas);
    state.loading = true;
    model.schema_diff = Some(state);
    vec![Effect::LoadSchemaDiff {
        request,
        source_schema,
        target_schema,
    }]
}

/// Handles input while the schema diff, table designer, and migration generator overlay is on screen.
fn schema_diff_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let unicode = !model.presentation.glyphs.is_ascii();
    match action {
        Action::Dismiss | Action::SchemaDiff => {
            model.schema_diff = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(diff) = &mut model.schema_diff {
                if diff.active_tab == crate::app::model::SchemaDiffTab::TableDesigner {
                    diff.prev_column();
                } else {
                    diff.scroll_up(1);
                }
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(diff) = &mut model.schema_diff {
                if diff.active_tab == crate::app::model::SchemaDiffTab::TableDesigner {
                    diff.next_column();
                } else {
                    diff.scroll_down(1);
                }
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(diff) = &mut model.schema_diff {
                diff.scroll_up(10);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(diff) = &mut model.schema_diff {
                diff.scroll_down(10);
            }
        }
        Action::Move(Direction::Left) | Action::Insert('h' | 'H') => {
            if let Some(diff) = &mut model.schema_diff {
                diff.scroll_left(4);
            }
        }
        Action::Move(Direction::Right) | Action::Insert('l' | 'L') => {
            if let Some(diff) = &mut model.schema_diff {
                diff.scroll_right(4);
            }
        }
        Action::Insert('s' | 'S') | Action::FocusNext => {
            if let Some(diff) = &mut model.schema_diff {
                diff.cycle_tab(unicode);
            }
        }
        Action::Insert('1') => {
            if let Some(diff) = &mut model.schema_diff {
                diff.set_tab(crate::app::model::SchemaDiffTab::DiffTree, unicode);
            }
        }
        Action::Insert('2') => {
            if let Some(diff) = &mut model.schema_diff {
                diff.set_tab(crate::app::model::SchemaDiffTab::TableDesigner, unicode);
            }
        }
        Action::Insert('3') => {
            if let Some(diff) = &mut model.schema_diff {
                diff.set_tab(crate::app::model::SchemaDiffTab::MigrationSql, unicode);
            }
        }
        Action::Insert('a' | 'A') => {
            if let Some(diff) = &mut model.schema_diff
                && diff.cycle_source_schema()
                && model.connection.is_ready()
            {
                diff.loading = true;
                diff.error = None;
                diff.scroll_y = 0;
                let (src, tgt) = (diff.source_schema.clone(), diff.target_schema.clone());
                model.schema_diff_request = model.schema_diff_request.wrapping_add(1);
                let request = model.schema_diff_request;
                return vec![Effect::LoadSchemaDiff {
                    request,
                    source_schema: src,
                    target_schema: tgt,
                }];
            }
        }
        Action::Insert('b' | 'B') => {
            if let Some(diff) = &mut model.schema_diff
                && diff.cycle_target_schema()
                && model.connection.is_ready()
            {
                diff.loading = true;
                diff.error = None;
                diff.scroll_y = 0;
                let (src, tgt) = (diff.source_schema.clone(), diff.target_schema.clone());
                model.schema_diff_request = model.schema_diff_request.wrapping_add(1);
                let request = model.schema_diff_request;
                return vec![Effect::LoadSchemaDiff {
                    request,
                    source_schema: src,
                    target_schema: tgt,
                }];
            }
        }
        Action::Insert('x' | 'X') => {
            if let Some(diff) = &mut model.schema_diff
                && diff.swap_schemas()
                && model.connection.is_ready()
            {
                diff.loading = true;
                diff.error = None;
                let (src, tgt) = (diff.source_schema.clone(), diff.target_schema.clone());
                model.schema_diff_request = model.schema_diff_request.wrapping_add(1);
                let request = model.schema_diff_request;
                return vec![Effect::LoadSchemaDiff {
                    request,
                    source_schema: src,
                    target_schema: tgt,
                }];
            }
        }
        Action::Insert('r' | 'R') | Action::ReloadObjects | Action::RefreshResult => {
            if model.connection.is_ready() {
                model.schema_diff_request = model.schema_diff_request.wrapping_add(1);
                let request = model.schema_diff_request;
                let (src, tgt) = if let Some(diff) = &mut model.schema_diff {
                    diff.loading = true;
                    diff.error = None;
                    (diff.source_schema.clone(), diff.target_schema.clone())
                } else {
                    ("public".to_owned(), "public".to_owned())
                };
                return vec![Effect::LoadSchemaDiff {
                    request,
                    source_schema: src,
                    target_schema: tgt,
                }];
            }
        }
        Action::Insert('e' | 'E') | Action::Activate => {
            let sql = model
                .schema_diff
                .as_ref()
                .map(crate::app::model::SchemaDiffState::drafted_sql);
            if let Some(sql) = sql {
                edit_editor(model, |editor| {
                    editor.replace_text(sql);
                });
                model.schema_diff = None;
                model.focus = Focus::Editor;
            }
        }
        _ => {}
    }
    Vec::new()
}

fn import_wizard_open(model: &mut Model) -> Vec<Effect> {
    if model.import_wizard.is_some() {
        model.import_wizard = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::ImportData);
    }
    if model.import_in_flight.is_some() {
        model.buffer_notice = Some("Wait for the running import to finish.".to_owned());
        return Vec::new();
    }
    let Some((schema, table)) = selected_import_target(model) else {
        model.buffer_notice =
            Some("Select a table in the object tree first, then open the import.".to_owned());
        return Vec::new();
    };
    let mut state = crate::app::model::ImportWizardState::new(schema.clone(), table.clone());
    let file_path = format!("{table}.csv");
    state.file_path = file_path.clone();
    state.rebuild_sql();
    model.import_wizard_request = model.import_wizard_request.wrapping_add(1);
    let request = model.import_wizard_request;
    state.loading = true;
    model.import_wizard = Some(state);
    vec![Effect::LoadImportPreview {
        request,
        file_path,
        schema,
        table,
    }]
}

/// The relation selected in the Object Tree, when `COPY` can load into it.
fn selected_import_target(model: &Model) -> Option<(String, String)> {
    use crate::postgres::ObjectKind;

    let (object, _) = model.tree.selected_object_with_columns()?;
    matches!(
        object.kind,
        ObjectKind::Table | ObjectKind::PartitionedTable | ObjectKind::ForeignTable
    )
    .then(|| (object.schema.clone(), object.name.clone()))
}

/// Handles input while the bulk data import wizard overlay is on screen.
fn import_wizard_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if model.import_in_flight.is_some()
        && !matches!(action, Action::Dismiss | Action::ImportData | Action::Quit)
    {
        return Vec::new();
    }
    match action {
        Action::Dismiss | Action::ImportData => {
            model.import_wizard = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(wizard) = &mut model.import_wizard
                && wizard.step == crate::app::model::ImportWizardStep::ColumnMapping
            {
                wizard.move_column_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(wizard) = &mut model.import_wizard
                && wizard.step == crate::app::model::ImportWizardStep::ColumnMapping
            {
                wizard.move_column_selection(1);
            }
        }
        Action::Insert(' ') => {
            if let Some(wizard) = model
                .import_wizard
                .as_mut()
                .filter(|w| w.step == crate::app::model::ImportWizardStep::ColumnMapping)
            {
                wizard.toggle_column_skip();
            }
        }
        Action::Insert('d' | 'D') => {
            if let Some(wizard) = &mut model.import_wizard {
                wizard.dry_run = !wizard.dry_run;
                wizard.rebuild_sql();
            }
        }
        Action::Insert('s' | 'S') | Action::FocusNext => {
            if let Some(wizard) = &mut model.import_wizard {
                wizard.step = wizard.step.next();
            }
        }
        Action::Insert('1') => {
            if let Some(wizard) = &mut model.import_wizard {
                wizard.step = crate::app::model::ImportWizardStep::SourceFile;
            }
        }
        Action::Insert('2') => {
            if let Some(wizard) = &mut model.import_wizard {
                wizard.step = crate::app::model::ImportWizardStep::ColumnMapping;
            }
        }
        Action::Insert('3') => {
            if let Some(wizard) = &mut model.import_wizard {
                wizard.step = crate::app::model::ImportWizardStep::Execute;
            }
        }
        Action::Insert('r' | 'R') | Action::ReloadObjects | Action::RefreshResult => {
            return preview_import_file(model);
        }
        Action::Insert('f' | 'F') => {
            if let Some(wizard) = &model.import_wizard {
                model.name_prompt = Some(crate::app::model::NamePrompt::for_import_file(
                    wizard.file_path.clone(),
                ));
            }
        }
        Action::Insert('e' | 'E') => {
            let sql = model
                .import_wizard
                .as_ref()
                .filter(|wizard| wizard.can_run())
                .map(|wizard| wizard.copy_sql.clone());
            if let Some(sql) = sql {
                edit_editor(model, |editor| {
                    editor.replace_text(sql);
                });
                model.import_wizard = None;
                model.focus = Focus::Editor;
            }
        }
        Action::Activate => {
            let Some(wizard) = model.import_wizard.as_mut() else {
                return Vec::new();
            };
            if wizard.step != crate::app::model::ImportWizardStep::Execute {
                wizard.step = wizard.step.next();
                return Vec::new();
            }
            if !wizard.can_run() {
                return Vec::new();
            }
            let options = wizard.options();
            let Some(connection) = model.import_connection() else {
                return Vec::new();
            };
            if connection.environment.is_production() {
                model.review_scroll = 0;
                model.pending_import = Some(crate::app::model::PendingImport {
                    connection,
                    options,
                    typed: String::new(),
                });
            } else {
                return start_import(model, connection, options);
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Reads the file of the import screen for a new preview.
fn preview_import_file(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_ready() {
        return Vec::new();
    }
    let Some(wizard) = &mut model.import_wizard else {
        return Vec::new();
    };
    wizard.invalidate_preview();
    wizard.loading = true;
    wizard.error = None;
    model.import_wizard_request = model.import_wizard_request.wrapping_add(1);
    vec![Effect::LoadImportPreview {
        request: model.import_wizard_request,
        file_path: wizard.file_path.clone(),
        schema: wizard.schema.clone(),
        table: wizard.table.clone(),
    }]
}

/// Takes the path in the prompt as the file to import and previews it.
fn submit_import_file(model: &mut Model) -> Vec<Effect> {
    let Some(path) = model
        .name_prompt
        .as_ref()
        .map(|prompt| prompt.typed.trim().to_owned())
        .filter(|path| !path.is_empty())
    else {
        return Vec::new();
    };
    model.name_prompt = None;
    if let Some(wizard) = &mut model.import_wizard {
        wizard.file_path = path;
        wizard.step = crate::app::model::ImportWizardStep::SourceFile;
        // What was previewed is another file, also when this one cannot be read now.
        wizard.invalidate_preview();
    }
    preview_import_file(model)
}

fn import_confirmation_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let current = model.import_connection();
    let Some(pending) = model.pending_import.as_ref() else {
        return Vec::new();
    };
    if current.as_ref() != Some(&pending.connection)
        || model.import_wizard.as_ref().is_none_or(|wizard| {
            wizard.step != crate::app::model::ImportWizardStep::Execute
                || !wizard.can_run()
                || wizard.options() != pending.options
        })
    {
        model.pending_import = None;
        return Vec::new();
    }
    if review_action(model, crate::ui::review::Kind::Import, &action) {
        return Vec::new();
    }
    let Some(pending) = model.pending_import.as_mut() else {
        return Vec::new();
    };
    match action {
        Action::Insert(ch) => pending.typed.push(ch),
        Action::Backspace => {
            pending.typed.pop();
        }
        Action::Activate | Action::RunBuffer => {
            if pending.typed.is_empty() || pending.typed != pending.connection.database {
                return Vec::new();
            }
            let Some(pending) = model.pending_import.take() else {
                return Vec::new();
            };
            return start_import(model, pending.connection, pending.options);
        }
        Action::Cancel | Action::Dismiss => model.pending_import = None,
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        _ => {}
    }
    Vec::new()
}

fn start_import(
    model: &mut Model,
    connection: crate::app::model::ImportConnection,
    options: crate::transfer::ImportOptions,
) -> Vec<Effect> {
    let Some(wizard) = model.import_wizard.as_mut() else {
        return Vec::new();
    };
    wizard.loading = true;
    wizard.error = None;
    wizard.result = None;
    model.import_wizard_request = model.import_wizard_request.wrapping_add(1);
    let request = model.import_wizard_request;
    model.import_in_flight = Some(request);
    vec![Effect::ExecuteImport {
        connection,
        request,
        options,
        data: Vec::new(),
    }]
}

/// The routine call the runner would send now.
fn routine_operation(model: &Model) -> Option<ScreenOperation> {
    model
        .routine_runner
        .as_ref()?
        .call()
        .map(|call| ScreenOperation::Routine(Box::new(call)))
}

/// Why the routine runner may not send a request now, if it may not.
///
/// One request runs at a time, or the answer to the first would be dropped as
/// late. A call with rollback off runs on the user's own session, so it must
/// not join a transaction or a statement that is already there. The session
/// asks the server the same question under its SQL gate, and that answer is
/// the authority when the state here is unknown.
fn routine_refusal(model: &Model, rollback: bool) -> Option<&'static str> {
    use crate::query::result::TransactionState;

    if model
        .routine_runner
        .as_ref()
        .is_some_and(|runner| runner.executing)
    {
        return Some("the last request is still running");
    }
    if rollback {
        return None;
    }
    if model.phase.is_busy() {
        return Some("a statement is running in the workbench, on the session this call would use");
    }
    if model.overlay_holds_session() {
        return Some("another screen is running something on the session this call would use");
    }
    if model.connection.info().is_some_and(|info| info.read_only) {
        return Some("this session is read-only, so nothing the routine changes could be kept");
    }
    match model.transaction {
        TransactionState::Autocommit | TransactionState::Unknown => None,
        TransactionState::Open => Some(
            "a transaction is open in this session, and the call would only be kept if it committed. Commit or roll back first",
        ),
        TransactionState::Failed => {
            Some("the transaction in this session has failed. Roll it back first")
        }
    }
}

/// What the routine runner says about a call that failed.
fn routine_failure(diagnostic: &crate::diagnostics::Diagnostic, live_call: bool) -> String {
    let mut status = format!("Routine call failed: {}", diagnostic.headline);
    let read_only = diagnostic
        .technical
        .iter()
        .any(|field| field.label == "SQLSTATE" && field.value == "25006");
    if read_only && !live_call {
        status.push_str(
            ". With rollback on, calls use a read-only connection, so only a call with rollback off can write, and its changes are kept",
        );
    }
    status
}

/// The maintenance command the runner step would send now.
fn maintenance_operation(model: &Model) -> Option<ScreenOperation> {
    let ops = model
        .maintenance_ops
        .as_ref()
        .filter(|ops| ops.step == crate::app::model::MaintenanceOpsStep::Maintain)?;
    let (options, _) = ops.command().ok()?;
    Some(ScreenOperation::Maintenance(options))
}

/// Why maintenance cannot start on the query connection now, or `None` when it
/// can. The session checks the transaction again once it holds the connection.
fn maintenance_blocker(model: &Model) -> Option<&'static str> {
    use crate::query::result::TransactionState;

    if model
        .maintenance_ops
        .as_ref()
        .is_some_and(|ops| ops.run.is_some())
    {
        return Some("the last maintenance command is still running");
    }
    if model.is_tx_or_query_busy()
        || model.import_in_flight.is_some()
        || model.overlay_holds_session()
    {
        return Some("the query connection is busy");
    }
    if model.connection.info().is_some_and(|info| info.read_only) {
        return Some(
            "this session is read-only; PostgreSQL runs maintenance even on read-only sessions",
        );
    }
    matches!(
        model.transaction,
        TransactionState::Open | TransactionState::Failed
    )
    .then_some("a transaction is open on the query connection; end it first")
}

/// Runs the maintenance the screen describes, or says why it cannot.
fn run_maintenance(model: &mut Model) -> Vec<Effect> {
    let Some(command) = model.maintenance_ops.as_ref().map(|ops| ops.command()) else {
        return Vec::new();
    };
    match command {
        // Without a connection that is the reason, whatever the target is.
        Err(reason) if model.connection.is_ready() => refuse_screen_operation(model, &reason),
        Err(_) => refuse_screen_operation(model, NO_LIVE_CONNECTION),
        Ok((options, _)) => {
            return run_screen_operation(model, ScreenOperation::Maintenance(options));
        }
    }
    Vec::new()
}

const NO_LIVE_CONNECTION: &str = "there is no live connection";

/// Runs an operation a screen owns, or opens its production review first.
///
/// The CLI is the reference for what asks: `maintain` for a command that locks
/// readers out, and `run-routine` for a call whose changes are kept.
fn run_screen_operation(model: &mut Model, operation: ScreenOperation) -> Vec<Effect> {
    // Without a live connection its classification is unknown, so nothing may
    // pass as "not production".
    if !model.connection.is_ready() {
        refuse_screen_operation(model, NO_LIVE_CONNECTION);
        return Vec::new();
    }
    if matches!(operation, ScreenOperation::Maintenance(_))
        && let Some(reason) = maintenance_blocker(model)
    {
        refuse_screen_operation(model, reason);
        return Vec::new();
    }
    if let ScreenOperation::Routine(call) = &operation {
        if let Some(reason) = routine_refusal(model, call.options.rollback_savepoint) {
            refuse_screen_operation(model, reason);
            return Vec::new();
        }
        // Nobody should approve a call that cannot be sent.
        if let Some(reason) = crate::routine::call_refusal(&call.routine, &call.options.args) {
            refuse_screen_operation(model, &reason);
            return Vec::new();
        }
    }
    let needs_confirmation = match &operation {
        ScreenOperation::Maintenance(options) => options.kind.needs_production_confirmation(),
        ScreenOperation::Routine(call) => !call.options.rollback_savepoint,
    };
    if !needs_confirmation || !model.environment().is_production() {
        return start_screen_operation(model, operation);
    }
    let sql = match &operation {
        ScreenOperation::Maintenance(options) => crate::ops::build_maintenance_sql(options),
        ScreenOperation::Routine(call) => Ok(crate::routine::build_routine_call_sql(
            &call.routine,
            &call.options.args,
        )),
    };
    let sql = match sql {
        Ok(sql) => sql,
        Err(reason) => {
            refuse_screen_operation(model, &reason);
            return Vec::new();
        }
    };
    let database = model
        .connection
        .info()
        .map_or_else(String::new, |info| info.database.clone());
    model.review_scroll = 0;
    model.pending_operation = Some(crate::app::model::PendingOperation {
        operation,
        sql,
        generation: model.connection_generation,
        database,
        typed: String::new(),
    });
    Vec::new()
}

/// Says why nothing was sent, on the screen that asked.
fn refuse_screen_operation(model: &mut Model, reason: &str) {
    let status = format!("Not run: {reason}. Nothing was sent.");
    if let Some(ops) = &mut model.maintenance_ops {
        ops.status_message = Some(status);
    } else if let Some(runner) = &mut model.routine_runner {
        runner.status_message = Some(status);
    }
}

/// Sends an operation that needs no confirmation, or has just been given one.
fn start_screen_operation(model: &mut Model, operation: ScreenOperation) -> Vec<Effect> {
    match operation {
        ScreenOperation::Maintenance(options) => {
            // The session may have changed while the review was open.
            if let Some(reason) = maintenance_blocker(model) {
                refuse_screen_operation(model, reason);
                return Vec::new();
            }
            let Some(ops) = &mut model.maintenance_ops else {
                return Vec::new();
            };
            model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
            let request = model.maintenance_ops_request;
            ops.executing = true;
            // The last result would read as this run's while it is in flight.
            ops.last_result = None;
            ops.scroll_y = 0;
            ops.status_message =
                Some("Running. Press Ctrl+C to ask PostgreSQL to cancel it.".to_owned());
            ops.run = Some(crate::app::model::MaintenanceRun {
                request,
                sql: crate::ops::build_maintenance_sql(&options).unwrap_or_default(),
                cancelling: false,
            });
            vec![Effect::ExecuteMaintenance { request, options }]
        }
        ScreenOperation::Routine(call) => {
            // The session may have changed while the review was open.
            if let Some(reason) = routine_refusal(model, call.options.rollback_savepoint) {
                refuse_screen_operation(model, reason);
                return Vec::new();
            }
            let Some(runner) = &mut model.routine_runner else {
                return Vec::new();
            };
            runner.executing = true;
            runner.live_call = !call.options.rollback_savepoint;
            runner.status_message = None;
            // A new call never shows the last one's result beside it.
            runner.last_result = None;
            runner.outcome_scroll = 0;
            model.routine_runner_request = model.routine_runner_request.wrapping_add(1);
            vec![Effect::ExecuteRoutine {
                request: model.routine_runner_request,
                generation: model.connection_generation,
                call,
            }]
        }
    }
}

/// Handles input while a screen operation is waiting for its production review.
///
/// The approval covers what was reviewed and nothing else: a changed
/// connection, database or screen closes the review with nothing sent.
fn operation_confirmation_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let Some(pending) = model.pending_operation.as_ref() else {
        return Vec::new();
    };
    let described = match &pending.operation {
        ScreenOperation::Maintenance(_) => maintenance_operation(model),
        ScreenOperation::Routine(_) => routine_operation(model),
    };
    if !model.connection.is_ready()
        || model.connection_generation != pending.generation
        || model
            .connection
            .info()
            .is_none_or(|info| info.database != pending.database)
        || described.as_ref() != Some(&pending.operation)
    {
        model.pending_operation = None;
        return Vec::new();
    }
    if review_action(model, crate::ui::review::Kind::Operation, &action) {
        return Vec::new();
    }
    let Some(pending) = model.pending_operation.as_mut() else {
        return Vec::new();
    };
    match action {
        Action::Insert(ch) => pending.typed.push(ch),
        Action::Backspace => {
            pending.typed.pop();
        }
        Action::Activate | Action::RunBuffer => {
            if !pending.is_satisfied() {
                return Vec::new();
            }
            let Some(pending) = model.pending_operation.take() else {
                return Vec::new();
            };
            let mut operation = pending.operation;
            if let ScreenOperation::Maintenance(options) = &mut operation {
                options.confirm_production = true;
            }
            return start_screen_operation(model, operation);
        }
        Action::Cancel | Action::Dismiss => model.pending_operation = None,
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        _ => {}
    }
    Vec::new()
}

fn routine_runner_open(model: &mut Model) -> Vec<Effect> {
    if model.routine_runner.is_some() {
        model.routine_runner = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::RoutineRunner);
    }

    let state = crate::app::model::RoutineRunnerState {
        rollback_savepoint: true,
        executing: true,
        ..Default::default()
    };

    model.routine_runner_request = model.routine_runner_request.wrapping_add(1);
    let request = model.routine_runner_request;
    model.routine_runner = Some(state);

    vec![Effect::LoadRoutines {
        request,
        schema: None,
    }]
}

/// Handles input while a value is being typed for a routine argument.
///
/// Every printable key belongs to the value, including the letters and digits
/// that act on the screen, and nothing here can run the routine.
fn routine_value_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let Some(runner) = &mut model.routine_runner else {
        return Vec::new();
    };
    match action {
        Action::Insert(character) => {
            if let Some(typed) = &mut runner.arg_input {
                typed.push(character);
            }
        }
        Action::Backspace => {
            if let Some(typed) = &mut runner.arg_input {
                typed.pop();
            }
        }
        Action::Activate => {
            let typed = runner.arg_input.take();
            runner.set_selected_argument(typed.map(crate::routine::RoutineArgument::Text));
        }
        Action::Dismiss | Action::Cancel => runner.arg_input = None,
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        _ => {}
    }
    Vec::new()
}

/// Whether the routine and its values must stay as they are, saying so.
///
/// The answer to a running request is shown beside them, so it has to be
/// theirs.
fn routine_values_are_held(runner: &mut crate::app::model::RoutineRunnerState) -> bool {
    let held = runner.executing && !runner.routines.is_empty();
    if held && !runner.cancelling {
        runner.status_message = Some(
            "The last request is still running. The routine and its values can change once it ends."
                .to_owned(),
        );
    }
    held
}

/// The furthest row the routine profile can start at on this screen.
///
/// The renderer wraps the report, so it is asked, on a page that is thrown away.
fn routine_profile_last_page(model: &Model) -> u16 {
    let mut last_page = 0;
    if let Some(runner) = &model.routine_runner
        && runner.step == crate::app::model::RoutineRunnerStep::Profile
    {
        let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
        crate::ui::widgets::overlays::render_routine_runner(
            runner,
            model.environment().is_production(),
            &model.presentation,
            area,
            &mut ratatui::buffer::Buffer::empty(area),
            &mut last_page,
            &mut crate::ui::widgets::overlays::RowWindow::default(),
        );
    }
    last_page
}

/// The rows of the routine runner's Arguments outcome that this screen has room for.
fn routine_outcome_rows(model: &Model) -> crate::ui::widgets::overlays::RowWindow {
    let mut window = crate::ui::widgets::overlays::RowWindow::default();
    if let Some(runner) = &model.routine_runner
        && runner.step == crate::app::model::RoutineRunnerStep::Arguments
    {
        let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
        crate::ui::widgets::overlays::render_routine_runner(
            runner,
            model.environment().is_production(),
            &model.presentation,
            area,
            &mut ratatui::buffer::Buffer::empty(area),
            &mut 0,
            &mut window,
        );
    }
    window
}

/// Handles input while the PL/pgSQL routine runner and profiler overlay is on screen.
fn routine_runner_action(model: &mut Model, action: Action) -> Vec<Effect> {
    use crate::routine::RoutineArgument;

    if model
        .routine_runner
        .as_ref()
        .is_some_and(|runner| runner.arg_input.is_some())
    {
        return routine_value_action(model, action);
    }
    if let Some(runner) = &mut model.routine_runner
        && runner.live_call
    {
        match action {
            Action::Cancel => {
                runner.cancelling = true;
                runner.status_message = Some(
                    "Cancellation requested. The routine may still be running on the server."
                        .to_owned(),
                );
                return vec![Effect::CancelRoutine];
            }
            // The screen stays open while a live call runs, so nothing holds
            // the user's session unseen.
            Action::Dismiss | Action::RoutineRunner | Action::Insert('e' | 'E') => {
                runner.status_message = Some(
                    if runner.cancelling {
                        "Cancellation requested. Esc closes this once the server stops or finishes."
                    } else {
                        "The routine is running on your session. Press Ctrl+C to cancel it, or Esc once it finishes."
                    }
                    .to_owned(),
                );
                return Vec::new();
            }
            _ => {}
        }
    }
    match action {
        Action::Dismiss | Action::RoutineRunner => {
            model.routine_runner = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            let last_page = routine_profile_last_page(model);
            let has_args = model
                .routine_runner
                .as_ref()
                .and_then(|runner| runner.selected_routine())
                .is_some_and(|routine| !routine.input_params().is_empty());
            let outcome_window = if has_args {
                crate::ui::widgets::overlays::RowWindow::default()
            } else {
                routine_outcome_rows(model)
            };
            if let Some(runner) = &mut model.routine_runner {
                match runner.step {
                    crate::app::model::RoutineRunnerStep::Routines => {
                        if !routine_values_are_held(runner) {
                            runner.move_routine_selection(-1);
                        }
                    }
                    crate::app::model::RoutineRunnerStep::Arguments => {
                        if has_args {
                            runner.move_arg_selection(-1);
                        } else if let Some(row) = outcome_window
                            .navigate(runner.outcome_scroll, &Action::Move(Direction::Up))
                        {
                            runner.outcome_scroll = row;
                        }
                    }
                    crate::app::model::RoutineRunnerStep::Profile => {
                        runner.scroll_profile(false, last_page);
                    }
                }
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            let last_page = routine_profile_last_page(model);
            let has_args = model
                .routine_runner
                .as_ref()
                .and_then(|runner| runner.selected_routine())
                .is_some_and(|routine| !routine.input_params().is_empty());
            let outcome_window = if has_args {
                crate::ui::widgets::overlays::RowWindow::default()
            } else {
                routine_outcome_rows(model)
            };
            if let Some(runner) = &mut model.routine_runner {
                match runner.step {
                    crate::app::model::RoutineRunnerStep::Routines => {
                        if !routine_values_are_held(runner) {
                            runner.move_routine_selection(1);
                        }
                    }
                    crate::app::model::RoutineRunnerStep::Arguments => {
                        if has_args {
                            runner.move_arg_selection(1);
                        } else if let Some(row) = outcome_window
                            .navigate(runner.outcome_scroll, &Action::Move(Direction::Down))
                        {
                            runner.outcome_scroll = row;
                        }
                    }
                    crate::app::model::RoutineRunnerStep::Profile => {
                        runner.scroll_profile(true, last_page);
                    }
                }
            }
        }
        Action::MovePage(Direction::Up | Direction::Down)
        | Action::MoveLineStart
        | Action::MoveLineEnd
        | Action::MoveBufferStart
        | Action::MoveBufferEnd => {
            let outcome_window = routine_outcome_rows(model);
            if let Some(runner) = &mut model.routine_runner
                && runner.step == crate::app::model::RoutineRunnerStep::Arguments
                && let Some(row) = outcome_window.navigate(runner.outcome_scroll, &action)
            {
                runner.outcome_scroll = row;
            }
        }
        Action::Insert('s' | 'S') => {
            if let Some(runner) = &mut model.routine_runner {
                runner.rollback_savepoint = !runner.rollback_savepoint;
            }
        }
        Action::Insert(key @ ('v' | 'V' | 'n' | 'N' | 'u' | 'U')) => {
            if let Some(runner) = &mut model.routine_runner
                && runner.step == crate::app::model::RoutineRunnerStep::Arguments
                && !routine_values_are_held(runner)
            {
                match key {
                    'v' | 'V' => runner.start_argument_input(),
                    'n' | 'N' => runner.set_selected_argument(Some(RoutineArgument::Null)),
                    _ => runner.set_selected_argument(None),
                }
            }
        }
        Action::FocusNext | Action::Insert('\t') => {
            if let Some(runner) = &mut model.routine_runner {
                runner.step = runner.step.next();
            }
        }
        Action::Insert('1') => {
            if let Some(runner) = &mut model.routine_runner {
                runner.step = crate::app::model::RoutineRunnerStep::Routines;
            }
        }
        Action::Insert('2') => {
            if let Some(runner) = &mut model.routine_runner {
                runner.step = crate::app::model::RoutineRunnerStep::Arguments;
            }
        }
        Action::Insert('3') => {
            if let Some(runner) = &mut model.routine_runner {
                runner.step = crate::app::model::RoutineRunnerStep::Profile;
            }
        }
        Action::Insert('r' | 'R') | Action::Activate => {
            if let Some(operation) = routine_operation(model) {
                return run_screen_operation(model, operation);
            }
        }
        Action::Insert('p' | 'P') => {
            if let Some((routine, args)) = model.routine_runner.as_ref().and_then(|runner| {
                let routine = runner.selected_routine()?.clone();
                Some((Box::new(routine), runner.args.clone()))
            }) {
                // Profiling calls the routine with rollback on.
                if let Some(reason) = routine_refusal(model, true) {
                    refuse_screen_operation(model, reason);
                    return Vec::new();
                }
                if let Some(runner) = &mut model.routine_runner {
                    runner.executing = true;
                    runner.status_message = None;
                    runner.last_profile = None;
                }
                model.routine_runner_request = model.routine_runner_request.wrapping_add(1);
                let request = model.routine_runner_request;
                return vec![Effect::ProfileRoutine {
                    request,
                    routine,
                    args,
                }];
            }
        }
        Action::Insert('e' | 'E') => {
            if let Some(sql) = model.routine_runner.as_ref().and_then(|runner| {
                runner
                    .selected_routine()
                    .map(|routine| crate::routine::build_routine_call_sql(routine, &runner.args))
            }) {
                edit_editor(model, |editor| {
                    editor.replace_text(sql);
                });
                model.routine_runner = None;
                model.focus = Focus::Editor;
            }
        }
        _ => {}
    }
    Vec::new()
}

fn maintenance_ops_open(model: &mut Model) -> Vec<Effect> {
    if model.maintenance_ops.is_some() {
        model.maintenance_ops = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::MaintenanceOps);
    }

    let state = crate::app::model::MaintenanceOpsState {
        executing: true,
        target: selected_maintenance_target(model),
        ..Default::default()
    };

    model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
    let request = model.maintenance_ops_request;
    model.maintenance_ops = Some(state);

    vec![
        Effect::LoadMaintenanceProgress { request },
        Effect::PollNotifications { request },
    ]
}

/// The relation selected in the Object Tree, when maintenance can work on it.
fn selected_maintenance_target(model: &Model) -> crate::ops::MaintenanceTarget {
    use crate::ops::MaintenanceTarget;
    use crate::postgres::ObjectKind;

    model
        .tree
        .selected_object_with_columns()
        .filter(|(object, _)| {
            matches!(
                object.kind,
                ObjectKind::Table | ObjectKind::PartitionedTable | ObjectKind::MaterializedView
            )
        })
        .map_or(MaintenanceTarget::Unset, |(object, _)| {
            MaintenanceTarget::Relation(object.qualified_sql())
        })
}

/// Shows one tab. The runner tab reads the time limits each time it is opened,
/// because the editor and the session controls can both change them.
fn show_maintenance_step(
    model: &mut Model,
    step: crate::app::model::MaintenanceOpsStep,
) -> Vec<Effect> {
    let Some(ops) = &mut model.maintenance_ops else {
        return Vec::new();
    };
    ops.step = step;
    ops.scroll_y = 0;
    if step != crate::app::model::MaintenanceOpsStep::Maintain
        || ops.run.is_some()
        || !model.connection.is_ready()
    {
        return Vec::new();
    }
    ops.limits = None;
    model.maintenance_limits_request = model.maintenance_limits_request.wrapping_add(1);
    vec![Effect::LoadMaintenanceLimits {
        request: model.maintenance_limits_request,
    }]
}

/// Takes the name in the prompt as the maintenance target, or says why it
/// cannot be read and leaves both the prompt and the earlier target alone.
fn submit_maintenance_target(model: &mut Model) -> Vec<Effect> {
    use crate::ops::MaintenanceTarget;

    let Some(prompt) = &mut model.name_prompt else {
        return Vec::new();
    };
    let typed = prompt.typed.trim();
    let target = if typed.is_empty() {
        MaintenanceTarget::Unset
    } else if let Err(error) = crate::query::identifiers::parse_object_name(typed) {
        prompt.set_name_error(Some(error.message()));
        return Vec::new();
    } else {
        MaintenanceTarget::Relation(typed.to_owned())
    };
    model.name_prompt = None;
    if let Some(ops) = &mut model.maintenance_ops {
        ops.target = target;
        ops.scroll_y = 0;
        ops.status_message = None;
    }
    Vec::new()
}

/// The rows of the maintenance runner that this screen has room for.
///
/// The renderer wraps the text, so it is asked, on a page that is thrown away.
fn maintenance_rows(model: &Model) -> crate::ui::widgets::overlays::RowWindow {
    let mut window = crate::ui::widgets::overlays::RowWindow::default();
    if let Some(ops) = &model.maintenance_ops {
        let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
        crate::ui::widgets::overlays::render_maintenance_ops(
            ops,
            model.environment().is_production(),
            &model.presentation,
            area,
            &mut ratatui::buffer::Buffer::empty(area),
            &mut window,
        );
    }
    window
}

/// Whether an action moves through the maintenance runner tab, and how.
fn maintenance_scroll(action: &Action) -> Option<Action> {
    match action {
        Action::Insert('k' | 'K') => Some(Action::Move(Direction::Up)),
        Action::Insert('j' | 'J') => Some(Action::Move(Direction::Down)),
        Action::Move(_)
        | Action::MovePage(_)
        | Action::MoveLineStart
        | Action::MoveLineEnd
        | Action::MoveBufferStart
        | Action::MoveBufferEnd => Some(action.clone()),
        _ => None,
    }
}

/// Handles input while the maintenance operations and pub/sub monitor overlay is on screen.
fn maintenance_ops_action(model: &mut Model, action: Action) -> Vec<Effect> {
    use crate::app::model::MaintenanceOpsStep;

    let maintaining = model
        .maintenance_ops
        .as_ref()
        .is_some_and(|ops| ops.step == MaintenanceOpsStep::Maintain);
    if maintaining && let Some(movement) = maintenance_scroll(&action) {
        let window = maintenance_rows(model);
        if let Some(ops) = &mut model.maintenance_ops
            && let Some(row) = window.navigate(ops.scroll_y, &movement)
        {
            ops.scroll_y = row;
        }
        return Vec::new();
    }
    match action {
        Action::Cancel => {
            if let Some(ops) = &mut model.maintenance_ops
                && let Some(run) = &mut ops.run
            {
                run.cancelling = true;
                ops.status_message = Some(
                    "Cancellation requested. PostgreSQL may still be running the command."
                        .to_owned(),
                );
                return vec![Effect::CancelMaintenance {
                    request: run.request,
                }];
            }
        }
        // As with a benchmark, the screen stays open while a run holds the
        // query connection, so nothing holds it unseen.
        Action::Dismiss | Action::MaintenanceOps | Action::Insert('e' | 'E')
            if model
                .maintenance_ops
                .as_ref()
                .is_some_and(|ops| ops.run.is_some()) =>
        {
            if let Some(ops) = &mut model.maintenance_ops {
                ops.status_message = Some(
                    if ops.run.as_ref().is_some_and(|run| run.cancelling) {
                        "Cancellation requested. This closes once the server stops or finishes."
                    } else {
                        "Maintenance is running. Press Ctrl+C to cancel, or Esc once it finishes."
                    }
                    .to_owned(),
                );
            }
        }
        Action::Dismiss | Action::MaintenanceOps => {
            model.maintenance_ops = None;
        }
        Action::Insert('t' | 'T') if maintaining => {
            let current = match model.maintenance_ops.as_ref().map(|ops| &ops.target) {
                Some(crate::ops::MaintenanceTarget::Relation(name)) => name.clone(),
                _ => String::new(),
            };
            model.name_prompt = Some(crate::app::model::NamePrompt::for_maintenance_target(
                current,
            ));
        }
        Action::Insert('t' | 'T') => {
            if let Some(ops) = model
                .maintenance_ops
                .as_ref()
                .filter(|ops| ops.step == MaintenanceOpsStep::PubSub)
            {
                model.name_prompt = Some(crate::app::model::NamePrompt::for_notify_channel(
                    ops.channel_input.clone(),
                ));
            }
        }
        Action::Insert('d' | 'D') if maintaining => {
            if let Some(ops) = &mut model.maintenance_ops {
                ops.target = crate::ops::MaintenanceTarget::Database;
                ops.scroll_y = 0;
                ops.status_message = None;
            }
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(ops) = &mut model.maintenance_ops {
                ops.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(ops) = &mut model.maintenance_ops {
                ops.move_selection(1);
            }
        }
        Action::FocusNext | Action::Insert('\t') => {
            if let Some(ops) = &model.maintenance_ops {
                let next = ops.step.next();
                return show_maintenance_step(model, next);
            }
        }
        Action::Insert('1') => return show_maintenance_step(model, MaintenanceOpsStep::PubSub),
        Action::Insert('2') => return show_maintenance_step(model, MaintenanceOpsStep::Maintain),
        Action::Insert('3') => return show_maintenance_step(model, MaintenanceOpsStep::Progress),
        Action::Insert('v' | 'V') => {
            if let Some(ops) = &mut model.maintenance_ops {
                ops.cycle_maintenance_kind();
                ops.scroll_y = 0;
            }
        }
        Action::Insert('c' | 'C') => {
            if let Some(ops) = &mut model.maintenance_ops {
                let received = ops.notifications.received();
                ops.notifications = crate::ops::TakenNotifications::default();
                ops.selected_idx = 0;
                ops.status_message = Some("Notifications cleared".to_owned());
                model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
                return vec![Effect::ClearNotifications {
                    request: model.maintenance_ops_request,
                    received,
                }];
            }
        }
        Action::Insert('l' | 'L') => {
            if let Some(ops) = &mut model.maintenance_ops {
                let channel = ops.channel_input.trim().to_owned();
                if !channel.is_empty() {
                    ops.executing = true;
                    model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
                    let request = model.maintenance_ops_request;
                    return vec![Effect::SubscribeChannel { request, channel }];
                }
            }
        }
        Action::Insert('u' | 'U') => {
            if let Some(ops) = &mut model.maintenance_ops {
                let channel = ops.channel_input.trim().to_owned();
                if !channel.is_empty() {
                    ops.executing = true;
                    model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
                    let request = model.maintenance_ops_request;
                    return vec![Effect::UnsubscribeChannel { request, channel }];
                }
            }
        }
        Action::Insert('n' | 'N') => {
            let production = model.environment().is_production();
            if let Some(ops) = &mut model.maintenance_ops {
                let channel = ops.channel_input.trim().to_owned();
                if production {
                    ops.status_message =
                        Some("Not sent to production. NOTIFY in the editor asks first.".to_owned());
                } else if !channel.is_empty() {
                    ops.executing = true;
                    let payload = if ops.payload_input.trim().is_empty() {
                        None
                    } else {
                        Some(ops.payload_input.clone())
                    };
                    model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
                    let request = model.maintenance_ops_request;
                    return vec![Effect::DispatchNotification {
                        request,
                        channel,
                        payload,
                    }];
                }
            }
        }
        Action::Insert('r' | 'R') | Action::Activate => {
            if maintaining {
                return run_maintenance(model);
            }
            if let Some(ops) = &mut model.maintenance_ops {
                ops.executing = true;
                ops.status_message = None;
                model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
                let request = model.maintenance_ops_request;
                return vec![if ops.step == MaintenanceOpsStep::Progress {
                    Effect::LoadMaintenanceProgress { request }
                } else {
                    Effect::PollNotifications { request }
                }];
            }
        }
        Action::Insert('e' | 'E') => {
            match model.maintenance_ops.as_ref().map(|ops| ops.command()) {
                Some(Ok((_, sql))) => {
                    edit_editor(model, |editor| {
                        editor.replace_text(sql);
                    });
                    model.maintenance_ops = None;
                    model.focus = Focus::Editor;
                }
                Some(Err(reason)) => {
                    if let Some(ops) = &mut model.maintenance_ops {
                        ops.status_message = Some(format!("No SQL to load: {reason}."));
                    }
                }
                None => {}
            }
        }
        _ => {}
    }
    Vec::new()
}

fn query_performance_open(model: &mut Model) -> Vec<Effect> {
    if model.query_performance.is_some() {
        model.query_performance = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::QueryPerformance);
    }

    let state = crate::app::model::QueryPerformanceState {
        loading: true,
        ..Default::default()
    };

    model.query_performance_request = model.query_performance_request.wrapping_add(1);
    let request = model.query_performance_request;
    let sort_order = state.sort_order;
    model.query_performance = Some(state);

    vec![Effect::LoadQueryPerformance {
        request,
        sort_order,
        limit: crate::perf::DEFAULT_PERFORMANCE_LIMIT,
    }]
}

/// Handles input while the query performance and stat statements overlay is on screen.
fn query_performance_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::QueryPerformance => {
            model.query_performance = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(perf) = &mut model.query_performance {
                perf.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(perf) = &mut model.query_performance {
                perf.move_selection(1);
            }
        }
        Action::Insert('m' | 'M') => {
            if let Some(perf) = &mut model.query_performance {
                perf.sort_order = crate::perf::PerformanceSortOrder::MeanTime;
                perf.loading = true;
                model.query_performance_request = model.query_performance_request.wrapping_add(1);
                let request = model.query_performance_request;
                return vec![Effect::LoadQueryPerformance {
                    request,
                    sort_order: perf.sort_order,
                    limit: crate::perf::DEFAULT_PERFORMANCE_LIMIT,
                }];
            }
        }
        Action::Insert('t' | 'T') => {
            if let Some(perf) = &mut model.query_performance {
                perf.sort_order = crate::perf::PerformanceSortOrder::TotalTime;
                perf.loading = true;
                model.query_performance_request = model.query_performance_request.wrapping_add(1);
                let request = model.query_performance_request;
                return vec![Effect::LoadQueryPerformance {
                    request,
                    sort_order: perf.sort_order,
                    limit: crate::perf::DEFAULT_PERFORMANCE_LIMIT,
                }];
            }
        }
        Action::Insert('c' | 'C') => {
            if let Some(perf) = &mut model.query_performance {
                perf.sort_order = crate::perf::PerformanceSortOrder::Calls;
                perf.loading = true;
                model.query_performance_request = model.query_performance_request.wrapping_add(1);
                let request = model.query_performance_request;
                return vec![Effect::LoadQueryPerformance {
                    request,
                    sort_order: perf.sort_order,
                    limit: crate::perf::DEFAULT_PERFORMANCE_LIMIT,
                }];
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(perf) = &mut model.query_performance {
                perf.sort_order = crate::perf::PerformanceSortOrder::Rows;
                perf.loading = true;
                model.query_performance_request = model.query_performance_request.wrapping_add(1);
                let request = model.query_performance_request;
                return vec![Effect::LoadQueryPerformance {
                    request,
                    sort_order: perf.sort_order,
                    limit: crate::perf::DEFAULT_PERFORMANCE_LIMIT,
                }];
            }
        }
        Action::Insert('h' | 'H') => {
            if let Some(perf) = &mut model.query_performance {
                perf.sort_order = crate::perf::PerformanceSortOrder::HitRatio;
                perf.loading = true;
                model.query_performance_request = model.query_performance_request.wrapping_add(1);
                let request = model.query_performance_request;
                return vec![Effect::LoadQueryPerformance {
                    request,
                    sort_order: perf.sort_order,
                    limit: crate::perf::DEFAULT_PERFORMANCE_LIMIT,
                }];
            }
        }
        Action::Insert('!') => {
            let read_only = model.connection.info().is_some_and(|info| info.read_only);
            if let Some(perf) = &mut model.query_performance {
                if read_only {
                    perf.status_message =
                        Some("Not reset: the session is read-only. Nothing was sent.".to_owned());
                    return Vec::new();
                }
                perf.confirm_reset = !perf.confirm_reset;
            }
        }
        Action::Activate | Action::Insert('\n') => {
            if let Some(perf) = &mut model.query_performance
                && perf.confirm_reset
            {
                perf.loading = true;
                perf.confirm_reset = false;
                model.query_performance_request = model.query_performance_request.wrapping_add(1);
                let request = model.query_performance_request;
                return vec![Effect::ResetQueryPerformance { request }];
            }
        }
        Action::Insert('e' | 'E') => {
            if let Some(perf) = model.query_performance.as_ref()
                && let Some(entry) = perf.selected_entry()
            {
                let query = entry.query.clone();
                edit_editor(model, |editor| {
                    editor.replace_text(query);
                });
                model.query_performance = None;
                model.focus = Focus::Editor;
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the index advisor and bloat forensics overlay.
fn index_advisor_open(model: &mut Model) -> Vec<Effect> {
    if model.index_advisor.is_some() {
        model.index_advisor = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::IndexAdvisor);
    }

    let state = crate::app::model::IndexAdvisorState {
        loading: true,
        ..Default::default()
    };

    model.index_advisor_request = model.index_advisor_request.wrapping_add(1);
    let request = model.index_advisor_request;
    model.index_advisor = Some(state);

    vec![Effect::LoadIndexAdvisor {
        request,
        min_size_bytes: 0,
    }]
}

/// Handles input while the index advisor and bloat forensics overlay is on screen.
fn index_advisor_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::IndexAdvisor => {
            model.index_advisor = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(advisor) = &mut model.index_advisor {
                advisor.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(advisor) = &mut model.index_advisor {
                advisor.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(advisor) = &mut model.index_advisor {
                advisor.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(advisor) = &mut model.index_advisor {
                advisor.set_tab(1);
            }
        }
        Action::Insert('3') => {
            if let Some(advisor) = &mut model.index_advisor {
                advisor.set_tab(2);
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(advisor) = &mut model.index_advisor {
                advisor.loading = true;
            }
            model.index_advisor_request = model.index_advisor_request.wrapping_add(1);
            let request = model.index_advisor_request;
            return vec![Effect::LoadIndexAdvisor {
                request,
                min_size_bytes: 0,
            }];
        }
        Action::Insert('e' | 'E') => {
            if let Some(advisor) = &model.index_advisor
                && let Some(sql) = advisor.selected_sql()
            {
                edit_editor(model, |editor| {
                    editor.replace_text(sql);
                });
                model.index_advisor = None;
                model.focus = Focus::Editor;
            }
        }
        Action::Insert('c' | 'C') => {
            if let Some(advisor) = &model.index_advisor
                && let Some(sql) = advisor.selected_sql()
                && let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(sql)
            {
                return vec![Effect::CopyValue { payload }];
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the transaction, WAL, and checkpointer observability overlay.
fn wal_observability_open(model: &mut Model) -> Vec<Effect> {
    if model.wal_observability.is_some() {
        model.wal_observability = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::WalObservability);
    }

    let state = crate::app::model::WalObservabilityState {
        loading: true,
        ..Default::default()
    };

    model.wal_observability_request = model.wal_observability_request.wrapping_add(1);
    let request = model.wal_observability_request;
    model.wal_observability = Some(state);

    vec![Effect::LoadWalObservability { request }]
}

/// Handles input while the transaction, WAL, and checkpointer observability overlay is on screen.
fn wal_observability_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::WalObservability => {
            model.wal_observability = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(wal) = &mut model.wal_observability {
                wal.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(wal) = &mut model.wal_observability {
                wal.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(wal) = &mut model.wal_observability {
                wal.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(wal) = &mut model.wal_observability {
                wal.set_tab(1);
            }
        }
        Action::Insert('3') => {
            if let Some(wal) = &mut model.wal_observability {
                wal.set_tab(2);
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(wal) = &mut model.wal_observability {
                wal.loading = true;
            }
            model.wal_observability_request = model.wal_observability_request.wrapping_add(1);
            let request = model.wal_observability_request;
            return vec![Effect::LoadWalObservability { request }];
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the connection pool and PgBouncer telemetry overlay.
fn connection_pool_open(model: &mut Model) -> Vec<Effect> {
    if model.connection_pool.is_some() {
        model.connection_pool = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::ConnectionPool);
    }

    let state = crate::app::model::ConnectionPoolState {
        loading: true,
        ..Default::default()
    };

    model.connection_pool_request = model.connection_pool_request.wrapping_add(1);
    let request = model.connection_pool_request;
    model.connection_pool = Some(state);

    vec![Effect::LoadConnectionPool { request }]
}

/// Opens the logical replication, publications, subscriptions, and slots overlay.
fn logical_replication_open(model: &mut Model) -> Vec<Effect> {
    if model.logical_replication.is_some() {
        model.logical_replication = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::LogicalReplication);
    }

    let state = crate::app::model::LogicalReplicationState {
        loading: true,
        ..Default::default()
    };

    model.logical_replication_request = model.logical_replication_request.wrapping_add(1);
    let request = model.logical_replication_request;
    model.logical_replication = Some(state);

    vec![Effect::LoadLogicalReplication { request }]
}

/// Handles input while the logical replication and slots overlay is on screen.
fn logical_replication_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::LogicalReplication => {
            model.logical_replication = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(rep) = &mut model.logical_replication {
                rep.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(rep) = &mut model.logical_replication {
                rep.move_selection(1);
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(rep) = &mut model.logical_replication {
                rep.move_selection(-8);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(rep) = &mut model.logical_replication {
                rep.move_selection(8);
            }
        }
        Action::Insert('1') => {
            if let Some(rep) = &mut model.logical_replication {
                rep.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(rep) = &mut model.logical_replication {
                rep.set_tab(1);
            }
        }
        Action::Insert('3') => {
            if let Some(rep) = &mut model.logical_replication {
                rep.set_tab(2);
            }
        }
        Action::Activate | Action::Insert('\n' | 'g' | 'G') => {
            if let Some((_label, sql)) = model
                .logical_replication
                .as_ref()
                .and_then(crate::app::model::LogicalReplicationState::selected_reviewed_sql)
            {
                load_reviewed_sql_into_editor(model, &sql);
                model.logical_replication = None;
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(rep) = &mut model.logical_replication {
                rep.loading = true;
            }
            model.logical_replication_request = model.logical_replication_request.wrapping_add(1);
            let request = model.logical_replication_request;
            return vec![Effect::LoadLogicalReplication { request }];
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the server settings, HBA rules, extensions, tablespaces, and FDW overlay.
fn cluster_config_open(model: &mut Model) -> Vec<Effect> {
    if model.cluster_config.is_some() {
        model.cluster_config = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::ClusterConfig);
    }

    let state = crate::app::model::ClusterConfigState {
        loading: true,
        ..Default::default()
    };

    model.cluster_config_request = model.cluster_config_request.wrapping_add(1);
    let request = model.cluster_config_request;
    model.cluster_config = Some(state);

    vec![Effect::LoadClusterConfig { request }]
}

/// Handles input while the cluster configuration overlay is on screen.
fn cluster_config_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::ClusterConfig => {
            model.cluster_config = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.move_selection(1);
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.move_selection(-8);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.move_selection(8);
            }
        }
        Action::Insert('1') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.set_tab(1);
            }
        }
        Action::Insert('3') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.set_tab(2);
            }
        }
        Action::Insert('4') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.set_tab(3);
            }
        }
        Action::Insert('5') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.set_tab(4);
            }
        }
        Action::Insert('m' | 'M') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.modified_only = !cfg.modified_only;
                cfg.selected_idx = 0;
            }
        }
        Action::Activate | Action::Insert('\n' | 'g' | 'G') => {
            if let Some((_label, sql)) = model
                .cluster_config
                .as_ref()
                .and_then(crate::app::model::ClusterConfigState::selected_reviewed_sql)
            {
                load_reviewed_sql_into_editor(model, &sql);
                model.cluster_config = None;
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(cfg) = &mut model.cluster_config {
                cfg.loading = true;
            }
            model.cluster_config_request = model.cluster_config_request.wrapping_add(1);
            let request = model.cluster_config_request;
            return vec![Effect::LoadClusterConfig { request }];
        }
        _ => {}
    }
    Vec::new()
}

/// Inserts a reviewed SQL template into the active editor buffer without executing it.
fn load_reviewed_sql_into_editor(model: &mut Model, sql: &str) {
    edit_editor(model, |editor| {
        if editor.text().trim().is_empty() {
            editor.replace_text(sql.to_owned());
        } else {
            editor.insert_paste(&format!("\n\n{sql}"));
        }
    });
    model.focus = Focus::Editor;
}

/// Drives one periodic `\watch` execution when idle and connected.
fn watch_tick(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_usable() {
        model.watch = None;
        return Vec::new();
    }
    if model.phase.is_busy() || model.parameter_prompt.is_some() || model.pending_run.is_some() {
        return Vec::new();
    }
    let Some(mut watch) = model.watch.take() else {
        return Vec::new();
    };
    if watch.iteration >= crate::metacommand::MAX_WATCH_ITERATIONS {
        return Vec::new();
    }
    watch.iteration += 1;
    let sql = watch.sql.clone();
    model.watch = Some(watch);
    start(model, sql, Some(SubmissionSource::WatchedQuery))
}

/// The selected relation, or that of the selected column, if it holds rows.
pub(crate) fn browsable_relation(model: &Model) -> Option<(String, String)> {
    use crate::postgres::ObjectKind;

    let (object, _) = model.tree.selected_object_with_columns()?;
    matches!(
        object.kind,
        ObjectKind::Table
            | ObjectKind::PartitionedTable
            | ObjectKind::View
            | ObjectKind::MaterializedView
            | ObjectKind::ForeignTable
    )
    .then(|| (object.schema.clone(), object.name.clone()))
}

/// Opens the keyset-paginated data browser and batch CRUD overlay (`053`).
fn data_browser_open(model: &mut Model) -> Vec<Effect> {
    if model.data_browser.is_some() {
        model.data_browser = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::DataBrowser);
    }
    let Some((schema, table)) = browsable_relation(model) else {
        return refuse(model, &Action::DataBrowser);
    };

    let state = crate::app::model::DataBrowserState::new(schema, table);
    let browse = state.request.clone();
    model.data_browser = Some(state);
    load_browse_page(model, browse)
}

/// Requests one browser page, noting whether it will read rounded floats.
fn load_browse_page(model: &mut Model, browse: crate::crud::BrowseRequest) -> Vec<Effect> {
    // Only the session connection carries the tracked setting. The page runs
    // there unless the metadata connection has its own.
    let rounded = model.extra_float_digits_rounds()
        && model.metadata_link != crate::app::model::MetadataLink::Dedicated;
    if let Some(browser) = &mut model.data_browser {
        browser.requested_rounded = rounded;
    }
    model.data_browser_request = model.data_browser_request.wrapping_add(1);
    vec![Effect::LoadBrowsePage {
        request: model.data_browser_request,
        browse,
    }]
}

/// Handles input while the keyset-paginated data browser overlay is open.
fn data_browser_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::DataBrowser => {
            model.data_browser = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(browser) = &mut model.data_browser {
                browser.move_row(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(browser) = &mut model.data_browser {
                browser.move_row(1);
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(browser) = &mut model.data_browser {
                browser.move_row(-10);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(browser) = &mut model.data_browser {
                browser.move_row(10);
            }
        }
        Action::Move(Direction::Left) | Action::Insert('h' | 'H') => {
            if let Some(browser) = &mut model.data_browser {
                browser.move_col(-1);
            }
        }
        Action::Move(Direction::Right) | Action::Insert('l' | 'L') => {
            if let Some(browser) = &mut model.data_browser {
                browser.move_col(1);
            }
        }
        // The page on screen is about to be replaced, and its cursors with it.
        Action::Insert('n' | 'N' | ']' | 'p' | 'P' | '[')
            if model.data_browser.as_ref().is_some_and(|b| b.loading) => {}
        Action::Insert('n' | 'N' | ']') => {
            if let Some(browser) = &mut model.data_browser
                && let Some(page) = &browser.page
                && page.has_more
                && page.next_cursor.is_none()
            {
                browser.status_message = Some(format!("No next page: {}.", page.why_no_cursor()));
            }
            let next_req = if let Some(browser) = &mut model.data_browser
                && let Some(page) = &browser.page
                && page.has_more
                && let Some(cursor) = &page.next_cursor
            {
                browser.request.direction = crate::crud::PageDirection::Next;
                browser.request.cursor = Some(cursor.clone());
                browser.loading = true;
                Some(browser.request.clone())
            } else {
                None
            };
            if let Some(browse) = next_req {
                return load_browse_page(model, browse);
            }
        }
        Action::Insert('p' | 'P' | '[') => {
            if let Some(browser) = &mut model.data_browser
                && let Some(page) = &browser.page
                && page.has_prev
                && page.prev_cursor.is_none()
            {
                browser.status_message =
                    Some(format!("No previous page: {}.", page.why_no_cursor()));
            }
            let prev_req = if let Some(browser) = &mut model.data_browser
                && let Some(page) = &browser.page
                && page.has_prev
                && let Some(cursor) = &page.prev_cursor
            {
                browser.request.direction = crate::crud::PageDirection::Prev;
                browser.request.cursor = Some(cursor.clone());
                browser.loading = true;
                Some(browser.request.clone())
            } else {
                None
            };
            if let Some(browse) = prev_req {
                return load_browse_page(model, browse);
            }
        }
        Action::Insert('s' | 'S') => {
            let sort_req = if let Some(browser) = &mut model.data_browser {
                let selected = browser
                    .page
                    .as_ref()
                    .and_then(|page| page.columns.get(browser.selected_col).cloned());
                match selected {
                    Some(column)
                        if browser.request.sort_column.as_deref() == Some(column.as_str()) =>
                    {
                        browser.request.sort_order = browser.request.sort_order.flipped();
                    }
                    Some(column) => {
                        let matches_default_pk = browser.request.sort_column.is_none()
                            && browser
                                .page
                                .as_ref()
                                .and_then(|page| page.pk_columns.first())
                                .map(String::as_str)
                                == Some(column.as_str());
                        browser.request.sort_column = Some(column);
                        browser.request.sort_order = if matches_default_pk {
                            browser.request.sort_order.flipped()
                        } else {
                            crate::crud::SortOrder::Asc
                        };
                    }
                    None => {
                        browser.request.sort_order = browser.request.sort_order.flipped();
                    }
                }
                browser.request.cursor = None;
                browser.request.direction = crate::crud::PageDirection::Next;
                browser.loading = true;
                Some(browser.request.clone())
            } else {
                None
            };
            if let Some(browse) = sort_req {
                return load_browse_page(model, browse);
            }
        }
        Action::Activate | Action::Insert('\n' | 'g' | 'G') => {
            let generated = model
                .data_browser
                .as_ref()
                .map(|b| b.reviewed_crud_sql(false));
            match generated {
                Some(Ok((_title, sql))) => {
                    load_reviewed_sql_into_editor(model, &sql);
                    model.data_browser = None;
                }
                Some(Err(err)) => {
                    if let Some(browser) = &mut model.data_browser {
                        browser.status_message = Some(err);
                    }
                }
                None => {}
            }
        }
        Action::Insert('d' | 'D') => {
            let generated = model
                .data_browser
                .as_ref()
                .map(|b| b.reviewed_crud_sql(true));
            match generated {
                Some(Ok((_title, sql))) => {
                    load_reviewed_sql_into_editor(model, &sql);
                    model.data_browser = None;
                }
                Some(Err(err)) => {
                    if let Some(browser) = &mut model.data_browser {
                        browser.status_message = Some(err);
                    }
                }
                None => {}
            }
        }
        Action::Insert('r' | 'R') => {
            let reload_req = if let Some(browser) = &mut model.data_browser {
                browser.loading = true;
                Some(browser.request.clone())
            } else {
                None
            };
            if let Some(browse) = reload_req {
                return load_browse_page(model, browse);
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the extended EXPLAIN (BUFFERS, WAL, SETTINGS) and A/B plan diff overlay (`054`).
fn plan_diff_open(model: &mut Model) -> Vec<Effect> {
    if model.plan_diff.is_some() {
        model.plan_diff = None;
        return Vec::new();
    }
    let buffer_sql = model.editor.text().to_owned();
    if !model.connection.is_ready() || buffer_sql.trim().is_empty() {
        return refuse(model, &Action::PlanDiff);
    }

    let parsed = statements::split(&buffer_sql);
    let baseline_sql = parsed.first().map_or_else(
        || buffer_sql.clone(),
        |s| buffer_sql[s.start..s.end].to_owned(),
    );
    let candidate_sql = parsed
        .get(1)
        .map(|s| buffer_sql[s.start..s.end].to_owned())
        .unwrap_or_default();

    model.plan_diff_request = model.plan_diff_request.wrapping_add(1);
    let request = model.plan_diff_request;
    let mut effects = vec![Effect::LoadExtendedExplain {
        request,
        target: crate::app::message::PlanDiffTarget::Baseline,
        sql: baseline_sql.clone(),
        analyze: false,
    }];
    if !candidate_sql.trim().is_empty() {
        effects.push(Effect::LoadExtendedExplain {
            request,
            target: crate::app::message::PlanDiffTarget::Candidate,
            sql: candidate_sql.clone(),
            analyze: false,
        });
    }

    model.plan_diff = Some(crate::app::model::PlanDiffState {
        baseline_sql,
        candidate_sql,
        loading: true,
        status_message: Some("Capturing EXPLAIN (FORMAT JSON, VERBOSE, SETTINGS)...".to_owned()),
        ..Default::default()
    });
    effects
}

/// Handles input while the extended EXPLAIN & plan diff overlay is open.
fn plan_diff_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::PlanDiff => {
            model.plan_diff = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(diff) = &mut model.plan_diff {
                diff.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(diff) = &mut model.plan_diff {
                diff.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(diff) = &mut model.plan_diff {
                diff.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(diff) = &mut model.plan_diff {
                diff.set_tab(1);
            }
        }
        Action::Insert('3') => {
            if let Some(diff) = &mut model.plan_diff {
                diff.set_tab(2);
            }
        }
        Action::Insert('a' | 'A') => {
            let sql = current_editor_statement_or_buffer(model);
            let analyze = model
                .plan_diff
                .as_ref()
                .is_some_and(|diff| diff.analyze_mode);
            if let Some(refusal) = analyzed_diff_refusal(model, analyze, &[&sql]) {
                return refuse_plan_diff(model, refusal);
            }
            if !sql.trim().is_empty()
                && let Some(diff) = &mut model.plan_diff
            {
                diff.baseline_sql = sql.clone();
                // Until its answer comes, no plan belongs to this SQL.
                diff.baseline = None;
                diff.recompute_diff();
                diff.loading = true;
                let analyze = diff.analyze_mode;
                model.plan_diff_request = model.plan_diff_request.wrapping_add(1);
                return vec![Effect::LoadExtendedExplain {
                    request: model.plan_diff_request,
                    target: crate::app::message::PlanDiffTarget::Baseline,
                    sql,
                    analyze,
                }];
            }
        }
        Action::Insert('b' | 'B') => {
            let sql = current_editor_statement_or_buffer(model);
            let analyze = model
                .plan_diff
                .as_ref()
                .is_some_and(|diff| diff.analyze_mode);
            if let Some(refusal) = analyzed_diff_refusal(model, analyze, &[&sql]) {
                return refuse_plan_diff(model, refusal);
            }
            if !sql.trim().is_empty()
                && let Some(diff) = &mut model.plan_diff
            {
                diff.candidate_sql = sql.clone();
                diff.candidate = None;
                diff.recompute_diff();
                diff.loading = true;
                let analyze = diff.analyze_mode;
                model.plan_diff_request = model.plan_diff_request.wrapping_add(1);
                return vec![Effect::LoadExtendedExplain {
                    request: model.plan_diff_request,
                    target: crate::app::message::PlanDiffTarget::Candidate,
                    sql,
                    analyze,
                }];
            }
        }
        Action::Insert('m' | 'M') => {
            if let Some(diff) = &model.plan_diff
                && let Some(refusal) = analyzed_diff_refusal(
                    model,
                    !diff.analyze_mode,
                    &[&diff.baseline_sql, &diff.candidate_sql],
                )
            {
                return refuse_plan_diff(model, refusal);
            }
            if let Some(diff) = &mut model.plan_diff {
                diff.analyze_mode = !diff.analyze_mode;
                diff.loading = true;
                let analyze = diff.analyze_mode;
                let base_sql = diff.baseline_sql.clone();
                let cand_sql = diff.candidate_sql.clone();
                model.plan_diff_request = model.plan_diff_request.wrapping_add(1);
                let request = model.plan_diff_request;
                let mut effects = Vec::new();
                if !base_sql.trim().is_empty() {
                    effects.push(Effect::LoadExtendedExplain {
                        request,
                        target: crate::app::message::PlanDiffTarget::Baseline,
                        sql: base_sql,
                        analyze,
                    });
                }
                if !cand_sql.trim().is_empty() {
                    effects.push(Effect::LoadExtendedExplain {
                        request,
                        target: crate::app::message::PlanDiffTarget::Candidate,
                        sql: cand_sql,
                        analyze,
                    });
                }
                return effects;
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(diff) = &model.plan_diff
                && let Some(refusal) = analyzed_diff_refusal(
                    model,
                    diff.analyze_mode,
                    &[&diff.baseline_sql, &diff.candidate_sql],
                )
            {
                return refuse_plan_diff(model, refusal);
            }
            if let Some(diff) = &mut model.plan_diff {
                diff.loading = true;
                let analyze = diff.analyze_mode;
                let base_sql = diff.baseline_sql.clone();
                let cand_sql = diff.candidate_sql.clone();
                model.plan_diff_request = model.plan_diff_request.wrapping_add(1);
                let request = model.plan_diff_request;
                let mut effects = Vec::new();
                if !base_sql.trim().is_empty() {
                    effects.push(Effect::LoadExtendedExplain {
                        request,
                        target: crate::app::message::PlanDiffTarget::Baseline,
                        sql: base_sql,
                        analyze,
                    });
                }
                if !cand_sql.trim().is_empty() {
                    effects.push(Effect::LoadExtendedExplain {
                        request,
                        target: crate::app::message::PlanDiffTarget::Candidate,
                        sql: cand_sql,
                        analyze,
                    });
                }
                return effects;
            }
        }
        _ => {}
    }
    Vec::new()
}

fn current_editor_statement_or_buffer(model: &Model) -> String {
    let text = model.editor.text();
    if let Some(source) = error_location::source_at_cursor(text, model.editor.cursor()) {
        text[source.start..source.end].to_owned()
    } else {
        text.to_owned()
    }
}

/// Opens the zero-query result analytics profiler overlay (`055`).
fn result_analytics_open(model: &mut Model) -> Vec<Effect> {
    if model.result_analytics.is_some() {
        model.result_analytics = None;
        return Vec::new();
    }
    let Some(set) = model.visible_result() else {
        return refuse(model, &Action::ResultAnalytics);
    };
    model.result_analytics = Some(crate::app::model::ResultAnalyticsState::from_result(set));
    Vec::new()
}

/// Handles input while the result analytics profiler overlay is open.
fn result_analytics_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::ResultAnalytics => {
            model.result_analytics = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(analytics) = &mut model.result_analytics {
                analytics.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(analytics) = &mut model.result_analytics {
                analytics.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(analytics) = &mut model.result_analytics {
                analytics.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(analytics) = &mut model.result_analytics {
                analytics.set_tab(1);
            }
        }
        Action::Insert('e' | 'E') => {
            model.result_analytics = None;
            return update(model, Message::Action(Action::ExportRows));
        }
        _ => {}
    }
    Vec::new()
}

/// Captures the currently retained result set as an in-memory A/B diff baseline (`067` Slice 2).
fn pin_result_snapshot(model: &mut Model) -> Vec<Effect> {
    let Some(set) = model.visible_result() else {
        model.result_diff_notice =
            Some("No retained result on screen to pin as baseline.".to_owned());
        return Vec::new();
    };
    let key_pref = model
        .pinned_result
        .as_ref()
        .and_then(|pinned| pinned.key_column.clone());
    let target = model.connection.info().map(|info| info.target.clone());
    match crate::result_diff::PinnedResult::capture(
        set,
        model.last_sql.as_deref(),
        key_pref,
        target,
    ) {
        Ok(pinned) => {
            let suffix = if pinned.truncated {
                format!(
                    " (truncated, {} of {} seen)",
                    pinned.retained_rows, pinned.rows_seen
                )
            } else {
                String::new()
            };
            model.result_diff_notice = Some(format!(
                "Pinned baseline snapshot: {} retained row(s){suffix}.",
                pinned.retained_rows
            ));
            model.pinned_result = Some(pinned);
        }
        Err(reason) => {
            model.result_diff_notice = Some(reason);
        }
    }
    Vec::new()
}

/// Opens the pinned result snapshot A/B diff overlay (`067` Slice 2).
fn compare_result_snapshot(model: &mut Model) -> Vec<Effect> {
    if model.result_diff.is_some() {
        model.result_diff = None;
        return Vec::new();
    }
    let Some(pinned) = model.pinned_result.as_ref() else {
        model.result_diff_notice =
            Some("No pinned baseline snapshot; pin a result first.".to_owned());
        return Vec::new();
    };
    let Some(current) = model.visible_result() else {
        model.result_diff_notice =
            Some("No retained result on screen to compare against baseline.".to_owned());
        return Vec::new();
    };
    if !current.is_available() {
        model.result_diff_notice =
            Some("Result data unavailable; cannot compare against pinned baseline.".to_owned());
        return Vec::new();
    }
    let state = crate::app::model::ResultDiffState::new(pinned, current);
    model.result_diff_notice = None;
    model.result_diff = Some(state);
    Vec::new()
}

/// Handles input while the Result Snapshot A/B Diff overlay is open.
fn result_diff_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::CompareResultSnapshot => {
            model.result_diff = None;
        }
        Action::Quit => return quit(model),
        Action::Move(Direction::Up) => {
            if let Some(diff) = &mut model.result_diff {
                diff.scroll_vertical(-1);
            }
        }
        Action::Move(Direction::Down) => {
            if let Some(diff) = &mut model.result_diff {
                diff.scroll_vertical(1);
            }
        }
        Action::MovePage(Direction::Up) => {
            if let Some(diff) = &mut model.result_diff {
                diff.scroll_vertical(-10);
            }
        }
        Action::MovePage(Direction::Down) => {
            if let Some(diff) = &mut model.result_diff {
                diff.scroll_vertical(10);
            }
        }
        Action::MoveBufferStart | Action::MoveLineStart => {
            if let Some(diff) = &mut model.result_diff {
                diff.vertical_scroll = 0;
            }
        }
        Action::MoveBufferEnd | Action::MoveLineEnd => {
            if let Some(diff) = &mut model.result_diff {
                let last = diff.filtered_entries().len().saturating_sub(1);
                diff.vertical_scroll = last;
            }
        }
        Action::Move(Direction::Left) | Action::Insert('h' | 'H') => {
            if let Some(diff) = &mut model.result_diff {
                diff.scroll_horizontal(-1);
            }
        }
        Action::Move(Direction::Right) | Action::Insert('l' | 'L') => {
            if let Some(diff) = &mut model.result_diff {
                diff.scroll_horizontal(1);
            }
        }
        Action::Insert('f' | 'F') | Action::Activate => {
            if let Some(diff) = &mut model.result_diff {
                diff.cycle_filter();
            }
        }
        Action::Insert('1') => {
            if let Some(diff) = &mut model.result_diff {
                diff.set_filter(crate::app::model::ResultDiffFilter::All);
            }
        }
        Action::Insert('2') => {
            if let Some(diff) = &mut model.result_diff {
                diff.set_filter(crate::app::model::ResultDiffFilter::DifferencesOnly);
            }
        }
        Action::Insert('3') => {
            if let Some(diff) = &mut model.result_diff {
                diff.set_filter(crate::app::model::ResultDiffFilter::Added);
            }
        }
        Action::Insert('4') => {
            if let Some(diff) = &mut model.result_diff {
                diff.set_filter(crate::app::model::ResultDiffFilter::Removed);
            }
        }
        Action::Insert('5') => {
            if let Some(diff) = &mut model.result_diff {
                diff.set_filter(crate::app::model::ResultDiffFilter::Changed);
            }
        }
        Action::Insert('k' | 'K') => {
            let current_opt = model.visible_result().cloned();
            if let (Some(pinned), Some(current), Some(diff_state)) = (
                model.pinned_result.as_mut(),
                current_opt.as_ref(),
                model.result_diff.as_mut(),
            ) {
                diff_state.cycle_key_column(pinned, current);
                pinned.key_column.clone_from(&diff_state.selected_key);
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the query latency benchmark and A/B regression suite overlay (`056`).
fn query_bench_open(model: &mut Model) -> Vec<Effect> {
    if model.query_bench.is_some() {
        model.query_bench = None;
        return Vec::new();
    }
    let buffer_sql = model.editor.text().to_owned();
    if !model.connection.is_ready() || buffer_sql.trim().is_empty() {
        return refuse(model, &Action::QueryBench);
    }

    let parsed = statements::split(&buffer_sql);
    let baseline_sql = parsed.first().map_or_else(
        || buffer_sql.clone(),
        |s| buffer_sql[s.start..s.end].to_owned(),
    );
    let candidate_sql = parsed
        .get(1)
        .map(|s| buffer_sql[s.start..s.end].to_owned())
        .unwrap_or_default();

    // A new overlay gets a new request identity, so a report from a run
    // started by an earlier overlay can never be shown as this overlay's.
    model.query_bench_request = model.query_bench_request.wrapping_add(1);
    model.query_bench = Some(crate::app::model::QueryBenchState {
        baseline_sql,
        candidate_sql,
        ..Default::default()
    });
    query_bench_dispatch_runs(model)
}

fn query_bench_dispatch_runs(model: &mut Model) -> Vec<Effect> {
    let Some((config, base_sql, cand_sql)) = model.query_bench.as_ref().map(|bench| {
        (
            bench.config,
            bench.baseline_sql.clone(),
            bench.candidate_sql.clone(),
        )
    }) else {
        return Vec::new();
    };
    if let Some(refusal) = bench_session_refusal(model)
        .or_else(|| bench_write_refusal(model, config.rollback, &base_sql, &cand_sql))
    {
        // A run that is already in flight keeps its loading state, so its
        // results still arrive under the mode they actually ran with.
        if let Some(bench) = &mut model.query_bench {
            bench.status_message = Some(refusal);
        }
        return Vec::new();
    }
    let Some(bench) = &mut model.query_bench else {
        return Vec::new();
    };
    // A new run never shows the last run's numbers beside it.
    bench.baseline = None;
    bench.candidate = None;
    bench.report = None;
    bench.loading = true;
    bench.cancelling = false;
    bench.status_message = Some(format!(
        "Running benchmark ({} warmup, {} measured, rollback={})...",
        config.warmup_runs,
        config.measured_runs,
        if config.rollback { "on" } else { "off" }
    ));

    model.query_bench_request = model.query_bench_request.wrapping_add(1);
    let request = model.query_bench_request;
    let mut effects = Vec::new();
    // A runs first and B waits for A's report, so the two never share the
    // session at the same time.
    if !base_sql.trim().is_empty() {
        effects.push(Effect::RunQueryBench {
            request,
            target: crate::app::message::BenchTarget::Baseline,
            sql: base_sql,
            config,
        });
        bench.queued_candidate = (!cand_sql.trim().is_empty()).then_some(config);
    } else if !cand_sql.trim().is_empty() {
        effects.push(Effect::RunQueryBench {
            request,
            target: crate::app::message::BenchTarget::Candidate,
            sql: cand_sql,
            config,
        });
    }
    if effects.is_empty()
        && let Some(bench) = &mut model.query_bench
    {
        bench.loading = false;
    }
    effects
}

/// Why no benchmark may start on this session right now, if it may not.
///
/// A benchmark runs on the same session as the workbench. Started beside a
/// running statement it would interleave with it; inside an open transaction
/// its `ROLLBACK` would end the user's transaction and discard its work; and
/// a second run beside one still in flight would interleave with that run.
fn bench_session_refusal(model: &Model) -> Option<String> {
    use crate::query::result::TransactionState;

    if !model.connection.is_ready() {
        return Some("Not connected, so the benchmark cannot run. Nothing was sent.".to_owned());
    }
    if model
        .query_bench
        .as_ref()
        .is_some_and(|bench| bench.loading)
    {
        return Some(
            "A benchmark is still running. Run again after it finishes. Nothing was sent."
                .to_owned(),
        );
    }
    if model.phase.is_busy() {
        return Some(
            "A statement is running in the workbench. Run the benchmark after it finishes. Nothing was sent."
                .to_owned(),
        );
    }
    // An unknown state is not refused here: the session asks the server
    // under its SQL gate before the first BEGIN, and that answer is the
    // authority.
    match model.transaction {
        TransactionState::Autocommit | TransactionState::Unknown => None,
        TransactionState::Open => Some(
            "A transaction is open in this session, and a benchmark's rollback would end it. Commit or roll back first. Nothing was sent."
                .to_owned(),
        ),
        TransactionState::Failed => Some(
            "The transaction in this session has failed. Roll it back before running a benchmark. Nothing was sent."
                .to_owned(),
        ),
    }
}

/// The advisory reading of `sqls`, when it is not a read: the label a refusal
/// shows, and the sentence it adds when only one string setting makes it so.
fn write_reading(sqls: &[&str]) -> Option<(&'static str, String)> {
    let impact = sqls
        .iter()
        .map(|sql| crate::query::classify_sql(sql))
        .max()
        .filter(|impact| impact.needs_confirmation())?;
    let note =
        crate::query::legacy_only_note(sqls).map_or_else(String::new, |note| format!(" {note}"));
    Some((impact.label(), note))
}

/// Why a benchmark must not run here, if it must not.
///
/// A statement that is not a read is refused on a production connection in
/// either rollback mode, as `ignatius bench` does: a rolled-back run still holds
/// its locks. With rollback off it is refused in a read-only session too, where
/// the server would reject it anyway. The classification is the same advisory
/// one the editor uses.
fn bench_write_refusal(
    model: &Model,
    rollback: bool,
    baseline: &str,
    candidate: &str,
) -> Option<String> {
    let production = model.environment().is_production();
    let read_only = !rollback && model.connection.info().is_some_and(|info| info.read_only);
    if !production && !read_only {
        return None;
    }
    let (label, note) = write_reading(&[baseline, candidate])?;
    // The overlay gives this one line, so what matters stands first.
    let refusal = if production {
        let consequence = if rollback {
            "Each run would hold its locks until it is rolled back"
        } else {
            "With rollback off every run would commit it"
        };
        format!(
            "Refused: this benchmark {label}, and this is production. Nothing was sent. {consequence}. {} bench --allow-write runs it. The check reads keywords and is advisory.",
            crate::branding::BINARY_NAME
        )
    } else {
        format!(
            "Refused: this benchmark {label}, and the session is read-only. Nothing was sent. The server would reject it. The check reads keywords and is advisory."
        )
    };
    Some(refusal + &note)
}

/// Why an analysed plan comparison must not run here, if it must not. `ANALYZE`
/// runs the statement, and `ignatius plan-diff --analyze` refuses the same.
fn analyzed_diff_refusal(model: &Model, analyze: bool, sqls: &[&str]) -> Option<String> {
    if !analyze || !model.environment().is_production() {
        return None;
    }
    let (label, note) = write_reading(sqls)?;
    // The overlay gives this one line, so what matters stands first.
    Some(format!(
        "Not run: it {label}, and this is production. Nothing was sent. {} plan-diff --analyze --allow-write runs it.{note}",
        crate::branding::BINARY_NAME
    ))
}

/// Says in the plan comparison why nothing was sent.
fn refuse_plan_diff(model: &mut Model, refusal: String) -> Vec<Effect> {
    if let Some(diff) = &mut model.plan_diff {
        diff.status_message = Some(refusal);
    }
    Vec::new()
}

/// Handles input while the query latency benchmark overlay is open.
fn query_bench_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Cancel if model.phase.is_busy() => return cancel_query(model),
        Action::Cancel => {
            if let Some(bench) = &mut model.query_bench
                && bench.loading
            {
                bench.cancelling = true;
                bench.status_message = Some(
                    "Cancellation requested for the benchmark. The server may still be running."
                        .to_owned(),
                );
                return vec![Effect::CancelQueryBench];
            }
        }
        // The overlay stays open while a run is in flight so no benchmark can
        // keep holding the session unseen; Esc explains that Ctrl+C cancels.
        Action::Dismiss | Action::QueryBench
            if model
                .query_bench
                .as_ref()
                .is_some_and(|bench| bench.loading) =>
        {
            if let Some(bench) = &mut model.query_bench {
                bench.status_message = Some(if bench.cancelling {
                    "Cancellation requested for the benchmark. Esc closes this once the server stops or finishes."
                        .to_owned()
                } else {
                    "A benchmark is running. Press Ctrl+C to cancel, or Esc once it finishes."
                        .to_owned()
                });
            }
        }
        Action::Dismiss | Action::QueryBench => {
            model.query_bench = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(bench) = &mut model.query_bench {
                bench.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(bench) = &mut model.query_bench {
                bench.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(bench) = &mut model.query_bench {
                bench.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(bench) = &mut model.query_bench {
                bench.set_tab(1);
            }
        }
        // Switching the mode never runs anything: a run with the new mode is
        // a separate, deliberate `r`.
        Action::Insert('m' | 'M') => {
            if let Some(bench) = &mut model.query_bench {
                // Switching while a run is in flight would label its results
                // with a mode they did not run under.
                if bench.loading {
                    bench.status_message = Some(
                        "A benchmark is running. Switch rollback mode after it finishes."
                            .to_owned(),
                    );
                    return Vec::new();
                }
                bench.config.rollback = !bench.config.rollback;
                bench.status_message = Some(if bench.config.rollback {
                    "Rollback on: every run is rolled back. Press r to run.".to_owned()
                } else {
                    "Rollback off: writes will persist. Press r to run.".to_owned()
                });
            }
        }
        Action::Insert('r' | 'R') => {
            return query_bench_dispatch_runs(model);
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the canonical schema snapshot and drift guard overlay (`057`).
fn schema_snapshot_open(model: &mut Model) -> Vec<Effect> {
    if model.schema_snapshot.is_some() {
        model.schema_snapshot = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::SchemaSnapshot);
    }
    model.schema_snapshot = Some(crate::app::model::SchemaSnapshotState::default());
    schema_snapshot_dispatch(model)
}

fn schema_snapshot_dispatch(model: &mut Model) -> Vec<Effect> {
    let schema = model
        .schema_snapshot
        .as_ref()
        .and_then(|s| s.schema_filter.clone());
    if let Some(snap) = &mut model.schema_snapshot {
        snap.loading = true;
        snap.status_message = Some("Capturing PostgreSQL schema snapshot...".to_owned());
    }
    model.schema_snapshot_request = model.schema_snapshot_request.wrapping_add(1);
    vec![Effect::CaptureSchemaSnapshot {
        request: model.schema_snapshot_request,
        schema,
    }]
}

/// Handles input while the schema snapshot and drift guard overlay is open.
fn schema_snapshot_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::SchemaSnapshot => {
            model.schema_snapshot = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(snap) = &mut model.schema_snapshot {
                snap.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(snap) = &mut model.schema_snapshot {
                snap.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(snap) = &mut model.schema_snapshot {
                snap.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(snap) = &mut model.schema_snapshot {
                snap.set_tab(1);
            }
        }
        Action::Insert('b' | 'B') => {
            let mut pinned = false;
            if let Some(snap) = &mut model.schema_snapshot {
                if snap.current.is_some() {
                    snap.capture_as_baseline();
                    snap.status_message = Some(
                        "Pinned current snapshot as baseline; press [r] to check live drift."
                            .to_owned(),
                    );
                    pinned = true;
                } else {
                    snap.status_message =
                        Some("No captured snapshot available to pin as baseline.".to_owned());
                }
            }
            if pinned && model.allows_motion() {
                model.motion.begin_notice_settle();
            }
        }
        Action::Insert('r' | 'R') => {
            return schema_snapshot_dispatch(model);
        }
        Action::Insert('c' | 'C') => {
            if let Some(snap) = &mut model.schema_snapshot
                && let Some(fp) = snap
                    .current
                    .as_ref()
                    .or(snap.baseline.as_ref())
                    .map(|s| s.fingerprint_sha256.clone())
                    .filter(|fp| !fp.is_empty())
                && let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(fp)
            {
                snap.status_message = Some("Copied SHA-256 fingerprint via OSC 52.".to_owned());
                return vec![Effect::CopyValue { payload }];
            }
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the interactive SQL Markdown runbook overlay (`058`).
fn sql_runbook_open(model: &mut Model) -> Vec<Effect> {
    if model.sql_runbook.is_some() {
        model.sql_runbook = None;
        return Vec::new();
    }
    if model.editor.text().trim().is_empty() {
        return refuse(model, &Action::SqlRunbook);
    }
    model.sql_runbook = Some(crate::app::model::SqlRunbookState::from_buffer(
        model.editor.text(),
    ));
    Vec::new()
}

/// Handles input while the SQL Markdown runbook overlay is open.
fn sql_runbook_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::SqlRunbook => {
            model.sql_runbook = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(rb) = &mut model.sql_runbook {
                rb.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(rb) = &mut model.sql_runbook {
                rb.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(rb) = &mut model.sql_runbook {
                rb.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(rb) = &mut model.sql_runbook {
                rb.set_tab(1);
            }
        }
        Action::Insert('w' | 'W') => {
            if let Some(rb) = &mut model.sql_runbook {
                rb.allow_writes = !rb.allow_writes;
                rb.status_message = Some(if rb.allow_writes {
                    "Write-guard preview: writes ALLOWED in dry-run plan.".to_owned()
                } else {
                    "Write-guard preview: writes GUARDED in dry-run plan.".to_owned()
                });
            }
        }
        Action::Activate => {
            if let Some(cell) = model.sql_runbook.as_ref().and_then(|rb| rb.selected_cell()) {
                let start_line = cell.start_line;
                model.editor.set_position(start_line, 1);
                model.sync_active_buffer_from_editor();
                model.focus = Focus::Editor;
            }
            model.sql_runbook = None;
        }
        _ => {}
    }
    Vec::new()
}

/// Handles input while the connection pool and PgBouncer telemetry overlay is on screen.
fn connection_pool_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::ConnectionPool => {
            model.connection_pool = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(pool) = &mut model.connection_pool {
                pool.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(pool) = &mut model.connection_pool {
                pool.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(pool) = &mut model.connection_pool {
                pool.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(pool) = &mut model.connection_pool {
                pool.set_tab(1);
            }
        }
        Action::Insert('3') => {
            if let Some(pool) = &mut model.connection_pool {
                pool.set_tab(2);
            }
        }
        Action::Insert('c' | 'C') => {
            if let Some(pool) = &model.connection_pool
                && let Some(sql) = pool.selected_query()
                && let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(sql)
            {
                return vec![Effect::CopyValue { payload }];
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(pool) = &mut model.connection_pool {
                pool.loading = true;
            }
            model.connection_pool_request = model.connection_pool_request.wrapping_add(1);
            let request = model.connection_pool_request;
            return vec![Effect::LoadConnectionPool { request }];
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the data masking and anonymization rules overlay.
fn data_masking_open(model: &mut Model) -> Vec<Effect> {
    if model.data_masking.is_some() {
        model.data_masking = None;
        return Vec::new();
    }
    if !model.connection.is_ready() {
        return refuse(model, &Action::DataMasking);
    }

    let state = crate::app::model::DataMaskingState {
        loading: true,
        ..Default::default()
    };

    model.data_masking_request = model.data_masking_request.wrapping_add(1);
    let request = model.data_masking_request;
    model.data_masking = Some(state);

    vec![Effect::LoadDataMasking {
        request,
        schema: None,
    }]
}

/// Handles input while the data masking and anonymization overlay is on screen.
fn data_masking_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::DataMasking => {
            model.data_masking = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(mask) = &mut model.data_masking {
                mask.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(mask) = &mut model.data_masking {
                mask.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(mask) = &mut model.data_masking {
                mask.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(mask) = &mut model.data_masking {
                mask.set_tab(1);
            }
        }
        Action::Insert(' ' | '\n') | Action::Activate => {
            if let Some(mask) = &mut model.data_masking {
                mask.cycle_rule();
            }
        }
        Action::Insert('c' | 'C') => {
            if let Some(mask) = &model.data_masking
                && let Some(sql) = mask.generated_sql()
                && let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(sql)
            {
                return vec![Effect::CopyValue { payload }];
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(mask) = &mut model.data_masking {
                mask.loading = true;
            }
            model.data_masking_request = model.data_masking_request.wrapping_add(1);
            let request = model.data_masking_request;
            return vec![Effect::LoadDataMasking {
                request,
                schema: None,
            }];
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the Cross-Database Copy and Sync Pipelines overlay.
fn data_sync_open(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_ready() {
        return refuse(model, &Action::DataSync);
    }

    let state = crate::app::model::DataSyncState {
        loading: true,
        ..Default::default()
    };

    model.data_sync_request = model.data_sync_request.wrapping_add(1);
    let request = model.data_sync_request;
    model.data_sync = Some(state);

    vec![Effect::LoadDataSync {
        request,
        schema: None,
    }]
}

/// Handles input while the cross-database copy and sync overlay is on screen.
fn data_sync_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::DataSync => {
            model.data_sync = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(sync) = &mut model.data_sync {
                sync.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(sync) = &mut model.data_sync {
                sync.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(sync) = &mut model.data_sync {
                sync.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(sync) = &mut model.data_sync {
                sync.set_tab(1);
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(sync) = &mut model.data_sync {
                sync.loading = true;
            }
            model.data_sync_request = model.data_sync_request.wrapping_add(1);
            let request = model.data_sync_request;
            return vec![Effect::LoadDataSync {
                request,
                schema: None,
            }];
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the Synthetic Test Fixture Generator overlay.
fn synthetic_seed_open(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_ready() {
        return refuse(model, &Action::SyntheticSeed);
    }

    let state = crate::app::model::SyntheticSeedState {
        loading: true,
        ..Default::default()
    };

    model.synthetic_seed_request = model.synthetic_seed_request.wrapping_add(1);
    let request = model.synthetic_seed_request;
    model.synthetic_seed = Some(state);

    vec![Effect::LoadSyntheticSeed {
        request,
        schema: None,
    }]
}

/// Handles input while the synthetic fixture generator overlay is on screen.
fn synthetic_seed_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::SyntheticSeed => {
            model.synthetic_seed = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            if let Some(seed) = &mut model.synthetic_seed {
                seed.move_selection(-1);
            }
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            if let Some(seed) = &mut model.synthetic_seed {
                seed.move_selection(1);
            }
        }
        Action::Insert('1') => {
            if let Some(seed) = &mut model.synthetic_seed {
                seed.set_tab(0);
            }
        }
        Action::Insert('2') => {
            if let Some(seed) = &mut model.synthetic_seed {
                seed.set_tab(1);
            }
        }
        Action::Insert('s' | 'S') => {
            if let Some(seed) = &mut model.synthetic_seed {
                seed.cycle_seed();
            }
        }
        Action::Insert('n' | 'N') => {
            if let Some(seed) = &mut model.synthetic_seed {
                seed.cycle_rows();
            }
        }
        Action::Insert('r' | 'R') => {
            if let Some(seed) = &mut model.synthetic_seed {
                seed.loading = true;
            }
            model.synthetic_seed_request = model.synthetic_seed_request.wrapping_add(1);
            let request = model.synthetic_seed_request;
            return vec![Effect::LoadSyntheticSeed {
                request,
                schema: None,
            }];
        }
        _ => {}
    }
    Vec::new()
}

/// Opens the persistent scratchpad and snippet library overlay.
fn snippet_library_open(model: &mut Model) -> Vec<Effect> {
    if model.snippet_library.is_some() {
        return Vec::new();
    }
    let request = next_snippet_request(model);
    let mut state = crate::app::model::SnippetLibraryState::new();
    state.pending_io = Some(request);
    state.status_message = Some("Reading saved snippets".to_owned());
    model.snippet_library = Some(state);
    vec![Effect::ListSnippets(request)]
}

fn next_snippet_request(model: &mut Model) -> u64 {
    model.snippet_request = model.snippet_request.wrapping_add(1);
    model.snippet_request
}

fn finish_snippet_request(
    model: &mut Model,
    request: u64,
) -> Option<&mut crate::app::model::SnippetLibraryState> {
    let state = model.snippet_library.as_mut()?;
    if state.pending_io != Some(request) {
        return None;
    }
    state.pending_io = None;
    Some(state)
}

/// Restores crash-recovered buffers for the runtime to checkpoint atomically.
///
/// The banner is the only route in: without an unrecovered journal on screen
/// there is nothing to restore, and the action is a no-op rather than a guess.
fn restore_session_action(model: &mut Model) -> Vec<Effect> {
    let Some(journal) = model.recovery_banner.take() else {
        return Vec::new();
    };
    // Anything typed after the capsule appeared was never checkpointed. Refuse
    // rather than exceed the tab bound and silently drop either side.
    let in_flight = model.buffers.buffers.iter().filter(|b| {
        b.editor.is_modified()
            && crate::recovery::has_recovery_content(b.file_path.as_deref(), b.editor.text())
    });
    let preserved_in_flight_count = in_flight.clone().count();
    let restorable = journal.recoverable_buffer_count();
    if restorable == 0 {
        model.recovery_banner = Some(journal);
        model.sync_editor_from_active_buffer();
        return discard_recovery_action(model);
    }
    if preserved_in_flight_count > 0
        && preserved_in_flight_count + restorable > crate::buffer::MAX_EDITOR_BUFFERS
    {
        model.recovery_banner = Some(journal);
        model.error = Some(
            crate::diagnostics::Diagnostic::new(
                crate::diagnostics::DiagnosticKind::Usage,
                "restoring would exceed the 16-tab limit and lose an edit made after the crash prompt",
                "restoring a crash session",
            )
            .likely_cause("the recovered session and the current workspace together hold more than 16 edited tabs")
            .next_action("save or close the current edit, then press Ctrl+K r again"),
        );
        return Vec::new();
    }
    // Keep the previous checkpoint until the runtime successfully writes
    // the restored workspace. A refused checkpoint can then be retried.
    let preserved_in_flight: Vec<_> = in_flight.cloned().collect();
    journal.restore_into(&mut model.buffers);
    retire_error_location(
        model,
        "The editor tabs were restored. This error location belongs to the previous submission.",
    );
    // Restored tabs can reuse an ID from the workspace they replace.
    if matches!(model.running_source, Some(SubmissionSource::Editor { .. })) {
        model.running_source = None;
    }
    for mut buffer in preserved_in_flight {
        buffer.id = model.buffers.next_id;
        model.buffers.next_id = model.buffers.next_id.wrapping_add(1);
        model.buffers.buffers.push(buffer);
    }
    model.sync_editor_from_active_buffer();
    Vec::new()
}

/// Asks the runtime to discard the pending journal before closing the decision.
fn discard_recovery_action(model: &Model) -> Vec<Effect> {
    if model.recovery_banner.is_some() {
        vec![Effect::DiscardRecoveryJournal]
    } else {
        Vec::new()
    }
}

/// Lints the active buffer and opens the findings overlay.
///
/// The linter is pure and local: this reducer never connects, writes a file or
/// executes SQL. An empty editor is a no-op because a clean run there says
/// nothing useful.
fn lint_buffer_open(model: &mut Model) -> Vec<Effect> {
    if model.editor.text().trim().is_empty() {
        return refuse(model, &Action::LintBuffer);
    }
    let report = crate::lint::lint_source(None, model.editor.text());
    model.lint_findings = Some(crate::app::model::LintFindingsState::new(report.findings));
    Vec::new()
}

/// Handles input while the lint findings overlay is on screen.
fn lint_findings_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let Some(mut state) = model.lint_findings.take() else {
        return Vec::new();
    };
    match action {
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            state.move_selection(-1);
            model.lint_findings = Some(state);
            Vec::new()
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            state.move_selection(1);
            model.lint_findings = Some(state);
            Vec::new()
        }
        Action::MovePage(Direction::Up) => {
            state.move_selection(-8);
            model.lint_findings = Some(state);
            Vec::new()
        }
        Action::MovePage(Direction::Down) => {
            state.move_selection(8);
            model.lint_findings = Some(state);
            Vec::new()
        }
        Action::Activate => {
            if let Some(finding) = state.selected_finding() {
                model.editor.set_position(finding.line, finding.column);
                model.sync_active_buffer_from_editor();
            }
            Vec::new()
        }
        Action::Insert('r' | 'R') => lint_buffer_open(model),
        Action::Dismiss => Vec::new(),
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => {
            // An unhandled key keeps the overlay open, like every other
            // browser-style overlay. Closing it here would hide findings on a
            // stray keystroke and then apply that key to the editor.
            model.lint_findings = Some(state);
            Vec::new()
        }
    }
}

/// Handles input while the snippet and scratchpad library overlay is on screen.
fn snippet_library_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let Some(mut state) = model.snippet_library.take() else {
        return Vec::new();
    };
    if action == Action::Quit {
        return quit(model);
    }
    if state.pending_io.is_some() {
        model.snippet_library = Some(state);
        return Vec::new();
    }
    if let Some(review) = state.pending_remove.take() {
        let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
        let effects = match action {
            Action::Activate
                if crate::ui::widgets::overlays::snippet_removal_visible(area, &review.id) =>
            {
                let request = next_snippet_request(model);
                state.pending_io = Some(request);
                state.status_message = Some("Moving snippet to recovery".to_owned());
                vec![Effect::RemoveSnippet {
                    request,
                    id: review.id,
                    path: review.path,
                    version: review.version,
                }]
            }
            Action::Dismiss => {
                state.status_message = Some("Snippet kept".to_owned());
                Vec::new()
            }
            _ => {
                state.pending_remove = Some(review);
                Vec::new()
            }
        };
        model.snippet_library = Some(state);
        return effects;
    }

    match action {
        Action::Dismiss | Action::SnippetLibrary => {
            model.snippet_library = None;
            return Vec::new();
        }
        Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
            state.library.move_selection(-1);
            state.status_message = None;
        }
        Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
            state.library.move_selection(1);
            state.status_message = None;
        }
        Action::Insert('\t') | Action::FocusNext => {
            state.library.cycle_category();
            state.status_message = None;
        }
        Action::Activate | Action::Insert('\n') => {
            if let Some(snippet) = state.library.selected_snippet() {
                if snippet.sql.is_empty() {
                    state.status_message = Some("Snippet has no text".to_owned());
                } else {
                    edit_editor(model, |editor| editor.insert_literal(&snippet.sql));
                    model.focus = Focus::Editor;
                    return Vec::new();
                }
            }
        }
        Action::Insert('n' | 'N') => {
            if let Some(snippet) = state.library.selected_snippet() {
                if model.buffers.count() >= crate::buffer::MAX_EDITOR_BUFFERS {
                    state.status_message = Some("Close a tab to open a snippet".to_owned());
                    model.snippet_library = Some(state);
                    return Vec::new();
                }
                let sql = snippet.sql.clone();
                let title = crate::diagnostics::redact_text(&format!("{}.sql", snippet.name));
                let previous_count = model.buffers.count();
                let previous_focus = model.focus;
                let previous_buffer_id = model.buffers.active_buffer().id;
                model.sync_active_buffer_from_editor();
                model.buffers.new_buffer(Some(title), Some(sql));
                sync_editor_after_buffer_change(model, previous_buffer_id);
                model.snippet_library = None;
                model.focus = Focus::Editor;
                if model.allows_motion() {
                    if model.buffers.count() > previous_count {
                        model.motion.begin_tab_glide();
                    }
                    if model.focus != previous_focus {
                        model.motion.begin_focus_pulse();
                    }
                }
                return Vec::new();
            }
        }
        Action::Insert('a' | 'A') => {
            if model.editor.text().trim().is_empty() {
                state.status_message = Some("Active editor buffer is empty".into());
            } else {
                let request = next_snippet_request(model);
                state.pending_io = Some(request);
                state.status_message = Some("Saving editor as a new snippet".to_owned());
                model.snippet_library = Some(state);
                return vec![Effect::CaptureSnippet {
                    request,
                    sql: model.editor.text().to_owned(),
                }];
            }
        }
        Action::Insert('d' | 'D') => {
            if let Some(selected) = state.library.selected_snippet() {
                if selected.is_builtin {
                    state.status_message = Some("Cannot delete built-in snippet".into());
                } else if let Some(path) = &selected.path {
                    if let Some(version) = selected.version {
                        state.status_message = None;
                        state.pending_remove = Some(crate::app::model::PendingSnippetRemoval {
                            id: selected.id.clone(),
                            path: path.clone(),
                            version,
                        });
                    } else {
                        state.status_message =
                            Some("Could not verify the snippet. Reopen the library.".into());
                    }
                } else {
                    state.status_message = Some("This snippet has no saved file".into());
                }
            }
        }
        _ => {}
    }

    model.snippet_library = Some(state);
    Vec::new()
}

///
/// Changes the session shape, restoring before a visible split adjustment.
fn adjust_panes(model: &mut Model, action: &Action) {
    use crate::ui::layout::{LayoutMode, layout_mode, pane_geometry};
    use ratatui::layout::Rect;
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    if layout_mode(area) != LayoutMode::Full {
        model.layout_notice = Some(LayoutNotice::SinglePane);
        return;
    }
    if matches!(action, Action::ZoomPane) {
        if model.focus != Focus::Results && needs_safety_details(model) {
            model.layout_notice = Some(LayoutNotice::SafetyDetails);
            return;
        }
        model.splits.zoomed = !model.splits.zoomed;
        return;
    }
    let zoomed = std::mem::take(&mut model.splits.zoomed);
    let geometry = pane_geometry(model, area);
    let grow = matches!(action, Action::GrowPane);
    if model.focus == Focus::Objects {
        if let Some(sidebar) = geometry.objects {
            let desired = if grow {
                sidebar.width.saturating_add(2)
            } else {
                sidebar.width.saturating_sub(2)
            };
            model.splits.sidebar_cells =
                Some(desired.clamp(20, 60.min(geometry.body.width.saturating_sub(30))));
        }
    } else if let Some(editor) = geometry.editor {
        let desired = if grow {
            editor.height.saturating_add(1)
        } else {
            editor.height.saturating_sub(1)
        };
        model.splits.editor_rows = Some(desired.clamp(3, geometry.body.height.saturating_sub(3)));
    }
    let after = pane_geometry(model, area);
    if !zoomed && (after.objects, after.editor) == (geometry.objects, geometry.editor) {
        say(
            model,
            // The keys move the edge of the editor also when Results has the focus.
            match (model.focus == Focus::Objects, grow) {
                (true, true) => "the sidebar is as large as it gets",
                (true, false) => "the sidebar is as small as it gets",
                (false, true) => "the editor is as large as it gets",
                (false, false) => "the editor is as small as it gets",
            },
        );
    }
}

/// Re-clamps any explicit split positions to the current terminal geometry.
fn clamp_splits(model: &mut Model) {
    use crate::ui::layout::{LayoutMode, body_area, layout_mode};
    use ratatui::layout::Rect;
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    if layout_mode(area) != LayoutMode::Full {
        return;
    }
    let body = body_area(area);
    if let Some(cells) = model.splits.sidebar_cells {
        let max_sidebar = 60.min(body.width.saturating_sub(30)).max(20);
        model.splits.sidebar_cells = Some(cells.clamp(20, max_sidebar));
    }
    if let Some(rows) = model.splits.editor_rows {
        let max_editor = body.height.saturating_sub(3).max(3);
        model.splits.editor_rows = Some(rows.clamp(3, max_editor));
    }
}

/// Dispatches a mouse gesture through the pure hit-region table (`contracts/mouse.md`).
fn handle_mouse(
    model: &mut Model,
    kind: crate::app::message::MouseKind,
    column: u16,
    row: u16,
    modifiers: crate::app::message::MouseModifiers,
) -> Vec<Effect> {
    use crate::app::message::{MouseButton, MouseKind};
    use crate::app::model::{DOUBLE_CLICK_WINDOW, DragTarget, LastClick};
    use crate::ui::layout::{LayoutMode, layout_mode, pane_geometry};
    use crate::ui::widgets::overlays::{name_prompt_buttons, name_prompt_caret_at};
    use crate::ui::widgets::{Region, overlay_blocks_panes, pane_at, region_at};
    use ratatui::layout::{Position, Rect};

    let area = Rect::new(0, 0, model.size.0, model.size.1);

    // A drag ends on Up of any button, regardless of modifiers or position.
    if matches!(kind, MouseKind::Up(_)) {
        model.mouse.drag = None;
        return Vec::new();
    }

    // The question lies over everything. A click takes it away and reaches
    // nothing that it covers.
    if matches!(
        model.quit_question,
        QuitQuestion::Asked | QuitQuestion::Answering
    ) {
        model.mouse.drag = None;
        model.mouse.last_click = None;
        return Vec::new();
    }

    // Hover and horizontal wheel events have no verb in this feature.
    if matches!(
        kind,
        MouseKind::Moved | MouseKind::ScrollLeft | MouseKind::ScrollRight
    ) {
        return Vec::new();
    }

    // Ctrl+click and Alt-modified mouse events are deliberately unbound.
    if modifiers.control || modifiers.alt {
        if matches!(kind, MouseKind::Down(_)) {
            model.mouse.drag = None;
            model.mouse.last_click = None;
        }
        return Vec::new();
    }

    // Shift-modified events are ignored except Shift + wheel over Results.
    if modifiers.shift {
        if matches!(kind, MouseKind::ScrollDown | MouseKind::ScrollUp) {
            if pane_at(model, area, column, row) == Some(Focus::Results) && !model.plan.is_visible()
            {
                model.layout_notice = None;
                model.buffer_notice = None;
                let columns = model.visible_result().map_or_else(Vec::new, |set| {
                    model.result_grid.visible_columns(set.columns.len())
                });
                let delta = if matches!(kind, MouseKind::ScrollDown) {
                    1
                } else {
                    -1
                };
                move_result_column(model, &columns, delta);
            }
            return Vec::new();
        }
        if matches!(kind, MouseKind::Down(_)) {
            model.mouse.drag = None;
            model.mouse.last_click = None;
        }
        return Vec::new();
    }

    // Unmodified wheel scrolls the pane under the pointer three rows per notch
    // without moving keyboard focus. When the Studio Tuner is open, absorb mouse
    // interaction cleanly so panes behind it never shift or take focus.
    if model.password_prompt.is_some() {
        return Vec::new();
    }
    if model.setup.is_some() {
        return handle_setup_mouse(model, kind, column, row, area);
    }
    if let Some(prompt) = model
        .name_prompt
        .as_mut()
        .filter(|prompt| prompt.requires_usable_geometry())
    {
        if model.parameter_prompt.is_none() && kind == MouseKind::Down(MouseButton::Left) {
            let position = Position::new(column, row);
            if let Some((apply, cancel)) =
                name_prompt_buttons(prompt, &model.presentation, area, model.mouse_enabled)
            {
                if apply.contains(position) {
                    return apply_action(model, Action::Activate);
                }
                if cancel.contains(position) {
                    return apply_action(model, Action::Dismiss);
                }
            }
            if let Some(offset) = name_prompt_caret_at(
                prompt,
                &model.presentation,
                area,
                model.mouse_enabled,
                position,
            ) {
                prompt.place_field_caret(offset);
            }
        }
        return Vec::new();
    }
    if matches!(kind, MouseKind::ScrollDown | MouseKind::ScrollUp) {
        let direction = if kind == MouseKind::ScrollDown {
            Direction::Down
        } else {
            Direction::Up
        };
        let list_wheel_delta = |visible: usize| {
            let step = isize::try_from(visible.min(3)).unwrap_or(3);
            if direction == Direction::Down {
                step
            } else {
                -step
            }
        };
        if let Some(palette) = model
            .palette
            .as_ref()
            .filter(|palette| palette.purpose == Purpose::RemovePsql)
        {
            model.mouse.last_click = None;
            let review =
                crate::ui::widgets::palette::palette_box(palette, &model.presentation, area);
            if column >= review.x
                && column < review.right()
                && row >= review.y
                && row < review.bottom()
            {
                return apply_action(model, Action::Move(direction));
            }
            return Vec::new();
        }
        if model.palette.is_some() {
            model.mouse.last_click = None;
            if matches!(
                region_at(model, area, column, row),
                Some(Region::OverlayItem { .. })
            ) && let Some(palette) = model.palette.as_mut()
                && !palette.purpose.is_saved_file_review()
            {
                let visible =
                    crate::ui::widgets::palette::visible_rows(palette, &model.presentation, area);
                palette.preserve_window(visible);
                palette.move_selection(list_wheel_delta(visible));
            }
            return Vec::new();
        }
        if let Some(menu) = model.completion.menu.as_ref()
            && let Some(
                Region::CompletionCandidate { first_visible, .. }
                | Region::CompletionChrome { first_visible },
            ) = region_at(model, area, column, row)
        {
            let visible = crate::ui::widgets::editor::completion_visible_rows(model, menu).len();
            model.mouse.last_click = None;
            let menu = model
                .completion
                .menu
                .as_mut()
                .expect("visible completion menu");
            menu.preserve_window(first_visible);
            menu.move_selection(list_wheel_delta(visible));
            return Vec::new();
        }
        if let Some(target_pane) = pane_at(model, area, column, row) {
            model.layout_notice = None;
            model.buffer_notice = None;
            model.insert_template_notice = None;
            let saved_focus = model.focus;
            model.focus = target_pane;
            for _ in 0..3 {
                move_selection(model, direction);
            }
            model.focus = saved_focus;
        }
        return Vec::new();
    }

    if let MouseKind::Drag(button) = kind {
        if button != MouseButton::Left {
            return Vec::new();
        }
        cancel_completion_click(model);
        let Some(drag) = model.mouse.drag else {
            return Vec::new();
        };
        if overlay_blocks_panes(model) {
            model.mouse.drag = None;
            return Vec::new();
        }
        match drag {
            DragTarget::VerticalSplit {
                start_column,
                start_width,
            } => {
                if layout_mode(area) != LayoutMode::Full {
                    model.mouse.drag = None;
                    return Vec::new();
                }
                model.layout_notice = None;
                model.buffer_notice = None;
                model.splits.zoomed = false;
                let geometry = pane_geometry(model, area);
                let delta = i32::from(column) - i32::from(start_column);
                let desired = u16::try_from(i32::from(start_width).saturating_add(delta).max(0))
                    .unwrap_or(u16::MAX);
                let next_cells =
                    Some(desired.clamp(20, 60.min(geometry.body.width.saturating_sub(30))));
                if model.splits.sidebar_cells != next_cells {
                    model.editor.held_column = None;
                    model.splits.sidebar_cells = next_cells;
                }
            }
            DragTarget::HorizontalSplit {
                start_row,
                start_height,
            } => {
                if layout_mode(area) != LayoutMode::Full {
                    model.mouse.drag = None;
                    return Vec::new();
                }
                model.layout_notice = None;
                model.buffer_notice = None;
                model.splits.zoomed = false;
                let geometry = pane_geometry(model, area);
                let delta = i32::from(row) - i32::from(start_row);
                let desired = u16::try_from(i32::from(start_height).saturating_add(delta).max(0))
                    .unwrap_or(u16::MAX);
                model.splits.editor_rows =
                    Some(desired.clamp(3, geometry.body.height.saturating_sub(3)));
            }
            DragTarget::ColumnEdge {
                column: col_idx,
                start_column,
                start_width,
            } => {
                if model.plan.is_visible() {
                    model.mouse.drag = None;
                    return Vec::new();
                }
                model.layout_notice = None;
                model.buffer_notice = None;
                let delta =
                    isize::try_from(i32::from(column) - i32::from(start_column)).unwrap_or(0);
                let width = start_width.saturating_add_signed(delta).clamp(
                    crate::app::grid::MIN_COLUMN_WIDTH,
                    crate::app::grid::MAX_COLUMN_WIDTH,
                );
                model.result_grid.widths.insert(col_idx, width);
                model.result_grid.note = None;
            }
        }
        return Vec::new();
    }

    let MouseKind::Down(button) = kind else {
        return Vec::new();
    };
    model.mouse.drag = None;
    if button != MouseButton::Left {
        model.mouse.last_click = None;
        return Vec::new();
    }
    let recent = model
        .mouse
        .last_click
        .filter(|click| model.mouse.clock.saturating_sub(click.at) <= DOUBLE_CLICK_WINDOW);
    if let Some(LastClick {
        region: Region::ConfirmPsqlRemoval { target },
        ..
    }) = recent
        && target.contains(Position::new(column, row))
    {
        // A repeat click belongs to the completed review, even though its
        // confirmation row has already exposed a different pane.
        return Vec::new();
    }
    model.insert_template_notice = None;

    let region = region_at(model, area, column, row);
    let is_double_clickable = |candidate: Region| {
        matches!(
            candidate,
            Region::SidebarRow { .. }
                | Region::ResultsCell { .. }
                | Region::OverlayItem { .. }
                | Region::CompletionCandidate { .. }
        )
    };
    let is_double = region.is_some_and(|current| {
        is_double_clickable(current) && recent.is_some_and(|previous| previous.region == current)
    });
    if is_double {
        model.mouse.last_click = None;
    } else {
        model.mouse.last_click = region
            .filter(|current| {
                is_double_clickable(*current)
                    || matches!(current, Region::ConfirmPsqlRemoval { .. })
            })
            .map(|current| LastClick {
                region: current,
                at: model.mouse.clock,
            });
    }

    match region {
        Some(Region::SidebarRow { index }) => {
            model.prefix_pending = false;
            model.layout_notice = None;
            model.buffer_notice = None;
            model.completion.menu = None;
            model.result_filtering = false;
            let previous_focus = model.focus;
            model.focus = Focus::Objects;
            if model.focus != previous_focus && model.allows_motion() {
                model.motion.begin_focus_pulse();
            }
            list_window::select_object_row(model, area, index);
            if is_double {
                model.tree.filtering = false;
                return apply_action(model, Action::Activate);
            }
            Vec::new()
        }
        Some(Region::EditorTab { index }) => {
            model.prefix_pending = false;
            model.layout_notice = None;
            model.buffer_notice = None;
            model.completion.menu = None;
            model.tree.filtering = false;
            model.result_filtering = false;
            let previous_idx = model.buffers.active_idx;
            let previous_focus = model.focus;
            let previous_buffer_id = model.buffers.active_buffer().id;
            model.sync_active_buffer_from_editor();
            model.buffers.switch_to(index);
            sync_editor_after_buffer_change(model, previous_buffer_id);
            model.focus = Focus::Editor;
            if model.allows_motion() {
                if model.buffers.active_idx != previous_idx {
                    model.motion.begin_tab_glide();
                }
                if model.focus != previous_focus {
                    model.motion.begin_focus_pulse();
                }
            }
            Vec::new()
        }
        Some(Region::NewEditorTab) => apply_action(model, Action::NewEditorBuffer),
        Some(Region::EditorText {
            line,
            column: text_col,
        }) => {
            model.prefix_pending = false;
            model.layout_notice = None;
            model.buffer_notice = None;
            model.completion.menu = None;
            model.tree.filtering = false;
            model.result_filtering = false;
            let previous_focus = model.focus;
            model.focus = Focus::Editor;
            if model.focus != previous_focus && model.allows_motion() {
                model.motion.begin_focus_pulse();
            }
            list_window::select_editor_position(model, area, line, text_col);
            Vec::new()
        }
        Some(Region::ResultsCell {
            row: cell_row,
            column: cell_col,
        }) => {
            model.prefix_pending = false;
            model.layout_notice = None;
            model.buffer_notice = None;
            model.completion.menu = None;
            model.tree.filtering = false;
            let previous_focus = model.focus;
            model.focus = Focus::Results;
            if model.focus != previous_focus && model.allows_motion() {
                model.motion.begin_focus_pulse();
            }
            list_window::select_result_cell(model, area, cell_row, cell_col);
            if is_double {
                model.result_filtering = false;
                return apply_action(model, Action::ToggleInspector);
            }
            Vec::new()
        }
        Some(Region::ResultsHeaderCell { column: header_col }) => {
            model.prefix_pending = false;
            model.layout_notice = None;
            model.buffer_notice = None;
            let selected_source_row = model.selected_source_row();
            model.result_grid.toggle_sort(header_col);
            restore_selected_source_row(model, selected_source_row);
            Vec::new()
        }
        Some(Region::ColumnEdge { column: edge_col }) => {
            model.prefix_pending = false;
            let automatic = model
                .visible_result()
                .map_or(crate::app::grid::MIN_COLUMN_WIDTH, |set| {
                    crate::app::grid::automatic_column_width(set, edge_col)
                });
            let start_width = model.result_grid.width_for(edge_col, automatic);
            model.mouse.drag = Some(DragTarget::ColumnEdge {
                column: edge_col,
                start_column: column,
                start_width,
            });
            Vec::new()
        }
        Some(Region::VerticalSplit) => {
            model.prefix_pending = false;
            let geometry = pane_geometry(model, area);
            if let Some(sidebar) = geometry.objects {
                model.mouse.drag = Some(DragTarget::VerticalSplit {
                    start_column: column,
                    start_width: sidebar.width,
                });
            }
            Vec::new()
        }
        Some(Region::HorizontalSplit) => {
            model.prefix_pending = false;
            let geometry = pane_geometry(model, area);
            if let Some(editor) = geometry.editor {
                model.mouse.drag = Some(DragTarget::HorizontalSplit {
                    start_row: row,
                    start_height: editor.height,
                });
            }
            Vec::new()
        }
        Some(Region::OverlayItem { index }) => {
            model.prefix_pending = false;
            model.layout_notice = None;
            model.buffer_notice = None;
            if let Some(palette) = model.palette.as_mut() {
                let visible =
                    crate::ui::widgets::palette::visible_rows(palette, &model.presentation, area);
                palette.preserve_window(visible);
                palette.selected = index;
            }
            if is_double {
                return apply_action(model, Action::Activate);
            }
            Vec::new()
        }
        Some(Region::CompletionCandidate {
            index,
            first_visible,
        }) => {
            let Some(menu) = model.completion.menu.as_mut() else {
                return Vec::new();
            };
            menu.preserve_window(first_visible);
            menu.selected = index;
            if is_double {
                return completion_action(model, Action::Activate);
            }
            Vec::new()
        }
        Some(Region::Header | Region::Footer | Region::CompletionChrome { .. }) => Vec::new(),
        Some(Region::PaletteOpen) => apply_action(model, Action::OpenPalette),
        Some(Region::PaletteDismiss) => apply_action(model, Action::Dismiss),
        Some(Region::PaletteArguments) => apply_action(model, Action::FocusNext),
        Some(Region::ConfirmPsqlRemoval { .. }) => apply_action(model, Action::Activate),
        Some(Region::EditorGutter { .. } | Region::ResultsScrollbar) | None => {
            if let Some(pane) = pane_at(model, area, column, row) {
                model.prefix_pending = false;
                model.layout_notice = None;
                model.buffer_notice = None;
                model.completion.menu = None;
                if pane != Focus::Objects {
                    model.tree.filtering = false;
                }
                if pane != Focus::Results {
                    model.result_filtering = false;
                }
                let previous_focus = model.focus;
                model.focus = pane;
                if model.focus != previous_focus && model.allows_motion() {
                    model.motion.begin_focus_pulse();
                }
            }
            Vec::new()
        }
    }
}

/// Moves by the current renderer-owned content capacity of the focused pane.
fn page(model: &mut Model, direction: Direction) {
    let lines = crate::ui::layout::editor_page(model);
    match model.focus {
        Focus::Editor => match direction {
            Direction::Up => model.editor.move_page_up(lines),
            Direction::Down => model.editor.move_page_down(lines),
            Direction::Left | Direction::Right => {}
        },
        Focus::Results => {
            if model.plan.is_visible() && model.plan.document().is_none() {
                return;
            }
            if model.plan.document().is_some() {
                let step =
                    isize::try_from(crate::ui::layout::results_page(model)).unwrap_or(isize::MAX);
                match direction {
                    Direction::Up => model.plan.move_selection(-step),
                    Direction::Down => model.plan.move_selection(step),
                    Direction::Left | Direction::Right => {}
                }
                return;
            }
            let rows = model.displayed_rows().len();
            let step = crate::ui::layout::results_page(model);
            match direction {
                Direction::Up => model.selected_row = model.selected_row.saturating_sub(step),
                Direction::Down => {
                    model.selected_row = (model.selected_row + step).min(rows.saturating_sub(1));
                }
                Direction::Left | Direction::Right => {}
            }
        }
        Focus::Objects => {
            let step =
                isize::try_from(crate::ui::layout::objects_page(model)).unwrap_or(isize::MAX);
            match direction {
                Direction::Up => model.tree.move_selection(-step),
                Direction::Down => model.tree.move_selection(step),
                Direction::Left | Direction::Right => {}
            }
        }
    }
}

/// Opens the inspector on the selected cell, or closes it.
///
/// It opens only when there is a cell to show. An inspector over a result with
/// no rows would be a window onto nothing, and the selection can outlive the
/// result it was made in, so the cell is looked up rather than assumed.
fn toggle_inspector(model: &mut Model) {
    if refuse_unavailable_result(model) {
        return;
    }
    if model.plan.is_visible() {
        refuse(model, &Action::ToggleInspector);
        return;
    }
    if model.inspector.is_some() {
        model.inspector = None;
        return;
    }
    let exists = model.selected_source_row().is_some_and(|row| {
        model.visible_result().is_some_and(|set| {
            set.rows
                .get(row)
                .and_then(|row| row.get(model.selected_column))
                .is_some()
        })
    });
    if exists {
        model.inspector = Some(crate::app::inspect::Inspector::new());
    } else {
        refuse(model, &Action::ToggleInspector);
    }
}

/// How many lines the selected value wraps to, and how many fit at once.
fn inspected_extent(model: &Model) -> (usize, usize) {
    let (width, height) = crate::ui::layout::inspector_viewport(model.size, &model.presentation);
    let row = model.selected_source_row();
    row.and_then(|row| {
        let set = model.visible_result()?;
        let view = crate::app::inspect::CellView::build(set, row, model.selected_column, width)?;
        let structured = !view.is_null && set.structured_column(model.selected_column).is_some();
        Some((
            view.lines.len(),
            height.saturating_sub(usize::from(structured)),
        ))
    })
    .unwrap_or((0, height))
}

/// Handles input while the result filter is being typed.
///
/// The filter narrows what is shown; it never re-runs anything and never asks
/// the server for more. What it searches is what is already here, which is why
/// the count line says so.
fn result_filter_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Insert(ch) => {
            model.result_filter.push(ch);
            model.selected_row = 0;
        }
        Action::Backspace => {
            model.result_filter.pop();
            model.selected_row = 0;
        }
        Action::Move(Direction::Up) => {
            model.selected_row = model.selected_row.saturating_sub(1);
        }
        Action::Move(Direction::Down) => {
            let rows = model.displayed_rows().len();
            model.selected_row = (model.selected_row + 1).min(rows.saturating_sub(1));
        }
        // Enter keeps the filter and returns to the rows; Esc clears it.
        Action::Activate => {
            model.result_filtering = false;
        }
        Action::Dismiss => {
            model.result_filtering = false;
            model.result_filter.clear();
            model.selected_row = 0;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        // Same rule as everywhere else that takes typing: characters go to the
        // filter, and a key that already means something ends the typing, keeps
        // the filter, and does what it means.
        other => {
            model.result_filtering = false;
            return apply_action(model, other);
        }
    }
    Vec::new()
}

/// Handles input while the inspector is open.
///
/// Left and right move to the neighbouring column and keep it open, which is how
/// a wide row is read one value at a time. Up and down scroll the value. Nothing
/// else reaches the pane underneath.
fn inspector_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if let Some(effects) = structured_inspector_action(model, &action) {
        return effects;
    }
    match action {
        Action::Move(Direction::Up) => {
            if let Some(inspector) = model.inspector.as_mut() {
                inspector.scroll_up();
            }
        }
        Action::Move(Direction::Down) => {
            let (total, height) = inspected_extent(model);
            if let Some(inspector) = model.inspector.as_mut() {
                inspector.scroll_down(total, height);
            }
        }
        Action::Move(direction @ (Direction::Left | Direction::Right)) => {
            let previous = model.focus;
            model.focus = Focus::Results;
            move_selection(model, direction);
            model.focus = previous;
            // A different value starts at its beginning, not where the last one
            // happened to be scrolled to.
            if let Some(inspector) = model.inspector.as_mut() {
                inspector.reset();
            }
        }
        Action::Dismiss | Action::ToggleInspector | Action::Activate => {
            model.inspector = None;
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        Action::ToggleHelp => {
            model.help_open = !model.help_open;
            if model.help_open {
                model.help_scroll = 0;
            }
        }
        // Typing is swallowed: the editor is underneath, and a keystroke that
        // silently edits SQL the user cannot see is the worst outcome here.
        Action::Insert(_) | Action::Backspace => {}
        // Anything else is a key that already means something. It closes the
        // inspector and does that thing, so Ctrl+R still runs and the palette
        // still opens rather than the interface feeling stuck behind a modal.
        other => {
            model.inspector = None;
            return apply_action(model, other);
        }
    }
    Vec::new()
}

fn structured_inspector_action(model: &mut Model, action: &Action) -> Option<Vec<Effect>> {
    use crate::app::inspect::{Patch, structured_view};
    if !matches!(
        action,
        Action::Insert('r' | 'e')
            | Action::Move(Direction::Up | Direction::Down)
            | Action::MovePage(Direction::Up | Direction::Down)
    ) {
        return None;
    }
    let inspector = model.inspector?;
    let set = model.visible_result()?;
    let column = model.selected_column;
    let tree = structured_view(set, model.selected_source_row()?, column)?.ok()?;
    if matches!(action, Action::Insert('r')) {
        model.inspector.as_mut()?.toggle_raw();
        return Some(Vec::new());
    }
    if inspector.raw() {
        return None;
    }
    match action {
        Action::Move(direction @ (Direction::Up | Direction::Down))
        | Action::MovePage(direction @ (Direction::Up | Direction::Down)) => {
            let step = if matches!(action, Action::MovePage(_)) {
                crate::ui::layout::inspector_viewport(model.size, &model.presentation)
                    .1
                    .max(1)
            } else {
                1
            };
            let count = tree.nodes.len();
            model
                .inspector
                .as_mut()?
                .move_node(*direction == Direction::Down, step, count);
            Some(Vec::new())
        }
        Action::Insert('e') => {
            let node = inspector.scroll();
            let Some(input) = set.structured_column(column)?.edit_input(&tree, node) else {
                return Some(Vec::new());
            };
            let effects = begin_cell_update_with_patch(model, Some(Patch { node, input }));
            if !effects.is_empty() {
                model.inspector = None;
            }
            Some(effects)
        }
        _ => None,
    }
}

/// Handles input while a password is being typed.
///
/// Every key either edits the password, sends it, or abandons it. Nothing falls
/// through to another handler: a character typed here must not end up in the
/// editor, in the palette, or in a filter, where it would be visible and could
/// be run.
///
/// Named for the reconnect it asks for, not for the password. CodeQL takes a
/// call to a function with "password" in its name for a password, and followed
/// the returned effects into the hash that identifies saved query files.
fn reconnect_prompt_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let Some(prompt) = model.password_prompt.as_mut() else {
        return Vec::new();
    };
    match action {
        Action::Insert(ch) => {
            prompt.push(ch);
            Vec::new()
        }
        Action::Backspace => {
            prompt.backspace();
            Vec::new()
        }
        Action::Activate | Action::RunBuffer => {
            if prompt.is_empty() {
                // An empty password is not an answer. Saying nothing and
                // retrying would produce the same refusal and look like a bug.
                return Vec::new();
            }
            let password = prompt.take();
            model.password_prompt = None;
            let target = model
                .error
                .as_ref()
                .map_or_else(String::new, |diagnostic| diagnostic.attempted.clone());
            model.error = None;
            model.connection = ConnectionState::Connecting {
                step: ConnectingStep::ServerHandshake,
                target,
            };
            model.connecting_step = Some(ConnectingStep::ServerHandshake);
            model.running_for = None;
            vec![Effect::Reconnect {
                password: crate::app::message::TypedPassword::new(password),
            }]
        }
        Action::Dismiss | Action::Cancel => {
            // The error that opened the prompt is still there to read.
            model.password_prompt = None;
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => Vec::new(),
    }
}

/// Consumes only review navigation or refused acceptance, before the owning
/// handler can consume a candidate, accept an answer or allocate a job.
fn review_action(model: &mut Model, kind: crate::ui::review::Kind, action: &Action) -> bool {
    if !matches!(
        action,
        Action::Activate
            | Action::RunBuffer
            | Action::Move(Direction::Up | Direction::Down)
            | Action::MovePage(_)
            | Action::MoveLineStart
            | Action::MoveLineEnd
            | Action::MoveBufferStart
            | Action::MoveBufferEnd
    ) {
        return false;
    }
    let Some(view) = crate::ui::review::build(
        model,
        kind,
        &model.presentation,
        ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1),
    ) else {
        return false;
    };
    if let Some(scroll) = view.navigate(action) {
        model.review_scroll = scroll;
        return true;
    }
    !view.ready
}

/// Handles input while named parameter values are being collected.
fn parameter_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if review_action(model, crate::ui::review::Kind::Parameter, &action) {
        return Vec::new();
    }
    match action {
        Action::Insert(character) => {
            if let Some(prompt) = model.parameter_prompt.as_mut() {
                prompt.push(character);
            }
            Vec::new()
        }
        Action::Backspace => {
            if let Some(prompt) = model.parameter_prompt.as_mut() {
                prompt.backspace();
            }
            Vec::new()
        }
        Action::Activate | Action::RunBuffer => {
            let accepted = model.parameter_prompt.as_mut().map(ParameterPrompt::accept);
            match accepted {
                Some(Ok(None)) => {
                    model.review_scroll = 0;
                    Vec::new()
                }
                Some(Ok(Some(parameters))) => {
                    let prompt = model
                        .parameter_prompt
                        .take()
                        .expect("parameter prompt still exists after acceptance");
                    start_parameterized(model, prompt.sql, prompt.source, parameters)
                }
                Some(Err(error)) => {
                    model.parameter_prompt = None;
                    if model.refresh_pending {
                        model.refresh_pending = false;
                        model.refresh_notice = Some(
                            "Retained result refresh was refused before sending; nothing was retried."
                                .to_owned(),
                        );
                    }
                    model.error = Some(error.diagnostic("accepting named parameter values"));
                    clear_error_location(model);
                    Vec::new()
                }
                None => Vec::new(),
            }
        }
        Action::Dismiss | Action::Cancel => {
            model.parameter_prompt = None;
            if model.refresh_pending {
                model.refresh_pending = false;
                model.refresh_notice = None;
            }
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => Vec::new(),
    }
}

/// Handles input while a name is being typed.
fn name_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if model
        .name_prompt
        .as_ref()
        .is_some_and(crate::app::model::NamePrompt::edits_psql_argument)
    {
        return guided_commands::argument_action(model, action);
    }
    let Some(prompt) = model.name_prompt.as_mut() else {
        return Vec::new();
    };
    if prompt.edits_name_at_caret()
        && (prompt.save_request().is_some()
            || !crate::ui::layout::usable_terminal_size(model.size.0, model.size.1))
        && !matches!(action, Action::Dismiss | Action::Cancel | Action::Quit)
    {
        return Vec::new();
    }
    match action {
        Action::Insert(ch) if prompt.edits_name_at_caret() => {
            prompt.insert_field_text(ch.encode_utf8(&mut [0; 4]));
            prompt.set_name_error(None);
            Vec::new()
        }
        Action::Insert(ch) => {
            prompt.typed.push(ch);
            Vec::new()
        }
        Action::Backspace | Action::DeleteForward if prompt.edits_name_at_caret() => {
            if prompt.delete_from_field(action == Action::Backspace) {
                prompt.set_name_error(None);
            }
            Vec::new()
        }
        Action::Backspace => {
            prompt.typed.pop();
            Vec::new()
        }
        Action::Activate | Action::RunBuffer => {
            let purpose = prompt.purpose;
            if purpose == crate::app::model::NamePurpose::JumpToLine {
                let raw = prompt.typed.trim().to_owned();
                model.name_prompt = None;
                match raw.parse::<usize>() {
                    Ok(line) if line > 0 => {
                        model.editor.jump_to_line(line);
                        model.sync_active_buffer_from_editor();
                    }
                    _ => {
                        model.buffer_notice = Some(
                            "Invalid line number; enter a positive integer (1 or greater)."
                                .to_owned(),
                        );
                    }
                }
                return Vec::new();
            }
            if purpose == crate::app::model::NamePurpose::JumpToResultRow {
                let raw = prompt.typed.clone();
                model.name_prompt = None;
                let visible_rows = model.displayed_rows().len();
                match crate::app::grid::parse_row_jump(&raw, visible_rows) {
                    Ok(row_idx) => {
                        let focus_changed = model.focus != Focus::Results;
                        reveal_palette_results(model);
                        model.selected_row = row_idx;
                        model.result_grid.note = None;
                        model.buffer_notice = None;
                        if focus_changed && model.allows_motion() {
                            model.motion.begin_focus_pulse();
                        }
                    }
                    Err(message) => {
                        model.result_grid.note = Some(message.clone());
                        model.buffer_notice = Some(message);
                    }
                }
                return Vec::new();
            }
            if matches!(
                purpose,
                crate::app::model::NamePurpose::MaintenanceTarget { .. }
            ) {
                return submit_maintenance_target(model);
            }
            if purpose == crate::app::model::NamePurpose::NotifyChannel {
                let channel = prompt.typed.trim().to_owned();
                if !channel.is_empty() {
                    model.name_prompt = None;
                    if let Some(ops) = &mut model.maintenance_ops {
                        ops.channel_input = channel;
                        ops.status_message = None;
                    }
                }
                return Vec::new();
            }
            if purpose == crate::app::model::NamePurpose::ImportFile {
                return submit_import_file(model);
            }
            let name = prompt.typed.trim().to_owned();
            if let crate::app::model::NamePurpose::SaveQuery { source, .. } = purpose {
                return saved_queries::submit_save(model, name, source);
            }
            if name.is_empty()
                && !matches!(
                    purpose,
                    crate::app::model::NamePurpose::SetSessionTimezone
                        | crate::app::model::NamePurpose::SetApplicationName
                        | crate::app::model::NamePurpose::SetSessionRole
                        | crate::app::model::NamePurpose::SetWorkMem
                        | crate::app::model::NamePurpose::SetPlannerGuc(_)
                )
            {
                return Vec::new();
            }
            if purpose == crate::app::model::NamePurpose::RenameBuffer
                && crate::buffer::sanitize_buffer_title(&name).is_none()
            {
                return Vec::new();
            }
            let export_format = prompt.export_format;
            model.name_prompt = None;
            match purpose {
                crate::app::model::NamePurpose::ExportRows => {
                    if refuse_unavailable_result(model) {
                        return Vec::new();
                    }
                    let Some(format) = export_format else {
                        return Vec::new();
                    };
                    vec![Effect::ExportRows { path: name, format }]
                }
                crate::app::model::NamePurpose::RenameBuffer => {
                    if model.buffers.rename_active(&name) && model.allows_motion() {
                        model.motion.begin_tab_glide();
                    }
                    Vec::new()
                }
                crate::app::model::NamePurpose::SetSearchPath => {
                    if let Some(reason) = session_setting_guard(model, "search_path") {
                        model.buffer_notice = Some(reason);
                        return Vec::new();
                    }
                    match crate::connection::parse_search_path(&name) {
                        Ok(schemas) => vec![Effect::SetSearchPath {
                            generation: model.connection_generation,
                            schemas,
                        }],
                        Err(message) => {
                            model.buffer_notice = Some(format!("Invalid search_path: {message}."));
                            Vec::new()
                        }
                    }
                }
                crate::app::model::NamePurpose::SetSessionTimeout(kind) => {
                    if let Some(reason) = session_setting_guard(model, kind.setting_name()) {
                        model.buffer_notice = Some(reason);
                        return Vec::new();
                    }
                    match crate::connection::parse_timeout_duration(&name) {
                        Ok(duration) => vec![Effect::SetSessionTimeout {
                            generation: model.connection_generation,
                            kind,
                            duration,
                        }],
                        Err(message) => {
                            model.buffer_notice = Some(format!("Invalid timeout: {message}."));
                            Vec::new()
                        }
                    }
                }
                crate::app::model::NamePurpose::SetSessionTimezone => {
                    if let Some(reason) = session_setting_guard(model, "session TimeZone") {
                        model.buffer_notice = Some(reason);
                        return Vec::new();
                    }
                    match crate::connection::parse_timezone_input(&name) {
                        Ok(timezone) => vec![Effect::SetSessionTimezone {
                            generation: model.connection_generation,
                            timezone,
                        }],
                        Err(message) => {
                            model.buffer_notice = Some(format!("Invalid TimeZone: {message}."));
                            Vec::new()
                        }
                    }
                }
                crate::app::model::NamePurpose::SetApplicationName => {
                    if let Some(reason) = session_setting_guard(model, "session application_name") {
                        model.buffer_notice = Some(reason);
                        return Vec::new();
                    }
                    match crate::connection::validate_application_name_input(&name) {
                        Ok(valid) => vec![Effect::SetApplicationName {
                            generation: model.connection_generation,
                            name: valid,
                        }],
                        Err(message) => {
                            model.buffer_notice =
                                Some(format!("Invalid application_name: {message}."));
                            Vec::new()
                        }
                    }
                }
                crate::app::model::NamePurpose::SetSessionRole => {
                    if let Some(reason) = session_setting_guard(model, "session ROLE") {
                        model.buffer_notice = Some(reason);
                        return Vec::new();
                    }
                    match crate::connection::parse_role_name_input(&name) {
                        Ok(role) => vec![Effect::SetSessionRole {
                            generation: model.connection_generation,
                            role,
                        }],
                        Err(message) => {
                            model.buffer_notice = Some(format!("Invalid ROLE: {message}."));
                            Vec::new()
                        }
                    }
                }
                crate::app::model::NamePurpose::SetWorkMem => {
                    if let Some(reason) = session_setting_guard(model, "session work_mem") {
                        model.buffer_notice = Some(reason);
                        return Vec::new();
                    }
                    match crate::connection::parse_work_mem_input(&name) {
                        Ok(work_mem) => vec![Effect::SetWorkMem {
                            generation: model.connection_generation,
                            work_mem,
                        }],
                        Err(message) => {
                            model.buffer_notice = Some(format!("Invalid work_mem: {message}."));
                            Vec::new()
                        }
                    }
                }
                crate::app::model::NamePurpose::SetPlannerGuc(kind) => {
                    if let Some(reason) =
                        session_setting_guard(model, &format!("session {}", kind.guc_name()))
                    {
                        model.buffer_notice = Some(reason);
                        return Vec::new();
                    }
                    match kind.parse_input(&name) {
                        Ok(value) => vec![Effect::SetPlannerGuc {
                            generation: model.connection_generation,
                            kind,
                            value,
                        }],
                        Err(message) => {
                            model.buffer_notice = Some(message);
                            Vec::new()
                        }
                    }
                }
                crate::app::model::NamePurpose::CreateSavepoint
                | crate::app::model::NamePurpose::RollbackToSavepoint
                | crate::app::model::NamePurpose::ReleaseSavepoint => {
                    submit_savepoint_prompt(model, purpose, &name)
                }
                crate::app::model::NamePurpose::JumpToLine
                | crate::app::model::NamePurpose::JumpToResultRow
                | crate::app::model::NamePurpose::SaveQuery { .. }
                | crate::app::model::NamePurpose::MaintenanceTarget { .. }
                | crate::app::model::NamePurpose::ImportFile
                | crate::app::model::NamePurpose::NotifyChannel
                | crate::app::model::NamePurpose::EditPsqlArguments { .. } => Vec::new(),
            }
        }
        Action::Dismiss | Action::Cancel => {
            model.name_prompt = None;
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ if prompt.edits_name_at_caret() => {
            prompt.move_field_caret(&action);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

/// Handles input while a run is waiting to be confirmed.
fn confirmation_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if review_action(model, crate::ui::review::Kind::Production, &action) {
        return Vec::new();
    }
    let Some(pending) = model.pending_run.as_mut() else {
        return Vec::new();
    };
    match action {
        Action::Insert(ch) => {
            pending.typed.push(ch);
            Vec::new()
        }
        Action::Backspace => {
            pending.typed.pop();
            Vec::new()
        }
        Action::Activate | Action::RunBuffer => {
            if !pending.is_satisfied() {
                // Nothing happens until the word is typed. Saying so is the
                // prompt's job; silently refusing would be worse than a modal.
                return Vec::new();
            }
            let sql = pending.sql.clone();
            let source = pending.source;
            let is_tx_commit = model.pending_tx_commit;
            let is_read_only_disable = model.pending_read_only_disable;
            model.pending_tx_commit = false;
            model.pending_read_only_disable = false;
            model.pending_run = None;
            if is_tx_commit {
                return dispatch_tx_control(model, crate::query::tx::TxOperation::Commit);
            }
            if is_read_only_disable {
                if let Some(reason) = session_setting_guard(model, "session read-only mode") {
                    model.buffer_notice = Some(reason);
                    return Vec::new();
                }
                return vec![Effect::SetSessionReadOnly {
                    generation: model.connection_generation,
                    read_only: false,
                }];
            }
            start(model, sql, source)
        }
        Action::Dismiss | Action::Cancel => {
            model.pending_tx_commit = false;
            model.pending_read_only_disable = false;
            model.pending_run = None;
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => Vec::new(),
    }
}

/// Handles the explicit confirmation required before EXPLAIN ANALYZE can be
/// sent. A plain Enter is enough for read-looking statements; destructive
/// impact still requires the database name, just as an ordinary run does.
fn plan_confirmation_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if review_action(model, crate::ui::review::Kind::Analyze, &action) {
        return Vec::new();
    }
    let Some(pending) = model.pending_plan.as_mut() else {
        return Vec::new();
    };
    match action {
        Action::Insert(ch) => {
            pending.typed.push(ch);
            Vec::new()
        }
        Action::Backspace => {
            pending.typed.pop();
            Vec::new()
        }
        Action::Activate | Action::RunBuffer => {
            if !pending.is_satisfied() {
                return Vec::new();
            }
            let sql = pending.sql.clone();
            let impact = pending.impact;
            model.pending_plan = None;
            start_plan(model, sql, true, impact)
        }
        Action::Dismiss | Action::Cancel => {
            model.pending_plan = None;
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => Vec::new(),
    }
}

/// Handles input while a result value is waiting for explicit copy approval.
///
/// Typing is swallowed, review navigation stays local, and acceptance rechecks
/// the retained result before a payload exists.
fn copy_confirmation_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if review_action(model, crate::ui::review::Kind::Copy, &action) {
        return Vec::new();
    }
    let Some(candidate) = model.pending_copy.take() else {
        return Vec::new();
    };
    match action {
        Action::Activate | Action::RunBuffer => {
            let Some(value) = copy_payload_for_candidate(model, candidate) else {
                model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Stale);
                return Vec::new();
            };
            model.clipboard_notice = None;
            vec![Effect::CopyValue { payload: value }]
        }
        Action::Dismiss | Action::Cancel => {
            // There is no "copied" state to undo: nothing was written before
            // this point, and the retained result and selection stay intact.
            model.clipboard_notice = None;
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => {
            // A copy prompt owns the keyboard until it is confirmed or
            // dismissed, so an editor action cannot leak through underneath.
            model.pending_copy = Some(candidate);
            Vec::new()
        }
    }
}

/// A local refusal keeps PostgreSQL outcome and diagnostic priority untouched.
fn refuse_unavailable_result(model: &mut Model) -> bool {
    if !model
        .visible_result()
        .is_some_and(|set| !set.is_available())
    {
        return false;
    }
    model.result_grid.note = Some(format!(
        "{}. {}",
        crate::query::result::RETAINED_DATA_UNAVAILABLE,
        crate::query::result::RETAINED_DATA_GUIDANCE
    ));
    say_unseen(model, model.result_grid.note.clone());
    true
}

/// Says a result notice in the footer when the Results pane does not draw it.
fn say_unseen(model: &mut Model, notice: Option<String>) {
    if let Some(notice) = notice
        && !crate::ui::widgets::results::shows_notice(model, &notice)
    {
        say(model, &notice);
    }
}

/// Starts a copy, and says in the footer what its own notice cannot show.
fn answer_copy(model: &mut Model, copy: fn(&mut Model) -> Vec<Effect>) -> Vec<Effect> {
    let effects = copy(model);
    say_unseen_copy_notice(model);
    effects
}

/// Says a copy notice in the footer when its own place above the grid does not show it.
///
/// Copying reads the retained value, so an error or a failed transaction over the grid
/// hides the notice without being the reason for it.
fn say_unseen_copy_notice(model: &mut Model) {
    let Some(notice) = &model.clipboard_notice else {
        return;
    };
    let hidden = crate::app::discovery::hides_result_grid(model);
    let busy = model.phase.is_busy();
    let message = notice.message();
    if !busy && crate::ui::widgets::results::shows_notice(model, &message) {
        return;
    }
    let unavailable = matches!(notice, crate::app::model::ClipboardNotice::Unavailable);
    let reason = if !unavailable {
        None
    } else if busy {
        Some("wait for the current query")
    } else if model.plan.is_visible() || model.visible_result().is_none() {
        hidden
    } else {
        None
    };
    say(model, reason.unwrap_or(&message));
}

/// Opens a value-free copy confirmation for the selected retained cell.
fn begin_copy(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }

    let Some(result_job) = model.last_execution.as_ref().map(|execution| execution.job) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let Some(source_row) = model.selected_source_row() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let selected = model.visible_result().and_then(|set| {
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let cell = set.rows.get(source_row)?.get(model.selected_column)?;
        Some((
            cell.is_null(),
            cell.raw().map(|value| (value.len(), value.chars().count())),
        ))
    });
    let Some((is_null, counts)) = selected else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    if is_null {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Null);
        return Vec::new();
    }
    if !model.clipboard_osc52 {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Disabled);
        return Vec::new();
    }
    let Some((bytes, characters)) = counts else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Null);
        return Vec::new();
    };
    if bytes > crate::clipboard::MAX_OSC52_BYTES {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::TooLarge { bytes });
        return Vec::new();
    }

    model.clipboard_notice = None;
    model.review_scroll = 0;
    model.pending_copy_kind = crate::app::model::CopyKind::Cell;
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job,
        source_row,
        column: model.selected_column,
        bytes,
        characters,
    });
    Vec::new()
}

/// Opens the session `search_path` prompt, prefilled from a selected schema node
/// in Objects when applicable or the current `SessionInfo::search_path`.
fn begin_set_search_path(model: &mut Model) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "search_path") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    let current = model
        .connection
        .info()
        .map_or_else(String::new, |info| info.search_path.clone());
    let selected_schema = (model.focus == Focus::Objects)
        .then(|| {
            model
                .tree
                .selected_row()
                .and_then(|row| model.tree.node(&row.path))
                .and_then(|node| match &node.kind {
                    crate::app::tree::NodeKind::Schema(summary) => {
                        if summary.name.chars().any(|ch| {
                            ch.is_whitespace() || ch.is_ascii_uppercase() || ch == ',' || ch == '"'
                        }) {
                            Some(crate::query::quote_identifier(&summary.name))
                        } else {
                            Some(summary.name.clone())
                        }
                    }
                    _ => None,
                })
        })
        .flatten();
    let suggestion = selected_schema.unwrap_or_else(|| current.clone());
    model.name_prompt = Some(crate::app::model::NamePrompt::for_search_path(
        suggestion, &current,
    ));
    Vec::new()
}

/// Opens a value-free copy confirmation for retained result data (JSON, CSV, or Markdown).
fn begin_copy_retained(model: &mut Model, kind: crate::app::model::CopyKind) -> Vec<Effect> {
    let effects = open_retained_copy(model, kind);
    say_unseen_copy_notice(model);
    effects
}

/// Opens the copy question for retained rows, or leaves the notice that says why not.
fn open_retained_copy(model: &mut Model, kind: crate::app::model::CopyKind) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    let Some(result_job) = model.last_execution.as_ref().map(|execution| execution.job) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let is_table = matches!(
        kind,
        crate::app::model::CopyKind::TableMarkdown
            | crate::app::model::CopyKind::TableCsv
            | crate::app::model::CopyKind::TableJson
            | crate::app::model::CopyKind::TableTsv
            | crate::app::model::CopyKind::TableNdjson
            | crate::app::model::CopyKind::TableInsertSql
            | crate::app::model::CopyKind::TableValuesCte
            | crate::app::model::CopyKind::TableYaml
            | crate::app::model::CopyKind::TableColumnarJson
            | crate::app::model::CopyKind::TableHtml
            | crate::app::model::CopyKind::TableSqlValues
            | crate::app::model::CopyKind::TableToml
            | crate::app::model::CopyKind::TableXml
            | crate::app::model::CopyKind::TableAscii
            | crate::app::model::CopyKind::TablePsql
            | crate::app::model::CopyKind::TablePsqlExpanded
            | crate::app::model::CopyKind::TableCopyStdin
            | crate::app::model::CopyKind::TableUpsertSql
            | crate::app::model::CopyKind::TableTypedValuesCte
            | crate::app::model::CopyKind::TableCreateTableSql
    );
    let source_row = if kind == crate::app::model::CopyKind::ColumnStats {
        let count = model.displayed_rows().len();
        if count == 0 {
            model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
            return Vec::new();
        }
        count
    } else if is_table {
        let Some(first) = model.displayed_rows().first().copied() else {
            model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
            return Vec::new();
        };
        model.selected_source_row().unwrap_or(first)
    } else {
        let Some(row_idx) = model.selected_source_row() else {
            model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
            return Vec::new();
        };
        row_idx
    };
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model
            .visible_result()
            .filter(|set| set.is_available())
            .is_none()
    {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }
    if !model.clipboard_osc52 {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Disabled);
        return Vec::new();
    }

    let Some(set) = model.visible_result().filter(|set| set.is_available()) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let built = build_retained_copy_text(model, kind, set, source_row);
    let text = match built {
        Ok(text) => text,
        Err(CopyBuildError::Unavailable) => {
            model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
            return Vec::new();
        }
        Err(CopyBuildError::Refused(reason)) => {
            model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Refused { reason });
            return Vec::new();
        }
        Err(CopyBuildError::OverLimit) => {
            model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
            return Vec::new();
        }
    };

    let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(text) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    let bytes = payload.len();
    let characters = payload.characters();
    drop(payload);

    model.clipboard_notice = None;
    model.review_scroll = 0;
    model.pending_copy_kind = kind;
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job,
        source_row,
        column: model.selected_column,
        bytes,
        characters,
    });
    Vec::new()
}

enum CopyBuildError {
    Unavailable,
    Refused(String),
    OverLimit,
}

fn project_visible_table(
    model: &Model,
    set: &crate::query::ResultSet,
) -> Option<(Vec<String>, Vec<Vec<crate::query::value::Cell>>, usize)> {
    let visible_cols = model.result_grid.visible_columns(set.columns.len());
    let displayed = model.displayed_rows();
    if visible_cols.is_empty() || displayed.is_empty() {
        return None;
    }
    let cols: Vec<String> = visible_cols
        .iter()
        .filter_map(|&idx| set.columns.get(idx).cloned())
        .collect();
    if cols.is_empty() {
        return None;
    }
    let total_visible = displayed.len();
    let projected_rows: Vec<Vec<crate::query::value::Cell>> = displayed
        .iter()
        .take(crate::query::copy_sql::MAX_TABLE_COPY_ROWS)
        .filter_map(|&row_idx| set.rows.get(row_idx))
        .map(|row| {
            visible_cols
                .iter()
                .map(|&col_idx| {
                    row.get(col_idx)
                        .cloned()
                        .unwrap_or(crate::query::value::Cell::Null)
                })
                .collect()
        })
        .collect();
    if projected_rows.is_empty() {
        return None;
    }
    Some((cols, projected_rows, total_visible))
}

/// Why a statement that writes or matches stored values refuses rounded floats.
pub(crate) const ROUNDED_FLOAT_REASON: &str = "extra_float_digits is or was below 1, so float values are rounded text that could overwrite stored values or match another row. Reset extra_float_digits and re-run the query";

/// The server type of each visible column, by result position.
fn visible_column_types<'a>(
    model: &Model,
    set: &'a crate::query::ResultSet,
) -> Vec<Option<&'a str>> {
    model
        .result_grid
        .visible_columns(set.columns.len())
        .into_iter()
        .map(|column| set.column_type(column))
        .collect()
}

/// Reports a builder's refusal in its own words. Every builder ends a size
/// refusal by naming the limit; anything else is a reason of its own.
fn copy_refusal(reason: &'static str) -> CopyBuildError {
    if reason.ends_with("the 1 MiB limit") {
        CopyBuildError::OverLimit
    } else {
        CopyBuildError::Refused(reason.to_owned())
    }
}

fn build_retained_copy_text(
    model: &Model,
    kind: crate::app::model::CopyKind,
    set: &crate::query::ResultSet,
    source_row: usize,
) -> Result<String, CopyBuildError> {
    if set.columns.is_empty() {
        return Err(CopyBuildError::Unavailable);
    }
    if matches!(
        kind,
        crate::app::model::CopyKind::TableMarkdown
            | crate::app::model::CopyKind::TableCsv
            | crate::app::model::CopyKind::TableJson
            | crate::app::model::CopyKind::TableTsv
            | crate::app::model::CopyKind::TableNdjson
            | crate::app::model::CopyKind::TableInsertSql
            | crate::app::model::CopyKind::TableValuesCte
            | crate::app::model::CopyKind::TableYaml
            | crate::app::model::CopyKind::TableColumnarJson
            | crate::app::model::CopyKind::TableHtml
            | crate::app::model::CopyKind::TableSqlValues
            | crate::app::model::CopyKind::TableToml
            | crate::app::model::CopyKind::TableXml
            | crate::app::model::CopyKind::TableAscii
            | crate::app::model::CopyKind::TablePsql
            | crate::app::model::CopyKind::TablePsqlExpanded
            | crate::app::model::CopyKind::TableCopyStdin
            | crate::app::model::CopyKind::TableUpsertSql
            | crate::app::model::CopyKind::TableTypedValuesCte
            | crate::app::model::CopyKind::TableCreateTableSql
    ) {
        let Some((cols, projected_rows, _)) = project_visible_table(model, set) else {
            return Err(CopyBuildError::Unavailable);
        };
        let row_refs: Vec<&[crate::query::value::Cell]> =
            projected_rows.iter().map(Vec::as_slice).collect();
        let built = match kind {
            crate::app::model::CopyKind::TableMarkdown => {
                crate::query::copy_sql::build_markdown_table(
                    &cols,
                    &row_refs,
                    crate::query::copy_sql::MAX_MARKDOWN_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::TableCsv => crate::query::copy_sql::build_table_csv(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableJson => crate::query::copy_sql::build_table_json(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableTsv => crate::query::copy_sql::build_table_tsv(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableNdjson => crate::query::copy_sql::build_table_ndjson(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableInsertSql => {
                let visible = model.result_grid.visible_columns(set.columns.len());
                let (relation, names) = infer_insert_target(model, &set.columns, &visible)
                    .map_err(|refusal| CopyBuildError::Refused(refusal.to_string()))?;
                let target = relation
                    .as_ref()
                    .map(|source| (source.schema.as_deref(), source.relation.as_str()));
                crate::query::copy_sql::build_table_insert_sql(
                    target,
                    &names,
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::TableValuesCte => {
                crate::query::copy_sql::build_values_cte(
                    &cols,
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::TableYaml => crate::query::copy_sql::build_table_yaml(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableColumnarJson => {
                crate::query::copy_sql::build_table_columnar_json(
                    &cols,
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::TableHtml => crate::query::copy_sql::build_table_html(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableSqlValues => {
                crate::query::copy_sql::build_table_sql_values(
                    &cols,
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::TableToml => crate::query::copy_sql::build_table_toml(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableXml => crate::query::copy_sql::build_table_xml(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TableAscii => crate::query::copy_sql::build_table_ascii(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TablePsql => crate::query::copy_sql::build_table_psql(
                &cols,
                &row_refs,
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
            ),
            crate::app::model::CopyKind::TablePsqlExpanded => {
                crate::query::copy_sql::build_table_psql_expanded(
                    &cols,
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::TableCopyStdin => {
                let visible = model.result_grid.visible_columns(set.columns.len());
                let (relation, names) = infer_insert_target(model, &set.columns, &visible)
                    .map_err(|refusal| CopyBuildError::Refused(refusal.to_string()))?;
                let target = relation
                    .as_ref()
                    .map(|source| (source.schema.as_deref(), source.relation.as_str()));
                crate::query::copy_sql::build_table_copy_stdin(
                    target,
                    &names,
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::TableUpsertSql => {
                let visible = model.result_grid.visible_columns(set.columns.len());
                let key = visible
                    .iter()
                    .position(|&column| column == model.selected_column)
                    .ok_or(CopyBuildError::Unavailable)?;
                // An upsert writes over stored values, so rounded text is refused.
                if model.visible_floats_rounded() {
                    return Err(CopyBuildError::Refused(format!(
                        "Cannot upsert: {ROUNDED_FLOAT_REASON}"
                    )));
                }
                let (relation, names) = infer_insert_target(model, &set.columns, &visible)
                    .map_err(|refusal| CopyBuildError::Refused(refusal.to_string()))?;
                let target = relation
                    .as_ref()
                    .map(|source| (source.schema.as_deref(), source.relation.as_str()));
                return crate::query::copy_sql::build_table_upsert_sql(
                    target,
                    &names,
                    &row_refs,
                    key,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
                .map(|(text, _, _)| text)
                .map_err(copy_refusal);
            }
            crate::app::model::CopyKind::TableTypedValuesCte => {
                return crate::query::copy_sql::build_typed_values_cte(
                    &cols,
                    &visible_column_types(model, set),
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
                .map(|(text, _, _)| text)
                .map_err(copy_refusal);
            }
            crate::app::model::CopyKind::TableCreateTableSql => {
                let visible = model.result_grid.visible_columns(set.columns.len());
                // A new table may take result labels as its column names, but it
                // must not then claim to be the source table.
                let (relation, names) = infer_insert_target(model, &set.columns, &visible)
                    .unwrap_or_else(|_| (None, cols.clone()));
                let target = relation
                    .as_ref()
                    .map(|source| (source.schema.as_deref(), source.relation.as_str()));
                return crate::query::copy_sql::build_result_create_table_sql(
                    target,
                    &names,
                    &visible_column_types(model, set),
                )
                .map_err(copy_refusal);
            }
            _ => unreachable!("table copy kind checked above"),
        };
        return built.map(|(text, _, _)| text).map_err(copy_refusal);
    }
    if matches!(
        kind,
        crate::app::model::CopyKind::ColumnValues
            | crate::app::model::CopyKind::ColumnDistinctValues
            | crate::app::model::CopyKind::ColumnInList
            | crate::app::model::CopyKind::ColumnJsonArray
            | crate::app::model::CopyKind::ColumnSqlLiterals
            | crate::app::model::CopyKind::ColumnMarkdownList
    ) {
        let col = model.selected_column;
        if col >= set.columns.len()
            || !model
                .result_grid
                .visible_columns(set.columns.len())
                .contains(&col)
        {
            return Err(CopyBuildError::Unavailable);
        }
        let displayed = model.displayed_rows();
        if displayed.is_empty() {
            return Err(CopyBuildError::Unavailable);
        }
        let cells: Vec<&crate::query::value::Cell> = displayed
            .iter()
            .filter_map(|&row_idx| set.rows.get(row_idx).and_then(|row| row.get(col)))
            .collect();
        let built = match kind {
            crate::app::model::CopyKind::ColumnValues => {
                crate::query::copy_sql::build_column_values(
                    &cells,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::ColumnDistinctValues => {
                crate::query::copy_sql::build_column_distinct_values(
                    &cells,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::ColumnJsonArray => {
                crate::query::copy_sql::build_column_json_array(
                    &cells,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::ColumnSqlLiterals => {
                crate::query::copy_sql::build_column_sql_literals(
                    &cells,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            crate::app::model::CopyKind::ColumnMarkdownList => {
                crate::query::copy_sql::build_column_markdown_list(
                    &cells,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                )
            }
            _ => {
                let col_name = set.columns.get(col).map_or("", String::as_str);
                crate::query::copy_sql::build_in_list(
                    col_name,
                    &cells,
                    crate::query::copy_sql::DEFAULT_IN_LIST_MAX_VALUES,
                )
            }
        };
        return built.map(|(text, _, _)| text).map_err(copy_refusal);
    }
    if kind == crate::app::model::CopyKind::ColumnStats {
        let col = model.selected_column;
        if col >= set.columns.len()
            || !model
                .result_grid
                .visible_columns(set.columns.len())
                .contains(&col)
        {
            return Err(CopyBuildError::Unavailable);
        }
        let displayed = model.displayed_rows();
        if displayed.is_empty() {
            return Err(CopyBuildError::Unavailable);
        }
        let stats = crate::app::grid::ColumnQuickStats::compute(set, &displayed, col);
        let col_name = set.columns.get(col).map_or("", String::as_str);
        let filtered = !model.result_filter.trim().is_empty();
        return stats
            .render_summary(col_name, set.rows.len(), filtered)
            .map_err(copy_refusal);
    }

    let row = set
        .rows
        .get(source_row)
        .ok_or(CopyBuildError::Unavailable)?;
    let result = match kind {
        crate::app::model::CopyKind::RowJson => {
            crate::query::copy_sql::build_row_json(&set.columns, row)
        }
        crate::app::model::CopyKind::RowCsv => {
            crate::query::copy_sql::build_row_csv(&set.columns, row)
        }
        crate::app::model::CopyKind::RowTsv
        | crate::app::model::CopyKind::RowYaml
        | crate::app::model::CopyKind::RowHtml
        | crate::app::model::CopyKind::RowToml
        | crate::app::model::CopyKind::RowXml
        | crate::app::model::CopyKind::RowSqlValues
        | crate::app::model::CopyKind::RowAscii
        | crate::app::model::CopyKind::RowPsqlExpanded
        | crate::app::model::CopyKind::RowCopyStdin => {
            let visible = model.result_grid.visible_columns(set.columns.len());
            if visible.is_empty() {
                return Err(CopyBuildError::Unavailable);
            }
            let cols: Vec<String> = visible
                .iter()
                .filter_map(|&idx| set.columns.get(idx).cloned())
                .collect();
            let cells: Vec<crate::query::value::Cell> = visible
                .iter()
                .map(|&idx| {
                    row.get(idx)
                        .cloned()
                        .unwrap_or(crate::query::value::Cell::Null)
                })
                .collect();
            if kind == crate::app::model::CopyKind::RowYaml {
                crate::query::copy_sql::build_row_yaml(&cols, &cells)
            } else if kind == crate::app::model::CopyKind::RowHtml {
                crate::query::copy_sql::build_row_html(&cols, &cells)
            } else if kind == crate::app::model::CopyKind::RowToml {
                crate::query::copy_sql::build_row_toml(&cols, &cells)
            } else if kind == crate::app::model::CopyKind::RowXml {
                crate::query::copy_sql::build_row_xml(&cols, &cells)
            } else if kind == crate::app::model::CopyKind::RowSqlValues {
                crate::query::copy_sql::build_row_sql_values(&cols, &cells)
            } else if kind == crate::app::model::CopyKind::RowAscii {
                crate::query::copy_sql::build_row_ascii(&cols, &cells)
            } else if kind == crate::app::model::CopyKind::RowPsqlExpanded {
                crate::query::copy_sql::build_row_psql_expanded(&cols, &cells)
            } else if kind == crate::app::model::CopyKind::RowCopyStdin {
                let (relation, names) = infer_insert_target(model, &set.columns, &visible)
                    .map_err(|refusal| CopyBuildError::Refused(refusal.to_string()))?;
                let target = relation
                    .as_ref()
                    .map(|source| (source.schema.as_deref(), source.relation.as_str()));
                crate::query::copy_sql::build_row_copy_stdin(target, &names, &cells)
            } else {
                crate::query::copy_sql::build_row_tsv(&cols, &cells)
            }
        }
        crate::app::model::CopyKind::RowMarkdown => {
            crate::query::copy_sql::build_markdown_table(&set.columns, &[row.as_slice()], 1)
                .map(|(md, _, _)| md)
        }
        crate::app::model::CopyKind::Cell
        | crate::app::model::CopyKind::TableMarkdown
        | crate::app::model::CopyKind::TableCsv
        | crate::app::model::CopyKind::TableJson
        | crate::app::model::CopyKind::TableTsv
        | crate::app::model::CopyKind::TableNdjson
        | crate::app::model::CopyKind::TableInsertSql
        | crate::app::model::CopyKind::TableValuesCte
        | crate::app::model::CopyKind::TableYaml
        | crate::app::model::CopyKind::TableColumnarJson
        | crate::app::model::CopyKind::TableHtml
        | crate::app::model::CopyKind::TableSqlValues
        | crate::app::model::CopyKind::TableToml
        | crate::app::model::CopyKind::TableXml
        | crate::app::model::CopyKind::TableAscii
        | crate::app::model::CopyKind::TablePsql
        | crate::app::model::CopyKind::TablePsqlExpanded
        | crate::app::model::CopyKind::TableCopyStdin
        | crate::app::model::CopyKind::TableUpsertSql
        | crate::app::model::CopyKind::TableTypedValuesCte
        | crate::app::model::CopyKind::TableCreateTableSql
        | crate::app::model::CopyKind::ColumnValues
        | crate::app::model::CopyKind::ColumnDistinctValues
        | crate::app::model::CopyKind::ColumnInList
        | crate::app::model::CopyKind::ColumnJsonArray
        | crate::app::model::CopyKind::ColumnSqlLiterals
        | crate::app::model::CopyKind::ColumnMarkdownList
        | crate::app::model::CopyKind::ColumnStats
        | crate::app::model::CopyKind::StatementSql
        | crate::app::model::CopyKind::ObjectQualifiedName
        | crate::app::model::CopyKind::PlanSummary
        | crate::app::model::CopyKind::PlanNode
        | crate::app::model::CopyKind::PlanMarkdown
        | crate::app::model::CopyKind::PlanJson
        | crate::app::model::CopyKind::PlanCsv
        | crate::app::model::CopyKind::PlanTsv
        | crate::app::model::CopyKind::PlanYaml
        | crate::app::model::CopyKind::PlanNdjson
        | crate::app::model::CopyKind::PlanMermaid
        | crate::app::model::CopyKind::PlanDot
        | crate::app::model::CopyKind::PlanToml
        | crate::app::model::CopyKind::PlanXml
        | crate::app::model::CopyKind::PlanHtml
        | crate::app::model::CopyKind::PlanAscii
        | crate::app::model::CopyKind::PlanTree => {
            unreachable!("handled before row serializer")
        }
    };
    result.map_err(copy_refusal)
}

/// Applies a structured equality/null filter in Results matching the selected
/// retained cell without executing any SQL.
fn filter_by_selected_cell(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results on a retained cell to filter by cell.".to_owned());
        return Vec::new();
    }
    let Some(source_row) = model.selected_source_row() else {
        model.buffer_notice = Some("Select a retained result cell to filter by cell.".to_owned());
        return Vec::new();
    };
    let expr = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let col_name = set.columns.get(model.selected_column)?;
        let cell = set.rows.get(source_row)?.get(model.selected_column)?;
        Some(crate::app::result_filter::build_cell_filter_expression(
            col_name, cell,
        ))
    });
    let Some(expr) = expr else {
        model.buffer_notice = Some("Select a retained result cell to filter by cell.".to_owned());
        return Vec::new();
    };
    model.result_filter = expr.clone();
    model.result_filtering = false;
    model.selected_row = 0;
    model.buffer_notice = Some(format!(
        "Filtered Results to {}.",
        crate::query::value::sanitize_for_display(&expr)
    ));
    Vec::new()
}

fn apply_composed_result_filter(model: &mut Model, term: &str) {
    match crate::app::result_filter::append_filter_term(&model.result_filter, term) {
        Ok(next) => {
            model.result_filter = next;
            model.result_filtering = false;
            model.selected_row = 0;
            model.buffer_notice = Some(format!(
                "Updated Results filter with {}.",
                crate::query::value::sanitize_for_display(term)
            ));
        }
        Err(reason) => {
            model.buffer_notice = Some(format!("Could not append filter: {reason}."));
        }
    }
}

fn exclude_by_selected_cell(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results on a retained cell to exclude by cell.".to_owned());
        return Vec::new();
    }
    let Some(source_row) = model.selected_source_row() else {
        model.buffer_notice = Some("Select a retained result cell to exclude by cell.".to_owned());
        return Vec::new();
    };
    let expr = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let col_name = set.columns.get(model.selected_column)?;
        let cell = set.rows.get(source_row)?.get(model.selected_column)?;
        Some(crate::app::result_filter::build_cell_exclude_expression(
            col_name, cell,
        ))
    });
    let Some(expr) = expr else {
        model.buffer_notice = Some("Select a retained result cell to exclude by cell.".to_owned());
        return Vec::new();
    };
    apply_composed_result_filter(model, &expr);
    Vec::new()
}

fn filter_selected_column_null(model: &mut Model, is_null: bool) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice = Some(
            "Focus Results on a retained column to filter NULL or NOT NULL values.".to_owned(),
        );
        return Vec::new();
    }
    let expr = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let col_name = set.columns.get(model.selected_column)?;
        Some(crate::app::result_filter::build_column_null_expression(
            col_name, is_null,
        ))
    });
    let Some(expr) = expr else {
        model.buffer_notice =
            Some("Select a visible column to filter NULL or NOT NULL values.".to_owned());
        return Vec::new();
    };
    apply_composed_result_filter(model, &expr);
    Vec::new()
}

fn clear_result_filter(model: &mut Model) -> Vec<Effect> {
    if model.plan.is_visible() {
        return Vec::new();
    }
    if model.focus != Focus::Results || model.phase.is_busy() {
        model.buffer_notice = Some("Focus Results to clear the active filter.".to_owned());
        return Vec::new();
    }
    if model.result_filter.is_empty() {
        model.buffer_notice = Some("No Results filter is active.".to_owned());
        return Vec::new();
    }
    let selected_source_row = model.selected_source_row();
    model.result_filter.clear();
    model.result_filtering = false;
    restore_selected_source_row(model, selected_source_row);
    model.buffer_notice = Some("Cleared Results filter.".to_owned());
    Vec::new()
}

/// The target and column list of a generated `INSERT` or `COPY ... FROM STDIN`
/// over the requested result positions. Without one identifiable source relation
/// there is no target, and the result labels sit beside the placeholder.
fn infer_insert_target(
    model: &Model,
    columns: &[String],
    positions: &[usize],
) -> Result<(Option<crate::query::RelationReference>, Vec<String>), crate::query::InsertColumnRefusal>
{
    let target = match model.last_sql.as_deref() {
        Some(sql) => crate::query::map_insert_columns(sql, columns, positions)?,
        None => None,
    };
    Ok(match target {
        Some(target) => (Some(target.relation), target.columns),
        None => (
            None,
            positions
                .iter()
                .filter_map(|&idx| columns.get(idx).cloned())
                .collect(),
        ),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellWherePredicate {
    Equal,
    NotEqual,
    Ilike,
    NotIlike,
    IsNotDistinctFrom,
    IsDistinctFrom,
    GreaterThanOrEqual,
    LessThanOrEqual,
    GreaterThan,
    LessThan,
    Like,
    NotLike,
    Prefix,
    Suffix,
    Iprefix,
    Isuffix,
}

impl CellWherePredicate {
    const fn label(self) -> &'static str {
        match self {
            Self::Equal => "WHERE clause",
            Self::NotEqual => "negated WHERE clause",
            Self::Ilike => "ILIKE WHERE clause",
            Self::NotIlike => "NOT ILIKE WHERE clause",
            Self::IsNotDistinctFrom => "IS NOT DISTINCT FROM WHERE clause",
            Self::IsDistinctFrom => "IS DISTINCT FROM WHERE clause",
            Self::GreaterThanOrEqual => ">= WHERE clause",
            Self::LessThanOrEqual => "<= WHERE clause",
            Self::GreaterThan => "> WHERE clause",
            Self::LessThan => "< WHERE clause",
            Self::Like => "LIKE WHERE clause",
            Self::NotLike => "NOT LIKE WHERE clause",
            Self::Prefix => "prefix LIKE WHERE clause",
            Self::Suffix => "suffix LIKE WHERE clause",
            Self::Iprefix => "prefix ILIKE WHERE clause",
            Self::Isuffix => "suffix ILIKE WHERE clause",
        }
    }
}

/// Refuses a draft that compares these columns with rounded float text.
fn refuse_rounded_floats(model: &mut Model, label: &str, columns: &[usize]) -> bool {
    let rounded = model.floats_rounded(columns);
    if rounded {
        model.buffer_notice = Some(format!("Cannot insert {label}: {ROUNDED_FLOAT_REASON}."));
    }
    rounded
}

/// Inserts a query-ready `WHERE` clause for the selected retained cell into the
/// active SQL editor as a single undoable edit without executing any SQL.
fn insert_cell_where_predicate(model: &mut Model, predicate: CellWherePredicate) -> Vec<Effect> {
    let label = predicate.label();
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice = Some(format!(
            "Focus Results on a retained cell to insert a {label}."
        ));
        return Vec::new();
    }
    let Some(source_row) = model.selected_source_row() else {
        model.buffer_notice = Some(format!(
            "Select a retained result cell to insert a {label}."
        ));
        return Vec::new();
    };
    if refuse_rounded_floats(model, label, &[model.selected_column]) {
        return Vec::new();
    }
    let built = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let col_name = set.columns.get(model.selected_column)?;
        let cell = set.rows.get(source_row)?.get(model.selected_column)?;
        let sql_res = match predicate {
            CellWherePredicate::Equal => crate::query::copy_sql::build_where_clause(col_name, cell),
            CellWherePredicate::NotEqual => {
                crate::query::copy_sql::build_not_where_clause(col_name, cell)
            }
            CellWherePredicate::Ilike => {
                crate::query::copy_sql::build_cell_ilike_clause(col_name, cell)
            }
            CellWherePredicate::NotIlike => {
                crate::query::copy_sql::build_cell_not_ilike_clause(col_name, cell)
            }
            CellWherePredicate::IsNotDistinctFrom => {
                crate::query::copy_sql::build_cell_is_not_distinct_clause(col_name, cell)
            }
            CellWherePredicate::IsDistinctFrom => {
                crate::query::copy_sql::build_cell_is_distinct_clause(col_name, cell)
            }
            CellWherePredicate::GreaterThanOrEqual => {
                crate::query::copy_sql::build_cell_gte_clause(col_name, cell)
            }
            CellWherePredicate::LessThanOrEqual => {
                crate::query::copy_sql::build_cell_lte_clause(col_name, cell)
            }
            CellWherePredicate::GreaterThan => {
                crate::query::copy_sql::build_cell_gt_clause(col_name, cell)
            }
            CellWherePredicate::LessThan => {
                crate::query::copy_sql::build_cell_lt_clause(col_name, cell)
            }
            CellWherePredicate::Like => {
                crate::query::copy_sql::build_cell_like_clause(col_name, cell)
            }
            CellWherePredicate::NotLike => {
                crate::query::copy_sql::build_cell_not_like_clause(col_name, cell)
            }
            CellWherePredicate::Prefix => {
                crate::query::copy_sql::build_cell_prefix_clause(col_name, cell)
            }
            CellWherePredicate::Suffix => {
                crate::query::copy_sql::build_cell_suffix_clause(col_name, cell)
            }
            CellWherePredicate::Iprefix => {
                crate::query::copy_sql::build_cell_iprefix_clause(col_name, cell)
            }
            CellWherePredicate::Isuffix => {
                crate::query::copy_sql::build_cell_isuffix_clause(col_name, cell)
            }
        };
        Some((col_name.clone(), sql_res))
    });
    let Some((col_name, result)) = built else {
        model.buffer_notice = Some(format!(
            "Select a retained result cell to insert a {label}."
        ));
        return Vec::new();
    };
    let sql = match result {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot insert {label}: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_paste(&sql);
    });
    if inserted {
        model.buffer_notice = Some(format!(
            "Inserted {label} for {} into SQL editor (not executed).",
            crate::query::value::sanitize_for_display(&col_name)
        ));
    } else {
        model.buffer_notice = Some(format!(
            "Cannot insert {label}: generated SQL exceeds editor paste limit."
        ));
    }
    Vec::new()
}

/// Inserts a PostgreSQL `WHERE` clause matching the active Results filter into
/// the SQL editor as a single undoable edit without executing any SQL.
fn insert_filter_where_clause(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice = Some(
            "Focus Results on a retained result with an active filter to insert WHERE SQL."
                .to_owned(),
        );
        return Vec::new();
    }
    if model.result_filter.trim().is_empty() {
        model.buffer_notice = Some("Apply a Results filter before inserting WHERE SQL.".to_owned());
        return Vec::new();
    }
    let Some(set) = model.visible_result().filter(|set| set.is_available()) else {
        model.buffer_notice = Some("No retained columns are available for WHERE SQL.".to_owned());
        return Vec::new();
    };
    let sql = match crate::app::result_filter::build_filter_where_clause(
        &model.result_filter,
        &set.columns,
    ) {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot insert filter WHERE clause: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_paste(&sql);
    });
    if inserted {
        model.buffer_notice =
            Some("Inserted active filter WHERE clause into SQL editor (not executed).".to_owned());
    } else {
        model.buffer_notice = Some(
            "Cannot insert filter WHERE clause: generated SQL exceeds editor paste limit."
                .to_owned(),
        );
    }
    Vec::new()
}

/// Inserts a PostgreSQL `ORDER BY` clause matching the active Results sort into
/// the SQL editor as a single undoable edit without executing any SQL.
fn insert_result_order_by(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results with a sorted column to insert ORDER BY SQL.".to_owned());
        return Vec::new();
    }
    let Some(sort) = model.result_grid.sort else {
        model.buffer_notice =
            Some("Sort a Results column before inserting ORDER BY SQL.".to_owned());
        return Vec::new();
    };
    let built = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let col_name = set.columns.get(sort.column)?;
        let asc = sort.direction == crate::app::grid::SortDirection::Ascending;
        Some((
            col_name.clone(),
            crate::query::copy_sql::build_order_by_clause(col_name, asc),
        ))
    });
    let Some((col_name, result)) = built else {
        model.buffer_notice =
            Some("Sorted Results column is unavailable for ORDER BY SQL.".to_owned());
        return Vec::new();
    };
    let sql = match result {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot insert ORDER BY clause: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_paste(&sql);
    });
    if inserted {
        model.buffer_notice = Some(format!(
            "Inserted ORDER BY for {} into SQL editor (not executed).",
            crate::query::value::sanitize_for_display(&col_name)
        ));
    } else {
        model.buffer_notice = Some(
            "Cannot insert ORDER BY clause: generated SQL exceeds editor paste limit.".to_owned(),
        );
    }
    Vec::new()
}

/// Pastes the selected retained result cell as a PostgreSQL single-quoted
/// literal or `NULL` into the SQL editor as one undoable edit without running SQL.
fn insert_cell_sql_literal(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results on a retained cell to paste a SQL literal.".to_owned());
        return Vec::new();
    }
    let Some(source_row) = model.selected_source_row() else {
        model.buffer_notice =
            Some("Select a retained result cell to paste a SQL literal.".to_owned());
        return Vec::new();
    };
    let built = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let cell = set.rows.get(source_row)?.get(model.selected_column)?;
        Some(crate::query::copy_sql::build_cell_sql_literal(cell))
    });
    let Some(result) = built else {
        model.buffer_notice =
            Some("Select a retained result cell to paste a SQL literal.".to_owned());
        return Vec::new();
    };
    let literal = match result {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot paste SQL literal: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_paste(&literal);
    });
    if inserted {
        model.buffer_notice =
            Some("Inserted SQL literal for selected cell into editor (not executed).".to_owned());
    } else {
        model.buffer_notice =
            Some("Cannot paste SQL literal: generated SQL exceeds editor paste limit.".to_owned());
    }
    Vec::new()
}

fn insert_visible_row_sql(
    model: &mut Model,
    label: &str,
    build: impl FnOnce(&[String], &[crate::query::value::Cell]) -> Result<String, &'static str>,
) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice = Some(format!(
            "Focus Results on a retained row to insert a {label}."
        ));
        return Vec::new();
    }
    let Some(source_row) = model.selected_source_row() else {
        model.buffer_notice = Some(format!("Select a retained result row to insert a {label}."));
        return Vec::new();
    };
    let built = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let row = set.rows.get(source_row)?;
        let visible_cols = model.result_grid.visible_columns(set.columns.len());
        if visible_cols.is_empty() {
            return None;
        }
        let cols: Vec<String> = visible_cols
            .iter()
            .filter_map(|&idx| set.columns.get(idx).cloned())
            .collect();
        let cells: Vec<crate::query::value::Cell> = visible_cols
            .iter()
            .map(|&idx| {
                row.get(idx)
                    .cloned()
                    .unwrap_or(crate::query::value::Cell::Null)
            })
            .collect();
        Some(build(&cols, &cells))
    });
    let Some(result) = built else {
        model.buffer_notice = Some(format!(
            "Select a retained result row with visible columns to insert a {label}."
        ));
        return Vec::new();
    };
    let sql = match result {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot insert {label}: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_paste(&sql);
    });
    if inserted {
        model.focus = Focus::Editor;
        model.buffer_notice = Some(format!(
            "Inserted {label} for selected row into SQL editor (not executed)."
        ));
    } else {
        model.buffer_notice = Some(format!(
            "Cannot insert {label}: generated SQL exceeds editor paste limit."
        ));
    }
    Vec::new()
}

fn insert_row_where_clause(model: &mut Model) -> Vec<Effect> {
    let visible = model
        .visible_result()
        .map(|set| model.result_grid.visible_columns(set.columns.len()))
        .unwrap_or_default();
    if refuse_rounded_floats(model, "row WHERE clause", &visible) {
        return Vec::new();
    }
    insert_visible_row_sql(
        model,
        "row WHERE clause",
        crate::query::copy_sql::build_row_where_clause,
    )
}

fn insert_row_jsonb_literal(model: &mut Model) -> Vec<Effect> {
    insert_visible_row_sql(
        model,
        "row JSONB literal",
        crate::query::copy_sql::build_row_jsonb_literal,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnCollectionSqlKind {
    ArrayLiteral,
    AnyClause,
    NotAnyClause,
    UnnestCte,
    ValuesCte,
    BetweenClause,
    NotBetweenClause,
    NotInList,
}

impl ColumnCollectionSqlKind {
    const fn label(self) -> &'static str {
        match self {
            Self::ArrayLiteral => "ARRAY literal",
            Self::AnyClause => "= ANY predicate",
            Self::NotAnyClause => "<> ALL predicate",
            Self::UnnestCte => "unnest CTE",
            Self::ValuesCte => "column VALUES CTE",
            Self::BetweenClause => "BETWEEN predicate",
            Self::NotBetweenClause => "NOT BETWEEN predicate",
            Self::NotInList => "NOT IN list",
        }
    }

    /// Whether the snippet is a statement of its own and not a part of one.
    const fn is_statement(self) -> bool {
        matches!(self, Self::UnnestCte | Self::ValuesCte)
    }
}

/// Inserts a deduplicated non-NULL column collection SQL snippet (`ARRAY[...]`,
/// `= ANY(ARRAY[...])`, or `NOT IN (...)`) into the active SQL editor as a single
/// undoable edit.
fn insert_column_collection_sql(model: &mut Model, kind: ColumnCollectionSqlKind) -> Vec<Effect> {
    let label = kind.label();
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice = Some(format!(
            "Focus Results on a retained column to draft {label}."
        ));
        return Vec::new();
    }
    let visible_rows = model.displayed_rows();
    if visible_rows.is_empty() {
        model.buffer_notice = Some(format!(
            "No visible retained rows are available for {label}."
        ));
        return Vec::new();
    }
    if refuse_rounded_floats(model, label, &[model.selected_column]) {
        return Vec::new();
    }
    let built = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let col_name = set.columns.get(model.selected_column)?;
        let cells: Vec<&crate::query::value::Cell> = visible_rows
            .iter()
            .filter_map(|&row_idx| {
                set.rows
                    .get(row_idx)
                    .and_then(|row| row.get(model.selected_column))
            })
            .collect();
        let max_values = crate::query::copy_sql::DEFAULT_IN_LIST_MAX_VALUES;
        let result = match kind {
            ColumnCollectionSqlKind::ArrayLiteral => {
                crate::query::copy_sql::build_column_array_literal(&cells, max_values)
            }
            ColumnCollectionSqlKind::AnyClause => {
                crate::query::copy_sql::build_column_any_clause(col_name, &cells, max_values)
            }
            ColumnCollectionSqlKind::NotAnyClause => {
                crate::query::copy_sql::build_column_not_any_clause(col_name, &cells, max_values)
            }
            ColumnCollectionSqlKind::UnnestCte => {
                crate::query::copy_sql::build_column_unnest_cte(col_name, &cells, max_values)
            }
            ColumnCollectionSqlKind::ValuesCte => {
                crate::query::copy_sql::build_column_values_cte(col_name, &cells, max_values)
            }
            ColumnCollectionSqlKind::BetweenClause => {
                crate::query::copy_sql::build_column_between_clause(col_name, &cells, max_values)
            }
            ColumnCollectionSqlKind::NotBetweenClause => {
                crate::query::copy_sql::build_column_not_between_clause(
                    col_name, &cells, max_values,
                )
            }
            ColumnCollectionSqlKind::NotInList => {
                crate::query::copy_sql::build_column_not_in_list(col_name, &cells, max_values)
            }
        };
        Some((col_name.clone(), result))
    });
    let Some((col_name, result)) = built else {
        model.buffer_notice = Some(format!(
            "Select a visible retained column to draft {label}."
        ));
        return Vec::new();
    };
    let (sql, count, truncated) = match result {
        Ok(res) => res,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot draft {label}: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = if kind.is_statement() {
            editor.insert_statement(&sql)
        } else {
            editor.insert_paste(&sql)
        };
    });
    if inserted {
        model.focus = Focus::Editor;
        let col_display = crate::query::value::sanitize_for_display(&col_name);
        model.buffer_notice = Some(if truncated {
            format!(
                "Drafted {label} for {col_display} ({count} distinct values, truncated at {}; not executed).",
                crate::query::copy_sql::DEFAULT_IN_LIST_MAX_VALUES
            )
        } else {
            format!("Drafted {label} for {col_display} ({count} distinct value(s); not executed).")
        });
    } else {
        model.buffer_notice = Some(format!(
            "Cannot draft {label}: generated SQL exceeds editor paste limit."
        ));
    }
    Vec::new()
}

/// What the draft says when its `WHERE` is not known to fit one row only. It names
/// nothing, because a name can hold a line break.
const MAY_MATCH_SEVERAL: &str = "\
-- May match several rows, because the primary key is not in the
-- result or not known. Check the WHERE before you run this.";

/// Drafts a keyed `UPDATE`, `DELETE`, or `ON CONFLICT` upsert statement for the
/// selected retained row over visible columns.
///
/// An upsert is keyed by the selected column. The other two ask the server for the
/// primary key first, and use the selected column where that key cannot be had.
fn insert_row_keyed_sql(model: &mut Model, kind: KeyedRowSqlKind) -> Vec<Effect> {
    let label = kind.label();
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice = Some(format!(
            "Focus Results on a retained row and column to draft an {label}."
        ));
        return Vec::new();
    }
    let Some(source_row) = model.selected_source_row() else {
        model.buffer_notice = Some(format!("Select a retained result row to draft an {label}."));
        return Vec::new();
    };
    // What cannot be written at all needs no question to the server.
    let relation = match keyed_row_sql(model, kind, source_row, None) {
        Some((relation, Ok(_))) => relation,
        _ => None,
    };
    if kind != KeyedRowSqlKind::Upsert
        && let Some(relation) = relation
        && model.connection.is_usable()
        && model.transaction != crate::query::result::TransactionState::Failed
        && let (Some(result_job), Some(source_sql)) = (
            model.last_execution.as_ref().map(|execution| execution.job),
            model.last_sql.clone(),
        )
    {
        let request = model.allocate_update_request();
        model.row_draft = Some(RowDraft {
            request,
            kind,
            candidate: UpdateCandidate {
                result_job,
                source_row,
                result_column: model.selected_column,
                source_sql,
            },
        });
        model.buffer_notice = Some(format!(
            "Reading the primary key of the table for the {label}."
        ));
        return vec![Effect::LoadRowKey { request, relation }];
    }
    write_row_draft(model, kind, source_row, None);
    Vec::new()
}

/// Drafts the statement once the primary key is known, or known not to be had.
fn finish_row_draft(
    model: &mut Model,
    draft: &RowDraft,
    result: Result<crate::postgres::metadata::UpdateRelation, crate::diagnostics::Diagnostic>,
    transaction: Option<crate::query::result::TransactionState>,
) {
    if let Some(transaction) = transaction {
        model.transaction = transaction;
    }
    if update_lookup_has_newer_owner(model) || !update_candidate_is_current(model, &draft.candidate)
    {
        model.buffer_notice = Some(format!(
            "No {} was drafted, because you went on before the primary key was read.",
            draft.kind.label()
        ));
        return;
    }
    let keys = result.ok().and_then(|relation| {
        let names: Vec<&str> = relation
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| column.name.as_str())
            .collect();
        let set = model.visible_result()?;
        crate::query::update::positions_of(&draft.candidate.source_sql, &set.columns, &names)
            .filter(|positions| !positions.is_empty())
    });
    write_row_draft(
        model,
        draft.kind,
        draft.candidate.source_row,
        keys.as_deref(),
    );
}

/// The keyed statement for a row and the table that it names, or `None` where the row
/// or the selected column is not shown. `keys` are result positions; without them the
/// selected column is the key.
#[allow(clippy::type_complexity)]
fn keyed_row_sql(
    model: &Model,
    kind: KeyedRowSqlKind,
    source_row: usize,
    keys: Option<&[usize]>,
) -> Option<(
    Option<crate::query::RelationReference>,
    Result<String, String>,
)> {
    let set = model.visible_result()?;
    if !set.is_available() || set.columns.is_empty() {
        return None;
    }
    let row = set.rows.get(source_row)?;
    let visible = model.result_grid.visible_columns(set.columns.len());
    if !visible.contains(&model.selected_column) {
        return None;
    }
    let keys = keys.unwrap_or(std::slice::from_ref(&model.selected_column));
    // DELETE names only its key; UPDATE and UPSERT write every visible column. A key
    // that is hidden still says which row it is.
    let positions: Vec<usize> = if kind == KeyedRowSqlKind::Delete {
        keys.to_vec()
    } else {
        let hidden = keys.iter().filter(|key| !visible.contains(key));
        hidden.chain(&visible).copied().collect()
    };
    let key_columns: Vec<usize> = keys
        .iter()
        .filter_map(|key| positions.iter().position(|col| col == key))
        .collect();
    let cells: Vec<crate::query::value::Cell> = positions
        .iter()
        .map(|&idx| {
            row.get(idx)
                .cloned()
                .unwrap_or(crate::query::value::Cell::Null)
        })
        .collect();
    // `positions` is what gets written or matched: the key alone for DELETE.
    if model.floats_rounded(&positions) {
        return Some((None, Err(ROUNDED_FLOAT_REASON.to_owned())));
    }
    let (relation, names) = match infer_insert_target(model, &set.columns, &positions) {
        Ok(inferred) => inferred,
        Err(refusal) => return Some((None, Err(refusal.to_string()))),
    };
    let target = relation
        .as_ref()
        .map(|source| (source.schema.as_deref(), source.relation.as_str()));
    let built = match (kind, key_columns.as_slice()) {
        (KeyedRowSqlKind::Update, keys) => {
            crate::query::copy_sql::build_row_update_sql(target, &names, &cells, keys)
        }
        (KeyedRowSqlKind::Delete, keys) => {
            crate::query::copy_sql::build_row_delete_sql(target, &names, &cells, keys)
        }
        (KeyedRowSqlKind::Upsert, &[key]) => {
            crate::query::copy_sql::build_row_upsert_sql(target, &names, &cells, key)
        }
        (KeyedRowSqlKind::Upsert, _) => Err("selected key column is unavailable"),
    };
    Some((relation, built.map_err(str::to_owned)))
}

/// Writes the keyed statement into the editor, and says so when it may fit several rows.
fn write_row_draft(
    model: &mut Model,
    kind: KeyedRowSqlKind,
    source_row: usize,
    keys: Option<&[usize]>,
) {
    let label = kind.label();
    let Some((relation, result)) = keyed_row_sql(model, kind, source_row, keys) else {
        model.buffer_notice = Some(format!(
            "Select a retained result row with a visible key column to draft an {label}."
        ));
        return;
    };
    let sql = match result {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot draft {label} statement: {reason}."));
            return;
        }
    };
    let unsure = keys.is_none() && kind != KeyedRowSqlKind::Upsert;
    let sql = if unsure {
        format!("{MAY_MATCH_SEVERAL}\n{sql}")
    } else {
        sql
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_statement(&sql);
    });
    model.buffer_notice = Some(if !inserted {
        format!("Cannot draft {label} statement: generated SQL exceeds editor paste limit.")
    } else if relation.is_none() {
        format!(
            "Drafted {label} statement for selected row with placeholder table \"table_name\" (not executed)."
        )
    } else if unsure {
        format!("Drafted {label} statement (not executed). It may match several rows.")
    } else {
        format!("Drafted {label} statement for selected row into SQL editor (not executed).")
    });
    if inserted {
        model.focus = Focus::Editor;
    }
}

/// Inserts a query-ready `"col" IN (...)` predicate over distinct non-NULL
/// values in the visible retained rows of the selected column as one undo step.
fn insert_column_in_list(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results on a retained column to insert an IN list.".to_owned());
        return Vec::new();
    }
    let visible_rows = model.displayed_rows();
    if visible_rows.is_empty() {
        model.buffer_notice =
            Some("No visible retained rows are available for an IN list.".to_owned());
        return Vec::new();
    }
    if refuse_rounded_floats(model, "IN list", &[model.selected_column]) {
        return Vec::new();
    }
    let built = model.visible_result().and_then(|set| {
        if !set.is_available() {
            return None;
        }
        let visible = model.result_grid.visible_columns(set.columns.len());
        if !visible.contains(&model.selected_column) {
            return None;
        }
        let col_name = set.columns.get(model.selected_column)?;
        let cells: Vec<&crate::query::value::Cell> = visible_rows
            .iter()
            .filter_map(|&row_idx| {
                set.rows
                    .get(row_idx)
                    .and_then(|row| row.get(model.selected_column))
            })
            .collect();
        Some((
            col_name.clone(),
            crate::query::copy_sql::build_in_list(
                col_name,
                &cells,
                crate::query::copy_sql::DEFAULT_IN_LIST_MAX_VALUES,
            ),
        ))
    });
    let Some((col_name, result)) = built else {
        model.buffer_notice =
            Some("Select a visible retained column to insert an IN list.".to_owned());
        return Vec::new();
    };
    let (sql, count, truncated) = match result {
        Ok(res) => res,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot insert IN list: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_paste(&sql);
    });
    if inserted {
        let col_display = crate::query::value::sanitize_for_display(&col_name);
        model.buffer_notice = Some(if truncated {
            format!(
                "Inserted IN list for {col_display} ({count} distinct values, truncated at {}; not executed).",
                crate::query::copy_sql::DEFAULT_IN_LIST_MAX_VALUES
            )
        } else {
            format!("Inserted IN list for {col_display} ({count} distinct value(s); not executed).")
        });
    } else {
        model.buffer_notice =
            Some("Cannot insert IN list: generated SQL exceeds editor paste limit.".to_owned());
    }
    Vec::new()
}

/// Inserts a query-ready `INSERT INTO ... VALUES (...);` statement for the selected
/// retained row into the active SQL editor as a single undoable edit without running SQL.
fn insert_row_sql(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results on a retained row to insert an INSERT statement.".to_owned());
        return Vec::new();
    }
    let Some(source_row) = model.selected_source_row() else {
        model.buffer_notice =
            Some("Select a retained result row to insert an INSERT statement.".to_owned());
        return Vec::new();
    };
    let built = model.visible_result().and_then(|set| {
        if !set.is_available() || set.columns.is_empty() {
            return None;
        }
        let row = set.rows.get(source_row)?;
        let every_column: Vec<usize> = (0..set.columns.len()).collect();
        let (relation, names) = match infer_insert_target(model, &set.columns, &every_column) {
            Ok(inferred) => inferred,
            Err(refusal) => return Some((false, Err(refusal.to_string()))),
        };
        let target = relation
            .as_ref()
            .map(|source| (source.schema.as_deref(), source.relation.as_str()));
        Some((
            target.is_some(),
            crate::query::copy_sql::build_row_insert(target, &names, row).map_err(str::to_owned),
        ))
    });
    let Some((inferred_table, result)) = built else {
        model.buffer_notice =
            Some("Select a retained result row to insert an INSERT statement.".to_owned());
        return Vec::new();
    };
    let sql = match result {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot insert INSERT statement: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_statement(&sql);
    });
    if inserted {
        model.buffer_notice = Some(if inferred_table {
            "Inserted row INSERT statement into SQL editor (not executed).".to_owned()
        } else {
            "Inserted row INSERT using \"table_name\" placeholder into SQL editor (not executed)."
                .to_owned()
        });
    } else {
        model.buffer_notice = Some(
            "Cannot insert INSERT statement: generated SQL exceeds editor paste limit.".to_owned(),
        );
    }
    Vec::new()
}

/// Inserts a standalone PostgreSQL `WITH sample (...) AS (VALUES ...)` CTE
/// over visible retained rows as one undoable edit without running SQL.
fn insert_values_cte(model: &mut Model) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results on retained rows to draft a VALUES CTE.".to_owned());
        return Vec::new();
    }
    let built = model
        .visible_result()
        .filter(|set| set.is_available())
        .and_then(|set| project_visible_table(model, set))
        .map(|(cols, projected_rows, total_visible)| {
            let row_refs: Vec<&[crate::query::value::Cell]> =
                projected_rows.iter().map(Vec::as_slice).collect();
            (
                total_visible,
                crate::query::copy_sql::build_values_cte(
                    &cols,
                    &row_refs,
                    crate::query::copy_sql::MAX_TABLE_COPY_ROWS,
                ),
            )
        });
    let Some((total_visible, result)) = built else {
        model.buffer_notice =
            Some("No visible retained rows are available for a VALUES CTE.".to_owned());
        return Vec::new();
    };
    // The projection above already stops at the limit, so the builder cannot
    // know that rows were left out.
    let (sql, included, _) = match result {
        Ok(res) => res,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot draft VALUES CTE: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_statement(&sql);
    });
    if inserted {
        model.focus = Focus::Editor;
        model.buffer_notice = Some(if included < total_visible {
            format!(
                "Inserted VALUES CTE ({included} of {total_visible} rows, capped at {}; not executed).",
                crate::query::copy_sql::MAX_TABLE_COPY_ROWS
            )
        } else {
            format!(
                "Inserted VALUES CTE ({included} row{}; not executed).",
                if included == 1 { "" } else { "s" }
            )
        });
    } else {
        model.buffer_notice =
            Some("Cannot insert VALUES CTE: generated SQL exceeds editor paste limit.".to_owned());
    }
    Vec::new()
}

/// Inserts a quoted column name or visible column projection list from Results
/// into the active editor as a single undo step without executing SQL.
fn insert_result_column_sql(model: &mut Model, all_visible: bool) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.visible_result().is_none()
    {
        model.buffer_notice =
            Some("Focus Results on a retained result with columns to paste column SQL.".to_owned());
        return Vec::new();
    }
    let Some(set) = model.visible_result().filter(|set| set.is_available()) else {
        model.buffer_notice = Some("No retained columns are available to insert.".to_owned());
        return Vec::new();
    };
    let (built, count) = if all_visible {
        let visible = model.result_grid.visible_columns(set.columns.len());
        let names: Vec<String> = visible
            .iter()
            .filter_map(|index| set.columns.get(*index).cloned())
            .collect();
        let count = names.len();
        (
            crate::query::copy_sql::build_quoted_column_list(&names),
            count,
        )
    } else {
        let Some(col_idx) = selected_grid_column(model) else {
            model.buffer_notice =
                Some("No visible result column is selected to insert.".to_owned());
            return Vec::new();
        };
        let Some(col_name) = set.columns.get(col_idx) else {
            model.buffer_notice = Some("Selected result column is no longer available.".to_owned());
            return Vec::new();
        };
        (
            crate::query::copy_sql::build_quoted_column_name(col_name),
            1,
        )
    };
    let sql = match built {
        Ok(sql) => sql,
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot paste column SQL: {reason}."));
            return Vec::new();
        }
    };
    let mut inserted = false;
    edit_editor(model, |editor| {
        inserted = editor.insert_paste(&sql);
    });
    if inserted {
        model.focus = Focus::Editor;
        model.buffer_notice = Some(if all_visible {
            format!(
                "Inserted visible column list ({count} column{}; not executed).",
                if count == 1 { "" } else { "s" }
            )
        } else {
            "Inserted quoted column name into SQL editor (not executed).".to_owned()
        });
    } else {
        model.buffer_notice =
            Some("Cannot paste column SQL: text exceeds editor paste limit.".to_owned());
    }
    Vec::new()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectQuickSqlKind {
    SelectPreview,
    SelectLatest,
    ColumnDistribution,
    ColumnDistinct,
    TableSize,
    TableStats,
    IndexUsage,
    ColumnNullCheck,
    AnalyzeTemplate,
    ColumnDuplicates,
    TableLocks,
    TableConstraints,
    TableTriggers,
    TablePolicies,
    TableGrants,
    TableIoStats,
    TablePartitions,
    ColumnStats,
    TableForeignKeys,
    TableOptions,
    TableToast,
    ColumnMinMax,
    TableIndexes,
    TableVacuumStatus,
    TableColumns,
    ColumnLengthStats,
    TableRules,
    TableSequences,
    TableDependencies,
    ColumnPercentiles,
    TablePublications,
    TableExtendedStats,
    TableIndexIo,
    ColumnWhitespaceCheck,
    TableInheritance,
    TableComments,
    TableReferencingViews,
    ColumnCaseConflicts,
    TableReplicaIdentity,
    TableColumnDefaults,
    TableBloatEstimate,
    ColumnCardinality,
    TableAutovacuumThresholds,
    TableUnusedIndexes,
    TableColumnGrants,
    ColumnPatternProfile,
    TableFreezeAge,
    TableDuplicateIndexes,
    TableUnindexedFks,
    ColumnEmptyVsNull,
    TableInvalidIndexes,
    TableHotUpdates,
    TableColumnStorage,
    ColumnNonAscii,
    TableNotValidConstraints,
    TableDisabledTriggers,
    TableSeqVsIdxScans,
    ColumnRareValues,
    TableCheckConstraints,
    TableDmlActivity,
    TableColumnCollations,
    ColumnTopLengths,
    TableExclusionConstraints,
    TableGeneratedColumns,
    TablePartialIndexes,
    ColumnPrefixDistribution,
    SelectSample,
    ColumnIndexes,
    TableVisibilityMap,
    ColumnTimeBuckets,
    VacuumTemplate,
    CreateIndexTemplate,
    CountRows,
    InsertTemplate,
    UpdateTemplate,
    DeleteTemplate,
    ColumnList,
    QualifiedName,
}

impl ObjectQuickSqlKind {
    const fn label(self) -> &'static str {
        match self {
            Self::SelectPreview => "SELECT preview",
            Self::SelectLatest => "latest-rows SELECT",
            Self::ColumnDistribution => "column value distribution",
            Self::ColumnDistinct => "distinct column values",
            Self::TableSize => "relation size query",
            Self::TableStats => "table statistics query",
            Self::IndexUsage => "index usage query",
            Self::ColumnNullCheck => "column NULL check",
            Self::AnalyzeTemplate => "ANALYZE VERBOSE template",
            Self::ColumnDuplicates => "duplicate column values query",
            Self::TableLocks => "relation locks query",
            Self::TableConstraints => "table constraints query",
            Self::TableTriggers => "table triggers query",
            Self::TablePolicies => "RLS policies query",
            Self::TableGrants => "table grants query",
            Self::TableIoStats => "table I/O stats query",
            Self::TablePartitions => "table partitions query",
            Self::ColumnStats => "column planner stats query",
            Self::TableForeignKeys => "table foreign keys query",
            Self::TableOptions => "table options query",
            Self::TableToast => "table TOAST size query",
            Self::ColumnMinMax => "column min/max summary query",
            Self::TableIndexes => "table indexes query",
            Self::TableVacuumStatus => "table vacuum status query",
            Self::TableColumns => "table columns metadata query",
            Self::ColumnLengthStats => "column length stats query",
            Self::TableRules => "table rules query",
            Self::TableSequences => "table sequences query",
            Self::TableDependencies => "table dependencies query",
            Self::ColumnPercentiles => "column percentiles query",
            Self::TablePublications => "table publications query",
            Self::TableExtendedStats => "extended statistics query",
            Self::TableIndexIo => "index I/O stats query",
            Self::ColumnWhitespaceCheck => "column whitespace check query",
            Self::TableInheritance => "table inheritance hierarchy query",
            Self::TableComments => "relation comments query",
            Self::TableReferencingViews => "referencing views query",
            Self::ColumnCaseConflicts => "column case conflicts query",
            Self::TableReplicaIdentity => "table replica identity query",
            Self::TableColumnDefaults => "table column defaults query",
            Self::TableBloatEstimate => "table bloat estimate query",
            Self::ColumnCardinality => "column cardinality audit query",
            Self::TableAutovacuumThresholds => "table autovacuum thresholds query",
            Self::TableUnusedIndexes => "table unused indexes query",
            Self::TableColumnGrants => "table column grants query",
            Self::ColumnPatternProfile => "column pattern profile query",
            Self::TableFreezeAge => "table freeze age query",
            Self::TableDuplicateIndexes => "table duplicate indexes query",
            Self::TableUnindexedFks => "table unindexed foreign keys query",
            Self::ColumnEmptyVsNull => "column empty vs NULL breakdown query",
            Self::TableInvalidIndexes => "table invalid indexes query",
            Self::TableHotUpdates => "table HOT updates query",
            Self::TableColumnStorage => "table column storage query",
            Self::ColumnNonAscii => "column non-ASCII audit query",
            Self::TableNotValidConstraints => "NOT VALID constraints",
            Self::TableDisabledTriggers => "disabled triggers",
            Self::TableSeqVsIdxScans => "seq vs idx scans",
            Self::ColumnRareValues => "rare column values",
            Self::TableCheckConstraints => "CHECK constraints",
            Self::TableDmlActivity => "DML activity",
            Self::TableColumnCollations => "column collations",
            Self::ColumnTopLengths => "longest column values",
            Self::TableExclusionConstraints => "EXCLUDE constraints",
            Self::TableGeneratedColumns => "generated and identity columns",
            Self::TablePartialIndexes => "partial and expression indexes",
            Self::ColumnPrefixDistribution => "column prefix distribution",
            Self::SelectSample => "block sample SELECT",
            Self::ColumnIndexes => "column indexes query",
            Self::TableVisibilityMap => "visibility map estimate query",
            Self::ColumnTimeBuckets => "rows-per-day buckets query",
            Self::VacuumTemplate => "VACUUM (VERBOSE, ANALYZE) template",
            Self::CreateIndexTemplate => "CREATE INDEX template",
            Self::CountRows => "SELECT count(*)",
            Self::InsertTemplate => "INSERT template",
            Self::UpdateTemplate => "UPDATE template",
            Self::DeleteTemplate => "DELETE template",
            Self::ColumnList => "column list",
            Self::QualifiedName => "qualified object name",
        }
    }
}

/// Inserts a quoted Object Tree quick-SQL template into the active SQL editor as
/// one undoable edit without executing any SQL against PostgreSQL.
fn insert_object_quick_sql(model: &mut Model, kind: ObjectQuickSqlKind) -> Vec<Effect> {
    use crate::query::object_sql::{
        DEFAULT_PREVIEW_LIMIT, ObjectSqlError, build_analyze_template_sql,
        build_column_cardinality_sql, build_column_case_conflicts_sql, build_column_distinct_sql,
        build_column_distribution_sql, build_column_duplicates_sql, build_column_empty_vs_null_sql,
        build_column_indexes_sql, build_column_length_stats_sql, build_column_list_sql,
        build_column_minmax_sql, build_column_non_ascii_sql, build_column_null_check_sql,
        build_column_pattern_profile_sql, build_column_percentiles_sql,
        build_column_prefix_distribution_sql, build_column_rare_values_sql, build_column_stats_sql,
        build_column_time_buckets_sql, build_column_top_lengths_sql,
        build_column_whitespace_check_sql, build_count_sql, build_create_index_template_sql,
        build_delete_template_sql, build_index_usage_sql, build_insert_template_sql,
        build_qualified_name_sql, build_relation_size_sql, build_select_latest_sql,
        build_select_preview_sql, build_select_sample_sql, build_table_autovacuum_thresholds_sql,
        build_table_bloat_estimate_sql, build_table_check_constraints_sql,
        build_table_column_collations_sql, build_table_column_defaults_sql,
        build_table_column_grants_sql, build_table_column_storage_sql, build_table_columns_sql,
        build_table_comments_sql, build_table_constraints_sql, build_table_dependencies_sql,
        build_table_disabled_triggers_sql, build_table_dml_activity_sql,
        build_table_duplicate_indexes_sql, build_table_exclusion_constraints_sql,
        build_table_extended_stats_sql, build_table_foreign_keys_sql, build_table_freeze_age_sql,
        build_table_generated_columns_sql, build_table_grants_sql, build_table_hot_updates_sql,
        build_table_index_io_sql, build_table_indexes_sql, build_table_inheritance_sql,
        build_table_invalid_indexes_sql, build_table_io_stats_sql, build_table_locks_sql,
        build_table_not_valid_constraints_sql, build_table_options_sql,
        build_table_partial_indexes_sql, build_table_partitions_sql, build_table_policies_sql,
        build_table_publications_sql, build_table_referencing_views_sql,
        build_table_replica_identity_sql, build_table_rules_sql, build_table_seq_vs_idx_scans_sql,
        build_table_sequences_sql, build_table_stats_sql, build_table_toast_sql,
        build_table_triggers_sql, build_table_unindexed_fks_sql, build_table_unused_indexes_sql,
        build_table_vacuum_status_sql, build_table_visibility_map_sql, build_update_template_sql,
        build_vacuum_template_sql, has_visibility_map, is_insertable_relation,
        is_queryable_relation, is_sized_relation, is_table_relation, is_trigger_relation,
    };

    let label = kind.label();
    if model.focus != Focus::Objects || model.phase.is_busy() {
        model.buffer_notice = Some(format!(
            "Focus an object in the Objects tree to insert a {label}."
        ));
        return Vec::new();
    }
    let selected_col = model
        .tree
        .selected_column_with_parent()
        .map(|(_, col)| col.name.clone());
    let selected_col_type = model
        .tree
        .selected_column_with_parent()
        .map(|(_, col)| col.data_type.clone());
    let Some((object, columns)) = model.tree.selected_object_with_columns() else {
        model.buffer_notice = Some(format!(
            "Select an object or column in Objects to insert a {label}."
        ));
        return Vec::new();
    };

    let column_names = || {
        columns
            .iter()
            .map(|column| column.name.clone())
            .collect::<Vec<_>>()
    };
    let built = match kind {
        ObjectQuickSqlKind::SelectPreview => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_select_preview_sql(
                    &object.schema,
                    &object.name,
                    &column_names(),
                    DEFAULT_PREVIEW_LIMIT,
                )
            }
        }
        ObjectQuickSqlKind::SelectLatest => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_select_latest_sql(
                    &object.schema,
                    &object.name,
                    &columns,
                    selected_col.as_deref(),
                    DEFAULT_PREVIEW_LIMIT,
                )
            }
        }
        ObjectQuickSqlKind::ColumnDistribution => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_distribution_sql(
                    &object.schema,
                    &object.name,
                    col_name,
                    DEFAULT_PREVIEW_LIMIT,
                )
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::ColumnDistinct => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_distinct_sql(
                    &object.schema,
                    &object.name,
                    col_name,
                    DEFAULT_PREVIEW_LIMIT,
                )
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableSize => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_relation_size_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableStats => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_stats_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::IndexUsage => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_index_usage_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnNullCheck => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_null_check_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::AnalyzeTemplate => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_analyze_template_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnDuplicates => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_duplicates_sql(
                    &object.schema,
                    &object.name,
                    col_name,
                    DEFAULT_PREVIEW_LIMIT,
                )
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableLocks => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_locks_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableConstraints => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_constraints_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableGrants => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_grants_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableIoStats => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_io_stats_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TablePartitions => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_partitions_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnStats => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_stats_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableForeignKeys => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_foreign_keys_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableOptions => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_options_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableToast => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_toast_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnMinMax => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_minmax_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableIndexes => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_indexes_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableVacuumStatus => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_vacuum_status_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableColumns => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_columns_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnLengthStats => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_length_stats_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableRules => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_rules_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableSequences => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_sequences_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableDependencies => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_dependencies_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnPercentiles => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_percentiles_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TablePublications => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_publications_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableExtendedStats => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_extended_stats_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableIndexIo => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_index_io_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnWhitespaceCheck => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_whitespace_check_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableInheritance => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_inheritance_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableComments => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_comments_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableReferencingViews => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_referencing_views_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnCaseConflicts => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_case_conflicts_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableReplicaIdentity => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_replica_identity_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableColumnDefaults => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_column_defaults_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableBloatEstimate => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_bloat_estimate_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnCardinality => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_cardinality_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableAutovacuumThresholds => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_autovacuum_thresholds_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableUnusedIndexes => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_unused_indexes_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableColumnGrants => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_column_grants_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnPatternProfile => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_pattern_profile_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableFreezeAge => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_freeze_age_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableDuplicateIndexes => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_duplicate_indexes_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableUnindexedFks => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_unindexed_fks_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnEmptyVsNull => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_empty_vs_null_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableInvalidIndexes => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_invalid_indexes_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableHotUpdates => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_hot_updates_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableColumnStorage => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_column_storage_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnNonAscii => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_non_ascii_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableNotValidConstraints => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_not_valid_constraints_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableDisabledTriggers => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_disabled_triggers_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableSeqVsIdxScans => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_seq_vs_idx_scans_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnRareValues => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_rare_values_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableCheckConstraints => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_check_constraints_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableDmlActivity => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_dml_activity_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableColumnCollations => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_column_collations_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnTopLengths => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_top_lengths_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableExclusionConstraints => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_exclusion_constraints_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TableGeneratedColumns => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_generated_columns_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TablePartialIndexes => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_partial_indexes_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnPrefixDistribution => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_prefix_distribution_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::SelectSample => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_select_sample_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnIndexes => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                build_column_indexes_sql(&object.schema, &object.name, col_name)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableVisibilityMap => {
            if !has_visibility_map(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_visibility_map_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::ColumnTimeBuckets => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let (Some(col_name), Some(data_type)) =
                (selected_col.as_deref(), selected_col_type.as_deref())
            {
                build_column_time_buckets_sql(&object.schema, &object.name, col_name, data_type)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::TableTriggers => {
            if !is_trigger_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_triggers_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::TablePolicies => {
            if !is_table_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_table_policies_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::VacuumTemplate => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_vacuum_template_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::CreateIndexTemplate => {
            if !is_sized_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else if let Some(col_name) = selected_col.as_deref() {
                let partitioned =
                    object.kind == crate::postgres::metadata::ObjectKind::PartitionedTable;
                build_create_index_template_sql(&object.schema, &object.name, col_name, partitioned)
            } else {
                Err(ObjectSqlError::NoColumns)
            }
        }
        ObjectQuickSqlKind::CountRows => {
            if !is_queryable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_count_sql(&object.schema, &object.name)
            }
        }
        ObjectQuickSqlKind::InsertTemplate => {
            if !is_insertable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_insert_template_sql(&object.schema, &object.name, &columns)
            }
        }
        ObjectQuickSqlKind::UpdateTemplate => {
            if !is_insertable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_update_template_sql(&object.schema, &object.name, &columns)
            }
        }
        ObjectQuickSqlKind::DeleteTemplate => {
            if !is_insertable_relation(object.kind) {
                Err(ObjectSqlError::UnsupportedObjectKind {
                    kind: object.kind.singular(),
                })
            } else {
                build_delete_template_sql(&object.schema, &object.name, &columns)
            }
        }
        ObjectQuickSqlKind::ColumnList => build_column_list_sql(&column_names()),
        ObjectQuickSqlKind::QualifiedName => build_qualified_name_sql(&object.schema, &object.name),
    };

    let sql = match built {
        Ok(sql) => sql,
        Err(ObjectSqlError::TooManyNamedParameters { count, max }) => {
            model.format_notice = None;
            model.paste_notice = None;
            model.insert_template_notice = Some(format!("{count} values, max {max}"));
            return Vec::new();
        }
        Err(reason) => {
            model.buffer_notice = Some(format!("Cannot insert {label}: {reason}."));
            return Vec::new();
        }
    };

    let obj_display = crate::query::value::sanitize_for_display(&object.qualified_sql());
    edit_editor(model, |editor| editor.insert_literal(&sql));
    model.focus = Focus::Editor;
    model.buffer_notice = Some(format!(
        "Inserted {label} for {obj_display} into SQL editor (not executed)."
    ));
    Vec::new()
}

fn object_collapse_all(model: &mut Model) -> Vec<Effect> {
    if !model.sidebar_visible {
        model.buffer_notice =
            Some("Show the Objects tree sidebar before collapsing branches.".to_owned());
        return Vec::new();
    }
    if model.focus != Focus::Objects {
        model.buffer_notice = Some("Focus the Objects pane before collapsing branches.".to_owned());
        return Vec::new();
    }
    let collapsed = model.tree.collapse_all();
    model.buffer_notice = Some(if collapsed == 0 {
        "All Objects tree branches are already collapsed.".to_owned()
    } else {
        format!(
            "Collapsed {collapsed} Objects tree branch{}.",
            if collapsed == 1 { "" } else { "es" }
        )
    });
    Vec::new()
}

fn clear_object_filter(model: &mut Model) -> Vec<Effect> {
    if !model.sidebar_visible {
        model.buffer_notice =
            Some("Show the Objects tree sidebar before clearing its filter.".to_owned());
        return Vec::new();
    }
    if model.focus != Focus::Objects {
        model.buffer_notice = Some("Focus the Objects pane to clear the tree filter.".to_owned());
        return Vec::new();
    }
    model.buffer_notice = Some(if model.tree.clear_filter() {
        "Cleared Objects tree filter.".to_owned()
    } else {
        "No Objects tree filter is active.".to_owned()
    });
    Vec::new()
}

fn begin_copy_object_qualified_name(model: &mut Model) -> Vec<Effect> {
    if model.focus != Focus::Objects || model.phase.is_busy() {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }
    let Some((object, _)) = model.tree.selected_object_with_columns() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let Ok(qualified) =
        crate::query::object_sql::build_qualified_name_sql(&object.schema, &object.name)
    else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    if !model.clipboard_osc52 {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Disabled);
        return Vec::new();
    }
    let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(qualified) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    let bytes = payload.len();
    let characters = payload.characters();
    drop(payload);

    model.clipboard_notice = None;
    model.review_scroll = 0;
    model.pending_copy_kind = crate::app::model::CopyKind::ObjectQualifiedName;
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: crate::query::JobId(model.connection_generation),
        source_row: model.tree.selected,
        column: 0,
        bytes,
        characters,
    });
    Vec::new()
}

fn plan_jump_hotspot(model: &mut Model) -> Vec<Effect> {
    if let Some(node) = model.plan.jump_to_hotspot() {
        let label = crate::query::value::sanitize_for_display(&node.node_type);
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Jumped to plan hotspot ({label})."));
    } else {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to the hotspot.".to_owned());
    }
    Vec::new()
}

fn plan_jump_mismatch(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to estimate mismatches.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_mismatch() {
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Jumped to estimate mismatch {index} of {total}."));
    } else {
        model.buffer_notice =
            Some("No row-estimate mismatches (>= 10x) in the active query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_seq_scan(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to Seq Scan nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_seq_scan() {
        let relation = model
            .plan
            .selected_node()
            .and_then(|node| node.relation.as_deref())
            .map(crate::query::value::sanitize_for_display)
            .filter(|name| !name.is_empty());
        model.focus = Focus::Results;
        model.buffer_notice = Some(match relation {
            Some(rel) => format!("Jumped to Seq Scan on {rel} ({index} of {total})."),
            None => format!("Jumped to Seq Scan {index} of {total}."),
        });
    } else {
        model.buffer_notice = Some("No Seq Scan nodes in the active query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_nested_loop(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to Nested Loop nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_nested_loop() {
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Jumped to Nested Loop {index} of {total}."));
    } else {
        model.buffer_notice = Some("No Nested Loop nodes in the active query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_index_scan(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to index scan nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_index_scan() {
        let label = model.plan.selected_node().map(|node| {
            let op = crate::query::value::sanitize_for_display(&node.node_type);
            let idx = node
                .index
                .as_deref()
                .map(crate::query::value::sanitize_for_display)
                .filter(|name| !name.is_empty());
            let rel = node
                .relation
                .as_deref()
                .map(crate::query::value::sanitize_for_display)
                .filter(|name| !name.is_empty());
            match (idx, rel) {
                (Some(i), Some(r)) => format!("{op} on {r} ({i})"),
                (Some(i), None) => format!("{op} ({i})"),
                (None, Some(r)) => format!("{op} on {r}"),
                (None, None) => op,
            }
        });
        model.focus = Focus::Results;
        model.buffer_notice = Some(match label {
            Some(detail) => format!("Jumped to {detail} ({index} of {total})."),
            None => format!("Jumped to index scan {index} of {total}."),
        });
    } else {
        model.buffer_notice = Some("No index scan nodes in the active query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_parallel(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to parallel nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_parallel() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "node".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!(
            "Jumped to parallel node ({op}) {index} of {total}."
        ));
    } else {
        model.buffer_notice = Some("No parallel nodes in the active query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_sort(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to Sort nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_sort() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "Sort".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Sort {index}/{total}: {op}."));
    } else {
        model.buffer_notice = Some("No Sort nodes in this query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_hash(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to hash nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_hash() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "Hash".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Hash {index}/{total}: {op}."));
    } else {
        model.buffer_notice = Some("No hash nodes in this query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_buffer_read(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to buffer-reading nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_buffer_read() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "node".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Buffer read {index}/{total}: {op}."));
    } else {
        model.buffer_notice = Some("No buffer read nodes in this query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_cte(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to CTE nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_cte() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "CTE".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("CTE {index}/{total}: {op}."));
    } else {
        model.buffer_notice = Some("No CTE or subplan nodes in this query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_bitmap_scan(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to bitmap scan nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_bitmap_scan() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "Bitmap Scan".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Bitmap scan {index}/{total}: {op}."));
    } else {
        model.buffer_notice = Some("No bitmap scan nodes in this query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_aggregate(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to aggregate nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_aggregate() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "Aggregate".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Aggregate {index}/{total}: {op}."));
    } else {
        model.buffer_notice = Some("No aggregate or window nodes in this query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_filtered(
    model: &mut Model,
    no_doc_notice: &str,
    empty_notice: &str,
    fallback_label: &str,
    prefix: &str,
    jump: fn(&mut crate::app::plan::PlanView) -> Option<(usize, usize)>,
) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice = Some(no_doc_notice.to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = jump(&mut model.plan) {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| fallback_label.to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("{prefix} {index}/{total}: {op}."));
    } else {
        model.buffer_notice = Some(empty_notice.to_owned());
    }
    Vec::new()
}

/// As [`plan_jump_filtered`], for jumps over measured fields. An empty search of
/// a truncated plan says nothing about the nodes that were not retained.
fn plan_jump_measured(
    model: &mut Model,
    no_doc_notice: &str,
    empty_notice: &str,
    fallback_label: &str,
    prefix: &str,
    jump: fn(&mut crate::app::plan::PlanView) -> Option<(usize, usize)>,
) -> Vec<Effect> {
    let empty_notice = if model.plan.document().is_some_and(|plan| plan.truncated) {
        format!("{empty_notice} The plan is truncated; only retained nodes were searched.")
    } else {
        empty_notice.to_owned()
    };
    plan_jump_filtered(
        model,
        no_doc_notice,
        &empty_notice,
        fallback_label,
        prefix,
        jump,
    )
}

fn plan_jump_merge_join(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to merge join nodes.",
        "No Merge Join nodes in this query plan.",
        "Merge Join",
        "Merge join",
        crate::app::plan::PlanView::jump_to_next_merge_join,
    )
}

fn plan_jump_materialize(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to materialize nodes.",
        "No Materialize or Memoize nodes in this query plan.",
        "Materialize",
        "Materialize",
        crate::app::plan::PlanView::jump_to_next_materialize,
    )
}

fn plan_jump_append(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to append nodes.",
        "No Append or Recursive Union nodes in this query plan.",
        "Append",
        "Append",
        crate::app::plan::PlanView::jump_to_next_append,
    )
}

fn plan_jump_limit(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Limit nodes.",
        "No Limit nodes in this query plan.",
        "Limit",
        "Limit",
        crate::app::plan::PlanView::jump_to_next_limit,
    )
}

fn plan_jump_modify_table(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to ModifyTable nodes.",
        "No ModifyTable or LockRows nodes in this query plan.",
        "ModifyTable",
        "ModifyTable",
        crate::app::plan::PlanView::jump_to_next_modify_table,
    )
}

fn plan_jump_function_scan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to function scan nodes.",
        "No Function Scan, Values Scan, or ProjectSet nodes in this query plan.",
        "Function scan",
        "Function scan",
        crate::app::plan::PlanView::jump_to_next_function_scan,
    )
}

fn plan_jump_tid_scan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to TID scan nodes.",
        "No Tid Scan or Tid Range Scan nodes in this query plan.",
        "TID scan",
        "TID scan",
        crate::app::plan::PlanView::jump_to_next_tid_scan,
    )
}

fn plan_jump_window(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to WindowAgg nodes.",
        "No WindowAgg nodes in this query plan.",
        "Window",
        "Window",
        crate::app::plan::PlanView::jump_to_next_window,
    )
}

fn plan_jump_multi_loop(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to multi-loop nodes.",
        "No nodes with Actual Loops > 1 in this query plan.",
        "Multi-loop",
        "Multi-loop",
        crate::app::plan::PlanView::jump_to_next_multi_loop,
    )
}

fn plan_jump_subquery_scan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Subquery Scan nodes.",
        "No Subquery Scan nodes in this query plan.",
        "Subquery Scan",
        "Subquery Scan",
        crate::app::plan::PlanView::jump_to_next_subquery_scan,
    )
}

fn plan_jump_setop(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to SetOp nodes.",
        "No SetOp nodes in this query plan.",
        "SetOp",
        "SetOp",
        crate::app::plan::PlanView::jump_to_next_setop,
    )
}

fn plan_jump_lock_rows(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to LockRows nodes.",
        "No LockRows nodes in this query plan.",
        "LockRows",
        "LockRows",
        crate::app::plan::PlanView::jump_to_next_lock_rows,
    )
}

fn plan_jump_values_scan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Values Scan nodes.",
        "No Values Scan nodes in this query plan.",
        "Values Scan",
        "Values Scan",
        crate::app::plan::PlanView::jump_to_next_values_scan,
    )
}

fn plan_jump_unique(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Unique nodes.",
        "No Unique nodes in this query plan.",
        "Unique",
        "Unique",
        crate::app::plan::PlanView::jump_to_next_unique,
    )
}

fn plan_jump_result(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Result nodes.",
        "No Result nodes in this query plan.",
        "Result",
        "Result",
        crate::app::plan::PlanView::jump_to_next_result,
    )
}

fn plan_jump_project_set(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to ProjectSet nodes.",
        "No ProjectSet nodes in this query plan.",
        "ProjectSet",
        "ProjectSet",
        crate::app::plan::PlanView::jump_to_next_project_set,
    )
}

fn plan_jump_recursive_union(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Recursive Union nodes.",
        "No Recursive Union nodes in this query plan.",
        "Recursive Union",
        "Recursive Union",
        crate::app::plan::PlanView::jump_to_next_recursive_union,
    )
}

fn plan_jump_worktable_scan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to WorkTable Scan nodes.",
        "No WorkTable Scan nodes in this query plan.",
        "WorkTable Scan",
        "WorkTable Scan",
        crate::app::plan::PlanView::jump_to_next_worktable_scan,
    )
}

fn plan_jump_sample_scan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Sample Scan nodes.",
        "No Sample Scan nodes in this query plan.",
        "Sample Scan",
        "Sample Scan",
        crate::app::plan::PlanView::jump_to_next_sample_scan,
    )
}

fn plan_jump_table_function(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Table Function Scan nodes.",
        "No Table Function Scan nodes in this query plan.",
        "Table Function Scan",
        "Table Function Scan",
        crate::app::plan::PlanView::jump_to_next_table_function,
    )
}

fn plan_jump_group(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Group nodes.",
        "No Group nodes in this query plan.",
        "Group",
        "Group",
        crate::app::plan::PlanView::jump_to_next_group,
    )
}

fn plan_jump_memoize(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Memoize nodes.",
        "No Memoize nodes in this query plan.",
        "Memoize",
        "Memoize",
        crate::app::plan::PlanView::jump_to_next_memoize,
    )
}

fn plan_jump_incremental_sort(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Incremental Sort nodes.",
        "No Incremental Sort nodes in this query plan.",
        "Incremental Sort",
        "Incremental Sort",
        crate::app::plan::PlanView::jump_to_next_incremental_sort,
    )
}

fn plan_jump_subplan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to SubPlan or InitPlan nodes.",
        "No SubPlan or InitPlan nodes in this query plan.",
        "SubPlan",
        "SubPlan",
        crate::app::plan::PlanView::jump_to_next_subplan,
    )
}

fn plan_jump_index_only_scan(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Index Only Scan nodes.",
        "No Index Only Scan nodes in this query plan.",
        "Index Only Scan",
        "Index Only Scan",
        crate::app::plan::PlanView::jump_to_next_index_only_scan,
    )
}

fn plan_jump_gather(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Gather nodes.",
        "No Gather or Gather Merge nodes in this query plan.",
        "Gather",
        "Gather",
        crate::app::plan::PlanView::jump_to_next_gather,
    )
}

fn plan_jump_merge_append(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Merge Append nodes.",
        "No Merge Append nodes in this query plan.",
        "Merge Append",
        "Merge Append",
        crate::app::plan::PlanView::jump_to_next_merge_append,
    )
}

fn plan_jump_anti_join(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Anti Join nodes.",
        "No Anti Join nodes in this query plan.",
        "Anti Join",
        "Anti Join",
        crate::app::plan::PlanView::jump_to_next_anti_join,
    )
}

fn plan_jump_semi_join(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Semi Join nodes.",
        "No Semi Join nodes in this query plan.",
        "Semi Join",
        "Semi Join",
        crate::app::plan::PlanView::jump_to_next_semi_join,
    )
}

fn plan_jump_outer_join(model: &mut Model) -> Vec<Effect> {
    plan_jump_filtered(
        model,
        "Open a ready query plan before jumping to Outer Join nodes.",
        "No Outer Join nodes in this query plan.",
        "Outer Join",
        "Outer Join",
        crate::app::plan::PlanView::jump_to_next_outer_join,
    )
}

fn plan_jump_heap_fetches(model: &mut Model) -> Vec<Effect> {
    plan_jump_measured(
        model,
        "Open a ready query plan before jumping to heap fetches.",
        "No heap fetches are reported in this query plan (EXPLAIN ANALYZE only).",
        "Index Only Scan",
        "Heap fetches",
        crate::app::plan::PlanView::jump_to_next_heap_fetches,
    )
}

fn plan_jump_lossy_bitmap(model: &mut Model) -> Vec<Effect> {
    plan_jump_measured(
        model,
        "Open a ready query plan before jumping to lossy bitmap scans.",
        "No lossy heap blocks are reported in this query plan (EXPLAIN ANALYZE only).",
        "Bitmap Heap Scan",
        "Lossy bitmap",
        crate::app::plan::PlanView::jump_to_next_lossy_bitmap,
    )
}

fn plan_jump_worker_shortfall(model: &mut Model) -> Vec<Effect> {
    plan_jump_measured(
        model,
        "Open a ready query plan before jumping to worker shortfalls.",
        "No worker shortfall is reported in this query plan (EXPLAIN ANALYZE only).",
        "Gather",
        "Worker shortfall",
        crate::app::plan::PlanView::jump_to_next_worker_shortfall,
    )
}

fn plan_jump_never_executed(model: &mut Model) -> Vec<Effect> {
    plan_jump_measured(
        model,
        "Open a ready query plan before jumping to never-executed nodes.",
        "No never-executed nodes are reported in this query plan (EXPLAIN ANALYZE only).",
        "Plan node",
        "Never executed",
        crate::app::plan::PlanView::jump_to_next_never_executed,
    )
}

fn plan_jump_disk_spill(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to disk-spilling nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_disk_spill() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "node".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!("Jumped to disk spill ({op}) {index} of {total}."));
    } else {
        model.buffer_notice = Some("No disk-spilling nodes in the active query plan.".to_owned());
    }
    Vec::new()
}

fn plan_jump_filter_discard(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before jumping to filter-discarding nodes.".to_owned());
        return Vec::new();
    }
    if let Some((index, total)) = model.plan.jump_to_next_filter_discard() {
        let op = model
            .plan
            .selected_node()
            .map(|node| crate::query::value::sanitize_for_display(&node.node_type))
            .unwrap_or_else(|| "node".to_owned());
        model.focus = Focus::Results;
        model.buffer_notice = Some(format!(
            "Jumped to filter discard ({op}) {index} of {total}."
        ));
    } else {
        model.buffer_notice =
            Some("No filter-discarding nodes in the active query plan.".to_owned());
    }
    Vec::new()
}

fn plan_expand_all(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice = Some("Open a ready query plan before expanding branches.".to_owned());
        return Vec::new();
    }
    let expanded = model.plan.expand_all();
    model.focus = Focus::Results;
    model.buffer_notice = Some(if expanded == 0 {
        "All query plan branches are already expanded.".to_owned()
    } else {
        format!(
            "Expanded {expanded} query plan branch{}.",
            if expanded == 1 { "" } else { "es" }
        )
    });
    Vec::new()
}

fn plan_collapse_all(model: &mut Model) -> Vec<Effect> {
    if model.plan.document().is_none() {
        model.buffer_notice =
            Some("Open a ready query plan before collapsing branches.".to_owned());
        return Vec::new();
    }
    let collapsed = model.plan.collapse_all();
    model.focus = Focus::Results;
    model.buffer_notice = Some(if collapsed == 0 {
        "Query plan branches are already collapsed.".to_owned()
    } else {
        format!(
            "Collapsed {collapsed} query plan branch{}.",
            if collapsed == 1 { "" } else { "es" }
        )
    });
    Vec::new()
}

fn queue_plan_copy_review(
    model: &mut Model,
    kind: crate::app::model::CopyKind,
    text: String,
    source_row: usize,
    column: usize,
) -> Vec<Effect> {
    if !model.clipboard_osc52 {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Disabled);
        return Vec::new();
    }
    let Ok(payload) = crate::clipboard::ClipboardPayload::try_new(text) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    let bytes = payload.len();
    let characters = payload.characters();
    drop(payload);

    model.clipboard_notice = None;
    model.review_scroll = 0;
    model.pending_copy_kind = kind;
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: crate::query::JobId(model.connection_generation),
        source_row,
        column,
        bytes,
        characters,
    });
    Vec::new()
}

fn begin_copy_plan_summary(model: &mut Model) -> Vec<Effect> {
    if model.phase.is_busy() {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }
    let Some(doc) = model.plan.document() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let node_count = doc.node_count;
    let analyzed = usize::from(doc.analyzed);
    let Ok(summary) = doc.render_summary() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    queue_plan_copy_review(
        model,
        crate::app::model::CopyKind::PlanSummary,
        summary,
        node_count,
        analyzed,
    )
}

fn begin_copy_plan_node(model: &mut Model) -> Vec<Effect> {
    if model.phase.is_busy() {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }
    let Some(preorder_index) = model.plan.selected_preorder_index() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let Some(doc) = model.plan.document() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let node_count = doc.node_count;
    let Ok(detail) = doc.render_node_detail(&model.plan.selected_path) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    queue_plan_copy_review(
        model,
        crate::app::model::CopyKind::PlanNode,
        detail,
        preorder_index,
        node_count,
    )
}

fn begin_copy_plan_markdown(model: &mut Model) -> Vec<Effect> {
    if model.phase.is_busy() {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }
    let Some(doc) = model.plan.document() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let node_count = doc.node_count;
    let analyzed = usize::from(doc.analyzed);
    let Ok(markdown) = doc.render_markdown() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    queue_plan_copy_review(
        model,
        crate::app::model::CopyKind::PlanMarkdown,
        markdown,
        node_count,
        analyzed,
    )
}

fn begin_copy_plan_json(model: &mut Model) -> Vec<Effect> {
    if model.phase.is_busy() {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }
    let Some(doc) = model.plan.document() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let node_count = doc.node_count;
    let analyzed = usize::from(doc.analyzed);
    let Ok(json) = doc.render_json() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    queue_plan_copy_review(
        model,
        crate::app::model::CopyKind::PlanJson,
        json,
        node_count,
        analyzed,
    )
}

fn begin_copy_plan_document(
    model: &mut Model,
    kind: crate::app::model::CopyKind,
    render: fn(&crate::query::plan::PlanDocument) -> Result<String, &'static str>,
) -> Vec<Effect> {
    if model.phase.is_busy() {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    }
    let Some(doc) = model.plan.document() else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::Unavailable);
        return Vec::new();
    };
    let node_count = doc.node_count;
    let analyzed = usize::from(doc.analyzed);
    let Ok(payload) = render(doc) else {
        model.clipboard_notice = Some(crate::app::model::ClipboardNotice::OverLimit);
        return Vec::new();
    };
    queue_plan_copy_review(model, kind, payload, node_count, analyzed)
}

fn begin_copy_plan_csv(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanCsv,
        crate::query::plan::PlanDocument::render_csv,
    )
}

fn begin_copy_plan_tsv(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanTsv,
        crate::query::plan::PlanDocument::render_tsv,
    )
}

fn begin_copy_plan_yaml(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanYaml,
        crate::query::plan::PlanDocument::render_yaml,
    )
}

fn begin_copy_plan_ndjson(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanNdjson,
        crate::query::plan::PlanDocument::render_ndjson,
    )
}

fn begin_copy_plan_mermaid(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanMermaid,
        crate::query::plan::PlanDocument::render_mermaid,
    )
}

fn begin_copy_plan_dot(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanDot,
        crate::query::plan::PlanDocument::render_dot,
    )
}

fn begin_copy_plan_toml(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanToml,
        crate::query::plan::PlanDocument::render_toml,
    )
}

fn begin_copy_plan_xml(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanXml,
        crate::query::plan::PlanDocument::render_xml,
    )
}

fn begin_copy_plan_html(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanHtml,
        crate::query::plan::PlanDocument::render_html,
    )
}

fn begin_copy_plan_ascii(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanAscii,
        crate::query::plan::PlanDocument::render_ascii,
    )
}

fn begin_copy_plan_tree(model: &mut Model) -> Vec<Effect> {
    begin_copy_plan_document(
        model,
        crate::app::model::CopyKind::PlanTree,
        crate::query::plan::PlanDocument::render_tree,
    )
}

/// Re-derives the selected value after a copy confirmation and wraps it for the
/// transport. Any changed identity or count is a stale candidate, not a guess.
fn copy_payload_for_candidate(
    model: &Model,
    candidate: crate::app::model::PendingCopy,
) -> Option<crate::clipboard::ClipboardPayload> {
    let payload = match model.pending_copy_kind {
        crate::app::model::CopyKind::StatementSql => {
            if model.editor.revision() != candidate.result_job.0 {
                return None;
            }
            crate::query::statement_ops::extract_statement_for_copy(
                model.editor.text(),
                model.editor.cursor(),
            )
            .ok()?
            .text
        }
        crate::app::model::CopyKind::ObjectQualifiedName => {
            if model.focus != Focus::Objects
                || model.phase.is_busy()
                || model.connection_generation != candidate.result_job.0
                || model.tree.selected != candidate.source_row
            {
                return None;
            }
            let (object, _) = model.tree.selected_object_with_columns()?;
            crate::query::object_sql::build_qualified_name_sql(&object.schema, &object.name).ok()?
        }
        crate::app::model::CopyKind::PlanSummary => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_summary().ok()?
        }
        crate::app::model::CopyKind::PlanNode => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.column
                || model.plan.selected_preorder_index() != Some(candidate.source_row)
            {
                return None;
            }
            doc.render_node_detail(&model.plan.selected_path).ok()?
        }
        crate::app::model::CopyKind::PlanMarkdown => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_markdown().ok()?
        }
        crate::app::model::CopyKind::PlanJson => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_json().ok()?
        }
        crate::app::model::CopyKind::PlanCsv => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_csv().ok()?
        }
        crate::app::model::CopyKind::PlanTsv => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_tsv().ok()?
        }
        crate::app::model::CopyKind::PlanYaml => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_yaml().ok()?
        }
        crate::app::model::CopyKind::PlanNdjson => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_ndjson().ok()?
        }
        crate::app::model::CopyKind::PlanMermaid => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_mermaid().ok()?
        }
        crate::app::model::CopyKind::PlanDot => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_dot().ok()?
        }
        crate::app::model::CopyKind::PlanToml => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_toml().ok()?
        }
        crate::app::model::CopyKind::PlanXml => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_xml().ok()?
        }
        crate::app::model::CopyKind::PlanHtml => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_html().ok()?
        }
        crate::app::model::CopyKind::PlanAscii => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_ascii().ok()?
        }
        crate::app::model::CopyKind::PlanTree => {
            if model.phase.is_busy() || model.connection_generation != candidate.result_job.0 {
                return None;
            }
            let doc = model.plan.document()?;
            if doc.node_count != candidate.source_row
                || usize::from(doc.analyzed) != candidate.column
            {
                return None;
            }
            doc.render_tree().ok()?
        }
        other => {
            if model.focus != Focus::Results
                || model.phase.is_busy()
                || model.plan.is_visible()
                || model.last_execution.as_ref()?.job != candidate.result_job
            {
                return None;
            }
            let set = model.visible_result().filter(|set| set.is_available())?;
            match other {
                crate::app::model::CopyKind::Cell => {
                    if model.selected_source_row() != Some(candidate.source_row)
                        || model.selected_column != candidate.column
                        || !model
                            .result_grid
                            .visible_columns(set.columns.len())
                            .contains(&candidate.column)
                    {
                        return None;
                    }
                    set.rows
                        .get(candidate.source_row)?
                        .get(candidate.column)?
                        .raw()?
                        .to_owned()
                }
                kind @ (crate::app::model::CopyKind::RowJson
                | crate::app::model::CopyKind::RowCsv
                | crate::app::model::CopyKind::RowTsv
                | crate::app::model::CopyKind::RowMarkdown
                | crate::app::model::CopyKind::RowYaml
                | crate::app::model::CopyKind::RowHtml
                | crate::app::model::CopyKind::RowToml
                | crate::app::model::CopyKind::RowXml
                | crate::app::model::CopyKind::RowSqlValues
                | crate::app::model::CopyKind::RowAscii
                | crate::app::model::CopyKind::RowPsqlExpanded
                | crate::app::model::CopyKind::RowCopyStdin) => {
                    if model.selected_source_row() != Some(candidate.source_row) {
                        return None;
                    }
                    build_retained_copy_text(model, kind, set, candidate.source_row).ok()?
                }
                kind @ (crate::app::model::CopyKind::TableMarkdown
                | crate::app::model::CopyKind::TableCsv
                | crate::app::model::CopyKind::TableJson
                | crate::app::model::CopyKind::TableTsv
                | crate::app::model::CopyKind::TableNdjson
                | crate::app::model::CopyKind::TableInsertSql
                | crate::app::model::CopyKind::TableValuesCte
                | crate::app::model::CopyKind::TableYaml
                | crate::app::model::CopyKind::TableColumnarJson
                | crate::app::model::CopyKind::TableHtml
                | crate::app::model::CopyKind::TableSqlValues
                | crate::app::model::CopyKind::TableToml
                | crate::app::model::CopyKind::TableXml
                | crate::app::model::CopyKind::TableAscii
                | crate::app::model::CopyKind::TablePsql
                | crate::app::model::CopyKind::TablePsqlExpanded
                | crate::app::model::CopyKind::TableCopyStdin
                | crate::app::model::CopyKind::TableTypedValuesCte
                | crate::app::model::CopyKind::TableCreateTableSql) => {
                    build_retained_copy_text(model, kind, set, candidate.source_row).ok()?
                }
                kind @ (crate::app::model::CopyKind::ColumnValues
                | crate::app::model::CopyKind::ColumnDistinctValues
                | crate::app::model::CopyKind::ColumnInList
                | crate::app::model::CopyKind::ColumnJsonArray
                | crate::app::model::CopyKind::ColumnSqlLiterals
                | crate::app::model::CopyKind::ColumnMarkdownList
                | crate::app::model::CopyKind::TableUpsertSql) => {
                    if model.selected_column != candidate.column {
                        return None;
                    }
                    build_retained_copy_text(model, kind, set, candidate.source_row).ok()?
                }
                crate::app::model::CopyKind::ColumnStats => {
                    if model.selected_column != candidate.column
                        || model.displayed_rows().len() != candidate.source_row
                    {
                        return None;
                    }
                    build_retained_copy_text(
                        model,
                        crate::app::model::CopyKind::ColumnStats,
                        set,
                        candidate.source_row,
                    )
                    .ok()?
                }
                crate::app::model::CopyKind::StatementSql
                | crate::app::model::CopyKind::ObjectQualifiedName
                | crate::app::model::CopyKind::PlanSummary
                | crate::app::model::CopyKind::PlanNode
                | crate::app::model::CopyKind::PlanMarkdown
                | crate::app::model::CopyKind::PlanJson
                | crate::app::model::CopyKind::PlanCsv
                | crate::app::model::CopyKind::PlanTsv
                | crate::app::model::CopyKind::PlanYaml
                | crate::app::model::CopyKind::PlanNdjson
                | crate::app::model::CopyKind::PlanMermaid
                | crate::app::model::CopyKind::PlanDot
                | crate::app::model::CopyKind::PlanToml
                | crate::app::model::CopyKind::PlanXml
                | crate::app::model::CopyKind::PlanHtml
                | crate::app::model::CopyKind::PlanAscii
                | crate::app::model::CopyKind::PlanTree => return None,
            }
        }
    };
    if payload.len() != candidate.bytes || payload.chars().count() != candidate.characters {
        return None;
    }
    crate::clipboard::ClipboardPayload::try_new(payload).ok()
}

/// Handles input while a replacement value is being typed for a cell update.
///
/// The value stays in the secret prompt until the planner has accepted it. A
/// refusal leaves the prompt open so the operator can correct the value, while
/// a changed result clears it as stale rather than guessing at a new row.
fn update_prompt_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let Some(mut prompt) = model.update_prompt.take() else {
        return Vec::new();
    };
    match action {
        Action::Insert(character) => {
            if !prompt.append(character.encode_utf8(&mut [0_u8; 4])) {
                model.cell_update_notice =
                    Some(crate::structured::Error::Limit.description().into());
            }
            model.update_prompt = Some(prompt);
            Vec::new()
        }
        Action::Backspace => {
            prompt.backspace();
            model.update_prompt = Some(prompt);
            Vec::new()
        }
        Action::Activate | Action::RunBuffer => {
            if !update_candidate_is_current(model, &prompt.candidate) {
                model.cell_update_notice = Some(
                    "The result or selection changed; the cell update was discarded.".to_owned(),
                );
                return Vec::new();
            }
            let Some(set) = model.visible_result() else {
                model.cell_update_notice =
                    Some("The retained result is gone; the cell update was discarded.".to_owned());
                return Vec::new();
            };
            let Some(selected_row) = model.selected_source_row() else {
                model.cell_update_notice = Some(
                    "The selected result row is gone; the cell update was discarded.".to_owned(),
                );
                return Vec::new();
            };
            let Some(row) = set.rows.get(selected_row) else {
                model.cell_update_notice = Some(
                    "The selected result row is gone; the cell update was discarded.".to_owned(),
                );
                return Vec::new();
            };
            let relation_columns = prompt
                .relation
                .columns
                .iter()
                .map(|column| crate::query::UpdateColumn {
                    name: column.name.clone(),
                    primary_key: column.primary_key,
                })
                .collect::<Vec<_>>();
            let plan = if let Some(patch) = prompt.patch {
                let column = model.selected_column;
                let replacement = crate::app::inspect::structured_view(set, selected_row, column)
                    .ok_or(crate::structured::Error::NotEditable)
                    .and_then(|tree| tree)
                    .and_then(|tree| tree.replace(patch.node, prompt.replacement()));
                let replacement = match replacement {
                    Ok(value) => value,
                    Err(error) => {
                        model.cell_update_notice = Some(error.description().to_owned());
                        model.update_prompt = Some(prompt);
                        return Vec::new();
                    }
                };
                let Some(info) = set.structured_column(column) else {
                    return Vec::new();
                };
                let Some(origin) = info.origin else {
                    return Vec::new();
                };
                crate::query::update::plan_guarded_update(
                    &prompt.source,
                    &prompt.relation.schema,
                    &prompt.relation.relation,
                    &set.columns,
                    row,
                    &relation_columns,
                    crate::query::update::GuardedValue {
                        text: &replacement,
                        origin,
                        kind: info.kind,
                    },
                )
            } else {
                crate::query::plan_update(
                    &prompt.source,
                    &prompt.relation.schema,
                    &prompt.relation.relation,
                    &set.columns,
                    row,
                    &relation_columns,
                    prompt.replacement(),
                )
            };
            match plan {
                Ok(plan) => {
                    model.review_scroll = 0;
                    model.pending_update = Some(PendingUpdate {
                        candidate: prompt.candidate,
                        relation: prompt.relation,
                        plan,
                    });
                    model.cell_update_notice =
                        Some("Review the generated UPDATE. Nothing has been sent yet.".to_owned());
                }
                Err(error) => {
                    model.cell_update_notice = Some(error.to_string());
                    model.update_prompt = Some(prompt);
                }
            }
            Vec::new()
        }
        Action::Dismiss | Action::Cancel => {
            model.cell_update_notice = None;
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => {
            // The value prompt owns the keyboard until review or dismissal.
            model.update_prompt = Some(prompt);
            Vec::new()
        }
    }
}

/// Handles the final, one-shot confirmation of a generated update.
fn pending_update_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if review_action(model, crate::ui::review::Kind::Update, &action) {
        return Vec::new();
    }
    let Some(pending) = model.pending_update.take() else {
        return Vec::new();
    };
    match action {
        Action::Activate | Action::RunBuffer => {
            if !update_candidate_is_current(model, &pending.candidate) {
                model.cell_update_notice = Some(
                    "The result or selection changed; the cell update was discarded.".to_owned(),
                );
                return Vec::new();
            }
            if !model.connection.is_usable() {
                model.cell_update_notice =
                    Some("The connection is not usable; nothing was sent.".to_owned());
                return Vec::new();
            }
            if model.environment().is_production() {
                model.cell_update_notice = Some(
                    "Cell updates are refused on production-classified connections; nothing was sent."
                        .to_owned(),
                );
                return Vec::new();
            }
            if model.connection.info().is_some_and(|info| info.read_only) {
                model.cell_update_notice = Some(
                    "Cell updates are refused on a read-only session; nothing was sent.".to_owned(),
                );
                return Vec::new();
            }
            if model.transaction == crate::query::result::TransactionState::Failed {
                model.cell_update_notice = Some(
                    "The transaction is failed; recover it before sending a cell update."
                        .to_owned(),
                );
                return Vec::new();
            }
            let sql = pending.plan.sql_template.clone();
            let parameters = pending.plan.parameters.clone();
            let effects = start_with_parameters(model, sql, None, Some(parameters));
            if effects.is_empty() {
                model.cell_update_notice =
                    Some("The generated UPDATE could not be started; nothing was sent.".to_owned());
            } else {
                model.running_cell_update = true;
                model.cell_update_notice =
                    Some("Sending the generated UPDATE once. The SELECT will not be rerun automatically.".to_owned());
            }
            effects
        }
        Action::Dismiss | Action::Cancel => {
            model.cell_update_notice = None;
            Vec::new()
        }
        Action::Quit => {
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => {
            // Review owns the keyboard so navigation cannot change the row
            // underneath the statement shown for confirmation.
            model.pending_update = Some(pending);
            Vec::new()
        }
    }
}

/// Returns whether a value-free update candidate still names the current cell.
fn update_candidate_is_current(model: &Model, candidate: &UpdateCandidate) -> bool {
    if model.focus != Focus::Results
        || model.phase.is_busy()
        || model.plan.is_visible()
        || model.last_execution.as_ref().map(|execution| execution.job)
            != Some(candidate.result_job)
        || model.selected_source_row() != Some(candidate.source_row)
        || model.selected_column != candidate.result_column
        || model.last_sql.as_deref() != Some(candidate.source_sql.as_str())
    {
        return false;
    }
    model.visible_result().is_some_and(|set| {
        model
            .result_grid
            .visible_columns(set.columns.len())
            .contains(&candidate.result_column)
            && set
                .rows
                .get(candidate.source_row)
                .and_then(|row| row.get(candidate.result_column))
                .is_some()
    })
}

/// Starts an explicit refresh from the retained result source.
fn begin_refresh_result(model: &mut Model) -> Vec<Effect> {
    let source = match crate::app::discovery::retained_result_refresh_source(model) {
        Ok(source) => source,
        Err(reason) => {
            model.refresh_notice = Some(reason);
            say_unseen(model, model.refresh_notice.clone());
            return Vec::new();
        }
    };

    // Keep this marker through the existing named-parameter prompt. It is
    // cleared when the prompt is dismissed or when execution starts, so a
    // later ordinary run cannot inherit refresh semantics.
    model.refresh_pending = true;
    model.refresh_notice = Some(
        "Refreshing the retained result; the editor is unchanged and nothing is sent until any parameters are entered."
            .to_owned(),
    );
    let effects = start(model, source, Some(SubmissionSource::RetainedResult));
    if model.parameter_prompt.is_none() && effects.is_empty() {
        model.refresh_pending = false;
        model.refresh_notice =
            Some("The retained result refresh could not be started; nothing was sent.".to_owned());
    }
    effects
}

/// Starts the value-free source analysis and live metadata lookup for a cell.
fn begin_cell_update(model: &mut Model) -> Vec<Effect> {
    begin_cell_update_with_patch(model, None)
}

fn begin_cell_update_with_patch(
    model: &mut Model,
    patch: Option<crate::app::inspect::Patch>,
) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    let first = if model.phase.is_busy() {
        Some("Wait for the current query")
    } else if model.plan.is_loading() {
        Some("Wait for the query plan")
    } else if model.plan.is_visible() {
        Some("Close the query plan")
    } else if model.visible_result().is_none() {
        Some("Run a query that returns rows")
    } else if model.focus != Focus::Results {
        Some("Focus Results on a retained cell")
    } else {
        None
    };
    if let Some(first) = first {
        model.cell_update_notice = Some(format!("{first} before generating an UPDATE."));
        return Vec::new();
    }
    if model.environment().is_production() {
        model.cell_update_notice = Some(
            "Cell updates are refused on production-classified connections; nothing was sent."
                .to_owned(),
        );
        return Vec::new();
    }
    if model.connection.info().is_some_and(|info| info.read_only) {
        model.cell_update_notice =
            Some("Cell updates are refused on a read-only session; nothing was sent.".to_owned());
        return Vec::new();
    }
    if !model.connection.is_usable() {
        model.cell_update_notice = Some(
            "The connection is not usable; nothing was sent. Reconnect before generating an UPDATE."
                .to_owned(),
        );
        return Vec::new();
    }
    if model.transaction == crate::query::result::TransactionState::Failed {
        model.cell_update_notice =
            Some("The transaction is failed; recover it before generating an UPDATE.".to_owned());
        return Vec::new();
    }

    let Some(result_job) = model.last_execution.as_ref().map(|execution| execution.job) else {
        model.cell_update_notice =
            Some("There is no retained execution to update from.".to_owned());
        return Vec::new();
    };
    let Some(source_row) = model.selected_source_row() else {
        model.cell_update_notice =
            Some("Select a retained result row before generating an UPDATE.".to_owned());
        return Vec::new();
    };
    let Some(source_sql) = model.last_sql.clone() else {
        model.cell_update_notice = Some(
            "The retained result has no SQL source, so a safe UPDATE cannot be generated."
                .to_owned(),
        );
        return Vec::new();
    };
    let Some(set) = model.visible_result() else {
        model.cell_update_notice = Some("There is no retained result to update from.".to_owned());
        return Vec::new();
    };
    let visible = model.result_grid.visible_columns(set.columns.len());
    if !visible.contains(&model.selected_column)
        || set
            .rows
            .get(source_row)
            .and_then(|row| row.get(model.selected_column))
            .is_none()
    {
        model.cell_update_notice =
            Some("Select a visible result cell before generating an UPDATE.".to_owned());
        return Vec::new();
    }
    let source =
        match crate::query::parse_update_source(&source_sql, &set.columns, model.selected_column) {
            Ok(source) => source,
            Err(error) => {
                model.cell_update_notice = Some(error.to_string());
                return Vec::new();
            }
        };
    let request = model.allocate_update_request();
    let candidate = UpdateCandidate {
        result_job,
        source_row,
        result_column: model.selected_column,
        source_sql,
    };
    model.update_lookup = Some(UpdateLookup {
        patch,
        request,
        candidate,
        source: source.clone(),
    });
    model.cell_update_notice = Some(format!(
        "Checking read-only status and primary-key metadata for {}.{}.",
        crate::postgres::metadata::quote_identifier(
            source.relation.schema.as_deref().unwrap_or("search_path")
        ),
        crate::postgres::metadata::quote_identifier(&source.relation.relation)
    ));
    vec![Effect::LoadUpdateTarget {
        request,
        relation: source.relation,
    }]
}

/// Applies a live metadata response to the still-current update candidate.
fn finish_update_target(
    model: &mut Model,
    request: u64,
    result: Result<crate::postgres::metadata::UpdateRelation, crate::diagnostics::Diagnostic>,
    transaction: Option<crate::query::result::TransactionState>,
) -> Vec<Effect> {
    if model
        .update_lookup
        .as_ref()
        .is_none_or(|lookup| lookup.request != request)
    {
        return Vec::new();
    }
    let lookup = model
        .update_lookup
        .take()
        .expect("checked update lookup identity");
    if let Some(transaction) = transaction {
        model.transaction = transaction;
    }
    if update_lookup_has_newer_owner(model) {
        model.cell_update_notice = Some(
            "Cell update metadata was discarded because another input or review is active. Finish or cancel it, then regenerate the cell update; nothing was sent."
                .to_owned(),
        );
        return Vec::new();
    }
    if !update_candidate_is_current(model, &lookup.candidate) {
        model.cell_update_notice =
            Some("The result or selection changed; the cell update was discarded.".to_owned());
        return Vec::new();
    }
    let relation = match result {
        Ok(relation) => relation,
        Err(error) => {
            model.cell_update_notice = Some(format!(
                "Cell update refused ({}). No UPDATE was sent.",
                error.headline
            ));
            return Vec::new();
        }
    };
    if !matches!(
        relation.kind,
        crate::postgres::metadata::ObjectKind::Table
            | crate::postgres::metadata::ObjectKind::PartitionedTable
    ) {
        model.cell_update_notice = Some(format!(
            "Cell updates are supported only for ordinary or partitioned tables, not {}.",
            relation.kind.singular()
        ));
        return Vec::new();
    }
    if !relation.readable {
        model.cell_update_notice = Some(
            "The current role can no longer read the resolved relation; nothing was sent."
                .to_owned(),
        );
        return Vec::new();
    }
    if !relation.writable {
        model.cell_update_notice = Some(
            "The current role cannot UPDATE the resolved relation; nothing was sent.".to_owned(),
        );
        return Vec::new();
    }
    // The key is matched against cell text, so a rounded float key can select
    // another row.
    let key_positions: Vec<usize> = relation
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .filter_map(|column| {
            lookup
                .source
                .projected_columns
                .iter()
                .position(|name| name == &column.name)
        })
        .collect();
    if model.floats_rounded(&key_positions) {
        model.cell_update_notice = Some(format!(
            "Cell update refused: {ROUNDED_FLOAT_REASON}. No UPDATE was sent."
        ));
        return Vec::new();
    }
    let mut prompt = UpdatePrompt::new(lookup.candidate, lookup.source, relation);
    prompt.patch = lookup.patch;
    model.update_prompt = Some(prompt);
    model.cell_update_notice = None;
    Vec::new()
}

/// An asynchronous lookup may not replace a newer input owner. Its candidate
/// identity can still be current even though the user opened another prompt.
fn update_lookup_has_newer_owner(model: &Model) -> bool {
    crate::ui::review::active_kind(model).is_some()
        || model.password_prompt.is_some()
        || model.name_prompt.is_some()
        || model.connection_details
        || model.prefix_pending
        || model.update_prompt.is_some()
        || model.palette.is_some()
        || model.help_open
        || pane_input_owned(model)
}

/// Starts a plain plan immediately or stages an analyzed plan for confirmation.
fn begin_plan(model: &mut Model, analyze: bool) -> Vec<Effect> {
    let action = if analyze {
        Action::AnalyzePlan
    } else {
        Action::ExplainPlan
    };
    if !model.connection.is_usable()
        || model.is_tx_or_query_busy()
        || model.transaction == crate::query::result::TransactionState::Failed
    {
        return refuse(model, &action);
    }
    let Some(source) = error_location::source_at_cursor(model.editor.text(), model.editor.cursor())
    else {
        return refuse(model, &action);
    };
    let sql = model.editor.text()[source.start..source.end]
        .trim()
        .to_owned();
    if sql.is_empty() || super::discovery::is_explain_statement(&sql) {
        return refuse(model, &action);
    }
    if statements::single_statement(&sql).is_none() {
        if let Some(refusal) = statements::legacy_count_refusal(&sql, "planning a statement") {
            model.error = Some(refusal);
            clear_error_location(model);
            return Vec::new();
        }
        return refuse(model, &action);
    }
    let impact = crate::query::classify_sql(&sql);
    if analyze {
        let required = model
            .connection
            .info()
            .map_or_else(String::new, |info| info.database.clone());
        model.review_scroll = 0;
        model.pending_plan = Some(crate::app::model::PendingPlan {
            sql,
            impact,
            typed: String::new(),
            required,
        });
        return Vec::new();
    }
    start_plan(model, sql, false, impact)
}

/// Starts a plan request after its safety gate has been satisfied.
fn start_plan(
    model: &mut Model,
    sql: String,
    analyzed: bool,
    _impact: crate::query::Impact,
) -> Vec<Effect> {
    if !model.connection.is_usable()
        || model.is_tx_or_query_busy()
        || model.transaction == crate::query::result::TransactionState::Failed
    {
        return Vec::new();
    }
    if statements::single_statement(&sql).is_none() || super::discovery::is_explain_statement(&sql)
    {
        return Vec::new();
    }
    let job = model.allocate_job();
    model.plan = crate::app::PlanView::loading(job, analyzed);
    model.pending_copy = None;
    model.clipboard_notice = None;
    model.update_lookup = None;
    model.update_prompt = None;
    model.pending_update = None;
    model.cell_update_notice = None;
    model.refresh_notice = None;
    model.running_sql = None;
    model.running_parameterized = false;
    model.running_cell_update = false;
    model.running_refresh = false;
    model.refresh_pending = false;
    model.running_source = None;
    let previous_focus = model.focus;
    model.focus = Focus::Results;
    if model.focus != previous_focus && model.allows_motion() {
        model.motion.begin_focus_pulse();
    }
    model.phase = QueryPhase::Running { job, statements: 1 };
    model.running_for = Some(std::time::Duration::ZERO);
    model.error = None;
    clear_error_location(model);
    vec![Effect::Explain {
        job,
        sql,
        analyze: analyzed,
    }]
}

/// Completes a plan request without touching ordinary result or history state.
fn finish_plan(model: &mut Model, execution: crate::app::PlanExecution) -> Vec<Effect> {
    if model.phase.job() != Some(execution.job) || model.plan.job() != Some(execution.job) {
        return Vec::new();
    }
    model.phase = QueryPhase::Idle;
    model.running_for = None;
    model.transaction = execution.transaction;
    if matches!(
        model.transaction,
        crate::query::result::TransactionState::Autocommit
            | crate::query::result::TransactionState::Unknown
    ) {
        model.savepoints.clear();
        model.active_tx_isolation = None;
    }
    model.focus = Focus::Results;

    if execution.connection_lost {
        connection_lost_cleanup(model);
        return Vec::new();
    }

    match execution.result {
        Ok(document) => {
            let has_nodes = document.node_count > 0;
            model.plan.ready(document);
            if has_nodes && model.allows_motion() {
                model.motion.begin_plan_sweep();
            }
        }
        Err(error) => model.plan.failed(
            execution.analyzed,
            error.headline,
            error
                .next_action
                .unwrap_or_else(|| "correct the statement, then try the plan again".to_owned()),
        ),
    }
    Vec::new()
}

/// Selects one SQL statement, keeping a watch directive's editor context.
fn run_statement(model: &mut Model) -> Vec<Effect> {
    if model.phase.is_busy() {
        return refuse_run(model);
    }
    let text = model.editor.text();
    let cursor = model.editor.cursor();
    let Some(mut source) = error_location::source_at_cursor(text, cursor) else {
        return refuse_run(model);
    };
    if let Some(watch_start) = crate::metacommand::watch_start(text) {
        if cursor >= watch_start {
            // Directives consume the line, including malformed text after ';'.
            let on_directive = text[watch_start..]
                .split_once('\n')
                .is_none_or(|(line, rest)| {
                    cursor <= watch_start + line.len() || rest.trim().is_empty()
                });
            if on_directive {
                return run_statement_watch(model, watch_start);
            }
        } else if (source.start..=source.end).contains(&watch_start) {
            let Some(sql_source) = error_location::source_at_cursor(&text[..watch_start], cursor)
            else {
                return run_statement_watch(model, watch_start);
            };
            source = sql_source;
        }
    }

    let sql = &text[source.start..source.end];
    if crate::metacommand::contains_watch_directive(sql) {
        return report_run_error(
            model,
            crate::diagnostics::Diagnostic::new(
                crate::diagnostics::DiagnosticKind::Usage,
                "Watch must follow the SQL",
                r"starting \watch",
            )
            .next_action(r"Put \watch after the final SQL statement, or on its own in a tab."),
        );
    }
    run(model, sql.to_owned(), Some(source))
}

/// Validates the whole directive before limiting a companion watch to one SQL statement.
fn run_statement_watch(model: &mut Model, watch_start: usize) -> Vec<Effect> {
    use crate::metacommand::MetaCommand;

    let text = model.editor.text();
    let (command, statement) = match crate::metacommand::parse_input(text) {
        Some(Ok(MetaCommand::StartWatch {
            interval_secs,
            companion_sql: Some(_),
        })) => {
            let prefix = &text[..watch_start];
            let Some(statement) = error_location::source_at_cursor(prefix, prefix.len()) else {
                return report_run_error(
                    model,
                    crate::diagnostics::Diagnostic::new(
                        crate::diagnostics::DiagnosticKind::Usage,
                        r"No statement before \watch",
                        r"starting \watch",
                    )
                    .next_action(
                        r"Put a SQL statement before \watch, or put \watch on its own in a tab.",
                    ),
                );
            };
            let command = MetaCommand::StartWatch {
                interval_secs,
                companion_sql: Some(text[statement.start..statement.end].to_owned()),
            };
            (command, Some(statement))
        }
        Some(Ok(command)) => (command, None),
        Some(Err(diag)) => return report_run_error(model, diag),
        None => return Vec::new(),
    };
    let source = Some(model.editor_submission(statement));
    run_metacommand(model, command, source)
}

fn report_run_error(model: &mut Model, diag: crate::diagnostics::Diagnostic) -> Vec<Effect> {
    model.error = Some(diag);
    clear_error_location(model);
    Vec::new()
}

/// Starts an execution, interpreting `psql`-style meta-commands first, refusing when
/// there is nothing to run or nowhere to run it, and holding it back when the target is
/// production and it is not a read.
fn run(model: &mut Model, sql: String, statement: Option<StatementSource>) -> Vec<Effect> {
    if model.phase.is_busy() || sql.trim().is_empty() {
        return refuse_run(model);
    }
    let source = Some(model.editor_submission(statement));
    if crate::metacommand::contains_metacommand(&sql) {
        match crate::metacommand::parse_input(&sql) {
            Some(Ok(cmd)) => return run_metacommand(model, cmd, source),
            None => {}
            Some(Err(diag)) => return report_run_error(model, diag),
        }
    }
    run_sql_statement(model, sql, source, None)
}

/// Applies or dispatches a parsed `psql`-style meta-command.
fn run_metacommand(
    model: &mut Model,
    command: crate::metacommand::MetaCommand,
    source: Option<SubmissionSource>,
) -> Vec<Effect> {
    match command {
        crate::metacommand::MetaCommand::ToggleExpanded(explicit) => {
            model.expanded_row = explicit.unwrap_or(!model.expanded_row);
            row_layout_notice(model);
            Vec::new()
        }
        crate::metacommand::MetaCommand::ToggleTiming(explicit) => {
            model.timing_display = match explicit {
                Some(true) => crate::app::model::TimingDisplay::Always,
                Some(false) => crate::app::model::TimingDisplay::Off,
                None => match model.timing_display {
                    crate::app::model::TimingDisplay::Always => {
                        crate::app::model::TimingDisplay::Off
                    }
                    crate::app::model::TimingDisplay::Threshold200ms
                    | crate::app::model::TimingDisplay::Off => {
                        crate::app::model::TimingDisplay::Always
                    }
                },
            };
            model.buffer_notice = Some(
                if model.timing_display == crate::app::model::TimingDisplay::Off {
                    "Timing is off."
                } else {
                    "Timing is on."
                }
                .to_owned(),
            );
            Vec::new()
        }
        crate::metacommand::MetaCommand::StopWatch => apply_action(model, Action::StopWatch),
        crate::metacommand::MetaCommand::Help => {
            let set = crate::metacommand::help_result();
            let columns = set.columns.clone();
            model.error = None;
            model.error_expanded = false;
            clear_error_location(model);
            model.plan.clear();
            model.selected_row = 0;
            model.selected_column = 0;
            model.result_filter.clear();
            model.result_filtering = false;
            model.inspector = None;
            model.last_sql = None;
            model.result_floats_rounded = false;
            model.last_execution = Some(crate::query::result::Execution {
                job: model.allocate_job(),
                statements: vec![crate::query::result::StatementResult {
                    result_set: Some(set),
                    rows_affected: None,
                    elapsed: std::time::Duration::ZERO,
                    notices: Vec::new(),
                }],
                status: ExecutionStatus::Succeeded,
                elapsed: std::time::Duration::ZERO,
                error: None,
                transaction: model.transaction,
                notice_report: crate::query::result::NoticeReport::default(),
            });
            model.result_grid.reset_for_result(&columns);
            model.focus = Focus::Results;
            Vec::new()
        }
        crate::metacommand::MetaCommand::CatalogQuery { sql, .. } => {
            run_sql_statement(model, sql, source, None)
        }
        crate::metacommand::MetaCommand::StartWatch {
            interval_secs,
            companion_sql,
        } => {
            if !model.connection.is_usable() {
                return refuse_run(model);
            }
            let (target_sql, mut source) = match companion_sql {
                Some(sql) => (Some(sql), source),
                None => (model.last_sql.clone(), Some(SubmissionSource::WatchedQuery)),
            };
            let Some(mut target_sql) = target_sql else {
                model.error = Some(
                    crate::diagnostics::Diagnostic::new(
                        crate::diagnostics::DiagnosticKind::Usage,
                        "No query available to watch",
                        "starting \\watch",
                    )
                    .next_action("Run a query first or write `SELECT ...; \\watch 2`."),
                );
                clear_error_location(model);
                return Vec::new();
            };
            if crate::metacommand::contains_metacommand(&target_sql) {
                match crate::metacommand::parse_input(&target_sql) {
                    Some(Ok(crate::metacommand::MetaCommand::CatalogQuery { sql, .. })) => {
                        target_sql = sql;
                        source = Some(SubmissionSource::WatchedQuery);
                    }
                    Some(Ok(_)) => {
                        model.error = Some(
                            crate::diagnostics::Diagnostic::new(
                                crate::diagnostics::DiagnosticKind::Usage,
                                "Cannot watch a local client toggle or help command",
                                "starting \\watch",
                            )
                            .next_action(
                                "Provide a SQL query or catalog meta-command such as `\\dt`.",
                            ),
                        );
                        clear_error_location(model);
                        return Vec::new();
                    }
                    None => {}
                    Some(Err(diag)) => {
                        model.error = Some(diag);
                        clear_error_location(model);
                        return Vec::new();
                    }
                }
            }
            if let Err(diag) = crate::metacommand::validate_watch_parameters(&target_sql) {
                model.error = Some(diag);
                clear_error_location(model);
                return Vec::new();
            }
            run_sql_statement(model, target_sql, source, Some(interval_secs))
        }
    }
}

/// Starts an ordinary run or the first iteration of a watch.
fn run_sql_statement(
    model: &mut Model,
    sql: String,
    source: Option<SubmissionSource>,
    watch_interval_secs: Option<u64>,
) -> Vec<Effect> {
    if !model.connection.is_usable() || model.is_tx_or_query_busy() || sql.trim().is_empty() {
        return refuse_run(model);
    }
    let parsed = statements::split(&sql);
    if parsed.is_empty() {
        return refuse_run(model);
    }

    // The advisory classification decides which PROD submissions need
    // a review. That review authorizes one execution.
    let impact = crate::query::classify_sql(&sql);
    if model.environment().is_production() && impact.needs_confirmation() {
        if watch_interval_secs.is_some() {
            model.error = Some(
                crate::diagnostics::Diagnostic::new(
                    crate::diagnostics::DiagnosticKind::Usage,
                    "PROD watch needs a read query",
                    r"starting \watch",
                )
                .next_action("Run the SQL by itself for a single reviewed execution."),
            );
            clear_error_location(model);
            return Vec::new();
        }
        let required = model
            .connection
            .info()
            .map_or_else(String::new, |info| info.database.clone());
        model.review_scroll = 0;
        model.pending_run = Some(crate::app::model::PendingRun {
            sql,
            impact,
            typed: String::new(),
            required,
            source,
        });
        return Vec::new();
    }

    let effects = start(model, sql, source);
    if let (Some(interval_secs), [Effect::Execute { sql, .. }]) =
        (watch_interval_secs, effects.as_slice())
    {
        model.watch = Some(crate::app::model::WatchState {
            sql: sql.clone(),
            interval_secs,
            iteration: 1,
        });
    }
    effects
}

/// Begins an execution that has already been allowed.
fn start(model: &mut Model, sql: String, source: Option<SubmissionSource>) -> Vec<Effect> {
    if !model.connection.is_usable() || model.is_tx_or_query_busy() || sql.trim().is_empty() {
        return Vec::new();
    }
    let parsed = statements::split(&sql);
    if parsed.is_empty() {
        return Vec::new();
    }
    if !model.refresh_pending {
        model.refresh_notice = None;
    }
    let template = match crate::query::discover_parameters(&sql) {
        Ok(template) => template,
        Err(error) => {
            model.error = Some(error.diagnostic("discovering named parameters"));
            clear_error_location(model);
            return Vec::new();
        }
    };
    if !template.is_empty() {
        model.review_scroll = 0;
        model.parameter_prompt = Some(ParameterPrompt::new(sql, source, template.names().to_vec()));
        model.error = None;
        clear_error_location(model);
        return Vec::new();
    }
    start_with_parameters(model, sql, source, None)
}

/// Begins an execution after a parameter prompt has supplied complete values.
fn start_parameterized(
    model: &mut Model,
    sql: String,
    source: Option<SubmissionSource>,
    parameters: crate::query::ParameterBindings,
) -> Vec<Effect> {
    start_with_parameters(model, sql, source, Some(parameters))
}

/// Begins an ordinary or parameterized execution after all local gates pass.
fn start_with_parameters(
    model: &mut Model,
    sql: String,
    source: Option<SubmissionSource>,
    parameters: Option<crate::query::ParameterBindings>,
) -> Vec<Effect> {
    if !model.connection.is_usable() || model.phase.is_busy() || sql.trim().is_empty() {
        return Vec::new();
    }
    let parsed = statements::split(&sql);
    if parsed.is_empty() {
        return Vec::new();
    }
    let refreshing = model.refresh_pending;
    model.refresh_pending = false;
    let job = model.allocate_job();
    model.plan.clear();
    model.pending_plan = None;
    model.pending_copy = None;
    model.update_lookup = None;
    model.update_prompt = None;
    model.pending_update = None;
    model.cell_update_notice = None;
    model.refresh_notice = refreshing.then(|| {
        "Refreshing the retained result; the editor is unchanged and the request will run once."
            .to_owned()
    });
    model.clipboard_notice = None;
    model.parameter_prompt = None;
    model.running_sql = Some(sql.clone());
    model.running_parameterized = parameters.is_some();
    model.running_cell_update = false;
    model.running_refresh = refreshing;
    model.running_source = source;
    model.phase = QueryPhase::Running {
        job,
        statements: parsed.len(),
    };
    model.running_for = Some(std::time::Duration::ZERO);
    model.error = None;
    clear_error_location(model);
    match parameters {
        Some(parameters) => vec![Effect::ExecuteParameterized {
            job,
            sql,
            parameters,
        }],
        None => vec![Effect::Execute { job, sql }],
    }
}

fn move_selection(model: &mut Model, direction: Direction) {
    match model.focus {
        Focus::Objects => match direction {
            Direction::Up => model.tree.move_selection(-1),
            Direction::Down => model.tree.move_selection(1),
            Direction::Left => model.tree.collapse_selected(),
            Direction::Right => {}
        },
        Focus::Editor => match direction {
            Direction::Left => model.editor.move_left(),
            Direction::Right => model.editor.move_right(),
            Direction::Up => model.editor.move_up(),
            Direction::Down => model.editor.move_down(),
        },
        Focus::Results => {
            if model.plan.document().is_some() {
                match direction {
                    Direction::Up => model.plan.move_selection(-1),
                    Direction::Down => model.plan.move_selection(1),
                    Direction::Left | Direction::Right => {}
                }
                return;
            }
            let rows = model.displayed_rows().len();
            let columns = model.visible_result().map_or_else(Vec::new, |set| {
                model.result_grid.visible_columns(set.columns.len())
            });
            match direction {
                Direction::Up => model.selected_row = model.selected_row.saturating_sub(1),
                Direction::Down => {
                    model.selected_row = (model.selected_row + 1).min(rows.saturating_sub(1));
                }
                Direction::Left => {
                    move_result_column(model, &columns, -1);
                }
                Direction::Right => {
                    move_result_column(model, &columns, 1);
                }
            }
        }
    }
}

/// Moves through the visible source columns, keeping the selected column's
/// source identity intact when hidden columns create gaps.
fn move_result_column(model: &mut Model, columns: &[usize], delta: isize) {
    model.result_grid.held_column = None;
    if columns.is_empty() {
        model.selected_column = 0;
        model.result_grid.horizontal_start = 0;
        return;
    }
    let current = columns
        .iter()
        .position(|index| *index == model.selected_column)
        .unwrap_or(0);
    let last = isize::try_from(columns.len().saturating_sub(1)).unwrap_or(0);
    let next = (isize::try_from(current).unwrap_or(0) + delta).clamp(0, last);
    let next = usize::try_from(next).unwrap_or(0);
    model.selected_column = columns[next];
    model.result_grid.horizontal_start = next;
}

/// The visible source column the grid controls should act on.
fn selected_grid_column(model: &Model) -> Option<usize> {
    let set = model.visible_result()?;
    let visible = model.result_grid.visible_columns(set.columns.len());
    visible
        .iter()
        .copied()
        .find(|index| *index == model.selected_column)
        .or_else(|| visible.first().copied())
}

/// Opens the named, contextual result-grid controls surface.
fn open_result_controls(model: &mut Model) -> Vec<Effect> {
    model.result_grid.note = None;
    let effects = choose_result_control(model);
    say_unseen(model, model.result_grid.note.clone());
    effects
}

/// Opens the list, or leaves the note that says why not.
fn choose_result_control(model: &mut Model) -> Vec<Effect> {
    let Some(set) = model.visible_result() else {
        model.buffer_notice = Some("Run a query with rows before opening grid controls.".into());
        return Vec::new();
    };
    if model.focus != Focus::Results {
        model.result_grid.note = Some("Focus Results before opening result grid controls.".into());
        return Vec::new();
    }
    if set.columns.is_empty() {
        model.result_grid.note = Some("This result has no columns to shape.".into());
        return Vec::new();
    }
    model.palette = Some(crate::app::palette::Palette::over_result_controls(
        grid_control_entries(model),
    ));
    Vec::new()
}

/// Applies one view-only grid command and never returns an I/O effect.
fn apply_grid_command(model: &mut Model, command: GridCommand) -> Vec<Effect> {
    model.result_grid.note = None;
    let effects = change_result_grid(model, command);
    say_unseen(model, model.result_grid.note.clone());
    effects
}

/// Changes the grid, or leaves the note that says why not.
fn change_result_grid(model: &mut Model, command: GridCommand) -> Vec<Effect> {
    let Some(column_count) = model.visible_result().map(|set| set.columns.len()) else {
        model.buffer_notice = Some("There is no retained result to change.".into());
        return Vec::new();
    };
    if column_count == 0 {
        model.result_grid.note = Some("This result has no columns to shape.".into());
        return Vec::new();
    }

    match command {
        GridCommand::ChooseColumns => {
            model.palette = Some(crate::app::palette::Palette::over_result_columns(
                result_column_entries(model),
            ));
        }
        GridCommand::SortSelected => {
            let Some(column) = selected_grid_column(model) else {
                model.result_grid.note = Some("There is no visible result column to sort.".into());
                return Vec::new();
            };
            let selected_source_row = model.selected_source_row();
            model.result_grid.toggle_sort(column);
            restore_selected_source_row(model, selected_source_row);
        }
        GridCommand::WidenSelected | GridCommand::NarrowSelected => {
            let Some(column) = selected_grid_column(model) else {
                model.result_grid.note =
                    Some("There is no visible result column to resize.".into());
                return Vec::new();
            };
            let automatic = model
                .visible_result()
                .map_or(crate::app::grid::MIN_COLUMN_WIDTH, |set| {
                    crate::app::grid::automatic_column_width(set, column)
                });
            let step = isize::try_from(crate::app::grid::COLUMN_WIDTH_STEP).unwrap_or(2);
            let delta = if matches!(command, GridCommand::WidenSelected) {
                step
            } else {
                -step
            };
            let before = model.result_grid.width_for(column, automatic);
            if model.result_grid.adjust_width(column, automatic, delta) == before {
                model.buffer_notice = Some(
                    if delta < 0 {
                        "This column is as narrow as it gets."
                    } else {
                        "This column is as wide as it gets."
                    }
                    .to_owned(),
                );
            }
        }
        GridCommand::ToggleTypes => {
            let has_types = model
                .visible_result()
                .is_some_and(|set| set.column_types.iter().any(Option::is_some));
            model.result_grid.show_types = !model.result_grid.show_types;
            if model.result_grid.show_types && !has_types {
                model.result_grid.note = Some(
                    "Type information is unavailable for this result; values are not inferred."
                        .into(),
                );
            } else {
                model.result_grid.note = None;
            }
        }
        GridCommand::ToggleColumnStats => {
            model.result_grid.show_quick_stats = !model.result_grid.show_quick_stats;
            model.result_grid.note = None;
        }
        GridCommand::ToggleFreezeFirst => {
            if model.result_grid.visible_columns(column_count).is_empty() {
                model.result_grid.note =
                    Some("There is no visible result column to freeze.".into());
            } else {
                model.result_grid.freeze_first = !model.result_grid.freeze_first;
                model.result_grid.note = None;
            }
        }
        GridCommand::JumpToColumn => {
            let entries = result_column_jump_entries(model);
            let total_columns = model.visible_result().map_or(0, |set| set.columns.len());
            let selected = selected_grid_column(model).unwrap_or(0);
            let context_note =
                (total_columns > crate::app::grid::MAX_COLUMN_JUMP_ENTRIES).then(|| {
                    format!(
                        "Showing first {} of {} source columns.",
                        crate::app::grid::MAX_COLUMN_JUMP_ENTRIES,
                        total_columns
                    )
                });
            model.palette = Some(crate::app::palette::Palette::over_result_column_jump(
                entries,
                selected,
                context_note,
            ));
        }
        GridCommand::JumpToRow => {
            let visible_rows = model.displayed_rows().len();
            if visible_rows == 0 {
                model.result_grid.note = Some("There are no visible rows to jump to.".into());
            } else {
                let current_row = model.selected_row.saturating_add(1).min(visible_rows);
                model.result_grid.note = None;
                model.name_prompt = Some(crate::app::model::NamePrompt::for_jump_to_result_row(
                    current_row,
                    visible_rows,
                ));
            }
        }
        GridCommand::Reset => {
            let selected_source_row = model.selected_source_row();
            model.result_grid.reset_view();
            restore_selected_source_row(model, selected_source_row);
        }
        GridCommand::HideSelected => {
            let Some(column) = selected_grid_column(model) else {
                model.result_grid.note = Some("There is no visible result column to hide.".into());
                return Vec::new();
            };
            toggle_result_column(model, column);
        }
        GridCommand::ShowAllColumns => {
            let restored = model.result_grid.show_all_columns();
            if restored > 0 {
                model.buffer_notice = Some(format!(
                    "Restored {restored} hidden result column{}.",
                    if restored == 1 { "" } else { "s" }
                ));
            }
        }
    }
    Vec::new()
}

/// Toggles a source column chosen from the searchable chooser.
fn toggle_result_column(model: &mut Model, index: usize) {
    let Some(set) = model.visible_result() else {
        model.buffer_notice = Some("There is no retained result to change.".into());
        return;
    };
    let count = set.columns.len();
    let before = model.result_grid.visible_columns(count);
    let was_hidden = model.result_grid.hidden_columns.contains(&index);
    if !model.result_grid.toggle_column(index, count) {
        return;
    }
    let after = model.result_grid.visible_columns(count);
    if was_hidden {
        // Restoring a column makes it the thing the user is looking for.
        model.selected_column = index;
        model.result_grid.horizontal_start = after
            .iter()
            .position(|candidate| *candidate == index)
            .unwrap_or(0);
        return;
    }
    if !after.contains(&model.selected_column) {
        let old_position = before
            .iter()
            .position(|candidate| *candidate == model.selected_column)
            .unwrap_or(0);
        let new_position = old_position.min(after.len().saturating_sub(1));
        model.selected_column = after[new_position];
        model.result_grid.horizontal_start = new_position;
    }
}

/// Focuses Results and clears covered overlays before jumping within the grid.
fn reveal_palette_results(model: &mut Model) {
    model.focus = Focus::Results;
    model.inspector = None;
    model.definition = None;
    model.completion.menu = None;
    model.tree.filtering = false;
    model.result_filtering = false;
}

/// Jumps directly to a source column, unhiding it if hidden without rerunning SQL.
fn jump_to_result_column(model: &mut Model, index: usize) {
    let Some(set) = model.visible_result() else {
        model.buffer_notice = Some("There is no retained result to change.".into());
        return;
    };
    let count = set.columns.len();
    let Some(col_name) = set.columns.get(index) else {
        model.result_grid.note = Some("That result column is no longer available.".into());
        return;
    };
    let col_label = crate::query::value::sanitize_for_display(col_name);
    let was_hidden = model.result_grid.hidden_columns.remove(&index);
    let visible = model.result_grid.visible_columns(count);
    let focus_changed = model.focus != Focus::Results;
    reveal_palette_results(model);
    model.selected_column = index;
    model.result_grid.horizontal_start = visible
        .iter()
        .position(|candidate| *candidate == index)
        .unwrap_or(0);
    model.result_grid.note = if was_hidden {
        Some(format!(
            "Shown and jumped to column {}: {col_label}.",
            index + 1
        ))
    } else {
        None
    };
    model.buffer_notice = None;
    if focus_changed && model.allows_motion() {
        model.motion.begin_focus_pulse();
    }
}

/// Restores the selected source row after a view transition changes positions.
fn restore_selected_source_row(model: &mut Model, source_row: Option<usize>) {
    let rows = model.displayed_rows();
    model.selected_row = match source_row
        .and_then(|source| rows.iter().position(|candidate| *candidate == source))
    {
        Some(position) => position,
        None => model.selected_row.min(rows.len().saturating_sub(1)),
    };
}

/// Palette entries for the current grid's local actions.
fn grid_control_entries(model: &Model) -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};
    let Some(set) = model.visible_result() else {
        return Vec::new();
    };
    let selected = selected_grid_column(model).unwrap_or(0);
    let selected_name = set.columns.get(selected).map_or_else(
        || "none".to_owned(),
        |name| crate::query::value::sanitize_for_display(name),
    );
    let sort_detail = match model.result_grid.sort {
        Some(sort) if sort.column == selected => {
            format!("{} on column {}", sort.direction.label(), selected + 1)
        }
        Some(sort) => format!(
            "{} on column {}; selected column is {}",
            sort.direction.label(),
            sort.column + 1,
            selected + 1
        ),
        None => "original server order".to_owned(),
    };
    let types = if model.result_grid.show_types {
        "shown"
    } else {
        "hidden"
    };
    let stats = if model.result_grid.show_quick_stats {
        "shown"
    } else {
        "hidden"
    };
    let freeze = if model.result_grid.freeze_first {
        "on"
    } else {
        "off"
    };
    let selected_detail = format!("selected column {}: {selected_name}", selected + 1);
    vec![
        PaletteEntry {
            label: "Jump to result column".into(),
            detail: format!("{} source columns", set.columns.len()),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::JumpToColumn),
        },
        PaletteEntry {
            label: "Jump to result row".into(),
            detail: format!("{} rows shown", model.displayed_rows().len()),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::JumpToRow),
        },
        PaletteEntry {
            label: "Sort selected column".into(),
            detail: sort_detail,
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::SortSelected),
        },
        PaletteEntry {
            label: "Choose visible columns".into(),
            detail: format!("{} source columns", set.columns.len()),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::ChooseColumns),
        },
        PaletteEntry {
            label: "Hide selected column".into(),
            detail: selected_detail.clone(),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::HideSelected),
        },
        PaletteEntry {
            label: "Show all columns".into(),
            detail: format!("{} hidden", model.result_grid.hidden_columns.len()),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::ShowAllColumns),
        },
        PaletteEntry {
            label: "Widen selected column".into(),
            detail: selected_detail.clone(),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::WidenSelected),
        },
        PaletteEntry {
            label: "Narrow selected column".into(),
            detail: selected_detail,
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::NarrowSelected),
        },
        PaletteEntry {
            label: "Show or hide type labels".into(),
            detail: format!("currently {types}"),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::ToggleTypes),
        },
        PaletteEntry {
            label: "Show or hide column quick-stats".into(),
            detail: format!("currently {stats}"),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::ToggleColumnStats),
        },
        PaletteEntry {
            label: "Freeze first visible column".into(),
            detail: format!("currently {freeze}"),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::ToggleFreezeFirst),
        },
        PaletteEntry {
            label: "Reset result grid view".into(),
            detail: "automatic widths, shown columns, original order".into(),
            group: "Result grid",
            command: PaletteCommand::Grid(GridCommand::Reset),
        },
    ]
}

/// Palette entries for source columns, with duplicate labels kept distinct.
fn result_column_entries(model: &Model) -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};
    let Some(set) = model.visible_result() else {
        return Vec::new();
    };
    set.columns
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let visibility = if model.result_grid.hidden_columns.contains(&index) {
                "hidden"
            } else {
                "shown"
            };
            let type_name = set.column_type(index).map_or_else(
                || "type unavailable".to_owned(),
                crate::query::value::sanitize_for_display,
            );
            PaletteEntry {
                label: format!(
                    "Column {}: {}",
                    index + 1,
                    crate::query::value::sanitize_for_display(name)
                ),
                detail: format!("{visibility}  {type_name}"),
                group: "Result columns",
                command: PaletteCommand::ResultColumn(index),
            }
        })
        .collect()
}

/// Palette entries for jumping directly to any source column in the retained result.
fn result_column_jump_entries(model: &Model) -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};
    let Some(set) = model.visible_result() else {
        return Vec::new();
    };
    let selected_source_row = model.selected_source_row();
    let selected_col = selected_grid_column(model);
    set.columns
        .iter()
        .enumerate()
        .take(crate::app::grid::MAX_COLUMN_JUMP_ENTRIES)
        .map(|(index, name)| {
            let type_name = set.column_type(index).map_or_else(
                || "type unavailable".to_owned(),
                crate::query::value::sanitize_for_display,
            );
            let status = if model.result_grid.hidden_columns.contains(&index) {
                " (hidden)"
            } else if selected_col == Some(index) {
                " (selected)"
            } else {
                ""
            };
            let cell = selected_source_row
                .and_then(|row_idx| set.rows.get(row_idx))
                .and_then(|row| row.get(index));
            let detail = match crate::app::grid::column_jump_preview(cell) {
                Some(preview) => format!("{type_name}{status}  {preview}"),
                None => format!("{type_name}{status}"),
            };
            PaletteEntry {
                label: format!(
                    "Column {}: {}",
                    index + 1,
                    crate::query::value::sanitize_for_display(name)
                ),
                detail,
                group: "Result columns",
                command: PaletteCommand::JumpToResultColumn(index),
            }
        })
        .collect()
}

/// Opens the guide to the second key of a chord, at its top.
fn begin_prefix(model: &mut Model) {
    model.prefix_pending = true;
    model.prefix_scroll = 0;
}

/// Resolves the second key of a chord.
///
/// A guide that is too short for all its keys scrolls. Any other key ends the
/// chord: an unrecognised one cancels rather than leaving the interface waiting
/// in a state the user cannot see out of.
fn resolve_prefix(model: &mut Model, action: Action) -> Vec<Effect> {
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    let chords = if model.keymap_snapshot.is_empty() {
        crate::ui::keymap::CHORDS.len()
    } else {
        model.keymap_snapshot.chords.len()
    };
    let guide = crate::ui::widgets::overlays::chord_guide_rows(chords, &model.presentation, area);
    if let Some(scroll) = guide.window.navigate(model.prefix_scroll, &action) {
        model.prefix_scroll = scroll;
        return Vec::new();
    }
    model.prefix_pending = false;
    match action {
        Action::Quit => apply_action(model, Action::Quit),
        Action::Insert(ch) => {
            // The recovery capsule owns `r` and `d` only while it is on screen;
            // every other chord keeps working. Without a banner those letters
            // keep their ordinary chord meaning too.
            let chord = model
                .recovery_banner
                .is_some()
                .then(|| crate::ui::keymap::recovery_chord_action(ch))
                .flatten()
                .or_else(|| crate::ui::keymap::chord_action(ch));
            match chord {
                Some(chord) => {
                    let covered = model.help_open || pane_input_owned(model);
                    let reopens = chord == Action::Complete && model.completion.menu.is_some();
                    let surface = open_surface(model);
                    let effects = apply_action(model, chord);
                    // An open screen that keeps a key for itself stays as it was.
                    if covered
                        && !reopens
                        && effects.is_empty()
                        && open_surface(model) == surface
                        && model.buffer_notice.is_none()
                    {
                        if model.overlay_holds_session() {
                            say(model, "wait for this screen to finish its work");
                        } else {
                            say(model, "close the open screen first");
                        }
                    }
                    effects
                }
                None => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// Handles input while the palette is open.
fn palette_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let Some(palette) = model.palette.as_mut() else {
        return Vec::new();
    };
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    if crate::ui::layout::layout_mode(area) == crate::ui::layout::LayoutMode::TooSmall
        && !matches!(action, Action::Dismiss | Action::Quit)
    {
        return Vec::new();
    }
    let reviewing_command = palette.purpose == Purpose::RemovePsql;
    if reviewing_command
        && let Some(scroll) = crate::ui::widgets::palette::psql_removal_scroll(
            palette,
            &model.presentation,
            area,
            &action,
        )
    {
        palette.review_scroll = scroll;
        return Vec::new();
    }
    match action {
        Action::FocusNext if palette.purpose == Purpose::PreparePsql => {
            guided_commands::open_prepare_arguments(model);
            Vec::new()
        }
        Action::Insert(_) | Action::Backspace if !palette.purpose.has_search_field() => Vec::new(),
        Action::Insert(ch) => {
            palette.push(ch);
            Vec::new()
        }
        Action::Backspace => {
            palette.backspace();
            Vec::new()
        }
        Action::Move(Direction::Up) => {
            palette.move_selection(-1);
            Vec::new()
        }
        Action::Move(Direction::Down) => {
            palette.move_selection(1);
            Vec::new()
        }
        Action::MovePage(Direction::Up) => {
            palette.move_selection(-10);
            Vec::new()
        }
        Action::MovePage(Direction::Down) => {
            palette.move_selection(10);
            Vec::new()
        }
        Action::MoveBufferStart | Action::MoveLineStart => {
            palette.selected = 0;
            Vec::new()
        }
        Action::MoveBufferEnd | Action::MoveLineEnd => {
            palette.move_selection((isize::MAX / 2).max(1));
            Vec::new()
        }
        Action::Activate => {
            use crate::app::palette::PaletteCommand;

            if reviewing_command
                && !crate::ui::widgets::palette::psql_removal_ready(
                    palette,
                    &model.presentation,
                    area,
                )
            {
                return Vec::new();
            }
            let chosen = palette.selected_entry();
            if chosen.is_none() && palette.purpose.requires_match_to_accept() {
                return Vec::new();
            }
            if chosen
                .as_ref()
                .is_some_and(|entry| entry.command.unavailable_reason().is_some())
            {
                return Vec::new();
            }
            if chosen.as_ref().is_some_and(|entry| {
                matches!(
                    entry.command,
                    PaletteCommand::RemoveSavedQuery { .. }
                        | PaletteCommand::ReplaceSavedQuery { .. }
                )
            }) && !crate::ui::widgets::palette::saved_file_review_visible(
                palette,
                &model.presentation,
                area,
            ) {
                return Vec::new();
            }
            // The palette stays open, so that choosing Quit again answers.
            if chosen
                .as_ref()
                .is_some_and(|entry| entry.command == PaletteCommand::Run(Action::Quit))
                && asked_before_quitting(model)
            {
                return Vec::new();
            }
            let Some(palette) = model.palette.as_ref() else {
                return Vec::new();
            };
            let reviewed_psql_target = palette.psql_scratch_target;
            let reviewed_open = match chosen.as_ref().map(|entry| &entry.command) {
                Some(PaletteCommand::Open(name)) => palette
                    .listed_saved_query(name)
                    .and_then(|query| query.version.map(|version| (query.path.clone(), version))),
                _ => None,
            };
            let prepare_filter = (palette.purpose == Purpose::Commands
                && chosen.as_ref().is_some_and(|entry| {
                    matches!(
                        &entry.command,
                        PaletteCommand::Run(Action::PreparePsqlCommand)
                    )
                })
                && crate::app::palette::is_prepare_intent(&palette.query))
            .then(|| palette.query.trim().to_owned());
            model.palette = None;
            let had_help = model.help_open;
            let had_notice_details = model.notice_details.is_some();
            if chosen.is_some() {
                model.help_open = false;
                model.notice_details = None;
            }
            match chosen.map(|entry| entry.command) {
                Some(crate::app::palette::PaletteCommand::Run(Action::ToggleHelp)) if had_help => {
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::Run(next)) => {
                    let effects = apply_action(model, next);
                    if let Some((picker, filter)) = model.palette.as_mut().zip(prepare_filter)
                        && picker.purpose == Purpose::PreparePsql
                    {
                        picker.query = filter;
                    }
                    effects
                }
                Some(crate::app::palette::PaletteCommand::SelectTheme(choice)) => {
                    let next = crate::ui::theme::Theme::from_choice(
                        choice,
                        model.presentation.theme.color,
                        model.presentation.theme.depth,
                    );
                    if model.presentation.theme != next {
                        let outgoing = std::mem::replace(&mut model.presentation.theme, next);
                        if model.allows_motion() {
                            model.motion.begin_theme_curtain(outgoing);
                        }
                    }
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::NoticeDetails) => {
                    model.notice_details = Some(crate::app::model::NoticeDetails {
                        snapshot: model.notice_state.snapshot(),
                        scroll: 0,
                    });
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::ConnectionDetails) => {
                    model.connection_details = true;
                    model.connection_details_scroll = 0;
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::ConnectProfile(profile)) => {
                    begin_connection(model, profile)
                }
                Some(crate::app::palette::PaletteCommand::ConnectAsStarted) => {
                    begin_connection_as_started(model)
                }
                Some(crate::app::palette::PaletteCommand::ChooseExportFormat(format)) => {
                    begin_export_format(model, format)
                }
                Some(crate::app::palette::PaletteCommand::SetSessionIsolation(level)) => {
                    dispatch_set_session_isolation(model, level)
                }
                Some(crate::app::palette::PaletteCommand::BeginTransactionWithIsolation(level)) => {
                    dispatch_begin_with_isolation(model, level)
                }
                Some(crate::app::palette::PaletteCommand::Open(name)) => {
                    let Some((path, version)) = reviewed_open else {
                        model.error = Some(
                            crate::diagnostics::Diagnostic::new(
                                crate::diagnostics::DiagnosticKind::Usage,
                                "Could not verify the saved query.",
                                "opening a saved query",
                            )
                            .next_action(
                                "check that the file can be read, then reopen Saved Queries",
                            ),
                        );
                        return Vec::new();
                    };
                    if had_help || had_notice_details {
                        reveal_palette_editor(model);
                    }
                    vec![Effect::LoadQuery {
                        name,
                        path,
                        version,
                        source: model.editor_submission(None),
                    }]
                }
                Some(crate::app::palette::PaletteCommand::EditPsql { source, edit }) => {
                    guided_commands::apply(model, source, edit, reviewed_psql_target);
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::ReviewSavedRemoval {
                    name,
                    path,
                    version,
                }) => {
                    saved_queries::review_removal(model, name, path, version);
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::RemoveSavedQuery {
                    name,
                    path,
                    version,
                }) => vec![Effect::RemoveSavedQuery {
                    name,
                    path,
                    version,
                }],
                Some(PaletteCommand::EditSavedQueryName { name, source }) => {
                    saved_queries::edit_name(model, name, source);
                    Vec::new()
                }
                Some(PaletteCommand::ReplaceSavedQuery {
                    name,
                    source,
                    target,
                }) => saved_queries::replace(model, name, source, target),
                Some(
                    PaletteCommand::KeepSavedQuery
                    | PaletteCommand::UnavailablePsqlEdit { .. }
                    | PaletteCommand::UnavailableInsertTemplate(_),
                ) => Vec::new(),
                Some(PaletteCommand::Insert(text)) => {
                    reveal_palette_editor(model);
                    edit_editor(model, |editor| {
                        if text.len() <= crate::app::editor::PASTE_LIMIT_BYTES {
                            editor.insert_literal(&text);
                        }
                    });
                    Vec::new()
                }
                Some(PaletteCommand::JumpToOffset(offset)) => {
                    let focus_changed = model.focus != Focus::Editor;
                    reveal_palette_editor(model);
                    model.editor.set_cursor(offset);
                    model.sync_active_buffer_from_editor();
                    if focus_changed && model.allows_motion() {
                        model.motion.begin_focus_pulse();
                    }
                    Vec::new()
                }
                Some(PaletteCommand::SwitchEditorBuffer(id)) => {
                    clear_find_replace(model);
                    let previous_idx = model.buffers.active_idx;
                    let previous_buffer_id = model.buffers.active_buffer().id;
                    model.sync_active_buffer_from_editor();
                    if let Some(next_idx) = model.buffers.switch_to_id(id) {
                        sync_editor_after_buffer_change(model, previous_buffer_id);
                        reveal_palette_editor(model);
                        if next_idx != previous_idx && model.allows_motion() {
                            model.motion.begin_tab_glide();
                        }
                    } else {
                        model.buffer_notice =
                            Some("That editor buffer is no longer open.".to_owned());
                    }
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::Grid(command)) => {
                    apply_grid_command(model, command)
                }
                Some(crate::app::palette::PaletteCommand::ResultColumn(index)) => {
                    toggle_result_column(model, index);
                    Vec::new()
                }
                Some(crate::app::palette::PaletteCommand::JumpToResultColumn(index)) => {
                    jump_to_result_column(model, index);
                    Vec::new()
                }
                None => Vec::new(),
            }
        }
        Action::Dismiss => {
            model.palette = None;
            // Whatever it was waiting for is no longer wanted, so its answer
            // will be discarded rather than reopening a palette nobody asked
            // for a second time.
            model.pending_dependencies = None;
            Vec::new()
        }
        Action::Quit => {
            model.palette = None;
            model.should_quit = true;
            vec![Effect::Quit]
        }
        _ => Vec::new(),
    }
}

/// Direct editor-target palette entries bypass action dispatch. Reveal that
/// target after selection, preserving covered reading state on cancellation.
fn reveal_palette_editor(model: &mut Model) {
    model.focus = Focus::Editor;
    model.inspector = None;
    model.definition = None;
    model.completion.menu = None;
    model.tree.filtering = false;
    model.result_filtering = false;
}

fn editor_buffer_entries(model: &Model) -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};
    model
        .buffers
        .buffers
        .iter()
        .enumerate()
        .map(|(index, buf)| {
            let mut tags = Vec::new();
            if index == model.buffers.active_idx {
                tags.push("active");
            }
            if model.buffers.split_mode != crate::buffer::EditorSplitMode::None
                && model.buffers.secondary_idx == Some(index)
            {
                tags.push("split");
            }
            if buf.pinned {
                tags.push("pinned");
            }
            if buf.editor.is_modified() {
                tags.push("unsaved");
            }
            let lines = buf.editor.line_count();
            let line_summary = format!("{lines} line{}", if lines == 1 { "" } else { "s" });
            let snippet = buf
                .editor
                .text()
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| {
                    let safe = crate::query::value::sanitize_for_display(line);
                    crate::query::value::truncate_to_width(&safe, 40, false)
                });
            let prefix = if tags.is_empty() {
                line_summary
            } else {
                let joined = tags
                    .into_iter()
                    .map(|tag| format!("[{tag}]"))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("{joined}  {line_summary}")
            };
            let detail = match snippet {
                Some(preview) => format!("{prefix}  {preview}"),
                None => prefix,
            };
            PaletteEntry {
                label: format!(
                    "{}. {}",
                    index + 1,
                    crate::query::value::sanitize_for_display(&buf.title)
                ),
                detail,
                group: "Buffers",
                command: PaletteCommand::SwitchEditorBuffer(buf.id),
            }
        })
        .collect()
}

fn open_statement_outline(model: &mut Model) -> Vec<Effect> {
    let outline = crate::query::outline::extract_outline(model.editor.text());
    if outline.exceeded_max_bytes {
        model.buffer_notice =
            Some("Statement outline is limited to buffers up to 1 MiB.".to_owned());
        return Vec::new();
    }
    if outline.items.is_empty() {
        model.buffer_notice = Some("No SQL statements to outline in the active editor.".to_owned());
        return Vec::new();
    }
    let selected = crate::query::outline::active_item_index(&outline, model.editor.cursor());
    model.buffer_notice = None;
    model.palette = Some(crate::app::palette::Palette::from_statement_outline(
        &outline, selected,
    ));
    Vec::new()
}

/// Read-only client accounting has no SQL/clipboard/file action route.
fn notice_details_action(model: &mut Model, action: Action) -> Vec<Effect> {
    let view = crate::ui::notices::build(
        model,
        &model.presentation,
        ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1),
    );
    if let Some(offset) = view.as_ref().and_then(|view| view.navigate(&action)) {
        if let Some(details) = model.notice_details.as_mut() {
            details.scroll = offset;
        }
        return Vec::new();
    }
    match action {
        Action::Dismiss | Action::ToggleHelp => model.notice_details = None,
        Action::Cancel => {
            model.notice_details = None;
            return cancel_query(model);
        }
        Action::Activate if view.is_some_and(|view| view.usable) => {
            if let Some(details) = model.notice_details.take() {
                model.notice_state.acknowledge(&details.snapshot);
            }
        }
        Action::OpenPalette => {
            model.palette = Some(crate::app::palette::Palette::over_commands(
                palette_entries(model),
                crate::app::discovery::palette_note(model),
            ))
        }
        Action::BeginPrefix => begin_prefix(model),
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        _ => {}
    }
    Vec::new()
}

/// Handles input while the read-only connection trust surface is open.
///
/// The panel is intentionally a quiet inspection state. Movement keys scroll it,
/// and typing is swallowed so a key cannot mutate an editor or selection hidden beneath
/// it; Escape closes one layer, and the existing quit/palette paths remain
/// available without requiring a second dismissal.
fn connection_details_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Dismiss | Action::ToggleHelp => {
            model.connection_details = false;
            Vec::new()
        }
        Action::OpenPalette => {
            model.connection_details = false;
            model.palette = Some(crate::app::palette::Palette::over_commands(
                palette_entries(model),
                crate::app::discovery::palette_note(model),
            ));
            Vec::new()
        }
        Action::Quit => {
            model.connection_details = false;
            model.should_quit = true;
            vec![Effect::Quit]
        }
        // A trust panel must not leak keystrokes into the hidden editor, so any key
        // that does not scroll it is ignored until the panel is closed.
        action => {
            if let Some(scroll) =
                crate::ui::widgets::palette::scroll_connection_details(model, &action)
            {
                model.connection_details_scroll = scroll;
            }
            Vec::new()
        }
    }
}

/// Delivers a paste to the surface that owns input.
///
/// The peel order mirrors [`apply_action`] exactly, so a paste and a keystroke
/// can never disagree about who owns input. A text surface receives the text;
/// a surface that does not accept text says the paste was ignored instead of
/// dropping it. No route emits an effect, so a paste can never execute SQL.
fn paste_action(model: &mut Model, text: String) -> Vec<Effect> {
    if model.password_prompt.is_none()
        && model.setup.is_none()
        && model.parameter_prompt.is_none()
        && let Some(prompt) = &mut model.name_prompt
        && let crate::app::model::NamePurpose::EditPsqlArguments { error, .. } = &mut prompt.purpose
    {
        if crate::ui::layout::usable_terminal_size(model.size.0, model.size.1) && !text.is_empty() {
            if text.len() > crate::app::editor::PASTE_LIMIT_BYTES {
                *error = Some("Paste is too large");
            } else {
                guided_commands::input_argument(prompt, &text);
            }
            model.paste_notice = None;
        }
        return Vec::new();
    }
    if text.len() > crate::app::editor::PASTE_LIMIT_BYTES {
        model.paste_notice = Some(PasteNotice::Refused);
        model.format_notice = None;
        return Vec::new();
    }
    // Windows and old-Mac line endings become LF before anything stores them.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if text.is_empty() {
        model.paste_notice = None;
        return Vec::new();
    }

    if let Some(prompt) = model.password_prompt.as_mut() {
        // A password manager or a file often adds the line break after it. The
        // field is masked, so it would be sent unseen and refused.
        for character in text.trim_end_matches('\n').chars() {
            prompt.push(character);
        }
        model.paste_notice = None;
        return Vec::new();
    }
    if let Some(prompt) = model.parameter_prompt.as_mut() {
        // As above for one line. In a longer text the last line break may be meant.
        let line = text
            .strip_suffix('\n')
            .filter(|line| !line.contains('\n'))
            .unwrap_or(&text);
        for character in line.chars() {
            prompt.push(character);
        }
        model.paste_notice = None;
        return Vec::new();
    }
    if let Some(prompt) = model.name_prompt.as_mut() {
        if prompt.edits_name_at_caret() {
            if prompt.save_request().is_some()
                || !crate::ui::layout::usable_terminal_size(model.size.0, model.size.1)
            {
                return Vec::new();
            }
            prompt.insert_field_text(&text);
            prompt.set_name_error(None);
        } else {
            prompt.typed.push_str(&text);
        }
        model.paste_notice = None;
        return Vec::new();
    }
    if model.connection_details || model.prefix_pending {
        model.paste_notice = Some(PasteNotice::Ignored);
        model.format_notice = None;
        return Vec::new();
    }
    if model.pending_import.is_some()
        || model.pending_operation.is_some()
        || model.pending_run.is_some()
        || model.pending_plan.is_some()
        || model.pending_copy.is_some()
    {
        model.paste_notice = Some(PasteNotice::Ignored);
        model.format_notice = None;
        return Vec::new();
    }
    if let Some(prompt) = model.update_prompt.as_mut() {
        if !prompt.append(&text) {
            model.cell_update_notice = Some(crate::structured::Error::Limit.description().into());
        }
        model.paste_notice = None;
        return Vec::new();
    }
    if model.pending_update.is_some() {
        model.paste_notice = Some(PasteNotice::Ignored);
        model.format_notice = None;
        return Vec::new();
    }
    if let Some(palette) = model.palette.as_mut() {
        if crate::ui::layout::usable_terminal_size(model.size.0, model.size.1)
            && palette.purpose.has_search_field()
        {
            for character in text.chars() {
                palette.push(character);
            }
        }
        model.paste_notice = None;
        return Vec::new();
    }
    if model.help_open || model.notice_details.is_some() {
        model.paste_notice = Some(PasteNotice::Ignored);
        model.format_notice = None;
        return Vec::new();
    }
    if let Some(fr) = model.find_replace.as_mut() {
        match fr.active_field {
            crate::app::model::FindReplaceField::Find => {
                fr.query.push_str(&text);
                recalc_find_active_match(model);
            }
            crate::app::model::FindReplaceField::Replace => {
                fr.replacement.push_str(&text);
            }
        }
        model.paste_notice = None;
        model.find_notice = None;
        return Vec::new();
    }
    if model.tree.filtering {
        model.tree.filter.push_str(&text);
        model.tree.selected = 0;
        model.paste_notice = None;
        return Vec::new();
    }
    if model.result_filtering {
        model.result_filter.push_str(&text);
        model.selected_row = 0;
        model.paste_notice = None;
        return Vec::new();
    }
    if model.inspector.is_none()
        && model.definition.is_none()
        && let Some(typed) = model
            .routine_runner
            .as_mut()
            .and_then(|runner| runner.arg_input.as_mut())
    {
        typed.push_str(&text);
        model.paste_notice = None;
        return Vec::new();
    }
    if model.inspector.is_some()
        || model.definition.is_some()
        || crate::ui::widgets::overlay_blocks_panes(model)
    {
        model.paste_notice = Some(PasteNotice::Ignored);
        model.format_notice = None;
        return Vec::new();
    }

    // The editor is the client's SQL surface: a paste reaches it whenever no
    // higher surface owns input, even while the completion menu is open. It
    // goes through `edit_editor` so a stale server error marker and a format
    // notice are invalidated exactly as they would be for typed input.
    edit_editor(model, |editor| {
        editor.insert_paste(&text);
    });
    refresh_completion_menu(model);
    Vec::new()
}

/// Handles input while the object filter is being typed.
fn filter_action(model: &mut Model, action: Action) -> Vec<Effect> {
    match action {
        Action::Insert(ch) => {
            model.tree.filter.push(ch);
            model.tree.selected = 0;
        }
        Action::Backspace => {
            model.tree.filter.pop();
            model.tree.selected = 0;
        }
        Action::Move(Direction::Up) => {
            model.tree.move_selection(-1);
        }
        Action::Move(Direction::Down) => {
            model.tree.move_selection(1);
        }
        // Enter keeps the filter and returns to navigating; Esc clears it.
        Action::Activate => {
            model.tree.filtering = false;
        }
        Action::Dismiss => {
            model.tree.filtering = false;
            model.tree.filter.clear();
        }
        Action::Quit => {
            model.should_quit = true;
            return vec![Effect::Quit];
        }
        // Typing goes to the filter and nowhere else. A key that already means
        // something ends the typing, keeps the filter, and does that thing, so
        // Ctrl+R still runs rather than the interface feeling stuck in a box.
        other => {
            model.tree.filtering = false;
            return apply_action(model, other);
        }
    }
    Vec::new()
}

/// Handles the actions that mean something different in the object tree.
///
/// Returns `None` for anything the tree does not claim, which then falls through
/// to the ordinary handling.
fn objects_action(model: &mut Model, action: &Action) -> Option<Vec<Effect>> {
    match action {
        // The arrows navigate: right opens, left closes.
        Action::Move(Direction::Right) => Some(expand_selected(model)),
        // Enter uses the thing under the cursor. For something with a name that
        // means putting the name where SQL is written; for a container it means
        // opening it, because a container has no name worth pasting.
        Action::Activate => {
            let row = model.tree.selected_row()?;
            let node = model.tree.node(&row.path)?;
            let insertable = match &node.kind {
                crate::app::tree::NodeKind::Object(object) => Some(object.qualified_sql()),
                crate::app::tree::NodeKind::Column(column) => {
                    Some(crate::postgres::metadata::quote_identifier(&column.name))
                }
                _ => None,
            };
            match insertable {
                Some(name) => {
                    model.focus = Focus::Editor;
                    edit_editor(model, |editor| editor.insert_literal(&name));
                    Some(Vec::new())
                }
                None => Some(expand_selected(model)),
            }
        }
        // `/` starts a filter, the way it does in every tree people already use.
        Action::Insert('/') => Some(begin_tree_filter(model)),
        // Ordinary typing must not leak into the editor from here.
        Action::Insert(_) | Action::Backspace => Some(Vec::new()),
        _ => None,
    }
}

/// Opens the filter of the object tree, and has the closed groups read for it.
fn begin_tree_filter(model: &mut Model) -> Vec<Effect> {
    model.tree.filtering = true;
    read_groups_for_filter(model)
}

/// Asks for the groups that a filter has to look in.
fn read_groups_for_filter(model: &mut Model) -> Vec<Effect> {
    if !model.connection.is_usable() {
        return Vec::new();
    }
    model
        .tree
        .load_for_filter()
        .into_iter()
        .map(|(request, path, query)| Effect::LoadMetadata {
            request,
            path,
            query,
        })
        .collect()
}

/// Opens the selected node, asking for a load only when one is needed.
fn expand_selected(model: &mut Model) -> Vec<Effect> {
    let Some(row) = model.tree.selected_row() else {
        return Vec::new();
    };
    if !row.expandable {
        return Vec::new();
    }
    if matches!(row.row_kind, crate::app::tree::RowKind::Schema { .. }) {
        if row.expanded {
            model.tree.collapse_selected();
        } else {
            // Counts arrived with the schema list, so this needs no round trip.
            model.tree.expand_schema(&row.path);
        }
        return Vec::new();
    }
    if row.expanded
        && model
            .tree
            .node(&row.path)
            .is_some_and(|node| node.loaded || node.pending.is_some())
    {
        model.tree.collapse_selected();
        return Vec::new();
    }
    match model.tree.expand_selected() {
        Some((request, path, query)) => vec![Effect::LoadMetadata {
            request,
            path,
            query,
        }],
        None => Vec::new(),
    }
}

/// Builds the rows for the searchable connection picker.
fn connection_entries(model: &Model) -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};

    let mut entries = Vec::new();
    // First, so that after a lost connection one Enter goes back to it.
    if let Some(started) = &model.started_connection {
        entries.push(PaletteEntry {
            label: "Connect again as started".to_owned(),
            detail: started.detail(),
            group: "Start",
            command: PaletteCommand::ConnectAsStarted,
        });
    }
    entries.push(PaletteEntry {
        label: "Use default connection settings".to_owned(),
        detail: "CLI, service file, environment and built-in defaults; no profile selected"
            .to_owned(),
        group: "Default",
        command: PaletteCommand::ConnectProfile(None),
    });
    entries.extend(
        model
            .connection_profiles
            .iter()
            .map(|profile| PaletteEntry {
                label: profile.name.clone(),
                detail: profile.detail(),
                group: "Profiles",
                command: PaletteCommand::ConnectProfile(Some(profile.name.clone())),
            }),
    );
    entries
}

/// Clears facts belonging to the old server and starts one deliberate route.
///
/// The editor and local reading preferences survive a switch. Resolved targets
/// and credentials do not enter this function: the runtime receives only the
/// selected profile name and owns those values outside the model.
fn begin_connection(model: &mut Model, profile: Option<String>) -> Vec<Effect> {
    if !leave_connection(model) {
        return Vec::new();
    }
    let summary = profile.as_deref().and_then(|name| {
        model
            .connection_profiles
            .iter()
            .find(|item| item.name == name)
    });
    model.credential_provider = summary.and_then(|item| item.auth.clone());
    model.credential_presentation = summary.and_then(|item| item.provider_presentation.clone());
    model.target_environment = summary.and_then(|item| item.classification.clone());
    model.connection = ConnectionState::Connecting {
        step: ConnectingStep::ResolvingProfile,
        target: profile.clone().unwrap_or_default(),
    };
    vec![Effect::ConnectProfile { profile }]
}

/// Like [`begin_connection`], for the address and flags of the command line.
fn begin_connection_as_started(model: &mut Model) -> Vec<Effect> {
    let Some(started) = model.started_connection.clone() else {
        return Vec::new();
    };
    if !leave_connection(model) {
        return Vec::new();
    }
    model.credential_provider = started.auth;
    model.credential_presentation = started.provider_presentation;
    model.target_environment = Some(started.environment);
    model.connection = ConnectionState::Connecting {
        step: ConnectingStep::ResolvingProfile,
        target: started.target,
    };
    vec![Effect::ConnectAsStarted]
}

/// Forgets the old server, or says with `false` that the session is still in use.
fn leave_connection(model: &mut Model) -> bool {
    if model.phase.is_busy()
        || model.overlay_holds_session()
        || matches!(model.connection, ConnectionState::Connecting { .. })
    {
        return false;
    }
    model.retire_import();
    model
        .notice_state
        .begin_retirement(model.connection_generation);
    model.connection_generation = model.connection_generation.wrapping_add(1).max(1);
    model.connecting_step = Some(ConnectingStep::ResolvingProfile);
    model.phase = QueryPhase::Idle;
    model.last_execution = None;
    model.last_sql = None;
    model.watch = None;
    model.retained_data_loss = crate::query::result::RetentionLossSummary::default();
    model.last_elapsed = None;
    model.running_for = None;
    model.running_sql = None;
    model.running_parameterized = false;
    model.running_cell_update = false;
    model.running_refresh = false;
    model.refresh_pending = false;
    model.running_source = None;
    model.notices.clear();
    model.transaction = crate::query::result::TransactionState::Unknown;
    model.savepoints.clear();
    model.active_tx_isolation = None;
    model.session_isolation = None;
    model.session_timezone = None;
    model.session_application_name = None;
    model.session_role = None;
    model.session_work_mem = None;
    model.session_jit = None;
    model.session_enable_seqscan = None;
    model.session_enable_indexscan = None;
    model.session_enable_hashjoin = None;
    model.session_enable_nestloop = None;
    model.session_parallel_workers = None;
    model.session_random_page_cost = None;
    model.session_enable_bitmapscan = None;
    model.session_enable_mergejoin = None;
    model.session_maintenance_work_mem = None;
    model.session_effective_cache_size = None;
    model.session_enable_indexonlyscan = None;
    model.session_enable_sort = None;
    model.session_enable_hashagg = None;
    model.session_seq_page_cost = None;
    model.session_enable_material = None;
    model.session_enable_memoize = None;
    model.session_enable_incremental_sort = None;
    model.session_join_collapse_limit = None;
    model.session_enable_gathermerge = None;
    model.session_enable_parallel_hash = None;
    model.session_enable_partition_pruning = None;
    model.session_from_collapse_limit = None;
    model.session_enable_parallel_append = None;
    model.session_enable_partitionwise_join = None;
    model.session_enable_partitionwise_aggregate = None;
    model.session_geqo_threshold = None;
    model.session_enable_tidscan = None;
    model.session_enable_async_append = None;
    model.session_geqo = None;
    model.session_default_statistics_target = None;
    model.session_plan_cache_mode = None;
    model.session_constraint_exclusion = None;
    model.session_parallel_leader_participation = None;
    model.session_hash_mem_multiplier = None;
    model.session_cpu_tuple_cost = None;
    model.session_parallel_setup_cost = None;
    model.session_parallel_tuple_cost = None;
    model.session_jit_above_cost = None;
    model.session_cpu_index_tuple_cost = None;
    model.session_cpu_operator_cost = None;
    model.session_jit_inline_above_cost = None;
    model.session_jit_optimize_above_cost = None;
    model.session_min_parallel_table_scan_size = None;
    model.session_min_parallel_index_scan_size = None;
    model.session_cursor_tuple_fraction = None;
    model.session_geqo_effort = None;
    model.session_jit_expressions = None;
    model.session_jit_tuple_deforming = None;
    model.session_geqo_selection_bias = None;
    model.session_geqo_seed = None;
    model.session_synchronous_commit = None;
    model.session_bytea_output = None;
    model.session_intervalstyle = None;
    model.session_extra_float_digits = None;
    model.session_client_min_messages = None;
    model.session_quote_all_identifiers = None;
    model.session_check_function_bodies = None;
    model.session_row_security = None;
    model.session_datestyle = None;
    model.session_parallel_maintenance_workers = None;
    model.session_effective_io_concurrency = None;
    model.session_vacuum_cost_delay = None;
    model.session_isolation_in_flight = false;
    model.tx_control_in_flight = None;
    model.pending_tx_commit = false;
    model.pending_read_only_disable = false;
    model.error = None;
    model.error_expanded = false;
    clear_error_location(model);
    model.password_prompt = None;
    model.pending_run = None;
    model.parameter_prompt = None;
    model.pending_plan = None;
    model.pending_copy = None;
    model.update_lookup = None;
    model.row_draft = None;
    model.update_prompt = None;
    model.pending_update = None;
    model.cell_update_notice = None;
    model.refresh_notice = None;
    model.result_diff_notice = None;
    model.pinned_result = None;
    model.result_diff = None;
    model.clipboard_notice = None;
    model.inspector = None;
    model.definition = None;
    model.schema_diagram = None;
    model.schema_diagram_request = model.schema_diagram_request.wrapping_add(1);
    model.server_activity = None;
    model.server_activity_request = model.server_activity_request.wrapping_add(1);
    model.security_audit = None;
    model.security_audit_request = model.security_audit_request.wrapping_add(1);
    model.schema_diff = None;
    model.schema_diff_request = model.schema_diff_request.wrapping_add(1);
    model.import_wizard = None;
    model.import_wizard_request = model.import_wizard_request.wrapping_add(1);
    model.routine_runner = None;
    model.routine_runner_request = model.routine_runner_request.wrapping_add(1);
    model.maintenance_ops = None;
    model.maintenance_ops_request = model.maintenance_ops_request.wrapping_add(1);
    model.maintenance_limits_request = model.maintenance_limits_request.wrapping_add(1);
    model.query_performance = None;
    model.query_performance_request = model.query_performance_request.wrapping_add(1);
    model.index_advisor = None;
    model.index_advisor_request = model.index_advisor_request.wrapping_add(1);
    model.wal_observability = None;
    model.wal_observability_request = model.wal_observability_request.wrapping_add(1);
    model.connection_pool = None;
    model.connection_pool_request = model.connection_pool_request.wrapping_add(1);
    model.data_masking = None;
    model.data_masking_request = model.data_masking_request.wrapping_add(1);
    model.data_sync = None;
    model.data_sync_request = model.data_sync_request.wrapping_add(1);
    model.synthetic_seed = None;
    model.synthetic_seed_request = model.synthetic_seed_request.wrapping_add(1);
    model.logical_replication = None;
    model.logical_replication_request = model.logical_replication_request.wrapping_add(1);
    model.cluster_config = None;
    model.cluster_config_request = model.cluster_config_request.wrapping_add(1);
    model.data_browser = None;
    model.data_browser_request = model.data_browser_request.wrapping_add(1);
    model.plan_diff = None;
    model.plan_diff_request = model.plan_diff_request.wrapping_add(1);
    model.result_analytics = None;
    model.query_bench = None;
    model.query_bench_request = model.query_bench_request.wrapping_add(1);
    model.schema_snapshot = None;
    model.schema_snapshot_request = model.schema_snapshot_request.wrapping_add(1);
    model.pending_dependencies = None;
    model.connection_details = false;
    model.result_filter.clear();
    model.result_filtering = false;
    model.selected_row = 0;
    model.selected_column = 0;
    model.result_grid.reset_for_result(&[]);
    model.plan.clear();
    model.tree.reset_for_connection();
    model.completion.reset_for_connection();
    model.metadata_link = crate::app::model::MetadataLink::Shared;
    model.focus = Focus::Editor;
    true
}

fn export_format_entries() -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};

    [
        ExportFormat::Csv,
        ExportFormat::Tsv,
        ExportFormat::Json,
        ExportFormat::Ndjson,
        ExportFormat::Markdown,
        ExportFormat::Html,
        ExportFormat::Parquet,
    ]
    .into_iter()
    .map(|format| PaletteEntry {
        label: format.label().to_owned(),
        detail: format!(
            "{}; suggested extension {}",
            format.description(),
            format.extension()
        ),
        group: "Formats",
        command: PaletteCommand::ChooseExportFormat(format),
    })
    .collect()
}

fn export_note(model: &Model, set: &crate::query::result::ResultSet, matching: usize) -> String {
    if set.is_truncated() || !model.result_filter.trim().is_empty() {
        format!(
            "{matching} row(s) ready: this is what is on screen, not the {} the server returned. Choose a format; --output writes the full result.",
            set.rows_seen
        )
    } else {
        format!(
            "{matching} row(s) ready from the retained result. Choose a format before naming the destination."
        )
    }
}

fn begin_export_format(model: &mut Model, format: ExportFormat) -> Vec<Effect> {
    if refuse_unavailable_result(model) {
        return Vec::new();
    }
    let Some(note) = (|| {
        let set = model.visible_result()?;
        let matching = model.displayed_rows().len();
        (matching > 0).then(|| export_note(model, set, matching))
    })() else {
        return Vec::new();
    };
    model.name_prompt = Some(crate::app::model::NamePrompt::for_export(format, note));
    Vec::new()
}

/// The entries the palette offers: applicable commands, useful chord fallbacks,
/// then every loaded object.
fn palette_entries(model: &Model) -> Vec<crate::app::palette::PaletteEntry> {
    use crate::app::palette::{PaletteCommand, PaletteEntry};
    use crate::ui::keymap::chord_key_label;
    // Unit models are intentionally constructible without the interactive
    // runtime. Their empty snapshot uses the built-in keymap only as a test
    // compatibility fallback; the live model always carries the configured
    // snapshot supplied by `cli::interactive`.
    let snapshot = if model.keymap_snapshot.is_empty() {
        crate::ui::keymap::Keymap::new().snapshot()
    } else {
        model.keymap_snapshot.clone()
    };
    let mut entries: Vec<PaletteEntry> = vec![PaletteEntry {
        label: "Connection and auth details".to_owned(),
        detail: format!(
            "{}; trust, transport, and cloud identity",
            model.connection.label()
        ),
        group: "Session",
        command: PaletteCommand::ConnectionDetails,
    }];

    entries.push(PaletteEntry {
        label: "Server notice retention".into(),
        detail: format!(
            "{} omitted, {} shortened, {} abandoned; {}",
            model.notice_state.pending.omitted.words(),
            model.notice_state.pending.shortened.words(),
            model.notice_state.pending.abandoned.words(),
            if model.notice_state.pending.needs_report() {
                "pending"
            } else {
                "client accounting"
            }
        ),
        group: "Session",
        command: PaletteCommand::NoticeDetails,
    });

    // A command appears once even when several active keys invoke it. The
    // detail keeps every active direct key, with configured replacements first.
    let mut theme_keys = Vec::new();
    for binding in snapshot
        .bindings
        .iter()
        .filter(|binding| binding.action == Action::SwitchTheme)
    {
        if !theme_keys.contains(&binding.key) {
            theme_keys.push(binding.key.clone());
        }
    }
    for chord in snapshot
        .chords
        .iter()
        .filter(|chord| chord.action == Action::SwitchTheme)
    {
        let Some(prefix) = &snapshot.prefix else {
            break;
        };
        let key = format!("{prefix} {}", chord_key_label(chord.key));
        if !theme_keys.contains(&key) {
            theme_keys.push(key);
        }
    }
    entries.push(PaletteEntry {
        label: "Switch theme".into(),
        detail: if theme_keys.is_empty() {
            "Cycle theme for this session".into()
        } else {
            theme_keys.join(" / ")
        },
        group: "Session",
        command: PaletteCommand::Run(Action::SwitchTheme),
    });
    for (choice, summary) in [
        (crate::config::ThemeChoice::Dark, "Dark palette"),
        (crate::config::ThemeChoice::Light, "Light palette"),
        (
            crate::config::ThemeChoice::HighContrast,
            "High contrast palette",
        ),
        (
            crate::config::ThemeChoice::FieldIndustrial,
            "Dark industrial palette",
        ),
        (crate::config::ThemeChoice::Material, "Dark tonal palette"),
        (
            crate::config::ThemeChoice::Atelier,
            "Dark editorial palette",
        ),
        (crate::config::ThemeChoice::Paper, "Light archival palette"),
    ] {
        entries.push(PaletteEntry {
            label: format!("Theme: {}", choice.label()),
            detail: summary.to_owned(),
            group: "Theme",
            command: PaletteCommand::SelectTheme(choice),
        });
    }
    let available_actions = crate::app::discovery::palette_actions(model);
    let removal_available = available_actions.contains(&Action::RemovePsqlCommand);
    let edit_arguments_available = available_actions.contains(&Action::EditPsqlArguments);
    let ambiguous_watch = if removal_available || edit_arguments_available {
        None
    } else {
        crate::app::palette::ambiguous_watch_notice(model)
    };
    let insert_refusal = crate::app::discovery::insert_template_availability(model)
        .and_then(Result::err)
        .map(|reason| format!("{reason}."));
    for action in available_actions {
        if matches!(
            action,
            Action::SwitchTheme | Action::EditPsqlArguments | Action::RemovePsqlCommand
        ) {
            continue;
        }
        let bindings: Vec<&crate::app::discovery::KeyBindingSnapshot> = snapshot
            .bindings
            .iter()
            .filter(|binding| binding.action == action)
            .collect();
        if bindings.is_empty() && action != Action::Complete {
            continue;
        }
        let label = crate::ui::keymap::description_of(&action).to_owned();
        let mut keys: Vec<&str> = Vec::new();
        for binding in &bindings {
            if !keys.contains(&binding.key.as_str()) {
                keys.push(binding.key.as_str());
            }
        }
        let portable_chord = bindings.first().is_some_and(|binding| binding.after_chord);
        let chord_key = if (portable_chord || action == Action::Complete)
            && let Some(prefix) = &snapshot.prefix
            && let Some(chord) = snapshot.chords.iter().find(|chord| chord.action == action)
        {
            Some(format!("{prefix} {}", chord_key_label(chord.key)))
        } else {
            None
        };
        if let Some(key) = chord_key.as_deref() {
            if portable_chord {
                keys.insert(0, key);
            } else {
                keys.push(key);
            }
        }
        entries.push(PaletteEntry {
            label,
            detail: if keys.is_empty() {
                "At the editor cursor".to_owned()
            } else {
                keys.join(" / ")
            },
            group: crate::app::discovery::palette_group(&action),
            command: PaletteCommand::Run(action),
        });
    }

    for (action, label) in [
        (Action::PreparePsqlCommand, "Prepare psql command"),
        (Action::EditPsqlArguments, "Edit psql arguments"),
        (Action::RemovePsqlCommand, "Remove psql command"),
        (Action::RemoveSavedQuery, "Remove saved query"),
        (
            Action::OpenSetup,
            "Tune preferences (icons, theme, density)",
        ),
        (
            Action::PinResultSnapshot,
            "Pin the current result set as an A/B baseline snapshot",
        ),
        (
            Action::CompareResultSnapshot,
            "Compare the pinned baseline against the current result set",
        ),
        (
            Action::PlanJumpHotspot,
            "Jump to the bottleneck hotspot node in the active query plan",
        ),
        (
            Action::PlanJumpEstimateMismatch,
            "Jump to the next row-estimate mismatch in the active query plan",
        ),
        (
            Action::PlanJumpSeqScan,
            "Jump to the next Seq Scan node in the active query plan",
        ),
        (
            Action::PlanJumpNestedLoop,
            "Jump to the next Nested Loop node in the active query plan",
        ),
        (
            Action::PlanJumpIndexScan,
            "Jump to the next index scan node in the active query plan",
        ),
        (
            Action::PlanJumpParallel,
            "Jump to the next parallel execution node in the active query plan",
        ),
        (
            Action::PlanJumpSort,
            "Jump to the next Sort or Incremental Sort node in the active query plan",
        ),
        (
            Action::PlanJumpHash,
            "Jump to the next Hash, Hash Join, or HashAggregate node in the active query plan",
        ),
        (
            Action::PlanJumpBufferRead,
            "Jump to the next query plan node with physical, local, or temp buffer reads",
        ),
        (
            Action::PlanJumpCte,
            "Jump to the next CTE or subplan node in the active query plan",
        ),
        (
            Action::PlanJumpBitmapScan,
            "Jump to the next bitmap scan node in the active query plan",
        ),
        (
            Action::PlanJumpAggregate,
            "Jump to the next aggregate or window node in the active query plan",
        ),
        (
            Action::PlanJumpMergeJoin,
            "Jump to the next merge join node in the active query plan",
        ),
        (
            Action::PlanJumpMaterialize,
            "Jump to the next materialize or memoize node in the active query plan",
        ),
        (
            Action::PlanJumpAppend,
            "Jump to the next append or recursive union node in the active query plan",
        ),
        (
            Action::PlanJumpLimit,
            "Jump to the next Limit node in the active query plan",
        ),
        (
            Action::PlanJumpModifyTable,
            "Jump to the next ModifyTable or LockRows node in the active query plan",
        ),
        (
            Action::PlanJumpFunctionScan,
            "Jump to the next Function/Values/ProjectSet scan in the active query plan",
        ),
        (
            Action::PlanJumpTidScan,
            "Jump to the next Tid Scan or Tid Range Scan node in the active query plan",
        ),
        (
            Action::PlanJumpWindow,
            "Jump to the next WindowAgg node in the active query plan",
        ),
        (
            Action::PlanJumpMultiLoop,
            "Jump to the next multi-loop node (Actual Loops > 1) in the active query plan",
        ),
        (
            Action::PlanJumpSubqueryScan,
            "Jump to the next Subquery Scan node in the active query plan",
        ),
        (
            Action::PlanJumpSetOp,
            "Jump to the next SetOp node in the active query plan",
        ),
        (
            Action::PlanJumpLockRows,
            "Jump to the next LockRows node in the active query plan",
        ),
        (
            Action::PlanJumpDiskSpill,
            "Jump to the next disk-spilling sort, hash, or temp-block node in the active query plan",
        ),
        (
            Action::PlanJumpFilterDiscard,
            "Jump to the next node discarding rows via Filter or Index Recheck in the active query plan",
        ),
        (
            Action::PlanExpandAll,
            "Expand all collapsed branches in the active query plan",
        ),
        (
            Action::PlanCollapseAll,
            "Collapse nested branches in the active query plan",
        ),
        (
            Action::CopyPlanSummary,
            "Copy the active query plan summary via OSC 52 review",
        ),
        (
            Action::CopyPlanNode,
            "Copy the selected query plan node details via OSC 52 review",
        ),
        (
            Action::CopyPlanMarkdown,
            "Copy the active query plan as a Markdown table via OSC 52",
        ),
        (
            Action::CopyPlanJson,
            "Copy the active query plan as a structured JSON report through the terminal",
        ),
        (
            Action::CopyPlanCsv,
            "Copy the active query plan as RFC 4180 CSV (requires OSC 52 opt-in)",
        ),
        (
            Action::CopyPlanTsv,
            "Copy the active query plan as TSV (requires OSC 52 opt-in)",
        ),
        (
            Action::CopyPlanYaml,
            "Copy the active query plan as a YAML document via OSC 52",
        ),
        (
            Action::CopyPlanNdjson,
            "Copy the active query plan as NDJSON via OSC 52",
        ),
        (
            Action::CopyPlanMermaid,
            "Copy the active query plan as a Mermaid flowchart via OSC 52",
        ),
        (
            Action::PlanJumpValuesScan,
            "Jump to the next Values Scan node in the active query plan",
        ),
        (
            Action::PlanJumpUnique,
            "Jump to the next Unique node in the active query plan",
        ),
        (
            Action::PlanJumpResult,
            "Jump to the next Result node in the active query plan",
        ),
        (
            Action::CopyPlanDot,
            "Copy the active query plan as Graphviz DOT via OSC 52",
        ),
        (
            Action::PlanJumpProjectSet,
            "Jump to the next ProjectSet node in the active query plan",
        ),
        (
            Action::PlanJumpRecursiveUnion,
            "Jump to the next Recursive Union node in the active query plan",
        ),
        (
            Action::PlanJumpWorkTableScan,
            "Jump to the next WorkTable Scan node in the active query plan",
        ),
        (
            Action::PlanJumpSampleScan,
            "Jump to the next Sample Scan node in the active query plan",
        ),
        (
            Action::PlanJumpTableFunction,
            "Jump to the next Table Function Scan node in the active query plan",
        ),
        (
            Action::PlanJumpGroup,
            "Jump to the next Group node in the active query plan",
        ),
        (
            Action::PlanJumpMemoize,
            "Jump to the next Memoize node in the active query plan",
        ),
        (
            Action::PlanJumpIncrementalSort,
            "Jump to the next Incremental Sort node in the active query plan",
        ),
        (
            Action::PlanJumpSubplan,
            "Jump to the next SubPlan or InitPlan node in the active query plan",
        ),
        (
            Action::CopyPlanToml,
            "Copy the active query plan as TOML via OSC 52",
        ),
        (
            Action::CopyPlanXml,
            "Copy the active query plan as XML via OSC 52",
        ),
        (
            Action::CopyPlanHtml,
            "Copy the active query plan as an HTML table via OSC 52",
        ),
        (
            Action::CopyPlanAscii,
            "Copy the active query plan as an ASCII box table via OSC 52",
        ),
        (
            Action::CopyPlanTree,
            "Copy the active query plan as an indented ASCII tree via OSC 52",
        ),
        (
            Action::PlanJumpIndexOnlyScan,
            "Jump to the next Index Only Scan node in the active query plan",
        ),
        (
            Action::PlanJumpGather,
            "Jump to the next Gather or Gather Merge node in the active query plan",
        ),
        (
            Action::PlanJumpMergeAppend,
            "Jump to the next Merge Append node in the active query plan",
        ),
        (
            Action::PlanJumpAntiJoin,
            "Jump to the next Anti Join node in the active query plan",
        ),
        (
            Action::PlanJumpSemiJoin,
            "Jump to the next Semi Join node in the active query plan",
        ),
        (
            Action::PlanJumpOuterJoin,
            "Jump to the next Outer Join (Left/Right/Full) node in the active query plan",
        ),
        (
            Action::PlanJumpHeapFetches,
            "Jump to the next Index Only Scan node with heap fetches in the active query plan",
        ),
        (
            Action::PlanJumpLossyBitmap,
            "Jump to the next Bitmap Heap Scan node with lossy heap blocks in the active query plan",
        ),
        (
            Action::PlanJumpWorkerShortfall,
            "Jump to the next Gather node that launched fewer workers than planned in the active query plan",
        ),
        (
            Action::PlanJumpNeverExecuted,
            "Jump to the next never-executed node (Actual Loops 0) in the active query plan",
        ),
        (
            Action::ToggleColumnStats,
            "Show or hide live column quick-stats in Results",
        ),
        (
            Action::JumpToResultColumn,
            "Jump to a source column in Results",
        ),
        (Action::JumpToResultRow, "Jump to a visible row in Results"),
        (
            Action::SortResultColumn,
            "Sort the selected column in Results",
        ),
        (
            Action::ToggleFreezeFirstColumn,
            "Freeze or unfreeze the first column in Results",
        ),
        (
            Action::ResetResultView,
            "Reset result grid widths, hidden columns, and order",
        ),
        (
            Action::HideResultColumn,
            "Hide the selected column in Results",
        ),
        (
            Action::ShowAllResultColumns,
            "Show all hidden columns in Results",
        ),
        (
            Action::InsertResultColumnName,
            "Paste quoted selected column name into SQL editor",
        ),
        (
            Action::InsertVisibleColumnList,
            "Paste visible Results column list into SQL editor",
        ),
        (
            Action::InsertCellWhereClause,
            "Insert query-ready WHERE clause for selected cell into SQL editor",
        ),
        (
            Action::InsertCellNotEqualClause,
            "Draft negated WHERE clause (<> or IS NOT NULL) for selected cell in SQL editor",
        ),
        (
            Action::InsertCellIlikeClause,
            "Draft case-insensitive ILIKE WHERE clause for selected cell in SQL editor",
        ),
        (
            Action::InsertCellNotIlikeClause,
            "Draft negated case-insensitive NOT ILIKE WHERE clause for selected cell",
        ),
        (
            Action::InsertCellIsNotDistinctClause,
            "Draft NULL-safe IS NOT DISTINCT FROM WHERE clause for selected cell",
        ),
        (
            Action::InsertCellIsDistinctClause,
            "Insert NULL-safe WHERE IS DISTINCT FROM clause for selected Results cell",
        ),
        (
            Action::InsertCellGteClause,
            "Insert a WHERE >= clause from the selected result cell into the editor",
        ),
        (
            Action::InsertCellLteClause,
            "Insert a WHERE <= clause from the selected result cell into the editor",
        ),
        (
            Action::InsertCellGtClause,
            "Insert a WHERE > clause from the selected result cell into the editor",
        ),
        (
            Action::InsertCellLtClause,
            "Insert a WHERE < clause from the selected result cell into the editor",
        ),
        (
            Action::InsertCellLikeClause,
            "Insert case-sensitive LIKE WHERE clause for selected cell",
        ),
        (
            Action::InsertCellNotLikeClause,
            "Insert case-sensitive NOT LIKE WHERE clause for selected cell",
        ),
        (
            Action::InsertCellPrefixClause,
            "Insert case-sensitive prefix LIKE WHERE clause for selected cell",
        ),
        (
            Action::InsertCellSuffixClause,
            "Insert case-sensitive suffix LIKE WHERE clause for selected cell",
        ),
        (
            Action::InsertCellIprefixClause,
            "Insert case-insensitive prefix ILIKE WHERE clause for selected cell",
        ),
        (
            Action::InsertCellIsuffixClause,
            "Insert case-insensitive suffix ILIKE WHERE clause for selected cell",
        ),
        (
            Action::InsertRowWhereClause,
            "Draft a composite WHERE clause for the selected result row",
        ),
        (
            Action::InsertRowJsonbLiteral,
            "Draft the selected result row as a PostgreSQL jsonb literal",
        ),
        (
            Action::InsertRowUpdateSql,
            "Draft a PostgreSQL UPDATE statement for the selected result row",
        ),
        (
            Action::InsertRowDeleteSql,
            "Draft DELETE statement for the selected Results row by its primary key",
        ),
        (
            Action::InsertRowUpsertSql,
            "Draft PostgreSQL ON CONFLICT upsert for the selected Results row",
        ),
        (
            Action::InsertFilterWhereClause,
            "Draft WHERE clause from active Results filter in SQL editor",
        ),
        (
            Action::InsertResultOrderBy,
            "Draft ORDER BY clause from active Results sort in SQL editor",
        ),
        (
            Action::InsertCellSqlLiteral,
            "Paste selected Results cell as escaped SQL literal or NULL",
        ),
        (
            Action::InsertColumnInList,
            "Insert query-ready IN (...) list for selected column into SQL editor",
        ),
        (
            Action::InsertColumnArrayLiteral,
            "Draft a PostgreSQL ARRAY[...] literal from distinct column values",
        ),
        (
            Action::InsertColumnAnyClause,
            "Draft selected column = ANY(ARRAY[...]) predicate in SQL editor",
        ),
        (
            Action::InsertColumnNotAnyClause,
            "Draft selected column <> ALL(ARRAY[...]) predicate in SQL editor",
        ),
        (
            Action::InsertColumnUnnestCte,
            "Draft selected column unnest(ARRAY[...]) CTE query in SQL editor",
        ),
        (
            Action::InsertColumnValuesCte,
            "Draft selected column WITH vals (VALUES ...) CTE query in SQL editor",
        ),
        (
            Action::InsertColumnBetweenClause,
            "Draft selected column BETWEEN min AND max WHERE predicate in SQL editor",
        ),
        (
            Action::InsertColumnNotBetweenClause,
            "Insert WHERE NOT BETWEEN clause from visible Results column values",
        ),
        (
            Action::InsertColumnNotInList,
            "Draft selected column NOT IN (...) predicate in SQL editor",
        ),
        (
            Action::CopyColumnInList,
            "Copy visible distinct non-NULL IN (...) list for the selected column via OSC 52 review",
        ),
        (
            Action::CopyRowAsJson,
            "Copy selected result row as JSON via OSC 52 review",
        ),
        (
            Action::InsertRowSql,
            "Stage SQL INSERT for the selected result row",
        ),
        (
            Action::CopyRowAsCsv,
            "Copy selected result row as CSV via OSC 52 review",
        ),
        (
            Action::CopyRowAsTsv,
            "Copy the selected Results row as TSV through the terminal",
        ),
        (
            Action::CopyRowAsMarkdown,
            "Copy selected result row as a Markdown table via OSC 52 review",
        ),
        (
            Action::CopyTableAsMarkdown,
            "Copy visible retained result rows as a Markdown table via OSC 52 review",
        ),
        (
            Action::CopyTableAsCsv,
            "Copy visible Results table as CSV via OSC 52 review",
        ),
        (
            Action::CopyTableAsJson,
            "Copy visible Results table as JSON via OSC 52 review",
        ),
        (
            Action::CopyTableAsTsv,
            "Copy visible retained rows as bounded TSV via OSC 52 review",
        ),
        (
            Action::CopyTableAsNdjson,
            "Copy visible retained result rows as NDJSON lines via OSC 52",
        ),
        (
            Action::CopyTableAsInsertSql,
            "Copy visible retained result rows as multi-row SQL VALUES via OSC 52",
        ),
        (
            Action::CopyColumnValues,
            "Copy visible column values via OSC 52 review",
        ),
        (
            Action::CopyColumnDistinctValues,
            "Copy unique non-NULL values from the selected Results column via OSC 52",
        ),
        (
            Action::CopyColumnStats,
            "Copy selected column quick-stats summary via OSC 52 review",
        ),
        (
            Action::CopyTableValuesCte,
            "Copy visible Results rows as WITH sample (VALUES ...) CTE via OSC 52",
        ),
        (
            Action::CopyRowAsYaml,
            "Copy selected Results row as YAML mapping via OSC 52",
        ),
        (
            Action::CopyRowHtml,
            "Copy selected Results row as a vertical HTML table via OSC 52",
        ),
        (
            Action::CopyRowToml,
            "Copy selected Results row as TOML document via OSC 52",
        ),
        (
            Action::CopyRowXml,
            "Copy the selected retained result row as XML via OSC 52",
        ),
        (
            Action::CopyRowSqlValues,
            "Copy the selected retained result row as SQL VALUES via OSC 52",
        ),
        (
            Action::CopyRowAscii,
            "Copy selected row as vertical ASCII box table (opt-in OSC 52)",
        ),
        (
            Action::CopyRowPsqlExpanded,
            "Copy selected row as psql \\x expanded record (opt-in OSC 52)",
        ),
        (
            Action::CopyRowCopyStdin,
            "Copy selected row as PostgreSQL COPY FROM STDIN block via OSC 52",
        ),
        (
            Action::CopyTableAsYaml,
            "Copy visible Results rows as YAML sequence via OSC 52",
        ),
        (
            Action::CopyTableColumnarJson,
            "Copy visible Results rows as columnar JSON object via OSC 52",
        ),
        (
            Action::CopyTableHtml,
            "Copy visible Results rows as an HTML table via OSC 52",
        ),
        (
            Action::CopyTableSqlValues,
            "Copy visible Results rows as standalone SQL VALUES tuples via OSC 52",
        ),
        (
            Action::CopyTableToml,
            "Copy visible Results rows as TOML array of tables via OSC 52",
        ),
        (
            Action::CopyTableXml,
            "Copy visible retained result rows as an XML table via OSC 52",
        ),
        (
            Action::CopyTableAscii,
            "Copy visible retained result rows as a plain ASCII box table via OSC 52",
        ),
        (
            Action::CopyTablePsql,
            "Copy visible rows as psql aligned table (opt-in OSC 52)",
        ),
        (
            Action::CopyTablePsqlExpanded,
            "Copy visible rows as psql \\x expanded records (opt-in OSC 52)",
        ),
        (
            Action::CopyTableCopyStdin,
            "Copy visible rows as PostgreSQL COPY FROM STDIN block via OSC 52",
        ),
        (
            Action::CopyTableUpsertSql,
            "Copy visible rows as keyed INSERT ... ON CONFLICT upsert (cursor column is the key) via OSC 52",
        ),
        (
            Action::CopyTableTypedValuesCte,
            "Copy visible rows as a VALUES CTE typed by server column types via OSC 52",
        ),
        (
            Action::CopyTableCreateTableSql,
            "Copy result shape as CREATE TABLE with server column types (no constraints) via OSC 52",
        ),
        (
            Action::CopyColumnJsonArray,
            "Copy visible Results column values as JSON array via OSC 52",
        ),
        (
            Action::CopyColumnSqlLiterals,
            "Copy distinct non-NULL column values as SQL literals via OSC 52",
        ),
        (
            Action::CopyColumnMarkdownList,
            "Copy distinct non-NULL column values as a Markdown list via OSC 52",
        ),
        (
            Action::InsertValuesCte,
            "Draft VALUES CTE query from visible Results rows",
        ),
        (
            Action::SetSearchPath,
            "Set the active PostgreSQL session search_path",
        ),
        (
            Action::SetStatementTimeout,
            "Set live PostgreSQL session statement_timeout",
        ),
        (
            Action::SetLockTimeout,
            "Set live PostgreSQL session lock_timeout",
        ),
        (
            Action::SetIdleInTxTimeout,
            "Set live PostgreSQL session idle_in_transaction_session_timeout",
        ),
        (
            Action::SetSessionTimezone,
            "Set or reset live PostgreSQL session TimeZone",
        ),
        (
            Action::SetApplicationName,
            "Set or reset live PostgreSQL session application_name",
        ),
        (
            Action::SetSessionRole,
            "Set or reset live PostgreSQL session ROLE",
        ),
        (
            Action::SetWorkMem,
            "Set or reset live PostgreSQL session work_mem",
        ),
        (
            Action::SetSessionJit,
            "Set or reset live PostgreSQL session jit (on/off)",
        ),
        (
            Action::SetEnableSeqscan,
            "Set or reset live PostgreSQL session enable_seqscan (on/off)",
        ),
        (
            Action::SetEnableIndexscan,
            "Toggle or reset PostgreSQL session enable_indexscan live",
        ),
        (
            Action::SetEnableIndexonlyscan,
            "Set or reset PostgreSQL session enable_indexonlyscan live",
        ),
        (
            Action::SetEnableBitmapscan,
            "Toggle or reset PostgreSQL session enable_bitmapscan live",
        ),
        (
            Action::SetEnableSort,
            "Set or reset PostgreSQL session enable_sort live",
        ),
        (
            Action::SetEnableHashagg,
            "Set or reset PostgreSQL session enable_hashagg live",
        ),
        (
            Action::SetEnableHashjoin,
            "Toggle or reset PostgreSQL session enable_hashjoin live",
        ),
        (
            Action::SetEnableNestloop,
            "Toggle or reset PostgreSQL session enable_nestloop live",
        ),
        (
            Action::SetEnableMergejoin,
            "Toggle or reset PostgreSQL session enable_mergejoin live",
        ),
        (
            Action::SetEnableMaterial,
            "Toggle PostgreSQL session enable_material",
        ),
        (
            Action::SetEnableMemoize,
            "Toggle PostgreSQL session enable_memoize",
        ),
        (
            Action::SetEnableIncrementalSort,
            "Toggle PostgreSQL session enable_incremental_sort",
        ),
        (
            Action::SetEnableGathermerge,
            "Toggle PostgreSQL session enable_gathermerge",
        ),
        (
            Action::SetEnableParallelHash,
            "Toggle PostgreSQL session enable_parallel_hash",
        ),
        (
            Action::SetEnablePartitionPruning,
            "Toggle PostgreSQL session enable_partition_pruning",
        ),
        (
            Action::SetParallelWorkers,
            "Set or reset live PostgreSQL session max_parallel_workers_per_gather",
        ),
        (
            Action::SetJoinCollapseLimit,
            "Set PostgreSQL session join_collapse_limit",
        ),
        (
            Action::SetFromCollapseLimit,
            "Set PostgreSQL session from_collapse_limit",
        ),
        (
            Action::SetEnableParallelAppend,
            "Set or reset PostgreSQL session enable_parallel_append (on/off)",
        ),
        (
            Action::SetEnablePartitionwiseJoin,
            "Set or reset PostgreSQL session enable_partitionwise_join (on/off)",
        ),
        (
            Action::SetEnablePartitionwiseAggregate,
            "Set or reset PostgreSQL session enable_partitionwise_aggregate (on/off)",
        ),
        (
            Action::SetGeqoThreshold,
            "Set or reset PostgreSQL session geqo_threshold (2..=1000)",
        ),
        (
            Action::SetEnableTidscan,
            "Set or reset PostgreSQL session enable_tidscan live",
        ),
        (
            Action::SetEnableAsyncAppend,
            "Set or reset PostgreSQL session enable_async_append live",
        ),
        (Action::SetGeqo, "Set or reset PostgreSQL session geqo live"),
        (
            Action::SetDefaultStatisticsTarget,
            "Set or reset PostgreSQL session default_statistics_target (1..=10000)",
        ),
        (
            Action::SetSeqPageCost,
            "Set or reset PostgreSQL session seq_page_cost live",
        ),
        (
            Action::SetRandomPageCost,
            "Set or reset PostgreSQL session random_page_cost live",
        ),
        (
            Action::SetPlanCacheMode,
            "Set or reset PostgreSQL session plan_cache_mode (auto/force_generic_plan/force_custom_plan)",
        ),
        (
            Action::SetConstraintExclusion,
            "Set or reset PostgreSQL session constraint_exclusion (partition/on/off)",
        ),
        (
            Action::SetParallelLeaderParticipation,
            "Set or reset PostgreSQL session parallel_leader_participation (on/off)",
        ),
        (
            Action::SetHashMemMultiplier,
            "Set or reset PostgreSQL session hash_mem_multiplier (1..=1000)",
        ),
        (
            Action::SetCpuTupleCost,
            "Set or reset PostgreSQL session cpu_tuple_cost (0..=100)",
        ),
        (
            Action::SetParallelSetupCost,
            "Set or reset PostgreSQL session parallel_setup_cost (0..=1000000)",
        ),
        (
            Action::SetParallelTupleCost,
            "Set or reset PostgreSQL session parallel_tuple_cost (0..=100)",
        ),
        (
            Action::SetJitAboveCost,
            "Set or reset PostgreSQL session jit_above_cost (-1 or 0..=10000000)",
        ),
        (
            Action::SetCpuIndexTupleCost,
            "Set or reset PostgreSQL session cpu_index_tuple_cost (0..=100)",
        ),
        (
            Action::SetCpuOperatorCost,
            "Set or reset PostgreSQL session cpu_operator_cost (0..=100)",
        ),
        (
            Action::SetJitInlineAboveCost,
            "Set or reset PostgreSQL session jit_inline_above_cost (-1 or 0..=10000000)",
        ),
        (
            Action::SetJitOptimizeAboveCost,
            "Set or reset PostgreSQL session jit_optimize_above_cost (-1 or 0..=10000000)",
        ),
        (
            Action::SetMinParallelTableScanSize,
            "Set or reset PostgreSQL session min_parallel_table_scan_size (0 or 8kB..=64GB)",
        ),
        (
            Action::SetMinParallelIndexScanSize,
            "Set or reset PostgreSQL session min_parallel_index_scan_size (0 or 8kB..=64GB)",
        ),
        (
            Action::SetCursorTupleFraction,
            "Set or reset PostgreSQL session cursor_tuple_fraction (0..=1)",
        ),
        (
            Action::SetGeqoEffort,
            "Set or reset PostgreSQL session geqo_effort (1..=10)",
        ),
        (
            Action::SetJitExpressions,
            "Set or reset PostgreSQL session jit_expressions (on/off)",
        ),
        (
            Action::SetJitTupleDeforming,
            "Set or reset PostgreSQL session jit_tuple_deforming (on/off)",
        ),
        (
            Action::SetGeqoSelectionBias,
            "Set or reset PostgreSQL session geqo_selection_bias (1.5..=2.0)",
        ),
        (
            Action::SetGeqoSeed,
            "Set or reset PostgreSQL session geqo_seed (0.0..=1.0)",
        ),
        (
            Action::SetSynchronousCommit,
            "Set session synchronous_commit (on, off, local, remote_write, remote_apply)",
        ),
        (
            Action::SetByteaOutput,
            "Set session bytea_output (hex or escape)",
        ),
        (
            Action::SetIntervalStyle,
            "Set session intervalstyle (postgres, postgres_verbose, sql_standard, iso_8601)",
        ),
        (
            Action::SetExtraFloatDigits,
            "Set session extra_float_digits (-15..=3)",
        ),
        (
            Action::SetClientMinMessages,
            "Set session client_min_messages (debug5..debug1, log, notice, warning, error)",
        ),
        (
            Action::SetQuoteAllIdentifiers,
            "Set session quote_all_identifiers (on or off)",
        ),
        (
            Action::SetCheckFunctionBodies,
            "Set session check_function_bodies (on or off)",
        ),
        (
            Action::SetRowSecurity,
            "Set session row_security (on or off)",
        ),
        (
            Action::SetDatestyleOrder,
            "Set session DateStyle input order (MDY, DMY, or YMD; ISO output)",
        ),
        (
            Action::SetParallelMaintenanceWorkers,
            "Set session max_parallel_maintenance_workers (0 to 1024)",
        ),
        (
            Action::SetEffectiveIoConcurrency,
            "Set session effective_io_concurrency (0 to 1000)",
        ),
        (
            Action::SetVacuumCostDelay,
            "Set session vacuum_cost_delay in milliseconds (0 to 100)",
        ),
        (
            Action::SetMaintenanceWorkMem,
            "Set or reset PostgreSQL session maintenance_work_mem live",
        ),
        (
            Action::SetEffectiveCacheSize,
            "Set or reset PostgreSQL session effective_cache_size live",
        ),
        (
            Action::ToggleReadOnly,
            "Toggle PostgreSQL session read-only mode in autocommit",
        ),
        (
            Action::SetSessionIsolation,
            "Set session default PostgreSQL transaction isolation level",
        ),
        (
            Action::BeginTransaction,
            "Begin an explicit PostgreSQL transaction (BEGIN)",
        ),
        (
            Action::BeginTransactionWithIsolation,
            "Begin an explicit PostgreSQL transaction with isolation level",
        ),
        (
            Action::CommitTransaction,
            "Commit the active PostgreSQL transaction (COMMIT)",
        ),
        (
            Action::RollbackTransaction,
            "Roll back the active or failed PostgreSQL transaction (ROLLBACK)",
        ),
        (
            Action::CreateSavepoint,
            "Create a named PostgreSQL savepoint (SAVEPOINT)",
        ),
        (
            Action::RollbackToSavepoint,
            "Roll back to a named PostgreSQL savepoint (ROLLBACK TO SAVEPOINT)",
        ),
        (
            Action::ReleaseSavepoint,
            "Release a named PostgreSQL savepoint (RELEASE SAVEPOINT)",
        ),
        (
            Action::FilterBySelectedCell,
            "Filter Results by the selected retained cell value",
        ),
        (
            Action::ExcludeBySelectedCell,
            "Exclude selected cell value from Results",
        ),
        (
            Action::FilterColumnNull,
            "Filter Results where selected column is NULL",
        ),
        (
            Action::FilterColumnNotNull,
            "Filter Results where selected column is NOT NULL",
        ),
        (Action::ClearResultFilter, "Clear active Results filter"),
        (
            Action::ObjectSelectPreview,
            "Insert SELECT ... LIMIT 100 preview SQL for the selected object",
        ),
        (
            Action::ObjectSelectLatest,
            "Draft SELECT ... ORDER BY DESC LIMIT 100 for selected object",
        ),
        (
            Action::ObjectColumnDistribution,
            "Draft GROUP BY value distribution SQL for selected column",
        ),
        (
            Action::ObjectColumnDistinct,
            "Draft SELECT DISTINCT SQL for selected column",
        ),
        (
            Action::ObjectTableSize,
            "Draft table/relation storage size SQL for selected object",
        ),
        (
            Action::ObjectTableStats,
            "Draft pg_stat_user_tables health query for selected relation",
        ),
        (
            Action::ObjectIndexUsage,
            "Draft pg_stat_user_indexes usage query for selected relation",
        ),
        (
            Action::ObjectColumnNullCheck,
            "Draft NULL coverage check query for selected column",
        ),
        (
            Action::ObjectAnalyzeTemplate,
            "Draft ANALYZE VERBOSE statement for selected relation",
        ),
        (
            Action::ObjectCollapseAll,
            "Collapse all expanded branches in Objects",
        ),
        (
            Action::ClearObjectFilter,
            "Clear the active Objects tree filter",
        ),
        (
            Action::ObjectColumnDuplicates,
            "Draft duplicate values query for selected column",
        ),
        (
            Action::ObjectTableLocks,
            "Draft pg_locks active locks query for selected table",
        ),
        (
            Action::ObjectTableConstraints,
            "Draft pg_constraint definitions query for selected table",
        ),
        (
            Action::ObjectTableTriggers,
            "Draft pg_trigger definitions query for selected table or view",
        ),
        (
            Action::ObjectTablePolicies,
            "Draft pg_policies RLS query for selected table",
        ),
        (
            Action::ObjectTableGrants,
            "Draft pg_class ACL grants query for the selected relation",
        ),
        (
            Action::ObjectTableIoStats,
            "Draft pg_statio_user_tables buffer hit ratio query for the selected relation",
        ),
        (
            Action::ObjectTablePartitions,
            "Draft pg_inherits child partitions and bounds query for the selected table",
        ),
        (
            Action::ObjectColumnStats,
            "Draft pg_stats planner statistics query for the selected column",
        ),
        (
            Action::ObjectTableForeignKeys,
            "Draft outgoing and incoming foreign keys query for the selected table",
        ),
        (
            Action::ObjectTableOptions,
            "Draft reloptions, persistence, replica identity, and tablespace query",
        ),
        (
            Action::ObjectTableToast,
            "Draft TOAST table size and page/tuple breakdown query",
        ),
        (
            Action::ObjectColumnMinMax,
            "Draft min, max, distinct, and non-NULL summary query for the selected column",
        ),
        (
            Action::ObjectTableIndexes,
            "Draft index definitions and validity query for the selected relation",
        ),
        (
            Action::ObjectTableVacuumStatus,
            "Draft vacuum, dead-tuple, and XID age query for the selected table",
        ),
        (
            Action::ObjectTableColumns,
            "Draft catalog column metadata query for the selected relation",
        ),
        (
            Action::ObjectColumnLengthStats,
            "Draft text length and empty-string query for the selected column",
        ),
        (
            Action::ObjectTableRules,
            "Draft rewrite rules query for the selected relation",
        ),
        (
            Action::ObjectTableSequences,
            "Draft owned and identity sequences query for the selected table",
        ),
        (
            Action::ObjectTableDependencies,
            "Draft dependent objects query for the selected relation",
        ),
        (
            Action::ObjectColumnPercentiles,
            "Draft discrete percentile distribution query for the selected column",
        ),
        (
            Action::ObjectTablePublications,
            "Draft logical replication publications query for the selected table",
        ),
        (
            Action::ObjectTableExtendedStats,
            "Draft extended planner statistics query for the selected relation",
        ),
        (
            Action::ObjectTableIndexIo,
            "Draft per-index buffer I/O hit ratio query for the selected relation",
        ),
        (
            Action::ObjectColumnWhitespaceCheck,
            "Draft leading/trailing whitespace and non-ASCII check for the selected column",
        ),
        (
            Action::ObjectTableInheritance,
            "Draft parent and child table inheritance query for the selected table",
        ),
        (
            Action::ObjectTableComments,
            "Draft relation and column comments query for the selected relation",
        ),
        (
            Action::ObjectTableReferencingViews,
            "Draft referencing views and materialized views query for the selected relation",
        ),
        (
            Action::ObjectColumnCaseConflicts,
            "Draft case-only collision check query for the selected column",
        ),
        (
            Action::ObjectTableReplicaIdentity,
            "Draft replica identity, persistence, and RLS metadata query for the selected table",
        ),
        (
            Action::ObjectTableColumnDefaults,
            "Draft column defaults, identity, and generated expression query for the selected relation",
        ),
        (
            Action::ObjectTableBloatEstimate,
            "Draft heap bloat, dead-tuple percentage, and vacuum recency query for the selected relation",
        ),
        (
            Action::ObjectColumnCardinality,
            "Draft distinct count, selectivity percentage, and duplicate-row audit query for the selected column",
        ),
        (
            Action::ObjectTableAutovacuumThresholds,
            "Draft effective autovacuum and autoanalyze threshold query for the selected table",
        ),
        (
            Action::ObjectTableUnusedIndexes,
            "Draft unused non-unique index audit query for the selected relation",
        ),
        (
            Action::ObjectTableColumnGrants,
            "Draft column-level privilege grants query for the selected relation",
        ),
        (
            Action::ObjectColumnPatternProfile,
            "Draft value shape pattern profile query for the selected column",
        ),
        (
            Action::ObjectTableFreezeAge,
            "Draft XID and multixact freeze age audit query for the selected relation",
        ),
        (
            Action::ObjectTableDuplicateIndexes,
            "Draft duplicate and prefix-redundant index audit query for the selected relation",
        ),
        (
            Action::ObjectTableUnindexedFks,
            "Draft unindexed foreign key constraint audit query for the selected table",
        ),
        (
            Action::ObjectColumnEmptyVsNull,
            "Draft NULL vs empty string vs whitespace breakdown query for the selected column",
        ),
        (
            Action::ObjectTableInvalidIndexes,
            "Draft invalid, unready, and dead index audit query for the selected relation",
        ),
        (
            Action::ObjectTableHotUpdates,
            "Draft HOT update ratio and fillfactor inspection query for the selected table",
        ),
        (
            Action::ObjectTableColumnStorage,
            "Draft column TOAST storage, compression, and alignment query for the selected relation",
        ),
        (
            Action::ObjectColumnNonAscii,
            "Draft non-ASCII and control-character audit query for the selected column",
        ),
        (
            Action::ObjectTableNotValidConstraints,
            "Insert NOT VALID table constraints audit SQL (convalidated false check FK)",
        ),
        (
            Action::ObjectTableDisabledTriggers,
            "Insert disabled, replica, or always table triggers audit SQL",
        ),
        (
            Action::ObjectTableSeqVsIdxScans,
            "Insert sequential vs index scan ratio SQL from pg_stat_user_tables",
        ),
        (
            Action::ObjectColumnRareValues,
            "Insert least-frequent column values audit SQL (bottom 50 occurrences)",
        ),
        (
            Action::ObjectTableCheckConstraints,
            "Insert CHECK constraints audit SQL for selected table",
        ),
        (
            Action::ObjectTableDmlActivity,
            "Insert insert/update/delete DML activity SQL for selected table",
        ),
        (
            Action::ObjectTableColumnCollations,
            "Insert per-column collation metadata SQL for selected table",
        ),
        (
            Action::ObjectColumnTopLengths,
            "Insert longest column values audit SQL (top 25 by character and octet length)",
        ),
        (
            Action::ObjectTableExclusionConstraints,
            "Insert EXCLUDE constraints audit SQL for selected table",
        ),
        (
            Action::ObjectTableGeneratedColumns,
            "Insert generated and identity columns audit SQL for selected table",
        ),
        (
            Action::ObjectTablePartialIndexes,
            "Insert partial and expression indexes audit SQL for selected table",
        ),
        (
            Action::ObjectColumnPrefixDistribution,
            "Insert 3-char prefix distribution audit SQL for selected column",
        ),
        (
            Action::ObjectSelectSample,
            "Draft SELECT ... TABLESAMPLE SYSTEM (1) LIMIT 100 for selected table (small tables can return no rows)",
        ),
        (
            Action::ObjectColumnIndexes,
            "Insert indexes-using-this-column audit SQL for selected column",
        ),
        (
            Action::ObjectTableVisibilityMap,
            "Insert visibility map and page estimate SQL for selected table (as of last VACUUM, ANALYZE or DDL)",
        ),
        (
            Action::ObjectColumnTimeBuckets,
            "Insert rows-per-day buckets SQL for selected date or timestamp column (reads the whole table)",
        ),
        (
            Action::ObjectVacuumTemplate,
            "Draft VACUUM (VERBOSE, ANALYZE) statement for selected table",
        ),
        (
            Action::ObjectCreateIndexTemplate,
            "Draft CREATE INDEX template for selected column",
        ),
        (
            Action::ObjectCountRows,
            "Insert SELECT count(*) SQL for the selected object",
        ),
        (
            Action::ObjectInsertTemplate,
            "Insert INSERT INTO ... VALUES template for the selected table",
        ),
        (
            Action::ObjectUpdateTemplate,
            "Draft UPDATE ... SET ... WHERE template for the selected table",
        ),
        (
            Action::ObjectDeleteTemplate,
            "Draft DELETE FROM ... WHERE template for the selected table",
        ),
        (
            Action::ObjectColumnList,
            "Insert quoted column list for the selected object",
        ),
        (
            Action::ObjectInsertQualifiedName,
            "Insert qualified object name at editor caret",
        ),
        (
            Action::ObjectCopyQualifiedName,
            "Copy qualified object name via OSC 52 review",
        ),
        (
            Action::StatementOutline,
            "Open the offline SQL statement outline and jump to a statement",
        ),
        (
            Action::FormatStatement,
            "Format only the active SQL statement under the cursor",
        ),
        (
            Action::ToggleStatementComment,
            "Toggle line comments across the active SQL statement",
        ),
        (
            Action::WrapStatementInCte,
            "Wrap the active SELECT or VALUES query in a CTE",
        ),
        (
            Action::WrapStatementInCount,
            "Wrap the active SELECT, VALUES, or WITH query in SELECT count(*)",
        ),
        (
            Action::ToggleStatementLimit,
            "Add or remove LIMIT 100 on the active SQL statement",
        ),
        (
            Action::ToggleStatementExplain,
            "Toggle EXPLAIN (ANALYZE, BUFFERS) on the active SQL statement",
        ),
        (
            Action::ToggleStatementDistinct,
            "Toggle DISTINCT on the active SELECT statement",
        ),
        (
            Action::ToggleStatementReturning,
            "Toggle RETURNING * on the active DML statement",
        ),
        (
            Action::WrapStatementInSubquery,
            "Wrap the active query in SELECT * FROM (...) AS sub",
        ),
        (
            Action::WrapStatementInTempTable,
            "Wrap the active query in CREATE TEMP TABLE tmp_result AS",
        ),
        (
            Action::WrapStatementInJsonAgg,
            "Wrap the active query in jsonb_agg(to_jsonb(sub.*))",
        ),
        (
            Action::WrapStatementInDoBlock,
            "Wrap the active statement in a PL/pgSQL DO block",
        ),
        (
            Action::WrapStatementInExists,
            "Wrap the active query in SELECT EXISTS (...)",
        ),
        (
            Action::WrapStatementInTempView,
            "Wrap the active query in a temporary view",
        ),
        (
            Action::WrapStatementInMaterializedCte,
            "Wrap the active query in a materialized CTE",
        ),
        (
            Action::ToggleStatementForUpdate,
            "Toggle FOR UPDATE SKIP LOCKED on the active query",
        ),
        (
            Action::WrapStatementInNotMaterializedCte,
            "Wrap the active query in a NOT MATERIALIZED CTE",
        ),
        (
            Action::WrapStatementInRowNumber,
            "Wrap the active query with row_number() OVER ()",
        ),
        (
            Action::WrapStatementInPrepare,
            "Wrap the active statement in PREPARE ignatius_stmt AS",
        ),
        (
            Action::ToggleStatementOnConflictDoNothing,
            "Toggle ON CONFLICT DO NOTHING on the active INSERT",
        ),
        (
            Action::WrapStatementInNotExists,
            "Wrap active SQL query in SELECT NOT EXISTS (...) AS is_empty",
        ),
        (
            Action::WrapStatementInJsonPretty,
            "Wrap active SQL query in jsonb_pretty(jsonb_agg(...))",
        ),
        (
            Action::WrapStatementInExplainJson,
            "Wrap active SQL statement in EXPLAIN (FORMAT JSON)",
        ),
        (
            Action::ToggleStatementFetchFirst,
            "Toggle FETCH FIRST 100 ROWS ONLY on active SQL query",
        ),
        (
            Action::WrapStatementInExplainAnalyzeBuffers,
            "Wrap active SQL statement in EXPLAIN (ANALYZE, BUFFERS)",
        ),
        (
            Action::WrapStatementInRowJson,
            "Wrap active SQL query in SELECT to_jsonb(sub.*) AS row_json",
        ),
        (
            Action::WrapStatementInDistinctCount,
            "Wrap active SQL query in count(DISTINCT sub.*) and total row count",
        ),
        (
            Action::ToggleStatementOffset,
            "Toggle OFFSET 100 on active SQL query",
        ),
        (
            Action::WrapStatementInExplainAnalyzeJson,
            "Wrap active SQL statement in EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)",
        ),
        (
            Action::WrapStatementInResultChecksum,
            "Wrap active SQL query in an MD5 result checksum query",
        ),
        (
            Action::WrapStatementInDeclareCursor,
            "Wrap active SQL query in DECLARE ignatius_cur CURSOR FOR",
        ),
        (
            Action::ToggleStatementForShare,
            "Toggle FOR SHARE on active SQL query",
        ),
        (
            Action::WrapStatementInExplainVerboseSettings,
            "Wrap active SQL statement in EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)",
        ),
        (
            Action::WrapStatementInDuplicateRows,
            "Wrap active SQL query to surface duplicate rows and counts",
        ),
        (
            Action::WrapStatementInTempTableDrop,
            "Wrap active SQL query in CREATE TEMP TABLE tmp_result ON COMMIT DROP AS",
        ),
        (
            Action::ToggleStatementForNoKeyUpdate,
            "Toggle FOR NO KEY UPDATE on active SQL query",
        ),
        (
            Action::WrapStatementInExplainAnalyzeVerbose,
            "Wrap active statement in EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)",
        ),
        (
            Action::WrapStatementInSampleRows,
            "Wrap active query in ORDER BY random() LIMIT 20 sample query",
        ),
        (
            Action::WrapStatementInDistinctRows,
            "Wrap active query in SELECT DISTINCT * subquery",
        ),
        (
            Action::ToggleStatementForKeyShare,
            "Toggle FOR KEY SHARE row lock on active query",
        ),
        (
            Action::WrapStatementInExplainCostsOff,
            "Wrap active statement in EXPLAIN (COSTS OFF)",
        ),
        (
            Action::WrapStatementInExplainWal,
            "Wrap active statement in EXPLAIN (ANALYZE, BUFFERS, WAL)",
        ),
        (
            Action::WrapStatementInFirstRow,
            "Wrap active query in SELECT * FROM (...) LIMIT 1",
        ),
        (
            Action::ToggleStatementUnionAll,
            "Toggle top-level UNION and UNION ALL on active query",
        ),
        (
            Action::WrapStatementInExplainYaml,
            "Wrap active statement in EXPLAIN (FORMAT YAML)",
        ),
        (
            Action::WrapStatementInExplainNoTiming,
            "Wrap active statement in EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)",
        ),
        (
            Action::WrapStatementInExplainXml,
            "Wrap active statement in EXPLAIN (FORMAT XML)",
        ),
        (
            Action::ToggleStatementNowait,
            "Toggle NOWAIT on trailing row-lock clause in active query",
        ),
        (
            Action::WrapStatementInExplainSummary,
            "Wrap active statement in EXPLAIN (SUMMARY ON)",
        ),
        (
            Action::WrapStatementInExplainSettings,
            "Wrap active statement in EXPLAIN (SETTINGS ON)",
        ),
        (
            Action::WrapStatementInExplainVerbose,
            "Wrap active statement in EXPLAIN (VERBOSE)",
        ),
        (
            Action::ToggleStatementSkipLocked,
            "Toggle SKIP LOCKED on the active row-lock clause",
        ),
        (
            Action::WrapStatementInExplainBuffers,
            "Wrap active statement in EXPLAIN (BUFFERS)",
        ),
        (
            Action::WrapStatementInColumnNulls,
            "Wrap active query in per-column NULL profile",
        ),
        (
            Action::ToggleStatementIntersectAll,
            "Toggle top-level INTERSECT and INTERSECT ALL in active query",
        ),
        (
            Action::ToggleStatementExceptAll,
            "Toggle top-level EXCEPT and EXCEPT ALL in active query",
        ),
        (
            Action::ToggleStatementConcurrently,
            "Toggle CONCURRENTLY on the active CREATE INDEX, DROP INDEX, REINDEX, or REFRESH MATERIALIZED VIEW",
        ),
        (
            Action::ToggleStatementNotValid,
            "Toggle NOT VALID on the active ALTER TABLE ... ADD CHECK or FOREIGN KEY constraint",
        ),
        (
            Action::ToggleStatementIfExists,
            "Toggle IF EXISTS on the active DROP statement",
        ),
        (
            Action::ToggleStatementIfNotExists,
            "Toggle IF NOT EXISTS on the active CREATE statement",
        ),
        (
            Action::WrapStatementInTransaction,
            "Wrap the active SQL statement in BEGIN ... ROLLBACK",
        ),
        (
            Action::DeleteStatement,
            "Delete the active SQL statement under the cursor",
        ),
        (
            Action::StripStatementComments,
            "Remove SQL comments from the active statement",
        ),
        (
            Action::MinifyStatement,
            "Collapse the active SQL statement onto one line",
        ),
        (
            Action::UppercaseStatementKeywords,
            "Uppercase SQL keywords in the active statement",
        ),
        (
            Action::LowercaseStatementKeywords,
            "Lowercase SQL keywords in the active statement",
        ),
        (
            Action::DuplicateStatement,
            "Duplicate the active SQL statement below",
        ),
        (
            Action::CopyStatementSql,
            "Copy the active editor SQL statement via OSC 52 review",
        ),
        (Action::SwitchEditorBuffer, "Switch editor buffer"),
        (
            Action::DuplicateEditorBuffer,
            "Duplicate active editor buffer",
        ),
        (
            Action::CloseOtherEditorBuffers,
            "Close other unpinned editor buffers",
        ),
        (Action::NextStatement, "Jump to next SQL statement"),
        (Action::PrevStatement, "Jump to previous SQL statement"),
        (Action::DeleteLine, "Delete the current SQL line"),
    ] {
        if action == Action::EditPsqlArguments
            && !edit_arguments_available
            && ambiguous_watch.is_none()
        {
            continue;
        }
        if entries
            .iter()
            .any(|entry| entry.command == PaletteCommand::Run(action.clone()))
        {
            continue;
        }
        let mut keys: Vec<String> = Vec::new();
        for binding in snapshot
            .bindings
            .iter()
            .filter(|binding| binding.action == action)
        {
            if !keys.contains(&binding.key) {
                keys.push(binding.key.clone());
            }
        }
        if matches!(
            action,
            Action::EditPsqlArguments | Action::RemovePsqlCommand
        ) && let Some(prefix) = &snapshot.prefix
        {
            keys.extend(
                snapshot
                    .chords
                    .iter()
                    .filter(|chord| chord.action == action)
                    .map(|chord| format!("{prefix} {}", chord_key_label(chord.key))),
            );
        }
        let key_prefix = if keys.is_empty() {
            "Command palette".to_owned()
        } else {
            keys.join(" / ")
        };
        let available = match action {
            Action::EditPsqlArguments => edit_arguments_available,
            Action::RemovePsqlCommand => removal_available,
            _ => crate::app::discovery::action_is_available(model, &action),
        };
        let unavailable_psql = match action {
            Action::RemovePsqlCommand if !available => {
                Some(ambiguous_watch.unwrap_or(crate::app::palette::PSQL_REMOVAL_UNAVAILABLE))
            }
            Action::EditPsqlArguments if !available => ambiguous_watch,
            _ => None,
        };
        let unavailable_insert = insert_refusal
            .as_deref()
            .filter(|_| action == Action::ObjectInsertTemplate);
        let detail = if available {
            key_prefix
        } else if let Some(reason) = unavailable_insert {
            format!("{key_prefix} | {reason}")
        } else if let Some(reason) = unavailable_psql {
            format!("{key_prefix} | {reason}")
        } else {
            format!(
                "{key_prefix}; {}",
                crate::app::discovery::action_prerequisite(model, &action)
                    .unwrap_or_else(|| "not useful in this state".to_owned())
            )
        };
        let detail = match action {
            Action::PreparePsqlCommand => format!("Generate or insert commands | {detail}"),
            Action::EditPsqlArguments => {
                format!("Edit command pattern, state or interval | {detail}")
            }
            Action::RemovePsqlCommand => format!("Delete a command from the editor | {detail}"),
            Action::RemoveSavedQuery => format!("Delete saved query from the library | {detail}"),
            _ => detail,
        };
        entries.push(PaletteEntry {
            label: label.to_owned(),
            detail,
            group: crate::app::discovery::palette_group(&action),
            command: if let Some(reason) = unavailable_insert {
                PaletteCommand::UnavailableInsertTemplate(reason.to_owned())
            } else if let Some(reason) = unavailable_psql {
                PaletteCommand::UnavailablePsqlEdit { action, reason }
            } else {
                PaletteCommand::Run(action)
            },
        });
    }

    // Chords are commands too. Someone who cannot remember the second key should
    // still be able to reach the thing by typing its name. Unavailable chord
    // actions remain visible with an explicit prerequisite rather than a
    // selectable row that appears to do nothing.
    for chord in &snapshot.chords {
        if matches!(
            chord.action,
            Action::Complete | Action::EditPsqlArguments | Action::RemovePsqlCommand
        ) || (chord.action == Action::ObjectInsertTemplate && insert_refusal.is_some())
            || entries
                .iter()
                .any(|entry| entry.command == PaletteCommand::Run(chord.action.clone()))
        {
            continue;
        }
        let key = snapshot.prefix.as_ref().map_or_else(
            || "Command palette".to_owned(),
            |prefix| format!("{prefix} {}", chord_key_label(chord.key)),
        );
        let detail = if crate::app::discovery::action_is_available(model, &chord.action) {
            key
        } else {
            format!(
                "{key}; {}",
                crate::app::discovery::action_prerequisite(model, &chord.action)
                    .unwrap_or_else(|| "not useful in this state".to_owned())
            )
        };
        let label =
            if chord.action == Action::OpenConnectionPicker && !model.can_choose_connection() {
                "Add a profile in config.toml".to_owned()
            } else {
                chord.description.clone()
            };
        entries.push(PaletteEntry {
            label,
            detail,
            group: crate::app::discovery::palette_group(&chord.action),
            command: PaletteCommand::Run(chord.action.clone()),
        });
    }

    // Objects already in the tree, so the palette costs no round trip.
    for row in model.tree.rows() {
        if let crate::app::tree::RowKind::Object { kind, .. } = row.row_kind
            && let Some(node) = model.tree.node(&row.path)
            && let Some(sql) = node.qualified_sql()
        {
            entries.push(PaletteEntry {
                label: row.label.clone(),
                detail: format!("{} {}", kind.singular(), sql),
                group: "Objects",
                command: PaletteCommand::Insert(sql),
            });
        }
    }
    entries
}

/// Opens the interactive Studio Preference Tuner overlay.
pub(crate) fn open_setup_overlay(model: &mut Model, first_run: bool) -> Vec<Effect> {
    use crate::app::setup::{FontInstallStatus, SetupSnapshot, SetupState};
    model.palette = None;
    model.help_open = false;
    model.prefix_pending = false;
    model.completion.menu = None;
    let config_path = model
        .config_path
        .clone()
        .unwrap_or_else(|| crate::config::Paths::resolve().config_file);
    let snapshot = SetupSnapshot {
        glyph_mode: model.active_glyph_mode,
        glyphs: model.presentation.glyphs,
        theme_selection: model.active_theme_selection,
        theme: model.presentation.theme.clone(),
        density: model.presentation.density,
        mouse: model.mouse_enabled,
        reduced_motion: model.presentation.reduced_motion,
    };
    let mut setup = SetupState::new(
        first_run,
        config_path,
        model.unicode_capable,
        model.theme_catalog.has_custom(),
        model.detected_symbols_font.clone(),
        snapshot,
    );
    if model.setup_font_installing {
        setup.font_install = FontInstallStatus::Installing;
    }
    model.setup = Some(setup);
    Vec::new()
}

fn apply_glyph_tier_live(model: &mut Model) {
    let Some(setup) = &model.setup else {
        return;
    };
    let tier = model
        .glyph_override
        .unwrap_or_else(|| setup.resolved_glyph_tier());
    model.presentation.glyphs = crate::ui::Glyphs::new(tier);
}

fn apply_theme_selection_live(model: &mut Model) {
    let Some(selection) = model.setup.as_ref().map(|setup| setup.theme) else {
        return;
    };
    if let Some(theme) = model
        .theme_catalog
        .theme_for_selection(selection, &model.presentation.theme)
        && model.presentation.theme != theme
    {
        let outgoing = std::mem::replace(&mut model.presentation.theme, theme);
        if model.allows_motion() {
            model.motion.begin_theme_curtain(outgoing);
        }
    }
}

fn preview_setup_row(model: &mut Model, step: crate::app::setup::SetupStep, row: usize) {
    use crate::app::setup::SetupStep;
    use crate::config::GlyphMode;

    match step {
        SetupStep::Icons => {
            let Some(setup) = &mut model.setup else {
                return;
            };
            setup.glyph_mode = match row {
                0 => GlyphMode::NerdFont,
                1 if setup.glyph_mode == GlyphMode::Unicode => GlyphMode::Unicode,
                1 => GlyphMode::Auto,
                2 => GlyphMode::Ascii,
                _ => return,
            };
            apply_glyph_tier_live(model);
        }
        SetupStep::Theme => {
            if let Some(setup) = &mut model.setup
                && let Some(selection) = setup.theme_options().get(row).copied()
            {
                setup.theme = selection;
                apply_theme_selection_live(model);
            }
        }
        SetupStep::Ergonomics | SetupStep::Review => {}
    }
}

fn toggle_ergonomics_row(model: &mut Model, row: usize) -> Vec<Effect> {
    let Some(setup) = &mut model.setup else {
        return Vec::new();
    };
    match row {
        0 => {
            setup.density = match setup.density {
                crate::config::Density::Comfortable => crate::config::Density::Compact,
                crate::config::Density::Compact => crate::config::Density::Comfortable,
            };
            model.presentation.density = setup.density;
            Vec::new()
        }
        1 => {
            setup.mouse = !setup.mouse;
            model.mouse_enabled = setup.mouse;
            vec![Effect::SetMouseCapture(setup.mouse)]
        }
        2 => {
            setup.reduced_motion = !setup.reduced_motion;
            model.presentation.reduced_motion = setup.reduced_motion;
            model.reduced_motion = setup.reduced_motion;
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn start_font_install(model: &mut Model) -> Vec<Effect> {
    let Some(setup) = &mut model.setup else {
        return Vec::new();
    };
    if model.setup_font_installing {
        return Vec::new();
    }
    model.setup_font_installing = true;
    setup.font_install = crate::app::setup::FontInstallStatus::Installing;
    vec![Effect::InstallNerdFontSymbols]
}

fn save_setup(model: &mut Model) -> Vec<Effect> {
    let Some(setup) = &mut model.setup else {
        return Vec::new();
    };
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    if setup.saving || !crate::ui::widgets::setup::review_can_save(setup, &model.presentation, area)
    {
        return Vec::new();
    }
    setup.saving = true;
    setup.save_error = None;
    let patch = setup.patch();
    vec![Effect::SavePreferences {
        patch,
        skipped: false,
    }]
}

fn skip_setup(model: &mut Model) -> Vec<Effect> {
    let Some(setup) = model.setup.as_mut() else {
        return Vec::new();
    };
    if setup.first_run {
        let defaults = crate::app::setup::UiPreferencesPatch::defaults();
        let path = setup.config_path.clone();
        setup.glyph_mode = defaults.glyphs;
        setup.theme = defaults.theme;
        setup.density = defaults.density;
        setup.mouse = defaults.mouse;
        setup.reduced_motion = defaults.reduced_motion;
        setup.saving = true;
        setup.phase = crate::app::setup::SetupPhase::SkippedSaved { path, error: None };

        apply_glyph_tier_live(model);
        model.presentation.density = defaults.density;
        model.presentation.reduced_motion = defaults.reduced_motion;
        model.reduced_motion = defaults.reduced_motion;
        model.mouse_enabled = defaults.mouse;
        apply_theme_selection_live(model);
        vec![
            Effect::SetMouseCapture(defaults.mouse),
            Effect::SavePreferences {
                patch: defaults,
                skipped: true,
            },
        ]
    } else {
        let snapshot = setup.snapshot.clone();
        let mouse_changed = model.mouse_enabled != snapshot.mouse;
        model.presentation.glyphs = snapshot.glyphs;
        model.presentation.theme = snapshot.theme;
        model.presentation.density = snapshot.density;
        model.presentation.reduced_motion = snapshot.reduced_motion;
        model.reduced_motion = snapshot.reduced_motion;
        model.mouse_enabled = snapshot.mouse;
        model.setup = None;
        if mouse_changed {
            vec![Effect::SetMouseCapture(snapshot.mouse)]
        } else {
            Vec::new()
        }
    }
}

fn handle_setup_action(model: &mut Model, action: Action) -> Vec<Effect> {
    use crate::app::setup::{SetupPhase, SetupStep};
    use crate::ui::layout::{LayoutMode, layout_mode};
    use ratatui::layout::Rect;

    if action == Action::Quit {
        return quit(model);
    }

    let Some(setup) = &model.setup else {
        return Vec::new();
    };
    if setup.saving
        || layout_mode(Rect::new(0, 0, model.size.0, model.size.1)) == LayoutMode::TooSmall
    {
        return Vec::new();
    }

    match setup.phase.clone() {
        SetupPhase::SkippedSaved { path, error } => match action {
            Action::Activate | Action::Dismiss | Action::Insert(' ') => {
                model.setup = None;
                let notice = if let Some(err) = error {
                    format!(
                        "Using defaults (could not save {}: {err}) - choose Tune preferences in the command palette to try again.",
                        path.display()
                    )
                } else {
                    format!(
                        "Defaults saved to {} - choose Tune preferences in the command palette or run `ignatius setup`.",
                        path.display()
                    )
                };
                model.buffer_notice = Some(notice);
                Vec::new()
            }
            Action::Insert('r' | 'R') => open_setup_overlay(model, !model.config_has_file),
            _ => Vec::new(),
        },
        SetupPhase::Tuning { step, row } => match action {
            Action::Dismiss => skip_setup(model),
            Action::SaveQuery => {
                if step == SetupStep::Review {
                    save_setup(model)
                } else {
                    if let Some(setup) = &mut model.setup {
                        setup.go_to_step(SetupStep::Review);
                    }
                    Vec::new()
                }
            }
            Action::Insert('1') => {
                if let Some(setup) = &mut model.setup {
                    setup.go_to_step(SetupStep::Icons);
                }
                Vec::new()
            }
            Action::Insert('2') => {
                if let Some(setup) = &mut model.setup {
                    setup.go_to_step(SetupStep::Theme);
                }
                Vec::new()
            }
            Action::Insert('3') => {
                if let Some(setup) = &mut model.setup {
                    setup.go_to_step(SetupStep::Ergonomics);
                }
                Vec::new()
            }
            Action::Insert('4') => {
                if let Some(setup) = &mut model.setup {
                    setup.go_to_step(SetupStep::Review);
                }
                Vec::new()
            }
            Action::FocusNext => {
                if let Some(setup) = &mut model.setup {
                    let next = match step {
                        SetupStep::Icons => SetupStep::Theme,
                        SetupStep::Theme => SetupStep::Ergonomics,
                        SetupStep::Ergonomics => SetupStep::Review,
                        SetupStep::Review => SetupStep::Icons,
                    };
                    setup.go_to_step(next);
                }
                Vec::new()
            }
            Action::Move(Direction::Up) | Action::Insert('k' | 'K') => {
                let next_row = row.saturating_sub(1);
                if let Some(setup) = &mut model.setup {
                    setup.phase = SetupPhase::Tuning {
                        step,
                        row: next_row,
                    };
                }
                preview_setup_row(model, step, next_row);
                Vec::new()
            }
            Action::Move(Direction::Down) | Action::Insert('j' | 'J') => {
                let max_row = model
                    .setup
                    .as_ref()
                    .map_or(0, |s| s.row_count(step).saturating_sub(1));
                let next_row = (row + 1).min(max_row);
                if let Some(setup) = &mut model.setup {
                    setup.phase = SetupPhase::Tuning {
                        step,
                        row: next_row,
                    };
                }
                preview_setup_row(model, step, next_row);
                Vec::new()
            }
            Action::Insert('i' | 'I') if step == SetupStep::Icons => start_font_install(model),
            Action::Move(Direction::Left | Direction::Right) | Action::Insert(' ' | 'h' | 'l')
                if step == SetupStep::Ergonomics =>
            {
                toggle_ergonomics_row(model, row)
            }
            Action::Insert(' ') => match step {
                SetupStep::Icons if row == 3 => start_font_install(model),
                SetupStep::Icons | SetupStep::Theme => {
                    preview_setup_row(model, step, row);
                    Vec::new()
                }
                SetupStep::Review => {
                    if row == 0 {
                        save_setup(model)
                    } else {
                        skip_setup(model)
                    }
                }
                SetupStep::Ergonomics => Vec::new(),
            },
            Action::Move(Direction::Left) | Action::Insert('h') => {
                if let Some(setup) = &mut model.setup {
                    setup.go_to_step(step.prev());
                }
                Vec::new()
            }
            Action::Move(Direction::Right) | Action::Insert('l') => {
                if let Some(setup) = &mut model.setup {
                    setup.go_to_step(step.next());
                }
                Vec::new()
            }
            Action::Activate => match step {
                SetupStep::Icons if row == 3 => start_font_install(model),
                SetupStep::Icons | SetupStep::Theme => {
                    preview_setup_row(model, step, row);
                    if let Some(setup) = &mut model.setup {
                        setup.go_to_step(step.next());
                    }
                    Vec::new()
                }
                SetupStep::Ergonomics => {
                    if let Some(setup) = &mut model.setup {
                        setup.go_to_step(SetupStep::Review);
                    }
                    Vec::new()
                }
                SetupStep::Review => {
                    if row == 0 {
                        save_setup(model)
                    } else {
                        skip_setup(model)
                    }
                }
            },
            _ => Vec::new(),
        },
    }
}

fn handle_setup_mouse(
    model: &mut Model,
    kind: crate::app::message::MouseKind,
    column: u16,
    row: u16,
    area: ratatui::layout::Rect,
) -> Vec<Effect> {
    use crate::app::message::{MouseButton, MouseKind};
    use crate::app::setup::{SetupPhase, SetupStep};
    use crate::ui::widgets::setup::{SetupHit, can_scroll, hit_test};

    let Some(setup) = &model.setup else {
        return Vec::new();
    };
    match kind {
        MouseKind::Down(MouseButton::Left) => {
            let hit = hit_test(setup, &model.presentation, area, column, row);
            match hit {
                SetupHit::StepTab(step) => {
                    if let Some(setup) = &mut model.setup {
                        setup.go_to_step(step);
                    }
                    Vec::new()
                }
                SetupHit::OptionRow(idx) => {
                    let step = match &model.setup {
                        Some(s) => match s.phase {
                            SetupPhase::Tuning { step, .. } => step,
                            SetupPhase::SkippedSaved { .. } => return Vec::new(),
                        },
                        None => return Vec::new(),
                    };
                    if let Some(setup) = &mut model.setup {
                        setup.phase = SetupPhase::Tuning { step, row: idx };
                    }
                    match step {
                        SetupStep::Icons if idx == 3 => start_font_install(model),
                        SetupStep::Icons | SetupStep::Theme => {
                            preview_setup_row(model, step, idx);
                            Vec::new()
                        }
                        SetupStep::Ergonomics => toggle_ergonomics_row(model, idx),
                        SetupStep::Review => {
                            if idx == 0 {
                                save_setup(model)
                            } else {
                                skip_setup(model)
                            }
                        }
                    }
                }
                SetupHit::DoneSkipped => handle_setup_action(model, Action::Dismiss),
                SetupHit::ReopenTuner => handle_setup_action(model, Action::Insert('r')),
                SetupHit::Consume => Vec::new(),
            }
        }
        MouseKind::ScrollUp | MouseKind::ScrollDown
            if can_scroll(setup, &model.presentation, area, column, row) =>
        {
            let direction = if kind == MouseKind::ScrollUp {
                Direction::Up
            } else {
                Direction::Down
            };
            handle_setup_action(model, Action::Move(direction))
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests;

fn tx_precondition_notice(model: &Model, action: &Action) -> Option<String> {
    use crate::query::result::TransactionState;
    if !model.connection.is_usable() {
        return Some("Connect to PostgreSQL before changing transaction state.".to_owned());
    }
    if model.is_tx_or_query_busy() {
        return Some(
            "Wait for the active operation to finish before changing transaction state.".to_owned(),
        );
    }
    match action {
        Action::BeginTransaction if model.transaction != TransactionState::Autocommit => {
            Some(if model.transaction == TransactionState::Failed {
                "Transaction failed; run ROLLBACK or Rollback to savepoint first.".to_owned()
            } else {
                "Already inside an active transaction.".to_owned()
            })
        }
        Action::CommitTransaction if model.transaction != TransactionState::Open => {
            Some(if model.transaction == TransactionState::Failed {
                "Transaction failed; run ROLLBACK or Rollback to savepoint instead.".to_owned()
            } else {
                "No open transaction to commit.".to_owned()
            })
        }
        Action::RollbackTransaction
            if !matches!(
                model.transaction,
                TransactionState::Open | TransactionState::Failed
            ) =>
        {
            Some("No active transaction to roll back.".to_owned())
        }
        Action::CreateSavepoint => {
            if model.transaction == TransactionState::Failed {
                Some("Transaction failed; run ROLLBACK or Rollback to savepoint first.".to_owned())
            } else if model.transaction != TransactionState::Open {
                Some("Start a transaction with BEGIN before creating a savepoint.".to_owned())
            } else if model.savepoints.len() >= crate::query::tx::MAX_SAVEPOINTS {
                Some(format!(
                    "Savepoint stack is full ({} maximum).",
                    crate::query::tx::MAX_SAVEPOINTS
                ))
            } else {
                None
            }
        }
        Action::RollbackToSavepoint
            if !matches!(
                model.transaction,
                TransactionState::Open | TransactionState::Failed
            ) =>
        {
            Some("Start a transaction with BEGIN before rolling back to a savepoint.".to_owned())
        }
        Action::ReleaseSavepoint if model.transaction != TransactionState::Open => {
            Some(if model.transaction == TransactionState::Failed {
                "Transaction failed; run ROLLBACK or Rollback to savepoint first.".to_owned()
            } else {
                "Start a transaction with BEGIN before releasing a savepoint.".to_owned()
            })
        }
        _ => None,
    }
}

fn begin_tx_action(model: &mut Model, action: Action) -> Vec<Effect> {
    if let Some(notice) = tx_precondition_notice(model, &action) {
        model.buffer_notice = Some(notice);
        return Vec::new();
    }
    match action {
        Action::BeginTransaction => {
            dispatch_tx_control(model, crate::query::tx::TxOperation::Begin)
        }
        Action::BeginTransactionWithIsolation => {
            if let Some(reason) = session_setting_guard(model, "transaction isolation level") {
                model.buffer_notice = Some(reason);
                return Vec::new();
            }
            model.palette = Some(crate::app::palette::Palette::for_begin_with_isolation(
                model.session_isolation,
            ));
            Vec::new()
        }
        Action::CommitTransaction => {
            if model.environment().is_production() {
                model.review_scroll = 0;
                model.pending_tx_commit = true;
                model.pending_run = Some(crate::app::model::PendingRun {
                    sql: "COMMIT".to_owned(),
                    impact: crate::query::Impact::Write,
                    typed: String::new(),
                    required: String::new(),
                    source: None,
                });
                return Vec::new();
            }
            dispatch_tx_control(model, crate::query::tx::TxOperation::Commit)
        }
        Action::RollbackTransaction => {
            dispatch_tx_control(model, crate::query::tx::TxOperation::Rollback)
        }
        Action::CreateSavepoint => {
            model.name_prompt = Some(crate::app::model::NamePrompt::for_create_savepoint(
                model.savepoints.len(),
            ));
            Vec::new()
        }
        Action::RollbackToSavepoint => {
            model.name_prompt = Some(crate::app::model::NamePrompt::for_rollback_to_savepoint(
                model.savepoints.last().map(String::as_str),
                model.savepoints.len(),
            ));
            Vec::new()
        }
        Action::ReleaseSavepoint => {
            model.name_prompt = Some(crate::app::model::NamePrompt::for_release_savepoint(
                model.savepoints.last().map(String::as_str),
                model.savepoints.len(),
            ));
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn submit_savepoint_prompt(
    model: &mut Model,
    purpose: crate::app::model::NamePurpose,
    raw_name: &str,
) -> Vec<Effect> {
    let action = match purpose {
        crate::app::model::NamePurpose::CreateSavepoint => Action::CreateSavepoint,
        crate::app::model::NamePurpose::RollbackToSavepoint => Action::RollbackToSavepoint,
        crate::app::model::NamePurpose::ReleaseSavepoint => Action::ReleaseSavepoint,
        _ => return Vec::new(),
    };
    if let Some(notice) = tx_precondition_notice(model, &action) {
        model.buffer_notice = Some(notice);
        return Vec::new();
    }
    let valid_name = match crate::query::tx::validate_savepoint_name(raw_name) {
        Ok(valid) => valid,
        Err(reason) => {
            model.buffer_notice = Some(reason.to_owned());
            return Vec::new();
        }
    };
    let op = match purpose {
        crate::app::model::NamePurpose::CreateSavepoint => {
            crate::query::tx::TxOperation::CreateSavepoint(valid_name)
        }
        crate::app::model::NamePurpose::RollbackToSavepoint => {
            crate::query::tx::TxOperation::RollbackToSavepoint(valid_name)
        }
        crate::app::model::NamePurpose::ReleaseSavepoint => {
            crate::query::tx::TxOperation::ReleaseSavepoint(valid_name)
        }
        _ => return Vec::new(),
    };
    dispatch_tx_control(model, op)
}

fn dispatch_tx_control(model: &mut Model, operation: crate::query::tx::TxOperation) -> Vec<Effect> {
    if !model.connection.is_usable() || model.is_tx_or_query_busy() {
        return Vec::new();
    }
    model.tx_control_in_flight = Some(operation.clone());
    vec![Effect::ExecuteTransactionControl {
        generation: model.connection_generation,
        operation,
    }]
}

fn finish_tx_control(
    model: &mut Model,
    generation: u64,
    operation: crate::query::tx::TxOperation,
    transaction: crate::query::result::TransactionState,
    isolation: Option<crate::query::tx::IsolationLevel>,
    error: Option<Box<crate::diagnostics::Diagnostic>>,
) -> Vec<Effect> {
    use crate::query::result::TransactionState;
    use crate::query::tx::TxOperation;

    if model.connection_generation != generation {
        return Vec::new();
    }
    model.tx_control_in_flight = None;
    model.transaction = transaction;
    model.tree.note_possible_change();

    if let Some(diag) = error {
        if diag.kind == crate::diagnostics::DiagnosticKind::Connection {
            connection_lost_cleanup(model);
        } else if matches!(
            model.transaction,
            TransactionState::Autocommit | TransactionState::Unknown
        ) {
            model.savepoints.clear();
            model.active_tx_isolation = None;
        }
        model.error = Some(*diag);
        model.error_expanded = false;
        clear_error_location(model);
        return Vec::new();
    }

    model.error = None;
    clear_error_location(model);
    if matches!(
        model.transaction,
        TransactionState::Autocommit | TransactionState::Unknown
    ) {
        model.savepoints.clear();
        model.active_tx_isolation = None;
    } else {
        match &operation {
            TxOperation::Begin => {
                model.active_tx_isolation = isolation;
            }
            TxOperation::BeginWithIsolation(level) => {
                model.active_tx_isolation = Some(isolation.unwrap_or(*level));
            }
            TxOperation::Commit | TxOperation::Rollback => {
                model.savepoints.clear();
                model.active_tx_isolation = None;
            }
            TxOperation::CreateSavepoint(name) => {
                if model.savepoints.len() < crate::query::tx::MAX_SAVEPOINTS {
                    model.savepoints.push(name.clone());
                }
            }
            TxOperation::RollbackToSavepoint(name) => {
                if let Some(idx) = model.savepoints.iter().rposition(|sp| sp == name) {
                    model.savepoints.truncate(idx + 1);
                }
            }
            TxOperation::ReleaseSavepoint(name) => {
                if let Some(idx) = model.savepoints.iter().rposition(|sp| sp == name) {
                    model.savepoints.truncate(idx);
                }
            }
        }
    }

    let notice = match operation {
        TxOperation::Begin => "Transaction started.".to_owned(),
        TxOperation::BeginWithIsolation(level) => format!(
            "Transaction started ({}).",
            model.active_tx_isolation.unwrap_or(level).label()
        ),
        TxOperation::Commit => "Transaction committed.".to_owned(),
        TxOperation::Rollback => "Transaction rolled back.".to_owned(),
        TxOperation::CreateSavepoint(name) => format!(
            "Savepoint \"{}\" created ({} active).",
            crate::query::value::sanitize_for_display(&name),
            model.savepoints.len()
        ),
        TxOperation::RollbackToSavepoint(name) => format!(
            "Rolled back to savepoint \"{}\".",
            crate::query::value::sanitize_for_display(&name)
        ),
        TxOperation::ReleaseSavepoint(name) => format!(
            "Savepoint \"{}\" released.",
            crate::query::value::sanitize_for_display(&name)
        ),
    };
    model.buffer_notice = Some(notice);
    Vec::new()
}

/// Every screen that waits for an answer says why it may never come.
fn stop_waiting(model: &mut Model, reason: &str) {
    macro_rules! say {
        ($told_in:ident: $($screen:ident),+ $(,)?) => {
            $(if let Some(screen) = model.$screen.as_mut().filter(|it| it.loading) {
                screen.loading = false;
                screen.$told_in = Some(reason.to_owned());
            })+
        };
    }
    if let Some(browser) = model.data_browser.as_mut().filter(|it| it.loading)
        && let Some(loaded) = &browser.loaded_request
    {
        // The rows on screen are still those of the last page that loaded.
        browser.request = loaded.clone();
    }
    if let Some(open) = model.definition.as_mut().filter(|it| it.pending.is_some()) {
        open.pending = None;
        open.error = Some(reason.to_owned());
    }
    if model.pending_dependencies.take().is_some() {
        // As when the lookup fails: the waiting palette would hide the message.
        model.palette = None;
    }
    say!(error: schema_diagram, server_activity, security_audit, schema_diff);
    say!(
        status_message: query_performance, index_advisor, wal_observability, connection_pool,
        data_masking, data_sync, synthetic_seed, logical_replication, cluster_config,
        data_browser, plan_diff, schema_snapshot,
    );
}

/// A fault in the client itself: a background task ended without its answer.
fn worker_stopped(place: String, rolled_back: bool) -> crate::diagnostics::Diagnostic {
    crate::diagnostics::Diagnostic::new(
        crate::diagnostics::DiagnosticKind::Internal,
        if rolled_back {
            "a background task stopped, so the connection was closed and the open transaction rolled back"
        } else {
            "a background task of the client stopped, so the outcome of what it did is unknown"
        },
        "working in the background",
    )
    .likely_cause("a fault in the client; the text in your editor is not affected")
    .next_action(
        "check the data before running it again, then connect again, or save your text and restart the client",
    )
    .technical("Place", place)
}

fn apply_session_setting_error(model: &mut Model, diagnostic: crate::diagnostics::Diagnostic) {
    if diagnostic.kind == crate::diagnostics::DiagnosticKind::Connection
        && let ConnectionState::Connected(info) = &model.connection
    {
        model.connection = ConnectionState::Lost { info: info.clone() };
    } else if model.transaction == crate::query::result::TransactionState::Open
        && diagnostic.kind == crate::diagnostics::DiagnosticKind::Query
    {
        model.transaction = crate::query::result::TransactionState::Failed;
    }
    model.error = Some(diagnostic);
    model.error_expanded = false;
}

/// Why a session setting cannot be changed now, or `None` when it can.
///
/// PostgreSQL reverts a `SET` or `RESET` made inside a transaction on
/// `ROLLBACK` and on `ROLLBACK TO SAVEPOINT`, so every session control needs a
/// confirmed autocommit state: the value it reports back must stay true.
fn session_setting_guard(model: &Model, subject: &str) -> Option<String> {
    use crate::query::result::TransactionState;

    if !model.connection.is_usable() {
        return Some(format!("Connect to PostgreSQL before updating {subject}."));
    }
    if model.is_tx_or_query_busy() {
        return Some(format!(
            "Wait for the active operation to finish before updating {subject}."
        ));
    }
    match model.transaction {
        TransactionState::Autocommit => None,
        TransactionState::Open => Some(format!(
            "End the active transaction (COMMIT or ROLLBACK) before updating {subject}."
        )),
        TransactionState::Failed => Some(format!(
            "Run ROLLBACK in the failed transaction before updating {subject}."
        )),
        TransactionState::Unknown => Some(format!(
            "The transaction state is not confirmed yet. Run any statement, for example SELECT 1;, before updating {subject}."
        )),
    }
}

fn begin_set_session_timeout(
    model: &mut Model,
    kind: crate::connection::SessionTimeoutKind,
) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, kind.setting_name()) {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    let current = model.connection.info().and_then(|info| match kind {
        crate::connection::SessionTimeoutKind::Statement => info.statement_timeout,
        crate::connection::SessionTimeoutKind::Lock => info.lock_timeout,
        crate::connection::SessionTimeoutKind::IdleInTransaction => {
            info.idle_in_transaction_session_timeout
        }
    });
    model.name_prompt = Some(crate::app::model::NamePrompt::for_session_timeout(
        kind, current,
    ));
    Vec::new()
}

fn begin_toggle_read_only(model: &mut Model) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "session read-only mode") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    let currently_read_only = model.connection.info().is_some_and(|info| info.read_only);
    let next_read_only = !currently_read_only;
    if !next_read_only && model.environment().is_production() {
        model.review_scroll = 0;
        model.pending_read_only_disable = true;
        model.pending_run = Some(crate::app::model::PendingRun {
            sql: crate::connection::format_set_read_only_sql(false).to_owned(),
            impact: crate::query::Impact::Write,
            typed: String::new(),
            required: String::new(),
            source: None,
        });
        return Vec::new();
    }
    vec![Effect::SetSessionReadOnly {
        generation: model.connection_generation,
        read_only: next_read_only,
    }]
}

fn begin_set_session_isolation(model: &mut Model) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "session isolation level") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    model.palette = Some(crate::app::palette::Palette::for_session_isolation(
        model.session_isolation,
    ));
    Vec::new()
}

fn dispatch_set_session_isolation(
    model: &mut Model,
    level: crate::query::tx::IsolationLevel,
) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "session isolation level") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    model.session_isolation_in_flight = true;
    vec![Effect::SetSessionIsolation {
        generation: model.connection_generation,
        level,
    }]
}

fn dispatch_begin_with_isolation(
    model: &mut Model,
    level: crate::query::tx::IsolationLevel,
) -> Vec<Effect> {
    if let Some(notice) = tx_precondition_notice(model, &Action::BeginTransaction) {
        model.buffer_notice = Some(notice);
        return Vec::new();
    }
    dispatch_tx_control(
        model,
        crate::query::tx::TxOperation::BeginWithIsolation(level),
    )
}

fn begin_set_session_timezone(model: &mut Model) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "session TimeZone") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    model.name_prompt = Some(crate::app::model::NamePrompt::for_session_timezone(
        model.session_timezone.as_deref(),
    ));
    Vec::new()
}

fn begin_set_application_name(model: &mut Model) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "session application_name") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    model.name_prompt = Some(crate::app::model::NamePrompt::for_application_name(
        model.session_application_name.as_deref(),
    ));
    Vec::new()
}

fn begin_set_session_role(model: &mut Model) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "session ROLE") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    model.name_prompt = Some(crate::app::model::NamePrompt::for_session_role(
        model.session_role.as_deref(),
    ));
    Vec::new()
}

fn begin_set_work_mem(model: &mut Model) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, "session work_mem") {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    model.name_prompt = Some(crate::app::model::NamePrompt::for_work_mem(
        model.session_work_mem.as_deref(),
    ));
    Vec::new()
}

fn begin_set_planner_guc(
    model: &mut Model,
    kind: crate::connection::SessionPlannerGuc,
) -> Vec<Effect> {
    if let Some(reason) = session_setting_guard(model, &format!("session {}", kind.guc_name())) {
        model.buffer_notice = Some(reason);
        return Vec::new();
    }
    let current = match kind {
        crate::connection::SessionPlannerGuc::Jit => model.session_jit.as_deref(),
        crate::connection::SessionPlannerGuc::EnableSeqscan => {
            model.session_enable_seqscan.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableIndexscan => {
            model.session_enable_indexscan.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableIndexonlyscan => {
            model.session_enable_indexonlyscan.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableBitmapscan => {
            model.session_enable_bitmapscan.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableSort => model.session_enable_sort.as_deref(),
        crate::connection::SessionPlannerGuc::EnableHashagg => {
            model.session_enable_hashagg.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableHashjoin => {
            model.session_enable_hashjoin.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableNestloop => {
            model.session_enable_nestloop.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableMergejoin => {
            model.session_enable_mergejoin.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableMaterial => {
            model.session_enable_material.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableMemoize => {
            model.session_enable_memoize.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableIncrementalSort => {
            model.session_enable_incremental_sort.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableGathermerge => {
            model.session_enable_gathermerge.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableParallelHash => {
            model.session_enable_parallel_hash.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnablePartitionPruning => {
            model.session_enable_partition_pruning.as_deref()
        }
        crate::connection::SessionPlannerGuc::ParallelWorkers => {
            model.session_parallel_workers.as_deref()
        }
        crate::connection::SessionPlannerGuc::JoinCollapseLimit => {
            model.session_join_collapse_limit.as_deref()
        }
        crate::connection::SessionPlannerGuc::FromCollapseLimit => {
            model.session_from_collapse_limit.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableParallelAppend => {
            model.session_enable_parallel_append.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnablePartitionwiseJoin => {
            model.session_enable_partitionwise_join.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnablePartitionwiseAggregate => {
            model.session_enable_partitionwise_aggregate.as_deref()
        }
        crate::connection::SessionPlannerGuc::GeqoThreshold => {
            model.session_geqo_threshold.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableTidscan => {
            model.session_enable_tidscan.as_deref()
        }
        crate::connection::SessionPlannerGuc::EnableAsyncAppend => {
            model.session_enable_async_append.as_deref()
        }
        crate::connection::SessionPlannerGuc::Geqo => model.session_geqo.as_deref(),
        crate::connection::SessionPlannerGuc::DefaultStatisticsTarget => {
            model.session_default_statistics_target.as_deref()
        }
        crate::connection::SessionPlannerGuc::SeqPageCost => model.session_seq_page_cost.as_deref(),
        crate::connection::SessionPlannerGuc::RandomPageCost => {
            model.session_random_page_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::MaintenanceWorkMem => {
            model.session_maintenance_work_mem.as_deref()
        }
        crate::connection::SessionPlannerGuc::EffectiveCacheSize => {
            model.session_effective_cache_size.as_deref()
        }
        crate::connection::SessionPlannerGuc::PlanCacheMode => {
            model.session_plan_cache_mode.as_deref()
        }
        crate::connection::SessionPlannerGuc::ConstraintExclusion => {
            model.session_constraint_exclusion.as_deref()
        }
        crate::connection::SessionPlannerGuc::ParallelLeaderParticipation => {
            model.session_parallel_leader_participation.as_deref()
        }
        crate::connection::SessionPlannerGuc::HashMemMultiplier => {
            model.session_hash_mem_multiplier.as_deref()
        }
        crate::connection::SessionPlannerGuc::CpuTupleCost => {
            model.session_cpu_tuple_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::ParallelSetupCost => {
            model.session_parallel_setup_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::ParallelTupleCost => {
            model.session_parallel_tuple_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::JitAboveCost => {
            model.session_jit_above_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::CpuIndexTupleCost => {
            model.session_cpu_index_tuple_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::CpuOperatorCost => {
            model.session_cpu_operator_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::JitInlineAboveCost => {
            model.session_jit_inline_above_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::JitOptimizeAboveCost => {
            model.session_jit_optimize_above_cost.as_deref()
        }
        crate::connection::SessionPlannerGuc::MinParallelTableScanSize => {
            model.session_min_parallel_table_scan_size.as_deref()
        }
        crate::connection::SessionPlannerGuc::MinParallelIndexScanSize => {
            model.session_min_parallel_index_scan_size.as_deref()
        }
        crate::connection::SessionPlannerGuc::CursorTupleFraction => {
            model.session_cursor_tuple_fraction.as_deref()
        }
        crate::connection::SessionPlannerGuc::GeqoEffort => model.session_geqo_effort.as_deref(),
        crate::connection::SessionPlannerGuc::JitExpressions => {
            model.session_jit_expressions.as_deref()
        }
        crate::connection::SessionPlannerGuc::JitTupleDeforming => {
            model.session_jit_tuple_deforming.as_deref()
        }
        crate::connection::SessionPlannerGuc::GeqoSelectionBias => {
            model.session_geqo_selection_bias.as_deref()
        }
        crate::connection::SessionPlannerGuc::GeqoSeed => model.session_geqo_seed.as_deref(),
        crate::connection::SessionPlannerGuc::SynchronousCommit => {
            model.session_synchronous_commit.as_deref()
        }
        crate::connection::SessionPlannerGuc::ByteaOutput => model.session_bytea_output.as_deref(),
        crate::connection::SessionPlannerGuc::IntervalStyle => {
            model.session_intervalstyle.as_deref()
        }
        crate::connection::SessionPlannerGuc::ExtraFloatDigits => {
            model.session_extra_float_digits.as_deref()
        }
        crate::connection::SessionPlannerGuc::ClientMinMessages => {
            model.session_client_min_messages.as_deref()
        }
        crate::connection::SessionPlannerGuc::QuoteAllIdentifiers => {
            model.session_quote_all_identifiers.as_deref()
        }
        crate::connection::SessionPlannerGuc::CheckFunctionBodies => {
            model.session_check_function_bodies.as_deref()
        }
        crate::connection::SessionPlannerGuc::RowSecurity => model.session_row_security.as_deref(),
        crate::connection::SessionPlannerGuc::DateStyle => model.session_datestyle.as_deref(),
        crate::connection::SessionPlannerGuc::ParallelMaintenanceWorkers => {
            model.session_parallel_maintenance_workers.as_deref()
        }
        crate::connection::SessionPlannerGuc::EffectiveIoConcurrency => {
            model.session_effective_io_concurrency.as_deref()
        }
        crate::connection::SessionPlannerGuc::VacuumCostDelay => {
            model.session_vacuum_cost_delay.as_deref()
        }
    };
    model.name_prompt = Some(crate::app::model::NamePrompt::for_planner_guc(
        kind, current,
    ));
    Vec::new()
}
