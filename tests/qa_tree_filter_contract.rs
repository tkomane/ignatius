//! QA contract: the filter of the object tree reaches every closed group in a large database,
//! keeps what it found while a new reading waits or fails, and finds the columns of a table
//! that somebody opened.

use std::collections::BTreeMap;

use ignatius::app::tree::{MetadataPayload, NodePath, RequestId};
use ignatius::app::{Action, Effect, Message, Model, update};
use ignatius::connection::Environment;
use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
use ignatius::postgres::metadata::{ColumnInfo, ObjectKind, ObjectSummary, SchemaSummary};
use ignatius::postgres::session::SessionInfo;
use ignatius::postgres::tls::TlsState;

type Load = (RequestId, NodePath);

/// A connected workbench with this many schemas, each with one table.
fn workbench(schemas: usize) -> Model {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::Connected(Box::new(SessionInfo {
            target: "ada@127.0.0.1:5432/shop".into(),
            database: "shop".into(),
            user: "ada".into(),
            server_version: "18.7".into(),
            backend_pid: "42".into(),
            search_path: "public".into(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Development,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        })),
    );
    let one = |n| SchemaSummary {
        name: format!("s{n:03}"),
        usable: true,
        counts: BTreeMap::from([(ObjectKind::Table, 1)]),
    };
    model.tree.set_schemas((0..schemas).map(one).collect());
    model
}

/// What the workbench asks the server for, by this step.
fn loads(effects: Vec<Effect>) -> Vec<Load> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::LoadMetadata { request, path, .. } => Some((request, path)),
            _ => None,
        })
        .collect()
}

/// Opens the filter, and types this.
fn filter(model: &mut Model, text: &str) -> Vec<Load> {
    model.tree.clear_filter();
    let asked = loads(update(model, Message::Action(Action::StartFilter)));
    for letter in text.chars() {
        update(model, Message::Action(Action::Insert(letter)));
    }
    asked
}

/// Answers a load with a table of this name.
fn answer(model: &mut Model, (request, path): Load, table: &str) {
    let object = ObjectSummary {
        kind: ObjectKind::Table,
        schema: format!("s{:03}", path[0]),
        name: table.to_owned(),
        readable: true,
        detail: None,
    };
    let payload = Box::new(Ok(MetadataPayload::Objects(vec![object])));
    update(
        model,
        Message::MetadataLoaded {
            request,
            path,
            payload,
        },
    );
}

fn labels(model: &Model) -> Vec<String> {
    let rows = model.tree.rows();
    rows.into_iter().map(|row| row.label).collect()
}

/// A table that is made later is found as well: each round of filters reads all the groups
/// again, a part at a time.
#[test]
fn filters_reach_every_group_of_a_large_tree_again_and_again() {
    let mut model = workbench(200);
    for round in ["first", "second", "third"] {
        let mut asked = 0;
        for _ in 0..5 {
            for load in filter(&mut model, round) {
                let table = format!("{round}_{:03}", load.1[0]);
                answer(&mut model, load, &table);
                asked += 1;
            }
        }
        assert!(asked > 200, "{round}: {asked}");
        for wanted in [0, 49, 99, 150, 199] {
            let name = format!("{round}_{wanted:03}");
            for load in filter(&mut model, &name) {
                let table = format!("{round}_{:03}", load.1[0]);
                answer(&mut model, load, &table);
            }
            assert!(labels(&model).contains(&name), "{name}");
        }
        assert_eq!(model.tree.filter_gaps().unread, 0, "{round}");
    }
}

/// A group that cannot be read right now still shows what it held, and counts as unread.
#[test]
fn a_reading_that_waits_or_fails_takes_nothing_away_from_the_filter() {
    let mut model = workbench(1);
    for load in filter(&mut model, "orders") {
        answer(&mut model, load, "orders");
    }
    for fails in [false, true] {
        let again = filter(&mut model, "orders");
        assert!(!again.is_empty(), "a new filter reads again");
        for (request, path) in again {
            let message = if fails {
                let payload = Box::new(Err(Diagnostic::new(
                    DiagnosticKind::Connection,
                    "connection closed",
                    "reading tables",
                )));
                Message::MetadataLoaded {
                    request,
                    path,
                    payload,
                }
            } else {
                Message::MetadataDeferred { request, path }
            };
            update(&mut model, message);
        }
        assert!(labels(&model).contains(&"orders".to_owned()), "{fails}");
        assert!(model.tree.filter_gaps().unread > 0, "{fails}");
    }
    // The next one that gets an answer is believed, also where the table is gone.
    for load in filter(&mut model, "orders") {
        answer(&mut model, load, "invoices");
    }
    assert!(labels(&model).is_empty(), "{:?}", labels(&model));
}

/// The documentation says that the filter finds the columns of a table that was opened. That
/// also holds once its group is closed.
#[test]
fn the_filter_finds_the_columns_of_an_opened_table_in_a_closed_group() {
    let mut model = workbench(1);
    model.tree.expand_schema(&[0]);
    for _ in ["the group", "the table"] {
        model.tree.move_selection(1);
        let (request, path, _) = model.tree.expand_selected().expect("a load");
        if path.len() == 2 {
            answer(&mut model, (request, path), "orders");
            continue;
        }
        let column = ColumnInfo {
            name: "customer_ref".into(),
            data_type: "integer".into(),
            nullable: true,
            primary_key: false,
            default: None,
            requires_default_on_insert: false,
        };
        let relation = MetadataPayload::Relation {
            columns: vec![column],
            indexes: Vec::new(),
        };
        assert!(model.tree.apply(request, &path, relation));
    }
    model.tree.move_selection(-1);
    model.tree.collapse_selected();
    assert!(!labels(&model).contains(&"customer_ref".to_owned()));

    let again = filter(&mut model, "customer_ref");
    assert!(!again.is_empty(), "a new filter reads the closed group");
    for load in again {
        answer(&mut model, load, "orders");
    }
    assert!(labels(&model).contains(&"customer_ref".to_owned()));
}
