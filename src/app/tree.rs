//! The object tree.
//!
//! A pure data structure with no I/O. Expanding a node does not load anything:
//! it marks the node as loading and asks the application for an effect, and the
//! answer arrives later as a message. That is what keeps a 400-schema database
//! from freezing the interface, and it is why every rule below is testable
//! without a server.
//!
//! Loads carry a request identity. A response whose identity is not the one the
//! node is waiting for is discarded, the same rule that stops a slow query from
//! overwriting a newer result. Without it, collapsing and re-expanding a node
//! quickly would populate it with the wrong answer.

use crate::app::list_window::ListWindow;
use crate::diagnostics::Diagnostic;
use crate::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary, SchemaSummary};

/// Identity of a metadata load, so a stale answer can be recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(pub u64);

/// A position in the tree: indices from the roots downwards.
pub type NodePath = Vec<usize>;

/// What a node represents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    /// A schema.
    Schema(SchemaSummary),
    /// The group holding every object of one kind inside a schema.
    Group {
        /// Schema the group belongs to.
        schema: String,
        /// Kind of object the group holds.
        kind: ObjectKind,
        /// How many the catalogue reported.
        count: i64,
    },
    /// A single object.
    Object(ObjectSummary),
    /// A column of a relation.
    Column(ColumnInfo),
    /// The installed extensions, which belong to the database rather than to
    /// any one schema and so sit at the root.
    Extensions,
    /// A statement about why there is nothing to show.
    Message(String),
}

/// What the interface should draw for a row, without knowing about icons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKind {
    /// A schema, and whether the role may use it.
    Schema {
        /// Whether the current role has USAGE on it.
        usable: bool,
    },
    /// A group of objects of one kind.
    Group(ObjectKind),
    /// An object, and whether the current role can read it.
    Object {
        /// What it is.
        kind: ObjectKind,
        /// Whether the current role can read its contents.
        readable: bool,
    },
    /// A column.
    Column {
        /// Whether it is part of the primary key.
        primary_key: bool,
        /// Whether it accepts NULL.
        nullable: bool,
    },
    /// An explanatory message.
    Message,
}

/// One node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What this node is.
    pub kind: NodeKind,
    /// Children, empty until loaded.
    pub children: Vec<Node>,
    /// Whether children are shown.
    pub expanded: bool,
    /// Whether children have been fetched.
    pub loaded: bool,
    /// The load this node is waiting for, when it is waiting.
    pub pending: Option<RequestId>,
    /// Whether the filter asked for its children, and nobody has opened it since.
    by_filter: bool,
    /// The request that last asked for its children, `0` before the first.
    asked: u64,
}

impl Node {
    /// A node that has not been opened yet.
    #[must_use]
    pub const fn new(kind: NodeKind) -> Self {
        Self {
            kind,
            children: Vec::new(),
            expanded: false,
            loaded: false,
            pending: None,
            by_filter: false,
            asked: 0,
        }
    }

    /// Whether the last load of its children was refused, and the reason stands there.
    fn was_refused(&self) -> bool {
        matches!(
            self.children.first().map(|child| &child.kind),
            Some(NodeKind::Message(text)) if text != NOTHING_HERE
        )
    }

    /// Whether an earlier reading found objects, which a new one that fails leaves in sight.
    fn has_found(&self) -> bool {
        !self.children.is_empty() && !self.was_refused()
    }

    fn forget_filter_reading(&mut self) {
        if self.by_filter && !self.expanded {
            self.loaded = false;
        }
    }

    /// Whether this node can have children at all.
    #[must_use]
    pub fn is_expandable(&self) -> bool {
        match &self.kind {
            NodeKind::Schema(summary) => summary.usable && summary.total() > 0,
            NodeKind::Group { count, .. } => *count > 0,
            // Relations show their columns; other objects are leaves.
            NodeKind::Object(object) => matches!(
                object.kind,
                ObjectKind::Table
                    | ObjectKind::View
                    | ObjectKind::MaterializedView
                    | ObjectKind::PartitionedTable
                    | ObjectKind::ForeignTable
            ),
            // The extensions node is always worth opening: how many there are
            // is not known until it is, and a database always has at least
            // plpgsql unless someone removed it.
            NodeKind::Extensions => true,
            NodeKind::Column(_) | NodeKind::Message(_) => false,
        }
    }

