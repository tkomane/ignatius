//! Operating a server: who is blocking whom, and what a deployment changed in
//! the schema.

use super::tour::Tour;
use super::{ConnectionState, MotionSequence};
use crate::activity::{BackendProcess, DatabaseHealthMetrics, ServerActivitySnapshot};
use crate::app::model::Model;
use crate::app::tree::{MetadataPayload, ObjectTree};
use crate::app::{Effect, Message};
use crate::postgres::{ObjectKind, ObjectSummary, SchemaSummary};
use crate::snapshot::{
    ColumnSnapshot, ConstraintSnapshot, IndexSnapshot, PolicySnapshot, SchemaSnapshot,
    TableSnapshot,
};
use std::collections::BTreeMap;

pub(super) fn sequences() -> Vec<MotionSequence> {
    vec![lock_chains(), schema_drift()]
}

/// Forgets the last result, so the workbench opens on its empty state.
fn clear_result(model: &mut Model) {
    model.last_execution = None;
    model.last_elapsed = None;
    model.result_grid.reset_view();
    model.selected_column = 0;
}

// ---------------------------------------------------------------- locks

const BLOCKER: i32 = 71;
const OWN_SESSION: i32 = 103;

fn backend(
    pid: i32,
    user: &str,
    app: &str,
    state: &str,
    age_ms: i64,
    query: &str,
) -> BackendProcess {
    BackendProcess {
        pid,
        backend_start: Some("2026-12-24T08:00:00.000001Z".into()),
        query_start: Some("2026-12-24T09:00:00.000002Z".into()),
        database: "ignatius_demo".into(),
        username: user.into(),
        application_name: app.into(),
        client_addr: "127.0.0.1".into(),
        state: state.into(),
        wait_event_type: Some("Client".into()),
        wait_event: Some("ClientRead".into()),
        query_age_ms: Some(age_ms),
        xact_age_ms: None,
        query: query.into(),
        blocked_by: Vec::new(),
        lock_summary: None,
        is_self: false,
    }
}

/// `process`, waiting behind `blocker` for `lock`.
fn waiting(mut process: BackendProcess, blocker: i32, lock: &str) -> BackendProcess {
    process.wait_event_type = Some("Lock".into());
    process.wait_event = Some("relation".into());
    process.xact_age_ms = process.query_age_ms;
    process.blocked_by = vec![blocker];
    process.lock_summary = Some(lock.into());
    process
}

/// An open transaction that updated `orders` holds a row-exclusive lock on
/// it. The `ALTER TABLE` queues behind that lock, and every later read of the
/// table queues behind the `ALTER TABLE`.
///
/// The role names and process ids are as short as they are so that each line
/// of the lock tree ends on a whole word at the tour's width.
fn contended_server() -> ServerActivitySnapshot {
    let mut holder = backend(
        BLOCKER,
        "order_service",
        "orders-api",
        "idle in transaction",
        252_000,
        "UPDATE orders SET status = 'paid' WHERE id = 8;",
    );
    holder.xact_age_ms = Some(252_300);
    holder.lock_summary = Some("RowExclusiveLock on orders".into());
    let alter = waiting(
        backend(
            88,
            "dba",
            "psql",
            "active",
            108_000,
            "ALTER TABLE orders ADD COLUMN channel text;",
        ),
        BLOCKER,
        "AccessExclusiveLock on orders",
    );
    let read = waiting(
        backend(
            95,
            "bi",
            "dashboard",
            "active",
            91_000,
            "SELECT status, count(*) FROM orders GROUP BY status;",
        ),
        88,
        "AccessShareLock on orders",
    );
    let mut own = backend(
        OWN_SESSION,
        "ignatius_test",
        "ignatius",
        "active",
        2,
        "SELECT a.pid AS pid, COALESCE(a.datname::text, '-') AS database",
    );
    own.wait_event_type = None;
    own.wait_event = None;
    own.xact_age_ms = Some(2);
    own.is_self = true;
    ServerActivitySnapshot {
        metrics: DatabaseHealthMetrics {
            database: "ignatius_demo".into(),
            active_connections: 6,
            xact_commit: 48_210,
            xact_rollback: 37,
            cache_hit_bps: 9_942,
            deadlocks: 0,
            temp_bytes: 0,
        },
        backends: vec![
            holder,
            alter,
            read,
            backend(97, "web", "storefront", "idle", 6_400, "COMMIT"),
            backend(99, "web", "storefront", "idle", 11_900, "COMMIT"),
            own,
        ],
        truncated_from: None,
    }
    .bounded()
}

