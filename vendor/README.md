# Local PostgreSQL driver patch

The `tokio-postgres` directory contains the library from the published crates.io
package for `tokio-postgres` 0.7.18. The original archive has SHA-256
`a528f7d280f6d5b9cd149635c8705b0dd049754bc67d81d31fa25169a93809d3`.
The package records upstream revision
`f1cb6ec0d5766b136cbd68f3010d64142a5daa66` from [rust-postgres](https://github.com/rust-postgres/rust-postgres).
The upstream Apache-2.0 and MIT licenses are included in the package.
The test and benchmark fixtures and their manifest entries are omitted
because Ignatius builds only the library target.

The change in `src/simple_query.rs` exposes the table OID, attribute number,
type OID and type modifier on `SimpleColumn`. Ignatius uses the metadata from
the same query that delivered the text so it can validate the origin of a
reviewed structured edit. `SimpleQueryStream::command_tag` returns the tag of the
last command that completed. PostgreSQL answers a `COMMIT` in a failed transaction
with the tag `ROLLBACK` and no error, so only the tag tells that nothing was kept.
`SimpleQueryStream::transaction_status` returns the state in the ReadyForQuery that
ended the stream. Ignatius sends no request of its own into an open transaction to
look up column types, because a request that fails there ends the transaction.
The workspace patch applies to the TLS adapter's driver dependency as well.

`Client::process_id` in `src/client.rs` returns the process ID that came with the
cancellation key. Ignatius compares it with `pg_backend_pid()` to find out whether
a proxy lends it server sessions.

`src/client.rs` also matches the path import to its Unix-only use so the
repository dependency compiles on Windows with warnings denied.

`src/copy_out.rs` provides opt-in completion-aware iteration. Bulk export
waits for the same request's COPY command tag and ReadyForQuery before
publishing data, so PostgreSQL errors after CopyDone reach the caller.
Ordinary COPY streams still end at CopyDone.

`src/copy_in.rs` offers the corresponding opt-in completion check for a COPY
sink. Bulk import validates and retains the COPY row count pending ReadyForQuery
on the original request. A deferred PostgreSQL rejection can then reach the
caller. The ordinary sink and binary sync still return at the command tag.

`src/copy_in.rs` also starts `COPY ... FROM STDIN` without a Sync of its own, so
each COPY has one. With two, a COPY that failed or was cancelled before copy mode
got two answers, the next request took the second one, and the driver then closed
the connection.

When a compatible upstream release provides these capabilities, remove this copy,
the Cargo patch and the patch-specific inventory and advisory checks.
