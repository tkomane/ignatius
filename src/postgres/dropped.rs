//! Reading the catalogue while someone else drops objects.
//!
//! PostgreSQL lists objects as they were when a statement began. Functions such as
//! `pg_get_viewdef` then look at each one as it is now, and most answer NULL for an
//! object that has gone since. Some raise an error instead, and one dropped view
//! would end a report about everything else. A second read begins later, no longer
//! lists that object, and succeeds.
//!
//! Only reads of the catalogue go through here. A statement of the user is never
//! sent twice.

use crate::diagnostics::Diagnostic;
use std::future::Future;

/// How often one read is started. Each start needs another object to have gone
/// since the one before, so more than two are rare.
pub(super) const MAX_READS: usize = 10;

/// Whether this error says that PostgreSQL could not find an object by its number.
///
/// Such an error names an OID that came from the catalogue a moment ago. A name
/// that does not exist reads differently, and is not one of these.
pub(super) fn is_missing_object(error: &Diagnostic) -> bool {
    let state = |wanted: &str| {
        error
            .technical
            .iter()
            .any(|field| field.label == "SQLSTATE" && field.value == wanted)
    };
    // The server does not translate its internal errors, which are XX000.
    (state("XX000")
        && (error
            .headline
            .starts_with("could not open relation with OID ")
            || error.headline.starts_with("cache lookup failed for ")))
        || ((state("42P01") || state("42704") || state("42883"))
            && error.headline.contains(" OID "))
}

/// Runs a catalogue read again when an object was dropped under it.
///
/// Damage to the catalogue gives the same error, but gives it for the same object
/// each time. So the second time in a row that an object is missing, the error is
/// returned, and nothing is hidden.
///
/// `read` must begin a new statement, and a new transaction if it needs one: the
/// old one still lists the object. Inside a transaction of the user it cannot.
/// Then PostgreSQL refuses the second read, and the first error is returned.
pub(super) async fn read_past_drops<T, F>(read: impl Fn() -> F) -> Result<T, Diagnostic>
where
    F: Future<Output = Result<T, Diagnostic>>,
{
    let mut last: Option<Diagnostic> = None;
    for _ in 0..MAX_READS {
        match read().await {
            Err(error) if is_missing_object(&error) => {
                if last
                    .as_ref()
                    .is_some_and(|last| last.headline == error.headline)
                {
                    return Err(error);
                }
                last = Some(error);
            }
            Err(error) if refused_in_failed_transaction(&error) => {
                return Err(last.unwrap_or(error));
            }
            result => return result,
        }
    }
    Err(last
        .expect("the loop ends early unless a read failed")
        .likely_cause("other sessions kept dropping objects while they were being read")
        .next_action("try again when they have finished"))
}

fn refused_in_failed_transaction(error: &Diagnostic) -> bool {
    error
        .technical
        .iter()
        .any(|field| field.label == "SQLSTATE" && field.value == "25P02")
}

#[cfg(test)]
mod tests;
