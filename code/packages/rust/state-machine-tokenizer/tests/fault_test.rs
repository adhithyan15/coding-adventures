//! Fault injection for the one collaborator, the [`WorkMeter`] (BR10 §4).
//!
//! The meter returns nothing, so the faults it can raise are a panic at a
//! report site and doing something surprising while it is called.

// Test code may relax the library's no-panic and numeric sets (BR10 §3.9).
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic,
    clippy::string_slice,
    clippy::unwrap_used
)]

mod support;

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use state_machine_tokenizer::{PositionedToken, Token, Tokenizer, WorkMeter};
use support::{hostile_inputs, markup_machine, Rng};

/// Panics on report number `at`, counting from 0. The test can re-arm it.
struct PanicsAt {
    at: Rc<Cell<usize>>,
    calls: Rc<Cell<usize>>,
}

impl WorkMeter for PanicsAt {
    fn charge(&mut self, _units: usize) {
        let call = self.calls.replace(self.calls.get() + 1);
        assert!(call != self.at.get(), "the meter gives up");
    }
}

/// Tags wide enough to build the duplicate index and then to drop it, runs,
/// non-ASCII text, a comment and a diagnostic.
fn document() -> String {
    let wide: String = (0..100).map(|n| format!(" a{n}")).collect();
    format!("text é\u{2603} run<A{wide} a0 v=xyz>mid<b k k><!c>\0\r\ntail")
}

type Observed = (Vec<PositionedToken>, String);

fn lex<M: WorkMeter>(tokenizer: &mut Tokenizer<M>, input: &str) -> Observed {
    tokenizer.push(input).expect("input is accepted");
    tokenizer.finish().expect("end of input is accepted");
    let diagnostics = format!("{:?}", tokenizer.diagnostics());
    (tokenizer.drain_positioned_tokens(), diagnostics)
}

/// A tokenizer whose meter will panic, with the handles to re-arm it and to
/// read how many reports it has had.
struct Armed {
    tokenizer: Tokenizer<PanicsAt>,
    at: Rc<Cell<usize>>,
    calls: Rc<Cell<usize>>,
}

fn with_panic_at(at: usize) -> Armed {
    let at = Rc::new(Cell::new(at));
    let calls = Rc::new(Cell::new(0));
    let meter = PanicsAt {
        at: Rc::clone(&at),
        calls: Rc::clone(&calls),
    };
    let tokenizer =
        Tokenizer::with_meter(markup_machine(), meter).with_normalized_carriage_returns();
    Armed {
        tokenizer,
        at,
        calls,
    }
}

/// How many reports lexing the document makes, with a reset afterwards.
fn clean_run() -> (Observed, usize, usize) {
    let Armed {
        mut tokenizer,
        calls,
        ..
    } = with_panic_at(usize::MAX);
    let observed = lex(&mut tokenizer, &document());
    let lexed = calls.get();
    tokenizer.reset();
    (observed, lexed, calls.get())
}

/// Panic at report `at`, then check the panic reached the caller and the same
/// tokenizer, reset, gives the clean result.
fn panics_at_and_recovers(at: usize, clean: &Observed) {
    let Armed {
        mut tokenizer,
        calls,
        ..
    } = with_panic_at(at);
    let result = catch_unwind(AssertUnwindSafe(|| {
        lex(&mut tokenizer, &document());
        tokenizer.reset();
    }));
    assert!(result.is_err(), "report {at} did not propagate");
    assert_eq!(calls.get(), at + 1, "work went on after the panic");
    tokenizer.reset();
    assert_eq!(
        &lex(&mut tokenizer, &document()),
        clean,
        "after report {at}"
    );
}

#[test]
fn fault_work_meter_every_call_site() {
    let (clean, lexed, total) = clean_run();
    // Steps, effects, a bulk run, the attribute index and `reset` all report.
    assert!(lexed > 300, "{lexed}");
    assert!(total > lexed, "reset reports too");
    for at in 0..total {
        panics_at_and_recovers(at, &clean);
    }
}

/// Several panics at random reports in one tokenizer's life: in `push`, in
/// `finish` or in `reset`, whichever the schedule lands on.
#[test]
fn fault_work_meter_seeded_schedules() {
    let (clean, _, total) = clean_run();
    let mut rng = Rng(0x6A09_E667_F3BC_C909);
    for schedule in 0..200 {
        let Armed {
            mut tokenizer,
            at,
            calls,
        } = with_panic_at(usize::MAX);
        for _ in 0..3 {
            at.set(calls.get() + rng.below(total));
            let result = catch_unwind(AssertUnwindSafe(|| {
                lex(&mut tokenizer, &document());
                tokenizer.reset();
            }));
            assert!(result.is_err(), "schedule {schedule}");
            at.set(usize::MAX);
            tokenizer.reset();
            assert_eq!(
                lex(&mut tokenizer, &document()),
                clean,
                "schedule {schedule}"
            );
            tokenizer.reset();
        }
    }
}

/// Once armed, panics at the next report of more than one unit.
struct PanicsOnAClear {
    armed: Rc<Cell<bool>>,
}

impl WorkMeter for PanicsOnAClear {
    fn charge(&mut self, units: usize) {
        assert!(
            units <= 1 || !self.armed.replace(false),
            "the meter gives up"
        );
    }
}

/// A panic while the duplicate-attribute index is being emptied must not leave
/// the old tag's names in it, even for a caller who does not `reset`.
#[test]
fn fault_work_meter_a_panic_while_forgetting_names_keeps_dedup_right() {
    let names: String = (0..10).map(|n| format!(" k{n}")).collect();
    let armed = Rc::new(Cell::new(false));
    let meter = PanicsOnAClear {
        armed: Rc::clone(&armed),
    };
    let mut tokenizer = Tokenizer::with_meter(markup_machine(), meter);
    tokenizer.push(&format!("<a{names}>")).expect("accepted");

    // The next clear is the one for this new tag.
    armed.set(true);
    assert!(catch_unwind(AssertUnwindSafe(|| tokenizer.push("<b"))).is_err());
    assert!(!armed.get());

    let (tokens, _) = lex(&mut tokenizer, &format!("{names} k9>"));
    let attributes = tokens
        .iter()
        .rev()
        .find_map(|positioned| match &positioned.token {
            Token::StartTag { attributes, .. } => Some(attributes.len()),
            _ => None,
        });
    assert_eq!(attributes, Some(10));
    assert_eq!(tokenizer.diagnostic_count("duplicate-attribute"), 1);
}

/// Lexes another document from inside every report.
struct Reenters {
    calls: usize,
}

impl WorkMeter for Reenters {
    fn charge(&mut self, _units: usize) {
        self.calls += 1;
        let mut inner = Tokenizer::new(markup_machine());
        assert_eq!(lex(&mut inner, "<q r=s>t").0.len(), 3);
    }
}

#[test]
fn fault_work_meter_a_reentrant_meter_changes_nothing() {
    for (name, input) in hostile_inputs(300) {
        let mut plain = Tokenizer::new(markup_machine());
        let mut metered = Tokenizer::with_meter(markup_machine(), Reenters { calls: 0 });
        assert_eq!(lex(&mut metered, &input), lex(&mut plain, &input), "{name}");
        assert!(metered.meter().calls > 0, "{name}");
    }
}
