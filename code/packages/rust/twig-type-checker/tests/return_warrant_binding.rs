//! TW06b: bind two checked Warrant policy models to actual checker observations.
//!
//! The host oracle classifies a finite source fragment before the checker runs.
//! Model inputs never come from the checker's answer. Evaluator agreement here
//! is neither implementation generation nor a proof for arbitrary Twig source.
use std::collections::HashMap;

use coding_adventures_warrant_grammar::{
    checker::check_warrant,
    codegen::{CodegenLimits, EvalValue, Evaluator},
    layout::{capture_layout, LayoutLimits},
    parser::{parse_document, Declaration, ParserLimits, WarrantFile},
    source::{SourceDocument, SourceLimits},
};
use twig_parser::{parse, Expr, Form, TypeAnnotation, TypeExpr, TypedMode};
use twig_type_checker::check_program;

const POLICY: &str = include_str!("../../../../specs/twig-return-admission.warrant");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Safe,
    Unsafe,
    Unknown,
}

/// There are 18 admitted encodings: three modes, two opt-out states, and
/// three mutually exclusive outcomes. Invalid encodings never reach Warrant.
#[derive(Clone, Copy, Debug)]
struct Flags {
    off: bool,
    optout: bool,
    strict: bool,
    safe: bool,
    unsafe_value: bool,
}

impl Flags {
    fn admit([off, optout, strict, safe, unsafe_value]: [bool; 5]) -> Option<Self> {
        if (off && strict) || (safe && unsafe_value) {
            return None;
        }
        Some(Self {
            off,
            optout,
            strict,
            safe,
            unsafe_value,
        })
    }

    fn for_case(mode: &TypedMode, optout: bool, outcome: Outcome) -> Self {
        Self::admit([
            *mode == TypedMode::Off,
            optout,
            *mode == TypedMode::Strict,
            outcome == Outcome::Safe,
            outcome == Outcome::Unsafe,
        ])
        .expect("mode and outcome enums have valid encodings")
    }
}