    /// The label drawn for this node. Always carries the meaning in words, so
    /// the tree reads correctly with icons switched off.
    #[must_use]
    pub fn label(&self) -> String {
        match &self.kind {
            NodeKind::Schema(summary) => summary.name.clone(),
            NodeKind::Group { kind, count, .. } => format!("{} ({count})", kind.plural()),
            NodeKind::Object(object) => object.name.clone(),
            NodeKind::Column(column) => column.name.clone(),
            NodeKind::Extensions => "extensions".to_owned(),
            NodeKind::Message(text) => text.clone(),
        }
    }

    /// Secondary text drawn after the label.
    #[must_use]
    pub fn detail(&self) -> Option<String> {
        match &self.kind {
            NodeKind::Schema(summary) => {
                if summary.usable {
                    None
                } else {
                    Some("no permission".to_owned())
                }
            }
            NodeKind::Group { .. } | NodeKind::Message(_) | NodeKind::Extensions => None,
            NodeKind::Object(object) => object.tree_detail().map(Into::into),
            NodeKind::Column(column) => {
                let mut parts = vec![column.data_type.clone()];
                if column.primary_key {
                    parts.push("primary key".to_owned());
                } else if !column.nullable {
                    parts.push("not null".to_owned());
                }
                Some(parts.join(", "))
            }
        }
    }

    /// The presentation kind for this node.
    #[must_use]
    pub fn row_kind(&self) -> RowKind {
        match &self.kind {
            NodeKind::Schema(summary) => RowKind::Schema {
                usable: summary.usable,
            },
            NodeKind::Group { kind, .. } => RowKind::Group(*kind),
            NodeKind::Object(object) => RowKind::Object {
                kind: object.kind,
                readable: object.readable,
            },
            NodeKind::Column(column) => RowKind::Column {
                primary_key: column.primary_key,
                nullable: column.nullable,
            },
            NodeKind::Extensions => RowKind::Group(ObjectKind::Extension),
            NodeKind::Message(_) => RowKind::Message,
        }
    }

    /// The SQL-safe qualified name, for nodes that name something in the database.
    #[must_use]
    pub fn qualified_sql(&self) -> Option<String> {
        match &self.kind {
            NodeKind::Object(object) => Some(object.qualified_sql()),
            NodeKind::Schema(summary) => {
                Some(crate::postgres::metadata::quote_identifier(&summary.name))
            }
            _ => None,
        }
    }
}

/// A flattened row ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    /// Indentation depth.
    pub depth: usize,
    /// The label.
    pub label: String,
    /// Secondary text.
    pub detail: Option<String>,
    /// What to draw it as.
    pub row_kind: RowKind,
    /// Whether it can be opened.
    pub expandable: bool,
    /// Whether it is open.
    pub expanded: bool,
    /// Whether it is waiting for a load.
    pub loading: bool,
    /// Path to the node, for selection and expansion.
    pub path: NodePath,
}

/// What a load should fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetadataQuery {
    /// Every schema, with counts.
    Schemas,
    /// The objects of one kind in one schema.
    Objects {
        /// Schema to look in.
        schema: String,
        /// Kind to list.
        kind: ObjectKind,
    },
    /// What a relation is made of: its columns and its indexes.
    Relation {
        /// Schema the relation lives in.
        schema: String,
        /// Relation name.
        relation: String,
    },
    /// The extensions installed in this database.
    Extensions,
}

/// What a load returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetadataPayload {
    /// Schemas with counts.
    Schemas(Vec<SchemaSummary>),
    /// Objects of one kind.
    Objects(Vec<ObjectSummary>),
    /// A relation's columns and the indexes on it, in that order.
    Relation {
        /// Its columns, in attribute order.
        columns: Vec<ColumnInfo>,
        /// The indexes on it.
        indexes: Vec<ObjectSummary>,
    },
}

/// How many closed groups one filter reads, and how many objects they may hold. Above
/// that the tree says what it did not look in.
const FILTER_GROUP_LIMIT: usize = 50;
const FILTER_OBJECT_LIMIT: i64 = 10_000;

/// Shown under a node that turned out to hold nothing.
const NOTHING_HERE: &str = "nothing here";

/// Groups that the filter has not looked in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterGaps {
    /// Groups whose objects are on their way.
    pub reading: usize,
    /// Groups that nobody has read, or that could not be read.
    pub unread: usize,
}

/// Cached flattened projection of [`ObjectTree::roots`] and
/// [`ObjectTree::filter`].
///
/// Because `roots` and `filter` are public fields mutated directly by callers,
/// cache hits are verified in-place with zero allocations against the live tree
/// before reuse. Internal mutators also clear the slot lock-free via
/// `get_mut()`.
struct RowsCache {
    filter_raw: String,
    filter_lower: String,
    rows: Vec<TreeRow>,
}

