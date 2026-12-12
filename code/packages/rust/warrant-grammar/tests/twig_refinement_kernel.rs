//! TW06's executable contract is a logical obligation, not an extractor.
//! The oracle counts guard successes, independently of the Warrant AST.
//! No call to Twig's production checker is implied by these tests.

use std::collections::HashMap;

use coding_adventures_warrant_grammar::{
    checker::check_warrant,
    codegen::{CodegenLimits, EvalValue, Evaluator},
    layout::{capture_layout, LayoutLimits},
    parser::{parse_document, Declaration, ParserLimits, WarrantFile},
    source::{SourceDocument, SourceLimits},
};

const SOURCE: &str = include_str!("../../../../specs/twig-refinement-branch-consequence.warrant");

fn with_contract(check: impl FnOnce(&WarrantFile<'_>)) {
    let source = SourceDocument::admit(SOURCE.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&source, LayoutLimits::default()).unwrap();
    let file = parse_document(&layout, &source, ParserLimits::default()).unwrap();
    check_warrant(&file).expect("the actual Twig Warrant seed must type-check");
    check(&file);
}

fn consequence(file: &WarrantFile<'_>, left: bool, right: bool, fact: bool) -> bool {
    let [Declaration::Model(model)] = file.declarations.as_slice() else {
        panic!("the bounded emitter contract requires one model");
    };
    let values = [left, right, fact];
    let environment: HashMap<_, _> = model
        .params
        .iter()
        .zip(values)
        .map(|(parameter, value)| (parameter.name, EvalValue::Bool(value)))
        .collect();
    Evaluator::new(file, CodegenLimits::default())
        .eval(model.body.as_ref().expect("model body"), &environment)
        .unwrap()
        .as_bool()
        .expect("Boolean contract result")
}

#[test]
fn every_boolean_environment_matches_the_independent_obligation() {
    with_contract(|file| {
        let mut visited = 0;
        for left in [false, true] {
            for right in [false, true] {
                for fact in [false, true] {
                    let successful_guards = u8::from(left) + u8::from(right);
                    let expected = successful_guards == 2 || fact;
                    assert_eq!(consequence(file, left, right, fact), expected);
                    visited += 1;
                }
            }
        }
        assert_eq!(visited, 8);
    });
}

#[test]
fn the_false_arm_does_not_justify_each_individual_complement() {
    with_contract(|file| {
        let mut refutations = 0;
        for x in [-2, -1, 0, 1, 2] {
            for y in [-2, -1, 0, 1, 2] {
                let guard_takes_false_arm = x >= 1 || y >= 1;
                let expected = !guard_takes_false_arm || x >= 1;
                let actual = consequence(file, x < 1, y < 1, x >= 1);
                assert_eq!(actual, expected, "x={x}, y={y}");
                refutations += usize::from(!actual);
            }
        }
        assert_eq!(refutations, 6);
        assert!(!consequence(file, true, false, false));
    });
}
