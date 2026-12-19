//! Saved queries: ordinary `.sql` files in a directory the user owns.
//!
//! `config paths` has advertised this directory since the first release and
//! nothing wrote to it. It does now, and deliberately as plain files: a query
//! saved here can be opened in any editor, kept in a repository, sent to a
//! colleague, or read by `psql`. Nothing about it is this product's format.
//!
//! Queries may live directly in the root directory (`monthly-revenue`) or inside
//! a single-level collection folder (`billing/monthly-revenue`). Optional header
//! comments (`-- @tag:`, `-- @tags:`, `-- @description:`) supply metadata while
//! keeping every file 100% valid PostgreSQL SQL.
//!
//! A name is not a path. Every segment is checked before it reaches the
//! filesystem: at most one `/`, no `\`, no `..`, no control characters, no
//! Windows-reserved device names, and non-symlink directory/file checks on disk.
//! That check is a security boundary and is tested as one.

use crate::diagnostics::{Diagnostic, DiagnosticKind, redact_text};
use crate::platform::{FileVersion, ReviewedRemoval, ReviewedWrite};
use std::borrow::Cow;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Names Windows will not give to a file, whatever extension follows them.
const RESERVED_ON_WINDOWS: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The extension every saved query has.
pub const EXTENSION: &str = "sql";

/// Maximum `.sql` file size saved, opened, or listed by the library (1 MiB).
pub const MAX_QUERY_FILE_BYTES: u64 = 1_048_576;

/// Maximum number of lines retained in [`SavedQuery::preview`].
pub const MAX_PREVIEW_LINES: usize = 24;

/// Maximum byte budget retained in [`SavedQuery::preview`].
pub const MAX_PREVIEW_BYTES: usize = 2048;

/// One saved query.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SavedQuery {
    /// Name that resolves to `path`, including the extension when needed to
    /// identify the file exactly (for example `billing/report.SQL`).
    pub name: String,
    /// Optional single-level collection directory name (for example `billing`).
    pub collection: Option<String>,
    /// Normalized tags parsed from `-- @tag:` or `-- @tags:` header comments.
    pub tags: Vec<String>,
    /// Optional description parsed from `-- @description:` header comments.
    pub description: Option<String>,
    /// Where it is.
    pub path: PathBuf,
    /// The bounded file contents observed when this entry was listed.
    #[serde(skip)]
    pub version: Option<FileVersion>,
    /// The first line of it, for the list.
    pub summary: String,
    /// Bounded, display-safe multi-line SQL preview.
    pub preview: String,
}

/// The exact saved-query file associated with an editor buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedQueryRevision {
    /// The path observed when the file was listed or saved.
    pub path: PathBuf,
    /// The raw-byte identity observed at that path.
    pub version: FileVersion,
}

/// The caller's intent when saving a named query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedQueryWriteIntent {
    /// Create a new file, or continue an existing association when supplied.
    Save(Option<SavedQueryRevision>),
    /// Replace only the exact file that the user explicitly reviewed.
    Replace(SavedQueryRevision),
}

/// Result of an intent-aware saved-query write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedQueryWrite {
    /// The bytes were published, optionally retaining the previous bytes.
    Saved {
        /// Identity of the bytes now stored at the target.
        revision: SavedQueryRevision,
        /// Recovery copy of replaced bytes, when one was retained.
        recovery: Option<PathBuf>,
    },
    /// An occupied target needs explicit review before replacement.
    Review(SavedQueryRevision),
    /// The reviewed association disappeared or changed.
    Changed,
}

/// The directory saved queries live in.
#[derive(Debug, Clone)]
pub struct Library {
    directory: PathBuf,
}

impl Library {
    /// Opens the library at the configured location.
    #[must_use]
    pub fn new(directory: &Path) -> Self {
        Self {
            directory: directory.to_path_buf(),
        }
    }

    /// Where the files are.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The file a name refers to, refusing anything that is not a flat name or
    /// single-level `collection/query-name`.
    ///
    /// This is the lexical name boundary: at most one `/`, non-empty segments
    /// before and after `/`, no `\` separators, no `.` or `..`, no `:`, no
    /// control characters, and no Windows-reserved device names in either segment.
    /// Everything else in this module goes through here. Reads and writes also
    /// refuse linked/non-regular entries via `symlink_metadata`.
    pub fn path_for(&self, name: &str) -> Result<PathBuf, Diagnostic> {
        self.resolve_target(name).map(|(_, path)| path)
    }

