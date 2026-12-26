//! Old tokenizer against new, on machines built at random.
//!
//! The HTML machines (compared in `html-lexer`) use only part of what a
//! machine definition can say. These machines use all of it: overlapping and
//! non-ASCII matchers, ranges that cross the ASCII boundary, events outside
//! the alphabet, missing transitions, every portable action, malformed and
//! unknown actions, and switches to states that do not exist. Whatever
//! happens, including the error message, must match
//! `reference/tokenizer_v0.rs`, the runtime as it was at commit bcfd994edda.

// Test code may relax the library's no-panic and numeric sets (BR10 §3.9).
#![allow(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::let_underscore_must_use,
    clippy::panic,
    clippy::string_slice,
    clippy::unwrap_used
)]

#[allow(dead_code, clippy::all, clippy::restriction)]
#[path = "reference/tokenizer_v0.rs"]
#[rustfmt::skip]
mod v0;

use std::collections::{BTreeSet, HashSet};

use state_machine::{EffectfulMatcher, EffectfulStateMachine, EffectfulTransition};
use state_machine_tokenizer::{DoctypeSeed, StartTagSeed, Tokenizer};

mod support;
use support::{random_machine, Rng, INPUT_CHARS};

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

#[test]
fn random_machines_behave_identically() {
    let mut rng = Rng(0x5851_F42D_4C95_7F2D);
    for round in 0..40_000u32 {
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
        assert_eq!(expected, actual, "round {round}: {input:?} {machine:?}");
        assert_eq!(
            format!("{:?}", old.trace()),
            format!("{:?}", traced.trace()),
            "round {round}"
        );
        let actual = run!(fast, input, seed, state_machine_tokenizer);
        assert_eq!(
            expected, actual,
            "round {round} untraced: {input:?} {machine:?}"
        );
        assert!(fast.trace().is_empty());

        old.reset();
        traced.reset();
        assert_eq!(
            run!(old, input, 0, v0),
            run!(traced, input, 0, state_machine_tokenizer),
            "round {round} after reset"
        );
    }
}

/// The error and builder surface that the random run cannot reach.
#[test]
fn builders_reject_unknown_states_as_before() {
    let set = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<HashSet<_>>()
    };
    let machine = EffectfulStateMachine::new(
        set(&["a", "b"]),
        set(&["x"]),
        vec![EffectfulTransition::new("a", EffectfulMatcher::Any, "b")],
        "a".to_string(),
        set(&["b"]),
    )
    .unwrap();
    let old = |state: &str| {
        v0::Tokenizer::new(machine.clone())
            .with_initial_state(state)
            .err()
            .map(|error| error.to_string())
    };
    let new = |state: &str| {
        Tokenizer::new(machine.clone())
            .with_initial_state(state)
            .err()
            .map(|error| error.to_string())
    };
    assert_eq!(old("nope"), new("nope"));
    assert_eq!(old("b"), new("b"));
    assert!(Tokenizer::new(machine.clone())
        .with_return_state("b")
        .is_ok());
    assert!(Tokenizer::new(machine.clone())
        .with_return_state("nope")
        .is_err());

    // A machine handed over part-way keeps its current state, and `reset`
    // returns to the initial one.
    let mut moved = machine.clone();
    moved.set_current_state("b").unwrap();
    let mut old = v0::Tokenizer::new(moved.clone());
    let mut new = Tokenizer::new(moved);
    assert_eq!(old.current_state(), new.current_state());
    old.reset();
    new.reset();
    assert_eq!(old.current_state(), new.current_state());

    // The builder forms of the seeds reach the same tokenizer state.
    let names: BTreeSet<String> = [
        Tokenizer::new(machine.clone())
            .with_current_start_tag(StartTagSeed::new("p"))
            .with_last_start_tag("p")
            .with_temporary_buffer("t"),
        Tokenizer::new(machine.clone()).with_current_end_tag("p"),
        Tokenizer::new(machine.clone()).with_current_comment("c"),
        Tokenizer::new(machine.clone()).with_current_processing_instruction("p", "d"),
        Tokenizer::new(machine).with_current_doctype(DoctypeSeed::with_name("html")),
    ]
    .iter()
    .map(|tokenizer| tokenizer.current_state().to_string())
    .collect();
    assert_eq!(names.len(), 1);
}

/// Every name in the old reference table, with and without `;`, followed by
/// nothing, a letter or `=`, through each of the actions that look names up,
/// in text and in an attribute. The names are read out of the reference
/// source, so none can be forgotten.
#[test]
fn every_named_character_reference_behaves_identically() {
    let source = include_str!("reference/tokenizer_v0.rs");
    let table = source
        .split_once("fn named_character_reference_name(")
        .expect("table")
        .1;
    let names: Vec<&str> = table
        .lines()
        .take_while(|line| line != &"}")
        .filter_map(|line| line.split_once("=> Some(").map(|(names, _)| names))
        .flat_map(|names| names.split('|'))
        .map(|name| name.trim().trim_matches('"'))
        .collect();
    assert!(names.len() > 2000, "found {}", names.len());

    let actions = [
        "append_named_character_reference_to_text",
        "append_named_character_reference_to_attribute_value",
        "append_named_character_reference_or_temporary_buffer_to_text",
        "append_named_character_reference_or_temporary_buffer_to_attribute_value",
        "recover_named_character_reference_to_text",
        "recover_named_character_reference_to_attribute_value",
    ];
    for action in actions {
        // `|` stands for "now apply the action", with the next character
        // still in hand.
        let machine = lookup_machine(action);
        let mut old = v0::Tokenizer::new(machine.clone());
        let mut new = Tokenizer::new(machine);
        for name in &names {
            for tail in [";", "", "x", "="] {
                let buffer = format!("&{name}{tail}");
                for next in ["", "a", "!"] {
                    old.reset();
                    new.reset();
                    old.set_current_start_tag(
                        v0::StartTagSeed::new("a").with_current_attribute("v", ""),
                    );
                    new.set_current_start_tag(
                        StartTagSeed::new("a").with_current_attribute("v", ""),
                    );
                    let input = format!("{buffer}|{next}");
                    old.push(&input).unwrap();
                    new.push(&input).unwrap();
                    old.finish().unwrap();
                    new.finish().unwrap();
                    assert_eq!(
                        format!("{:?} {:?}", old.drain_tokens(), old.diagnostics()),
                        format!("{:?} {:?}", new.drain_tokens(), new.diagnostics()),
                        "{action} {input}"
                    );
                }
            }
        }
    }
}

