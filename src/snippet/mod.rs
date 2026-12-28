//! Persistent scratchpads and SQL snippet library.

use crate::diagnostics::{Diagnostic, DiagnosticKind};
use crate::platform::{FileVersion, ReviewedRemoval};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Category classification for SQL snippets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SnippetCategory {
    /// All categories included.
    #[default]
    All,
    /// Database administration, locks, and maintenance.
    Admin,
    /// Performance diagnostics, cache hit ratios, and bloat.
    Performance,
    /// Common SQL design patterns, pagination, and templates.
    Patterns,
    /// Custom user-defined snippets and scratchpads.
    User,
}

impl SnippetCategory {
    /// Human-readable label for capsules and tabs.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Admin => "ADMIN",
            Self::Performance => "PERFORMANCE",
            Self::Patterns => "PATTERNS",
            Self::User => "USER",
        }
    }

    /// Cycles to the next category in order.
    #[must_use]
    pub const fn next(&self) -> Self {
        match self {
            Self::All => Self::Admin,
            Self::Admin => Self::Performance,
            Self::Performance => Self::Patterns,
            Self::Patterns => Self::User,
            Self::User => Self::All,
        }
    }
}

/// An individual SQL snippet or scratchpad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    /// Unique identifier / filename slug.
    pub id: String,
    /// Short name for display.
    pub name: String,
    /// Human-readable title.
    pub title: String,
    /// Detailed description of the snippet's purpose and usage.
    pub description: String,
    /// Categorical domain.
    pub category: SnippetCategory,
    /// The executable SQL query or template text.
    pub sql: String,
    /// Whether this is a shipped built-in snippet.
    pub is_builtin: bool,
    /// Optional underlying filesystem path if persisted.
    pub path: Option<PathBuf>,
    /// Identity of the exact persisted bytes reviewed for removal.
    #[serde(skip)]
    pub version: Option<FileVersion>,
}

/// Saves the editor text under an unused `user-snippet-N` name.
///
/// Publishing without replacement protects an existing entry even if another
/// capture selects the same name. A recovery sibling also reserves its name.
pub fn capture_editor(directory: &Path, sql: &str) -> Result<Snippet, Diagnostic> {
    const ATTEMPTED: &str = "capturing the editor as a snippet";
    const DESCRIPTION: &str = "Saved from active editor buffer.";
    let category = SnippetCategory::User;
    if sql.trim().is_empty() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "the editor has no SQL to save",
            ATTEMPTED,
        )
        .next_action("add SQL to the editor before capturing a snippet"));
    }

    fs::create_dir_all(directory).map_err(|error| storage_error(directory, ATTEMPTED, &error))?;
    check_directory(directory, ATTEMPTED)?;
    for number in 1_u64..=u64::MAX {
        let id = format!("user-snippet-{number}");
        let path = directory.join(format!("{id}.sql"));
        if entry_exists(&path, ATTEMPTED)? || entry_exists(&removed_sibling(&path), ATTEMPTED)? {
            continue;
        }
        let text = encode_snippet(&id, DESCRIPTION, category, sql);
        match crate::platform::write_new_atomic(&path, text.as_bytes()) {
            Ok(()) => {
                return Ok(Snippet {
                    name: id.clone(),
                    title: id.clone(),
                    id,
                    description: DESCRIPTION.to_owned(),
                    category,
                    sql: sql.to_owned(),
                    is_builtin: false,
                    path: Some(path),
                    version: Some(FileVersion::from_bytes(text.as_bytes())),
                });
            }
            Err(error) if destination_exists(&error, &path) => continue,
            Err(error) => return Err(storage_error(&path, ATTEMPTED, &error)),
        }
    }
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        "no unused snippet name remains",
        ATTEMPTED,
    )
    .next_action("move older snippets out of the configured directory before retrying"))
}