#[derive(Default)]
struct RowsCacheSlot(std::sync::Mutex<Option<RowsCache>>);

impl Clone for RowsCacheSlot {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for RowsCacheSlot {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for RowsCacheSlot {}

impl std::fmt::Debug for RowsCacheSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowsCacheSlot").finish_non_exhaustive()
    }
}

/// The object tree and its selection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectTree {
    /// Top-level nodes: the schemas.
    pub roots: Vec<Node>,
    /// Selected row in the flattened list.
    pub selected: usize,
    /// Which rows are on screen.
    pub(crate) window: ListWindow,
    /// Filter text. Only rows matching it, and their ancestors, are shown.
    pub filter: String,
    /// Whether the filter input has focus.
    pub filtering: bool,
    /// Whether the root load is in flight.
    pub loading: bool,
    /// Set when the tree could not be loaded at all.
    pub error: Option<Diagnostic>,
    /// Whether a statement may have changed the catalogue since the schemas were read.
    changed: bool,
    /// Counter handing out request identities.
    next_request: u64,
    /// Self-validating cache of flattened rows.
    rows_cache: RowsCacheSlot,
}

impl ObjectTree {
    fn invalidate_rows_cache(&mut self) {
        if let Ok(slot) = self.rows_cache.0.get_mut() {
            *slot = None;
        }
    }

    /// Clears server-derived state while preserving the request counter.
    ///
    /// A connection switch can leave a metadata task in flight. Keeping the
    /// counter means any new request receives a different identity, so an old
    /// answer cannot populate a newly selected connection's tree.
    pub fn reset_for_connection(&mut self) {
        self.roots.clear();
        self.selected = 0;
        self.filter.clear();
        self.filtering = false;
        self.loading = false;
        self.error = None;
        self.changed = false;
        self.next_request = self.next_request.wrapping_add(1).max(1);
        self.invalidate_rows_cache();
    }

    /// Hands out the next request identity.
    pub fn allocate_request(&mut self) -> RequestId {
        self.next_request += 1;
        RequestId(self.next_request)
    }

    /// Marks the root load as started.
    pub fn begin_loading(&mut self) {
        self.loading = true;
        self.error = None;
    }

    /// Replaces the roots with freshly loaded schemas.
    pub fn set_schemas(&mut self, schemas: Vec<SchemaSummary>) {
        self.roots = schemas
            .into_iter()
            .map(|schema| Node::new(NodeKind::Schema(schema)))
            // Extensions belong to the database, not to a schema, so they sit
            // beside the schemas rather than inside one of them.
            .chain(std::iter::once(Node::new(NodeKind::Extensions)))
            .collect();
        self.loading = false;
        self.error = None;
        self.changed = false;
        self.selected = 0;
        self.invalidate_rows_cache();
    }

    /// Notes that a statement may have changed the catalogue. What the filter read before
    /// it counts as unread.
    pub fn note_possible_change(&mut self) {
        self.changed = true;
        for root in &mut self.roots {
            root.forget_filter_reading();
            for group in &mut root.children {
                group.forget_filter_reading();
            }
        }
    }

    /// Whether a statement may have changed the catalogue since the schemas were read.
    #[must_use]
    pub const fn may_have_changed(&self) -> bool {
        self.changed
    }

    /// Records a failure to load the tree.
    pub fn set_error(&mut self, error: Diagnostic) {
        self.loading = false;
        self.error = Some(error);
    }

    /// Borrows a node by path.
    #[must_use]
    pub fn node(&self, path: &[usize]) -> Option<&Node> {
        let mut nodes = &self.roots;
        let mut current = None;
        for index in path {
            let node = nodes.get(*index)?;
            nodes = &node.children;
            current = Some(node);
        }
        current
    }

    /// Borrows a node by path, walking down one level at a time.
    fn node_mut(&mut self, path: &[usize]) -> Option<&mut Node> {
        let (first, rest) = path.split_first()?;
        let mut node = self.roots.get_mut(*first)?;
        for index in rest {
            node = node.children.get_mut(*index)?;
        }
        Some(node)
    }

