//! The interactive runtime.
//!
//! This is the only place where the pure reducer meets real input, a real
//! terminal, and a real database. It owns three things and nothing else:
//!
//! - the terminal, through an RAII guard that restores it on every exit path
//! - a channel of messages, fed by the keyboard, by signals, and by async work
//! - an executor that turns [`Effect`] values into tasks
//!
//! Input is read on its own thread and database work runs on the async runtime,
//! so neither can block drawing. Nothing here decides application behaviour;
//! that all lives in [`crate::app::update()`].

use crate::ExitCode;
use crate::app::message::{CatalogueRefresh, ImportFailure};
use crate::app::model::RecoveryUnavailable;
use crate::app::{Effect, Message, Model, update};
use crate::cli::{ConnectionOptions, Presentation};
use crate::config::{Config, Paths};
use crate::connection::{ConnectionTarget, EnvSnapshot};
use crate::diagnostics::doctor::{Check, CheckStatus};
use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::postgres::session::{CatalogueDeferral, StatementCancellation};
use crate::postgres::{Session, session};
use crate::query::result::{Execution, JobId, NoticeCounts, NoticeReport, Reported};
use crate::recovery::{RECOVERY_DIR_NAME, RecoverySession, RecoveryStartup};
use crate::ui::keymap::Keymap;
use crate::ui::layout;
use crossterm::event::{self, Event};
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

mod namespace;

/// How often the input thread checks whether it should stop.
const INPUT_POLL: Duration = Duration::from_millis(100);

/// How long the object tree's connection must have lasted for a new one to follow it. A
/// server or proxy that ends it each time would otherwise get a new one each time.
const METADATA_REOPEN_AFTER: Duration = Duration::from_secs(60);

/// How often the interface redraws while something is happening.
///
/// Animation ticks pause while idle. Notice accounting has its own bounded
/// polling interval below, independent of animation activity.
const TICK: Duration = Duration::from_millis(90);

type SessionSlot = Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>;

#[derive(Debug)]
struct InstalledSession {
    session: Arc<Session>,
    session_id: crate::app::model::NoticeSessionId,
    generation: u64,
    source: crate::app::model::NoticeSource,
    retired: std::sync::atomic::AtomicBool,
    /// Keeps the reads of the object tree in a queue while they share this connection, so
    /// that they give way to SQL and not to each other.
    catalogue_turn: tokio::sync::Mutex<()>,
}
impl std::ops::Deref for InstalledSession {
    type Target = Session;
    fn deref(&self) -> &Self::Target {
        &self.session
    }
}
struct SessionInstall {
    opened: Arc<InstalledSession>,
    acknowledged: tokio::sync::oneshot::Sender<bool>,
}

async fn request_session_install(
    tx: &mpsc::Sender<SessionInstall>,
    opened: Session,
    source: crate::app::model::NoticeSource,
    generation: u64,
) -> bool {
    let (acknowledged, result) = tokio::sync::oneshot::channel();
    let install = SessionInstall {
        opened: Arc::new(InstalledSession {
            session: Arc::new(opened),
            session_id: crate::app::model::NoticeSessionId::new(),
            generation,
            source,
            retired: std::sync::atomic::AtomicBool::new(false),
            catalogue_turn: tokio::sync::Mutex::default(),
        }),
        acknowledged,
    };
    if tx.send(install).await.is_err() {
        return false;
    }
    result.await.unwrap_or(false)
}

/// Nonblocking installation keeps a held metadata reader from freezing input.
fn try_session_install(
    install: SessionInstall,
    slot: &SessionSlot,
    model: &mut Model,
    generation: u64,
) -> Option<SessionInstall> {
    if model.should_quit
        || install.opened.generation != generation
        || model.connection_generation != generation
    {
        let _ = install.acknowledged.send(false);
        return None;
    }
    let Ok(mut held) = slot.try_write() else {
        return Some(install);
    };
    if let Some(old) = held.as_ref() {
        retire_notice_source(model, old);
        update(model, Message::NoticeRetirementFinished(old.generation));
    }
    let opened = Arc::clone(&install.opened);
    update(
        model,
        connection_message(
            opened.generation,
            Message::NoticeSourceInstalled {
                source: opened.source,
                session_id: opened.session_id.clone(),
            },
        ),
    );
    *held = Some(opened);
    let _ = install.acknowledged.send(true);
    None
}

/// This is called only at actual replacement/Quit/error retirement boundaries.
fn retire_notice_source(model: &mut Model, source: &InstalledSession) {
    if source
        .retired
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        return;
    }
    let generation = source.generation;
    if model.notice_state.retiring_generation != Some(generation) {
        update(model, Message::NoticeRetirementStarted(generation));
    }
    // Explicit retiring-source authority covers a physical install whose Model
    // event lagged, including a profile reducer that already advanced generation.
    update(
        model,
        Message::NoticeRetiringSourceInstalled {
            generation,
            source: source.source,
            session_id: source.session_id.clone(),
        },
    );
    update(
        model,
        Message::NoticeRetired {
            generation,
            source: source.source,
            session_id: source.session_id.clone(),
            counts: source.notice_retirement_counts(),
        },
    );
}

async fn retire_notice_sources(
    model: &mut Model,
    user: &SessionSlot,
    metadata: &SessionSlot,
) -> [Option<Arc<InstalledSession>>; 2] {
    let user = { user.read().await.clone() };
    let metadata = { metadata.read().await.clone() };
    if let Some(user) = user.as_ref() {
        retire_notice_source(model, user);
    }
    if let Some(metadata) = metadata.as_ref().filter(|metadata| {
        user.as_ref()
            .is_none_or(|user| !Arc::ptr_eq(user, metadata))
    }) {
        retire_notice_source(model, metadata);
    }
    [user, metadata]
}

fn same_notice_session(left: &InstalledSession, right: &InstalledSession) -> bool {
    left.session_id == right.session_id || Arc::ptr_eq(&left.session, &right.session)
}

/// Only the latest replaced attempt per route; weak identity does not retain a client.
struct RetiredNoticeAttempt {
    session: std::sync::Weak<Session>,
    session_id: crate::app::model::NoticeSessionId,
    generation: u64,
}
impl RetiredNoticeAttempt {
    fn capture(opened: &InstalledSession) -> Self {
        Self {
            session: Arc::downgrade(&opened.session),
            session_id: opened.session_id.clone(),
            generation: opened.generation,
        }
    }
    fn matches(&self, opened: &InstalledSession) -> bool {
        self.session_id == opened.session_id
            || std::sync::Weak::ptr_eq(&self.session, &Arc::downgrade(&opened.session))
    }
}

/// One bounded admission point; current deferred loss is handed off before drop.
fn admit_pending_install(
    pending: &mut [Option<SessionInstall>; 2],
    install: SessionInstall,
    model: &mut Model,
    installed: &[Option<Arc<InstalledSession>>; 2],
    remembered: &mut [Option<RetiredNoticeAttempt>; 2],
    generation: u64,
) {
    if model.should_quit
        || generation != model.connection_generation
        || install.opened.generation != generation
        || install
            .opened
            .retired
            .load(std::sync::atomic::Ordering::SeqCst)
        || pending
            .iter()
            .flatten()
            .any(|known| same_notice_session(&known.opened, &install.opened))
        || installed
            .iter()
            .flatten()
            .any(|known| same_notice_session(known, &install.opened))
        || remembered
            .iter()
            .flatten()
            .any(|known| known.generation == generation && known.matches(&install.opened))
    {
        let _ = install.acknowledged.send(false);
        return;
    }
    let index = install.opened.source.index();
    if let Some(replaced) = pending[index].take() {
        let opened = &replaced.opened;
        let still_owned = pending
            .iter()
            .flatten()
            .any(|known| same_notice_session(&known.opened, opened))
            || installed
                .iter()
                .flatten()
                .any(|known| same_notice_session(known, opened));
        if opened.generation == generation
            && !still_owned
            && !opened
                .retired
                .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            let counts = opened.notice_retirement_counts();
            remembered[index] = Some(RetiredNoticeAttempt::capture(opened));
            if counts.needs_report() {
                update(
                    model,
                    connection_message(
                        generation,
                        Message::NoticeAttemptReport {
                            source: opened.source,
                            attempt_id: opened.session_id.clone(),
                            // This projection supplies loss counts only, not an admitted-entry count.
                            summary: crate::app::model::NoticeSummary {
                                scope: crate::query::result::NoticeScope::Connection,
                                retained: None,
                                counts,
                            },
                        },
                    ),
                );
            }
        }
        let _ = replaced.acknowledged.send(false);
    }
    pending[index] = Some(install);
}

async fn retire_profile_notice_sources(
    model: &mut Model,
    user: &SessionSlot,
    metadata: &SessionSlot,
    receiver: &mut mpsc::Receiver<SessionInstall>,
    pending: &mut [Option<SessionInstall>; 2],
    remembered: &mut [Option<RetiredNoticeAttempt>; 2],
    generation: u64,
) {
    let installed = retire_notice_sources(model, user, metadata).await;
    let pending = std::mem::take(pending);
    let remembered = std::mem::take(remembered);
    retire_pending_installs_at_boundary(
        model, receiver, pending, installed, remembered, generation, false,
    );
}

/// Bounded retirement of locally held install requests; no database await.
fn retire_pending_installs_at_boundary(
    model: &mut Model,
    receiver: &mut mpsc::Receiver<SessionInstall>,
    pending: [Option<SessionInstall>; 2],
    installed: [Option<Arc<InstalledSession>>; 2],
    remembered: [Option<RetiredNoticeAttempt>; 2],
    generation: u64,
    close: bool,
) {
    if close {
        receiver.close();
    }
    update(
        model,
        Message::NoticeUninstalledRetirementStarted(generation),
    );
    // Installed2 plus remembered2 identities and only pending2/channel2. Weak
    // control blocks prevent address reuse without retaining database clients.
    let mut seen: [Option<RetiredNoticeAttempt>; 8] = std::array::from_fn(|_| None);
    for (index, source) in installed.into_iter().enumerate() {
        seen[index] = source.as_deref().map(RetiredNoticeAttempt::capture);
    }
    for (index, source) in remembered.into_iter().enumerate() {
        seen[index + 2] = source.filter(|source| source.generation == generation);
    }
    let mut retire = |install: SessionInstall| {
        let opened = install.opened;
        let duplicate = seen.iter().flatten().any(|known| known.matches(&opened));
        if opened.generation == generation
            && !duplicate
            && !opened
                .retired
                .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            if let Some(empty) = seen.iter_mut().find(|slot| slot.is_none()) {
                *empty = Some(RetiredNoticeAttempt::capture(&opened));
            }
            update(
                model,
                Message::NoticeUninstalledRetired {
                    generation,
                    session_id: opened.session_id.clone(),
                    counts: opened.notice_retirement_counts(),
                },
            );
        }
        let _ = install.acknowledged.send(false);
    };
    for install in pending.into_iter().flatten() {
        retire(install);
    }
    for _ in 0..2 {
        match receiver.try_recv() {
            Ok(install) => retire(install),
            Err(_) => break,
        }
    }
    update(
        model,
        Message::NoticeUninstalledRetirementFinished(generation),
    );
    update(model, Message::NoticeRetirementFinished(generation));
}

fn shutdown_pending_installs(
    model: &mut Model,
    receiver: &mut mpsc::Receiver<SessionInstall>,
    pending: [Option<SessionInstall>; 2],
    installed: [Option<Arc<InstalledSession>>; 2],
    remembered: [Option<RetiredNoticeAttempt>; 2],
) {
    let generation = model.connection_generation;
    retire_pending_installs_at_boundary(
        model, receiver, pending, installed, remembered, generation, true,
    );
}

async fn poll_notice_sources(
    model: &mut Model,
    user: &SessionSlot,
    metadata: &SessionSlot,
) -> bool {
    let user = { user.read().await.clone() };
    let metadata = { metadata.read().await.clone() };
    let mut changed = false;
    for (index, source) in [user.as_ref(), metadata.as_ref()]
        .into_iter()
        .enumerate()
        .filter_map(|(index, source)| source.map(|source| (index, source)))
    {
        if source.retired.load(std::sync::atomic::Ordering::SeqCst)
            || source.generation != model.connection_generation
        {
            continue;
        }
        if index == 1 && user.as_ref().is_some_and(|user| Arc::ptr_eq(user, source)) {
            continue;
        }
        let report = source.take_connection_notice_report();
        let checkpoint = source.notice_checkpoint();
        let prior = model.notice_state.sources[source.source.index()].as_ref();
        changed |= report.is_some()
            || prior.is_none_or(|prior| {
                prior.session_id != source.session_id || prior.checkpoint != checkpoint
            })
            || checkpoint.revision == u64::MAX;
        update(
            model,
            connection_message(
                source.generation,
                Message::NoticeSourceInstalled {
                    source: source.source,
                    session_id: source.session_id.clone(),
                },
            ),
        );
        update(
            model,
            connection_message(
                source.generation,
                Message::NoticeStatus {
                    source: source.source,
                    session_id: source.session_id.clone(),
                    checkpoint,
                    latest: report.as_ref().map(crate::app::model::NoticeSummary::from),
                },
            ),
        );
    }
    changed | note_lost_connection(model, user.as_deref())
}

/// Tells the model once that the connection it works on has ended, whoever used
/// it last, and says whether it did.
///
/// This is the one place that looks. An answer that is still on its way comes
/// first, because it knows more about what was lost.
fn note_lost_connection(model: &mut Model, user: Option<&InstalledSession>) -> bool {
    let lost = user.is_some_and(|opened| {
        opened.generation == model.connection_generation
            && !opened.retired.load(std::sync::atomic::Ordering::SeqCst)
            && opened.is_closed()
    }) && matches!(model.connection, crate::app::ConnectionState::Connected(_))
        && !model.holds_on_to_session();
    if lost {
        update(model, Message::ConnectionLost);
    }
    lost
}

/// Empties the slot of the object tree's connection when that one alone has ended, so that
/// reads go to the session, and returns where a new one has to lead.
async fn retire_ended_metadata(
    model: &mut Model,
    user: &SessionSlot,
    metadata: &SessionSlot,
) -> Option<crate::connection::Endpoint> {
    let current = |opened: &Arc<InstalledSession>| {
        opened.generation == model.connection_generation
            && !opened.retired.load(std::sync::atomic::Ordering::SeqCst)
    };
    let user = { user.read().await.clone() }.filter(current)?;
    // When the session ends too, the person connects again, and that opens both.
    if user.is_closed() || !model.connection.is_usable() {
        return None;
    }
    let mut held = metadata.try_write().ok()?;
    let ended = held
        .as_ref()
        .filter(|opened| current(opened) && opened.is_closed())
        .cloned()?;
    *held = None;
    drop(held);
    retire_notice_source(model, &ended);
    update(model, Message::NoticeRetirementFinished(ended.generation));
    update(
        model,
        Message::MetadataConnection(crate::app::model::MetadataLink::Ended),
    );
    Some(user.connected_endpoint().clone())
}

fn send_operation_notice(
    tx: &mpsc::UnboundedSender<Message>,
    source: &InstalledSession,
    report: &NoticeReport,
) {
    let _ = tx.send(connection_message(
        source.generation,
        Message::NoticeStatus {
            source: source.source,
            session_id: source.session_id.clone(),
            checkpoint: report.checkpoint,
            latest: Some(crate::app::model::NoticeSummary::from(report)),
        },
    ));
}

fn send_attempt_notice(
    tx: &mpsc::UnboundedSender<Message>,
    generation: u64,
    source: crate::app::model::NoticeSource,
    report: &NoticeReport,
) {
    if report.counts.needs_report() {
        let _ = tx.send(connection_message(
            generation,
            Message::NoticeAttemptReport {
                source,
                attempt_id: crate::app::model::NoticeSessionId::new(),
                summary: crate::app::model::NoticeSummary::from(report),
            },
        ));
    }
}

/// Opens the interactive client.
#[allow(clippy::too_many_arguments)]
pub fn run(
    target: Option<&str>,
    connection: &ConnectionOptions,
    paths: &Paths,
    presentation: &Presentation,
    no_history: bool,
    preload_files: &[std::path::PathBuf],
    open_setup: bool,
    no_setup: bool,
) -> Result<ExitCode, Diagnostic> {
    let mut loaded = crate::config::load(paths)?;
    // When named profiles exist and no route was typed, let the first frame ask
    // which database the person means. Explicit targets and flags retain the
    // existing pre-terminal resolution and authentication path.
    let choose_before_connecting = !open_setup
        && crate::cli::should_open_connection_picker(
            target,
            connection,
            !loaded.config.profiles.is_empty(),
        );
    let resolved = if open_setup || choose_before_connecting {
        None
    } else {
        let (requested, args) =
            crate::cli::resolve_target_and_profile(target, connection, &loaded.config)?;
        let resolved = crate::connection::resolve(
            requested,
            &args,
            &EnvSnapshot::from_process(),
            &loaded.config.connection,
        )?;
        // The credential is obtained before the terminal is taken, so a
        // provider that needs to say something - or to ask for a sign-in - does
        // it on an ordinary terminal rather than underneath a full-screen app.
        Some(crate::cli::authenticate_target(resolved, &loaded.config)?)
    };
    let kept = resolved
        .as_ref()
        .map(|started| KeptFlags::new(target, connection, started));

    // Key bindings are read before the terminal is taken, so a file that binds a
    // key this build cannot read is an ordinary configuration error on an
    // ordinary terminal rather than a failure inside a full-screen application.
    let keymap = Keymap::from_config(&loaded.config.keys)?;

    let facts = crate::ui::terminal::capabilities();
    if !facts.is_terminal {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "the interactive client needs a terminal",
            "opening the interactive client",
        )
        .likely_cause("standard output is redirected or piped")
        .next_action(format!(
            "run `{} query` for non-interactive execution",
            crate::branding::BINARY_NAME
        )));
    }
    let (presentation, color_depth) = configured_presentation(&loaded, presentation, &facts);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                "could not start the async runtime",
                "opening the interactive client",
            )
            .likely_cause(err.to_string())
        })?;

    // From here on the terminal is ours. The guard restores it when this scope
    // ends, whatever ends it, and the panic hook covers the path a guard cannot.
    crate::ui::terminal::install_panic_hook();
    let options = crate::ui::TerminalOptions {
        mouse: loaded.config.ui.mouse,
        ..crate::ui::TerminalOptions::default()
    };
    let is_auto = loaded.config.ui.theme == crate::config::ThemeSelection::Auto;
    let acquire_error = |err: std::io::Error| {
        Diagnostic::new(
            DiagnosticKind::Internal,
            "could not take control of the terminal",
            "opening the interactive client",
        )
        .likely_cause(err.to_string())
        .next_action("check that the terminal supports full-screen applications, or use --plain")
    };
    let acquire = || {
        if is_auto {
            let mut guard = crate::ui::TerminalGuard::acquire_raw().map_err(acquire_error)?;
            let detected = crate::ui::terminal::probe_osc11_background();
            guard.enter_full_screen(options).map_err(acquire_error)?;
            Ok((guard, detected))
        } else {
            let guard = crate::ui::TerminalGuard::acquire(options).map_err(acquire_error)?;
            Ok((guard, None))
        }
    };
    #[cfg(unix)]
    let ((mut guard, detected), termination) = prepare_terminal(&runtime, acquire)?;
    #[cfg(not(unix))]
    let (mut guard, detected) = acquire()?;

    let filter_late_osc11 = if is_auto {
        loaded.themes.apply_auto_background(detected);
        detected.is_none()
    } else {
        false
    };

    let history = crate::history::History::open(paths, &loaded.config.history, no_history);
    let library = crate::queries::Library::new(&paths.queries_dir);
    let mut exit_notice_counts = NoticeCounts::default();
    let recovery_enabled = !no_history && loaded.config.history.enabled;
    let result = runtime.block_on(event_loop(
        resolved,
        kept,
        loaded,
        keymap,
        &presentation,
        color_depth,
        history,
        library,
        &mut exit_notice_counts,
        filter_late_osc11,
        preload_files,
        paths,
        recovery_enabled,
        open_setup,
        no_setup,
        &mut guard,
        #[cfg(unix)]
        termination,
    ));
    // The event loop waited for all that matters. What is left, such as a read of
    // a file that never answers, must not hold the quit.
    runtime.shutdown_background();

    // Restore explicitly so any error below is printed on a working terminal.
    let restore = guard.restore();
    let notice_output =
        crate::cli::write_notice_counts(&mut std::io::stderr().lock(), exit_notice_counts)
            .map_err(crate::cli::io_diagnostic);
    result.and_then(|code| {
        restore.map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                "the terminal could not be fully restored",
                "leaving the interactive client",
            )
            .likely_cause(err.to_string())
            .next_action("run `reset` to return the terminal to a known state")
        })?;
        notice_output?;
        Ok(code)
    })
}

