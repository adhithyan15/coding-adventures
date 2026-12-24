//! Finite, parsed-source binding of Twig guard facts to the existing TW06
//! Warrant Boolean kernel. This is fixture evidence, not a general proof.

use std::collections::HashMap;

use coding_adventures_warrant_grammar::{
    checker::check_warrant,
    codegen::{CodegenLimits, EvalValue, Evaluator},
    layout::{capture_layout, LayoutLimits},
    parser::{parse_document, Declaration, ModelDecl, ParserLimits, WarrantFile},
    source::{SourceDocument, SourceLimits},
};
use lang_refined_types::Predicate;
use twig_parser::{parse, Apply, Expr, Form, TypeAnnotation, TypedMode};
use twig_type_checker::narrowing::{
    extract_false_branch_facts_where, extract_narrowing_facts_where,
};
use twig_type_checker::{check_program, TypeEnv};

const WARRANT: &str = include_str!("../../../../specs/twig-refinement-branch-consequence.warrant");

const OPERATORS: [&str; 5] = ["<", "<=", ">", ">=", "="];
const VALUES: [i64; 7] = [-3, -2, -1, 0, 1, 2, 3];
const CONSTANTS: [i64; 5] = [-2, -1, 0, 1, 2];

#[derive(Clone, Debug)]
enum GuardCase {
    Atomic {
        op: &'static str,
        variable: &'static str,
        constant: i64,
        not_depth: usize,
    },
    MixedAnd {
        x_constant: i64,
        y_constant: i64,
        not_depth: usize,
    },
    RepeatedAnd {
        constant: i64,
        not_depth: usize,
    },
    Boolean(bool),
}

impl GuardCase {
    fn source(&self) -> String {
        let base = match self {
            Self::Atomic {
                op,
                variable,
                constant,
                ..
            } => {
                format!("({op} {variable} {constant})")
            }
            Self::MixedAnd {
                x_constant,
                y_constant,
                ..
            } => format!("(and (< x {x_constant}) (< y {y_constant}))"),
            Self::RepeatedAnd { constant, .. } => {
                format!("(and (>= x {constant}) (< x {}))", constant + 1)
            }
            Self::Boolean(value) => if *value { "#t" } else { "#f" }.to_owned(),
        };
        let depth = match self {
            Self::Atomic { not_depth, .. }
            | Self::MixedAnd { not_depth, .. }
            | Self::RepeatedAnd { not_depth, .. } => *not_depth,
            Self::Boolean(_) => 0,
        };
        (0..depth).fold(base, |inner, _| format!("(not {inner})"))
    }

    fn base_holds(&self, x: i64, y: i64) -> bool {
        match self {
            Self::Atomic {
                op,
                variable,
                constant,
                ..
            } => {
                let value = match *variable {
                    "x" => x,
                    "y" => y,
                    other => panic!("unknown fixture variable {other}"),
                };
                match *op {
                    "<" => value < *constant,
                    "<=" => value <= *constant,
                    ">" => value > *constant,
                    ">=" => value >= *constant,
                    "=" => value == *constant,
                    _ => panic!("fixture operator not in admitted set: {op}"),
                }
            }
            Self::MixedAnd {
                x_constant,
                y_constant,
                ..
            } => x < *x_constant && y < *y_constant,
            Self::RepeatedAnd { constant, .. } => x >= *constant && x < *constant + 1,
            Self::Boolean(value) => *value,
        }
    }

    fn holds(&self, x: i64, y: i64) -> bool {
        let (base, depth) = match self {
            Self::Atomic { not_depth, .. }
            | Self::MixedAnd { not_depth, .. }
            | Self::RepeatedAnd { not_depth, .. } => (self.base_holds(x, y), *not_depth),
            Self::Boolean(_) => (self.base_holds(x, y), 0),
        };
        if depth % 2 == 0 {
            base
        } else {
            !base
        }
    }
}

fn corpus() -> Vec<GuardCase> {
    let mut cases = Vec::with_capacity(242);
    for op in OPERATORS {
        for variable in ["x", "y"] {
            for constant in CONSTANTS {
                for not_depth in 0..=2 {
                    cases.push(GuardCase::Atomic {
                        op,
                        variable,
                        constant,
                        not_depth,
                    });
                }
            }
        }
    }
    for x_constant in CONSTANTS {
        for y_constant in CONSTANTS {
            for not_depth in 0..=2 {
                cases.push(GuardCase::MixedAnd {
                    x_constant,
                    y_constant,
                    not_depth,
                });
            }
        }
    }
    for constant in CONSTANTS {
        for not_depth in 0..=2 {
            cases.push(GuardCase::RepeatedAnd {
                constant,
                not_depth,
            });
        }
    }
    cases.push(GuardCase::Boolean(false));
    cases.push(GuardCase::Boolean(true));
    assert_eq!(cases.len(), 242);
    cases
}

