//! LANG86 checks against parsed Twig programs, not synthetic checker nodes.
use twig_parser::{parse, TypedMode};
use twig_type_checker::{check_program, TypeErrorDiagnostic};

fn errors(source: &str, mode: TypedMode) -> Vec<TypeErrorDiagnostic> {
    let program = parse(source).expect("the Twig source should parse");
    check_program(&program, Some(mode)).errors
}

fn strict(source: &str) -> Vec<TypeErrorDiagnostic> {
    errors(source, TypedMode::Strict)
}

#[test]
fn known_incompatible_base_kinds_are_reported_in_both_directions() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (needs-int (x : int)) x)\n\
         (define (needs-bool (x : bool)) x)\n\
         (needs-int #f)\n\
         (needs-bool 7)\n",
    );

    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|d| d.message.contains("needs-int")
        && d.message.contains("Bool")
        && d.message.contains("Int")));
    assert!(found.iter().any(|d| d.message.contains("needs-bool")
        && d.message.contains("Int")
        && d.message.contains("Bool")));
}

#[test]
fn matching_plain_and_refined_integer_calls_remain_valid() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (needs-int (x : int)) x)\n\
         (define (needs-bool (x : bool)) x)\n\
         (define (small-int (x : (Int 0 10))) x)\n\
         (define (pass-refined (x : (Int 0 10))) (needs-int x))\n\
         (needs-int 7)\n\
         (needs-bool #t)\n\
         (small-int 7)\n\
         (pass-refined 7)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn refined_formals_keep_the_existing_single_diagnostic_path() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (small-int (x : (Int 0 10))) x)\n\
         (small-int #f)\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("small-int"), "{found:?}");
}

