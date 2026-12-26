//! Exploit tests for the tokenizer's declared weakness classes
//! (`code/specs/state-machine-tokenizer.hardening.json`).
//!
//! The input is attacker-controlled: it is a web page. The machine definition
//! is not: it is code linked into the application.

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

mod support;

use std::collections::HashSet;

use state_machine::{EffectfulMatcher, EffectfulStateMachine, EffectfulTransition};
use state_machine_tokenizer::{Attribute, StartTagSeed, Token, Tokenizer, TokenizerError};
use support::{hostile_inputs, markup_machine, random_machine, Rng, Work, INPUT_CHARS};

fn lex<M: state_machine_tokenizer::WorkMeter>(
    mut tokenizer: Tokenizer<M>,
    input: &str,
) -> Tokenizer<M> {
    tokenizer.push(input).expect("input is accepted");
    tokenizer.finish().expect("end of input is accepted");
    tokenizer
}

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| value.to_string()).collect()
}

/// A machine that copies all input into the temporary buffer and, at the end,
/// runs `at_end` on it.
fn buffer_machine(at_end: &[&str]) -> EffectfulStateMachine {
    let mut effects = at_end.to_vec();
    effects.extend(["flush_text", "emit(EOF)"]);
    EffectfulStateMachine::new(
        set(&["data", "done"]),
        set(&[]),
        vec![
            EffectfulTransition::new("data", EffectfulMatcher::Any, "data")
                .with_effects(&["append_temporary_buffer(current)"]),
            EffectfulTransition::new("data", EffectfulMatcher::End, "done")
                .with_effects(&effects)
                .consuming(false),
        ],
        "data".to_string(),
        set(&["done"]),
    )
    .unwrap()
}

/// CWE-770: a trace grows by an entry per character, so a page could set the
/// memory use. Nothing is recorded unless asked for, and then only to the cap.
#[test]
fn cwe_770_trace_is_off_by_default_and_capped_when_on() {
    let input = "x".repeat(100_000);

    let quiet = lex(Tokenizer::new(markup_machine()), &input);
    assert!(quiet.trace().is_empty());
    assert_eq!(quiet.trace_dropped(), 0);

    let mut capped = lex(Tokenizer::new(markup_machine()).with_trace(10), &input);
    assert_eq!(capped.trace().len(), 10);
    // One entry per character and one for end of input.
    assert_eq!(capped.trace_dropped(), input.len() + 1 - 10);
    capped.set_trace_limit(3);
    assert_eq!(capped.trace().len(), 3);
    capped.reset();
    assert!(capped.trace().is_empty());
    assert_eq!(capped.trace_dropped(), 0);

    // Control: without a cap the trace really does follow the input.
    let all = lex(
        Tokenizer::new(markup_machine()).with_trace(usize::MAX),
        &input,
    );
    assert_eq!(all.trace().len(), input.len() + 1);
}

/// CWE-407: every hostile shape must cost work in proportion to its size.
/// Work is counted, not timed.
#[test]
fn cwe_407_work_is_linear_in_the_input() {
    let work = |input: &str| {
        lex(
            Tokenizer::with_meter(markup_machine(), Work::default()),
            input,
        )
        .meter()
        .0
    };
    for ((name, small), (_, large)) in hostile_inputs(20_000)
        .into_iter()
        .zip(hostile_inputs(40_000))
    {
        let (first, second) = (work(&small), work(&large));
        assert!(
            second * 2 <= first * 5,
            "{name}: {first} units for {} bytes, {second} for {}",
            small.len(),
            large.len()
        );
        assert!(second <= large.len() * 8, "{name}: {second} units");
    }
}