fn assert_comparison(expr: &Expr, op: &str, variable: &str, constant: i64) {
    let Expr::Apply(Apply { fn_expr, args, .. }) = expr else {
        panic!("expected comparison application, got {expr:?}");
    };
    assert!(matches!(fn_expr.as_ref(), Expr::VarRef(name) if name.name == op));
    assert_eq!(args.len(), 2);
    assert!(matches!(&args[0], Expr::VarRef(name) if name.name == variable));
    assert!(matches!(&args[1], Expr::IntLit(value) if value.value == constant));
}

fn assert_case_ast(case: &GuardCase, expr: &Expr) {
    let depth = match case {
        GuardCase::Atomic { not_depth, .. }
        | GuardCase::MixedAnd { not_depth, .. }
        | GuardCase::RepeatedAnd { not_depth, .. } => *not_depth,
        GuardCase::Boolean(_) => 0,
    };
    let mut cursor = expr;
    for _ in 0..depth {
        let Expr::Apply(Apply { fn_expr, args, .. }) = cursor else {
            panic!("expected not application, got {cursor:?}");
        };
        assert!(matches!(fn_expr.as_ref(), Expr::VarRef(name) if name.name == "not"));
        assert_eq!(args.len(), 1);
        cursor = &args[0];
    }
    match case {
        GuardCase::Atomic {
            op,
            variable,
            constant,
            ..
        } => {
            assert_comparison(cursor, op, variable, *constant);
        }
        GuardCase::MixedAnd {
            x_constant,
            y_constant,
            ..
        } => {
            let Expr::Apply(Apply { fn_expr, args, .. }) = cursor else {
                panic!("expected and application, got {cursor:?}");
            };
            assert!(matches!(fn_expr.as_ref(), Expr::VarRef(name) if name.name == "and"));
            assert_eq!(args.len(), 2);
            assert_comparison(&args[0], "<", "x", *x_constant);
            assert_comparison(&args[1], "<", "y", *y_constant);
        }
        GuardCase::RepeatedAnd { constant, .. } => {
            let Expr::Apply(Apply { fn_expr, args, .. }) = cursor else {
                panic!("expected and application, got {cursor:?}");
            };
            assert!(matches!(fn_expr.as_ref(), Expr::VarRef(name) if name.name == "and"));
            assert_eq!(args.len(), 2);
            assert_comparison(&args[0], ">=", "x", *constant);
            assert_comparison(&args[1], "<", "x", constant + 1);
        }
        GuardCase::Boolean(value) => {
            assert!(matches!(cursor, Expr::BoolLit(lit) if lit.value == *value));
        }
    }
}

fn parsed_fixture(case: &GuardCase) -> (String, twig_parser::Program, Expr) {
    let guard = case.source();
    let source = format!(
        "(module m (typed strict))\n(define (fixture (x : (Int -3 4)) (y : (Int -3 4))) (if {guard} 0 1))\n"
    );
    let program = parse(&source).expect("generated complete fixture parses");
    assert_eq!(program.forms.len(), 1, "{source}");
    let module = program.module_info.as_ref().expect("strict module header");
    assert_eq!(module.name, "m");
    assert_eq!(module.typed_mode, Some(TypedMode::Strict));
    assert!(module.imports.is_empty() && module.exports.is_empty());
    let Form::Define(definition) = &program.forms[0] else {
        panic!("fixture form is a function definition: {source}");
    };
    assert_eq!(definition.name, "fixture");
    let Expr::Lambda(lambda) = &definition.expr else {
        panic!("fixture define lowers to lambda");
    };
    assert_eq!(lambda.params, ["x", "y"]);
    let expected_range = Some(TypeAnnotation::RangeInt { lo: -3, hi: 4 });
    assert_eq!(
        lambda.param_annotations,
        [expected_range.clone(), expected_range]
    );
    assert_eq!(lambda.return_annotation, None);
    assert_eq!(lambda.body.len(), 1);
    let Expr::If(if_expr) = &lambda.body[0] else {
        panic!("fixture body is the expected if");
    };
    assert!(matches!(if_expr.then_branch.as_ref(), Expr::IntLit(value) if value.value == 0));
    assert!(matches!(if_expr.else_branch.as_ref(), Expr::IntLit(value) if value.value == 1));
    assert_case_ast(case, &if_expr.cond);
    let guard = *if_expr.cond.clone();
    (source, program, guard)
}

