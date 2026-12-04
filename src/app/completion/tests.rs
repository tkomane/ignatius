use super::*;
use crate::query::completion::{CandidateKind, CompletionScope};

#[test]
fn refreshed_menu_keeps_the_right_source_when_order_and_insertion_change() {
    let right = Candidate {
        label: "shared_id".into(),
        insert_text: r#""shared_id""#.into(),
        qualified: false,
        kind: CandidateKind::Column,
        schema: Some("app".into()),
        source: Some("r".into()),
        detail: Some("integer".into()),
    };
    let left = Candidate {
        source: Some("l".into()),
        ..right.clone()
    };
    let initial = CompletionResult {
        replacement: 0..2,
        prefix: "sh".into(),
        scope: CompletionScope::Columns,
        candidates: vec![left.clone(), right.clone()],
        matching_count: 2,
        total_count: 2,
    };
    let mut menu = CompletionMenu::new(initial.clone(), true);
    menu.move_selection(1);

    let other_schema = Candidate {
        schema: Some("other".into()),
        ..right.clone()
    };
    let other_kind = Candidate {
        kind: CandidateKind::Cte,
        ..right.clone()
    };
    let qualified_right = Candidate {
        insert_text: r#""r"."shared_id""#.into(),
        qualified: true,
        detail: Some("bigint".into()),
        ..right
    };
    let refreshed = menu.refreshed(CompletionResult {
        candidates: vec![other_schema, left, other_kind, qualified_right.clone()],
        matching_count: 4,
        total_count: 4,
        ..initial
    });

    assert_eq!(refreshed.selected_candidate(), Some(&qualified_right));
}