/// Collects input into the temporary buffer until `|`, then runs `action` with
/// the character after it, and emits whatever was built.
fn lookup_machine(action: &str) -> EffectfulStateMachine {
    let set = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<HashSet<_>>()
    };
    let apply = |matcher: EffectfulMatcher| {
        let consume = matcher != EffectfulMatcher::End;
        EffectfulTransition::new("apply", matcher, "done")
            .with_effects(&[action, "flush_text", "emit_current_token"])
            .consuming(consume)
    };
    EffectfulStateMachine::new(
        set(&["data", "apply", "done"]),
        set(&["|"]),
        vec![
            EffectfulTransition::new("data", EffectfulMatcher::Event("|".to_string()), "apply"),
            EffectfulTransition::new("data", EffectfulMatcher::Any, "data")
                .with_effects(&["append_temporary_buffer(current)"]),
            apply(EffectfulMatcher::Any),
            apply(EffectfulMatcher::End),
            EffectfulTransition::new("done", EffectfulMatcher::End, "done").consuming(false),
        ],
        "data".to_string(),
        set(&["done"]),
    )
    .expect("lookup machine is valid")
}

/// Numeric references at every boundary the decoder distinguishes, the
/// processing-instruction targets it refuses, and the script-data recovery
/// after a mismatched end tag.
#[test]
fn numeric_references_targets_and_script_recovery_behave_identically() {
    let mut buffers: Vec<String> = [
        "",
        "&",
        "&#",
        "&#x",
        "&#X",
        "&#q",
        "xyz",
        "xml",
        "XML",
        "xml-stylesheet",
        "xml2",
        "a--",
        "--",
    ]
    .iter()
    .map(|text| text.to_string())
    .collect();
    let mut values: Vec<u64> = (0..=0x100).collect();
    values.extend([
        0xD7FF,
        0xD800,
        0xDFFF,
        0xE000,
        0xFDCF,
        0xFDD0,
        0xFDEF,
        0xFFFD,
        0xFFFE,
        0x1_FFFF,
        0x10_FFFE,
        0x10_FFFF,
        0x11_0000,
        0xFFFF_FFFF,
        0x1_0000_0000,
    ]);
    for value in values {
        buffers.push(format!("&#{value}"));
        buffers.push(format!("&#x{value:X}"));
    }

    let set = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<HashSet<_>>()
    };
    let machines = [
        ("data", "append_numeric_character_reference_to_text"),
        (
            "data",
            "append_numeric_character_reference_to_attribute_value",
        ),
        ("data", "finalize_processing_instruction_target"),
        ("script_data_escaped", "emit_rcdata_end_tag_or_text"),
        ("data", "emit_rcdata_end_tag_or_text"),
    ];
    for (from, action) in machines {
        // Collect input up to `|`, then run the action from state `from`.
        let machine = EffectfulStateMachine::new(
            set(&[from, "script_data", "bogus_comment"]),
            set(&["|"]),
            vec![
                EffectfulTransition::new(from, EffectfulMatcher::Event("|".to_string()), from)
                    .with_effects(&[action, "flush_text"]),
                EffectfulTransition::new(from, EffectfulMatcher::Any, from)
                    .with_effects(&["append_temporary_buffer(current)"]),
            ],
            from.to_string(),
            set(&[]),
        )
        .expect("machine is valid");
        for buffer in &buffers {
            let mut old = v0::Tokenizer::new(machine.clone());
            let mut new = Tokenizer::new(machine.clone());
            old.set_current_start_tag(v0::StartTagSeed::new("a").with_current_attribute("v", ""));
            new.set_current_start_tag(StartTagSeed::new("a").with_current_attribute("v", ""));
            if action.starts_with("emit_rcdata") {
                old.set_current_end_tag("a");
                new.set_current_end_tag("a");
            }
            let input = format!("{buffer}|");
            assert_eq!(
                old.push(&input).map_err(|error| error.to_string()),
                new.push(&input).map_err(|error| error.to_string()),
                "{action} {input}"
            );
            assert_eq!(
                format!(
                    "{:?} {:?} {}",
                    old.drain_tokens(),
                    old.diagnostics(),
                    old.current_state()
                ),
                format!(
                    "{:?} {:?} {}",
                    new.drain_tokens(),
                    new.diagnostics(),
                    new.current_state()
                ),
                "{action} {input}"
            );
        }
    }
}
