//! Each sabotaged document must be refuted, and its counterexample must **replay**: at the
//! reported state and input the interpreter (on the sabotaged document) and the Rust model
//! disagree, while the committed document agrees with the model at that very point.

mod common;

use common::{model, Case};
use hw_proof::Failure;
use ingotg1_warrant::document::{interpret_init, interpret_step, DOCUMENT};
use ingotg1_warrant::layout::{unpack, INPUTS, STATE};
use ingotg1_warrant::prove_machine;
use ingotg1_warrant::sabotage::{Sabotage, INIT, STEP};

fn counterexample(s: &Sabotage) -> (String, hw_proof::Counterexample) {
    let source = s.apply(DOCUMENT).expect("the edit applies once");
    match prove_machine(&source) {
        Err(Failure::Counterexample(c)) => (source, *c),
        other => panic!("{}: expected a counterexample, got {other:?}", s.id),
    }
}

#[test]
fn every_sabotaged_step_is_refuted_and_replays() {
    for s in &STEP {
        let (source, c) = counterexample(s);
        assert!(c.claim.ends_with("/refine"), "{}: {}", s.id, c.claim);
        let case = Case {
            state: unpack(&STATE, &c.s),
            input: unpack(&INPUTS, &c.i),
        };
        let want = model(std::slice::from_ref(&case)).remove(0);
        let bad = interpret_step(&source, &case.state, &case.input).unwrap();
        let good = interpret_step(DOCUMENT, &case.state, &case.input).unwrap();
        assert_ne!(bad, want, "{}: {case:?}", s.id);
        assert_eq!(good, want, "{}: {case:?}", s.id);
    }
}

#[test]
fn a_sabotaged_reset_is_refuted_at_the_init_row() {
    for s in &INIT {
        let (source, c) = counterexample(s);
        assert!(c.claim.ends_with("/init"), "{}: {}", s.id, c.claim);
        let state = unpack(&STATE, &c.s);
        assert!(interpret_init(&source, &state).unwrap(), "{}", s.id);
        assert!(state.iter().any(|&v| v != 0), "{}: {state:?}", s.id);
        assert!(!interpret_init(DOCUMENT, &state).unwrap(), "{}", s.id);
    }
}

#[test]
fn an_edit_that_does_not_apply_is_an_error_not_a_silent_no_op() {
    let gone = Sabotage {
        id: "x",
        what: "x",
        from: "no such text",
        to: "y",
    };
    assert!(gone.apply(DOCUMENT).unwrap_err().contains("0 times"));
    let twice = Sabotage {
        id: "y",
        what: "y",
        from: "Bits<8>",
        to: "Bits<7>",
    };
    assert!(twice.apply(DOCUMENT).is_err());
}
