//! Finite SAT miter for one pointer press through the Mosaic recording kit.
//! The observed table comes from running Rust on every combination of the five
//! inputs. The expected side independently encodes when the sink may be called.

use cdcl_sat::{write_dimacs, Cnf, SolveResult, Solver, Var};
use mosaic_kit::{authored_name, Button, DispatchSink, EventName, Kit, SinkRefused};
use mosaic_kit_fake::{ClockFault, KitError, Mounted, Press, RecordClock, RecordingKit};
use mosaic_semantics::Limits;

const DISABLED: usize = 0;
const BUTTON_HIDDEN: usize = 1;
const PARENT_HIDDEN: usize = 2;
const CLOCK_FAULT: usize = 3;
const SINK_REFUSES: usize = 4;
const INPUTS: usize = 5;
const CASES: usize = 1 << INPUTS;
const EXPECTED: usize = INPUTS;
const OBSERVED: usize = INPUTS + 1;

struct Clock(bool);

impl RecordClock for Clock {
    fn now_millis(&mut self) -> Result<u64, ClockFault> {
        if self.0 {
            Err(ClockFault)
        } else {
            Ok(1)
        }
    }
}

struct Sink {
    refuses: bool,
    events: Vec<EventName>,
}

impl DispatchSink for Sink {
    fn dispatch(&mut self, event: &EventName) -> Result<(), SinkRefused> {
        self.events.push(event.clone());
        if self.refuses {
            Err(SinkRefused)
        } else {
            Ok(())
        }
    }
}

fn observe(inputs: [bool; INPUTS]) -> (usize, Result<Press, KitError>) {
    let event = EventName::new("onSave").unwrap();
    let button = RecordingKit.button(Button {
        name: authored_name!("Save"),
        disabled: inputs[DISABLED],
        on_click: event.clone(),
    });
    let sink = Sink {
        refuses: inputs[SINK_REFUSES],
        events: Vec::new(),
    };
    let mut screen = Mounted::new(
        1,
        Limits::default(),
        [button],
        Clock(inputs[CLOCK_FAULT]),
        sink,
    )
    .expect("a single named button fits the default limits");
    let id = screen.buttons()[0];
    screen.set_hidden(id, inputs[BUTTON_HIDDEN]).unwrap();
    screen
        .set_hidden(screen.root(), inputs[PARENT_HIDDEN])
        .unwrap();

    let result = screen.press(id);
    let events = &screen.sink().events;
    assert!(
        events.iter().all(|sent| sent == &event),
        "inputs: {inputs:?}"
    );
    assert!(events.len() <= 1, "a press retried: {inputs:?}");
    (events.len(), result)
}

fn mismatch(blockers: &[usize]) -> Cnf {
    let mut cnf = Cnf::new(INPUTS + 2);
    let expected = Var::from_index(EXPECTED);
    let observed = Var::from_index(OBSERVED);

    // The contract says a press attempts a dispatch iff no blocker is active.
    let mut no_blockers = vec![expected.positive()];
    for &blocker in blockers {
        let input = Var::from_index(blocker);
        cnf.add_clause(&[expected.negative(), input.negative()]);
        no_blockers.push(input.positive());
    }
    cnf.add_clause(&no_blockers);

    // Each clause forbids one incorrect output on one complete input row.
    // Var::lit takes a negation flag, so the input literals are false on that row.
    for row in 0..CASES {
        let inputs = std::array::from_fn(|i| row & (1 << i) != 0);
        let (attempts, _) = observe(inputs);
        let mut clause: Vec<_> = inputs
            .iter()
            .enumerate()
            .map(|(i, &input)| Var::from_index(i).lit(input))
            .collect();
        clause.push(observed.lit(attempts == 0));
        cnf.add_clause(&clause);
    }

    // The solver must find a difference between the two outputs.
    cnf.add_clause(&[expected.positive(), observed.positive()]);
    cnf.add_clause(&[expected.negative(), observed.negative()]);
    cnf
}

#[test]
fn pointer_activation_matches_the_contract_on_all_32_states() {
    let cnf = mismatch(&[DISABLED, BUTTON_HIDDEN, PARENT_HIDDEN, CLOCK_FAULT]);
    let mut solver = Solver::from_cnf_with_proof(&cnf);
    let result = solver.solve();
    if result == SolveResult::Sat {
        let model = solver.model();
        let inputs = &model[..INPUTS];
        panic!(
            "dispatch mismatch for [disabled, button hidden, parent hidden, clock fault, sink refusal] = {inputs:?}: expected {}, observed {}",
            model[EXPECTED], model[OBSERVED]
        );
    }
    assert_eq!(result, SolveResult::Unsat, "the kit violated the contract");
    let proof = solver.proof().expect("UNSAT certificate").to_drat_text();
    drat_check::check(&write_dimacs(&cnf), &proof).expect("valid UNSAT certificate");
    println!("{CASES} compiled observations; SAT mismatch UNSAT; DRAT certificate accepted");
}

fn counterexample(blockers: &[usize]) -> [bool; INPUTS] {
    let cnf = mismatch(blockers);
    let mut solver = Solver::from_cnf(&cnf);
    assert_eq!(solver.solve(), SolveResult::Sat);
    let model = solver.model();
    assert!(cnf.is_satisfied_by(model));
    let inputs = std::array::from_fn(|i| model[i]);
    let (attempts, _) = observe(inputs);
    assert_eq!(attempts == 1, model[OBSERVED]);
    assert_eq!(blockers.iter().all(|&i| !inputs[i]), model[EXPECTED]);
    inputs
}

#[test]
fn omitting_a_blocker_produces_a_replayable_counterexample() {
    let guards = [DISABLED, BUTTON_HIDDEN, PARENT_HIDDEN, CLOCK_FAULT];
    for omitted in guards {
        let blockers: Vec<_> = guards
            .into_iter()
            .filter(|&guard| guard != omitted)
            .collect();
        let inputs = counterexample(&blockers);
        assert!(inputs[omitted]);
        assert_eq!(observe(inputs).0, 0);
    }
}

#[test]
fn treating_sink_refusal_as_no_attempt_produces_a_counterexample() {
    let inputs = counterexample(&[
        DISABLED,
        BUTTON_HIDDEN,
        PARENT_HIDDEN,
        CLOCK_FAULT,
        SINK_REFUSES,
    ]);
    assert!(inputs[SINK_REFUSES]);
    assert_eq!(observe(inputs), (1, Err(KitError::Sink(SinkRefused))));
}
