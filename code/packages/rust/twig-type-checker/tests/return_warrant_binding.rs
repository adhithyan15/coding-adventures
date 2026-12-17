//! Finite Warrant-to-checker binding for TW06b. Each policy input is paired
//! with an independently parsed Twig source and its real checker record.
use std::collections::HashMap;

use coding_adventures_warrant_grammar::{
    codegen::{CodegenLimits, EvalValue, Evaluator},
    layout::{capture_layout, LayoutLimits},
    parser::{parse_document, Declaration, ParserLimits, WarrantFile},
    source::{SourceDocument, SourceLimits},
};
use twig_parser::{parse, TypedMode};
use twig_type_checker::check_program;

const POLICY: &str = include_str!("../../../../specs/twig-return-admission.warrant");

#[derive(Clone, Copy, Debug)]
struct Case {
    mode: &'static str,
    optout: bool,
    kind: &'static str,
    safe: bool,
    unsafe_value: bool,
}

fn source(case: Case) -> String {
    let (annotation, body) = match case.kind {
        "range" => ("(Int -2 3)", if case.safe { "0" } else { "3" }),
        "member" => ("(Member int (-2 0 2))", if case.safe { "0" } else { "1" }),
        "unknown" => ("(Int -2 3)", "x"),
        "mismatch" => ("int", "#t"),
        _ => ("int", if case.safe { "2" } else { "99" }),
    };
    let annotation = if case.optout { "any" } else { annotation };
    let params = if case.kind == "unknown" { "(x : int)" } else { "" };
    format!("(module m (typed {}))\n(define (f {} -> {}) {})\n", case.mode, params, annotation, body)
}

fn policy_file() -> WarrantFile<'static> {
    let source = SourceDocument::admit(POLICY.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&source, LayoutLimits::default()).unwrap();
    parse_document(&layout, &source, ParserLimits::default()).unwrap()
}

fn eval(file: &WarrantFile<'_>, name: &str, values: &[(&str, bool)]) -> bool {
    let model = file.declarations.iter().find_map(|d| match d {
        Declaration::Model(m) if m.name == name => Some(m),
        _ => None,
    }).expect("named policy model");
    let env: HashMap<_, _> = values.iter().map(|(k,v)| (*k, EvalValue::Bool(*v))).collect();
    Evaluator::new(file, CodegenLimits::default())
        .eval(model.body.as_ref().expect("model body"), &env).unwrap()
        .as_bool().expect("Bool result")
}

#[test]
fn finite_source_observations_bind_to_warrant_admission_and_diagnostics() {
    let policy = policy_file();
    let cases = [
        Case { mode:"strict", optout:false, kind:"range", safe:true, unsafe_value:false },
        Case { mode:"strict", optout:false, kind:"range", safe:false, unsafe_value:true },
        Case { mode:"strict", optout:false, kind:"unknown", safe:false, unsafe_value:false },
        Case { mode:"lenient", optout:false, kind:"range", safe:true, unsafe_value:false },
        Case { mode:"lenient", optout:false, kind:"range", safe:false, unsafe_value:true },
        Case { mode:"lenient", optout:false, kind:"unknown", safe:false, unsafe_value:false },
        Case { mode:"off", optout:false, kind:"range", safe:false, unsafe_value:true },
        Case { mode:"strict", optout:true, kind:"range", safe:false, unsafe_value:true },
        Case { mode:"strict", optout:false, kind:"member", safe:true, unsafe_value:false },
        Case { mode:"strict", optout:false, kind:"member", safe:false, unsafe_value:true },
        Case { mode:"lenient", optout:false, kind:"mismatch", safe:false, unsafe_value:true },
    ];
    for case in cases {
        let src = source(case);
        let program = parse(&src).expect("Twig source parses");
        let mode = match case.mode { "strict" => TypedMode::Strict, "lenient" => TypedMode::Lenient, _ => TypedMode::Off };
        let record = check_program(&program, Some(mode));
        let admitted = eval(&policy, "return_admitted", &[
            ("is_off", case.mode == "off"), ("is_opt_out", case.optout),
            ("is_strict", case.mode == "strict"), ("is_safe", case.safe),
        ]);
        let diagnostic = eval(&policy, "return_diagnostic", &[
            ("is_off", case.mode == "off"), ("is_opt_out", case.optout),
            ("is_strict", case.mode == "strict"), ("is_safe", case.safe),
            ("is_unsafe", case.unsafe_value),
        ]);
        assert_eq!(record.ok, admitted, "admission: {case:?}");
        let has_return_diagnostic = record.errors.iter().any(|e| e.message.to_lowercase().contains("return"));
        assert_eq!(has_return_diagnostic, diagnostic, "diagnostic: {case:?}");

        // Negative controls reuse exactly the same checker record and flags.
        let wrong_strict = case.mode == "strict";
        let wrong_flag = eval(&policy, "return_admitted", &[
            ("is_off", wrong_strict), ("is_opt_out", case.optout),
            ("is_strict", case.mode == "off"), ("is_safe", case.safe),
        ]);
        let constant_true = true;
        if !record.ok { assert_ne!(wrong_flag, record.ok, "wrong-flag control should differ for rejected record"); }
        assert_ne!(constant_true, record.ok, "constant-true control should differ for rejected record");
    }
}
