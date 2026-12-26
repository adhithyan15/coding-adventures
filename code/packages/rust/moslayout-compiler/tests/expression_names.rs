//! Every identifier inside a layout expression resolves (UI29 §3.4, #23011).
//!
//! `( bobies[i] )`, where the component declares `bodies`, used to compile:
//! the validator read an expression as opaque text. These tests pin what an
//! expression may name, and what it says when it names something else.

use std::sync::OnceLock;

use moslayout_compiler::{
    compile, validate, CompileError, ErrorKind, LayoutDef, LayoutNode, LayoutProp, LayoutPropValue,
};

/// The interface every case is checked against.
fn interface() -> &'static str {
    // Compiled once: the hostile-input cases ask for it thousands of times.
    static DESCRIPTOR: OnceLock<String> = OnceLock::new();
    DESCRIPTOR.get_or_init(|| {
        mosmodel_compiler::compile(
            r#"component Card {
  slot title : text ;
  slot bodies : list<text> ;
  slot rows : list<list<text>> ;
  slot selected-index : number ;
  slot open : bool ;
  emit onPick ( index : number ) ;
}"#,
        )
        .expect("fixture interface")
        .descriptor_json
    })
}

/// Compile `body` as the children of a `Column`, inside a loop that binds
/// `row` and `i`.
fn in_loop(body: &str) -> Result<(), Vec<CompileError>> {
    top(&format!(
        "For ( each: slot: rows , as: row , index: i ) {{ {body} }}"
    ))
}

/// Compile `body` as the children of the root `Column`.
fn top(body: &str) -> Result<(), Vec<CompileError>> {
    let source = format!("layout Card {{ Column [ card ] {{ {body} }} }}");
    compile(&source, Some(interface())).map(|_| ())
}

fn text(expr: &str) -> String {
    format!("Text ( content: ( {expr} ) )")
}

/// The single error `body` produces.
fn one_error(result: Result<(), Vec<CompileError>>, body: &str) -> CompileError {
    let errors = result.expect_err(body);
    assert_eq!(errors.len(), 1, "{body}: {errors:?}");
    errors.into_iter().next().unwrap()
}

#[test]
fn declared_names_literals_and_loop_bindings_resolve() {
    for expr in [
        "bodies[i]",
        "row[0]",
        "rows[i][1]",
        "i == selectedIndex",
        "true",
        "!open && false || open",
        "((i)) < (selectedIndex)",
        "rows[rows[i][selectedIndex]][0]",
        "title == \"a.b [bogus] nope\"",
        "row[i] == \"x\"",
    ] {
        in_loop(&text(expr)).unwrap_or_else(|e| panic!("{expr}: {e:?}"));
    }
}

#[test]
fn an_unknown_identifier_is_named_with_the_nearest_declared_one() {
    let body = text("bobies[i]");
    let error = one_error(in_loop(&body), &body);
    assert_eq!(error.kind, ErrorKind::UnboundName);
    assert_eq!(
        error.message,
        "`Card` layout: name `bobies` in the expression `( bobies [ i ] )` of \
         `Text ( content: … )` at Column[card] > For#1 > Text#1 is not bound — no enclosing \
         `For` binds it and Card.mil declares no slot `bobies`; did you mean `bodies`?"
    );
}

#[test]
fn every_misspelt_name_is_refused_wherever_it_stands() {
    // (expression, the name reported, the suggestion)
    for (expr, name, suggestion) in [
        ("bodies[j]", "j", Some("i")),
        ("i == selectedIndx", "selectedIndx", Some("selectedIndex")),
        ("rows[rows[i][titel]][0]", "titel", Some("title")),
        ("((!(opne)))", "opne", Some("open")),
        ("open && rwo", "rwo", Some("row")),
        ("zzzzzzzz", "zzzzzzzz", None),
        ("True", "True", None),
        ("null", "null", None),
        ("undefined", "undefined", None),
    ] {
        let body = text(expr);
        let error = one_error(in_loop(&body), expr);
        assert_eq!(error.kind, ErrorKind::UnboundName, "{expr}");
        assert!(
            error.message.contains(&format!("`{name}`")),
            "{expr}: {error}"
        );
        match suggestion {
            Some(s) => assert!(
                error.message.ends_with(&format!("; did you mean `{s}`?")),
                "{expr}: {error}"
            ),
            None => assert!(!error.message.contains("did you mean"), "{expr}: {error}"),
        }
    }
}

