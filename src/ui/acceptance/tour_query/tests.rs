//! The two tours of everyday work: writing, running and reading a query, and
//! changing one cell through a reviewed UPDATE.

use super::tour::Tour;
use super::*;

pub(super) fn sequences() -> Vec<MotionSequence> {
    vec![workbench_tour(), reviewed_edit()]
}

/// One busy tick of the runtime, which is also how long its frame shows.
const TICK_MS: u32 = 90;

/// The development workbench with its splits dragged to give the results the
/// room, and the object tree resting on `public.orders`.
fn workbench() -> Model {
    let mut model = Tour::workbench(false);
    model.splits.sidebar_cells = Some(25);
    model.splits.editor_rows = Some(9);
    model.tree.selected = model
        .tree
        .rows()
        .iter()
        .position(|row| row.label == "orders")
        .expect("orders is in the tree");
    model
}

/// Shows a running statement for `ticks` ticks and returns the time it took.
fn run_for(tour: &mut Tour, ticks: u32) -> Duration {
    let tick = Duration::from_millis(u64::from(TICK_MS));
    for count in 1..=ticks {
        tour.send(Message::Tick {
            running_for: Some(tick * count),
        });
        tour.hold(TICK_MS);
    }
    tick * ticks
}

/// A complete result of one statement, described the way the session does it.
fn answer(
    job: JobId,
    elapsed: Duration,
    columns: &[(&str, &str)],
    rows: Vec<Vec<Cell>>,
) -> Message {
    let mut set = ResultSet::new(
        columns.iter().map(|(name, _)| (*name).to_owned()).collect(),
        100,
    );
    let count = rows.len() as u64;
    for row in rows {
        assert!(set.push(row));
    }
    assert!(
        set.set_column_types(
            columns
                .iter()
                .map(|(_, data_type)| Some((*data_type).to_owned()))
                .collect()
        )
    );
    set.set_structured_columns(
        columns
            .iter()
            .map(|(_, data_type)| {
                (*data_type == "jsonb").then_some(crate::structured::Column {
                    kind: crate::structured::Kind::Jsonb,
                    partial_edit: true,
                    origin: Some(crate::structured::Origin {
                        table: 16_402,
                        attribute: 6,
                        type_oid: 3802,
                        typmod: -1,
                    }),
                })
            })
            .collect(),
    );
    finished(job, elapsed, Some(set), count)
}

fn finished(job: JobId, elapsed: Duration, set: Option<ResultSet>, rows: u64) -> Message {
    let mut execution = showcase_execution(job, elapsed);
    execution.statements[0].result_set = set;
    execution.statements[0].rows_affected = Some(rows);
    Message::ExecutionFinished(Box::new(execution))
}

/// The statement the workbench tour types. Completion quotes what it inserts.
const PAID_SQL: &str = "SELECT id, customer, amount_cents, shipping\n\
     FROM public.\"orders\"\n\
     WHERE status = 'paid';";

/// `public.orders.shipping` for every paid order, as PostgreSQL prints
/// `jsonb`: shorter keys first, then by byte.
const SHIPPING: [(&str, &str); 9] = [
    (
        "1",
        r#"{"eta": "2026-12-04", "city": "London", "items": [{"qty": 2, "sku": "RACK-02"}, {"qty": 1, "sku": "CABLE-9"}], "method": "courier", "insured": true, "tracking": {"stage": "in transit", "carrier": "Parcelline"}, "signed_by": null}"#,
    ),
    (
        "2",
        r#"{"eta": "2026-12-02", "city": "Arlington", "items": [{"qty": 4, "sku": "FAN-120"}], "method": "courier", "insured": true}"#,
    ),
    (
        "5",
        r#"{"eta": "2026-12-07", "city": "Boston", "items": [{"qty": 1, "sku": "SHELF-4"}], "method": "freight", "insured": true}"#,
    ),
    (
        "7",
        r#"{"eta": "2026-12-09", "city": "Manchester", "items": [{"qty": 8, "sku": "RACK-02"}], "method": "freight", "insured": true}"#,
    ),
    (
        "9",
        r#"{"eta": "2026-12-03", "city": "Stanford", "items": [{"qty": 3, "sku": "SHELF-4"}], "method": "freight", "insured": false}"#,
    ),
    (
        "11",
        r#"{"eta": "2026-12-08", "city": "Boston", "items": [{"qty": 5, "sku": "RACK-02"}], "method": "freight", "insured": true}"#,
    ),
    (
        "14",
        r#"{"eta": "2026-12-05", "city": "New York", "items": [{"qty": 2, "sku": "UPS-900"}], "method": "courier", "insured": true}"#,
    ),
    (
        "17",
        r#"{"eta": "2026-12-04", "city": "Seattle", "items": [{"qty": 6, "sku": "FAN-120"}], "method": "courier", "insured": false}"#,
    ),
    (
        "18",
        r#"{"eta": "2026-12-01", "city": "Oxford", "items": [{"qty": 1, "sku": "CABLE-9"}], "method": "collect", "insured": false}"#,
    ),
];

