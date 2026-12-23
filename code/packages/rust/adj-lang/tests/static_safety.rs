//! The static checks on rules (ADJ-RULE-SUBSTRATE, "Static checks on rules").

use adj_lang::compile;

fn rejected_with(src: &str, variant: &str) {
    let error = format!("{:?}", compile(src).err().expect("must be rejected"));
    assert!(error.contains(variant), "{error}");
}

#[test]
fn an_unbound_head_variable_is_rejected() {
    rejected_with("rule { head: h($X) when: a }\n", "UnsafeVariable");
}

#[test]
fn an_unbound_variable_under_not_is_rejected() {
    rejected_with("rule { head: h when: a, not b($X) }\n", "UnsafeVariable");
}

/// The engine proves the body left to right, so `$X` is still free when `not`
/// is tried.
#[test]
fn a_binder_after_the_negated_literal_is_too_late() {
    rejected_with(
        "rule { head: h($X) when: not b($X), c($X) }\n",
        "UnsafeVariable",
    );
}

#[test]
fn a_binder_before_the_negated_literal_is_safe() {
    compile("rule { head: h($X) when: c($X), not b($X) }\n").expect("safe rule");
}

#[test]
fn a_cycle_through_not_is_rejected() {
    rejected_with(
        "rule { head: p when: not q }\nrule { head: q when: not p }\n",
        "NegationCycle",
    );
}

#[test]
fn a_self_negation_is_rejected() {
    rejected_with("rule { head: p when: not p }\n", "NegationCycle");
}

#[test]
fn positive_recursion_and_negation_below_it_are_accepted() {
    compile(
        "rule { head: anc($X, $Y) when: parent($X, $Y) }\n\
         rule { head: anc($X, $Z) when: parent($X, $Y), anc($Y, $Z) }\n\
         rule { head: unrelated($X, $Y) when: person($X), person($Y), not anc($X, $Y) }\n",
    )
    .expect("stratified program");
}

/// A long chain must not overflow the checker's stack.
#[test]
fn a_long_rule_chain_is_checked_without_recursion() {
    let mut src = String::new();
    for i in 0..20_000 {
        src.push_str(&format!("rule {{ head: p{i} when: p{} }}\n", i + 1));
    }
    src.push_str("rule { head: p20000 when: not p0 }\n");
    rejected_with(&src, "NegationCycle");
}