#[test]
fn only_the_bound_spelling_of_a_name_is_admitted() {
    // Emitters bind `selectedIndex` and copy the text: `selected-index`
    // there is a subtraction, and `Title` reads nothing.
    for (expr, written, bound) in [
        ("i == selected-index", "selected-index", "selectedIndex"),
        ("bodies[selected-index]", "selected-index", "selectedIndex"),
        ("bodies[selected-Index]", "selected-Index", "selectedIndex"),
        ("Title == \"a\"", "Title", "title"),
        ("I == 1", "I", "i"),
    ] {
        let body = text(expr);
        let error = one_error(in_loop(&body), expr);
        assert_eq!(error.kind, ErrorKind::UnboundName, "{expr}");
        assert!(
            error.message.contains(&format!("name `{written}`"))
                && error.message.contains(&format!("write `{bound}`")),
            "{expr}: {error}"
        );
    }
}

#[test]
fn a_binding_keyword_is_not_an_operand() {
    // Each of these would be copied into the output as `slot : …`.
    for (expr, needle) in [
        ("slot: title == 1", "`slot: title`"),
        ("slot: title", "`slot: title`"),
        ("open && slot: selected-index", "write `selectedIndex`"),
        ("slot: titel", "did you mean `title`?"),
        ("emit: onPick", "`emit: onPick`"),
        ("layout: title", "`layout: title`"),
        ("pkg: title", "`pkg: title`"),
    ] {
        let body = text(expr);
        let error = one_error(in_loop(&body), expr);
        assert_eq!(
            error.kind,
            ErrorKind::InvalidPrimitiveUsage,
            "{expr}: {error}"
        );
        assert!(error.message.contains(needle), "{expr}: {error}");
    }
    // As a whole prop value both stay legal.
    top("Text ( content: slot: title )").expect("slot: as a value");
    top("HostButton ( onClick: emit: onPick )").expect("emit: as a value");
}

#[test]
fn a_member_is_never_resolvable() {
    for (expr, member) in [
        ("bodies.length", "length"),
        ("bodies[i].lenght", "lenght"),
        ("row.title", "title"),
        ("title.typo", "typo"),
        ("(rows[i])[0].x", "x"),
        ("rows[bodies.x]", "x"),
        ("title.y", "y"),
        ("true.z", "z"),
    ] {
        let body = text(expr);
        let error = one_error(in_loop(&body), expr);
        assert_eq!(error.kind, ErrorKind::UnboundName, "{expr}");
        assert!(
            error.message.contains(&format!("member `.{member}`")),
            "{expr}: {error}"
        );
    }
}

#[test]
fn a_quoted_expression_is_printed_without_control_or_bidi_characters() {
    let body = text("nope == \"\u{1b}[2J\u{202e}\"");
    let error = one_error(in_loop(&body), &body);
    assert!(
        !error.message.contains(['\u{1b}', '\u{202e}']),
        "{}",
        error.message.escape_debug()
    );
}

#[test]
fn a_string_inside_an_index_is_a_member_read_and_is_refused() {
    for expr in [
        "bodies[\"length\"]",
        "bodies[i][\"x\"]",
        "bodies[0 || \"x\"]",
        "bodies[!\"x\"]",
        "bodies[(\"x\")]",
        "rows[bodies[\"x\"]]",
    ] {
        let body = text(expr);
        let error = one_error(in_loop(&body), expr);
        assert_eq!(error.kind, ErrorKind::UnboundName, "{expr}");
        assert!(error.message.contains("string"), "{expr}: {error}");
    }
}

#[test]
fn the_grammar_has_no_calls() {
    for expr in ["len(bodies)", "bodies.at(0)", "title()"] {
        assert!(in_loop(&text(expr)).is_err(), "{expr}");
    }
}