/// The answer to [`PAID_SQL`].
fn paid_orders(job: JobId, elapsed: Duration) -> Message {
    let rows = SHOWCASE_ORDER_ROWS
        .iter()
        .filter(|(_, _, status, _, _)| *status == "paid")
        .map(|(id, customer, _, amount, _)| {
            let (_, shipping) = SHIPPING
                .iter()
                .find(|(order, _)| order == id)
                .expect("every paid order ships");
            [*id, *customer, *amount, *shipping]
                .map(|text| Cell::Text(text.into()))
                .to_vec()
        })
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), SHIPPING.len());
    answer(
        job,
        elapsed,
        &[
            ("id", "int4"),
            ("customer", "text"),
            ("amount_cents", "int4"),
            ("shipping", "jsonb"),
        ],
        rows,
    )
}

/// The showcase catalogue with the rest of the tables the object tree lists,
/// and the `jsonb` column of `public.orders` the statement reads.
fn catalog(model: &Model) -> crate::query::completion::CompletionCatalog {
    use crate::query::completion::{CatalogColumn, CatalogObject, CatalogObjectKind};
    let mut catalog = showcase_completion_catalog();
    let rows = model.tree.rows();
    let group = rows
        .iter()
        .position(|row| row.label == "tables (21)")
        .expect("the table group");
    for row in &rows[group + 1..=group + 21] {
        if !catalog
            .objects
            .iter()
            .any(|object| object.name == row.label)
        {
            catalog.objects.push(CatalogObject {
                kind: CatalogObjectKind::Table,
                schema: "public".into(),
                name: row.label.to_string(),
                readable: true,
                detail: None,
            });
        }
    }
    catalog
        .relations
        .iter_mut()
        .find(|relation| relation.name == "orders")
        .expect("orders is in the catalogue")
        .columns
        .push(CatalogColumn {
            name: "shipping".into(),
            data_type: "jsonb".into(),
        });
    catalog
}