fn with_warrant_text(text: &str, check: impl FnOnce(&WarrantFile<'_>)) {
    let source = SourceDocument::admit(text.as_bytes(), SourceLimits::default())
        .expect("unchanged Twig consequence Warrant source admits");
    let layout = capture_layout(&source, LayoutLimits::default()).expect("Warrant layout");
    let file = parse_document(&layout, &source, ParserLimits::default()).expect("Warrant parse");
    check_warrant(&file).expect("unchanged Warrant kernel checks");
    check(&file);
}

fn with_warrant(check: impl FnOnce(&WarrantFile<'_>)) {
    with_warrant_text(WARRANT, check);
}

fn checked_model<'a>(file: &'a WarrantFile<'a>) -> &'a ModelDecl<'a> {
    let [Declaration::Model(model)] = file.declarations.as_slice() else {
        panic!("exactly the existing consequence model is present");
    };
    assert_eq!(model.name, "false_branch_fact_holds");
    assert_eq!(
        model
            .params
            .iter()
            .map(|parameter| parameter.name)
            .collect::<Vec<_>>(),
        ["left_guard", "right_guard", "proposed_fact"]
    );
    assert_eq!(
        model.params.len(),
        3,
        "do not zip/truncate a drifted model interface"
    );
    model
}

fn evaluate<'a>(evaluator: &mut Evaluator<'a>, model: &ModelDecl<'a>, values: [bool; 3]) -> bool {
    let env: HashMap<_, _> = model
        .params
        .iter()
        .zip(values)
        .map(|(parameter, value)| (parameter.name, EvalValue::Bool(value)))
        .collect();
    let value = evaluator
        .eval(model.body.as_ref().expect("kernel model body"), &env)
        .expect("kernel Warrant evaluates Boolean inputs");
    value.as_bool().expect("kernel result is Bool")
}

fn predicate_holds(predicate: &Predicate, value: i64) -> bool {
    match predicate {
        Predicate::Range {
            lo,
            hi,
            inclusive_hi,
        } => {
            lo.is_none_or(|bound| i128::from(value) >= bound)
                && hi.is_none_or(|bound| {
                    if *inclusive_hi {
                        i128::from(value) <= bound
                    } else {
                        i128::from(value) < bound
                    }
                })
        }
        Predicate::And(children) => children.iter().all(|child| predicate_holds(child, value)),
        other => panic!("unhandled emitted predicate must fail closed: {other:?}"),
    }
}

#[test]
fn parsed_guard_facts_obey_finite_warrant_consequences() {
    with_warrant(|warrant| {
        let model = checked_model(warrant);
        let mut evaluator = Evaluator::new(warrant, CodegenLimits::default());
        let mut fact_records = [0usize; 2];
        let mut evaluations = 0usize;
        let mut taken_evaluations = 0usize;
        let mut fixtures = 0usize;
        let mut environments = 0usize;
        let mut branch_observations = 0usize;
        let mut empty_fact_sets = 0usize;

        for case in corpus() {
            fixtures += 1;
            let (source, program, guard) = parsed_fixture(&case);
            let checked = check_program(&program, Some(TypedMode::Strict));
            assert!(
                checked.ok && checked.errors.is_empty(),
                "full finite source must check: {source}: {:?}",
                checked.errors
            );

            // The fixture grammar has no rebinding or imports; these source cases
            // explicitly assume the ordinary comparison and not builtins.
            for name in ["<", "<=", ">", ">=", "=", "not"] {
                assert!(checked.typed_ast.env.resolves_to_builtin(name));
            }
            let is_builtin = |name: &str| checked.typed_ast.env.resolves_to_builtin(name);
            let branches = [
                extract_narrowing_facts_where(&guard, &is_builtin),
                extract_false_branch_facts_where(&guard, &is_builtin),
            ];
            empty_fact_sets += branches.iter().filter(|facts| facts.is_empty()).count();
            fact_records[0] += branches[0].len();
            fact_records[1] += branches[1].len();
            for x in VALUES {
                for y in VALUES {
                    environments += 1;
                    let oracle_guard = case.holds(x, y);
                    for (branch_index, facts) in branches.iter().enumerate() {
                        branch_observations += 1;
                        let branch_is_true = branch_index == 0;
                        let branch_taken = oracle_guard == branch_is_true;
                        for (fact_index, (variable, predicate)) in facts.iter().enumerate() {
                            let variable_value = match variable.as_str() {
                                "x" => x,
                                "y" => y,
                                other => panic!("unexpected emitted variable {other}"),
                            };
                            let fact_holds = predicate_holds(predicate, variable_value);
                            let actual =
                                evaluate(&mut evaluator, model, [!branch_taken, true, fact_holds]);
                            assert_eq!(actual, !branch_taken || fact_holds,
                            "Warrant consequence fixture={} branch={} fact={} variable={} x={} y={} pred={:?}",
                            case.source(), branch_index, fact_index, variable, x, y, predicate);
                            assert!(actual,
                            "unsound emitted fact fixture={} branch={} fact={} variable={} x={} y={} pred={:?}",
                            case.source(), branch_index, fact_index, variable, x, y, predicate);
                            evaluations += 1;
                            taken_evaluations += usize::from(branch_taken);
                        }
                    }
                }
            }
        }
        assert_eq!(fixtures, 242);
        assert_eq!(environments, 11_858);
        assert_eq!(branch_observations, 23_716);
        assert_eq!(empty_fact_sets, 124);
        assert_eq!(fact_records, [250, 185]);
        assert_eq!(evaluations, 21_315);
        assert_eq!(taken_evaluations, 7_545);
    });
}

