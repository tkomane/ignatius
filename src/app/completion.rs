//! Completion state owned by the pure application model.

use crate::metacommand::{completion_heads, standalone_completion_head};
use crate::postgres::session::CatalogueDeferral;
use crate::query::completion::{
    self, Candidate, CandidateKind, CatalogObjectKind, CompletionCatalog, CompletionResult,
    CompletionScope, EffectiveNamespace,
};
use std::ops::Range;

fn psql_completion(text: &str, cursor: usize) -> Option<CompletionResult> {
    let (replacement, prefix) = standalone_completion_head(text, cursor)?;
    let filter = prefix.map(str::to_ascii_lowercase);
    let total_count = completion_heads().count();
    let mut candidates: Vec<_> = completion_heads()
        .filter(|(head, _)| {
            filter
                .as_ref()
                .is_some_and(|filter| head.starts_with(filter))
        })
        .map(|(head, description)| Candidate {
            label: head.to_owned(),
            insert_text: head.to_owned(),
            qualified: false,
            kind: CandidateKind::PsqlCommand,
            schema: None,
            source: None,
            detail: Some(description.to_owned()),
        })
        .collect();
    // Keep the catalogue order within a group, but let an exact name win.
    if let Some(index) = candidates.iter().position(|candidate| {
        prefix.is_some_and(|prefix| candidate.label.eq_ignore_ascii_case(prefix))
    }) {
        candidates[..=index].rotate_right(1);
    }
    Some(CompletionResult {
        replacement,
        prefix: prefix.unwrap_or_default().to_owned(),
        scope: CompletionScope::PsqlCommands,
        matching_count: candidates.len(),
        candidates,
        total_count,
    })
}

pub(crate) fn namespace_names(catalog: &CompletionCatalog) -> Vec<String> {
    catalog
        .objects
        .iter()
        .filter(|object| object.kind != CatalogObjectKind::Function)
        .map(|object| object.name.as_str())
        .chain(
            catalog
                .relations
                .iter()
                .map(|relation| relation.name.as_str()),
        )
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The last complete snapshot retained during a reload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedCatalogue {
    catalog: CompletionCatalog,
    loaded_at: String,
}

impl CachedCatalogue {
    /// When it was read, as a label.
    pub(crate) fn loaded_at(&self) -> &str {
        &self.loaded_at
    }
}

/// The state of the catalogue snapshot used for local completion.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CatalogStatus {
    /// No connection has supplied a snapshot yet.
    #[default]
    NotLoaded,
    /// A snapshot read is in flight.
    Loading {
        /// Identity of the read that may update this state.
        request: u64,
        /// The last complete snapshot, if this is a reload.
        previous: Option<CachedCatalogue>,
    },
    /// A snapshot is ready for local filtering.
    Ready {
        /// The snapshot returned by PostgreSQL.
        catalog: CompletionCatalog,
        /// Runtime-generated time label, kept out of the reducer's clock.
        loaded_at: String,
    },
    /// The backend was not available for a safe catalogue read.
    Deferred {
        /// Why the read was deferred.
        reason: CatalogueDeferral,
        /// The last complete snapshot, if this is a reload.
        previous: Option<CachedCatalogue>,
    },
    /// The read failed. Keywords can still be offered, but objects must not be
    /// described as absent.
    Unavailable {
        /// Safe diagnostic headline.
        message: String,
    },
}

impl CatalogStatus {
    /// The ready snapshot, if one exists.
    #[must_use]
    pub fn catalog(&self) -> Option<&CompletionCatalog> {
        match self {
            Self::Ready { catalog, .. } => Some(catalog),
            Self::Loading { previous, .. } | Self::Deferred { previous, .. } => {
                previous.as_ref().map(|cached| &cached.catalog)
            }
            Self::NotLoaded | Self::Unavailable { .. } => None,
        }
    }

    /// Whether the active snapshot hit a catalog bound and is incomplete.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.catalog().is_some_and(|catalog| catalog.truncated)
    }

    /// A short status sentence for the menu.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::NotLoaded => "Schema snapshot not loaded yet".to_owned(),
            Self::Loading { .. } => "Loading schema snapshot".to_owned(),
            Self::Ready { catalog, loaded_at } => {
                if catalog.truncated {
                    format!(
                        "Schema snapshot truncated at catalog bound ({loaded_at}); reload objects to refresh"
                    )
                } else {
                    format!("Schema snapshot loaded at {loaded_at}; reload objects to refresh")
                }
            }
            Self::Deferred { reason, previous } => match previous {
                Some(cached) if cached.catalog.truncated => format!(
                    "{} Truncated snapshot from {}.",
                    reason.message(),
                    cached.loaded_at
                ),
                Some(cached) => format!("{} Snapshot from {}.", reason.message(), cached.loaded_at),
                None => reason.message(),
            },
            Self::Unavailable { message } => {
                format!("Schema snapshot unavailable: {message}; keywords remain available")
            }
        }
    }

    /// Whether the status is waiting on a request.
    #[must_use]
    pub const fn is_loading(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }

    /// A deferred reload still exposes the previous snapshot for completion.
    pub(crate) const fn deferral(&self) -> Option<CatalogueDeferral> {
        if let Self::Deferred { reason, .. } = self {
            Some(*reason)
        } else {
            None
        }
    }

    pub(crate) fn into_snapshot(self) -> Option<CachedCatalogue> {
        match self {
            Self::Ready { catalog, loaded_at } => Some(CachedCatalogue { catalog, loaded_at }),
            Self::Loading { previous, .. } | Self::Deferred { previous, .. } => previous,
            Self::NotLoaded | Self::Unavailable { .. } => None,
        }
    }
}