#[test]
fn a_loop_binding_is_in_scope_only_inside_its_loop() {
    // A sibling after the loop, and a sibling loop.
    let body = "For ( each: slot: rows , as: row ) { Text ( content: row ) } \
                Text ( content: ( row[0] ) )";
    one_error(top(body), body);
    let body = "For ( each: slot: rows , as: row ) { Text ( content: row ) } \
                For ( each: slot: rows , as: cell ) { Text ( content: ( row[0] ) ) }";
    one_error(top(body), body);
    // `each:` is read outside its own loop, `when:` inside the enclosing one.
    let body = "For ( each: ( cell ) , as: cell ) { Text ( content: cell ) }";
    one_error(top(body), body);
    let body = "For ( each: slot: rows , as: row , index: i ) { \
                  For ( each: ( row ) , as: cell ) { \
                    If ( when: ( cell == row[i] ) ) { Text ( content: cell ) } } }";
    top(body).expect("outer bindings are visible in an inner loop");
}

#[test]
fn a_binding_may_shadow_a_slot() {
    top("For ( each: slot: rows , as: title , index: open ) { Text ( content: ( title[open] ) ) }")
        .expect("For wins inside its body");
    // After the loop the name is the slot again.
    top(
        "For ( each: slot: rows , as: title ) { Text ( content: title ) } \
         Text ( content: ( title == \"a\" ) )",
    )
    .expect("the slot after the loop");
}

#[test]
fn a_kebab_binding_is_known_to_expressions_only_as_emitters_bind_it() {
    top(
        "For ( each: slot: bodies , as: note-type ) { Text ( content: ( noteType ) ) \
         Text ( content: note-type ) }",
    )
    .expect("camelCase in the expression, either as a bare value");
    let body = "For ( each: slot: bodies , as: note-type ) { Text ( content: ( note-type ) ) }";
    assert!(one_error(top(body), body)
        .message
        .contains("write `noteType`"));
}

#[test]
fn a_capitalised_binder_is_bound_in_its_lower_case_form() {
    // `index: I` declares `i` in the output, so `i` reads it and `I` is free.
    top("For ( each: slot: rows , as: row , index: I ) { Text ( content: ( row[i] ) ) }")
        .expect("the emitted parameter is `i`");
    let body = "For ( each: slot: rows , as: row , index: I ) { Text ( content: ( row[I] ) ) }";
    assert!(one_error(top(body), body).message.contains("write `i`"));
    // `as: Title` binds `title`, shadowing the slot, as the emitted code does.
    top("For ( each: slot: rows , as: Title ) { Text ( content: ( title[0] ) ) }")
        .expect("title is the loop variable");
}

#[test]
fn a_backtick_in_a_string_cannot_close_the_quoted_expression() {
    let body = text("nope == \"` forged `\"");
    let error = one_error(in_loop(&body), &body);
    assert!(!error.message.contains("` forged `"), "{error}");
    assert!(error.message.contains("\\u{60} forged"), "{error}");
}

#[test]
fn call_site_and_control_flow_expressions_are_checked_in_the_writers_scope() {
    let body = "pkg::mosaic-pkg-lib::Card ( label: ( titel ) )";
    assert!(one_error(top(body), body).message.contains("`titel`"));
    let body = "pkg::mosaic-pkg-lib::Widget ( label: ( title.x ) )";
    one_error(top(body), body);
    let body = "If ( when: ( opn ) ) { Text ( content: title ) }";
    one_error(top(body), body);
}

#[test]
fn a_bare_name_typo_also_gets_a_suggestion() {
    let body = "Text ( content: titel )";
    let error = one_error(top(body), body);
    assert!(
        error.message.ends_with("; did you mean `title`?"),
        "{error}"
    );
}

#[test]
fn expression_reports_share_the_cap_of_one_hundred() {
    let body = "Text ( content: ( nope ) ) ".repeat(250);
    let errors = top(&body).expect_err("all unbound");
    assert_eq!(errors.len(), 101);
    assert!(errors[100].message.contains("150 more"), "{}", errors[100]);
}

#[test]
fn without_an_interface_the_rule_is_skipped() {
    compile(
        "layout Card { Column { Text ( content: ( nope.member[\"x\"] ) ) } }",
        None,
    )
    .expect("no interface, no names to resolve against");
}