#[test]
fn actual_warrant_kernel_truth_table_and_bad_false_and_control() {
    with_warrant(|warrant| {
        let model = checked_model(warrant);
        let mut evaluator = Evaluator::new(warrant, CodegenLimits::default());
        let mut visited = 0usize;
        let mut passing = 0usize;
        for left in [false, true] {
            for right in [false, true] {
                for proposed_fact in [false, true] {
                    let successful_guards = u8::from(left) + u8::from(right);
                    let expected = successful_guards == 2 || proposed_fact;
                    assert_eq!(
                        evaluate(&mut evaluator, model, [left, right, proposed_fact]),
                        expected
                    );
                    visited += 1;
                    passing += usize::from(expected);
                }
            }
        }
        assert_eq!((visited, passing), (8, 5));

        // Hold one independently false consequence observation fixed across
        // model and binding controls. The guard is tied to actual parsed source.
        let case = GuardCase::MixedAnd {
            x_constant: 0,
            y_constant: 0,
            not_depth: 0,
        };
        let (_, program, guard) = parsed_fixture(&case);
        assert_case_ast(&case, &guard);
        assert!(check_program(&program, Some(TypedMode::Strict)).ok);
        let (x, y) = (-3, 3);
        let (left, right, proposed_fact) = (x < 0, y < 0, x >= 0);
        let branch_taken = !case.holds(x, y);
        let expected = !branch_taken || proposed_fact;
        assert!(branch_taken && !expected);
        assert_eq!(
            evaluate(&mut evaluator, model, [left, right, proposed_fact]),
            expected
        );
        assert_eq!(
            evaluate(&mut evaluator, model, [!branch_taken, true, proposed_fact]),
            expected
        );
        assert_ne!(
            evaluate(&mut evaluator, model, [true, true, proposed_fact]),
            expected,
            "a wrong branch-input flag disagrees with the same false obligation"
        );

        let expression = "(left_guard and right_guard) or proposed_fact";
        assert_eq!(WARRANT.matches(expression).count(), 1);
        let constant_true_source = WARRANT.replace(expression, "true");
        with_warrant_text(&constant_true_source, |mutant_file| {
            let mutant_model = checked_model(mutant_file);
            let mut mutant_evaluator = Evaluator::new(mutant_file, CodegenLimits::default());
            assert_ne!(
                evaluate(
                    &mut mutant_evaluator,
                    mutant_model,
                    [!branch_taken, true, proposed_fact]
                ),
                expected,
                "the checked constant-true model disagrees with the fixed false obligation"
            );
        });
    });
}

#[derive(Debug)]
struct CheckerObservation {
    ok: bool,
    errors: Vec<String>,
    guard: Expr,
    env: TypeEnv,
}

