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
    clippy::integer_division_remainder_used,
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

#[path = "support/differential.rs"]
mod differential;

#[test]
fn random_machines_behave_identically() {
    differential::campaign(0x5851_F42D_4C95_7F2D, 40_000);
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
