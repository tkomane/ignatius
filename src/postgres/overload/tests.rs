use super::*;
use crate::routine::{ParamMode, RoutineKind, RoutineParam};

fn routine(kind: RoutineKind, data_type: &str) -> RoutineSignature {
    RoutineSignature {
        oid: 1,
        schema: "s".to_owned(),
        name: "pick".to_owned(),
        identity: format!("s.pick({data_type})"),
        kind,
        language: "sql".to_owned(),
        return_type: Some("text".to_owned()),
        is_set_returning: false,
        params: vec![RoutineParam {
            name: "v".to_owned(),
            data_type: data_type.to_owned(),
            mode: ParamMode::In,
            default_value: None,
            has_default: false,
        }],
        source: String::new(),
        volatility: "volatile".to_owned(),
        security_definer: false,
    }
}

#[test]
fn the_outermost_call_is_read_from_a_parse_tree() {
    for (tree, expected) in [
        // As PostgreSQL 18.7 sends it: lines break at any space.
        (
            "{QUERY :commandType 1 :targetList ({TARGETENTRY :expr {FUNCEXPR :funcid\n108546 \
             :funcresulttype 25 :args ({FUNCEXPR :funcid 77 :args <>})}})}",
            ParsedCall::Routine(108_546),
        ),
        (
            "{QUERY :targetList ({TARGETENTRY :expr {AGGREF :aggfnoid 12 :aggtype 23",
            ParsedCall::Routine(12),
        ),
        (
            "{QUERY :targetList ({TARGETENTRY :expr {WINDOWFUNC :winfnoid 13 :wintype 23",
            ParsedCall::Routine(13),
        ),
        (
            "{QUERY :targetList ({TARGETENTRY :expr {CONST :consttype 9",
            ParsedCall::NoRoutine,
        ),
        // Names in it, which PostgreSQL escapes.
        (
            "{CALLSTMT :funccall {FUNCCALL :funcname (\"a\\ :funcid\\ 5\" \":funcid\")} \
             :resname :funcid :funcexpr {FUNCEXPR :funcid 14 :x",
            ParsedCall::Routine(14),
        ),
        (
            "{QUERY :resname a\r:funcid\u{2003}5 :expr {FUNCEXPR :funcid 15 :x",
            ParsedCall::Routine(15),
        ),
        ("", ParsedCall::NoRoutine),
    ] {
        assert_eq!(called_routine(tree), expected, "{tree}");
    }
}

#[test]
fn only_an_open_question_takes_log_messages_and_it_keeps_the_first_tree() {
    let listener = ParseListener::default();
    let log = Some(Severity::Log);
    let tree = |oid: u32| format!("{{FUNCEXPR :funcid {oid} :args <>}}");
    assert!(!listener.take(log, "parse tree:", Some(&tree(1))));

    let listening = listener.open();
    assert_eq!(listening.answer(), ParsedCall::Unanswered);
    // The server's own statement logging, and a notice from someone's trigger.
    assert!(listener.take(log, "statement: BEGIN", None));
    assert!(!listener.take(Some(Severity::Notice), "parse tree:", Some(&tree(2))));
    assert_eq!(listening.answer(), ParsedCall::Unanswered);
    assert!(listener.take(log, "parse tree:", Some(&tree(3))));
    assert!(listener.take(
        log,
        "parse tree:",
        Some("{QUERY :utilityStmt {TRANSACTIONSTMT")
    ));
    assert_eq!(listening.answer(), ParsedCall::Routine(3));

    drop(listening);
    assert!(!listener.take(log, "parse tree:", Some(&tree(4))));
    assert_eq!(listener.open().answer(), ParsedCall::Unanswered);
}

#[test]
fn a_question_holds_none_of_the_values_and_keeps_every_type() {
    let mut function = routine(RoutineKind::Function, "anycompatible");
    function.params.push(RoutineParam {
        name: "n".to_owned(),
        data_type: "integer".to_owned(),
        mode: ParamMode::In,
        default_value: Some("5".to_owned()),
        has_default: true,
    });
    let args = [
        ("v".to_owned(), RoutineArgument::Text("private".to_owned())),
        ("$2".to_owned(), RoutineArgument::Text("7".to_owned())),
    ]
    .into();
    assert_eq!(
        question(&function, &args),
        r#"SELECT "s"."pick"(NULL, NULL::integer);"#
    );
    assert_eq!(
        question(&function, &BTreeMap::new()),
        r#"SELECT "s"."pick"(NULL, 5::integer);"#
    );
}

#[test]
fn a_refusal_names_both_routines_and_advises_only_what_can_help() {
    let open = routine(RoutineKind::Function, "anycompatible");
    let typed = routine(RoutineKind::Procedure, "integer");
    let typed_value = "give the value a type the other does not take, as in 5::integer";

    let reason = runs_another(&open, "s.pick(text)");
    assert!(
        reason.starts_with("PostgreSQL would run s.pick(text) instead of s.pick(anycompatible)."),
        "{reason}"
    );
    assert!(reason.contains(typed_value), "{reason}");

    // Every value has its type already, so another one would not help.
    let reason = runs_another(&typed, "s.pick(integer, text)");
    assert!(reason.contains("rename one of them"), "{reason}");
    assert!(!reason.contains("typed"), "{reason}");

    let reason = ambiguous(&open, &["s.pick(integer)", "s.pick(boolean)"]);
    assert!(
        reason.starts_with(
            "PostgreSQL cannot tell s.pick(anycompatible) from s.pick(integer); s.pick(boolean) \
             in this call."
        ),
        "{reason}"
    );
    assert!(read_as_cast(&open).contains(r#"a cast to the type "s"."pick", not as a call"#));
    assert!(unanswered(&open).contains("did not say which one"));

    // A name can hold a control sequence.
    let hostile = runs_another(&open, "s.\"\u{1b}[2J\"(text)");
    assert!(!hostile.contains('\u{1b}'), "{hostile:?}");
}