/// CWE-407: attributes seeded by a caller may repeat a name. The duplicate
/// index must still take each one in once, not rebuild itself at every commit.
#[test]
fn cwe_407_seeded_duplicate_attributes_are_indexed_once() {
    let work = |size: usize| {
        let mut seed = StartTagSeed::new("a");
        seed.attributes = vec![
            Attribute {
                name: "d".to_string(),
                value: String::new(),
            };
            size
        ];
        let mut tokenizer = Tokenizer::with_meter(markup_machine(), Work::default());
        tokenizer.set_current_start_tag(seed);
        tokenizer.set_initial_state("before_attribute").unwrap();
        let added: String = (0..size).map(|n| format!("n{n} ")).collect();
        tokenizer.push(&added).unwrap();
        tokenizer.meter().0
    };
    let (first, second) = (work(2_000), work(4_000));
    assert!(second * 2 <= first * 5, "{first} then {second}");

    // Control: rescanning the tag at every commit is quadratic.
    let rescanned = |size: usize| (0..size).map(|added| size + added).sum::<usize>();
    assert!(rescanned(4_000) * 2 > rescanned(2_000) * 5);
}

/// The duplicate check gives the same answer on both sides of the size where
/// it changes from scanning to hashing.
#[test]
fn duplicate_attributes_are_dropped_at_every_tag_size() {
    for size in 1..40 {
        for repeated in 0..size {
            let mut input = String::from("<a");
            for n in 0..size {
                input.push_str(&format!(" k{n}"));
            }
            input.push_str(&format!(" k{repeated} z k{repeated}>"));
            let mut tokenizer = lex(Tokenizer::new(markup_machine()), &input);
            assert_eq!(tokenizer.diagnostics().len(), 2, "{input}");
            let Token::StartTag { attributes, .. } = tokenizer.drain_tokens().remove(0) else {
                panic!("expected a start tag");
            };
            assert_eq!(attributes.len(), size + 1, "{input}");
        }
    }
}

/// CWE-834: a transition that does not consume could loop for ever.
#[test]
fn cwe_834_non_consuming_loop_stops_at_the_step_limit() {
    // Three states hand the same character round, then the last consumes it.
    let chain = |last: &str, consume: bool| {
        let hop = |source: &str, target: &str| {
            EffectfulTransition::new(source, EffectfulMatcher::Any, target).consuming(false)
        };
        EffectfulStateMachine::new(
            set(&["a", "b", "c"]),
            set(&[]),
            vec![
                hop("a", "b"),
                hop("b", "c"),
                EffectfulTransition::new("c", EffectfulMatcher::Any, last).consuming(consume),
                EffectfulTransition::new("a", EffectfulMatcher::End, "b").consuming(false),
                EffectfulTransition::new("b", EffectfulMatcher::End, "a").consuming(false),
            ],
            "a".to_string(),
            set(&[]),
        )
        .unwrap()
    };
    let run = |limit: usize, consume: bool| {
        Tokenizer::new(chain("a", consume))
            .with_max_steps_per_input(limit)
            .push("x")
    };
    // Boundary: the chain needs exactly three steps.
    assert!(matches!(
        run(2, true),
        Err(TokenizerError::StepLimitExceeded { limit: 2, .. })
    ));
    assert_eq!(run(3, true), Ok(()));
    // A true cycle is stopped whatever the limit.
    assert!(matches!(
        run(1_000, false),
        Err(TokenizerError::StepLimitExceeded { limit: 1_000, .. })
    ));
    // So is a cycle at end of input.
    assert!(matches!(
        Tokenizer::new(chain("a", true)).finish(),
        Err(TokenizerError::StepLimitExceeded { .. })
    ));
}

/// CWE-248: no input may panic the tokenizer, on any machine shape.
#[test]
fn cwe_248_random_machines_and_prefixes_never_panic() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    for _ in 0..5_000 {
        let machine = random_machine(&mut rng);
        let input: String = (0..rng.below(24))
            .map(|_| INPUT_CHARS[rng.below(INPUT_CHARS.len())])
            .collect();
        for end in (0..=input.len()).filter(|end| input.is_char_boundary(*end)) {
            let mut tokenizer = Tokenizer::new(machine.clone()).with_normalized_carriage_returns();
            if tokenizer.push(&input[..end]).is_ok() {
                // A typed result either way; reaching the next line is the test.
                let _ = tokenizer.finish();
            }
        }
    }
}