/// Moves a reviewed user snippet to its `.removed` sibling without replacing it.
pub fn remove_reviewed(
    directory: &Path,
    id: &str,
    reviewed_path: &Path,
    version: FileVersion,
) -> Result<ReviewedRemoval, Diagnostic> {
    const ATTEMPTED: &str = "removing a user snippet";
    SnippetLibrary::validate_name(id)?;
    let path = directory.join(format!("{id}.sql"));
    if path.as_os_str() != reviewed_path.as_os_str() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "the snippet name does not match the reviewed file in the configured directory",
            ATTEMPTED,
        )
        .next_action("reopen the snippet library and review the file again"));
    }
    check_directory(directory, ATTEMPTED)?;
    let metadata = path
        .symlink_metadata()
        .map_err(|error| storage_error(&path, ATTEMPTED, &error))?;
    if !metadata.is_file() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "a user snippet must be a regular file",
            ATTEMPTED,
        )
        .next_action("reopen the snippet library and select a regular .sql file"));
    }

    crate::platform::move_reviewed_file(
        &path,
        removed_sibling(&path),
        version,
        ATTEMPTED,
        "reopen the snippet library and review the file again",
    )
}

fn removed_sibling(path: &Path) -> PathBuf {
    path.with_extension("sql.removed")
}

fn check_directory(directory: &Path, attempted: &str) -> Result<(), Diagnostic> {
    // Inspect the directory entry itself even if a caller supplies a trailing
    // separator or `.` component, which would otherwise follow a symlink.
    let directory_entry: PathBuf = directory.components().collect();
    let metadata = directory_entry
        .symlink_metadata()
        .map_err(|error| storage_error(directory, attempted, &error))?;
    if metadata.is_dir() {
        return Ok(());
    }
    Err(Diagnostic::new(
        DiagnosticKind::Usage,
        format!("{} must be a real snippets directory", directory.display()),
        attempted,
    )
    .next_action("use a regular directory for snippets"))
}

fn entry_exists(path: &Path, attempted: &str) -> Result<bool, Diagnostic> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(storage_error(path, attempted, &error)),
    }
}

fn destination_exists(error: &io::Error, path: &Path) -> bool {
    error.kind() == io::ErrorKind::AlreadyExists
        || (cfg!(windows)
            && error.kind() == io::ErrorKind::PermissionDenied
            && path.symlink_metadata().is_ok())
}

fn storage_error(path: &Path, attempted: &str, error: &io::Error) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!("could not access {}", path.display()),
        attempted,
    )
    .likely_cause(error.to_string())
    .next_action("check the snippets directory and reopen the library before retrying")
}

fn encode_snippet(title: &str, description: &str, category: SnippetCategory, sql: &str) -> String {
    // A second line would be read back as part of the SQL.
    let line = |text: &str| text.replace(['\r', '\n'], " ");
    format!(
        "-- Title: {}\n-- Description: {}\n-- Category: {}\n\n{sql}",
        line(title),
        line(description),
        category.label()
    )
}

