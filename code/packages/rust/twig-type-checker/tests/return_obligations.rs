//! TW06b return-obligation contract tests. Each expectation has an independent
//! parsed source case in this integration target.
use twig_parser::{parse, Expr, Form, TypeAnnotation, TypedMode};
use twig_type_checker::check_program;

fn src(mode: &str, signature: &str, body: &str) -> String {
    format!("(module m (typed {mode}))\n(define (f {signature}) {body})\n")
}
fn parsed_return(source: &str) -> TypeAnnotation {
    let p = parse(source).expect("return fixture parses");
    let def = match &p.forms[0] {
        Form::Define(d) => d,
        other => panic!("expected define, got {other:?}"),
    };
    let lambda = match &def.expr {
        Expr::Lambda(l) => l,
        other => panic!("expected function lambda, got {other:?}"),
    };
    lambda
        .return_annotation
        .clone()
        .expect("return annotation present")
}
fn run(source: &str, mode: TypedMode) -> (bool, Vec<String>) {
    let p = parse(source).expect("fixture parses before checking");
    let r = check_program(&p, Some(mode));
    (r.ok, r.errors.iter().map(|e| e.message.clone()).collect())
}
fn assert_return_error(messages: &[String]) {
    assert!(!messages.is_empty(), "expected a return diagnostic");
    assert!(
        messages.iter().all(|m| m.to_lowercase().contains("return")),
        "unrelated diagnostic: {messages:?}"
    );
}

#[test]
fn strict_compound_return_diagnostics_keep_the_final_expression_location() {
    for body in [
        "(+ 1 2)",
        "(if #t 1 2)",
        "(let ((x 1)) x)",
        "(let* ((x 1)) x)",
        "(begin 1 2)",
        "(match 1 (_ 2))",
    ] {
        let source =
            format!("(module m (typed strict))\n(define (f -> (Int 0 128))\n    {body})\n");
        let program = parse(&source).expect("compound return fixture parses");
        let result = check_program(&program, Some(TypedMode::Strict));
        assert!(
            !result.ok,
            "unsupported return evidence remains Unknown: {body}"
        );
        assert_eq!(result.errors.len(), 1, "unrelated diagnostic: {body}");
        let diagnostic = &result.errors[0];
        assert!(diagnostic.message.contains("return"), "{body}");
        // The final expression starts after four spaces on the third source line.
        assert_eq!((diagnostic.line, diagnostic.column), (3, 5), "{body}");
    }
}

#[test]
fn lenient_wrong_kind_return_diagnostics_keep_the_literal_location() {
    let source = "(module m (typed lenient))\n(define (f -> (Int 0 128))\n    \"wrong kind\")\n";
    let program = parse(source).expect("string return fixture parses");
    let result = check_program(&program, Some(TypedMode::Lenient));
    assert!(result.ok, "lenient unsafe return still preserves admission");
    assert_eq!(result.errors.len(), 1);
    let diagnostic = &result.errors[0];
    assert!(diagnostic.message.contains("return"));
    assert_eq!((diagnostic.line, diagnostic.column), (3, 5));
}

#[test]
fn parser_range_annotation_is_retained() {
    assert_eq!(
        parsed_return(&src("strict", "-> (Int 0 128)", "7")),
        TypeAnnotation::RangeInt { lo: 0, hi: 128 }
    );
}
#[test]
fn parser_lowercase_any_is_optout_variant() {
    assert_eq!(
        parsed_return(&src("strict", "-> any", "7")),
        TypeAnnotation::Any
    );
}
#[test]
fn parser_uppercase_any_is_opaque_variant() {
    assert!(matches!(
        parsed_return(&src("strict", "-> Any", "7")),
        TypeAnnotation::Opaque(_)
    ));
}
#[test]
fn parser_membership_annotation_is_retained() {
    assert_eq!(
        parsed_return(&src("strict", "-> (Member int (1 2))", "1")),
        TypeAnnotation::MembershipInt { values: vec![1, 2] }
    );
}