    fn with_rows<R>(&self, f: impl FnOnce(&[TreeRow]) -> R) -> R {
        let filter_raw = self.filter.trim();
        let mut guard = self
            .rows_cache
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cache_valid = guard
            .as_ref()
            .is_some_and(|cache| cache_matches(self, filter_raw, cache));
        if !cache_valid {
            let filter_lower = filter_raw.to_ascii_lowercase();
            let mut rows = Vec::new();
            let mut path = Vec::new();
            for (index, node) in self.roots.iter().enumerate() {
                path.push(index);
                collect_rows(node, &mut path, 0, &filter_lower, &mut rows);
                path.pop();
            }
            *guard = Some(RowsCache {
                filter_raw: filter_raw.to_owned(),
                filter_lower,
                rows,
            });
        }
        let rows = guard
            .as_ref()
            .map_or(&[][..], |cache| cache.rows.as_slice());
        f(rows)
    }

    /// The rows to draw, in order, honouring expansion and the filter.
    #[must_use]
    pub fn rows(&self) -> Vec<TreeRow> {
        self.with_rows(<[TreeRow]>::to_vec)
    }

    /// The currently selected row, if any.
    #[must_use]
    pub fn selected_row(&self) -> Option<TreeRow> {
        self.with_rows(|rows| {
            rows.get(self.selected.min(rows.len().saturating_sub(1)))
                .cloned()
        })
    }

    /// Moves the selection, clamped to the visible rows.
    pub fn move_selection(&mut self, delta: isize) {
        let count = self.with_rows(<[TreeRow]>::len);
        if count == 0 {
            self.selected = 0;
            return;
        }
        let current = isize::try_from(self.selected).unwrap_or(0);
        let next = (current + delta).clamp(0, isize::try_from(count - 1).unwrap_or(0));
        self.selected = usize::try_from(next).unwrap_or(0);
    }

    /// Expands the selected node, returning the load it needs.
    ///
    /// Returns `None` when the node cannot be expanded, is already loaded, or is
    /// already waiting for an answer. What only the filter read is read again, unless the
    /// filter still shows it.
    pub fn expand_selected(&mut self) -> Option<(RequestId, NodePath, MetadataQuery)> {
        let row = self.selected_row()?;
        if !row.expandable {
            return None;
        }
        let path = row.path;
        let query = self.query_for(&path)?;

        let request = self.allocate_request();
        let is_filtered = !self.filter.trim().is_empty();
        let node = self.node_mut(&path)?;
        node.expanded = true;
        if node.pending.is_some() || node.loaded && (is_filtered || !node.by_filter) {
            self.invalidate_rows_cache();
            return None;
        }
        node.pending = Some(request);
        node.asked = request.0;
        node.by_filter = false;
        node.children.clear();
        self.invalidate_rows_cache();
        Some((request, path, query))
    }

    /// Starts reading the closed groups, so that the filter finds what is in them now,
    /// within a limit. Those that nobody has read come first, then those read longest ago,
    /// so that each new filter goes on where the last one stopped. Nothing is opened by this.
    pub fn load_for_filter(&mut self) -> Vec<(RequestId, NodePath, MetadataQuery)> {
        for root in &mut self.roots {
            if let NodeKind::Schema(summary) = &root.kind
                && summary.usable
                && !root.loaded
            {
                root.children = group_nodes(summary);
                root.loaded = true;
            }
        }
        let mut closed = Vec::new();
        for (index, root) in self.roots.iter().enumerate() {
            let groups = match &root.kind {
                NodeKind::Extensions => vec![(vec![index], root)],
                _ => root
                    .children
                    .iter()
                    .enumerate()
                    .map(|(group, node)| (vec![index, group], node))
                    .collect(),
            };
            for (path, node) in groups {
                let is_read = node.loaded && !node.was_refused();
                if node.pending.is_some() || is_read && node.expanded && root.expanded {
                    continue;
                }
                let count = match &node.kind {
                    NodeKind::Group { count, .. } => *count,
                    NodeKind::Extensions => 0,
                    _ => continue,
                };
                closed.push((is_read, node.asked, count, path));
            }
        }
        closed.sort_by_key(|(is_read, asked, ..)| (*is_read, *asked));
        let mut objects = 0i64;
        let mut loads = Vec::new();
        for (.., count, path) in closed {
            let Some(query) = self.query_for(&path) else {
                continue;
            };
            if loads.len() >= FILTER_GROUP_LIMIT
                || objects.saturating_add(count) > FILTER_OBJECT_LIMIT
            {
                continue;
            }
            let request = self.allocate_request();
            let Some(node) = self.node_mut(&path) else {
                continue;
            };
            // What an earlier reading found stays in sight until the answer is there.
            if node.was_refused() {
                node.children.clear();
            }
            node.loaded = false;
            node.pending = Some(request);
            node.asked = request.0;
            node.by_filter = true;
            objects += count;
            loads.push((request, path, query));
        }
        self.invalidate_rows_cache();
        loads
    }

