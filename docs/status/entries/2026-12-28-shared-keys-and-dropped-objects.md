# Paging past shared keys, and reports past dropped objects - 28 December 2026

- **What was wrong**, both reproduced on `main` at `708cd5e` against PostgreSQL 18.7:
  - A primary key covers one table. Reading an inheritance parent also reads its
    children, which can hold the same key. The cursor held only the key, so a page that
    ended between two such rows skipped the second.
  - `pg_get_viewdef` and its like raise `could not open relation with OID` for a table or
    view whose `DROP` they had to wait for. `ddl`, `diff`, `docs`, `snapshot` and
    `partition status` ended with exit `7`. Of 44 combinations of a report and a drop, 9
    failed.
- **What changed**:
  - On a table with inheritance children, `tableoid` and `ctid` complete the order and the
    cursor (`KeyReach` in `src/crud/mod.rs`). They are read beside the page and not shown.
    Before PostgreSQL 18 a child can allow NULL in the key, and such rows are visited too.
    Other tables, partitioned ones included, get the same SQL as before.
  - `browse --after` with only a key still works when at most one row has it. When several
    do, it is refused, because any choice could skip a row.
  - Two faults that the QA pass found in the first version are fixed. A role with `SELECT` on
    each column but not on the table was refused, because `tableoid` and `ctid` need more. It
    now pages by the key, and the page says when rows share one. And a cursor after a row
    without a key, once printed, could not be passed back.
  - `read_past_drops` in `src/postgres/dropped.rs` starts a read of the catalogue again
    after such an error. The new read begins later and no longer lists the object. The same
    object missing twice in a row is damage, and is reported. No statement of the user goes
    through it.
- **Why not in SQL**: PostgreSQL has no form of these functions that answers NULL here, and
  catching the error needs a PL/pgSQL block on the server.
- **Looked at beside it**:
  - `fleet` reads several parts in one transaction, so it repeats the whole inspection.
    `index-advisor` repeats each of its three queries. The object tree, the definition view,
    the routine list, `audit`, `growth`, `mask-rules`, `seed` and the diagram go through
    `read_past_drops` too.
  - The Results pane refuses to edit a structured cell, such as an array, of an inheritance
    parent, but not another cell ([later entry](2026-12-28-browser-drafts-and-inheritance.md)).
    `sync` writes with `ONLY`.
- **Still open**:
  - The data browser drafts an `UPDATE` or `DELETE` by key on an inheritance parent, which
    reaches the child's row too. It is a draft that you review, but it should be refused. A
    pull request of its own follows.
  - Rows with one key inside one foreign child that gives no `ctid` can still be missed.
- **Verification**: recorded in the pull request.