#[test]
fn strict_accepts_in_range_literal_return() {
    assert!(run(&src("strict", "-> (Int 0 128)", "7"), TypedMode::Strict).0);
}
#[test]
fn strict_refuses_out_of_range_literal_return() {
    let (ok, errors) = run(&src("strict", "-> (Int 0 128)", "200"), TypedMode::Strict);
    assert!(!ok, "out-of-range return must be refused");
    assert_return_error(&errors);
}
#[test]
fn strict_uses_last_body_expression_when_safe() {
    assert!(run(&src("strict", "-> (Int 0 128)", "200 7"), TypedMode::Strict).0);
}
#[test]
fn strict_uses_last_body_expression_when_unsafe() {
    let (ok, errors) = run(&src("strict", "-> (Int 0 128)", "7 200"), TypedMode::Strict);
    assert!(!ok, "unsafe final expression must be refused");
    assert_return_error(&errors);
}
#[test]
fn strict_accepts_same_frame_refined_parameter_identity() {
    assert!(
        run(
            &src("strict", "(x : (Int 0 128)) -> (Int 0 128)", "x"),
            TypedMode::Strict
        )
        .0
    );
}
#[test]
fn strict_refuses_plain_int_parameter_identity_as_unknown() {
    let (ok, errors) = run(
        &src("strict", "(x : int) -> (Int 0 128)", "x"),
        TypedMode::Strict,
    );
    assert!(!ok, "unrefined Int identity is unknown for range return");
    assert_return_error(&errors);
}
#[test]
fn strict_refuses_unannotated_parameter_identity_as_unknown() {
    let (ok, errors) = run(&src("strict", "x -> (Int 0 128)", "x"), TypedMode::Strict);
    assert!(!ok, "unannotated identity is unknown for range return");
    assert_return_error(&errors);
}
#[test]
fn strict_refuses_bool_result_for_int_return() {
    let (ok, errors) = run(&src("strict", "-> int", "#t"), TypedMode::Strict);
    assert!(!ok);
    assert_return_error(&errors);
}
#[test]
fn strict_refuses_int_result_for_bool_return() {
    let (ok, errors) = run(&src("strict", "-> bool", "7"), TypedMode::Strict);
    assert!(!ok);
    assert_return_error(&errors);
}
#[test]
fn strict_refuses_out_of_membership_literal() {
    let (ok, errors) = run(
        &src("strict", "-> (Member int (1 2))", "7"),
        TypedMode::Strict,
    );
    assert!(!ok);
    assert_return_error(&errors);
}
#[test]
fn strict_accepts_in_membership_literal() {
    assert!(
        run(
            &src("strict", "-> (Member int (1 2))", "2"),
            TypedMode::Strict
        )
        .0
    );
}
#[test]
fn strict_refuses_uppercase_any_opaque_as_unknown() {
    let source = src("strict", "-> Any", "7");
    assert!(matches!(parsed_return(&source), TypeAnnotation::Opaque(_)));
    let (ok, errors) = run(&source, TypedMode::Strict);
    assert!(!ok);
    assert_return_error(&errors);
}
#[test]
fn lowercase_any_is_strict_optout() {
    assert!(run(&src("strict", "-> any", "200"), TypedMode::Strict).0);
}
#[test]
fn lenient_unsafe_has_return_diagnostic_but_remains_ok() {
    let (ok, errors) = run(&src("lenient", "-> (Int 0 128)", "200"), TypedMode::Lenient);
    assert!(ok);
    assert_return_error(&errors);
}
#[test]
fn lenient_unknown_is_silent_and_remains_ok() {
    let (ok, errors) = run(
        &src("lenient", "(x : int) -> (Int 0 128)", "x"),
        TypedMode::Lenient,
    );
    assert!(ok);
    assert!(
        errors.is_empty(),
        "Unknown is silent in Lenient: {errors:?}"
    );
}
#[test]
fn off_skips_unsafe_return_obligation() {
    let (ok, errors) = run(&src("off", "-> (Int 0 128)", "200"), TypedMode::Off);
    assert!(ok && errors.is_empty());
}

#[test]
fn duplicate_parameter_identity_is_unknown() {
    let (ok, errors) = run(
        &src("strict", "(x : (Int 0 128)) (x : int) -> (Int 0 128)", "x"),
        TypedMode::Strict,
    );
    assert!(!ok);
    assert_return_error(&errors);
}

#[test]
fn effectful_prefix_makes_identity_unknown() {
    let source = src("strict", "(x : (Int 0 128)) -> (Int 0 128)", "(print 0) x");
    let (baseline_ok, baseline_errors) =
        run(&source.replace(" -> (Int 0 128)", ""), TypedMode::Strict);
    assert!(baseline_ok, "control source fails: {baseline_errors:?}");
    let (ok, errors) = run(&source, TypedMode::Strict);
    assert!(!ok);
    assert_return_error(&errors);
}

#[test]
fn literal_prefix_preserves_safe_final_literal() {
    assert!(run(&src("strict", "-> (Int 0 128)", "1 7"), TypedMode::Strict).0);
}

#[test]
fn bool_literal_is_definite_mismatch_for_refined_int() {
    let (ok, errors) = run(&src("lenient", "-> (Int 0 128)", "#t"), TypedMode::Lenient);
    assert!(ok);
    assert_return_error(&errors);
}

#[test]
fn bool_literal_is_definite_mismatch_for_base_int() {
    let (ok, errors) = run(&src("lenient", "-> int", "#t"), TypedMode::Lenient);
    assert!(ok);
    assert_return_error(&errors);
}

#[test]
fn literal_at_inclusive_lower_and_exclusive_upper_boundary() {
    assert!(run(&src("strict", "-> (Int 0 128)", "0"), TypedMode::Strict).0);
    let (ok, errors) = run(&src("strict", "-> (Int 0 128)", "128"), TypedMode::Strict);
    assert!(!ok);
    assert_return_error(&errors);
}

#[test]
fn empty_member_annotation_rejects_every_literal() {
    let (ok, errors) = run(&src("strict", "-> (Member int ())", "1"), TypedMode::Strict);
    assert!(!ok);
    assert_return_error(&errors);
}

#[test]
fn reversed_range_is_empty_and_rejects_literal() {
    let (ok, errors) = run(&src("strict", "-> (Int 5 2)", "3"), TypedMode::Strict);
    assert!(!ok);
    assert_return_error(&errors);
}

#[test]
fn bool_parameter_and_string_literals_are_unsafe_for_refined_int() {
    for source in [
        src("lenient", "(x : bool) -> (Int 0 128)", "x"),
        src("lenient", "-> (Int 0 128)", "\"x\""),
        src("lenient", "(x : bool) -> (Member int (1 2))", "x"),
        src("lenient", "-> (Member int (1 2))", "\"x\""),
    ] {
        let (ok, messages) = run(&source, TypedMode::Lenient);
        assert!(ok);
        assert!(
            messages.iter().any(|m| m.to_lowercase().contains("unsafe")),
            "missing unsafe diagnostic: {messages:?}"
        );
    }
}

#[test]
fn strict_refuses_known_wrong_kind_formal_and_string() {
    for source in [
        src("strict", "(x : bool) -> (Int 0 128)", "x"),
        src("strict", "-> (Int 0 128)", "\"x\""),
    ] {
        let (ok, messages) = run(&source, TypedMode::Strict);
        assert!(!ok);
        assert_return_error(&messages);
    }
}