    /// Resolves a query name into its optional collection name and safe path.
    fn resolve_target(&self, name: &str) -> Result<(Option<String>, PathBuf), Diagnostic> {
        let (collection, file) =
            parse_save_name(name).map_err(|error| invalid_name(name, error.reason))?;
        let path = match collection {
            Some(collection) => self.directory.join(collection).join(file.as_ref()),
            None => self.directory.join(file.as_ref()),
        };
        Ok((collection.map(str::to_owned), path))
    }

    /// Saves a query, replacing one of the same name.
    ///
    /// Replacing is the expected behaviour of saving under a name you chose;
    /// the editor is where the previous text was, and it is still there.
    pub fn save(&self, name: &str, sql: &str) -> Result<PathBuf, Diagnostic> {
        let (collection, path) = self.resolve_target(name)?;
        let text = saved_query_text(&path, sql)?;
        self.prepare_write_target(collection.as_deref())?;
        self.check_entry(&path)?;
        crate::platform::write_atomic(&path, text.as_bytes())
            .map_err(|err| self.failure("writing to", &err))?;
        Ok(path)
    }

    /// Saves according to an editor-owned identity and never silently replaces
    /// an occupied target that was not reviewed.
    pub(crate) fn save_with_intent(
        &self,
        name: &str,
        sql: &str,
        intent: &SavedQueryWriteIntent,
    ) -> Result<SavedQueryWrite, Diagnostic> {
        let (collection, path) = self.resolve_target(name)?;
        let text = saved_query_text(&path, sql)?;
        let bytes = text.as_bytes();
        let associated = match intent {
            SavedQueryWriteIntent::Replace(target) => {
                if path.as_os_str() != target.path.as_os_str() {
                    return Ok(SavedQueryWrite::Changed);
                }
                if let Some(col) = collection {
                    self.check_collection_dir(&self.directory.join(col))?;
                }
                if self.check_entry(&path)? {
                    return self.write_reviewed_bytes(&path, bytes, target.version);
                }
                return Ok(SavedQueryWrite::Changed);
            }
            SavedQueryWriteIntent::Save(associated) => associated.as_ref(),
        };
        self.prepare_write_target(collection.as_deref())?;
        if self.check_entry(&path)? {
            let target = self.current_query_revision(&path)?;
            if associated.is_some_and(|known| {
                known.path.as_os_str() == path.as_os_str() && known.version == target.version
            }) {
                return self.write_reviewed_bytes(&path, bytes, target.version);
            }
            return Ok(SavedQueryWrite::Review(target));
        }

        match crate::platform::write_new_atomic(&path, bytes) {
            Ok(()) => Ok(SavedQueryWrite::Saved {
                revision: SavedQueryRevision {
                    path,
                    version: FileVersion::from_bytes(bytes),
                },
                recovery: None,
            }),
            Err(error)
                if error.kind() == std::io::ErrorKind::AlreadyExists
                    || (cfg!(windows) && error.kind() == std::io::ErrorKind::PermissionDenied) =>
            {
                if self.check_entry(&path)? {
                    return self
                        .current_query_revision(&path)
                        .map(SavedQueryWrite::Review);
                }
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    return Ok(SavedQueryWrite::Changed);
                }
                Err(self.failure("writing to", &error))
            }
            Err(error) => Err(self.failure("writing to", &error)),
        }
    }

    fn prepare_write_target(&self, collection: Option<&str>) -> Result<(), Diagnostic> {
        std::fs::create_dir_all(&self.directory).map_err(|err| self.failure("creating", &err))?;
        if let Some(col) = collection {
            let col_dir = self.directory.join(col);
            self.check_collection_dir(&col_dir)?;
            std::fs::create_dir_all(&col_dir).map_err(|err| self.failure("creating", &err))?;
            self.check_collection_dir(&col_dir)?;
        }
        Ok(())
    }

    fn current_query_revision(&self, path: &Path) -> Result<SavedQueryRevision, Diagnostic> {
        let bytes = read_bounded_query_file_bytes(path)?;
        Ok(SavedQueryRevision {
            path: path.to_path_buf(),
            version: FileVersion::from_bytes(&bytes),
        })
    }

    fn write_reviewed_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        expected: FileVersion,
    ) -> Result<SavedQueryWrite, Diagnostic> {
        match crate::platform::write_reviewed(path, bytes, expected)? {
            ReviewedWrite::Changed => Ok(SavedQueryWrite::Changed),
            ReviewedWrite::Written { recovery } => Ok(SavedQueryWrite::Saved {
                revision: SavedQueryRevision {
                    path: path.to_path_buf(),
                    version: FileVersion::from_bytes(bytes),
                },
                recovery,
            }),
        }
    }

    /// Reads a saved query, refusing symlinks, non-regular entries, and files over 1 MiB.
    pub fn load(&self, name: &str) -> Result<String, Diagnostic> {
        let (collection, path) = self.resolve_target(name)?;
        if let Some(col) = collection {
            let col_dir = self.directory.join(col);
            self.check_collection_dir(&col_dir)?;
        }
        self.check_entry(&path)?;
        read_bounded_query_file(&path)
    }

    /// Reads the exact regular file that supplied a saved-query review.
    /// Returns `None` when the reviewed path or bytes have changed.
    pub(crate) fn load_reviewed(
        &self,
        name: &str,
        reviewed_path: &Path,
        version: FileVersion,
    ) -> Result<Option<String>, Diagnostic> {
        let (collection, path) = self.resolve_target(name)?;
        if path.as_os_str() != reviewed_path.as_os_str() {
            return Ok(None);
        }
        if let Some(col) = collection {
            self.check_collection_dir(&self.directory.join(col))?;
        }
        if !self.check_entry(&path)? {
            return Ok(None);
        }
        let bytes = read_bounded_query_file_bytes(&path)?;
        if FileVersion::from_bytes(&bytes) != version {
            return Ok(None);
        }
        decode_query_bytes(bytes, &path).map(Some)
    }

    /// Moves the exact reviewed regular file to its `.removed` sibling.
    ///
    /// The source must still match the reviewed version. The sibling keeps the
    /// original bytes and can be renamed back. An existing sibling is preserved.
    pub fn remove_reviewed(
        &self,
        name: &str,
        reviewed_path: &Path,
        version: FileVersion,
    ) -> Result<ReviewedRemoval, Diagnostic> {
        const ATTEMPTED: &str = "removing a saved query";
        let (collection, path) = self.resolve_target(name)?;
        if path.as_os_str() != reviewed_path.as_os_str() {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "the saved query name no longer matches the reviewed path",
                ATTEMPTED,
            )
            .next_action("reopen Saved Queries and review the file again"));
        }
        if let Some(col) = collection {
            self.check_collection_dir(&self.directory.join(col))?;
        }
        if !self.check_entry(&path)? {
            return Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "the reviewed saved query no longer exists",
                ATTEMPTED,
            )
            .next_action("reopen Saved Queries to refresh the list"));
        }

        let mut sibling = path.as_os_str().to_os_string();
        sibling.push(".removed");
        crate::platform::move_reviewed_file(
            &path,
            PathBuf::from(sibling),
            version,
            ATTEMPTED,
            "reopen Saved Queries and review the file again",
        )
    }

    /// Every saved query across the root directory and 1-level real collection
    /// subdirectories, sorted deterministically by name.
    ///
    /// A file that cannot be read as UTF-8 is listed with `"could not be read"`
    /// rather than failing the listing: a directory of `.sql` files is a place
    /// people put things by hand, and one unreadable file must not hide the rest.
    /// Symlinks, nested subdirectories beyond depth 1, and files larger than
    /// 1 MiB are skipped without following or loading oversized payloads.
    pub fn list(&self) -> Result<Vec<SavedQuery>, Diagnostic> {
        let entries = match std::fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(self.failure("reading", &err)),
        };

        let mut found = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.file_type().is_file() {
                if let Some(item) = self.inspect_query_file(None, &path, &meta) {
                    found.push(item);
                }
            } else if meta.file_type().is_dir() {
                let Some(col_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if validate_collection_name(col_name).is_err() {
                    continue;
                }
                let Ok(sub_entries) = std::fs::read_dir(&path) else {
                    continue;
                };
                for sub_entry in sub_entries.flatten() {
                    let child_path = sub_entry.path();
                    let Ok(child_meta) = std::fs::symlink_metadata(&child_path) else {
                        continue;
                    };
                    if child_meta.file_type().is_symlink() || !child_meta.file_type().is_file() {
                        continue;
                    }
                    if let Some(item) =
                        self.inspect_query_file(Some(col_name), &child_path, &child_meta)
                    {
                        found.push(item);
                    }
                }
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    /// Lists saved queries filtered optionally by collection name and/or `#tag`.
    pub fn list_filtered(
        &self,
        collection: Option<&str>,
        tag: Option<&str>,
    ) -> Result<Vec<SavedQuery>, Diagnostic> {
        let collection_filter = match collection {
            Some(col) => Some(validate_collection_name(col)?),
            None => None,
        };
        let tag_filter = match tag {
            Some(raw) => {
                let normalized = normalize_tag(raw);
                if normalized.is_empty() {
                    return Err(Diagnostic::new(
                        DiagnosticKind::Usage,
                        "tag filter cannot be empty",
                        "filtering saved queries",
                    )
                    .next_action("pass a non-empty tag name, for example --tag finance"));
                }
                Some(normalized)
            }
            None => None,
        };

        let mut items = self.list()?;
        items.retain(|query| {
            let col_ok = collection_filter
                .as_ref()
                .is_none_or(|wanted| query.collection.as_deref() == Some(wanted.as_str()));
            let tag_ok = tag_filter
                .as_ref()
                .is_none_or(|wanted| query.tags.iter().any(|t| t.eq_ignore_ascii_case(wanted)));
            col_ok && tag_ok
        });
        Ok(items)
    }

    fn inspect_query_file(
        &self,
        collection: Option<&str>,
        path: &Path,
        meta: &std::fs::Metadata,
    ) -> Option<SavedQuery> {
        if !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
        {
            return None;
        }
        let qualify = |leaf: &str| match collection {
            Some(col) => format!("{col}/{leaf}"),
            None => leaf.to_owned(),
        };
        let resolves_to_file = |name: &str| {
            self.path_for(name)
                .is_ok_and(|target| target.as_os_str() == path.as_os_str())
        };
        let mut full_name = qualify(path.file_stem()?.to_str()?);
        if !resolves_to_file(&full_name) {
            full_name = qualify(path.file_name()?.to_str()?);
            if !resolves_to_file(&full_name) {
                return None;
            }
        }
        let bytes = match read_bounded_query_bytes(path, meta.len()) {
            Ok(Some(bytes)) => Some(bytes),
            Ok(None) => return None,
            Err(()) => None,
        };
        let version = bytes.as_deref().map(FileVersion::from_bytes);
        let text = bytes
            .as_deref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok());
        let ParsedQueryMetadata {
            tags,
            description,
            preview,
        } = text.map_or_else(
            ParsedQueryMetadata::default,
            parse_query_metadata_and_preview,
        );
        Some(SavedQuery {
            name: full_name,
            collection: collection.map(str::to_owned),
            tags,
            description,
            path: path.to_path_buf(),
            version,
            summary: text.map_or_else(|| "could not be read".to_owned(), summarise),
            preview,
        })
    }

    /// Any collection folder inside the library root must be a real directory,
    /// never a symlink or regular file.
    fn check_collection_dir(&self, col_dir: &Path) -> Result<(), Diagnostic> {
        match std::fs::symlink_metadata(col_dir) {
            Ok(metadata) if metadata.file_type().is_dir() && !metadata.file_type().is_symlink() => {
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(self.failure("reading", &error)),
            Ok(_) => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a saved query collection must be a real directory, not a link or file",
                "using a named saved query",
            )
            .next_action(
                "choose another collection name, or replace the non-directory entry with a real directory",
            )
            .technical("Path", col_dir.display().to_string())),
        }
    }

    /// Reports whether a named leaf exists, refusing any non-regular entry.
    /// The configured root is trusted.
    fn check_entry(&self, path: &Path) -> Result<bool, Diagnostic> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata)
                if metadata.file_type().is_file() && !metadata.file_type().is_symlink() =>
            {
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(self.failure("reading", &error)),
            Ok(_) => Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "a saved query must be a regular file, not a link or directory",
                "using a named saved query",
            )
            .next_action("choose another name, or replace the linked or non-regular entry with a plain .sql file")
            .technical("Path", path.display().to_string())),
        }
    }

    fn failure(&self, verb: &str, error: &std::io::Error) -> Diagnostic {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("could not {verb} {}", self.directory.display()),
            "using the saved queries directory",
        )
        .likely_cause(error.to_string())
        .next_action("check the directory's permissions and free space")
    }
}

