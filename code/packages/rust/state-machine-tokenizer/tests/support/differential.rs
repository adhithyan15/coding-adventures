//! The differential campaign: the reference runtime against this one, on
//! machines and inputs built from a generator state. Used by
//! `differential_test.rs` (fixed state) and `explore.rs` (states from its
//! arguments). The including test declares `mod support` and `mod v0`.

use state_machine_tokenizer::Tokenizer;

use crate::support::{random_machine, Rng, INPUT_CHARS};
use crate::v0;

macro_rules! run {
    ($tokenizer:ident, $input:expr, $seed:expr, $($types:ident)::+) => {{
        match $seed {
            0 => {}
            1 => {
                $tokenizer.set_current_start_tag(
                    $($types)::+::StartTagSeed::new("a")
                        .with_attribute("x", "1")
                        .with_attribute("x", "2")
                        .with_current_attribute("y", "")
                        .self_closing(),
                );
                $tokenizer.set_last_start_tag("a");
                $tokenizer.set_temporary_buffer("&amp");
                $tokenizer.set_return_state("s1").ok();
            }
            2 => {
                $tokenizer.set_current_end_tag("title");
                $tokenizer.set_last_start_tag("title");
                $tokenizer.set_temporary_buffer("title--");
            }
            3 => {
                $tokenizer.set_current_comment("c");
                $tokenizer.set_temporary_buffer("&notit");
            }
            4 => {
                $tokenizer.set_current_doctype($($types)::+::DoctypeSeed::new());
                $tokenizer.set_temporary_buffer("&#x41");
            }
            5 => {
                $tokenizer.set_current_processing_instruction("pi", "d");
                $tokenizer.set_temporary_buffer("xml");
            }
            _ => {
                $tokenizer.clear_current_token();
                $tokenizer.clear_return_state();
                $tokenizer.clear_last_start_tag();
                $tokenizer.set_temporary_buffer("é&é;");
                $tokenizer.clear_temporary_buffer();
            }
        }
        let mut outcome = Ok(());
        let mut buffer = [0; 4];
        for (index, ch) in $input.chars().enumerate() {
            // Mix single characters with a whole tail, so runs happen.
            if index == 3 {
                let tail: String = $input.chars().skip(3).collect();
                outcome = $tokenizer.push(&tail);
                break;
            }
            outcome = $tokenizer.push(ch.encode_utf8(&mut buffer));
            if outcome.is_err() {
                break;
            }
        }
        if outcome.is_ok() {
            outcome = $tokenizer.finish();
        }
        let after = $tokenizer.push("x").err().map(|error| error.to_string());
        let again = $tokenizer.finish().map_err(|error| error.to_string());
        let first = $tokenizer.next_positioned_token();
        let second = $tokenizer.next_token();
        let rest = $tokenizer.drain_tokens();
        format!(
            "{:?} {:?} {} state={} position={:?} diagnostics={:?} tokens={:?} {:?} {:?} {after:?} {again:?}",
            outcome,
            outcome.as_ref().err().map(|error| error.to_string()),
            $tokenizer.current_state(),
            $tokenizer.current_state(),
            $tokenizer.position(),
            $tokenizer.diagnostics(),
            first,
            second,
            rest,
        )
    }};
}

/// Run `rounds` random cases from the generator state `state`, which must not
/// be zero.
pub fn campaign(state: u64, rounds: u32) {
    let mut rng = Rng(state);
    for round in 0..rounds {
        let machine = random_machine(&mut rng);
        let length = rng.below(12);
        let input: String = (0..length)
            .map(|_| INPUT_CHARS[rng.below(INPUT_CHARS.len())])
            .collect();
        let limit = [1, 2, 5, 64][rng.below(4)];
        let normalize = rng.below(2) == 0;
        let seed = rng.below(7);

        let mut old = v0::Tokenizer::new(machine.clone()).with_max_steps_per_input(limit);
        let mut traced = Tokenizer::new(machine.clone())
            .with_max_steps_per_input(limit)
            .with_trace(usize::MAX);
        let mut fast = Tokenizer::new(machine.clone()).with_max_steps_per_input(limit);
        if normalize {
            old = old.with_normalized_carriage_returns();
            traced = traced.with_normalized_carriage_returns();
            fast = fast.with_normalized_carriage_returns();
        }
        let expected = run!(old, input, seed, v0);
        let actual = run!(traced, input, seed, state_machine_tokenizer);
        assert_eq!(
            expected, actual,
            "state {state:#x} round {round}: {input:?} {machine:?}"
        );
        assert_eq!(
            format!("{:?}", old.trace()),
            format!("{:?}", traced.trace()),
            "state {state:#x} round {round}"
        );
        let actual = run!(fast, input, seed, state_machine_tokenizer);
        assert_eq!(
            expected, actual,
            "state {state:#x} round {round} untraced: {input:?} {machine:?}"
        );
        assert!(fast.trace().is_empty());

        old.reset();
        traced.reset();
        assert_eq!(
            run!(old, input, 0, v0),
            run!(traced, input, 0, state_machine_tokenizer),
            "state {state:#x} round {round} after reset"
        );
    }
}