/// The active completion menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionMenu {
    /// Candidate list and exact replacement range.
    pub result: CompletionResult,
    /// Visible selected candidate. It changes only through navigation or
    /// explicit acceptance; opening the menu never edits the buffer.
    pub selected: usize,
    /// Whether the person explicitly requested the list. Automatic lists with
    /// a short or already-exact prefix are suppressed to keep typing quiet.
    pub explicit: bool,
    pointer_window_start: Option<usize>,
}

impl CompletionMenu {
    /// Builds a menu with the first candidate visibly selected.
    #[must_use]
    pub fn new(result: CompletionResult, explicit: bool) -> Self {
        Self {
            selected: 0,
            result,
            explicit,
            pointer_window_start: None,
        }
    }

    /// The selected candidate, if any.
    #[must_use]
    pub fn selected_candidate(&self) -> Option<&Candidate> {
        self.result.candidates.get(self.selected)
    }

    /// Keeps the current page in place when a visible row receives a click.
    pub(crate) fn preserve_window(&mut self, first_visible: usize) {
        self.pointer_window_start = Some(first_visible);
    }

    pub(crate) fn visible_rows(&self, slots: usize) -> Range<usize> {
        let count = self.result.candidates.len();
        let max_start = count.saturating_sub(slots);
        let min_start = self
            .selected
            .saturating_sub(slots.saturating_sub(1))
            .min(max_start);
        let start = self
            .pointer_window_start
            .unwrap_or(min_start)
            .clamp(min_start, self.selected.min(max_start));
        start..(start + slots).min(count)
    }

    /// Moves the visible selection, clamping at the visible list boundaries.
    pub fn move_selection(&mut self, delta: isize) {
        let length = self.result.candidates.len();
        if length == 0 {
            self.selected = 0;
            return;
        }
        self.selected = if delta.is_negative() {
            self.selected
                .saturating_sub(delta.unsigned_abs())
                .min(length - 1)
        } else {
            self.selected.saturating_add(delta as usize).min(length - 1)
        };
    }

    /// Keeps the selected source when a local refresh changes the result list.
    #[must_use]
    pub fn refreshed(&self, result: CompletionResult) -> Self {
        let selected = self.selected_candidate().and_then(|previous| {
            result.candidates.iter().position(|candidate| {
                candidate.kind == previous.kind
                    && candidate.label == previous.label
                    && candidate.schema == previous.schema
                    && candidate.source == previous.source
            })
        });
        Self {
            result,
            selected: selected.unwrap_or(0),
            explicit: self.explicit,
            pointer_window_start: selected.and(self.pointer_window_start),
        }
    }
}

/// Completion settings and transient menu state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionState {
    /// Whether typing may open an automatic menu.
    pub enabled: bool,
    /// Current catalogue status.
    pub catalog: CatalogStatus,
    /// Active menu, when one is visible.
    pub menu: Option<CompletionMenu>,
    next_request: u64,
    namespace_request: Option<u64>,
    namespace_epoch: u64,
    namespace: Option<EffectiveNamespace>,
}

impl Default for CompletionState {
    fn default() -> Self {
        Self {
            enabled: true,
            catalog: CatalogStatus::NotLoaded,
            menu: None,
            next_request: 0,
            namespace_request: None,
            namespace_epoch: 0,
            namespace: None,
        }
    }
}

impl CompletionState {
    /// Clears the catalogue for a new connection without reusing request ids.
    pub fn reset_for_connection(&mut self) {
        self.catalog = CatalogStatus::NotLoaded;
        self.menu = None;
        self.next_request = self.next_request.wrapping_add(1);
        self.namespace_request = None;
        self.namespace_epoch = 0;
        self.namespace = None;
    }

    /// Starts a catalogue request and returns its identity.
    pub fn begin_loading(&mut self) -> u64 {
        self.next_request = self.next_request.wrapping_add(1).max(1);
        let request = self.next_request;
        let previous = std::mem::take(&mut self.catalog).into_snapshot();
        self.catalog = CatalogStatus::Loading { request, previous };
        request
    }

    /// Whether a response belongs to the request currently in flight.
    #[must_use]
    pub fn accepts(&self, request: u64) -> bool {
        matches!(self.catalog, CatalogStatus::Loading { request: active, .. } if active == request)
    }

    pub(crate) fn defer(&mut self, reason: CatalogueDeferral) {
        let previous = std::mem::take(&mut self.catalog).into_snapshot();
        self.catalog = CatalogStatus::Deferred { reason, previous };
    }

    pub(crate) fn observe_namespace_for(&mut self, request: u64) {
        self.namespace_request = Some(request);
        self.namespace = None;
    }

    pub(crate) fn invalidate_namespace(&mut self, epoch: u64) -> bool {
        if self.namespace_epoch == epoch {
            return false;
        }
        self.namespace_epoch = epoch;
        self.namespace.take().is_some()
    }

    pub(crate) fn accept_namespace(
        &mut self,
        request: u64,
        epoch: u64,
        namespace: EffectiveNamespace,
    ) -> bool {
        if self.namespace_request != Some(request) || self.namespace_epoch != epoch {
            return false;
        }
        self.namespace = Some(namespace);
        true
    }

    pub(crate) fn candidates_at(&self, sql: &str, cursor: usize) -> CompletionResult {
        if let Some(commands) = psql_completion(sql, cursor) {
            return commands;
        }
        if self.namespace_request.is_some() {
            completion::complete_with_namespace(
                sql,
                cursor,
                self.catalog(),
                None,
                self.namespace.as_ref(),
            )
        } else {
            completion::complete(sql, cursor, self.catalog())
        }
    }

    /// The current catalogue snapshot, if ready.
    #[must_use]
    pub fn catalog(&self) -> Option<&CompletionCatalog> {
        self.catalog.catalog()
    }
}

#[cfg(test)]
mod tests;
