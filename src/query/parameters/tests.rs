use super::*;

fn bindings(names: &[&str], values: &[&str]) -> ParameterBindings {
    ParameterBindings::from_secrets(
        names.iter().map(|name| (*name).to_owned()).collect(),
        values
            .iter()
            .map(|value| SecretString::from((*value).to_owned()))
            .collect(),
    )
    .expect("valid bindings")
}

#[test]
fn discovers_only_executable_names_in_first_use_order() {
    let sql = r#"SELECT ':ignored', ":also_ignored", $$:body$$,
        :first, value::text, :first, :second
        /* :comment /* :nested */ */ -- :line
        WHERE note = E'escaped \' :literal'"#;
    let template = discover(sql).expect("template");
    assert_eq!(template.names(), ["first", "second"]);
    assert_eq!(template.occurrences().len(), 3);
    assert_eq!(template.occurrences()[0].name, "first");
}

#[test]
fn punctuation_after_a_colon_is_left_for_postgresql() {
    let template = discover("SELECT :ok, :=, :9, ::text, :_").expect("template");
    assert_eq!(template.names(), ["ok", "_"]);
}

#[test]
fn the_colon_of_an_array_slice_starts_no_name() {
    for slice in ["a[1:n]", "a[1 :n]", "a[f(x):n]", "a[b[2]:n]", "a[1:2][3:n]"] {
        let template = discover(slice).expect("template");
        assert!(template.names().is_empty(), "{slice}: {template:?}");
    }
    // Where a value can stand, the name is one to ask for.
    let sql = "SELECT a[:low], ARRAY[1, :item], a[1 + :more], f(1):other";
    let template = discover(sql).expect("template");
    assert_eq!(template.names(), ["low", "item", "more", "other"]);
}