fn lock_chains() -> MotionSequence {
    let mut model = Tour::workbench(true);
    model.sidebar_visible = false;
    if let ConnectionState::Connected(session) = &mut model.connection {
        session.backend_pid = OWN_SESSION.to_string();
    }
    let mut tour = Tour::new(
        "lock-chains",
        "atelier",
        "Who is blocking whom",
        "The lock tree names the session at the head of a queue and drafts its termination",
        model,
    );
    tour.hold(800);

    let effects = tour.chord('j', 600);
    let [Effect::LoadServerActivity { request }] = effects[..] else {
        panic!("the dashboard reads the server: {effects:?}");
    };
    tour.expect("reading telemetry");
    tour.hold(250);
    tour.send(Message::ServerActivityLoaded {
        request,
        result: Box::new(Ok(contended_server())),
    });
    tour.expect("[Blocked: 2]");
    tour.expect("PID 88 (dba) [BLOCKED]");
    tour.expect("PID 95 (bi) [BLOCKED]");
    tour.hold(1_300);

    // The tree: one idle transaction, and the two sessions queued behind it.
    tour.press("l");
    tour.expect("[BLOCKER] PID 71 (order_service) state=idle in transaction");
    tour.expect("\u{2514}\u{2500} [WAITING] PID 88 (dba) state=active wait=Lock:relation");
    tour.expect("  \u{2514}\u{2500} [WAITING] PID 95 (bi) state=active wait=Lock:relation");
    tour.hold(2_300);
    for _ in 0..2 {
        tour.press("down");
        tour.hold(350);
    }
    tour.expect("> PID 71 (order_service)");
    tour.hold(900);
    tour.poster();

    // Nothing is sent: the statement waits in the editor to be read and run.
    let effects = tour.press("x");
    assert!(effects.is_empty(), "nothing runs: {effects:?}");
    tour.animate();
    tour.expect("TERMINATE session for PID 71");
    tour.expect("UPDATE orders SET status = 'paid' WHERE id = 8;");
    tour.expect("SELECT a.pid, pg_catalog.pg_terminate_backend(a.pid) AS signalled");
    tour.expect("AND a.backend_start = '2026-12-24T08:00:00.000001Z'::timestamptz;");
    tour.hold(2_800);
    tour.finish()
}

// ------------------------------------------------------------ benchmark

/// A table of the `shop` schema: its columns as `(name, type, nullable)`, the
/// first being the primary key, and one more index as `(name, column)`.
struct ShopTable {
    name: &'static str,
    columns: &'static [(&'static str, &'static str, bool)],
    index: Option<(&'static str, &'static str)>,
}

const SHOP: [ShopTable; 5] = [
    ShopTable {
        name: "customers",
        columns: &[
            ("id", "bigint", false),
            ("email", "text", false),
            ("phone", "text", true),
        ],
        index: Some(("email_idx", "email")),
    },
    ShopTable {
        name: "line_items",
        columns: &[
            ("id", "bigint", false),
            ("order_id", "bigint", false),
            ("product_id", "bigint", false),
            ("quantity", "integer", false),
        ],
        index: Some(("order_idx", "order_id")),
    },
    ShopTable {
        name: "orders",
        columns: &[
            ("id", "bigint", false),
            ("customer_id", "bigint", false),
            ("placed_at", "timestamp with time zone", false),
        ],
        index: Some(("placed_at_idx", "placed_at")),
    },
    ShopTable {
        name: "payments",
        columns: &[
            ("id", "bigint", false),
            ("order_id", "bigint", false),
            ("amount", "numeric(12,2)", false),
        ],
        index: None,
    },
    ShopTable {
        name: "products",
        columns: &[
            ("id", "bigint", false),
            ("name", "text", false),
            ("price", "numeric(10,2)", false),
        ],
        index: None,
    },
];

/// The catalogue as the capture query reads it.
fn shop_snapshot() -> SchemaSnapshot {
    let mut snapshot = SchemaSnapshot::new(None);
    snapshot.tables = SHOP
        .iter()
        .map(|table| {
            let index = |name: &str, column: &str, primary: bool| IndexSnapshot {
                name: name.into(),
                is_unique: primary,
                is_primary: primary,
                definition: format!(
                    "CREATE {}INDEX {name} ON shop.{} USING btree ({column})",
                    if primary { "UNIQUE " } else { "" },
                    table.name
                ),
            };
            let key = format!("{}_pkey", table.name);
            let mut indexes = vec![index(&key, "id", true)];
            indexes.extend(table.index.map(|(name, column)| index(name, column, false)));
            let guarded = table.name == "payments";
            TableSnapshot {
                schema: "shop".into(),
                name: table.name.into(),
                columns: table
                    .columns
                    .iter()
                    .zip(1..)
                    .map(|((name, data_type, nullable), ordinal)| ColumnSnapshot {
                        name: (*name).into(),
                        data_type: (*data_type).into(),
                        nullable: *nullable,
                        default_expr: None,
                        ordinal,
                    })
                    .collect(),
                constraints: vec![ConstraintSnapshot {
                    name: key,
                    kind: "PRIMARY KEY".into(),
                    definition: "PRIMARY KEY (id)".into(),
                }],
                indexes,
                rls_enabled: guarded,
                rls_forced: false,
                policies: guarded
                    .then(|| PolicySnapshot {
                        name: "own_payments".into(),
                        cmd: "SELECT".into(),
                        permissive: true,
                        roles: vec!["storefront".into()],
                        qual: Some(
                            "(order_id = (current_setting('app.order_id'::text))::bigint)".into(),
                        ),
                        with_check: None,
                    })
                    .into_iter()
                    .collect(),
            }
        })
        .collect();
    snapshot
}