struct SaveNameError {
    reason: &'static str,
    hint: &'static str,
}

impl SaveNameError {
    const WALK_UP: Self = Self::new("a name cannot walk up a directory", "Remove .. or a lone .");

    const fn new(reason: &'static str, hint: &'static str) -> Self {
        Self { reason, hint }
    }
}

/// Compact feedback for a name refused by the saved-query library.
pub(crate) fn save_name_hint(name: &str) -> Option<&'static str> {
    parse_save_name(name).err().map(|error| error.hint)
}

fn parse_save_name(name: &str) -> Result<(Option<&str>, Cow<'_, str>), SaveNameError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(SaveNameError::new("a name cannot be empty", "Enter a name"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(SaveNameError::new(
            "a name cannot contain control characters",
            "Remove control characters",
        ));
    }
    if trimmed.contains('\\') {
        return Err(SaveNameError::new(
            "a name cannot contain a '\\' path separator",
            "Use / instead of \\",
        ));
    }
    if trimmed.contains(':') {
        // A Windows drive or stream specifier is a path, not a name.
        return Err(SaveNameError::new(
            "a name cannot contain a colon",
            "Remove the colon",
        ));
    }
    if trimmed.starts_with('/') || trimmed.ends_with('/') {
        let hint = if trimmed.ends_with('/') {
            "Remove the final /"
        } else {
            "Remove the leading /"
        };
        return Err(SaveNameError::new(
            "a name cannot start or end with a '/' path separator",
            hint,
        ));
    }

    if let Some((collection, query)) = trimmed.split_once('/') {
        if query.contains('/') {
            return Err(SaveNameError::new(
                "a name cannot contain more than one '/' path separator",
                "Use at most one /",
            ));
        }
        validate_collection_segment(collection)?;
        Ok((Some(collection), validate_query_segment(query)?))
    } else {
        Ok((None, validate_query_segment(trimmed)?))
    }
}