    /// What the filter has not looked in, so that an empty answer is not taken for a
    /// complete one.
    #[must_use]
    pub fn filter_gaps(&self) -> FilterGaps {
        let mut gaps = FilterGaps::default();
        for root in &self.roots {
            if let NodeKind::Schema(summary) = &root.kind
                && !root.loaded
                && summary.usable
            {
                gaps.unread += group_nodes(summary)
                    .iter()
                    .filter(|node| matches!(node.kind, NodeKind::Group { .. }))
                    .count();
                continue;
            }
            let own = matches!(root.kind, NodeKind::Extensions).then_some(root);
            for node in own.into_iter().chain(&root.children) {
                if !matches!(node.kind, NodeKind::Group { .. } | NodeKind::Extensions) {
                    continue;
                }
                if node.pending.is_some() {
                    gaps.reading += 1;
                } else if !node.loaded || node.was_refused() {
                    gaps.unread += 1;
                }
            }
        }
        gaps
    }

    /// Collapses the selected node, or moves to its parent when already closed.
    pub fn collapse_selected(&mut self) {
        let Some(row) = self.selected_row() else {
            return;
        };
        let path = row.path;
        if row.expanded {
            if let Some(node) = self.node_mut(&path) {
                node.expanded = false;
                self.invalidate_rows_cache();
            }
            return;
        }
        if path.len() > 1 {
            let parent = &path[..path.len() - 1];
            if let Some(index) = self.with_rows(|rows| rows.iter().position(|r| r.path == parent)) {
                self.selected = index;
            }
        }
    }

    /// Returns whether any node in the tree is currently expanded.
    #[must_use]
    pub fn has_expanded_nodes(&self) -> bool {
        self.roots.iter().any(node_has_expanded)
    }

    /// Collapses every expanded branch in the tree and keeps the selected root focused.
    pub fn collapse_all(&mut self) -> usize {
        let selected_root = self
            .selected_row()
            .and_then(|row| row.path.first().copied());
        let mut collapsed = 0usize;
        for root in &mut self.roots {
            collapsed += collapse_node_recursive(root);
        }
        self.invalidate_rows_cache();
        // A filter hides roots, so a root's index is not its row.
        self.selected = selected_root
            .and_then(|root| self.with_rows(|rows| rows.iter().position(|row| row.path == [root])))
            .unwrap_or(0);
        collapsed
    }

    /// Clears the active tree filter while keeping the selected node or its
    /// closest visible ancestor focused.
    pub fn clear_filter(&mut self) -> bool {
        if self.filter.is_empty() {
            return false;
        }
        let selected_path = self.selected_row().map(|row| row.path);
        self.filter.clear();
        self.filtering = false;
        self.invalidate_rows_cache();
        self.selected = self.with_rows(|rows| {
            selected_path
                .as_deref()
                .and_then(|path| {
                    (1..=path.len())
                        .rev()
                        .find_map(|len| rows.iter().position(|row| row.path == path[..len]))
                })
                .unwrap_or(0)
                .min(rows.len().saturating_sub(1))
        });
        true
    }