/// A `LayoutDef` can be built by hand or rewritten by the inliner, so the
/// check reads whatever text it is given.
fn validate_text(expr: &str) -> Result<(), Vec<CompileError>> {
    let def = LayoutDef {
        component_name: "Card".to_string(),
        root: LayoutNode {
            tag: "Text".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::Expr(expr.to_string()),
            }],
            children: Vec::new(),
        },
    };
    validate(&def, Some(interface())).map(|_| ())
}

#[test]
fn text_the_inliner_writes_resolves() {
    for expr in [
        "( -1 == selectedIndex )",
        "( 0.5 < -2.25 )",
        r#"( "a \" ] . b" == title )"#,
        "( ( open ) || false )",
    ] {
        validate_text(expr).unwrap_or_else(|e| panic!("{expr}: {e:?}"));
    }
}

/// Fault: arbitrary text where an expression is expected. Every string of up
/// to four pieces from a hostile alphabet is checked: the walk returns, and
/// never panics, whatever the quoting and bracketing.
#[test]
fn arbitrary_expression_text_never_panics() {
    let pieces = [
        "\"", "\\", "[", "]", ".", ":", "-", "1", "a", " ", "é", "\u{1b}", "\n", "(",
    ];
    let mut cases = vec![String::new()];
    for _ in 0..4 {
        cases = cases
            .iter()
            .flat_map(|c| pieces.iter().map(move |p| format!("{c}{p}")))
            .collect();
        for case in cases.iter().step_by(7) {
            if let Err(errors) = validate_text(case) {
                for error in errors {
                    assert!(!error.message.chars().any(|c| c.is_control()), "{error:?}");
                }
            }
        }
    }
}

/// Fault: oversized names, expressions and binding sets. The messages stay
/// bounded.
#[test]
fn hostile_sizes_stay_bounded() {
    let long = "a".repeat(100_000);
    let deep = format!("{}{}", "[".repeat(100_000), "\"x\"");
    for expr in [long.clone(), format!("title.{long}"), deep] {
        let errors = validate_text(&expr).expect_err("unresolved");
        assert!(errors.len() <= 101);
        assert!(errors.iter().all(|e| e.message.len() < 2_000));
    }
}

/// `as:` and `index:` become two parameters of one emitted function, so they
/// must differ as bound, not only as written: `(noteType, noteType) => …` is
/// a JavaScript syntax error at the consumer's build (UI29 §3.1).
#[test]
fn as_and_index_must_bind_different_names() {
    for (element, index, bound) in [
        ("note-type", "noteType", "noteType"),
        ("noteType", "note-type", "noteType"),
        ("row", "row", "row"),
        ("row", "Row", "row"),
        ("a-b", "aB", "aB"),
    ] {
        let body = format!("For ( each: slot: rows , as: {element} , index: {index} ) {{ Box }}");
        let error = one_error(top(&body), &body);
        assert_eq!(error.kind, ErrorKind::InvalidPrimitiveUsage, "{body}");
        for part in [
            format!("`as: {element}`"),
            format!("`index: {index}`"),
            format!("both bind `{bound}`"),
        ] {
            assert!(error.message.contains(&part), "{body}: {}", error.message);
        }
        // The rule is about the loop itself, so it needs no interface.
        let source = format!("layout Card {{ Column [ card ] {{ {body} }} }}");
        assert!(compile(&source, None).is_err(), "{body}");
    }
}

/// Negative control: names that stay distinct once bound are accepted, and so
/// is an inner loop that binds what the outer loop holds (it shadows).
#[test]
fn distinct_bound_names_and_shadowing_are_accepted() {
    for body in [
        "For ( each: slot: rows , as: note-type , index: note-type-index ) { Box }",
        "For ( each: slot: rows , as: a-b , index: ab ) { Box }",
        "For ( each: slot: rows , as: row , index: roW ) { Box }",
        "For ( each: slot: rows , as: row , index: i ) { \
         For ( each: ( row ) , as: i , index: row ) { Box } }",
    ] {
        assert_eq!(top(body), Ok(()), "{body}");
    }
}