fn with_policy(source_text: &str, check: impl FnOnce(&WarrantFile<'_>)) {
    let source = SourceDocument::admit(source_text.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&source, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &source, ParserLimits::default()).unwrap();
    check_warrant(&file).expect("the actual policy source must type-check before evaluation");
    assert_eq!(file.declarations.len(), 2, "exactly two policy models");
    check(&file);
}

fn decision(file: &WarrantFile<'_>, name: &str, flags: Flags) -> bool {
    let model = file
        .declarations
        .iter()
        .find_map(|declaration| match declaration {
            Declaration::Model(model) if model.name == name => Some(model),
            _ => None,
        })
        .expect("named policy model");
    let mut environment: HashMap<_, _> = [
        ("is_off", EvalValue::Bool(flags.off)),
        ("is_opt_out", EvalValue::Bool(flags.optout)),
        ("is_strict", EvalValue::Bool(flags.strict)),
        ("is_safe", EvalValue::Bool(flags.safe)),
        ("is_unsafe", EvalValue::Bool(flags.unsafe_value)),
    ]
    .into_iter()
    .collect();
    // Admission takes four flags, diagnostics five. Refuse accidental model
    // interface drift rather than zip/truncate away a missing argument.
    environment.retain(|name, _| model.params.iter().any(|parameter| parameter.name == *name));
    assert_eq!(environment.len(), model.params.len());
    Evaluator::new(file, CodegenLimits::default())
        .eval(model.body.as_ref().expect("model body"), &environment)
        .unwrap()
        .as_bool()
        .expect("Boolean policy result")
}

#[derive(Debug)]
struct Observation {
    ok: bool,
    diagnostic: bool,
}

/// Check the actual parsed annotation as well as the resulting decision. A
/// parser refusal or an unrelated type error cannot count as a return refusal.
fn observe(
    signature: &str,
    body: &str,
    mode: &TypedMode,
    annotation: &TypeAnnotation,
) -> Observation {
    let mode_name = match mode {
        TypedMode::Off => "off",
        TypedMode::Lenient => "lenient",
        TypedMode::Strict => "strict",
    };
    let source = format!("(module m (typed {mode_name}))\n(define (f {signature}) {body})\n");
    let program = parse(&source).expect("admitted finite source must parse");
    let Form::Define(definition) = &program.forms[0] else {
        panic!("function definition")
    };
    let Expr::Lambda(lambda) = &definition.expr else {
        panic!("function lambda")
    };
    assert_eq!(
        lambda.return_annotation.as_ref(),
        Some(annotation),
        "{source}"
    );
    let record = check_program(&program, Some(mode.clone()));
    assert!(
        record
            .errors
            .iter()
            .all(|error| error.message.starts_with("return obligation")),
        "unrelated diagnostic for {source}: {:?}",
        record.errors
    );
    Observation {
        ok: record.ok,
        diagnostic: !record.errors.is_empty(),
    }
}

fn bind(
    file: &WarrantFile<'_>,
    signature: &str,
    body: &str,
    annotation: TypeAnnotation,
    outcome: Outcome,
    optout: bool,
) {
    for mode in [TypedMode::Off, TypedMode::Lenient, TypedMode::Strict] {
        let flags = Flags::for_case(&mode, optout, outcome);
        let record = observe(signature, body, &mode, &annotation);
        assert_eq!(
            record.ok,
            decision(file, "return_admitted", flags),
            "admission: {signature} / {body} / {mode:?} / {outcome:?}"
        );
        assert_eq!(
            record.diagnostic,
            decision(file, "return_diagnostic", flags),
            "diagnostic: {signature} / {body} / {mode:?} / {outcome:?}"
        );
    }
}

#[test]
fn all_policy_encodings_are_admitted_or_explicitly_rejected() {
    with_policy(POLICY, |file| {
        let mut admitted = 0;
        let mut refused = 0;
        for bits in 0..32 {
            let input = std::array::from_fn(|bit| bits & (1 << bit) != 0);
            let Some(flags) = Flags::admit(input) else {
                refused += 1;
                continue;
            };
            admitted += 1;
            // Independent policy truth table, not values read from Warrant.
            let expected = match (
                flags.off,
                flags.optout,
                flags.strict,
                flags.safe,
                flags.unsafe_value,
            ) {
                (true, _, _, _, _) | (_, true, _, _, _) => (true, false),
                (_, _, true, true, _) => (true, false),
                (_, _, true, false, _) => (false, true),
                (_, _, false, _, true) => (true, true),
                _ => (true, false),
            };
            assert_eq!(decision(file, "return_admitted", flags), expected.0);
            assert_eq!(decision(file, "return_diagnostic", flags), expected.1);
        }
        assert_eq!((admitted, refused), (18, 14));
    });
}

#[test]
fn finite_literals_and_formal_ranges_bind_to_actual_checker_records() {
    with_policy(POLICY, |file| {
        let mut sources = 0;
        for n in -3..=3 {
            let body = n.to_string();
            let outcome = if (-2..2).contains(&n) {
                Outcome::Safe
            } else {
                Outcome::Unsafe
            };
            bind(
                file,
                "-> (Int -2 2)",
                &body,
                TypeAnnotation::RangeInt { lo: -2, hi: 2 },
                outcome,
                false,
            );
            let outcome = if [-2, 0, 2].contains(&n) {
                Outcome::Safe
            } else {
                Outcome::Unsafe
            };
            bind(
                file,
                "-> (Member int (-2 0 2))",
                &body,
                TypeAnnotation::MembershipInt {
                    values: vec![-2, 0, 2],
                },
                outcome,
                false,
            );
            sources += 2;
        }
        for lo in -3..=2 {
            for hi in lo + 1..=3 {
                // Enumerate every admitted parameter value in this finite
                // nonempty interval, independently of checker containment code.
                let outcome = if (lo..hi).all(|n| (-2..2).contains(&n)) {
                    Outcome::Safe
                } else {
                    Outcome::Unsafe
                };
                bind(
                    file,
                    &format!("(x : (Int {lo} {hi})) -> (Int -2 2)"),
                    "x",
                    TypeAnnotation::RangeInt { lo: -2, hi: 2 },
                    outcome,
                    false,
                );
                sources += 1;
            }
        }
        assert_eq!(sources, 35); // 14 literal sources + 21 parameter intervals.
    });
}

#[test]
fn opaque_unknown_optout_and_known_kind_cases_bind_in_every_mode() {
    with_policy(POLICY, |file| {
        bind(
            file,
            "(x : int) -> (Int -2 2)",
            "x",
            TypeAnnotation::RangeInt { lo: -2, hi: 2 },
            Outcome::Unknown,
            false,
        );
        bind(
            file,
            "-> Any",
            "0",
            TypeAnnotation::Opaque(TypeExpr::Name("Any".into())),
            Outcome::Unknown,
            false,
        );
        bind(
            file,
            "-> any",
            "3",
            TypeAnnotation::Any,
            Outcome::Unsafe,
            true,
        );
        bind(
            file,
            "-> int",
            "#t",
            TypeAnnotation::UnrefinedInt,
            Outcome::Unsafe,
            false,
        );
        bind(
            file,
            "-> (Int -2 2)",
            "\"text\"",
            TypeAnnotation::RangeInt { lo: -2, hi: 2 },
            Outcome::Unsafe,
            false,
        );
        bind(
            file,
            "(x : bool) -> (Member int (-2 0 2))",
            "x",
            TypeAnnotation::MembershipInt {
                values: vec![-2, 0, 2],
            },
            Outcome::Unsafe,
            false,
        );
        bind(
            file,
            "(x : (Member int (-2 2))) -> (Member int (-2 0 2))",
            "x",
            TypeAnnotation::MembershipInt {
                values: vec![-2, 0, 2],
            },
            Outcome::Safe,
            false,
        );
    });
}

#[test]
fn wrong_flags_and_constant_true_model_are_refuted_by_the_same_observation() {
    let record = observe(
        "-> (Int -2 2)",
        "2",
        &TypedMode::Strict,
        &TypeAnnotation::RangeInt { lo: -2, hi: 2 },
    );
    assert!(
        !record.ok && record.diagnostic,
        "nonvacuous refused observation"
    );
    with_policy(POLICY, |file| {
        let correct = Flags::for_case(&TypedMode::Strict, false, Outcome::Unsafe);
        assert_eq!(decision(file, "return_admitted", correct), record.ok);
        let wrong = Flags::for_case(&TypedMode::Strict, false, Outcome::Safe);
        assert_ne!(decision(file, "return_admitted", wrong), record.ok);
    });
    let expression = "is_off or is_opt_out or not is_strict or is_safe";
    assert_eq!(POLICY.matches(expression).count(), 1);
    let mutant = POLICY.replace(expression, "true");
    with_policy(&mutant, |file| {
        assert_ne!(
            decision(
                file,
                "return_admitted",
                Flags::for_case(&TypedMode::Strict, false, Outcome::Unsafe)
            ),
            record.ok
        );
    });
}