    /// Applies a loaded payload, discarding it when the node moved on.
    ///
    /// Returns whether the payload was used, so a caller can tell a stale answer
    /// from an applied one.
    pub fn apply(&mut self, request: RequestId, path: &[usize], payload: MetadataPayload) -> bool {
        // With a filter, matches from a group above would push the selection away.
        let kept = (!self.filter.is_empty() && self.selected > 0)
            .then(|| self.selected_row())
            .flatten()
            .map(|row| row.path);
        let Some(node) = self.node_mut(path) else {
            return false;
        };
        if node.pending != Some(request) {
            // The node was collapsed and reopened, or the tree was reloaded.
            // Applying this would show an answer to a question nobody asked.
            return false;
        }
        node.pending = None;
        node.loaded = true;
        // The filter also finds the columns of tables that somebody opened.
        let opened: Vec<Node> = std::mem::take(&mut node.children)
            .into_iter()
            .filter(|child| child.loaded)
            .collect();
        node.children = match payload {
            MetadataPayload::Schemas(schemas) => schemas
                .into_iter()
                .map(|schema| Node::new(NodeKind::Schema(schema)))
                .collect(),
            MetadataPayload::Objects(objects) => objects
                .into_iter()
                .map(|object| {
                    let was_opened = opened.iter().find(|node| {
                        matches!(&node.kind, NodeKind::Object(old)
                            if old.name == object.name && old.kind == object.kind)
                    });
                    let mut node = was_opened
                        .cloned()
                        .unwrap_or_else(|| Node::new(NodeKind::Object(object.clone())));
                    node.kind = NodeKind::Object(object);
                    node
                })
                .collect(),
            // Columns first, then indexes: what the relation holds, then what
            // makes it findable. It is the order `psql` prints them in, and the
            // order people read them in.
            MetadataPayload::Relation { columns, indexes } => columns
                .into_iter()
                .map(|column| Node::new(NodeKind::Column(column)))
                .chain(
                    indexes
                        .into_iter()
                        .map(|index| Node::new(NodeKind::Object(index))),
                )
                .collect(),
        };
        if node.children.is_empty() {
            node.children
                .push(Node::new(NodeKind::Message(NOTHING_HERE.to_owned())));
        }
        self.invalidate_rows_cache();
        if let Some(kept) = kept
            && let Some(row) = self.with_rows(|rows| rows.iter().position(|row| row.path == kept))
        {
            self.selected = row;
        }
        true
    }

    /// Records that a load failed, showing the reason in the tree itself.
    pub fn apply_failure(&mut self, request: RequestId, path: &[usize], reason: &str) -> bool {
        let Some(node) = self.node_mut(path) else {
            return false;
        };
        if node.pending != Some(request) {
            return false;
        }
        node.pending = None;
        if node.by_filter && node.has_found() {
            self.invalidate_rows_cache();
            return true;
        }
        node.loaded = true;
        node.children = vec![Node::new(NodeKind::Message(reason.to_owned()))];
        self.invalidate_rows_cache();
        true
    }

    /// Shows a temporary refusal without marking the node loaded permanently.
    pub(crate) fn defer_node(&mut self, request: RequestId, path: &[usize]) {
        if let Some(node) = self.node_mut(path)
            && node.pending == Some(request)
        {
            node.pending = None;
            if node.by_filter && node.has_found() {
                self.invalidate_rows_cache();
                return;
            }
            node.children = [
                crate::postgres::session::CatalogueDeferral::TITLE,
                "Retry node when idle.",
            ]
            .into_iter()
            .map(|line| Node::new(NodeKind::Message(line.to_owned())))
            .collect();
            self.invalidate_rows_cache();
        }
    }

    /// The load a node needs when it is opened.
    fn query_for(&self, path: &[usize]) -> Option<MetadataQuery> {
        let node = self.node(path)?;
        match &node.kind {
            NodeKind::Schema(_) => None,
            NodeKind::Group { schema, kind, .. } => Some(MetadataQuery::Objects {
                schema: schema.clone(),
                kind: *kind,
            }),
            NodeKind::Object(object) => Some(MetadataQuery::Relation {
                schema: object.schema.clone(),
                relation: object.name.clone(),
            }),
            NodeKind::Extensions => Some(MetadataQuery::Extensions),
            NodeKind::Column(_) | NodeKind::Message(_) => None,
        }
    }

    /// Builds the group nodes under a schema, which need no round trip because
    /// the counts arrived with the schema list.
    pub fn expand_schema(&mut self, path: &[usize]) -> bool {
        let is_filtered = !self.filter.trim().is_empty();
        let Some(node) = self.node_mut(path) else {
            return false;
        };
        let NodeKind::Schema(summary) = &node.kind else {
            return false;
        };
        if !summary.usable {
            node.expanded = true;
            node.loaded = true;
            node.children = vec![Node::new(NodeKind::Message(
                "no permission to use this schema".to_owned(),
            ))];
            self.invalidate_rows_cache();
            return true;
        }
        // The groups are made anew, so that opening one reads it again. A filter keeps
        // what it found, and what could not be read gets another try.
        if node.loaded && is_filtered {
            for group in &mut node.children {
                if group.was_refused() {
                    *group = Node::new(group.kind.clone());
                }
            }
        } else {
            node.children = group_nodes(summary);
        }
        node.expanded = true;
        node.loaded = true;
        self.invalidate_rows_cache();
        true
    }