fn observe_checker(source: &str) -> CheckerObservation {
    let program = parse(source).expect("complete checker control must parse");
    assert_eq!(
        program.module_info.as_ref().unwrap().typed_mode,
        Some(TypedMode::Strict)
    );
    let definition = program
        .forms
        .iter()
        .find_map(|form| match form {
            Form::Define(definition) if definition.name == "f" => Some(definition),
            _ => None,
        })
        .expect("the fixture's actual function f");
    let Expr::Lambda(lambda) = &definition.expr else {
        panic!("function lambda")
    };
    assert_eq!(lambda.params, ["x", "y"]);
    assert_eq!(
        lambda.param_annotations,
        [
            Some(TypeAnnotation::RangeInt { lo: -3, hi: 4 }),
            Some(TypeAnnotation::RangeInt { lo: -3, hi: 4 }),
        ]
    );
    assert_eq!(lambda.body.len(), 1);
    let Expr::If(branch) = &lambda.body[0] else {
        panic!("single if body")
    };
    let guard = *branch.cond.clone();
    let checked = check_program(&program, Some(TypedMode::Strict));
    CheckerObservation {
        ok: checked.ok,
        errors: checked
            .errors
            .into_iter()
            .map(|error| error.message)
            .collect(),
        guard,
        env: checked.typed_ast.env,
    }
}

fn assert_refinement_refusal(observation: &CheckerObservation, source: &str) {
    assert!(
        !observation.ok && !observation.errors.is_empty(),
        "bad refined call must be refused: {source}: {observation:?}"
    );
    assert!(
        observation
            .errors
            .iter()
            .all(|message| message.contains("refinement") && message.contains("sink")),
        "unrelated errors are not refinement evidence: {source}: {:?}",
        observation.errors
    );
}

#[test]
fn full_checker_source_controls_accept_only_justified_sinks() {
    let header = "(module m (typed strict))\n";
    let sink = "(define (sink (v : (Int 0 4))) v)\n";
    let signature = "(define (f (x : (Int -3 4)) (y : (Int -3 4)))";
    let prefix = format!("{header}{sink}");
    let safe_bodies = [
        "(if (>= x 0) (sink x) 0)",
        "(if (< x 0) 0 (sink x))",
        "(if (not (< x 0)) (sink x) 0)",
        "(if (not (not (>= x 0))) (sink x) 0)",
        "(if (and (>= x 0) (< y 2)) (sink x) 0)",
        "(if (not (and (>= x 0) (< y 2))) 0 (sink x))",
    ];
    for body in safe_bodies {
        let source = format!("{prefix}{signature} {body})");
        let record = observe_checker(&source);
        assert!(
            record.ok && record.errors.is_empty(),
            "valid refined call: {source}: {record:?}"
        );
    }
    for body in [
        "(if (and (< x 0) (< y 0)) 0 (sink x))",
        "(if (not (and (< x 0) (< y 0))) (sink x) 0)",
    ] {
        let source = format!("{prefix}{signature} {body})");
        assert_refinement_refusal(&observe_checker(&source), &source);
    }

    // These are explicit conservative observations, outside the admitted
    // pure builtin guard domain. Neither gains an exact Boolean source model.
    let shadowed = format!(
        "{header}(define (< (a : int) (b : int)) #f)\n{sink}{signature} (if (< x 0) 0 (sink x)))"
    );
    let shadowed_record = observe_checker(&shadowed);
    assert!(!shadowed_record.env.resolves_to_builtin("<"));
    let actual_shadow_binding = |name: &str| shadowed_record.env.resolves_to_builtin(name);
    assert!(
        extract_narrowing_facts_where(&shadowed_record.guard, &actual_shadow_binding).is_empty()
    );
    assert!(
        extract_false_branch_facts_where(&shadowed_record.guard, &actual_shadow_binding).is_empty()
    );
    assert_refinement_refusal(&shadowed_record, &shadowed);

    let opaque = format!("{prefix}(define (opaque (v : int)) #f)\n{signature} (if (and (< x 0) (opaque y)) 0 (sink x)))");
    let opaque_record = observe_checker(&opaque);
    assert!(opaque_record.env.resolves_to_builtin("<"));
    assert!(!opaque_record.env.resolves_to_builtin("opaque"));
    let ordinary_builtins = |name: &str| opaque_record.env.resolves_to_builtin(name);
    assert!(extract_narrowing_facts_where(&opaque_record.guard, &ordinary_builtins).is_empty());
    assert!(extract_false_branch_facts_where(&opaque_record.guard, &ordinary_builtins).is_empty());
    assert_refinement_refusal(&opaque_record, &opaque);
}