#[test]
fn opaque_refined_alias_still_checks_its_integer_base_kind() {
    let found = strict(
        "(module m (typed strict))\n\
         (type Small (Int 0 10))\n\
         (define (accept-small (x : Small)) x)\n\
         (accept-small #f)\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("accept-small"), "{found:?}");
}

#[test]
fn explicit_any_and_unannotated_formals_are_opt_outs() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (takes-any (x : Any)) x)\n\
         (define (takes-any-too x) x)\n\
         (define unknown (if #t 1 #f))\n\
         (takes-any #f)\n\
         (takes-any unknown)\n\
         (takes-any-too #f)\n\
         (takes-any-too unknown)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn function_formal_accepts_known_function_without_promising_higher_order_checks() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (takes-function (callback : fn)) callback)\n\
         (define (two-args (left : int) (right : int)) left)\n\
         (takes-function two-args)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn non_lambda_redefinition_clears_old_function_parameter_contract() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (f (x : int)) x)\n\
         (define f 1)\n\
         (f #f)\n",
    );
    assert!(
        found
            .iter()
            .all(|diagnostic| !diagnostic.message.contains("expects Int")),
        "a non-lambda replacement must not retain the old function contract: {found:?}"
    );
}

#[test]
fn typed_off_skips_direct_call_base_kind_checks() {
    let program = parse(
        "(module m (typed off))\n\
         (define (needs-int (x : int)) x)\n\
         (needs-int #f)\n",
    )
    .expect("the Twig source should parse");
    let result = check_program(&program, None);
    assert!(
        result.ok,
        "typed off should preserve the existing unchecked mode"
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn unknown_actual_to_plain_typed_formal_obeys_strict_boundary_policy() {
    let source = "(module m (typed strict))\n\
                  (define (takes-int (x : int)) x)\n\
                  (define unknown (if #t 1 #f))\n\
                  (takes-int unknown)\n";
    let found = strict(source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("unknown kind Any"), "{found:?}");

    let lenient = parse(&source.replace("typed strict", "typed lenient")).unwrap();
    let result = check_program(&lenient, None);
    assert!(result.ok, "lenient mode retains its existing ok contract");
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert!(result.errors[0].message.contains("unknown kind Any"));
}

#[test]
fn refined_unknown_uses_only_the_existing_refinement_mode_policy() {
    let source = "(module m (typed strict))\n\
                  (define (small-int (x : (Int 0 10))) x)\n\
                  (define unknown (if #t 1 #f))\n\
                  (small-int unknown)\n";
    let found = strict(source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("cannot be proven"), "{found:?}");

    let lenient = parse(&source.replace("typed strict", "typed lenient")).unwrap();
    let result = check_program(&lenient, None);
    assert!(result.ok);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn lexical_lambda_shadow_does_not_inherit_global_parameter_kinds() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (f (x : int)) x)\n\
         (let ((f (lambda (x) x))) (f #f))\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn final_same_named_function_definition_owns_the_parameter_contract() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (f (x : (Int 0 10))) x)\n\
         (define (f (x : bool)) x)\n\
         (f #t)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn generated_union_constructor_replacement_clears_old_call_contracts() {
    // Read-only review of 077ef5ac found that `fn` metadata survived a later
    // union constructor binding with the same name. The source-level
    // expectation is that the generated constructor owns `f` at this point.
    let found = strict(
        "(module m (typed strict))\n\
         (define (f (x : int)) x)\n\
         (union U (f (v : bool)))\n\
         (f #f)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn generated_record_accessor_replacement_clears_refinement_contracts() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (r-x (x : (Int 0 10))) x)\n\
         (record R (x : int))\n\
         (r-x #f)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn final_function_after_generated_constructor_gets_a_fresh_contract() {
    let found = strict(
        "(module m (typed strict))\n\
         (union U (f (v : bool)))\n\
         (define (f (x : int)) x)\n\
         (f #f)\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("f"), "{found:?}");
}

#[test]
fn generated_union_type_binding_clears_old_refinement_contracts() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (U (x : (Int 0 10))) x)\n\
         (union U (A) (B))\n\
         (union V (U (payload : bool)))\n\
         (U #f)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn arity_and_builtin_or_special_form_dispatch_are_unchanged() {
    let arity = strict(
        "(module m (typed strict))\n\
         (define (f (x : int)) x)\n\
         (f)\n",
    );
    assert_eq!(arity.len(), 1, "{arity:?}");
    assert!(arity[0].message.contains("arity"), "{arity:?}");

    let builtin_and_special = strict(
        "(module m (typed strict))\n\
         (define (not-a-builtin (x : int)) x)\n\
         (define (and (x : int)) x)\n\
         (not #f)\n\
         (and #f)\n",
    );
    assert!(builtin_and_special.is_empty(), "{builtin_and_special:?}");
}

#[test]
fn union_type_name_replacement_clears_refinement_metadata_without_constructor_rebind() {
    // This deliberately does not assert that calling a union type is valid.
    // It checks only that the old function's refinement contract no longer
    // emits a stale diagnostic after the union type-name write itself.
    let found = strict(
        "(module m (typed strict))\n\
         (define (U (x : (Int 0 10))) x)\n\
         (union U (A) (B))\n\
         (U #f)\n",
    );
    assert!(
        found
            .iter()
            .all(|d| !d.message.contains("refinement error")),
        "a union type-name binding must not reuse the old function contract: {found:?}"
    );
}

#[test]
fn generated_record_symbols_cannot_leak_contracts_into_later_union_constructors() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (Widget (x : int)) x)\n\
         (define (widget? (x : int)) x)\n\
         (define (widget-tag (x : int)) x)\n\
         (record Widget (tag : bool))\n\
         (union U (Widget (payload : bool)) (widget? (payload : bool)) (widget-tag (payload : bool)))\n\
         (Widget #f)\n\
         (widget? #f)\n\
         (widget-tag #f)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn generated_union_predicates_and_accessors_cannot_leak_contracts_into_later_constructors() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (Leaf? (x : int)) x)\n\
         (define (leaf-value (x : int)) x)\n\
         (union Node (Leaf (value : bool)))\n\
         (union V (Leaf? (payload : bool)) (leaf-value (payload : bool)))\n\
         (Leaf? #f)\n\
         (leaf-value #f)\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn lenient_mode_reports_mismatch_without_changing_its_ok_contract() {
    let program = parse(
        "(module m (typed lenient))\n\
         (define (f (x : int)) x)\n\
         (f #f)\n",
    )
    .unwrap();
    let result = check_program(&program, None);
    assert!(result.ok, "lenient mode keeps its existing ok contract");
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
}

#[test]
fn forward_self_and_mutual_calls_use_precollected_contracts() {
    let found = strict(
        "(module m (typed strict))\n\
         (define (calls-forward (x : int)) (future-bool 7))\n\
         (define (future-bool (x : bool)) x)\n\
         (define (calls-self (x : int)) (calls-self #f))\n\
         (define (calls-left (x : int)) (calls-right #f))\n\
         (define (calls-right (x : bool)) (calls-left #t))\n\
         (define (valid-forward (x : int)) (future-int 7))\n\
         (define (future-int (x : int)) x)\n",
    );

    assert_eq!(found.len(), 3, "{found:?}");
    for callee in ["future-bool", "calls-self", "calls-left"] {
        assert!(
            found
                .iter()
                .any(|diagnostic| diagnostic.message.contains(callee)),
            "expected a diagnostic for `{callee}`: {found:?}"
        );
    }
}
