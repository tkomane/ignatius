//! Parts of a report that the server did not answer for.
//!
//! A report reads several views. When one read fails the rest is still worth
//! showing, but an empty list or a zero in its place would claim an answer.

use serde::{Deserialize, Serialize};

/// One part of a report that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingPart {
    /// The field that is `null` in JSON, or the name of a group of such fields.
    pub part: String,
    /// What the server or the client said.
    pub reason: String,
}

impl MissingPart {
    /// Records a failed read.
    #[must_use]
    pub fn new(part: &str, reason: impl Into<String>) -> Self {
        Self {
            part: part.to_owned(),
            reason: reason.into(),
        }
    }
}

/// Why this part is missing, or `None` when it was read.
#[must_use]
pub fn reason<'a>(missing: &'a [MissingPart], part: &str) -> Option<&'a str> {
    missing
        .iter()
        .find(|missing| missing.part == part)
        .map(|missing| missing.reason.as_str())
}

/// The line a table shows in place of a missing part.
#[must_use]
pub(crate) fn line(reason: &str) -> String {
    format!("Not available: {reason}")
}

/// A report as formatted JSON, with `null` for each list that could not be read.
#[must_use]
pub(crate) fn json(report: &impl Serialize, missing: &[MissingPart]) -> String {
    let Ok(mut value) = serde_json::to_value(report) else {
        return "{}".to_owned();
    };
    if missing.is_empty() {
        // The plain path keeps the field order of the report.
        return serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_owned());
    }
    for missing in missing {
        if let Some(field) = value.get_mut(&missing.part) {
            *field = serde_json::Value::Null;
        }
    }
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
}