/// Validates a standalone collection directory name using the exact same rules
/// enforced by [`Library::path_for`].
pub fn validate_collection_name(name: &str) -> Result<String, Diagnostic> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(invalid_name(name, "a collection name cannot be empty"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(invalid_name(
            name,
            "a collection name cannot contain control characters",
        ));
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(invalid_name(
            name,
            "a collection name cannot contain a path separator",
        ));
    }
    if trimmed.contains(':') {
        return Err(invalid_name(
            name,
            "a collection name cannot contain a colon",
        ));
    }
    validate_collection_segment(trimmed).map_err(|error| invalid_name(name, error.reason))?;
    Ok(trimmed.to_owned())
}

fn validate_collection_segment(segment: &str) -> Result<(), SaveNameError> {
    if segment.is_empty() || segment != segment.trim() {
        return Err(SaveNameError::new(
            "a collection name cannot be empty or have surrounding whitespace",
            "Trim the collection name",
        ));
    }
    if segment == "." || segment == ".." || segment.contains("..") {
        return Err(SaveNameError::WALK_UP);
    }
    check_windows_reserved(segment)
}

fn validate_query_segment(segment: &str) -> Result<Cow<'_, str>, SaveNameError> {
    if segment.is_empty() || segment != segment.trim() {
        return Err(SaveNameError::new(
            "a query name cannot be empty or have surrounding whitespace",
            "Trim the query name",
        ));
    }
    if segment == "." || segment == ".." || segment.contains("..") {
        return Err(SaveNameError::WALK_UP);
    }
    let (stem, file) = match segment.rsplit_once('.') {
        Some((stem, extension)) if extension.eq_ignore_ascii_case(EXTENSION) => {
            (stem, Cow::Borrowed(segment))
        }
        _ => (segment, Cow::Owned(format!("{segment}.{EXTENSION}"))),
    };
    if stem.is_empty() {
        return Err(SaveNameError::new(
            "a name cannot be empty",
            "Add a name before .sql",
        ));
    }
    if stem == "." || stem == ".." || stem.contains("..") {
        return Err(SaveNameError::WALK_UP);
    }
    check_windows_reserved(stem)?;
    Ok(file)
}