    /// Returns the currently selected object (or parent object when a column is
    /// selected) together with any loaded child columns in display order.
    #[must_use]
    pub fn selected_object_with_columns(&self) -> Option<(&ObjectSummary, Vec<&ColumnInfo>)> {
        let row = self.selected_row()?;
        let node = self.node(&row.path)?;
        let object_node = match &node.kind {
            NodeKind::Object(_) => node,
            NodeKind::Column(_) if row.path.len() >= 2 => {
                self.node(&row.path[..row.path.len() - 1])?
            }
            _ => return None,
        };
        let NodeKind::Object(object) = &object_node.kind else {
            return None;
        };
        let columns = object_node
            .children
            .iter()
            .filter_map(|child| match &child.kind {
                NodeKind::Column(column) => Some(column),
                _ => None,
            })
            .collect();
        Some((object, columns))
    }

    /// Returns the currently selected column node together with its parent
    /// object summary, or `None` when a non-column node is selected.
    #[must_use]
    pub fn selected_column_with_parent(&self) -> Option<(&ObjectSummary, &ColumnInfo)> {
        let row = self.selected_row()?;
        let node = self.node(&row.path)?;
        let NodeKind::Column(column) = &node.kind else {
            return None;
        };
        if row.path.len() < 2 {
            return None;
        }
        let parent_node = self.node(&row.path[..row.path.len() - 1])?;
        let NodeKind::Object(object) = &parent_node.kind else {
            return None;
        };
        Some((object, column))
    }
}

/// The groups in a schema. Their counts came with the schema.
fn group_nodes(summary: &SchemaSummary) -> Vec<Node> {
    let groups: Vec<Node> = ObjectKind::IN_SCHEMA
        .iter()
        .filter_map(|kind| {
            let count = summary.count(*kind);
            (count > 0).then(|| {
                Node::new(NodeKind::Group {
                    schema: summary.name.clone(),
                    kind: *kind,
                    count,
                })
            })
        })
        .collect();
    if groups.is_empty() {
        vec![Node::new(NodeKind::Message(NOTHING_HERE.to_owned()))]
    } else {
        groups
    }
}

fn node_to_row(node: &Node, path: &[usize], depth: usize) -> TreeRow {
    TreeRow {
        depth,
        label: node.label(),
        detail: node.detail(),
        row_kind: node.row_kind(),
        expandable: node.is_expandable(),
        expanded: node.expanded,
        loading: node.pending.is_some(),
        path: path.to_vec(),
    }
}

/// Flattens a node and its visible descendants without per-node temporary
/// child vectors or path clones for skipped subtrees.
fn collect_rows(
    node: &Node,
    path: &mut Vec<usize>,
    depth: usize,
    filter: &str,
    rows: &mut Vec<TreeRow>,
) {
    let matches = filter.is_empty() || node_label_contains_ascii_icase(&node.kind, filter);
    if matches {
        rows.push(node_to_row(node, path, depth));
        if node.expanded || !filter.is_empty() {
            for (index, child) in node.children.iter().enumerate() {
                path.push(index);
                collect_rows(child, path, depth + 1, filter, rows);
                path.pop();
            }
        }
    } else if !filter.is_empty() {
        let insert_at = rows.len();
        for (index, child) in node.children.iter().enumerate() {
            path.push(index);
            collect_rows(child, path, depth + 1, filter, rows);
            path.pop();
        }
        // A node is shown when something beneath it matches, keeping a filtered
        // tree navigable instead of showing orphaned leaves.
        if rows.len() > insert_at {
            rows.insert(insert_at, node_to_row(node, path, depth));
        }
    }
}

fn cache_matches(tree: &ObjectTree, filter_raw: &str, cache: &RowsCache) -> bool {
    if cache.filter_raw != filter_raw {
        return false;
    }
    let mut path = Vec::new();
    let mut cursor = 0usize;
    for (index, node) in tree.roots.iter().enumerate() {
        path.push(index);
        let ok = subtree_matches_cached(
            node,
            &mut path,
            0,
            &cache.filter_lower,
            &cache.rows,
            &mut cursor,
        );
        path.pop();
        if ok.is_none() {
            return false;
        }
    }
    cursor == cache.rows.len()
}

