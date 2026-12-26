//! `LoweredProgram::gate_formula_sources`: what a verifier audits for formulas
//! applied on a predicate gate's right-hand side.

use adj_lang::{lower, parse};

/// The same formula on many gates is one source to audit, not one per gate.
#[test]
fn a_formula_used_by_two_gates_is_listed_once() {
    let program = parse(
        "formulabook demo {\n    formula same(a) = a * 1 source \"t\"\n    formula twice(a) = a * 2 source \"s\"\n}\n\
         prior 0.1 for flu\nobserve temp(104)\nobserve base(2)\n\
         contributes 9 from same(temp) > twice(base) to flu\n\
         contributes 3 from same(temp) >= twice(base) to flu\n? flu\n",
    )
    .expect("parse");
    let lowered = lower(&program).expect("lower");
    assert_eq!(lowered.gate_formula_sources.len(), 1);
}