fn check_windows_reserved(segment: &str) -> Result<(), SaveNameError> {
    // Windows reserves these whatever extension follows them: `CON.sql`
    // opens the console, not a file. Refused on every platform, because a
    // saved query is meant to travel between them.
    let device = segment.split('.').next().unwrap_or(segment);
    if RESERVED_ON_WINDOWS
        .iter()
        .any(|reserved| device.eq_ignore_ascii_case(reserved))
    {
        return Err(SaveNameError::new(
            "Windows reserves this name for a device",
            "Avoid reserved device names",
        ));
    }
    Ok(())
}

fn invalid_name(name: &str, reason: &str) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!("{name:?} is not a name a query can be saved under"),
        "naming a saved query",
    )
    .likely_cause(reason)
    .next_action("use a plain name or collection/name, for example billing/monthly-revenue")
}

fn saved_query_text<'a>(path: &Path, sql: &'a str) -> Result<Cow<'a, str>, Diagnostic> {
    let needs_newline = !sql.ends_with('\n');
    let bytes = sql.len() as u64 + u64::from(needs_newline);
    if bytes > MAX_QUERY_FILE_BYTES {
        return Err(
            oversized_query_diagnostic(path, bytes, "saving a named query")
                .next_action("trim the SQL to fit in 1 MiB including its final newline"),
        );
    }
    if needs_newline {
        Ok(Cow::Owned(format!("{sql}\n")))
    } else {
        Ok(Cow::Borrowed(sql))
    }
}