fn configured_presentation(
    loaded: &crate::config::Loaded,
    presentation: &Presentation,
    facts: &crate::diagnostics::doctor::TerminalFacts,
) -> (Presentation, crate::ui::theme::ColorDepth) {
    let presentation = presentation.with_configured_color(loaded.config.ui.color, facts);
    let (depth, _) = crate::cli::resolve_depth(
        presentation.color_depth,
        loaded.config.ui.color_depth,
        presentation.color,
        facts,
    );
    (presentation, depth)
}

// The Unix receiver is prepared before terminal acquisition and moved with the
// existing session resources; keeping it explicit avoids deferred registration.
#[allow(clippy::too_many_arguments)]
async fn event_loop(
    target: Option<ConnectionTarget>,
    kept: Option<KeptFlags>,
    loaded: crate::config::Loaded,
    keymap: Keymap,
    presentation: &Presentation,
    color_depth: crate::ui::theme::ColorDepth,
    mut history: crate::history::History,
    library: crate::queries::Library,
    exit_notice_counts: &mut NoticeCounts,
    filter_late_osc11: bool,
    preload_files: &[std::path::PathBuf],
    paths: &Paths,
    recovery_enabled: bool,
    open_setup: bool,
    no_setup: bool,
    guard: &mut crate::ui::TerminalGuard,
    #[cfg(unix)] termination: Termination,
) -> Result<ExitCode, Diagnostic> {
    let crate::config::Loaded {
        config,
        themes,
        source,
        ..
    } = loaded;
    let backend = ratatui::backend::CrosstermBackend::new(std::io::stdout());
    let mut terminal = ratatui::Terminal::new(backend).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Internal,
            "could not start the renderer",
            "opening the interactive client",
        )
        .likely_cause(err.to_string())
    })?;

    // An explicit flag wins; otherwise configuration decides, and only then the
    // environment. The Nerd tier is never reached by inference.
    let tier = presentation.glyph_override.unwrap_or_else(|| {
        use crate::config::GlyphMode;
        use crate::ui::GlyphTier;
        match config.ui.glyphs {
            GlyphMode::Auto => {
                if presentation.unicode_capable {
                    GlyphTier::Unicode
                } else {
                    GlyphTier::Ascii
                }
            }
            GlyphMode::Unicode => GlyphTier::Unicode,
            GlyphMode::Ascii => GlyphTier::Ascii,
            GlyphMode::NerdFont => GlyphTier::Nerd,
        }
    });
    let mut model = Model::new(config.query.max_buffered_rows);
    model.theme_catalog = themes;
    model.presentation = layout::Presentation::new(
        model
            .theme_catalog
            .selected_theme(presentation.color, color_depth),
        crate::ui::Glyphs::new(tier),
        config.ui.reduced_motion,
    )
    .with_density(config.ui.density);
    model.keymap_snapshot = keymap.snapshot();
    // The interactive terminal is the only place a transition may play. Models
    // built anywhere else, by tests or the showcase, stay still and render
    // settled. Reduced motion, colour and depth still decide per transition.
    model.motion.enable();
    // Invalid provider configuration supplies no facts about a usable route.
    let provider_presentations = crate::cli::auth_providers(&config)
        .map(|configured| crate::connection::cloud::presentation_registry(&configured))
        .unwrap_or_default();
    let mut profiles = config.profiles.clone();
    if let Some(kept) = &kept
        && let Some(profile) = kept
            .options
            .profile
            .as_ref()
            .and_then(|name| profiles.get_mut(name))
        && kept.lead_back(&config, &EnvSnapshot::from_process())
    {
        // The picker says what choosing this profile again will do.
        profile.read_only |= kept.options.read_only;
        if kept.options.environment.is_some() {
            profile.environment.clone_from(&kept.options.environment);
        }
    }
    model.connection_profiles =
        crate::app::connection_picker::summaries(&profiles, &provider_presentations);
    model.started_connection = target.as_ref().map(|target| {
        crate::app::connection_picker::StartedConnection::from_target(
            target,
            &provider_presentations,
        )
    });
    model.started_by_default = kept.as_ref().is_some_and(KeptFlags::names_no_server);
    model.connection = match target.as_ref() {
        Some(target) => {
            let step = connecting_step_for(target.sslmode);
            model.connecting_step = Some(step);
            model.target_environment = Some(target.environment.clone());
            crate::app::ConnectionState::Connecting {
                step,
                target: target.safe_display(),
            }
        }
        None => crate::app::ConnectionState::Disconnected,
    };
    if !preload_files.is_empty() {
        model.buffers.load_files(preload_files)?;
        model.sync_editor_from_active_buffer();
    } else {
        model.editor.set_text(starter_query());
        model.sync_active_buffer_from_editor();
    }
    model.completion.enabled = config.ui.completion;
    model.clipboard_osc52 = config.clipboard.osc52;
    model.history_disabled = !config.history.enabled;
    model.history_paused = history.is_paused();
    model.config_path = Some(paths.config_file.clone());
    model.unicode_capable = presentation.unicode_capable;
    model.glyph_override = presentation.glyph_override;
    model.mouse_enabled = config.ui.mouse;
    model.config_has_file = source == crate::config::ConfigSource::File;
    model.active_theme_selection = config.ui.theme;
    model.active_glyph_mode = config.ui.glyphs;
    model.detected_symbols_font = crate::platform::font::detected_symbols_font();

    // Crash recovery is a local convenience, never a silent second history
    // file: a session that has history disabled does not persist buffers.
    let mut recovery =
        match RecoverySession::start(paths.data_dir.join(RECOVERY_DIR_NAME), recovery_enabled) {
            Ok(RecoveryStartup::Ready(session, journal)) => {
                model.recovery_banner = journal.map(|journal| *journal);
                Some(session)
            }
            Ok(RecoveryStartup::Disabled) => None,
            Ok(RecoveryStartup::Busy) => {
                model.recovery_unavailable = Some(RecoveryUnavailable::SlotBusy);
                None
            }
            Err(error) => {
                model.recovery_unavailable = Some(RecoveryUnavailable::Storage);
                model.error = Some(error);
                None
            }
        };

    if open_setup
        || (source == crate::config::ConfigSource::Defaults
            && !no_setup
            && !presentation.plain
            && model.recovery_banner.is_none())
    {
        crate::app::update::open_setup_overlay(
            &mut model,
            source == crate::config::ConfigSource::Defaults,
        );
    }
    if let Some(target) = target.as_ref() {
        model.credential_provider.clone_from(&target.auth);
    }
    // Resolve only safe provider presentation metadata here. The credential was
    // already fetched before the terminal was taken; opening the in-app trust
    // surface must never execute a provider or refresh a token.
    model.credential_presentation = target.as_ref().and_then(|target| {
        target
            .auth
            .as_deref()
            .and_then(|name| provider_presentations.get(name).cloned())
    });

    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
    let (install_tx, mut install_rx) = mpsc::channel::<SessionInstall>(2);
    let mut pending_installs: [Option<SessionInstall>; 2] = [None, None];
    let mut remembered_attempts: [Option<RetiredNoticeAttempt>; 2] = [None, None];
    let mut notice_tick = tokio::time::interval(Duration::from_millis(250));
    notice_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let input_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    spawn_input_thread(
        tx.clone(),
        Arc::clone(&input_stop),
        &keymap,
        filter_late_osc11,
    );
    spawn_signal_watcher(
        tx.clone(),
        #[cfg(unix)]
        termination,
    );

    // The clock lives here, not in the reducer. The ticker measures how long the
    // current activity has been running and passes it in, which is what keeps
    // every animated state reproducible in a test.
    let (activity, activity_rx) = tokio::sync::watch::channel(Some(std::time::Instant::now()));
    spawn_ticker(tx.clone(), activity_rx);
    // Short transitions get a ticker of their own at about thirty frames a
    // second, so the busy ticker's 90 ms timing, which the spinner, the boot
    // reveal and the mouse clock depend on, never changes.
    // At most one motion frame is ever queued: the ticker sets this when it
    // sends one and the loop clears it once that frame has been painted, so a
    // slow frame can never build a backlog in front of a key press.
    let (motion_activity, motion_rx) = tokio::sync::watch::channel(None);
    let motion_in_flight = Arc::new(std::sync::atomic::AtomicBool::new(false));
    spawn_motion_ticker(tx.clone(), motion_rx, Arc::clone(&motion_in_flight));

    // The connection is opened as an effect like any other, so the interface is
    // drawn and responsive while it happens. When the picker was shown, this
    // branch deliberately does not start a connection before a choice.
    let session: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>> =
        Arc::new(tokio::sync::RwLock::new(None));
    // The tree gets a connection of its own so a long statement cannot delay it.
    // It is opened from the same resolved target, so it reaches the same server
    // by the same route with the same credentials and the same protection; the
    // only differences are deliberate and visible on the server.
    let metadata: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>> =
        Arc::new(tokio::sync::RwLock::new(None));
    // Held so a retry with a password the user types can be made from exactly
    // the target that was resolved, rather than resolved again. It remains
    // outside Model because it may carry a password or cloud token.
    let current_target: Arc<tokio::sync::RwLock<Option<Arc<ConnectionTarget>>>> =
        Arc::new(tokio::sync::RwLock::new(None));
    let connection_generation = Arc::new(std::sync::atomic::AtomicU64::new(1));
    if let Some(target) = target {
        let target = Arc::new(target);
        *current_target.write().await = Some(Arc::clone(&target));
        spawn_connect(
            tx.clone(),
            install_tx.clone(),
            target,
            config.clone(),
            Arc::clone(&connection_generation),
            1,
        );
    } else {
        crate::app::update(
            &mut model,
            Message::Action(crate::app::Action::OpenConnectionPicker),
        );
    }

    // Reading and writing history is disk I/O, so a dedicated FIFO worker runs
    // every history read/write on `spawn_blocking` off the UI thread while
    // preserving exact ordering between startup load, recordings, and reloads.
    let (file_error_tx, mut file_error_rx) = mpsc::unbounded_channel::<Diagnostic>();
    let (history_tx, history_worker) = spawn_history_worker(tx.clone(), file_error_tx.clone());
    let _ = history_tx.send(HistoryWork::Load(history.clone()));

    // Files that the user asked for. A quit waits until each of them is written.
    let mut file_work = tokio::task::JoinSet::new();

    let result=async {
    draw(&mut terminal, &mut model, &keymap)?;
    // Each of these is told once, because it comes back with every write.
    let mut file_errors_told: Vec<String> = Vec::new();
    let mut watch_next_at: Option<(u64, u64, tokio::time::Instant)> = None;
    let active_bench_cancel: ActiveBenchCancel = Arc::new(std::sync::Mutex::new(None));
    let mut active_workbench_cancel = None;
    let mut active_maintenance_cancel: Option<(u64, StatementCancellation)> = None;
    let mut active_routine_cancel: Option<(u64, StatementCancellation)> = None;
    let mut metadata_reopened: Option<std::time::Instant> = None;
    let mut namespace_observer: Option<namespace::NamespaceObserver> = None;

    loop {
        // The notice tick comes by four times a second, so this is never late.
        if let Some(panic) = crate::ui::terminal::take_worker_panic() {
            let place = panic.place;
            tracing::error!(target: "ignatius::interactive", "a background task stopped at {place}");
            // Whoever started work on files says that it failed.
            if !panic.reported {
                crate::app::update(&mut model, Message::WorkerStopped { place });
                // The screen says that the connection is lost. Left open, it would
                // keep a transaction and its locks until the next connect.
                for slot in [&session, &metadata] {
                    if let Some(opened) = slot.read().await.as_ref() {
                        opened.disconnect();
                    }
                }
                draw(&mut terminal, &mut model, &keymap)?;
            }
        }
        for (index,pending) in pending_installs.iter_mut().enumerate() {
            if let Some(install)=pending.take() {
                let slot=if index==0{&session}else{&metadata};
                *pending=try_session_install(install,slot,&mut model,connection_generation.load(std::sync::atomic::Ordering::SeqCst));
            }
        }
        match &model.watch {
            Some(watch) if !model.phase.is_busy() => {
                let needs_reset = !matches!(
                    watch_next_at,
                    Some((interval, iter, _))
                        if interval == watch.interval_secs && iter == watch.iteration
                );
                if needs_reset {
                    watch_next_at = Some((
                        watch.interval_secs,
                        watch.iteration,
                        tokio::time::Instant::now() + Duration::from_secs(watch.interval_secs),
                    ));
                }
            }
            _ => {
                watch_next_at = None;
            }
        }
        let watch_deadline = watch_next_at.map(|(_, _, deadline)| deadline);
        let message=tokio::select! {
            install=install_rx.recv()=> {
                if let Some(install)=install {
                    let installed=[session.try_read().ok().and_then(|held|held.clone()),metadata.try_read().ok().and_then(|held|held.clone())];
                    let revision=model.notice_state.revision;
                    admit_pending_install(&mut pending_installs,install,&mut model,&installed,&mut remembered_attempts,connection_generation.load(std::sync::atomic::Ordering::SeqCst));
                    if model.notice_state.revision!=revision {draw(&mut terminal,&mut model,&keymap)?;}
                    continue;
                }
                continue;
            },
            // Told once a connection is made or has failed, which clears what is shown.
            Some(error) = file_error_rx.recv(), if !matches!(
                model.connection,
                crate::app::ConnectionState::Connecting { .. }
            ) => {
                if model.error.is_none() && !file_errors_told.contains(&error.headline) {
                    file_errors_told.push(error.headline.clone());
                    model.error = Some(error);
                    draw(&mut terminal, &mut model, &keymap)?;
                }
                continue;
            },
            _=notice_tick.tick()=> {
                // Nobody tells the client that its terminal has gone when a parent ignores
                // the hangup, and the input library would read from nothing for ever.
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                if crate::ui::terminal::is_gone() {
                    let _ = tx.send(Message::TerminalTermination);
                }
                let mut notices_changed = poll_notice_sources(&mut model,&session,&metadata).await;
                if let Some(endpoint) = retire_ended_metadata(&mut model,&session,&metadata).await {
                    notices_changed = true;
                    let target = current_target.read().await.clone();
                    if let Some(target) = target
                        && metadata_reopened.is_none_or(|at| at.elapsed() >= METADATA_REOPEN_AFTER)
                    {
                        metadata_reopened = Some(std::time::Instant::now());
                        spawn_metadata_connect(
                            tx.clone(),
                            install_tx.clone(),
                            Arc::new(target.for_endpoint(&endpoint)),
                            Duration::from_millis(config.query.statement_timeout_ms),
                            Arc::clone(&connection_generation),
                            connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                        );
                    }
                }
                refresh_idle_frame(&mut terminal,&mut model,&keymap,&rx,notices_changed)?;
                // A burst of typing followed by an idle terminal still needs a
                // checkpoint; this tick is the only wakeup guaranteed to run.
                if model.recovery_banner.is_none()
                    && let Some(recovery) = recovery.as_mut()
                {
                    schedule_recovery_checkpoint(recovery, &model.buffers, &file_error_tx);
                }
                continue;
            },
            _=async {
                if let Some(deadline) = watch_deadline {
                    tokio::time::sleep_until(deadline).await;
                } else {
                    std::future::pending::<()>().await;
                }
            }=> {
                watch_next_at = None;
                Message::WatchTick
            },
            message=rx.recv()=>match message {Some(message)=>message,None=>break},
        };
        if matches!(message, Message::InputStopped) {
            return Err(input_stopped(recovery.is_some()));
        }
        let motion_frame = matches!(message, Message::MotionFrame { .. });
        poll_notice_sources(&mut model,&session,&metadata).await;
        let namespace_epoch = namespace_observer
            .as_mut()
            .and_then(namespace::NamespaceObserver::changed_epoch);
        let input_needs_frame = namespace_epoch
            .is_some_and(|epoch| update_epoch_before_input(&mut model, epoch, &message));
        let had_recovery_banner = model.recovery_banner.is_some();
        let effects = if input_needs_frame {
            // This input belongs to the previous frame. Draw the new target
            // before applying another gesture.
            Vec::new()
        } else {
            reduce_terminal_input(&terminal, &mut model, message)?
        };
        if let Some(observer) = &namespace_observer {
            observer.set_watching(model.watch.is_some());
        }
        // Start or stop motion frames before any effect is awaited, so a slow
        // effect cannot collect frames for a transition that already settled.
        sync_ticker(&motion_activity, model.is_in_motion());
        if had_recovery_banner
            && model.recovery_banner.is_none()
            && let Some(recovery) = recovery.as_mut()
        {
            // Restoring in the reducer releases the pending checkpoint gate.
            recovery.decide();
        }
        if model.recovery_banner.is_none()
            && let Some(recovery) = recovery.as_mut()
        {
            schedule_recovery_checkpoint(recovery, &model.buffers, &file_error_tx);
        }
        for effect in effects {
            match effect {
                Effect::DiscardRecoveryJournal => {
                    if let Some(recovery) = recovery.as_mut() {
                        let result = recovery.discard_pending().map_err(Box::new);
                        update(&mut model, Message::RecoveryDiscardFinished(result));
                    }
                }
                Effect::Quit | Effect::ShutdownAfterSignal => {
                    input_stop.store(true, std::sync::atomic::Ordering::SeqCst);
                    if let Some(recovery) = recovery.as_mut() {
                        let recovery_result = if matches!(effect, Effect::ShutdownAfterSignal) {
                            recovery.checkpoint(&model.buffers, true).map(|_| ())
                        } else {
                            recovery.finish(&model.buffers)
                        };
                        if let Err(error) = recovery_result
                            && model.error.is_none()
                        {
                            model.error = Some(error);
                            let _ = draw(&mut terminal, &mut model, &keymap);
                        }
                    }
                    return Ok(ExitCode::Success);
                }
                Effect::Connect => {
                    // Reconnection on a dropped connection arrives with Feature
                    // 002; the initial connect is started above.
                }
                Effect::Reconnect { password } => {
                    namespace_observer = None;
                    // The password goes straight into a connection attempt and
                    // is dropped with it. Nothing keeps it: not the model, not
                    // configuration, not the history.
                    let Some(target) = current_target.read().await.clone() else {
                        continue;
                    };
                    let retry = Arc::new(
                        target.with_password(secrecy::SecretString::from(password.into_inner())),
                    );
                    let generation =
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst);
                    spawn_connect(
                        tx.clone(),
                        install_tx.clone(),
                        retry,
                        config.clone(),
                        Arc::clone(&connection_generation),
                        generation,
                    );
                }
                effect @ (Effect::ConnectProfile { .. } | Effect::ConnectAsStarted) => {
                    let choice = match effect {
                        Effect::ConnectProfile { profile } => RouteChoice::Profile(profile),
                        _ => RouteChoice::AsStarted,
                    };
                    active_workbench_cancel = None;
                    namespace_observer = None;
                    *active_bench_cancel
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                    retire_profile_notice_sources(&mut model,&session,&metadata,&mut install_rx,&mut pending_installs,&mut remembered_attempts,connection_generation.load(std::sync::atomic::Ordering::SeqCst)).await;
                    let generation =
                        connection_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    // Drop the old runtime routes before resolving the new one.
                    // The generation and lock ordering keep a late old task
                    // from replacing either slot after this point.
                    *current_target.write().await = None;
                    *session.write().await = None;
                    *metadata.write().await = None;
                    let selected_kept = kept.clone();
                    let selected_config = config.clone();
                    let selected_tx = tx.clone();
                    let selected_installs = install_tx.clone();
                    let selected_target = Arc::clone(&current_target);
                    let selected_generation = Arc::clone(&connection_generation);
                    tokio::spawn(async move {
                        let result = prepare_chosen_target(
                            choice,
                            selected_kept.as_ref(),
                            &selected_config,
                        )
                        .await;
                        if selected_generation.load(std::sync::atomic::Ordering::SeqCst)
                            != generation
                        {
                            return;
                        }
                        match result {
                            Ok(target) => {
                                let target = Arc::new(target);
                                if !install_connection_target(
                                    &selected_target,
                                    Arc::clone(&target),
                                    &selected_generation,
                                    generation,
                                )
                                .await
                                {
                                    return;
                                }
                                spawn_connect(
                                    selected_tx,
                                    selected_installs,
                                    target,
                                    selected_config,
                                    selected_generation,
                                    generation,
                                );
                            }
                            Err(diagnostic) => {
                                send_connection_message(
                                    &selected_tx,
                                    generation,
                                    Message::ConnectionFailed(Box::new(diagnostic)),
                                );
                            }
                        }
                    });
                }
                Effect::Execute { job, sql } => {
                    spawn_execute(
                        tx.clone(),
                        Arc::clone(&session),
                        job,
                        (sql, None),
                        model.row_cap,
                        ConnectionScope {
                            generation: Arc::clone(&connection_generation),
                            request: connection_generation
                                .load(std::sync::atomic::Ordering::SeqCst),
                        },
                        track_workbench_job(&mut active_workbench_cancel, job),
                    );
                }
                Effect::ExecuteParameterized {
                    job,
                    sql,
                    parameters,
                } => {
                    spawn_execute(
                        tx.clone(),
                        Arc::clone(&session),
                        job,
                        (sql, Some(parameters)),
                        model.row_cap,
                        ConnectionScope {
                            generation: Arc::clone(&connection_generation),
                            request: connection_generation
                                .load(std::sync::atomic::Ordering::SeqCst),
                        },
                        track_workbench_job(&mut active_workbench_cancel, job),
                    );
                }
                Effect::Explain { job, sql, analyze } => {
                    spawn_explain(
                        tx.clone(),
                        Arc::clone(&session),
                        job,
                        sql,
                        analyze,
                        ConnectionScope {
                            generation: Arc::clone(&connection_generation),
                            request: connection_generation
                                .load(std::sync::atomic::Ordering::SeqCst),
                        },
                        track_workbench_job(&mut active_workbench_cancel, job),
                    );
                }
                Effect::CopyValue { payload } => {
                    let message = copy_retained_to_terminal(terminal.backend_mut(), &model, &payload);
                    let _ = tx.send(message);
                }
                Effect::Cancel { job } => {
                    if let Some((active, cancellation)) = &active_workbench_cancel
                        && *active == job
                    {
                        spawn_cancel(
                            tx.clone(),
                            cancellation.clone(),
                            job,
                            ConnectionScope {
                                generation: Arc::clone(&connection_generation),
                                request: connection_generation
                                    .load(std::sync::atomic::Ordering::SeqCst),
                            },
                        );
                    }
                }
                Effect::ReloadCatalogue { request } => {
                    spawn_reload_catalogue(
                        tx.clone(),
                        CatalogueRoute::new(&session, &metadata, &connection_generation),
                        request,
                    );
                }
                Effect::ObserveEffectiveNamespace { request, names } => {
                    let generation = connection_generation.load(std::sync::atomic::Ordering::SeqCst);
                    let opened = session.read().await.clone();
                    namespace_observer = opened
                        .filter(|opened| {
                            opened.generation == generation
                                && !opened.retired.load(std::sync::atomic::Ordering::SeqCst)
                        })
                        .map(|opened| {
                            namespace::NamespaceObserver::start(
                                tx.clone(),
                                ConnectionScope {
                                    generation: Arc::clone(&connection_generation),
                                    request: generation,
                                },
                                opened,
                                request,
                                names,
                                model.watch.is_some(),
                            )
                        });
                }
                Effect::LoadMetadata {
                    request,
                    path,
                    query,
                } => {
                    spawn_load_metadata(
                        tx.clone(),
                        CatalogueRoute::new(&session, &metadata, &connection_generation),
                        request,
                        path,
                        query,
                    );
                }
                effect @ (Effect::LoadUpdateTarget { .. } | Effect::LoadRowKey { .. }) => {
                    let only_drafted = matches!(effect, Effect::LoadRowKey { .. });
                    let (Effect::LoadUpdateTarget { request, relation }
                    | Effect::LoadRowKey { request, relation }) = effect
                    else {
                        continue;
                    };
                    // Use the backend that returned the row, including its temporary schema.
                    spawn_load_update_target(
                        tx.clone(),
                        Arc::clone(&session),
                        request,
                        relation,
                        only_drafted,
                        ConnectionScope {
                            generation: Arc::clone(&connection_generation),
                            request: connection_generation
                                .load(std::sync::atomic::Ordering::SeqCst),
                        },
                    );
                }
                Effect::LoadDefinition { request, object } => {
                    spawn_load_definition(
                        tx.clone(),
                        CatalogueRoute::new(&session, &metadata, &connection_generation),
                        request,
                        *object,
                    );
                }
                Effect::LoadDependencies { request, object } => {
                    spawn_load_dependencies(
                        tx.clone(),
                        CatalogueRoute::new(&session, &metadata, &connection_generation),
                        request,
                        *object,
                    );
                }
                Effect::LoadSchemaDiagram { request, schema } => {
                    spawn_load_schema_diagram(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        schema,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadServerActivity { request } => {
                    spawn_load_server_activity(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadSecurityAudit { request } => {
                    spawn_load_security_audit(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadSchemaDiff {
                    request,
                    source_schema,
                    target_schema,
                } => {
                    spawn_load_schema_diff(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        source_schema,
                        target_schema,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadImportPreview {
                    request,
                    file_path,
                    schema,
                    table,
                } => {
                    spawn_load_import_preview(
                        tx.clone(),
                        request,
                        file_path,
                        schema,
                        table,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::ExecuteImport {
                    connection,
                    request,
                    options,
                    data,
                } => {
                    spawn_execute_import(
                        tx.clone(),
                        Arc::clone(&session),
                        request,
                        options,
                        data,
                        Arc::clone(&connection_generation),
                        connection,
                    );
                }
                Effect::LoadRoutines { request, schema } => {
                    spawn_routine_request(
                        RoutineAnswer {
                            tx: Some(tx.clone()),
                            request,
                            message: |request, result| Message::RoutinesLoaded { request, result },
                        },
                        reader(&session, &metadata),
                        ConnectionScope {
                            generation: Arc::clone(&connection_generation),
                            request: connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                        },
                        move |session| async move {
                            session.discover_routines(schema.as_deref(), None).await
                        },
                    );
                }
                Effect::ExecuteRoutine {
                    request,
                    generation,
                    call,
                } => {
                    let cancellation = StatementCancellation::new();
                    active_routine_cancel = Some((request, cancellation.clone()));
                    spawn_execute_routine(
                        tx.clone(),
                        routine_slot(&call.options, &session, &metadata),
                        request,
                        call,
                        ConnectionScope {
                            generation: Arc::clone(&connection_generation),
                            request: generation,
                        },
                        cancellation,
                    );
                }
                Effect::CancelRoutine => {
                    if let Some((request, cancellation)) = active_routine_cancel.clone() {
                        let tx = tx.clone();
                        tokio::spawn(async move {
                            if let Err(diagnostic) = cancellation.request_cancel().await {
                                let _ = tx.send(Message::RoutineCancelFailed {
                                    request,
                                    detail: diagnostic.headline,
                                });
                            }
                        });
                    }
                }
                Effect::ProfileRoutine {
                    request,
                    routine,
                    args,
                } => {
                    spawn_routine_request(
                        RoutineAnswer {
                            tx: Some(tx.clone()),
                            request,
                            message: |request, result| Message::RoutineProfiled { request, result },
                        },
                        reader(&session, &metadata),
                        ConnectionScope {
                            generation: Arc::clone(&connection_generation),
                            request: connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                        },
                        move |session| async move { session.profile_routine(&routine, &args).await },
                    );
                }
                Effect::LoadMaintenanceProgress { request } => {
                    spawn_load_maintenance_progress(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::ExecuteMaintenance { request, options } => {
                    let cancellation = StatementCancellation::new();
                    active_maintenance_cancel = Some((request, cancellation.clone()));
                    // The query connection, not `reader`: the object tree's has
                    // short time limits of its own, and must stay free to answer
                    // the progress tab while this runs.
                    spawn_execute_maintenance(
                        tx.clone(),
                        Arc::clone(&session),
                        request,
                        options,
                        cancellation,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::CancelMaintenance { request } => {
                    if let Some((active, cancellation)) = &active_maintenance_cancel
                        && *active == request
                    {
                        spawn_cancel_maintenance(
                            tx.clone(),
                            request,
                            cancellation.clone(),
                            connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                        );
                    }
                }
                Effect::LoadMaintenanceLimits { request } => {
                    spawn_load_maintenance_limits(
                        tx.clone(),
                        Arc::clone(&session),
                        request,
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::SubscribeChannel { request, channel } => {
                    spawn_subscribe_channel(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        channel,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::UnsubscribeChannel { request, channel } => {
                    spawn_unsubscribe_channel(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        channel,
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::DispatchNotification {
                    request,
                    channel,
                    payload,
                } => {
                    spawn_dispatch_notification(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        channel,
                        payload,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::PollNotifications { request } => {
                    spawn_poll_notifications(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::ClearNotifications { request, received } => {
                    let slot = reader(&session, &metadata);
                    forget_notifications(&slot, received).await;
                    spawn_poll_notifications(
                        tx.clone(),
                        slot,
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadQueryPerformance {
                    request,
                    sort_order,
                    limit,
                } => {
                    spawn_load_query_performance(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        sort_order,
                        limit,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::ResetQueryPerformance { request } => {
                    spawn_reset_query_performance(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadIndexAdvisor { request, min_size_bytes } => {
                    spawn_load_index_advisor(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        min_size_bytes,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadWalObservability { request } => {
                    spawn_load_wal_observability(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadConnectionPool { request } => {
                    spawn_load_connection_pool(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadDataMasking { request, schema } => {
                    spawn_load_data_masking(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        schema,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadDataSync { request, schema } => {
                    spawn_load_data_sync(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        schema,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadSyntheticSeed { request, schema } => {
                    spawn_load_synthetic_seed(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        schema,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadLogicalReplication { request } => {
                    spawn_load_logical_replication(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadClusterConfig { request } => {
                    spawn_load_cluster_config(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadBrowsePage { request, browse } => {
                    spawn_load_browse_page(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        browse,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::LoadExtendedExplain {
                    request,
                    target,
                    sql,
                    analyze,
                } => {
                    spawn_load_extended_explain(
                        tx.clone(),
                        Arc::clone(&session),
                        (request, target, sql, analyze),
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::RunQueryBench {
                    request,
                    target,
                    sql,
                    config,
                } => {
                    let cancel = crate::postgres::BenchmarkCancelHandle::new();
                    *active_bench_cancel
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        Some((request, cancel.clone()));
                    spawn_run_query_bench(
                        tx.clone(),
                        Arc::clone(&session),
                        BenchRunSpec {
                            request,
                            target,
                            sql,
                            config,
                        },
                        cancel,
                        Arc::clone(&active_bench_cancel),
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::CancelQueryBench => {
                    let active = active_bench_cancel
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone();
                    if let Some((request, cancel)) = active {
                        spawn_cancel_query_bench(
                            tx.clone(),
                            Arc::clone(&active_bench_cancel),
                            request,
                            cancel,
                        );
                    }
                }
                Effect::CaptureSchemaSnapshot { request, schema } => {
                    spawn_capture_schema_snapshot(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        schema,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::SetSearchPath {
                    generation,
                    schemas,
                } => {
                    spawn_set_search_path(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        schemas,
                    );
                }
                Effect::SetSessionTimeout {
                    generation,
                    kind,
                    duration,
                } => {
                    spawn_set_session_timeout(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        kind,
                        duration,
                    );
                }
                Effect::SetSessionReadOnly {
                    generation,
                    read_only,
                } => {
                    spawn_set_session_read_only(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        read_only,
                    );
                }
                Effect::SetSessionIsolation { generation, level } => {
                    spawn_set_session_isolation(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        level,
                    );
                }
                Effect::SetSessionTimezone {
                    generation,
                    timezone,
                } => {
                    spawn_set_session_timezone(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        timezone,
                    );
                }
                Effect::SetApplicationName { generation, name } => {
                    spawn_set_application_name(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        name,
                    );
                }
                Effect::SetSessionRole { generation, role } => {
                    spawn_set_session_role(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        role,
                    );
                }
                Effect::SetWorkMem {
                    generation,
                    work_mem,
                } => {
                    spawn_set_work_mem(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        work_mem,
                    );
                }
                Effect::SetPlannerGuc {
                    generation,
                    kind,
                    value,
                } => {
                    spawn_set_planner_guc(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        kind,
                        value,
                    );
                }
                Effect::ExecuteTransactionControl {
                    generation,
                    operation,
                } => {
                    spawn_execute_tx_control(
                        tx.clone(),
                        Arc::clone(&session),
                        Arc::clone(&connection_generation),
                        generation,
                        operation,
                    );
                }
                Effect::TestHypoIndex { request, query, create_index_sql } => {
                    spawn_test_hypo_index(
                        tx.clone(),
                        reader(&session, &metadata),
                        request,
                        query,
                        create_index_sql,
                        Arc::clone(&connection_generation),
                        connection_generation.load(std::sync::atomic::Ordering::SeqCst),
                    );
                }
                Effect::ExportRows { path, format } => {
                    match prepare_visible_rows_export(&model, format) {
                        Ok(visible) => {
                            let export = spawn_file_work(move || {
                                write_visible_rows_export(visible, &path, format)
                            });
                            let tx = tx.clone();
                            file_work.spawn(async move {
                                let result = export.await.unwrap_or_else(|error| {
                                    Err(Diagnostic::new(
                                        DiagnosticKind::Internal,
                                        "Could not finish writing the exported rows.",
                                        "writing the rows on screen",
                                    )
                                    .likely_cause(error.to_string()))
                                });
                                let _ = tx.send(Message::RowsExported(Box::new(result)));
                            });
                        }
                        Err(error) => {
                            let _ = tx.send(Message::RowsExported(Box::new(Err(error))));
                        }
                    }
                }
                Effect::ListQueries(request) => {
                    let library = library.clone();
                    let listing = spawn_file_work(move || library.list());
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        let result = listing.await.unwrap_or_else(|error| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "Could not list saved queries.",
                                "listing saved queries",
                            )
                            .likely_cause(error.to_string()))
                        });
                        let _ = tx.send(Message::QueriesListed {
                            request,
                            result: Box::new(result),
                        });
                    });
                }
                Effect::SaveQuery { name, sql, source, request, intent } => {
                    let library = library.clone();
                    let save_name = name.clone();
                    let saving = spawn_file_work(move || {
                        library.save_with_intent(&save_name, &sql, &intent)
                    });
                    let tx = tx.clone();
                    file_work.spawn(async move {
                        let result = saving.await.unwrap_or_else(|error| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "Could not save the query.",
                                "saving a query",
                            )
                            .likely_cause(error.to_string()))
                        });
                        let _ = tx.send(Message::QuerySaved {
                            name,
                            source,
                            request,
                            result: Box::new(result),
                        });
                    });
                }
                Effect::LoadQuery { name, path, version, source } => {
                    let library = library.clone();
                    let load_name = name.clone();
                    let load_path = path.clone();
                    let loading = spawn_file_work(move || {
                        library.load_reviewed(&load_name, &load_path, version)
                    });
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        let result = loading.await.unwrap_or_else(|error| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "Could not load the saved query.",
                                "opening a saved query",
                            )
                            .likely_cause(error.to_string()))
                        });
                        let revision = crate::queries::SavedQueryRevision { path, version };
                        let _ = tx.send(Message::QueryLoaded {
                            name,
                            source,
                            revision,
                            result: Box::new(result),
                        });
                    });
                }
                Effect::RemoveSavedQuery { name, path, version } => {
                    let library = library.clone();
                    let removing = spawn_file_work(move || {
                        library.remove_reviewed(&name, &path, version)
                    });
                    let tx = tx.clone();
                    file_work.spawn(async move {
                        let result = removing.await.unwrap_or_else(|error| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "Could not remove the saved query.",
                                "removing a saved query",
                            )
                            .likely_cause(error.to_string()))
                        });
                        let _ = tx.send(Message::QueryRemoved(Box::new(result)));
                    });
                }
                Effect::ListSnippets(request) => {
                    let directory = paths.config_dir.join("snippets");
                    let listing = spawn_file_work(move || {
                        let mut library = crate::snippet::SnippetLibrary::new();
                        library.load_user_directory(&directory);
                        library
                    });
                    let tx = tx.clone();
                    let error_tx = file_error_tx.clone();
                    tokio::spawn(async move {
                        let library = listing.await.unwrap_or_else(|error| {
                            let _ = error_tx.send(
                                Diagnostic::new(
                                    DiagnosticKind::Internal,
                                    "Could not read your own snippets.",
                                    "listing snippets",
                                )
                                .likely_cause(error.to_string()),
                            );
                            crate::snippet::SnippetLibrary::new()
                        });
                        let _ = tx.send(Message::SnippetsListed {
                            request,
                            library: Box::new(library),
                        });
                    });
                }
                Effect::CaptureSnippet { request, sql } => {
                    let directory = paths.config_dir.join("snippets");
                    let capturing = spawn_file_work(move || {
                        crate::snippet::capture_editor(&directory, &sql)
                    });
                    let tx = tx.clone();
                    file_work.spawn(async move {
                        let result = capturing.await.unwrap_or_else(|error| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "Could not capture the snippet.",
                                "capturing a snippet",
                            )
                            .likely_cause(error.to_string()))
                        });
                        let _ = tx.send(Message::SnippetCaptured {
                            request,
                            result: Box::new(result),
                        });
                    });
                }
                Effect::RemoveSnippet { request, id, path, version } => {
                    let directory = paths.config_dir.join("snippets");
                    let reviewed_id = id.clone();
                    let removal = spawn_file_work(move || {
                        crate::snippet::remove_reviewed(&directory, &reviewed_id, &path, version)
                    });
                    let tx = tx.clone();
                    file_work.spawn(async move {
                        let result = removal.await.unwrap_or_else(|error| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "Could not complete the snippet move.",
                                "removing a user snippet",
                            )
                            .likely_cause(error.to_string())
                            .next_action("check the original file and its .removed sibling before retrying"))
                        });
                        let _ = tx.send(Message::SnippetRemoved { request, id, result: Box::new(result) });
                    });
                }
                Effect::LoadHistory => {
                    let _ = history_tx.send(HistoryWork::Load(history.clone()));
                }
                Effect::RecordHistory {
                    sql,
                    outcome,
                    elapsed,
                } => {
                    if let Some(entry) = build_history_entry(&model, &sql, outcome, elapsed) {
                        let _ = history_tx.send(HistoryWork::Record {
                            history: history.clone(),
                            entry,
                        });
                    } else {
                        let _ = tx.send(Message::HistoryRecorded {
                            entry: Box::new(None),
                            recorded: crate::history::Recorded::Empty,
                        });
                    }
                }
                Effect::InstallNerdFontSymbols => {
                    let setup_tx = tx.clone();
                    file_work.spawn(async move {
                        let result = spawn_file_work(
                            crate::platform::font::install_symbols_font,
                        )
                        .await
                        .unwrap_or_else(|err| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "font installation task panicked",
                                "installing bundled Nerd Font symbols",
                            )
                            .likely_cause(err.to_string()))
                        });
                        let _ = setup_tx.send(Message::FontInstallFinished(Box::new(result)));
                    });
                }
                Effect::SavePreferences { patch, skipped } => {
                    let save_paths = paths.clone();
                    let setup_tx = tx.clone();
                    file_work.spawn(async move {
                        let path = save_paths.config_file.clone();
                        let result = spawn_file_work(move || {
                            if skipped && !save_paths.config_file.exists() {
                                crate::config::store::write_template(&save_paths)
                            } else {
                                let mut loaded_cfg = if save_paths.config_file.exists() {
                                    crate::config::load(&save_paths)?.config
                                } else {
                                    crate::config::Config::default()
                                };
                                patch.apply_to(&mut loaded_cfg.ui);
                                crate::config::store::save(&save_paths, &loaded_cfg)
                            }
                        })
                        .await
                        .unwrap_or_else(|err| {
                            Err(Diagnostic::new(
                                DiagnosticKind::Internal,
                                "preferences save task panicked",
                                "saving configuration",
                            )
                            .likely_cause(err.to_string()))
                        });
                        let _ = setup_tx.send(Message::PreferencesSaved {
                            path,
                            skipped,
                            result: Box::new(result),
                        });
                    });
                }
                Effect::SetMouseCapture(enabled) => {
                    let _ = guard.set_mouse(enabled);
                }
            }
        }
        // The session's own pause lives in the model, where the key that toggles
        // it is handled; the writer is told about it here.
        if model.history_paused {
            history.pause();
        } else {
            history.resume();
        }

        while file_work.try_join_next().is_some() {}

        // Start and stop each ticker with what it animates, so nothing spins
        // while the client is sitting idle.
        sync_ticker(&activity, model.is_busy_animating());
        sync_ticker(&motion_activity, model.is_in_motion());

        draw(&mut terminal, &mut model, &keymap)?;
        if motion_frame {
            // That frame has been reduced and painted; the next may be sent.
            motion_in_flight.store(false, std::sync::atomic::Ordering::Release);
        }
    }

    Ok(ExitCode::Success)
    }.await;

    // A terminal that is gone, as after a hangup, can fail the next frame before
    // the signal is read. The drafts are kept all the same.
    if result.is_err()
        && let Some(recovery) = recovery.as_mut()
    {
        let _ = recovery.checkpoint(&model.buffers, true);
    }
    while file_work.join_next().await.is_some() {}
    let result = result.and_then(|code| late_file_failure(&mut rx).map_or(Ok(code), Err));
    // The history is a convenience, and a disk that hangs must not hold the quit.
    drop(history_tx);
    let _ = tokio::time::timeout(Duration::from_secs(2), history_worker).await;

    // Dropping the renderer shows the cursor, and prints a failure to do so. When
    // the terminal has gone, standard error can be gone with it, and that print
    // would panic.
    if terminal.show_cursor().is_err() {
        std::mem::forget(terminal);
    }
    install_rx.close();
    let installed = retire_notice_sources(&mut model, &session, &metadata).await;
    shutdown_pending_installs(
        &mut model,
        &mut install_rx,
        pending_installs,
        installed,
        remembered_attempts,
    );
    *exit_notice_counts = model.notice_state.pending;
    input_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    result
}

/// Why a file that the user asked for just before the quit was not written.
///
/// No screen is left to say it, so the command ends with it.
fn late_file_failure(rx: &mut mpsc::UnboundedReceiver<Message>) -> Option<Diagnostic> {
    while let Ok(message) = rx.try_recv() {
        let failure = match message {
            Message::RowsExported(result) => result.err(),
            Message::QuerySaved { result, .. } => result.err(),
            Message::QueryRemoved(result) => result.err(),
            Message::SnippetCaptured { result, .. } => result.err(),
            Message::SnippetRemoved { result, .. } => result.err(),
            Message::PreferencesSaved { result, .. } => result.err(),
            _ => None,
        };
        if failure.is_some() {
            return failure;
        }
    }
    None
}

/// Performs the one-way clipboard write at the already-held terminal boundary.
///
/// The reducer has already made the opt-in, confirmation, and stale-candidate
/// decisions. This helper only writes and flushes the safe OSC 52 sequence, and
/// reports metadata or an I/O error without carrying the result value further.
fn copy_retained_to_terminal<W: Write>(
    writer: &mut W,
    model: &Model,
    payload: &crate::clipboard::ClipboardPayload,
) -> Message {
    if model
        .visible_result()
        .is_some_and(|set| !set.is_available())
    {
        return Message::RetainedDataUnavailable;
    }
    copy_to_terminal(writer, payload)
}

fn copy_to_terminal<W: Write>(
    writer: &mut W,
    payload: &crate::clipboard::ClipboardPayload,
) -> Message {
    let bytes = payload.len();
    let characters = payload.characters();
    match crate::clipboard::write_osc52(writer, payload) {
        Ok(()) => Message::ClipboardSent { bytes, characters },
        Err(error) => Message::ClipboardFailed(Box::new(
            Diagnostic::new(
                DiagnosticKind::Internal,
                "could not send the selected value through the terminal",
                "copying a result value through the terminal",
            )
            .likely_cause(error.to_string())
            .next_action("check terminal output, or use an explicit file export"),
        )),
    }
}

/// Runs work on files on a thread of its own.
///
/// It never uses the session, and whoever awaits it reports a panic, so the
/// connection is not given up for one.
fn spawn_file_work<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> tokio::task::JoinHandle<T> {
    tokio::task::spawn_blocking(move || crate::ui::terminal::reports_its_own_panic(work))
}

/// Without its keys the client can do nothing more, not even quit.
fn input_stopped(recovery: bool) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Internal,
        "the client stopped reading the keyboard, so it ended",
        "reading the keyboard",
    )
    .likely_cause("a fault in the client, or a terminal that can no longer be read")
    .next_action(if recovery {
        "start it again; it offers the text that was in the editor"
    } else {
        "start it again; the text in the editor is lost, because this session keeps no recovery copy"
    })
}

/// Tells the event loop when the thread that reads the keys ends without being
/// asked to: it panicked, or the terminal gave an error instead of a key.
struct InputWatch {
    tx: mpsc::UnboundedSender<Message>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for InputWatch {
    fn drop(&mut self) {
        if !self.stop.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = self.tx.send(Message::InputStopped);
        }
    }
}

/// Serialized local history disk work dispatched off the interactive UI thread.
enum HistoryWork {
    Load(crate::history::History),
    Record {
        history: crate::history::History,
        entry: crate::history::Entry,
    },
}

/// Runs history loads and recordings in FIFO order on blocking worker threads.
fn spawn_history_worker(
    tx: mpsc::UnboundedSender<Message>,
    error_tx: mpsc::UnboundedSender<Diagnostic>,
) -> (
    mpsc::UnboundedSender<HistoryWork>,
    tokio::task::JoinHandle<()>,
) {
    let (work_tx, mut work_rx) = mpsc::unbounded_channel::<HistoryWork>();
    let handle = tokio::spawn(async move {
        while let Some(work) = work_rx.recv().await {
            match work {
                HistoryWork::Load(history) => {
                    let entries =
                        spawn_file_work(move || history.recent(crate::history::IN_MEMORY_LIMIT))
                            .await
                            .unwrap_or_else(|error| {
                                Err(Diagnostic::new(
                                    DiagnosticKind::Internal,
                                    "Could not read the history.",
                                    "reading the history",
                                )
                                .likely_cause(error.to_string()))
                            })
                            .unwrap_or_else(|error| {
                                let _ = error_tx.send(error);
                                Vec::new()
                            });
                    let _ = tx.send(Message::HistoryLoaded(entries));
                }
                HistoryWork::Record { history, entry } => {
                    let (entry, recorded) =
                        spawn_file_work(move || record_history_entry(&history, entry))
                            .await
                            .unwrap_or((None, crate::history::Recorded::Failed));
                    let _ = tx.send(Message::HistoryRecorded {
                        entry: Box::new(entry),
                        recorded,
                    });
                }
            }
        }
    });
    (work_tx, handle)
}

/// Schedules a due crash-recovery checkpoint on a blocking thread so `fsync`
/// and atomic rename never stall the interactive UI loop.
fn schedule_recovery_checkpoint(
    recovery: &mut RecoverySession,
    buffers: &crate::buffer::BufferManager,
    error_tx: &mpsc::UnboundedSender<Diagnostic>,
) {
    if let Some(pending) = recovery.prepare_checkpoint(buffers, false) {
        let error_tx = error_tx.clone();
        let writing = spawn_file_work(move || pending.write());
        tokio::spawn(async move {
            let written = writing.await.unwrap_or_else(|_| {
                Err(Diagnostic::new(
                    DiagnosticKind::Internal,
                    "Could not write the recovery copy of your text.",
                    "keeping the drafts for the next start",
                )
                .likely_cause("a fault in the client"))
            });
            if let Err(error) = written {
                let _ = error_tx.send(error);
            }
        });
    }
}

/// Builds a history entry from the current model connection context.
fn build_history_entry(
    model: &Model,
    sql: &str,
    outcome: crate::history::Outcome,
    elapsed: Duration,
) -> Option<crate::history::Entry> {
    let info = model.connection.info()?;
    Some(crate::history::Entry::now(
        &info.target,
        &info.database,
        &model.environment().label(),
        sql,
        outcome,
        elapsed,
    ))
}

/// Offers a statement to the history and reports what was kept.
///
/// A history that cannot be written must not stop anyone working, so a failure
/// here is swallowed after the fact is recorded: the statement already ran.
fn record_history_entry(
    history: &crate::history::History,
    entry: crate::history::Entry,
) -> (Option<crate::history::Entry>, crate::history::Recorded) {
    match history.record(&entry) {
        Ok(recorded) if recorded.was_written() => (Some(entry), recorded),
        Ok(recorded) => (None, recorded),
        // A history that cannot be written must not stop anyone working. The
        // statement already ran; what is lost is the record of it.
        Err(_) => (None, crate::history::Recorded::Failed),
    }
}

/// Emits a frame of elapsed time while there is something to animate.
fn spawn_ticker(
    tx: mpsc::UnboundedSender<Message>,
    mut activity: tokio::sync::watch::Receiver<Option<std::time::Instant>>,
) {
    tokio::spawn(async move {
        loop {
            let started = *activity.borrow_and_update();
            match started {
                Some(started) => {
                    let message = Message::Tick {
                        running_for: Some(started.elapsed()),
                    };
                    if tx.send(message).is_err() {
                        return;
                    }
                    tokio::time::sleep(TICK).await;
                }
                // Nothing is happening: sleep until it does, rather than
                // waking up to discover that again.
                None => {
                    if activity.changed().await.is_err() {
                        return;
                    }
                }
            }
        }
    });
}

/// Starts a ticker when its animation begins and stops it when it ends.
///
/// The start instant is taken now, so a ticker that was asleep never reports
/// the time it spent asleep as elapsed.
fn sync_ticker(activity: &tokio::sync::watch::Sender<Option<std::time::Instant>>, wanted: bool) {
    let running = activity.borrow().is_some();
    if wanted && !running {
        let _ = activity.send(Some(std::time::Instant::now()));
    } else if !wanted && running {
        let _ = activity.send(None);
    }
}

/// Emits motion frames while a short transition is active.
///
/// Each frame carries the time since the previous one was sent, or since the
/// ticker was woken for the first, so the motion clock only advances while
/// something is moving. A change to the activity, whether a stop or a fresh
/// start, is re-read before the next frame is sent.
///
/// While the previous frame is still being reduced and painted, `in_flight` is
/// set and the ticker sends nothing. It also keeps the time of the last frame
/// it did send, so the next frame carries every millisecond that passed. A
/// slow terminal therefore sees fewer frames, never a queue of them ahead of
/// its keys, and every transition still ends on time.
fn spawn_motion_ticker(
    tx: mpsc::UnboundedSender<Message>,
    mut activity: tokio::sync::watch::Receiver<Option<std::time::Instant>>,
    in_flight: Arc<std::sync::atomic::AtomicBool>,
) {
    tokio::spawn(async move {
        loop {
            let started = *activity.borrow_and_update();
            let Some(mut last) = started else {
                if activity.changed().await.is_err() {
                    return;
                }
                continue;
            };
            loop {
                tokio::time::sleep(crate::ui::motion::FRAME_INTERVAL).await;
                match activity.has_changed() {
                    Ok(false) => {}
                    Ok(true) => break,
                    Err(_) => return,
                }
                if in_flight.swap(true, std::sync::atomic::Ordering::AcqRel) {
                    continue;
                }
                let now = std::time::Instant::now();
                let message = Message::MotionFrame {
                    elapsed: now.saturating_duration_since(last),
                };
                if tx.send(message).is_err() {
                    return;
                }
                last = now;
            }
        }
    });
}

/// Returns whether the input target needs a fresh frame after an epoch change.
fn update_epoch_before_input(model: &mut Model, epoch: u64, input: &Message) -> bool {
    let previous = matches!(input, Message::Action(crate::app::Action::Activate))
        .then(|| completion_selection(model));
    let previous_pointer_menu = completion_menu_at_pointer(model, input).cloned();
    let previous_palette_control = palette_open_at_pointer(model, input);
    update(model, Message::UserSqlEpoch(epoch));
    previous.is_some_and(|selection| selection != completion_selection(model))
        || previous_pointer_menu.as_ref() != completion_menu_at_pointer(model, input)
        || previous_palette_control != palette_open_at_pointer(model, input)
}

fn palette_open_at_pointer(model: &Model, input: &Message) -> bool {
    use crate::app::message::{MouseButton, MouseKind, MouseModifiers};
    use crate::ui::widgets::{Region, region_at};

    let Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left),
        column,
        row: 0,
        modifiers,
        ..
    } = input
    else {
        return false;
    };
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    *modifiers == MouseModifiers::default()
        && region_at(model, area, *column, 0) == Some(Region::PaletteOpen)
}

fn completion_menu_at_pointer<'a>(
    model: &'a Model,
    input: &Message,
) -> Option<&'a crate::app::completion::CompletionMenu> {
    use crate::app::message::{MouseButton, MouseKind};
    use crate::ui::widgets::{Region, region_at};

    let menu = model.completion.menu.as_ref()?;
    let Message::Mouse {
        kind: MouseKind::Down(MouseButton::Left) | MouseKind::ScrollUp | MouseKind::ScrollDown,
        column,
        row,
        modifiers,
        ..
    } = input
    else {
        return None;
    };
    if modifiers.shift || modifiers.control || modifiers.alt {
        return None;
    }
    let area = ratatui::layout::Rect::new(0, 0, model.size.0, model.size.1);
    matches!(
        region_at(model, area, *column, *row),
        Some(Region::CompletionCandidate { .. } | Region::CompletionChrome { .. })
    )
    .then_some(menu)
}

fn completion_selection(
    model: &Model,
) -> Option<(
    usize,
    Option<crate::query::completion::Candidate>,
    std::ops::Range<usize>,
)> {
    let menu = model.completion.menu.as_ref()?;
    Some((
        menu.selected,
        menu.selected_candidate().cloned(),
        menu.result.replacement.clone(),
    ))
}

fn reduce_terminal_input<B: ratatui::backend::Backend>(
    terminal: &ratatui::Terminal<B>,
    model: &mut Model,
    message: Message,
) -> Result<Vec<Effect>, Diagnostic> {
    reduce_input_with_size(model, message, || {
        terminal.size().map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                "could not read the terminal size",
                "preparing interactive input",
            )
            .likely_cause(err.to_string())
        })
    })
}

/// Sending and navigation use current backend geometry, not an initial default
/// or a queued resize that may already be stale. Recovery and theme keys need no size.
fn reduce_input_with_size(
    model: &mut Model,
    message: Message,
    read_size: impl FnOnce() -> Result<ratatui::layout::Size, Diagnostic>,
) -> Result<Vec<Effect>, Diagnostic> {
    match message {
        Message::Action(
            action @ (crate::app::Action::Quit
            | crate::app::Action::Cancel
            | crate::app::Action::Dismiss
            | crate::app::Action::SwitchTheme),
        ) => Ok(update(model, Message::Action(action))),
        Message::Action(action) => {
            let size = read_size()?;
            Ok(update(
                model,
                Message::InputAtSize {
                    action,
                    columns: size.width,
                    rows: size.height,
                },
            ))
        }
        Message::Resized(..) => {
            // The current backend replaces an older event's dimensions.
            let size = read_size()?;
            synchronize_model_size(model, size.width, size.height);
            Ok(Vec::new())
        }
        Message::Pasted(_)
            if model.palette.is_some()
                || model
                    .name_prompt
                    .as_ref()
                    .is_some_and(crate::app::model::NamePrompt::requires_usable_geometry) =>
        {
            let size = read_size()?;
            synchronize_model_size(model, size.width, size.height);
            Ok(update(model, message))
        }
        Message::Mouse { kind, .. } => {
            use crate::app::message::{MouseButton, MouseKind};

            let size = read_size()?;
            let resized = model.size != (size.width, size.height);
            let palette_position_changed = resized
                && model.palette.is_some()
                && matches!(
                    kind,
                    MouseKind::Down(MouseButton::Left)
                        | MouseKind::ScrollUp
                        | MouseKind::ScrollDown
                );
            let name_prompt_moved = resized
                && kind == MouseKind::Down(MouseButton::Left)
                && model
                    .name_prompt
                    .as_ref()
                    .is_some_and(crate::app::model::NamePrompt::requires_usable_geometry);
            let previously_hit_completion =
                resized && completion_menu_at_pointer(model, &message).is_some();
            let previously_hit_palette_control =
                resized && palette_open_at_pointer(model, &message);
            synchronize_model_size(model, size.width, size.height);
            if palette_position_changed
                || name_prompt_moved
                || resized
                    && (previously_hit_palette_control
                        || palette_open_at_pointer(model, &message)
                        || previously_hit_completion
                        || completion_menu_at_pointer(model, &message).is_some())
            {
                return Ok(Vec::new());
            }
            Ok(update(model, message))
        }
        message => Ok(update(model, message)),
    }
}

fn synchronize_model_size(model: &mut Model, columns: u16, rows: u16) {
    if model.size != (columns, rows) {
        // Use the reducer's resize transition so review state and any future
        // geometry-dependent state invalidate through the same pure boundary.
        let effects = update(model, Message::Resized(columns, rows));
        debug_assert!(effects.is_empty(), "resize is a local state transition");
    }
}

fn draw<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    model: &mut Model,
    keymap: &Keymap,
) -> Result<(), Diagnostic> {
    terminal
        .draw(|frame| {
            let area = frame.area();
            synchronize_model_size(model, area.width, area.height);
            layout::render(model, keymap, area, frame.buffer_mut());
        })
        .map(|_| ())
        .map_err(|err| {
            Diagnostic::new(
                DiagnosticKind::Internal,
                "could not draw the interface",
                "rendering",
            )
            .likely_cause(err.to_string())
        })
}

fn refresh_idle_frame<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    model: &mut Model,
    keymap: &Keymap,
    messages: &mpsc::UnboundedReceiver<Message>,
    notices_changed: bool,
) -> Result<(), Diagnostic> {
    // Let a queued event reach its normal geometry checks. At idle, a size
    // probe can recover a missed resize notification through the usual draw.
    if notices_changed
        || (messages.is_empty()
            && terminal
                .size()
                .is_ok_and(|size| model.size != (size.width, size.height)))
    {
        draw(terminal, model, keymap)?;
    }
    Ok(())
}

/// Reads input on its own thread so a slow key never blocks rendering.
fn spawn_input_thread(
    tx: mpsc::UnboundedSender<Message>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    keymap: &Keymap,
    filter_late_osc11: bool,
) {
    let keymap = keymap.clone();
    let watch = InputWatch {
        tx: tx.clone(),
        stop: Arc::clone(&stop),
    };
    std::thread::spawn(move || {
        let _watch = watch;
        crate::ui::terminal::reports_its_own_panic(|| {
            read_input(&tx, &stop, &keymap, filter_late_osc11);
        });
    });
}

fn read_input(
    tx: &mpsc::UnboundedSender<Message>,
    stop: &std::sync::atomic::AtomicBool,
    keymap: &Keymap,
    filter_late_osc11: bool,
) {
    let mouse_clock = std::time::Instant::now();
    let mut filter = crate::ui::terminal::Osc11LateReplyFilter::new(filter_late_osc11);
    while !stop.load(std::sync::atomic::Ordering::SeqCst) {
        match event::poll(INPUT_POLL) {
            Ok(true) => match event::read() {
                Ok(Event::Key(key)) => {
                    for k in filter.process_key(key) {
                        if let Some(action) = keymap.resolve(&k)
                            && tx.send(Message::Action(action)).is_err()
                        {
                            return;
                        }
                    }
                }
                Ok(Event::Resize(columns, rows)) => {
                    for k in filter.flush() {
                        if let Some(action) = keymap.resolve(&k)
                            && tx.send(Message::Action(action)).is_err()
                        {
                            return;
                        }
                    }
                    if tx.send(Message::Resized(columns, rows)).is_err() {
                        return;
                    }
                }
                // Record when the terminal reported the pointer event.
                // A busy renderer may consume the report later.
                Ok(Event::Mouse(mouse)) => {
                    let observed_at = mouse_clock.elapsed();
                    for k in filter.flush() {
                        if let Some(action) = keymap.resolve(&k)
                            && tx.send(Message::Action(action)).is_err()
                        {
                            return;
                        }
                    }
                    let message = Message::Mouse {
                        kind: mouse_kind(mouse.kind),
                        column: mouse.column,
                        row: mouse.row,
                        modifiers: mouse_modifiers(mouse.modifiers),
                        observed_at: Some(observed_at),
                    };
                    if tx.send(message).is_err() {
                        return;
                    }
                }
                Ok(Event::Paste(text)) => {
                    for k in filter.flush() {
                        if let Some(action) = keymap.resolve(&k)
                            && tx.send(Message::Action(action)).is_err()
                        {
                            return;
                        }
                    }
                    if tx.send(Message::Pasted(text)).is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                Err(_) => return,
            },
            Ok(false) => {
                if filter.is_buffering() {
                    for k in filter.flush() {
                        if let Some(action) = keymap.resolve(&k)
                            && tx.send(Message::Action(action)).is_err()
                        {
                            return;
                        }
                    }
                }
            }
            Err(_) => return,
        }
    }
}

/// Translates a terminal mouse action into the application's vocabulary.
fn mouse_kind(kind: event::MouseEventKind) -> crate::app::message::MouseKind {
    use crate::app::message::{MouseButton, MouseKind};
    use crossterm::event::{MouseButton as TerminalButton, MouseEventKind};
    let translate = |button: TerminalButton| match button {
        TerminalButton::Left => MouseButton::Left,
        TerminalButton::Right => MouseButton::Right,
        TerminalButton::Middle => MouseButton::Middle,
    };
    match kind {
        MouseEventKind::Down(button) => MouseKind::Down(translate(button)),
        MouseEventKind::Up(button) => MouseKind::Up(translate(button)),
        MouseEventKind::Drag(button) => MouseKind::Drag(translate(button)),
        MouseEventKind::Moved => MouseKind::Moved,
        MouseEventKind::ScrollDown => MouseKind::ScrollDown,
        MouseEventKind::ScrollUp => MouseKind::ScrollUp,
        MouseEventKind::ScrollLeft => MouseKind::ScrollLeft,
        MouseEventKind::ScrollRight => MouseKind::ScrollRight,
    }
}

/// Translates terminal modifier bits into the application's mouse modifiers.
fn mouse_modifiers(modifiers: event::KeyModifiers) -> crate::app::message::MouseModifiers {
    crate::app::message::MouseModifiers {
        shift: modifiers.contains(event::KeyModifiers::SHIFT),
        control: modifiers.contains(event::KeyModifiers::CONTROL),
        alt: modifiers.contains(event::KeyModifiers::ALT),
    }
}

/// The signals that ask the whole client to end: SIGTERM, SIGINT and SIGHUP.
///
/// Ctrl+C typed in the client is not one of them. The terminal is in raw mode, so
/// it arrives as a key and keeps its own meaning. A SIGINT comes from outside.
#[cfg(unix)]
#[derive(Debug)]
struct Termination {
    terminate: tokio::signal::unix::Signal,
    interrupt: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Termination {
    fn register() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }

    /// Waits for the first of them.
    async fn recv(&mut self) -> Option<()> {
        tokio::select! {
            signal = self.terminate.recv() => signal,
            signal = self.interrupt.recv() => signal,
            signal = self.hangup.recv() => signal,
        }
    }
}

/// Registers termination before acquisition, while the runtime is entered but
/// does not need to have polled its driver or any spawned task.
#[cfg(unix)]
fn prepare_terminal<G>(
    runtime: &tokio::runtime::Runtime,
    acquire: impl FnOnce() -> Result<G, Diagnostic>,
) -> Result<(G, Termination), Diagnostic> {
    let _entered = runtime.enter();
    register_then_acquire(Termination::register, acquire)
}

/// The constructor boundary keeps a registration failure ahead of every
/// terminal side effect without adding an application flag or signal mode.
#[cfg(unix)]
fn register_then_acquire<G>(
    register: impl FnOnce() -> std::io::Result<Termination>,
    acquire: impl FnOnce() -> Result<G, Diagnostic>,
) -> Result<(G, Termination), Diagnostic> {
    let termination = register().map_err(|error| {
        Diagnostic::new(
            DiagnosticKind::Internal,
            "could not prepare signal handling",
            "opening the interactive client",
        )
        .likely_cause(error.to_string())
        .next_action("check operating system signal support, or use --plain")
    })?;
    let guard = acquire()?;
    Ok((guard, termination))
}

/// Routes Unix termination to cleanup regardless of the active input surface.
/// Windows retains its existing Ctrl+C receiver.
fn spawn_signal_watcher(tx: mpsc::UnboundedSender<Message>, #[cfg(unix)] mut term: Termination) {
    #[cfg(unix)]
    tokio::spawn(async move {
        if term.recv().await.is_some() {
            let _ = tx.send(Message::TerminalTermination);
        }
    });
    #[cfg(not(unix))]
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            let _ = tx.send(Message::InterruptSignal);
        }
    });
}

/// The connecting stage the runtime can truthfully name for a target.
///
/// A target that requires encryption is negotiating TLS during the connect;
/// anything else is the ordinary server handshake. `Prefer` may or may not
/// negotiate TLS, so it is named as the broader server handshake rather than
/// claiming an encryption step that might not happen.
pub(crate) fn connecting_step_for(
    sslmode: crate::connection::SslMode,
) -> crate::app::model::ConnectingStep {
    use crate::app::model::ConnectingStep;
    use crate::connection::SslMode;
    match sslmode {
        SslMode::Require | SslMode::VerifyCa | SslMode::VerifyFull => ConnectingStep::TlsHandshake,
        SslMode::Disable | SslMode::Prefer => ConnectingStep::ServerHandshake,
    }
}

fn spawn_connect(
    tx: mpsc::UnboundedSender<Message>,
    install_tx: mpsc::Sender<SessionInstall>,
    target: Arc<ConnectionTarget>,
    config: Config,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request: u64,
) {
    tokio::spawn(async move {
        let timeout = Duration::from_millis(config.query.statement_timeout_ms);
        if !connection_generation_is_current(&generation, request) {
            return;
        }
        // The runtime reports the stage it can honestly observe: opening the
        // session. A target that requires encryption is negotiating TLS on the
        // way, so that is the stage named; a plain target names the server
        // handshake. Resolution and credential work already happened before the
        // terminal was taken, so they are not re-run or shown as done here.
        let _ = tx.send(connection_message(
            request,
            Message::TargetClassified(target.environment.clone()),
        ));
        let _ = tx.send(connection_message(
            request,
            Message::ConnectingStep {
                step: connecting_step_for(target.sslmode),
                target: target.safe_display(),
            },
        ));
        let reported = session::connect_reported(&target, timeout).await;
        send_attempt_notice(
            &tx,
            request,
            crate::app::model::NoticeSource::User,
            &reported.notice_report,
        );
        match reported.value {
            Ok(opened) => {
                let info = opened.info().clone();
                let held_back = opened.held_back();
                let metadata_target = Arc::new(target.for_endpoint(opened.connected_endpoint()));
                if !connection_generation_is_current(&generation, request) {
                    return;
                }
                if !request_session_install(
                    &install_tx,
                    opened,
                    crate::app::model::NoticeSource::User,
                    request,
                )
                .await
                {
                    return;
                }
                if !connection_generation_is_current(&generation, request) {
                    return;
                }
                let _ = tx.send(connection_message(
                    request,
                    Message::Connected(Box::new(info)),
                ));
                if !held_back.is_empty() {
                    send_connection_message(&tx, request, Message::SettingsHeldBack(held_back));
                }
                let _ = tx.send(connection_message(
                    request,
                    Message::MetadataConnection(crate::app::model::MetadataLink::Opening),
                ));
                spawn_metadata_connect(
                    tx,
                    install_tx,
                    metadata_target,
                    timeout,
                    generation,
                    request,
                );
            }
            Err(diagnostic) => {
                if !connection_generation_is_current(&generation, request) {
                    return;
                }
                let _ = tx.send(connection_message(
                    request,
                    Message::ConnectionFailed(Box::new(diagnostic)),
                ));
            }
        }
    });
}

/// What the command line asked for, so that the picker can lead back to it.
#[derive(Clone)]
struct KeptFlags {
    /// The address as it was typed. It may hold a password, so nothing but a new
    /// connection reads it, and it is wiped when it is dropped.
    address: Option<secrecy::SecretString>,
    /// Every connection flag as it was typed.
    typed: ConnectionOptions,
    /// The classification and `--read-only`, for when a profile or the default settings
    /// lead back to the target they were given for.
    options: ConnectionOptions,
    endpoints: Vec<crate::connection::Endpoint>,
    database: String,
}

impl KeptFlags {
    fn new(target: Option<&str>, typed: &ConnectionOptions, started: &ConnectionTarget) -> Self {
        let named = target.and_then(|text| text.strip_prefix('@'));
        Self {
            address: target.map(secrecy::SecretString::from),
            typed: typed.clone(),
            options: ConnectionOptions {
                profile: named.map(str::to_owned).or_else(|| typed.profile.clone()),
                environment: typed.environment.clone(),
                read_only: typed.read_only,
                ..ConnectionOptions::default()
            },
            endpoints: started.endpoints.clone(),
            database: started.database.clone(),
        }
    }

    /// Whether neither an address nor a flag said where to connect.
    fn names_no_server(&self) -> bool {
        self.address.is_none() && self.typed.host.is_none() && self.typed.profile.is_none()
    }

    /// Whether the choice alone leads to that server and database. A service file can
    /// change while the workbench is open, so each choice asks again.
    fn lead_back(&self, config: &Config, env: &EnvSnapshot) -> bool {
        crate::cli::resolve_target_and_profile(None, &self.options, config)
            .and_then(|(target, args)| {
                crate::connection::resolve(target, &args, env, &config.connection)
            })
            .is_ok_and(|again| self.is_same_place(&again))
    }

    fn is_same_place(&self, again: &ConnectionTarget) -> bool {
        again.endpoints == self.endpoints && again.database == self.database
    }

    /// Resolves the command line again, as a new start would. A password is asked for
    /// unless the address, the environment or a password file still has it.
    fn resolve_again(
        &self,
        config: &Config,
        env: &EnvSnapshot,
    ) -> Result<ConnectionTarget, Diagnostic> {
        let address = self
            .address
            .as_ref()
            .map(secrecy::ExposeSecret::expose_secret);
        let (requested, args) =
            crate::cli::resolve_target_and_profile(address, &self.typed, config)?;
        let target = crate::connection::resolve(requested, &args, env, &config.connection)?;
        if self.is_same_place(&target) {
            return Ok(target);
        }
        // The picker showed the first place, and the classification was given for it.
        Err(Diagnostic::new(
            DiagnosticKind::Config,
            "what you started with now leads to another server or database",
            "connecting again as started",
        )
        .likely_cause("a connection service file changed since the start")
        .next_action("save your text, quit, and start again with the address you want"))
    }
}

/// What a picker choice connects with. Another profile speaks for itself.
fn picked_options(
    profile: Option<String>,
    kept: Option<&KeptFlags>,
    config: &Config,
    env: &EnvSnapshot,
) -> ConnectionOptions {
    match kept {
        Some(kept) if kept.options.profile == profile && kept.lead_back(config, env) => {
            kept.options.clone()
        }
        _ => ConnectionOptions {
            profile,
            ..ConnectionOptions::default()
        },
    }
}

/// One choice in the connection picker.
enum RouteChoice {
    /// A named profile, or the default settings.
    Profile(Option<String>),
    /// The address and flags of the command line.
    AsStarted,
}

/// Resolves one picker choice through the same profile and credential routes as
/// the command line. This runs in an async task because a cloud provider may
/// need to start a process or wait for its configured timeout.
async fn prepare_chosen_target(
    choice: RouteChoice,
    kept: Option<&KeptFlags>,
    config: &Config,
) -> Result<ConnectionTarget, Diagnostic> {
    let env = EnvSnapshot::from_process();
    match (choice, kept) {
        (RouteChoice::Profile(profile), _) => {
            let chosen = picked_options(profile, kept, config, &env);
            prepare_profile_target_in(&chosen, config, &env).await
        }
        (RouteChoice::AsStarted, Some(kept)) => {
            with_credential(kept.resolve_again(config, &env)?, config).await
        }
        // The picker offers it only to a session that started with a target.
        (RouteChoice::AsStarted, None) => Err(Diagnostic::new(
            DiagnosticKind::Internal,
            "this session did not start with an address",
            "connecting again as started",
        )),
    }
}

/// Connects one profile or the default settings, with the environment passed in.
///
/// Tests supply a fixed snapshot so resolution never reads the machine's own
/// `PGPASSWORD` or password file. Hosted Windows runners ship `PGPASSWORD` set
/// for their preinstalled PostgreSQL, which made a no-password assertion fail
/// for reasons that had nothing to do with the profile under test.
async fn prepare_profile_target_in(
    chosen: &ConnectionOptions,
    config: &Config,
    env: &EnvSnapshot,
) -> Result<ConnectionTarget, Diagnostic> {
    let (requested, args) = crate::cli::resolve_target_and_profile(None, chosen, config)?;
    let target = crate::connection::resolve(requested, &args, env, &config.connection)?;
    with_credential(target, config).await
}

/// Fetches a fresh token where a cloud provider supplies the credential.
async fn with_credential(
    target: ConnectionTarget,
    config: &Config,
) -> Result<ConnectionTarget, Diagnostic> {
    if target.auth.is_none() {
        return Ok(target);
    }
    let providers = crate::cli::auth_providers(config)?;
    crate::connection::cloud::authenticate(target, &providers)
        .await
        .map_err(|error| *error)
}

fn connection_generation_is_current(
    generation: &std::sync::atomic::AtomicU64,
    request: u64,
) -> bool {
    generation.load(std::sync::atomic::Ordering::SeqCst) == request
}

/// Installs the resolved target used by a later reconnect.
/// Check identity while holding the slot, since acquiring it may yield.
async fn install_connection_target(
    slot: &tokio::sync::RwLock<Option<Arc<ConnectionTarget>>>,
    target: Arc<ConnectionTarget>,
    generation: &std::sync::atomic::AtomicU64,
    request: u64,
) -> bool {
    let mut held = slot.write().await;
    if !connection_generation_is_current(generation, request) {
        return false;
    }
    *held = Some(target);
    true
}

/// Wraps a server-bound result before it enters the shared application queue.
///
/// The atomic check in a worker prevents unnecessary work after a switch. The
/// envelope is the stronger boundary: it also rejects a result that won a race
/// with the switch and was queued before the reducer saw the profile choice.
fn connection_message(generation: u64, message: Message) -> Message {
    Message::ForConnection {
        generation,
        message: Box::new(message),
    }
}

/// Queues an asynchronous connection outcome with its source identity.
/// A pre-send generation check cannot protect a message already in the queue.
fn send_connection_message(tx: &mpsc::UnboundedSender<Message>, generation: u64, message: Message) {
    let _ = tx.send(connection_message(generation, message));
}

/// The connection generation a server-bound worker belongs to.
struct ConnectionScope {
    generation: Arc<std::sync::atomic::AtomicU64>,
    request: u64,
}

impl ConnectionScope {
    fn is_current(&self) -> bool {
        connection_generation_is_current(&self.generation, self.request)
    }
}

/// Opens the connection the object tree reads on.
///
/// The target is the one that was already resolved, cloned rather than derived
/// again: the same host, the same credential route, the same TLS outcome. Two
/// things are changed on purpose, and both are visible on the server:
///
/// - the `application_name` says which connection this is, so someone reading
///   `pg_stat_activity` can tell the tree from the query;
/// - the session is asked to be read-only, because reading the catalogue is all
///   it ever does.
///
/// Failing to open it is not a failure of the session. The tree falls back to
/// the connection that is already there and says which one it is using, because
/// a server with a connection limit is a real place and this is a second
/// connection to it.
///
/// The caller says [`crate::app::model::MetadataLink::Opening`] when the tree waits for it
/// to be read for the first time. A new one in place of one that ended leaves the tree as
/// the person arranged it.
fn spawn_metadata_connect(
    tx: mpsc::UnboundedSender<Message>,
    install_tx: mpsc::Sender<SessionInstall>,
    target: Arc<ConnectionTarget>,
    timeout: Duration,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request: u64,
) {
    tokio::spawn(async move {
        let target = target.for_object_tree();
        // It only reads the catalogue, so its settings are worth nothing to it
        // that would justify leaving them for another client of a proxy.
        let reported = session::connect_holding_back(&target, timeout).await;
        send_attempt_notice(
            &tx,
            request,
            crate::app::model::NoticeSource::Metadata,
            &reported.notice_report,
        );
        let link = match reported.value {
            Ok(opened) => {
                if !connection_generation_is_current(&generation, request) {
                    return;
                }
                if !request_session_install(
                    &install_tx,
                    opened,
                    crate::app::model::NoticeSource::Metadata,
                    request,
                )
                .await
                {
                    return;
                }
                if !connection_generation_is_current(&generation, request) {
                    return;
                }
                crate::app::model::MetadataLink::Dedicated
            }
            Err(diagnostic) => crate::app::model::MetadataLink::Unavailable(diagnostic.headline),
        };
        if !connection_generation_is_current(&generation, request) {
            return;
        }
        // The initial read prefers the dedicated connection as soon as its
        // opening attempt completes. The query connection is already usable.
        send_connection_message(&tx, request, Message::MetadataConnection(link));
    });
}

fn track_workbench_job(
    active: &mut Option<(JobId, StatementCancellation)>,
    job: JobId,
) -> StatementCancellation {
    let cancellation = StatementCancellation::new();
    *active = Some((job, cancellation.clone()));
    cancellation
}

fn spawn_execute(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    job: JobId,
    statement: (String, Option<crate::query::ParameterBindings>),
    row_cap: usize,
    scope: ConnectionScope,
    cancellation: StatementCancellation,
) {
    tokio::spawn(async move {
        if !scope.is_current() {
            return;
        }
        let opened = slot.read().await.clone();
        let Some(session) = opened else {
            return;
        };
        if !scope.is_current() {
            return;
        }
        let (sql, parameters) = statement;
        let execution = session
            .execute_cancellable_for_workbench(
                &sql,
                parameters.as_ref(),
                row_cap,
                job,
                &cancellation,
            )
            .await;
        if !scope.is_current() {
            return;
        }
        let Some(execution) = execution else {
            send_connection_message(&tx, scope.request, Message::CancelledBeforeSubmission(job));
            return;
        };
        send_operation_notice(&tx, &session, &execution.notice_report);
        send_connection_message(
            &tx,
            scope.request,
            Message::ExecutionFinished(Box::new(execution)),
        );
    });
}

fn spawn_explain(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    job: JobId,
    sql: String,
    analyzed: bool,
    scope: ConnectionScope,
    cancellation: StatementCancellation,
) {
    tokio::spawn(async move {
        if !scope.is_current() {
            return;
        }
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            let _ = tx.send(connection_message(
                scope.request,
                Message::PlanFinished(Box::new(crate::app::PlanExecution {
                    notice_report: NoticeReport::default(),
                    job,
                    analyzed,
                    elapsed: Duration::ZERO,
                    transaction: crate::query::result::TransactionState::Unknown,
                    result: Err(Diagnostic::new(
                        DiagnosticKind::Connection,
                        "the connection was unavailable while reading the query plan",
                        "reading a structured query plan",
                    )
                    .next_action("reconnect before asking for a plan")),
                    connection_lost: true,
                })),
            ));
            return;
        };
        let started = std::time::Instant::now();
        let reported = session
            .explain_cancellable_for_workbench(&sql, analyzed, &cancellation)
            .await;
        let Some(reported) = reported else {
            if scope.is_current() {
                send_connection_message(
                    &tx,
                    scope.request,
                    Message::CancelledBeforeSubmission(job),
                );
            }
            return;
        };
        let result = match reported.value.result {
            Ok(json) => crate::query::PlanDocument::parse(&json, analyzed).map_err(|error| {
                Diagnostic::new(
                    DiagnosticKind::Query,
                    "the server returned a plan the client could not read",
                    "reading a structured query plan",
                )
                .likely_cause(error.to_string())
                .next_action(
                    "run the statement normally, or inspect the plan with PostgreSQL tools",
                )
            }),
            Err(error) => Err(error),
        };
        let connection_lost = reported.value.connection_lost;
        let transaction = reported.value.transaction;
        if !scope.is_current() {
            return;
        }
        send_operation_notice(&tx, &session, &reported.notice_report);
        let _ = tx.send(connection_message(
            scope.request,
            Message::PlanFinished(Box::new(crate::app::PlanExecution {
                notice_report: reported.notice_report,
                job,
                analyzed,
                elapsed: started.elapsed(),
                transaction,
                result,
                connection_lost,
            })),
        ));
    });
}

fn spawn_cancel(
    tx: mpsc::UnboundedSender<Message>,
    cancellation: StatementCancellation,
    job: JobId,
    scope: ConnectionScope,
) {
    tokio::spawn(async move {
        if !scope.is_current() {
            return;
        }
        let outcome = cancellation.request_cancel().await;
        if scope.is_current() {
            let message = match outcome {
                Ok(()) => Message::CancellationDelivered(job),
                Err(diagnostic) => Message::CancellationFailed {
                    job,
                    diagnostic: Box::new(diagnostic),
                },
            };
            send_connection_message(&tx, scope.request, message);
        }
    });
}

/// Connection selection and admission for the object tree and its completion snapshot.
struct CatalogueRoute {
    query: SessionSlot,
    dedicated: SessionSlot,
    scope: ConnectionScope,
}

impl CatalogueRoute {
    fn new(
        query: &SessionSlot,
        dedicated: &SessionSlot,
        generation: &Arc<std::sync::atomic::AtomicU64>,
    ) -> Self {
        Self {
            query: Arc::clone(query),
            dedicated: Arc::clone(dedicated),
            scope: ConnectionScope {
                generation: Arc::clone(generation),
                request: generation.load(std::sync::atomic::Ordering::SeqCst),
            },
        }
    }

    fn owns(&self, connection: &InstalledSession) -> bool {
        self.scope.is_current()
            && connection.generation == self.scope.request
            && !connection.retired.load(std::sync::atomic::Ordering::SeqCst)
    }

    async fn read<T>(
        &self,
        read: impl AsyncFnOnce(&Session) -> T,
    ) -> Option<Result<T, CatalogueDeferral>> {
        if !self.scope.is_current() {
            return None;
        }
        let dedicated = self.dedicated.read().await.clone();
        if let Some(session) =
            dedicated.filter(|session| self.owns(session) && !session.is_closed())
        {
            return Some(Ok(read(&session).await));
        }
        let shared = self.query.read().await.clone()?;
        let _turn = shared.catalogue_turn.lock().await;
        if !self.owns(&shared) {
            return None;
        }
        shared
            .read_shared_catalogue(async {
                if self.owns(&shared) {
                    Some(read(&shared).await)
                } else {
                    None
                }
            })
            .await
            .transpose()
    }

    fn publish(&self, tx: &mpsc::UnboundedSender<Message>, message: Message) {
        if self.scope.is_current() {
            send_connection_message(tx, self.scope.request, message);
        }
    }
}

fn spawn_reload_catalogue(tx: mpsc::UnboundedSender<Message>, route: CatalogueRoute, request: u64) {
    tokio::spawn(async move {
        let result = route
            .read(async |session| {
                // The two reads have independent errors, but a shared backend
                // admits them together under one gate and one ReadyForQuery check.
                let (schemas, completion) =
                    tokio::join!(session.schemas(), session.completion_catalog());
                CatalogueRefresh {
                    schemas,
                    completion,
                    loaded_at: chrono::Local::now()
                        .format("%Y-%m-%d %H:%M:%S %:z")
                        .to_string(),
                }
            })
            .await;
        if let Some(result) = result {
            route.publish(
                &tx,
                Message::CatalogueReloaded {
                    request,
                    result: Box::new(result),
                },
            );
        }
    });
}

fn spawn_load_metadata(
    tx: mpsc::UnboundedSender<Message>,
    route: CatalogueRoute,
    request: crate::app::tree::RequestId,
    path: crate::app::tree::NodePath,
    query: crate::app::tree::MetadataQuery,
) {
    use crate::app::tree::{MetadataPayload, MetadataQuery};
    tokio::spawn(async move {
        let result = route
            .read(async |session| match query {
                MetadataQuery::Schemas => session.schemas().await.map(MetadataPayload::Schemas),
                MetadataQuery::Objects { schema, kind } => session
                    .objects(&schema, kind)
                    .await
                    .map(MetadataPayload::Objects),
                MetadataQuery::Relation { schema, relation } => {
                    let columns = session.columns(&schema, &relation).await?;
                    let indexes = session.indexes(&schema, &relation).await?;
                    Ok(MetadataPayload::Relation { columns, indexes })
                }
                MetadataQuery::Extensions => {
                    session
                        .extensions()
                        .await
                        .map(|extensions| MetadataPayload::Relation {
                            columns: Vec::new(),
                            indexes: extensions,
                        })
                }
            })
            .await;
        if let Some(result) = result {
            let message = match result {
                Ok(payload) => Message::MetadataLoaded {
                    request,
                    path,
                    payload: Box::new(payload),
                },
                Err(_) => Message::MetadataDeferred { request, path },
            };
            route.publish(&tx, message);
        }
    });
}

/// Reads the live relation facts for a pending result-cell update.
fn spawn_load_update_target(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    relation: crate::query::RelationReference,
    only_drafted: bool,
    scope: ConnectionScope,
) {
    tokio::spawn(async move {
        if !scope.is_current() {
            return;
        }
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        if !scope.is_current() {
            return;
        }
        let (result, transaction) = match opened {
            Some(session) if only_drafted => {
                session
                    .relation_for_draft(relation.schema.as_deref(), &relation.relation)
                    .await
            }
            Some(session) => {
                session
                    .update_relation_for_workbench(relation.schema.as_deref(), &relation.relation)
                    .await
            }
            None => (
                Err(Diagnostic::new(
                    DiagnosticKind::Connection,
                    "the connection was unavailable while reading update target metadata",
                    "preparing a result-cell update",
                )
                .next_action("reconnect before preparing a cell update")),
                None,
            ),
        };
        if !scope.is_current() {
            return;
        }
        send_connection_message(
            &tx,
            scope.request,
            Message::UpdateTargetLoaded {
                request,
                result: Box::new(result),
                transaction,
            },
        );
    });
}

/// Chooses a connection for auxiliary server panels. Object-tree and
/// completion operations use `CatalogueRoute` for gated shared reads.
fn reader(
    session: &Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    metadata: &Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
) -> Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>> {
    if metadata
        .try_read()
        .is_ok_and(|held| held.as_ref().is_some_and(|opened| !opened.is_closed()))
    {
        Arc::clone(metadata)
    } else {
        Arc::clone(session)
    }
}

/// Reads an object's definition.
fn spawn_load_definition(
    tx: mpsc::UnboundedSender<Message>,
    route: CatalogueRoute,
    request: crate::app::tree::RequestId,
    object: crate::postgres::metadata::ObjectSummary,
) {
    tokio::spawn(async move {
        let result = route
            .read(async |session| session.definition(&object).await)
            .await;
        if let Some(result) = result {
            let result = result.unwrap_or_else(|reason| {
                Err(Diagnostic::new(
                    DiagnosticKind::Query,
                    reason.message(),
                    "reading the object's definition",
                ))
            });
            route.publish(
                &tx,
                Message::DefinitionLoaded {
                    request,
                    result: Box::new(result),
                },
            );
        }
    });
}

/// Writes the selected shape of the rows on screen to a file.
///
/// What is written is what the pane shows: the rows the result kept, narrowed by
/// the filter if one is on. That is smaller than what the query returned
/// whenever the result was truncated, which is why the format palette and path
/// prompt say so before this runs and why the message afterwards says how many
/// rows there were.
///
/// The file is written through the same export machinery a scripted export
/// uses, so it lands complete or not at all, and never replaces a file that is
/// already there.
#[cfg(test)]
fn export_visible_rows(
    model: &Model,
    path: &str,
    format: crate::app::model::ExportFormat,
) -> Result<String, Diagnostic> {
    let visible = prepare_visible_rows_export(model, format)?;
    write_visible_rows_export(visible, path, format)
}

/// Snapshots the currently visible result rows and validates format constraints
/// on the UI thread before handing disk I/O to a blocking worker.
fn prepare_visible_rows_export(
    model: &Model,
    format: crate::app::model::ExportFormat,
) -> Result<crate::query::result::ResultSet, Diagnostic> {
    let Some(set) = model.visible_result() else {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "there are no rows on screen to write",
            "writing the rows on screen",
        )
        .next_action("run a statement that returns rows first"));
    };
    if !set.is_available() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            crate::query::result::RETAINED_DATA_UNAVAILABLE,
            "writing the retained result",
        )
        .next_action(crate::query::result::RETAINED_DATA_GUIDANCE));
    }
    let rows = model.filtered_rows();
    let mut visible = set.clone();
    visible.rows = rows
        .iter()
        .filter_map(|index| set.rows.get(*index).cloned())
        .collect();
    if matches!(
        format,
        crate::app::model::ExportFormat::Json | crate::app::model::ExportFormat::Ndjson
    ) {
        // Before the file exists, so that a refusal leaves nothing behind.
        crate::cli::output::validate_json_columns(&visible.columns).map_err(|refusal| {
            Diagnostic::new(
                DiagnosticKind::Usage,
                refusal.to_string(),
                "writing the rows on screen",
            )
            .next_action(crate::cli::output::REPEATED_COLUMN_ADVICE)
        })?;
    }
    Ok(visible)
}

/// Formats and atomically writes a snapshotted result set to disk.
fn write_visible_rows_export(
    visible: crate::query::result::ResultSet,
    path: &str,
    format: crate::app::model::ExportFormat,
) -> Result<String, Diagnostic> {
    let visible_row_count = visible.rows.len();
    let destination = expand_home(path);
    // The advice is written for the reader who will see it: someone in the
    // client, who has no command-line flags to pass.
    let mut export = crate::query::Export::create_with_advice(
        &destination,
        false,
        "choose another name, or move the file that is there",
    )?;
    match format {
        crate::app::model::ExportFormat::Html => {
            let analytics = crate::analytics::profile_result_set(&visible);
            let html = crate::analytics::render_html_report(
                &visible,
                "Ignatius Result Report",
                &analytics,
            );
            use std::io::Write as _;
            export
                .writer()
                .write_all(html.as_bytes())
                .map_err(|err| export.write_failure(&err))?;
        }
        crate::app::model::ExportFormat::Parquet => {
            crate::analytics::write_parquet(&visible, export.writer())
                .map_err(|err| export.write_failure(&err))?;
        }
        crate::app::model::ExportFormat::Csv
        | crate::app::model::ExportFormat::Tsv
        | crate::app::model::ExportFormat::Json
        | crate::app::model::ExportFormat::Ndjson
        | crate::app::model::ExportFormat::Markdown => {
            let execution = crate::query::result::Execution {
                notice_report: crate::query::result::NoticeReport::default(),
                job: crate::query::result::JobId(0),
                statements: vec![crate::query::result::StatementResult {
                    result_set: Some(visible),
                    rows_affected: None,
                    elapsed: Duration::ZERO,
                    notices: Vec::new(),
                }],
                status: crate::query::result::ExecutionStatus::Succeeded,
                elapsed: Duration::ZERO,
                error: None,
                transaction: crate::query::result::TransactionState::Autocommit,
            };
            let options = crate::cli::output::OutputOptions {
                format: match format {
                    crate::app::model::ExportFormat::Csv => crate::cli::output::Format::Csv,
                    crate::app::model::ExportFormat::Tsv => crate::cli::output::Format::Tsv,
                    crate::app::model::ExportFormat::Json => crate::cli::output::Format::Json,
                    crate::app::model::ExportFormat::Ndjson => crate::cli::output::Format::Ndjson,
                    crate::app::model::ExportFormat::Markdown => {
                        crate::cli::output::Format::Markdown
                    }
                    crate::app::model::ExportFormat::Html
                    | crate::app::model::ExportFormat::Parquet => unreachable!(),
                },
                unicode: false,
                ..crate::cli::output::OutputOptions::default()
            };
            crate::cli::output::write_execution(export.writer(), &execution, &options)
                .map_err(|err| export.write_failure(&err))?;
        }
    }
    for _ in 0..visible_row_count {
        export.count_row();
    }
    let finished = export.finish()?;
    Ok(format!(
        "{} row(s) written to {}",
        finished.rows,
        finished.path.display()
    ))
}

/// Expands a leading `~`, because there is no shell here to do it.
///
/// A path typed into a prompt is not a path typed into a shell. Without this,
/// `~/exports/rows.csv` would quietly create a directory named `~` in whatever
/// the working directory happens to be, which is a mess someone finds weeks
/// later.
fn expand_home(path: &str) -> std::path::PathBuf {
    // `~name` is the home of another user, never a folder in this one.
    let Some(rest) = path
        .strip_prefix('~')
        .filter(|rest| rest.is_empty() || rest.starts_with(std::path::is_separator))
    else {
        return std::path::PathBuf::from(path);
    };
    let rest = rest.trim_start_matches(std::path::is_separator);
    directories::BaseDirs::new().map_or_else(
        || std::path::PathBuf::from(path),
        |dirs| dirs.home_dir().join(rest),
    )
}

/// Reads what an object depends on and what depends on it.
fn spawn_load_dependencies(
    tx: mpsc::UnboundedSender<Message>,
    route: CatalogueRoute,
    request: crate::app::tree::RequestId,
    object: crate::postgres::metadata::ObjectSummary,
) {
    tokio::spawn(async move {
        let result = route
            .read(async |session| session.dependencies(&object).await)
            .await;
        if let Some(result) = result {
            let result = result.unwrap_or_else(|reason| {
                Err(Diagnostic::new(
                    DiagnosticKind::Query,
                    reason.message(),
                    "reading the object's dependencies",
                ))
            });
            route.publish(
                &tx,
                Message::DependenciesLoaded {
                    request,
                    result: Box::new(result),
                },
            );
        }
    });
}

/// Reads the schema ER diagram graph.
fn spawn_load_schema_diagram(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    schema: Option<String>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.schema_graph(schema.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SchemaDiagramLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

/// Reads the live server activity, lock contention, and database health telemetry.
fn spawn_load_server_activity(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.server_activity().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ServerActivityLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

/// Reads the live roles, Row-Level Security posture/policies, and privilege grants.
fn spawn_load_security_audit(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.security_audit(None).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SecurityAuditLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_schema_diff(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    source_schema: String,
    target_schema: String,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(installed) = opened else {
            return;
        };
        let result = installed
            .session
            .schema_diff(&source_schema, &target_schema)
            .await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SchemaDiffLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_import_preview(
    tx: mpsc::UnboundedSender<Message>,
    request: u64,
    file_path: String,
    _schema: String,
    _table: String,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let result = std::fs::read_to_string(expand_home(&file_path))
            .map_err(|error| import_file_error(&error, "previewing the import file"))
            .map(|content| {
                let content = content.strip_prefix('\u{feff}').unwrap_or(&content);
                let delim = crate::transfer::detect_csv_delimiter(content);
                let (headers, sample) =
                    crate::transfer::parse_csv_header_and_sample(content, delim, 10);
                let mut mappings = Vec::new();
                for (col_idx, header) in headers.iter().enumerate() {
                    let col_samples: Vec<&str> = sample
                        .iter()
                        .filter_map(|r| r.get(col_idx).map(|s| s.as_str()))
                        .collect();
                    let inferred = crate::transfer::infer_column_type(&col_samples);
                    mappings.push(crate::transfer::ImportColumnMapping {
                        source_column: header.clone(),
                        target_column: header.clone(),
                        target_type: inferred.to_owned(),
                        is_nullable: true,
                        skip: false,
                    });
                }
                crate::transfer::ImportPreview {
                    headers,
                    sample_rows: sample,
                    column_mappings: mappings,
                    estimated_rows: content.lines().count().saturating_sub(1),
                    delimiter: delim,
                }
            });

        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ImportPreviewLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn import_file_error(error: &std::io::Error, attempted: &str) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!("Could not read import file. {error}"),
        attempted,
    )
    .next_action("check the source file and press r to preview again")
}

fn spawn_execute_import(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    request: u64,
    options: crate::transfer::ImportOptions,
    data: Vec<u8>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    connection: crate::app::model::ImportConnection,
) {
    tokio::spawn(async move {
        let request_generation = connection.generation;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let opened = slot.read().await.clone();
        let result = if let Some(installed) = opened.filter(|installed| {
            installed.generation == request_generation
                && installed.session_id == connection.session_id
                && installed.info().database == connection.database
                && installed.info().environment == connection.environment
        }) {
            let source: std::io::Result<Box<dyn std::io::Read + Send>> = if data.is_empty() {
                std::fs::File::open(expand_home(&options.file_path)).map(|file| Box::new(file) as _)
            } else {
                Ok(Box::new(std::io::Cursor::new(data)))
            };
            match source {
                Ok(source) => installed
                    .session
                    .execute_import_while_current(&options, source, || {
                        connection_generation_is_current(&generation, request_generation)
                            && !installed.retired.load(std::sync::atomic::Ordering::SeqCst)
                    })
                    .await
                    .map_err(ImportFailure::Execution),
                Err(error) => Err(ImportFailure::Source(import_file_error(
                    &error,
                    "reading the import file before COPY",
                ))),
            }
        } else {
            Err(ImportFailure::Execution(
                crate::postgres::session::import_session_changed(),
            ))
        };
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ImportExecuted {
                request,
                result: Box::new(result),
            },
        ));
    });
}

/// Where a routine call runs.
///
/// The object tree's session is read-only, so a call whose changes are kept
/// needs the user's own. A call that is rolled back stays off that session.
fn routine_slot(
    options: &crate::routine::RoutineExecutionOptions,
    session: &SessionSlot,
    metadata: &SessionSlot,
) -> SessionSlot {
    if options.rollback_savepoint {
        reader(session, metadata)
    } else {
        Arc::clone(session)
    }
}

/// Answers one routine runner request exactly once.
///
/// The runner waits for the answer, and a call with rollback off keeps its
/// screen open until one arrives. A task that finds no session, or ends
/// without a result, therefore answers with a failure.
struct RoutineAnswer<T> {
    tx: Option<mpsc::UnboundedSender<Message>>,
    request: u64,
    message: fn(u64, Box<Result<T, Diagnostic>>) -> Message,
}

impl<T> RoutineAnswer<T> {
    fn send(mut self, result: Result<T, Diagnostic>) {
        self.deliver(result);
    }

    fn deliver(&mut self, result: Result<T, Diagnostic>) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send((self.message)(self.request, Box::new(result)));
        }
    }
}

impl<T> Drop for RoutineAnswer<T> {
    fn drop(&mut self) {
        self.deliver(Err(Diagnostic::new(
            DiagnosticKind::Internal,
            "the task ended without an answer, so the outcome is unknown",
            "running a routine request",
        )));
    }
}

/// Calls one routine on `slot`, reporting the answer once.
fn spawn_execute_routine(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    request: u64,
    call: Box<crate::routine::RoutineCall>,
    scope: ConnectionScope,
    cancellation: StatementCancellation,
) {
    spawn_routine_request(
        RoutineAnswer {
            tx: Some(tx),
            request,
            message: |request, result| Message::RoutineExecuted { request, result },
        },
        slot,
        scope,
        move |session| async move { session.call_routine(&call, &cancellation).await },
    );
}

/// Runs one routine runner request on the session its connection installed.
fn spawn_routine_request<T, F>(
    answer: RoutineAnswer<T>,
    slot: SessionSlot,
    scope: ConnectionScope,
    run: impl FnOnce(Arc<InstalledSession>) -> F + Send + 'static,
) where
    T: Send + 'static,
    F: Future<Output = Result<T, Diagnostic>> + Send,
{
    tokio::spawn(async move {
        let opened = slot.read().await.clone();
        let Some(session) = opened.filter(|installed| {
            scope.is_current()
                && installed.generation == scope.request
                && !installed.retired.load(std::sync::atomic::Ordering::SeqCst)
        }) else {
            answer.send(Err(Diagnostic::new(
                DiagnosticKind::Connection,
                "the session this was meant for is no longer open, so nothing was sent",
                "running a routine request",
            )));
            return;
        };
        let result = run(session).await;
        answer.send(if scope.is_current() {
            result
        } else {
            Err(Diagnostic::new(
                DiagnosticKind::Connection,
                "the connection changed before the answer arrived, so the outcome is unknown",
                "running a routine request",
            ))
        });
    });
}

fn spawn_load_maintenance_progress(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.query_maintenance_progress().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::MaintenanceProgressLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_execute_maintenance(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    options: crate::ops::MaintenanceOptions,
    cancellation: StatementCancellation,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = slot.read().await.clone();
        // The screen waits for this answer, so there is always one.
        let result = match &opened {
            Some(session) => {
                session
                    .execute_maintenance_cancellable(&options, &cancellation)
                    .await
            }
            None => Err(Diagnostic::new(
                DiagnosticKind::Connection,
                "maintenance did not start, because no session is open",
                "executing maintenance command",
            )),
        };
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        send_connection_message(
            &tx,
            request_generation,
            Message::MaintenanceExecuted {
                request,
                result: Box::new(result),
            },
        );
    });
}

fn spawn_cancel_maintenance(
    tx: mpsc::UnboundedSender<Message>,
    request: u64,
    cancellation: StatementCancellation,
    request_generation: u64,
) {
    tokio::spawn(async move {
        if let Err(diagnostic) = cancellation.request_cancel().await {
            send_connection_message(
                &tx,
                request_generation,
                Message::MaintenanceCancelFailed {
                    request,
                    reason: diagnostic.headline,
                },
            );
        }
    });
}

fn spawn_load_maintenance_limits(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    request: u64,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = slot.read().await.clone();
        let result = match opened {
            Some(session) => session.maintenance_limits().await,
            None => Err("no session is open".to_owned()),
        };
        send_connection_message(
            &tx,
            request_generation,
            Message::MaintenanceLimitsLoaded { request, result },
        );
    });
}

fn spawn_subscribe_channel(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    channel: String,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.listen_channel(&channel).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ChannelSubscribed {
                request,
                channel,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_unsubscribe_channel(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    channel: String,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.unlisten_channel(&channel).await;
        send_connection_message(
            &tx,
            request_generation,
            Message::ChannelUnsubscribed {
                request,
                channel,
                result: Box::new(result),
            },
        );
    });
}

fn spawn_dispatch_notification(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    channel: String,
    payload: Option<String>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.notify_channel(&channel, payload.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::NotificationDispatched {
                request,
                channel,
                result: Box::new(result),
            },
        ));
    });
}

/// Forgets the first `received` notifications that the session holds. The event
/// loop waits for this, because a read that overtook it would show them again.
async fn forget_notifications(
    slot: &tokio::sync::RwLock<Option<Arc<InstalledSession>>>,
    received: u64,
) {
    if let Some(session) = slot.read().await.as_ref() {
        session.forget_notifications(received);
    }
}

/// Reads the notifications that the session holds.
fn spawn_poll_notifications(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        // Asked first: the server delivers what is waiting before it answers.
        let channels = session.listening_channels().await;
        let notifications = session.notifications().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::NotificationsPolled {
                request,
                notifications,
                channels,
            },
        ));
    });
}