/// The same catalogue after somebody else ran, in `shop`:
///
/// ```sql
/// ALTER TABLE customers DROP COLUMN phone;
/// ALTER TABLE orders ADD COLUMN channel text;
/// DROP INDEX placed_at_idx;
/// ALTER TABLE payments DISABLE ROW LEVEL SECURITY;
/// ALTER TABLE products ALTER COLUMN price TYPE integer;
/// ```
fn shop_snapshot_after_deployment() -> SchemaSnapshot {
    let mut snapshot = shop_snapshot();
    for table in &mut snapshot.tables {
        match table.name.as_str() {
            "customers" => table.columns.retain(|column| column.name != "phone"),
            "orders" => {
                table.indexes.retain(|index| index.name != "placed_at_idx");
                table.columns.push(ColumnSnapshot {
                    name: "channel".into(),
                    data_type: "text".into(),
                    nullable: true,
                    default_expr: None,
                    ordinal: 4,
                });
            }
            "payments" => table.rls_enabled = false,
            "products" => table.columns[2].data_type = "integer".into(),
            _ => {}
        }
    }
    snapshot
}

/// The production workbench on a database whose only schema is `shop`.
fn shop_model() -> Model {
    let mut model = Tour::workbench(true);
    model.tree = ObjectTree::default();
    model.tree.set_schemas(vec![SchemaSummary {
        name: "shop".into(),
        usable: true,
        counts: BTreeMap::from([(ObjectKind::Table, SHOP.len() as i64)]),
    }]);
    model.tree.expand_schema(&[0]);
    model.tree.selected = 1;
    let (request, path, _) = model.tree.expand_selected().expect("the table group");
    let tables = SHOP.iter().map(|table| ObjectSummary {
        schema: "shop".into(),
        name: table.name.into(),
        kind: ObjectKind::Table,
        readable: true,
        detail: None,
    });
    model
        .tree
        .apply(request, &path, MetadataPayload::Objects(tables.collect()));
    if let ConnectionState::Connected(session) = &mut model.connection {
        session.search_path = "shop".into();
    }
    model.editor.set_text(
        "SELECT id, customer_id, placed_at\nFROM shop.orders\nORDER BY placed_at DESC\nLIMIT 50;\n",
    );
    clear_result(&mut model);
    model
}

/// Holds the capture screen, then answers it with `snapshot`.
fn capture(tour: &mut Tour, effects: &[Effect], snapshot: SchemaSnapshot) {
    let [Effect::CaptureSchemaSnapshot { request, .. }] = effects else {
        panic!("expected a snapshot, got {effects:?}");
    };
    tour.expect("Capturing canonical PostgreSQL schema snapshot");
    tour.hold(350);
    tour.send(Message::SchemaSnapshotLoaded {
        request: *request,
        result: Box::new(Ok(snapshot.finalize())),
    });
}

fn schema_drift() -> MotionSequence {
    let mut tour = Tour::new(
        "schema-drift",
        "atelier",
        "Schema drift",
        "A pinned schema baseline, checked again after a deployment",
        shop_model(),
    );
    tour.hold(800);

    let effects = tour.chord('"', 600);
    capture(&mut tour, &effects, shop_snapshot());
    tour.expect("[BASELINE: NONE]");
    tour.hold(1_300);

    tour.press("b");
    tour.animate();
    tour.expect("[BASELINE: PINNED]");
    tour.expect("NO DRIFT");
    tour.hold(1_500);

    let effects = tour.press("r");
    capture(&mut tour, &effects, shop_snapshot_after_deployment());
    for finding in [
        "DRIFT DETECTED",
        "[BREAKING: 3]",
        "[WARN: 1]",
        "[INFO: 1",
        "shop.customers.phone",
        "rls_disabled",
        "column_type_changed",
        "shop.orders.placed_at_idx",
        "shop.orders.channel",
    ] {
        tour.expect(finding);
    }
    tour.hold(2_600);
    tour.press("down");
    tour.hold(2_200);
    tour.poster();
    tour.finish()
}