fn read_bounded_query_file(path: &Path) -> Result<String, Diagnostic> {
    let bytes = read_bounded_query_file_bytes(path)?;
    decode_query_bytes(bytes, path)
}

fn read_bounded_query_file_bytes(path: &Path) -> Result<Vec<u8>, Diagnostic> {
    const ATTEMPTED: &str = "opening a saved query";
    let metadata = std::fs::symlink_metadata(path).map_err(|err| read_failure(path, &err))?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return Err(Diagnostic::new(
            DiagnosticKind::Usage,
            "a saved query must be a regular file, not a link or directory",
            "opening or saving a named query",
        )
        .next_action("choose another name, or replace the linked or non-regular entry with a plain .sql file")
        .technical("Path", path.display().to_string()));
    }
    if metadata.len() > MAX_QUERY_FILE_BYTES {
        return Err(oversized_query_diagnostic(path, metadata.len(), ATTEMPTED));
    }

    let file = crate::platform::open_regular_file(path).map_err(|err| read_failure(path, &err))?;
    let mut bytes = Vec::with_capacity(
        usize::try_from(metadata.len().min(MAX_QUERY_FILE_BYTES)).unwrap_or(4096),
    );
    file.take(MAX_QUERY_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| read_failure(path, &err))?;
    if bytes.len() as u64 > MAX_QUERY_FILE_BYTES {
        return Err(oversized_query_diagnostic(
            path,
            bytes.len() as u64,
            ATTEMPTED,
        ));
    }

    Ok(bytes)
}

fn decode_query_bytes(bytes: Vec<u8>, path: &Path) -> Result<String, Diagnostic> {
    String::from_utf8(bytes).map_err(|err| {
        Diagnostic::new(
            DiagnosticKind::Usage,
            format!("could not read {}", path.display()),
            "opening a saved query",
        )
        .likely_cause(err.to_string())
        .next_action("ensure the saved query file is valid UTF-8")
    })
}

/// Returns the original bytes within the 1 MiB bound, `Ok(None)` if oversized,
/// or `Err(())` if unreadable.
fn read_bounded_query_bytes(path: &Path, known_len: u64) -> Result<Option<Vec<u8>>, ()> {
    if known_len > MAX_QUERY_FILE_BYTES {
        return Ok(None);
    }
    let file = crate::platform::open_regular_file(path).map_err(|_| ())?;
    let mut bytes = Vec::with_capacity(usize::try_from(known_len.min(65_536)).unwrap_or(4096));
    file.take(MAX_QUERY_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    if bytes.len() as u64 > MAX_QUERY_FILE_BYTES {
        return Ok(None);
    }
    Ok(Some(bytes))
}

fn read_failure(path: &Path, err: &std::io::Error) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!("could not read {}", path.display()),
        "opening a saved query",
    )
    .likely_cause(err.to_string())
    .next_action("check the name, or list what is saved")
}