fn spawn_load_query_performance(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    sort_order: crate::perf::PerformanceSortOrder,
    limit: usize,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.query_performance(sort_order, limit).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::QueryPerformanceLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_reset_query_performance(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.reset_performance_stats().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::QueryPerformanceReset {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_index_advisor(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    min_size_bytes: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.analyze_indexes(min_size_bytes).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::IndexAdvisorLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_wal_observability(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.wal_and_transaction_telemetry().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::WalObservabilityLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_logical_replication(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.replication_overview().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::LogicalReplicationLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_cluster_config(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.cluster_overview().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ClusterConfigLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_browse_page(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    browse: crate::crud::BrowseRequest,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.browse_table_page(&browse).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::BrowsePageLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_extended_explain(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    spec: (u64, crate::app::message::PlanDiffTarget, String, bool),
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    let (request, target, sql, analyze) = spec;
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let prefix = match target {
            crate::app::message::PlanDiffTarget::Baseline => "Baseline (A)",
            crate::app::message::PlanDiffTarget::Candidate => "Candidate (B)",
        };
        let preview = crate::plandiff::bound_label(&sql);
        let label = crate::plandiff::bound_label(&format!("{prefix}: {preview}"));
        let result = session.explain_extended(&sql, analyze, &label).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ExtendedExplainLoaded {
                request,
                target,
                result: Box::new(result),
            },
        ));
    });
}

type ActiveBenchCancel =
    Arc<std::sync::Mutex<Option<(u64, crate::postgres::BenchmarkCancelHandle)>>>;

struct BenchRunSpec {
    request: u64,
    target: crate::app::message::BenchTarget,
    sql: String,
    config: crate::bench::BenchConfig,
}

fn clear_active_bench_cancel(
    slot: &ActiveBenchCancel,
    cancel: &crate::postgres::BenchmarkCancelHandle,
) {
    let mut guard = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard
        .as_ref()
        .is_some_and(|(_, active)| active.ptr_eq(cancel))
    {
        *guard = None;
    }
}

struct BenchCancelSlotGuard {
    slot: ActiveBenchCancel,
    cancel: crate::postgres::BenchmarkCancelHandle,
}

impl Drop for BenchCancelSlotGuard {
    fn drop(&mut self) {
        clear_active_bench_cancel(&self.slot, &self.cancel);
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_run_query_bench(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    spec: BenchRunSpec,
    cancel: crate::postgres::BenchmarkCancelHandle,
    active_cancel: ActiveBenchCancel,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        // The overlay waits for this report and cannot be closed until it
        // arrives, so every run reports exactly once: when it finds no
        // session, when the connection changed under it, and through the
        // guard's drop if the task unwinds.
        let cancel_guard = BenchCancelSlotGuard {
            slot: active_cancel,
            cancel: cancel.clone(),
        };
        let mut report = BenchReport {
            tx: Some(tx),
            request: spec.request,
            target: spec.target,
        };
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            drop(cancel_guard);
            report.send(Err(Diagnostic::new(
                DiagnosticKind::Connection,
                "the benchmark did not run, because no session is open",
                "running a query benchmark",
            )));
            return;
        };
        let prefix = match spec.target {
            crate::app::message::BenchTarget::Baseline => "Baseline (A)",
            crate::app::message::BenchTarget::Candidate => "Candidate (B)",
        };
        let preview = crate::plandiff::bound_label(&spec.sql);
        let label = crate::plandiff::bound_label(&format!("{prefix}: {preview}"));
        let result = session
            .run_benchmark_cancellable(&spec.sql, &spec.config, &label, &cancel)
            .await;
        drop(cancel_guard);
        if !connection_generation_is_current(&generation, request_generation) {
            report.send(Err(Diagnostic::new(
                DiagnosticKind::Connection,
                "the connection changed while the benchmark ran, so its outcome is unknown",
                "running a query benchmark",
            )));
            return;
        }
        report.send(result);
    });
}

fn spawn_cancel_query_bench(
    tx: mpsc::UnboundedSender<Message>,
    active_cancel: ActiveBenchCancel,
    request: u64,
    cancel: crate::postgres::BenchmarkCancelHandle,
) {
    tokio::spawn(async move {
        if let Err(diagnostic) = cancel.request_cancel().await {
            let still_active = active_cancel
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .is_some_and(|(active_request, active_handle)| {
                    *active_request == request && active_handle.ptr_eq(&cancel)
                });
            if still_active {
                let _ = tx.send(Message::QueryBenchCancelFailed(diagnostic.headline));
            }
        }
    });
}

/// Sends a benchmark run's report once, or a failure when dropped unsent.
struct BenchReport {
    tx: Option<mpsc::UnboundedSender<Message>>,
    request: u64,
    target: crate::app::message::BenchTarget,
}

impl BenchReport {
    fn send(&mut self, result: Result<crate::bench::BenchStats, Diagnostic>) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Message::QueryBenchLoaded {
                request: self.request,
                target: self.target,
                result: Box::new(result),
            });
        }
    }
}