fn subtree_matches_cached(
    node: &Node,
    path: &mut Vec<usize>,
    depth: usize,
    filter_lower: &str,
    rows: &[TreeRow],
    cursor: &mut usize,
) -> Option<bool> {
    if filter_lower.is_empty() {
        let row = rows.get(*cursor)?;
        if !node_matches_row(node, path, depth, row) {
            return None;
        }
        *cursor += 1;
        if node.expanded {
            for (index, child) in node.children.iter().enumerate() {
                path.push(index);
                let ok = subtree_matches_cached(child, path, depth + 1, filter_lower, rows, cursor);
                path.pop();
                ok?;
            }
        }
        return Some(true);
    }

    let label_hit = node_label_contains_ascii_icase(&node.kind, filter_lower);
    let self_in_cache = rows
        .get(*cursor)
        .is_some_and(|row| node_matches_row(node, path, depth, row));
    if label_hit && !self_in_cache {
        return None;
    }
    if self_in_cache {
        *cursor += 1;
    }
    let mut child_hit = false;
    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        let ok = subtree_matches_cached(child, path, depth + 1, filter_lower, rows, cursor);
        path.pop();
        child_hit |= ok?;
    }
    let should_be_shown = label_hit || child_hit;
    (should_be_shown == self_in_cache).then_some(should_be_shown)
}

fn node_matches_row(node: &Node, path: &[usize], depth: usize, row: &TreeRow) -> bool {
    row.depth == depth
        && row.expanded == node.expanded
        && row.loading == node.pending.is_some()
        && row.expandable == node.is_expandable()
        && row.path == path
        && row.row_kind == node.row_kind()
        && label_matches(&node.kind, &row.label)
        && detail_matches(&node.kind, row.detail.as_deref())
}

fn label_matches(kind: &NodeKind, label: &str) -> bool {
    match kind {
        NodeKind::Schema(summary) => label == summary.name,
        NodeKind::Group { kind, count, .. } => label
            .strip_prefix(kind.plural())
            .and_then(|rest| rest.strip_prefix(" ("))
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(|digits| digits.parse::<i64>().ok() == Some(*count)),
        NodeKind::Object(object) => label == object.name,
        NodeKind::Column(column) => label == column.name,
        NodeKind::Extensions => label == "extensions",
        NodeKind::Message(text) => label == text,
    }
}

fn detail_matches(kind: &NodeKind, detail: Option<&str>) -> bool {
    match kind {
        NodeKind::Schema(summary) => {
            if summary.usable {
                detail.is_none()
            } else {
                detail == Some("no permission")
            }
        }
        NodeKind::Group { .. } | NodeKind::Message(_) | NodeKind::Extensions => detail.is_none(),
        NodeKind::Object(object) => detail == object.tree_detail().as_deref(),
        NodeKind::Column(column) => {
            let Some(detail) = detail else {
                return false;
            };
            let Some(rest) = detail.strip_prefix(&column.data_type) else {
                return false;
            };
            if column.primary_key {
                rest == ", primary key"
            } else if !column.nullable {
                rest == ", not null"
            } else {
                rest.is_empty()
            }
        }
    }
}

fn contains_ascii_icase(haystack: &str, lower_needle: &str) -> bool {
    if lower_needle.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    let n = lower_needle.as_bytes();
    h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

fn node_label_contains_ascii_icase(kind: &NodeKind, lower_filter: &str) -> bool {
    match kind {
        NodeKind::Schema(summary) => contains_ascii_icase(&summary.name, lower_filter),
        NodeKind::Group { kind, count, .. } => {
            use std::io::Write;
            let mut count_buf = [0u8; 24];
            let mut cursor = std::io::Cursor::new(&mut count_buf[..]);
            let _ = write!(cursor, " ({count})");
            let count_len = cursor.position() as usize;
            let count_str = std::str::from_utf8(&count_buf[..count_len]).unwrap_or("");
            let plural = kind.plural();
            if contains_ascii_icase(plural, lower_filter)
                || contains_ascii_icase(count_str, lower_filter)
            {
                return true;
            }
            // Match across the boundary between `plural` and ` ({count})`.
            let full = format!("{plural}{count_str}");
            contains_ascii_icase(&full, lower_filter)
        }
        NodeKind::Object(object) => contains_ascii_icase(&object.name, lower_filter),
        NodeKind::Column(column) => contains_ascii_icase(&column.name, lower_filter),
        NodeKind::Extensions => contains_ascii_icase("extensions", lower_filter),
        // It says something about the tree and names nothing in the database.
        NodeKind::Message(_) => false,
    }
}

fn node_has_expanded(node: &Node) -> bool {
    node.expanded || node.children.iter().any(node_has_expanded)
}

fn collapse_node_recursive(node: &mut Node) -> usize {
    let mut collapsed = usize::from(node.expanded);
    node.expanded = false;
    for child in &mut node.children {
        collapsed += collapse_node_recursive(child);
    }
    collapsed
}

#[cfg(test)]
mod tests;