#[test]
fn the_distinct_name_limit_is_enforced_without_partial_output() {
    let sql = (0..=MAX_DISTINCT_PARAMETERS)
        .map(|index| format!(":p{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    assert_eq!(
        discover(&sql),
        Err(ParameterError::TooManyNames {
            limit: MAX_DISTINCT_PARAMETERS
        })
    );
}

#[test]
fn binding_repeats_one_literal_and_escapes_adversarial_text() {
    let sql = "SELECT :value, :value, :empty";
    let template = discover(sql).expect("template");
    let value = "quote ' slash \\\\ newline\n tab\t unicode ✓ ; -- /* */";
    let bound = template
        .bind(sql, &bindings(&["value", "empty"], &[value, ""]))
        .expect("bound");
    assert_eq!(
        bound,
        "SELECT E'quote \\\' slash \\\\\\\\ newline\\n tab\\t unicode ✓ ; -- /* */', E'quote \\\' slash \\\\\\\\ newline\\n tab\\t unicode ✓ ; -- /* */', E''"
    );
}

#[test]
fn nul_is_refused_without_including_the_value_in_the_error() {
    let sql = "SELECT :secret";
    let template = discover(sql).expect("template");
    let secret = "safe-marker\0never-log";
    let error = template
        .bind(sql, &bindings(&["secret"], &[secret]))
        .expect_err("NUL must be refused");
    assert_eq!(
        error,
        ParameterError::NulValue {
            name: "secret".to_owned()
        }
    );
    assert!(!error.to_string().contains("never-log"));
    assert!(!format!("{error:?}").contains("never-log"));
}

#[test]
fn bindings_debug_contains_names_but_not_values() {
    let bindings = bindings(&["token"], &["synthetic-secret"]);
    let debug = format!("{bindings:?}");
    assert!(debug.contains("token"));
    assert!(debug.contains("<hidden>"));
    assert!(!debug.contains("synthetic-secret"));
}

#[test]
fn w03_adversarial_parameter_lexer_ignores_casts_comments_quotes_and_dollar_quotes() {
    let sql = r#"
        -- :not_in_line_comment
        /* :not_in_block_comment */
        SELECT
            ':not_a_param' AS lit,
            ":not_a_col" AS col,
            $$ :not_in_dollar_quote $$ AS body,
            value::text AS casted
        FROM orders
        WHERE tenant = :tenant_id
    "#;
    let template = discover(sql).expect("valid template");
    assert_eq!(template.names(), ["tenant_id"]);
    assert_eq!(template.occurrences().len(), 1);
    assert_eq!(template.occurrences()[0].name, "tenant_id");

    let bound = template
        .bind(sql, &bindings(&["tenant_id"], &["acme-corp"]))
        .expect("binds successfully");
    assert!(bound.contains("':not_a_param'"));
    assert!(bound.contains("\":not_a_col\""));
    assert!(bound.contains("$$ :not_in_dollar_quote $$"));
    assert!(bound.contains("-- :not_in_line_comment"));
    assert!(bound.contains("/* :not_in_block_comment */"));
    assert!(bound.contains("value::text"));
    assert!(bound.contains("WHERE tenant = E'acme-corp'"));
    assert!(!bound.contains(":tenant_id"));
}

#[test]
fn w03_unicode_dollar_body_hides_colons_while_positional_parameters_remain() {
    let sql = "SELECT $café$:hidden; :also_hidden$café$, $1, :real;";
    let template = discover(sql).expect("template");
    assert_eq!(template.names(), ["real"]);
    assert_eq!(template.occurrences().len(), 1);
    let bound = template
        .bind(sql, &bindings(&["real"], &["bound-value"]))
        .expect("binds the one executable name");
    assert_eq!(
        bound,
        "SELECT $café$:hidden; :also_hidden$café$, $1, E'bound-value';"
    );
}

#[test]
fn array_slices_with_typed_literals_unicode_and_non_ascii_identifiers_are_not_parameters() {
    let slice_sql = "SELECT a[1:E'2'::int], a[1:U&\"col\"], a[1:U&'2'], a[1:B'10'], a[1:X'2'], a[1:N'2'], a[1:né], a[1:foo$bar], a[:E'2'::int], a[:U&\"col\"], a[:né], a[:foo$bar], a[x:E'2'::int], a[x:U&\"col\"], a[x:né]";
    let template = discover(slice_sql).expect("template");
    assert!(
        template.names().is_empty(),
        "unexpected parameters: {:?}",
        template.names()
    );
    assert!(template.occurrences().is_empty());
    let bound = template
        .bind(slice_sql, &bindings(&[], &[]))
        .expect("binds unchanged");
    assert_eq!(bound, slice_sql);

    let mixed_sql = "SELECT a[:E':hidden'::int], a[1:E':hidden'::int], a[:U&\":hidden\"], a[1:U&\":hidden\"], a[:né], a[1:né], :::ignored, :real, :also_real";
    let mixed = discover(mixed_sql).expect("mixed template");
    assert_eq!(mixed.names(), ["real", "also_real"]);
    assert_eq!(mixed.occurrences().len(), 2);
    let mixed_bound = mixed
        .bind(
            mixed_sql,
            &bindings(&["real", "also_real"], &["one", "two"]),
        )
        .expect("binds only real parameters");
    assert_eq!(
        mixed_bound,
        "SELECT a[:E':hidden'::int], a[1:E':hidden'::int], a[:U&\":hidden\"], a[1:U&\":hidden\"], a[:né], a[1:né], :::ignored, E'one', E'two'"
    );
}

#[test]
fn qa_parameters_handles_nested_brackets_casts_comments_and_unicode_literals() {
    let sql = "SELECT a[x[1]:n], a[1 + 2:m], a[1 :k], :x::int, :::z, ::::w, E'\\' :nope', U&':nope', U&\":nope\", $é$:nope$é$, /* /* :nope */ :still_nope */ :real";
    let template = discover(sql).expect("template");
    assert_eq!(template.names(), ["x", "real"]);
    assert_eq!(template.occurrences().len(), 2);
    let bound = template
        .bind(sql, &bindings(&["x", "real"], &["10", "20"]))
        .expect("binds cleanly");
    assert_eq!(
        bound,
        "SELECT a[x[1]:n], a[1 + 2:m], a[1 :k], E'10'::int, :::z, ::::w, E'\\' :nope', U&':nope', U&\":nope\", $é$:nope$é$, /* /* :nope */ :still_nope */ E'20'"
    );

    let cr_comment = "SELECT 1 -- :nope\r, :yes";
    let template = discover(cr_comment).expect("cr comment");
    assert_eq!(template.names(), ["yes"]);
}