impl Drop for BenchReport {
    fn drop(&mut self) {
        self.send(Err(Diagnostic::new(
            DiagnosticKind::Internal,
            "the benchmark task ended without a result",
            "running a query benchmark",
        )));
    }
}

fn spawn_capture_schema_snapshot(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    schema: Option<String>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.capture_schema_snapshot(schema.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SchemaSnapshotLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_search_path(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    schemas: Vec<String>,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_search_path(&schemas).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SearchPathUpdated {
                generation: request_generation,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_session_timeout(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    kind: crate::connection::SessionTimeoutKind,
    duration: Duration,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_session_timeout(kind, duration).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SessionTimeoutUpdated {
                generation: request_generation,
                kind,
                duration,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_session_read_only(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    read_only: bool,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_session_read_only(read_only).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SessionReadOnlyUpdated {
                generation: request_generation,
                requested: read_only,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_session_isolation(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    level: crate::query::tx::IsolationLevel,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_session_isolation(level).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SessionIsolationUpdated {
                generation: request_generation,
                level,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_session_timezone(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    timezone: Option<String>,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_session_timezone(timezone.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SessionTimezoneUpdated {
                generation: request_generation,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_application_name(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    name: Option<String>,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_application_name(name.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ApplicationNameUpdated {
                generation: request_generation,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_session_role(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    role: Option<String>,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_session_role(role.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SessionRoleUpdated {
                generation: request_generation,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_work_mem(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    work_mem: Option<String>,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_work_mem(work_mem.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::WorkMemUpdated {
                generation: request_generation,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_set_planner_guc(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    kind: crate::connection::SessionPlannerGuc,
    value: Option<String>,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.set_planner_guc(kind, value.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::PlannerGucUpdated {
                generation: request_generation,
                kind,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_execute_tx_control(
    tx: mpsc::UnboundedSender<Message>,
    slot: SessionSlot,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
    operation: crate::query::tx::TxOperation,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let outcome = session.execute_transaction_control(&operation).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::TransactionControlFinished {
                generation: request_generation,
                operation,
                transaction: outcome.transaction,
                isolation: outcome.isolation,
                error: outcome.error.map(Box::new),
            },
        ));
        if let Some(warning) = outcome.left_behind {
            let warning = Message::SharedSessionWarning(warning);
            let _ = tx.send(connection_message(request_generation, warning));
        }
    });
}

fn spawn_load_connection_pool(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.connection_pool_telemetry().await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::ConnectionPoolLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_data_masking(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    schema: Option<String>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.analyze_data_masking(schema.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::DataMaskingLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_data_sync(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    schema: Option<String>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.discover_table_dependencies(schema.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::DataSyncLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_load_synthetic_seed(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    schema: Option<String>,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session.analyze_seed_plan(schema.as_deref()).await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::SyntheticSeedLoaded {
                request,
                result: Box::new(result),
            },
        ));
    });
}

fn spawn_test_hypo_index(
    tx: mpsc::UnboundedSender<Message>,
    slot: Arc<tokio::sync::RwLock<Option<Arc<InstalledSession>>>>,
    request: u64,
    query: String,
    create_index_sql: String,
    generation: Arc<std::sync::atomic::AtomicU64>,
    request_generation: u64,
) {
    tokio::spawn(async move {
        let opened = {
            let held = slot.read().await;
            held.clone()
        };
        let Some(session) = opened else {
            return;
        };
        let result = session
            .test_hypothetical_index(&query, &create_index_sql)
            .await;
        if !connection_generation_is_current(&generation, request_generation) {
            return;
        }
        let _ = tx.send(connection_message(
            request_generation,
            Message::HypoIndexTested {
                request,
                result: Box::new(result),
            },
        ));
    });
}

/// The buffer the client opens with: something useful, not a blank screen.
fn starter_query() -> &'static str {
    "-- Ctrl+R runs the whole buffer. Ctrl+T runs the statement at the cursor.\n\
     SELECT current_database(), current_user, version();"
}

/// Connects, runs SQL once, and closes. Used by `query`.
///
/// Ctrl+C asks the server to cancel rather than killing the process. A script
/// that interrupts a long statement gets the documented cancellation exit code
/// and a statement that is actually stopped, instead of a half-run statement and
/// a signal death.
pub async fn execute_once(
    target: ConnectionTarget,
    config: &Config,
    sql: String,
    row_cap: usize,
) -> Result<Execution, Diagnostic> {
    execute_once_with_parameters(target, config, sql, None, row_cap).await
}

/// Connects, binds any supplied named values, runs SQL once, and closes.
pub async fn execute_once_with_parameters(
    target: ConnectionTarget,
    config: &Config,
    sql: String,
    parameters: Option<crate::query::ParameterBindings>,
    row_cap: usize,
) -> Result<Execution, Diagnostic> {
    execute_once_with_parameters_reported(target, config, sql, parameters, row_cap)
        .await
        .map(|(execution, _)| execution)
        .map_err(|failure| failure.value)
}

/// Connects and executes while preserving observed notices on connection failure.
/// Also names the settings that the statement ran without.
pub async fn execute_once_with_parameters_reported(
    target: ConnectionTarget,
    config: &Config,
    sql: String,
    parameters: Option<crate::query::ParameterBindings>,
    row_cap: usize,
) -> Result<(Execution, Vec<&'static str>), Reported<Diagnostic>> {
    let connected = connect_for(&target, config, &sql).await;
    let (session, in_transaction) = match connected.value {
        Ok(ready) => ready,
        Err(value) => {
            return Err(Reported {
                value,
                notice_report: connected.notice_report,
            });
        }
    };
    let mut execution =
        execute_cancellable_with_parameters(&session, &sql, parameters.as_ref(), row_cap, JobId(1))
            .await;
    if in_transaction && execution.error.is_none() {
        match session.commit_statement().await {
            Ok(()) => {
                execution.transaction = crate::query::result::TransactionState::Autocommit;
                execution.notice_report.left_behind = session.left_behind().await;
            }
            Err(error) => {
                execution.status = crate::query::result::ExecutionStatus::Failed;
                execution.error = Some(error);
            }
        }
    }
    let missing = if in_transaction {
        Vec::new()
    } else {
        session.held_back()
    };
    Ok((execution, missing))
}

/// Connects to run `sql` once, and says whether a transaction was opened for it.
///
/// One data statement can have a transaction of its own, which holds it to
/// read-only and to its settings behind a proxy that pools by transaction too.
/// Anything else relies on the session.
async fn connect_for(
    target: &ConnectionTarget,
    config: &Config,
    sql: &str,
) -> Reported<Result<(session::Session, bool), Diagnostic>> {
    let timeout = Duration::from_millis(config.query.statement_timeout_ms);
    if !crate::query::read_only_session_binds(sql) {
        let connected = session::connect_reported(target, timeout).await;
        return Reported {
            value: connected.value.map(|session| (session, false)),
            notice_report: connected.notice_report,
        };
    }
    let connected = session::connect_holding_back(target, timeout).await;
    Reported {
        value: match connected.value {
            Ok(session) => session
                .begin_statement(target.read_only)
                .await
                .map(|opened| (session, opened)),
            Err(error) => Err(error),
        },
        notice_report: connected.notice_report,
    }
}

/// Runs a statement, letting Ctrl+C ask the server to cancel it.
///
/// The statement is awaited either way: whether it stopped is the server's
/// answer to give, and reporting anything else would be a guess.
pub async fn execute_cancellable(
    session: &Session,
    sql: &str,
    row_cap: usize,
    job: JobId,
) -> Execution {
    execute_cancellable_with_parameters(session, sql, None, row_cap, job).await
}

/// Runs SQL with optional named values, letting Ctrl+C ask the server to cancel.
pub async fn execute_cancellable_with_parameters(
    session: &Session,
    sql: &str,
    parameters: Option<&crate::query::ParameterBindings>,
    row_cap: usize,
    job: JobId,
) -> Execution {
    let interrupted = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    execute_until_interrupted(session, sql, parameters, row_cap, job, interrupted).await
}

/// Runs SQL, and asks the server to cancel it once `interrupted` is ready.
pub(crate) async fn execute_until_interrupted(
    session: &Session,
    sql: &str,
    parameters: Option<&crate::query::ParameterBindings>,
    row_cap: usize,
    job: JobId,
    interrupted: impl Future<Output = ()>,
) -> Execution {
    let cancel = session.cancel_handle();
    let execution = async {
        match parameters {
            Some(parameters) => {
                session
                    .execute_with_parameters(sql, parameters, row_cap, job)
                    .await
            }
            None => session.execute(sql, row_cap, job).await,
        }
    };
    run_until_interrupted(execution, interrupted, async || {
        let _ = cancel.cancel().await;
    })
    .await
}

/// How long the server has to stop a statement before it is asked again.
const ASK_AGAIN: Duration = Duration::from_secs(1);

/// Waits for `running`. Once `interrupted` is ready, it calls `cancel` until that ends.
///
/// `interrupted` gets the first look. That look is what starts the listening for
/// Ctrl+C, and a statement that is done at its own first look would otherwise leave
/// nobody listening: the next Ctrl+C would end the client.
async fn run_until_interrupted<T>(
    running: impl Future<Output = T>,
    interrupted: impl Future<Output = ()>,
    cancel: impl AsyncFn(),
) -> T {
    tokio::pin!(running);
    tokio::select! {
        biased;
        () = interrupted => {
            let ended = tokio::sync::Notify::new();
            let running = async {
                let answer = running.await;
                ended.notify_one();
                answer
            };
            // A request that arrives while the server runs nothing stops nothing. That
            // happens before the statement has arrived, and between two that are sent
            // for one. So the server is asked again until there is an answer. A request
            // on its way is waited for, so that none can stop what comes next.
            let asking = async {
                loop {
                    cancel().await;
                    if tokio::time::timeout(ASK_AGAIN, ended.notified()).await.is_ok() {
                        break;
                    }
                }
            };
            tokio::join!(biased; running, asking).0
        }
        result = &mut running => result,
    }
}

/// How an export ended.
#[derive(Debug)]
pub enum ExportOutcome {
    /// Every row was written and the file is in place.
    Completed(crate::query::export::Finished),
    /// It stopped early. The partial file holds what was written.
    Interrupted {
        /// What was left behind.
        abandoned: crate::query::export::Abandoned,
        /// Why it stopped.
        reason: Box<Diagnostic>,
    },
}

/// Connects, streams one statement into a file, and closes.
///
/// The complete result is not retained; individual rows and file writes are
/// buffered. Ctrl+C asks the
/// server to cancel and leaves the partial file behind, because rows that were
/// written are worth keeping and a truncated file at the destination would look
/// complete.
pub async fn export_once(
    target: ConnectionTarget,
    config: &Config,
    sql: String,
    export: crate::query::export::Export,
    writer: crate::cli::output::StreamWriter,
) -> Result<ExportOutcome, Diagnostic> {
    export_once_with_parameters(target, config, sql, None, export, writer).await
}

/// Connects, binds any supplied named values, streams one statement into a file,
/// and closes.
pub async fn export_once_with_parameters(
    target: ConnectionTarget,
    config: &Config,
    sql: String,
    parameters: Option<crate::query::ParameterBindings>,
    export: crate::query::export::Export,
    writer: crate::cli::output::StreamWriter,
) -> Result<ExportOutcome, Diagnostic> {
    export_once_with_parameters_reported(target, config, sql, parameters, export, writer)
        .await
        .value
}

/// Streaming/finalization outcome with observed accounting even on a finish error.
pub async fn export_once_with_parameters_reported(
    target: ConnectionTarget,
    config: &Config,
    sql: String,
    parameters: Option<crate::query::ParameterBindings>,
    export: crate::query::export::Export,
    writer: crate::cli::output::StreamWriter,
) -> Reported<Result<ExportOutcome, Diagnostic>> {
    export_once_with_reservation_reported(target, config, sql, parameters, || Ok(export), writer)
        .await
}

/// Reserves the output after the connection succeeds and before the query runs.
pub(crate) async fn export_once_with_reservation_reported(
    target: ConnectionTarget,
    config: &Config,
    sql: String,
    parameters: Option<crate::query::ParameterBindings>,
    reserve_export: impl FnOnce() -> Result<crate::query::export::Export, Diagnostic>,
    mut writer: crate::cli::output::StreamWriter,
) -> Reported<Result<ExportOutcome, Diagnostic>> {
    let connected = connect_for(&target, config, &sql).await;
    // Listening starts before there is a file, so that no Ctrl+C can end the client
    // and leave one behind without a word.
    let reserved = connected.value.and_then(|ready| {
        let stop = super::interrupts()?;
        Ok((ready, stop, reserve_export()?))
    });
    let ((session, in_transaction), mut stop, mut export) = match reserved {
        Ok(ready) => ready,
        Err(error) => {
            return Reported {
                value: Err(error),
                notice_report: connected.notice_report,
            };
        }
    };
    let cancel = session.cancel_handle();

    let mut outcome = {
        let mut sink = |event: crate::postgres::StreamEvent| -> std::io::Result<()> {
            write_export_event(&mut export, &mut writer, event)
        };

        let stream = async {
            match parameters.as_ref() {
                Some(parameters) => {
                    session
                        .stream_with_parameters_reported(&sql, parameters, &mut sink)
                        .await
                }
                None => session.stream_reported(&sql, &mut sink).await,
            }
        };
        let interrupted = async {
            if stop.recv().await.is_none() {
                std::future::pending::<()>().await;
            }
        };
        run_until_interrupted(stream, interrupted, async || {
            let _ = cancel.cancel().await;
        })
        .await
    };
    if in_transaction
        && outcome.value.is_ok()
        && let Err(error) = session.commit_statement().await
    {
        outcome.value = Err(crate::postgres::StreamStop::Server(Box::new(error)));
    }
    outcome.notice_report.left_behind = session.left_behind().await;

    finish_stream_export(outcome, export, crate::query::export::Export::finish)
}

fn finish_stream_export(
    outcome: Reported<Result<u64, crate::postgres::StreamStop>>,
    export: crate::query::export::Export,
    finish: impl FnOnce(
        crate::query::export::Export,
    ) -> Result<crate::query::export::Finished, Diagnostic>,
) -> Reported<Result<ExportOutcome, Diagnostic>> {
    let value = match outcome.value {
        Ok(_) => finish(export).map(ExportOutcome::Completed),
        Err(crate::postgres::StreamStop::Server(reason)) => Ok(ExportOutcome::Interrupted {
            abandoned: export.abandon(),
            reason,
        }),
        // The format cannot hold this result. Nothing was written, so no partial
        // file is left to block the corrected run.
        Err(crate::postgres::StreamStop::Sink(err))
            if err.kind() == std::io::ErrorKind::InvalidInput && export.rows() == 0 =>
        {
            export
                .discard_empty()
                .and(Err(crate::cli::output::refusal(&err)))
        }
        Err(crate::postgres::StreamStop::Sink(err)) => Ok(ExportOutcome::Interrupted {
            abandoned: export.abandon(),
            reason: Box::new(
                Diagnostic::new(
                    DiagnosticKind::ExportInterrupted,
                    "the export destination could not be written",
                    "writing rows to a file",
                )
                .likely_cause(err.to_string())
                .next_action("check free space and permissions"),
            ),
        }),
    };
    Reported {
        value,
        notice_report: outcome.notice_report,
    }
}

/// The streaming sink's actual file/encoder boundary, shared with its tests.
fn write_export_event(
    export: &mut crate::query::export::Export,
    writer: &mut crate::cli::output::StreamWriter,
    event: crate::postgres::StreamEvent,
) -> std::io::Result<()> {
    match event {
        crate::postgres::StreamEvent::Columns(columns) => writer.columns(export.writer(), columns),
        crate::postgres::StreamEvent::Row(row) => {
            writer.row(export.writer(), &row)?;
            export.count_row();
            Ok(())
        }
    }
}

/// Tests a connection target, reporting each stage that can be told apart.
pub async fn probe(target: &str, config: &Config) -> Result<Vec<Check>, Diagnostic> {
    let resolved = crate::connection::resolve(
        Some(target),
        &crate::connection::ConnectionArgs::default(),
        &EnvSnapshot::from_process(),
        &config.connection,
    )?;
    crate::cli::report_unapplied_parameters(&resolved);
    probe_target(resolved, config).await
}

/// Tests an already-resolved target.
///
/// The stages are separated only where they can honestly be told apart: name
/// resolution and TCP are observable from here, and everything after that is
/// reported from how the driver failed.
pub async fn probe_target(
    target: ConnectionTarget,
    config: &Config,
) -> Result<Vec<Check>, Diagnostic> {
    let mut checks = Vec::new();

    checks.push(Check::ok(
        "target",
        format!(
            "{} with sslmode={} ({})",
            target.safe_display(),
            target.sslmode.as_str(),
            target.sslmode.guarantee()
        ),
    ));
    if target.endpoints.len() > 1 {
        let summary = target
            .endpoints
            .iter()
            .enumerate()
            .map(|(index, endpoint)| {
                format!(
                    "{}: {}:{}",
                    index + 1,
                    endpoint.host.display(),
                    endpoint.port
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        checks.push(Check::ok(
            "endpoints",
            format!(
                "{} candidates in failover order ({summary})",
                target.endpoints.len()
            ),
        ));
    }
    if target.target_session_attrs != crate::connection::TargetSessionAttrs::Any {
        checks.push(Check::ok(
            "target_session_attrs",
            format!(
                "{} ({})",
                target.target_session_attrs.as_str(),
                target.target_session_attrs.description()
            ),
        ));
    }
    if let Some(timeout) = target.statement_timeout.or_else(|| {
        (config.query.statement_timeout_ms > 0)
            .then(|| Duration::from_millis(config.query.statement_timeout_ms))
    }) {
        checks.push(Check::ok(
            "statement_timeout",
            crate::connection::format_timeout_duration(timeout),
        ));
    }
    if let Some(timeout) = target.lock_timeout {
        checks.push(Check::ok(
            "lock_timeout",
            crate::connection::format_timeout_duration(timeout),
        ));
    }
    if let Some(timeout) = target.idle_in_transaction_session_timeout {
        checks.push(Check::ok(
            "idle_in_transaction_session_timeout",
            crate::connection::format_timeout_duration(timeout),
        ));
    }
    if let Some(schemas) = &target.search_path {
        checks.push(Check::ok("search_path", schemas.join(", ")));
    }

    if target.endpoints.len() <= 1 {
        match &target.host {
            crate::connection::Host::Socket(path) => {
                checks.push(if path.exists() {
                    Check::ok("socket directory", path.display().to_string())
                } else {
                    Check::fail(
                        "socket directory",
                        format!("{} does not exist", path.display()),
                        "check that PostgreSQL is running locally and using this socket directory",
                    )
                });
            }
            crate::connection::Host::Tcp(host) => {
                checks.extend(
                    probe_tcp_endpoint(host, target.port, target.connect_timeout, None).await,
                );
            }
        }

        // Only attempt the full connection when the transport looks usable, so the
        // report does not repeat the same failure twice.
        if checks.iter().any(|c| c.status == CheckStatus::Fail) {
            checks.push(Check::skipped(
                "postgres",
                "skipped because the server could not be reached",
            ));
            return Ok(checks);
        }
    } else {
        let mut endpoint_checks = Vec::new();
        let mut any_reachable = false;
        for (index, endpoint) in target.endpoints.iter().enumerate() {
            let label = format!(
                "endpoint {} ({}:{})",
                index + 1,
                endpoint.host.display(),
                endpoint.port
            );
            let per_endpoint = match &endpoint.host {
                crate::connection::Host::Socket(path) => {
                    if path.exists() {
                        vec![Check::ok(
                            label,
                            format!("socket directory {} exists", path.display()),
                        )]
                    } else {
                        vec![Check::fail(
                            label,
                            format!("socket directory {} does not exist", path.display()),
                            "check that PostgreSQL is running locally and using this socket directory",
                        )]
                    }
                }
                crate::connection::Host::Tcp(host) => {
                    probe_tcp_endpoint(host, endpoint.port, target.connect_timeout, Some(index + 1))
                        .await
                }
            };
            if !per_endpoint.iter().any(|c| c.status == CheckStatus::Fail) {
                any_reachable = true;
            }
            endpoint_checks.extend(per_endpoint);
        }

        if any_reachable {
            for mut check in endpoint_checks {
                if check.status == CheckStatus::Fail {
                    check.status = CheckStatus::Warn;
                }
                checks.push(check);
            }
        } else {
            checks.extend(endpoint_checks);
            checks.push(Check::skipped(
                "postgres",
                "skipped because no candidate endpoint could be reached",
            ));
            return Ok(checks);
        }
    }

    let timeout = Duration::from_millis(config.query.statement_timeout_ms);
    let connected = session::connect_reported(&target, timeout).await;
    add_notice_check(&mut checks, &connected.notice_report);
    match connected.value {
        Ok(opened) => {
            let info = opened.info();
            let via = if target.endpoints.len() > 1 {
                format!(" via {}", info.target)
            } else {
                String::new()
            };
            checks.push(Check::ok(
                "postgres",
                format!(
                    "connected as {} to {}{via} on PostgreSQL {}",
                    info.user, info.database, info.server_version
                ),
            ));
            checks.push(match &info.tls {
                crate::postgres::TlsState::Active { .. } => {
                    Check::ok("tls", info.tls.description())
                }
                crate::postgres::TlsState::Disabled => Check::warn(
                    "tls",
                    info.tls.description(),
                    "use sslmode=verify-full for anything that leaves this machine",
                ),
                crate::postgres::TlsState::NotNegotiated => Check::warn(
                    "tls",
                    info.tls.description(),
                    "the server does not offer TLS; enable it there, or accept that this \
                     connection is in the clear",
                ),
                crate::postgres::TlsState::Unknown => Check::warn(
                    "tls",
                    info.tls.description(),
                    "grant the role access to pg_stat_ssl to confirm the transport",
                ),
            });
            checks.push(Check::ok(
                "session",
                format!(
                    "backend pid {}, search_path {}, {}",
                    info.backend_pid,
                    info.search_path,
                    info.posture()
                ),
            ));
            let held_back = opened.held_back();
            if !held_back.is_empty() {
                checks.push(Check::warn(
                    "session settings",
                    session::held_back_note(&held_back),
                    "connect to PostgreSQL directly or through a pool in session mode to have them",
                ));
            }
            if let Some(report) = opened.take_connection_notice_report() {
                add_notice_check(&mut checks, &report);
            }
        }
        Err(diagnostic) => {
            checks.push(Check::fail(
                "postgres",
                diagnostic.headline.clone(),
                diagnostic
                    .next_action
                    .clone()
                    .unwrap_or_else(|| "check the connection details".to_owned()),
            ));
        }
    }

    for note in &target.notes {
        checks.push(Check::warn(
            format!("note: {}", note.subject),
            note.message.clone(),
            "see docs/support/compatibility.md for what this release supports",
        ));
    }

    // A second connection is a real cost on a server with a connection limit or
    // behind a pooler, so the command that explains what connecting does says
    // that the interactive client opens one.
    checks.push(Check::ok(
        "object tree connection",
        "the interactive client opens a second, read-only connection for the \
         object tree, so a long query cannot delay it. If that connection \
         cannot be opened, the tree shares this one and says so.",
    ));

    Ok(checks)
}

async fn probe_tcp_endpoint(
    host: &str,
    port: u16,
    connect_timeout: Duration,
    endpoint_index: Option<usize>,
) -> Vec<Check> {
    let mut checks = Vec::new();
    let dns_name = match endpoint_index {
        Some(idx) => format!("address resolution (endpoint {idx})"),
        None => "address resolution".to_owned(),
    };
    let tcp_name = match endpoint_index {
        Some(idx) => format!("tcp (endpoint {idx})"),
        None => "tcp".to_owned(),
    };
    let address = format!("{host}:{port}");
    match tokio::time::timeout(connect_timeout, tokio::net::lookup_host(&address)).await {
        Ok(Ok(addresses)) => {
            let found: Vec<String> = addresses.map(|a| a.ip().to_string()).collect();
            if found.is_empty() {
                checks.push(Check::fail(
                    dns_name,
                    format!("{host} resolved to no addresses"),
                    "check the host name and this machine's DNS settings",
                ));
            } else {
                checks.push(Check::ok(
                    dns_name,
                    format!("{host} resolves to {}", found.join(", ")),
                ));
            }
        }
        Ok(Err(err)) => checks.push(Check::fail(
            dns_name,
            format!("{host} could not be resolved: {err}"),
            "check the host name and this machine's DNS settings",
        )),
        Err(_) => checks.push(Check::fail(
            dns_name,
            format!("resolving {host} timed out"),
            "check this machine's DNS settings",
        )),
    }

    match tokio::time::timeout(connect_timeout, tokio::net::TcpStream::connect(&address)).await {
        Ok(Ok(_)) => checks.push(Check::ok(
            tcp_name,
            format!("{address} accepts connections"),
        )),
        Ok(Err(err)) => checks.push(Check::fail(
            tcp_name,
            format!("{address} refused the connection: {err}"),
            "check that PostgreSQL is listening on this port and that a firewall allows it",
        )),
        Err(_) => checks.push(Check::fail(
            tcp_name,
            format!("{address} did not answer within {:?}", connect_timeout),
            "check the address and any firewall between here and the server",
        )),
    }
    checks
}

fn add_notice_check(checks: &mut Vec<Check>, report: &NoticeReport) {
    if report.counts.needs_report() {
        checks.push(Check::warn(
            "server notice retention",
            report.counts.lines().join(" "),
            "Review server logs separately if complete notice history is required.",
        ));
    }
}

#[cfg(test)]
mod tests;