fn workbench_tour() -> MotionSequence {
    let mut model = workbench();
    model.last_execution = None;
    model.last_elapsed = None;
    model.result_grid.reset_view();
    model.selected_column = 0;
    model.editor.set_text("");
    // `ui.completion = false`: the menu opens when it is asked for, so words
    // typed at recording speed do not flash one.
    model.completion.enabled = false;
    model.completion.catalog = crate::app::completion::CatalogStatus::Ready {
        catalog: catalog(&model),
        loaded_at: "2026-11-23 09:41:07 +02:00".into(),
    };
    let mut tour = Tour::new(
        "workbench-tour",
        "atelier",
        "PostgreSQL workbench",
        "A query written with schema completion, run, sorted and inspected",
        model,
    );
    tour.expect("No query has run yet.");
    tour.hold(800);

    // Write it, with the catalogue naming the table.
    tour.type_text("SELECT id, customer, amount_cents, shipping", 35);
    tour.type_text("\nFROM public.", 45);
    tour.chord(' ', 0);
    tour.expect("objects in schema public");
    tour.hold(900);
    tour.type_text("o", 500);
    tour.expect("1 of 1 shown, 24 in scope");
    tour.press("enter");
    tour.hold(250);
    tour.type_text("\nWHERE status = 'paid';", 40);
    tour.hold(350);
    assert_eq!(tour.model.editor.text(), PAID_SQL);

    // Run it.
    let effects = tour.press("ctrl+r");
    let [Effect::Execute { job, sql }] = effects.as_slice() else {
        panic!("running the buffer sends it: {effects:?}");
    };
    assert_eq!(sql, PAID_SQL);
    let job = *job;
    let elapsed = run_for(&mut tour, 6);
    tour.expect("Running");
    tour.send(paid_orders(job, elapsed));
    assert!(tour.animate() >= 10, "the result settles");
    tour.expect("9 rows, 540 ms");
    tour.hold(1_100);

    // Sort it.
    tour.press("tab");
    tour.animate();
    tour.press("right");
    tour.hold(140);
    tour.press("right");
    tour.hold(300);
    tour.chord('g', 0);
    tour.hold(450);
    tour.type_text("sort", 70);
    tour.expect("Sort selected column");
    tour.hold(400);
    tour.press("enter");
    tour.animate();
    tour.expect("sorted by amount_cents ascending");
    tour.expect("amount_cents: 9 rows | 9 non-null | 0 null | 9 distinct | min 2100");
    tour.hold(1_700);
    tour.poster();

    // Read one value in full.
    tour.press("right");
    tour.hold(700);
    tour.chord('i', 0);
    tour.animate();
    tour.expect("Cell Detail");
    tour.expect(r#""carrier"  "Parcelline""#);
    tour.hold(700);
    for _ in 0..6 {
        tour.press("down");
        tour.hold(90);
    }
    tour.expect(r#"Path $ / "items" / [0] / "sku""#);
    tour.hold(2_300);
    tour.finish()
}

const EDIT_SQL: &str = "SELECT id, customer, status, amount_cents\n\
     FROM public.orders\n\
     WHERE status IN ('paid', 'pending')\n\
     ORDER BY id DESC;";

/// The answer to [`EDIT_SQL`], with `status` as it is for order 20.
fn newest_orders(job: JobId, elapsed: Duration, status_of_20: &str) -> Message {
    let rows = SHOWCASE_ORDER_ROWS
        .iter()
        .rev()
        .map(|(id, customer, status, amount, _)| {
            let status = if *id == "20" { status_of_20 } else { status };
            [*id, *customer, status, *amount]
                .map(|text| Cell::Text(text.into()))
                .to_vec()
        })
        .collect();
    answer(
        job,
        elapsed,
        &[
            ("id", "int4"),
            ("customer", "text"),
            ("status", "text"),
            ("amount_cents", "int4"),
        ],
        rows,
    )
}

fn reviewed_edit() -> MotionSequence {
    let mut model = workbench();
    model.editor.set_text(EDIT_SQL);
    let job = showcase_run(&mut model, EDIT_SQL);
    update(
        &mut model,
        newest_orders(job, Duration::from_millis(42), "pending"),
    );
    let mut tour = Tour::new(
        "reviewed-edit",
        "atelier",
        "Reviewed edit",
        "One cell changed through an UPDATE that is read before it is sent",
        model,
    );
    tour.hold(700);
    tour.press("tab");
    tour.animate();
    tour.press("right");
    tour.hold(140);
    tour.press("right");
    tour.hold(450);

    // Ask for the edit: the workbench reads the key and the privileges first.
    let effects = tour.chord('u', 0);
    let [Effect::LoadUpdateTarget { request, .. }] = effects.as_slice() else {
        panic!("the edit starts with the table's metadata: {effects:?}");
    };
    tour.hold(120);
    tour.send(Message::UpdateTargetLoaded {
        request: *request,
        result: Box::new(Ok(crate::postgres::metadata::UpdateRelation {
            schema: "public".into(),
            relation: "orders".into(),
            kind: crate::postgres::ObjectKind::Table,
            readable: true,
            writable: true,
            columns: showcase_order_columns(),
        })),
        transaction: None,
    });
    tour.expect("Target: public.orders.status");
    tour.hold(700);
    tour.type_text("paid", 90);
    tour.hold(400);

    // The point of the tour: the exact statement, with nothing sent.
    let effects = tour.press("enter");
    assert!(effects.is_empty(), "a review sends nothing: {effects:?}");
    for words in [
        "Confirm cell update",
        "Primary-key identity: id",
        r#"SET "status" = E'paid' WHERE "id" = E'20'"#,
        "Nothing has been sent yet.",
    ] {
        tour.expect(words);
    }
    tour.hold(4_200);
    tour.poster();

    let effects = tour.press("enter");
    let [Effect::ExecuteParameterized { job, .. }] = effects.as_slice() else {
        panic!("confirming sends one UPDATE: {effects:?}");
    };
    let job = *job;
    let elapsed = run_for(&mut tour, 2);
    tour.send(finished(job, elapsed, None, 1));
    tour.expect("PostgreSQL reported 1 row(s) affected.");
    tour.expect("Shafi Goldwasser  │ pending ");
    tour.hold(1_600);

    // The grid is a snapshot until it is read again.
    let effects = tour.press("f6");
    let [Effect::Execute { job, sql }] = effects.as_slice() else {
        panic!("a refresh runs the same SELECT: {effects:?}");
    };
    assert_eq!(sql, EDIT_SQL);
    let job = *job;
    let elapsed = run_for(&mut tour, 2);
    tour.send(newest_orders(job, elapsed, "paid"));
    tour.animate();
    tour.expect("Retained result refreshed once");
    tour.expect("Shafi Goldwasser  │ paid ");
    tour.hold(2_000);
    tour.finish()
}
