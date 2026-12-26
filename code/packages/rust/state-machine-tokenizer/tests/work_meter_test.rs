//! The work meter counts what it says it counts, on a two-state machine small
//! enough to add up by hand.

use std::sync::{Arc, Mutex};

use state_machine::{EffectfulMatcher, EffectfulStateMachine, EffectfulTransition};
use state_machine_tokenizer::{Tokenizer, Work, WorkMeter};

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<(Work, usize)>>>);

impl WorkMeter for Log {
    fn record(&mut self, work: Work, units: usize) {
        self.0.lock().unwrap().push((work, units));
    }
}

impl Log {
    fn total(&self, wanted: Work) -> usize {
        let entries = self.0.lock().unwrap();
        entries
            .iter()
            .filter(|(w, _)| *w == wanted)
            .map(|(_, n)| n)
            .sum()
    }
}

/// Every character goes to the temporary buffer; end of input moves the buffer
/// to the text token.
fn machine() -> EffectfulStateMachine {
    let states = ["data", "done"].map(String::from).into_iter().collect();
    EffectfulStateMachine::new(
        states,
        Default::default(),
        vec![
            EffectfulTransition::new("data", EffectfulMatcher::Any, "data")
                .with_effects(&["append_temporary_buffer(current)"]),
            EffectfulTransition::new("data", EffectfulMatcher::End, "done")
                .consuming(false)
                .with_effects(&["append_temporary_buffer_to_text", "flush_text", "emit(EOF)"]),
        ],
        "data".to_string(),
        ["done".to_string()].into_iter().collect(),
    )
    .unwrap()
}

#[test]
fn counts_input_appends_and_buffer_reads_exactly() {
    let log = Log::default();
    let mut tokenizer = Tokenizer::new(machine()).with_work_meter(Box::new(log.clone()));
    tokenizer.push("ab\u{e9}").unwrap(); // 4 bytes
    tokenizer.finish().unwrap();
    // 4 bytes into the temporary buffer, then 4 into the text buffer.
    assert_eq!(log.total(Work::Appended), 8);
    // 4 input bytes, then the 4-byte temporary buffer read once.
    assert_eq!(log.total(Work::Scanned), 8);
    assert_eq!(log.total(Work::NameComparisons), 0);
}

/// Holding a meter must not cost the tokenizer any auto trait it had. This
/// fails to compile, rather than to run, if one is lost.
#[test]
fn tokenizer_keeps_its_auto_traits() {
    fn keeps<T: Send + Sync + Unpin + std::panic::UnwindSafe + std::panic::RefUnwindSafe>() {}
    keeps::<Tokenizer>();
}
