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

/// A fact with a variable would "bind" `$Y` to nothing, leaving it free under
/// `not` in a rule that looks safe.
#[test]
fn a_fact_with_a_variable_is_rejected() {
    rejected_with("relate r($X)\n", "UnsafeVariable");
    rejected_with("observe r(f($X))\n", "UnsafeVariable");
}

/// An unfinished search for a presence guard is not "the guard is false".
#[test]
fn a_truncated_state_machine_guard_does_not_halt() {
    let lowered = compile(
        "observe stable\nrule { head: emergency when: emergency }\n\
         statemachine triage {\n    initial s0\n    state s0 {\n        \
         transition on emergency to s0 do assert escalated\n        \
         transition on stable to discharge do assert discharged\n    }\n    \
         state discharge { }\n    exit when discharged yield send_home\n    \
         budget 5 steps\n    source \"example\"\n    trust authoritative\n}\n",
    )
    .expect("compiles");
    let run = adj_lang::run_state_machine(&lowered.state_machines[0], &lowered.kb);
    assert_eq!(run.outcome.type_tag(), "search_limit_exceeded", "{run:?}");
    assert!(run.steps.is_empty(), "no transition may fire past it");
}

/// Premises and `assert` actions add facts too.
#[test]
fn a_premise_or_asserted_fact_with_a_variable_is_rejected() {
    rejected_with(
        "argument a { premise p1: extracted anything($Z) source \"s\" }\n",
        "UnsafeVariable",
    );
    rejected_with(
        "observe go\nstatemachine m {\n    initial s0\n    state s0 {\n        \
         transition on go to s1 do assert flag($Z)\n    }\n    state s1 { }\n    \
         exit when go yield done\n    budget 3 steps\n    source \"example\"\n    trust authoritative\n}\n",
        "UnsafeVariable",
    );
}