fn decode_snippet(stem: &str, content: &str) -> (String, String, SnippetCategory, String) {
    // The writer puts three metadata lines and a blank separator before the
    // SQL. Split only that header so every byte after it belongs to the SQL.
    let mut sections = content.splitn(5, '\n');
    if let (Some(title), Some(description), Some(category), Some("" | "\r"), Some(sql)) = (
        sections
            .next()
            .and_then(|line| line.strip_prefix("-- Title:")),
        sections
            .next()
            .and_then(|line| line.strip_prefix("-- Description:")),
        sections
            .next()
            .and_then(|line| line.strip_prefix("-- Category:")),
        sections.next(),
        sections.next(),
    ) {
        return (
            title.trim().to_owned(),
            description.trim().to_owned(),
            decode_category(category),
            sql.to_owned(),
        );
    }

    // Older and hand-written snippets can have a partial metadata header.
    let mut title = stem.to_owned();
    let mut description = String::new();
    let mut category = SnippetCategory::User;
    let mut sql_lines = Vec::new();
    for line in content.lines() {
        if let Some(value) = line.strip_prefix("-- Title:") {
            title = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("-- Description:") {
            description = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("-- Category:") {
            category = decode_category(value);
        } else {
            sql_lines.push(line);
        }
    }
    (
        title,
        description,
        category,
        sql_lines.join("\n").trim().to_owned(),
    )
}

fn decode_category(value: &str) -> SnippetCategory {
    match value.trim().to_lowercase().as_str() {
        "admin" => SnippetCategory::Admin,
        "performance" => SnippetCategory::Performance,
        "patterns" => SnippetCategory::Patterns,
        _ => SnippetCategory::User,
    }
}

/// Library managing built-in and user-saved SQL snippets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetLibrary {
    /// All loaded snippets.
    pub snippets: Vec<Snippet>,
    /// Selected index within the filtered view.
    pub selected_idx: usize,
    /// Active category filter.
    pub category_filter: SnippetCategory,
    /// Active search filter query.
    pub filter_query: String,
}

impl Default for SnippetLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl SnippetLibrary {
    /// Creates a new library pre-populated with curated built-in snippets.
    #[must_use]
    pub fn new() -> Self {
        let mut lib = Self {
            snippets: Vec::new(),
            selected_idx: 0,
            category_filter: SnippetCategory::All,
            filter_query: String::new(),
        };
        lib.load_builtins();
        lib
    }

    /// Loads curated built-in PostgreSQL snippets into the library.
    pub fn load_builtins(&mut self) {
        self.snippets = vec![
            Snippet {
                id: "cache-hit-ratio".into(),
                name: "cache-hit-ratio".into(),
                title: "Buffer Cache Hit Ratios".into(),
                description: "Calculates buffer cache hit ratio across all user tables and indexes (>99% is optimal).".into(),
                category: SnippetCategory::Performance,
                sql: r#"SELECT
  'index hit rate' AS metric,
  round((sum(idx_blks_hit))::numeric / nullif(sum(idx_blks_hit + idx_blks_read), 0) * 100, 2) AS hit_ratio_pct
FROM pg_statio_user_indexes
UNION ALL
SELECT
  'table hit rate' AS metric,
  round((sum(heap_blks_hit))::numeric / nullif(sum(heap_blks_hit) + sum(heap_blks_read), 0) * 100, 2) AS hit_ratio_pct
FROM pg_statio_user_tables;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
            Snippet {
                id: "table-sizes".into(),
                name: "table-sizes".into(),
                title: "Top 20 Relations by Disk Size".into(),
                description: "Lists largest database tables with segregated heap and index sizes.".into(),
                category: SnippetCategory::Performance,
                sql: r#"SELECT
  schemaname || '.' || relname AS relation,
  pg_size_pretty(pg_total_relation_size(relid)) AS total_size,
  pg_size_pretty(pg_relation_size(relid)) AS table_size,
  pg_size_pretty(pg_total_relation_size(relid) - pg_relation_size(relid)) AS index_size
FROM pg_catalog.pg_statio_user_tables
ORDER BY pg_total_relation_size(relid) DESC
LIMIT 20;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
            Snippet {
                id: "active-locks".into(),
                name: "active-locks".into(),
                title: "Blocking Locks & Waiter Hierarchy".into(),
                description: "Surfaces blocked queries and their blocking processes across the cluster.".into(),
                category: SnippetCategory::Admin,
                sql: r#"SELECT
  blocked_locks.pid AS blocked_pid,
  blocked_activity.usename AS blocked_user,
  blocking_locks.pid AS blocking_pid,
  blocking_activity.usename AS blocking_user,
  blocked_activity.query AS blocked_statement,
  blocking_activity.query AS blocking_statement
FROM pg_catalog.pg_locks blocked_locks
JOIN pg_catalog.pg_stat_activity blocked_activity ON blocked_activity.pid = blocked_locks.pid
JOIN pg_catalog.pg_locks blocking_locks
  ON blocking_locks.locktype = blocked_locks.locktype
  AND blocking_locks.database IS NOT DISTINCT FROM blocked_locks.database
  AND blocking_locks.relation IS NOT DISTINCT FROM blocked_locks.relation
  AND blocking_locks.page IS NOT DISTINCT FROM blocked_locks.page
  AND blocking_locks.tuple IS NOT DISTINCT FROM blocked_locks.tuple
  AND blocking_locks.virtualxid IS NOT DISTINCT FROM blocked_locks.virtualxid
  AND blocking_locks.transactionid IS NOT DISTINCT FROM blocked_locks.transactionid
  AND blocking_locks.classid IS NOT DISTINCT FROM blocked_locks.classid
  AND blocking_locks.objid IS NOT DISTINCT FROM blocked_locks.objid
  AND blocking_locks.objsubid IS NOT DISTINCT FROM blocked_locks.objsubid
  AND blocking_locks.pid != blocked_locks.pid
JOIN pg_catalog.pg_stat_activity blocking_activity ON blocking_activity.pid = blocking_locks.pid
WHERE NOT blocked_locks.granted;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
            Snippet {
                id: "index-bloat".into(),
                name: "index-bloat".into(),
                title: "Index Scan Telemetry & Sizes".into(),
                description: "Lists largest user indexes alongside scan counts to detect unused or bloated indexes.".into(),
                category: SnippetCategory::Performance,
                sql: r#"SELECT
  schemaname || '.' || relname AS table_name,
  indexrelname AS index_name,
  pg_size_pretty(pg_relation_size(indexrelid)) AS index_size,
  idx_scan AS number_of_scans
FROM pg_stat_user_indexes
ORDER BY pg_relation_size(indexrelid) DESC
LIMIT 25;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
            Snippet {
                id: "kill-idle-tx".into(),
                name: "kill-idle-tx".into(),
                title: "Find Idle-in-Transaction Backends".into(),
                description: "Identifies connections lingering idle in transaction for over 5 minutes.".into(),
                category: SnippetCategory::Admin,
                sql: r#"SELECT
  pid,
  usename,
  now() - state_change AS idle_duration,
  query
FROM pg_stat_activity
WHERE state = 'idle in transaction'
  AND (now() - state_change) > interval '5 minutes'
ORDER BY idle_duration DESC;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
            Snippet {
                id: "keyset-pagination".into(),
                name: "keyset-pagination".into(),
                title: "Keyset (Cursor) Pagination Pattern".into(),
                description: "Constant-time pagination pattern avoiding costly OFFSET scans.".into(),
                category: SnippetCategory::Patterns,
                sql: r#"-- Keyset Pagination Pattern
SELECT id, created_at, title
FROM articles
WHERE (created_at, id) < ('2026-11-12 00:00:00', 1000)
ORDER BY created_at DESC, id DESC
LIMIT 25;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
            Snippet {
                id: "upsert-conflict".into(),
                name: "upsert-conflict".into(),
                title: "Atomic Upsert (ON CONFLICT DO UPDATE)".into(),
                description: "Idempotent insert with automated column updates upon unique constraint collision.".into(),
                category: SnippetCategory::Patterns,
                sql: r#"-- Atomic Upsert Template
INSERT INTO accounts (id, email, updated_at)
VALUES (1, 'user@example.com', now())
ON CONFLICT (id) DO UPDATE
SET email = EXCLUDED.email,
    updated_at = now()
RETURNING id, updated_at;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
            Snippet {
                id: "audit-trigger".into(),
                name: "audit-trigger".into(),
                title: "Row-Level Audit Trail Trigger".into(),
                description: "Trigger function recording table mutations, session user, and timestamp.".into(),
                category: SnippetCategory::Patterns,
                sql: r#"-- Row-Level Audit Trail Trigger
CREATE OR REPLACE FUNCTION record_audit_trail()
RETURNS TRIGGER AS $$
BEGIN
  INSERT INTO audit_log (table_name, operation, record_id, changed_at, changed_by)
  VALUES (TG_TABLE_NAME, TG_OP, OLD.id, now(), session_user);
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;"#.into(),
                is_builtin: true,
                path: None,
                version: None,
            },
        ];
    }

    /// Returns the slice of snippets matching the current category filter and query.
    #[must_use]
    pub fn filtered_snippets(&self) -> Vec<&Snippet> {
        let q = self.filter_query.trim().to_lowercase();
        self.snippets
            .iter()
            .filter(|s| {
                if self.category_filter != SnippetCategory::All
                    && s.category != self.category_filter
                {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                s.name.to_lowercase().contains(&q)
                    || s.title.to_lowercase().contains(&q)
                    || s.description.to_lowercase().contains(&q)
                    || s.sql.to_lowercase().contains(&q)
            })
            .collect()
    }

    /// Total count of all snippets.
    #[must_use]
    pub fn total_count(&self) -> usize {
        self.snippets.len()
    }

    /// Currently selected snippet, if any.
    #[must_use]
    pub fn selected_snippet(&self) -> Option<&Snippet> {
        let filtered = self.filtered_snippets();
        if filtered.is_empty() {
            None
        } else {
            let idx = self.selected_idx.min(filtered.len().saturating_sub(1));
            Some(filtered[idx])
        }
    }

    /// Moves the selection cursor by `delta`.
    pub fn move_selection(&mut self, delta: isize) {
        let count = self.filtered_snippets().len();
        if count == 0 {
            self.selected_idx = 0;
            return;
        }
        let current = self.selected_idx as isize;
        let new_idx = (current + delta).clamp(0, (count as isize).saturating_sub(1));
        self.selected_idx = new_idx as usize;
    }

    /// Cycles the active category filter.
    pub fn cycle_category(&mut self) {
        self.category_filter = self.category_filter.next();
        self.selected_idx = 0;
    }

    /// Validates a snippet slug name according to safety boundary rules.
    pub fn validate_name(name: &str) -> Result<(), Diagnostic> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "snippet name cannot be empty",
                "validating snippet name",
            )
            .next_action("provide a non-empty name such as 'my-query'"));
        }
        if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "snippet name cannot contain path separators or '..'",
                "validating snippet name",
            )
            .next_action("use only alphanumeric characters, dashes, and underscores"));
        }
        if trimmed.contains(':') || trimmed.chars().any(char::is_control) {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a snippet name cannot contain a colon or control characters",
                "validating snippet name",
            )
            .next_action("use only alphanumeric characters, dashes, and underscores"));
        }
        Ok(())
    }

    /// Adds a user snippet and optionally writes it to disk if `directory` is provided.
    ///
    /// A file of that name is refused unless `replace` is set.
    #[allow(clippy::too_many_arguments)]
    pub fn add_user_snippet(
        &mut self,
        name: &str,
        title: &str,
        description: &str,
        category: SnippetCategory,
        sql: &str,
        directory: Option<&Path>,
        replace: bool,
    ) -> Result<&Snippet, Diagnostic> {
        Self::validate_name(name)?;

        let id = name.trim().to_lowercase().replace(' ', "-");
        let (path, version) = if let Some(dir) = directory {
            std::fs::create_dir_all(dir).map_err(|e| {
                Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("could not create snippets directory {}: {e}", dir.display()),
                    "saving snippet",
                )
            })?;
            check_directory(dir, "saving snippet")?;
            let file_path = dir.join(format!("{id}.sql"));
            let text = encode_snippet(title, description, category, sql);
            let version = FileVersion::from_bytes(text.as_bytes());
            let written = if replace {
                crate::platform::write_atomic(&file_path, text.as_bytes())
            } else {
                crate::platform::write_new_atomic(&file_path, text.as_bytes())
            };
            written.map_err(|e| {
                if !replace && destination_exists(&e, &file_path) {
                    return Diagnostic::new(
                        DiagnosticKind::Usage,
                        format!("snippet '{id}' already exists: {}", file_path.display()),
                        "saving snippet",
                    )
                    .next_action("choose another name, or pass --force to replace it");
                }
                Diagnostic::new(
                    DiagnosticKind::Usage,
                    format!("could not write snippet file {}: {e}", file_path.display()),
                    "saving snippet",
                )
            })?;
            (Some(file_path), Some(version))
        } else {
            (None, None)
        };

        // Remove existing snippet with same id if present
        self.snippets.retain(|s| s.id != id);

        self.snippets.push(Snippet {
            id: id.clone(),
            name: name.trim().to_string(),
            title: title.trim().to_string(),
            description: description.trim().to_string(),
            category,
            sql: sql.to_string(),
            is_builtin: false,
            path,
            version,
        });

        let idx = self.snippets.len() - 1;
        Ok(&self.snippets[idx])
    }

    /// Loads custom user snippets from a directory.
    pub fn load_user_directory(&mut self, directory: &Path) {
        if check_directory(directory, "loading user snippets").is_err() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("sql") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !path
                .symlink_metadata()
                .is_ok_and(|metadata| metadata.is_file())
            {
                continue;
            }
            let Ok(mut file) = crate::platform::open_regular_file(&path) else {
                continue;
            };
            let mut content = String::new();
            if file.read_to_string(&mut content).is_err() {
                continue;
            }
            let version = FileVersion::from_bytes(content.as_bytes());

            let (title, description, category, sql) = decode_snippet(stem, &content);
            let id = stem.to_string();
            // The user's own file wins over a built-in with the same id.
            self.snippets.retain(|s| s.id != id);
            self.snippets.push(Snippet {
                id,
                name: stem.to_string(),
                title,
                description,
                category,
                sql,
                is_builtin: false,
                path: Some(path),
                version: Some(version),
            });
        }
    }
}

#[cfg(test)]
mod tests;