fn oversized_query_diagnostic(path: &Path, bytes: u64, attempted: &'static str) -> Diagnostic {
    Diagnostic::new(
        DiagnosticKind::Usage,
        format!(
            "saved query {} is {bytes} bytes, over the 1 MiB limit",
            path.display()
        ),
        attempted,
    )
    .likely_cause("the saved query file exceeds the 1 MiB library limit")
    .next_action("trim the file to 1 MiB or open it directly outside the saved library")
}

#[derive(Default)]
struct ParsedQueryMetadata {
    tags: Vec<String>,
    description: Option<String>,
    preview: String,
}

fn parse_query_metadata_and_preview(text: &str) -> ParsedQueryMetadata {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut tags: Vec<String> = Vec::new();
    let mut description: Option<String> = None;
    let mut in_header = true;
    let mut preview_source_lines: Vec<&str> = Vec::new();

    for line in crate::query::statements::lines(text) {
        let trimmed = line.trim();
        if in_header {
            if trimmed.is_empty() {
                continue;
            }
            if let Some(comment_body) = trimmed.strip_prefix("--") {
                let body = comment_body.trim();
                if let Some(raw_tags) = strip_prefix_ascii_ci(body, "@tags:")
                    .or_else(|| strip_prefix_ascii_ci(body, "@tag:"))
                {
                    for token in raw_tags.split(|c: char| c == ',' || c.is_whitespace()) {
                        let norm = normalize_tag(token);
                        if !norm.is_empty() && !tags.iter().any(|existing| existing == &norm) {
                            tags.push(norm);
                        }
                    }
                    continue;
                }
                if let Some(raw_desc) = strip_prefix_ascii_ci(body, "@description:") {
                    let clean = display_preview_text(raw_desc.trim());
                    if !clean.is_empty() && description.is_none() {
                        description = Some(clean);
                    }
                    continue;
                }
                preview_source_lines.push(line);
                continue;
            }
            in_header = false;
        }
        preview_source_lines.push(line);
    }

    while preview_source_lines
        .last()
        .is_some_and(|line| line.trim().is_empty())
    {
        preview_source_lines.pop();
    }

    let preview = build_bounded_preview(&preview_source_lines);
    ParsedQueryMetadata {
        tags,
        description,
        preview,
    }
}

fn build_bounded_preview(lines: &[&str]) -> String {
    let mut out = String::new();
    let mut truncated = false;

    for (idx, line) in lines.iter().enumerate() {
        if idx >= MAX_PREVIEW_LINES {
            truncated = true;
            break;
        }
        let clean = display_preview_text(line);
        let needed = clean.len() + usize::from(!out.is_empty());
        if out.len() + needed > MAX_PREVIEW_BYTES {
            let budget = MAX_PREVIEW_BYTES.saturating_sub(out.len() + usize::from(!out.is_empty()));
            if budget > 0 {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(truncate_utf8_prefix(&clean, budget));
            }
            truncated = true;
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&clean);
    }

    if truncated {
        if !out.is_empty() && out.len() + 4 <= MAX_PREVIEW_BYTES {
            out.push_str("\n...");
        } else if out.is_empty() {
            out.push_str("...");
        }
    }
    out
}

fn truncate_utf8_prefix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn strip_prefix_ascii_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&text[prefix.len()..])
    } else {
        None
    }
}

fn normalize_tag(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('#');
    let sanitized = crate::query::sanitize_for_display(trimmed);
    sanitized.trim().to_lowercase()
}

/// The first line worth showing from a saved query.
///
/// Comments are skipped: a file that starts with a header comment should be
/// listed by what it does, not by who wrote it.
fn summarise(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let line = crate::query::statements::lines(text)
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("--"))
        .unwrap_or("");
    let sanitised = display_preview_text(line);
    crate::query::truncate_to_width(&sanitised, 60, true)
}

fn display_preview_text(text: &str) -> String {
    crate::query::sanitize_for_display(&redact_text(text))
}

#[cfg(test)]
mod tests;