/// CWE-674: a million unclosed tags must not use the stack.
#[test]
fn cwe_674_deeply_nested_markup_runs_on_a_small_stack() {
    let thread = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let mut tokenizer = lex(Tokenizer::new(markup_machine()), &"<a>".repeat(1_000_000));
            tokenizer.drain_tokens().len()
        })
        .expect("thread starts");
    assert_eq!(thread.join().expect("no overflow"), 1_000_001);
}

/// CWE-197: `&#4294967297;` is one past `u32`. Truncated, it would become
/// U+0001; it must be reported and replaced.
#[test]
fn cwe_197_numeric_reference_past_u32_is_not_truncated() {
    // Control: the truncating conversion really does produce U+0001.
    assert_eq!(4_294_967_297u64 as u32, 1);
    for input in ["&#4294967297", "&#x100000001", "&#99999999999999999999999"] {
        let mut tokenizer = lex(
            Tokenizer::new(buffer_machine(&[
                "append_numeric_character_reference_to_text",
            ])),
            input,
        );
        assert_eq!(
            tokenizer.drain_tokens()[0],
            Token::Text("\u{FFFD}".to_string()),
            "{input}"
        );
        assert_eq!(
            tokenizer.diagnostics()[0].code,
            "character-reference-outside-unicode-range"
        );
    }
}

/// CWE-129: matching the longest named reference cuts the buffer at every
/// length. Each cut must fall on a character boundary.
#[test]
fn cwe_129_named_reference_prefixes_split_on_character_boundaries() {
    let input = "&amp\u{2603}é\u{1F600}İ";
    // Control: most byte offsets after `&amp` are inside a character.
    assert!(!input.is_char_boundary(input.len() - 1));
    let mut tokenizer = lex(
        Tokenizer::new(buffer_machine(&[
            "append_named_character_reference_or_temporary_buffer_to_text",
        ])),
        input,
    );
    assert_eq!(
        tokenizer.drain_tokens()[0],
        Token::Text("&\u{2603}é\u{1F600}İ".to_string())
    );
}

/// CWE-789: the trace cap is a caller's number. It must not be allocated up
/// front.
#[test]
fn cwe_789_an_enormous_trace_cap_allocates_nothing_up_front() {
    let tokenizer = Tokenizer::new(markup_machine()).with_trace(usize::MAX);
    assert!(tokenizer.trace().is_empty());
    let tokenizer = lex(tokenizer, "ab");
    assert_eq!(tokenizer.trace().len(), 3);
}

/// CWE-20: limits of zero and `usize::MAX` have defined behaviour.
#[test]
fn cwe_20_extreme_limits_are_accepted() {
    for limit in [0, 1, usize::MAX] {
        let mut tokenizer = lex(
            Tokenizer::new(markup_machine())
                .with_max_steps_per_input(limit)
                .with_trace(limit),
            "a<b>",
        );
        assert_eq!(tokenizer.drain_tokens().len(), 3, "limit {limit}");
    }
    assert!(Tokenizer::new(markup_machine())
        .with_initial_state("nowhere")
        .is_err());
}

/// CWE-172: where a page is split into chunks must not change what it means,
/// including a `\r\n` cut in half and a run that stops before a `\r`.
#[test]
fn cwe_172_chunk_boundaries_do_not_change_the_result() {
    let input = "ab\r\ncd\re<a v=é\r\n\u{2603}>\u{1F600}\r";
    let observe = |chunks: &[&str]| {
        let mut tokenizer = Tokenizer::new(markup_machine()).with_normalized_carriage_returns();
        for chunk in chunks {
            tokenizer.push(chunk).unwrap();
        }
        tokenizer.finish().unwrap();
        (tokenizer.position(), tokenizer.drain_positioned_tokens())
    };
    let whole = observe(&[input]);
    for cut in (0..=input.len()).filter(|cut| input.is_char_boundary(*cut)) {
        assert_eq!(
            observe(&[&input[..cut], &input[cut..]]),
            whole,
            "cut at {cut}"
        );
    }
    assert_eq!(whole.0.line, 5);
    assert!(!format!("{:?}", whole.1).contains("\\r"));
}
