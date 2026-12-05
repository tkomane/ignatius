use super::*;
use crate::app::{Action, Focus, Message, Model, update};

#[test]
fn psql_completion_offers_every_supported_head_including_help_aliases() {
    let state = CompletionState::default();
    let result = state.candidates_at(r"\", 1);
    assert_eq!(result.scope, CompletionScope::PsqlCommands);
    assert_eq!(result.replacement, 0..1);
    assert_eq!(result.prefix, r"\");
    let mut names = std::collections::BTreeSet::new();
    for candidate in &result.candidates {
        assert_eq!(candidate.kind, CandidateKind::PsqlCommand);
        assert_eq!(candidate.label, candidate.insert_text);
        assert!(names.insert(candidate.label.as_str()));
        assert!(
            crate::metacommand::parse_input(&candidate.insert_text)
                .unwrap()
                .is_ok()
        );
    }
    assert_eq!(result.total_count, names.len());
    assert_eq!(result.matching_count, names.len());
    assert!(result.matching_count > completion::MAX_VISIBLE_CANDIDATES);
    assert!(names.contains(r"\?"));
    assert!(names.contains(r"\h"));
    assert!(!names.contains(r"\watch stop"));
    assert!(!names.contains(r"\!"));
    assert_eq!(result.candidates[0].label, r"\d");
}

#[test]
fn psql_completion_uses_a_utf8_safe_full_head_range_and_ranks_exact_matches_first() {
    let state = CompletionState::default();
    let draft = "\r\n  \\DTy \"schéma\".*;\r\n";
    let result = state.candidates_at(draft, 7);
    assert_eq!(result.replacement, 4..8);
    assert_eq!(result.prefix, r"\DT");
    assert_eq!(result.candidates[0].label, r"\dt");
    assert_eq!(result.candidates[1].label, r"\dt+");
    assert_eq!(result.matching_count, 2);
    let mut draft = draft.to_owned();
    assert!(completion::replace_range(
        &mut draft,
        result.replacement,
        &result.candidates[0].insert_text,
    ));
    assert_eq!(draft, "\r\n  \\dt \"schéma\".*;\r\n");
    let without_arguments = state.candidates_at("\\dt\r\n", 3);
    assert_eq!(without_arguments.replacement, 0..3);
    assert_eq!(without_arguments.candidates[0].label, r"\dt");
}

#[test]
fn psql_completion_leaves_sql_and_unreviewable_tokens_alone() {
    let state = CompletionState::default();
    for (draft, cursor) in [
        (r"\!", 2),
        (r"\not_supported", 14),
        (r#"\dt"qualified""#, 3),
        (r"\dt public.*;", 8),
        (r"\dt", 0),
    ] {
        let result = state.candidates_at(draft, cursor);
        assert_eq!(result.scope, CompletionScope::PsqlCommands, "{draft:?}");
        assert!(result.candidates.is_empty(), "{draft:?}");
    }
    for draft in [
        r"SELECT '\dt'",
        r#"SELECT "\dt" FROM users"#,
        r"SELECT 1; -- \dt",
        "SELECT 1;\n\\watch",
        "\\dt\nSELECT 1;",
    ] {
        let cursor = draft.find('\\').unwrap() + 2;
        let result = state.candidates_at(draft, cursor);
        assert_eq!(result, completion::complete(draft, cursor, None));
    }
}

#[test]
fn typing_a_psql_command_keeps_the_editor_in_control_until_explicit_completion() {
    let mut model = Model::new(100);
    model.size = (40, 8);
    model.focus = Focus::Editor;
    model.completion.enabled = true;
    for ch in r"\dt".chars() {
        assert!(update(&mut model, Message::Action(Action::Insert(ch))).is_empty());
        assert!(model.completion.menu.is_none());
    }
    assert!(update(&mut model, Message::Action(Action::Complete)).is_empty());
    assert_eq!(
        model.completion.menu.as_ref().unwrap().result.scope,
        CompletionScope::PsqlCommands,
    );
    assert!(update(&mut model, Message::Action(Action::Insert(' '))).is_empty());
    assert_eq!(model.editor.text(), r"\dt ");
    assert!(model.completion.menu.is_none());
}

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
