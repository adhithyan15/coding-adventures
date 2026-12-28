//! Exploit tests for the rest of the `all` and `decoder` rows of BR10 §3, as
//! declared in `code/specs/state-machine-tokenizer.hardening.json`. The
//! resource classes are in `cwe_test.rs` and `cwe_memory_test.rs`.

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

mod support;

use std::collections::HashSet;
use std::path::Path;

use state_machine::{EffectfulMatcher, EffectfulStateMachine, EffectfulTransition};
use state_machine_tokenizer::{Token, Tokenizer, TokenizerError};
use support::{buffer_machine, hostile_inputs, markup_machine};

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn tokens(machine: EffectfulStateMachine, input: &str) -> Vec<Token> {
    let mut tokenizer = Tokenizer::new(machine);
    tokenizer.push(input).expect("input is accepted");
    tokenizer.finish().expect("end of input is accepted");
    tokenizer.drain_tokens()
}

fn text_of(tokens: &[Token]) -> String {
    tokens
        .iter()
        .filter_map(|token| match token {
            Token::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// Character references as a page writes them: `&` starts collecting, `;`
/// looks the name up.
fn reference_machine() -> EffectfulStateMachine {
    let on = |ch: &str| EffectfulMatcher::Event(ch.to_string());
    let t = |source: &str, matcher, target: &str, effects: &[&str]| {
        EffectfulTransition::new(source, matcher, target).with_effects(effects)
    };
    EffectfulStateMachine::new(
        set(&["data", "name", "done"]),
        set(&["&", ";"]),
        vec![
            t(
                "data",
                on("&"),
                "name",
                &["clear_temporary_buffer", "append_temporary_buffer(current)"],
            ),
            t(
                "data",
                EffectfulMatcher::Any,
                "data",
                &["append_text(current)"],
            ),
            t(
                "data",
                EffectfulMatcher::End,
                "done",
                &["flush_text", "emit(EOF)"],
            )
            .consuming(false),
            t(
                "name",
                on(";"),
                "data",
                &[
                    "append_temporary_buffer(current)",
                    "append_named_character_reference_to_text",
                    "clear_temporary_buffer",
                ],
            ),
            t(
                "name",
                EffectfulMatcher::Any,
                "name",
                &["append_temporary_buffer(current)"],
            ),
        ],
        "data".to_string(),
        set(&["done"]),
    )
    .expect("reference machine is valid")
}

/// CWE-190: `&#4294967361;` is 2^32 + 65. Arithmetic that wraps reads it as
/// `A`.
#[test]
fn cwe_190_numeric_reference_accumulation_does_not_wrap() {
    let digits = "4294967361";
    // Control: the unchecked accumulator really does produce `A`.
    let wrapped = digits.bytes().fold(0u32, |value, byte| {
        value.wrapping_mul(10).wrapping_add(u32::from(byte - b'0'))
    });
    assert_eq!(char::from_u32(wrapped), Some('A'));

    for input in [
        format!("&#{digits}"),
        "&#x100000041".to_string(),
        format!("&#{}", "9".repeat(10_000)),
    ] {
        let found = tokens(
            buffer_machine(&["append_numeric_character_reference_to_text"]),
            &input,
        );
        assert_eq!(text_of(&found), "\u{FFFD}", "{input:.40}");
    }
}

/// CWE-369: the runtime divides by nothing (`integer_division_remainder_used`
/// is denied in `Cargo.toml`), so every number a caller can set may be zero.
#[test]
fn cwe_369_every_number_a_caller_can_set_may_be_zero() {
    // A step limit of zero is read as one, so a plain character still lexes.
    let mut tokenizer = Tokenizer::new(markup_machine())
        .with_max_steps_per_input(0)
        .with_trace(0);
    assert_eq!(tokenizer.push(""), Ok(()));
    assert_eq!(tokenizer.push("a"), Ok(()));
    assert_eq!(tokenizer.finish(), Ok(()));
    assert_eq!(tokenizer.trace_dropped(), 0);
    assert_eq!(tokenizer.drain_tokens().len(), 2);
}

/// CWE-1335: the ASCII dispatch table has 128 columns. A bitmap indexed by
/// shifting would be out of range for every code point past it.
#[test]
fn cwe_1335_code_points_past_the_dispatch_width_are_matched() {
    // Control: a 128-bit set has no bit for code point 128.
    assert_eq!(1u128.checked_shl(127), Some(1 << 127));
    assert_eq!(1u128.checked_shl(128), None);

    let input = "\0~\u{7F}\u{80}\u{81}\u{FF}\u{100}\u{FFFF}\u{10FFFF}";
    let machine = || {
        EffectfulStateMachine::new(
            set(&["data", "done"]),
            set(&[]),
            vec![
                EffectfulTransition::new(
                    "data",
                    EffectfulMatcher::Range {
                        start: '\0',
                        end: '\u{10FFFF}',
                    },
                    "data",
                )
                .with_effects(&["append_text(current)"]),
                EffectfulTransition::new("data", EffectfulMatcher::End, "done")
                    .with_effects(&["flush_text"])
                    .consuming(false),
            ],
            "data".to_string(),
            set(&["done"]),
        )
        .expect("range machine is valid")
    };
    assert_eq!(text_of(&tokens(machine(), input)), input);
}

/// CWE-252: a step the machine cannot take is an error to the caller, never a
/// shorter but successful result.
#[test]
fn cwe_252_a_refused_step_is_reported_not_swallowed() {
    // `a` is accepted; anything else has no transition, and neither has the
    // end of input unless `complete`.
    let machine = |complete: bool, effect: &str| {
        let mut transitions = vec![EffectfulTransition::new(
            "data",
            EffectfulMatcher::Event("a".to_string()),
            "data",
        )
        .with_effects(&[effect])];
        if complete {
            transitions.push(
                EffectfulTransition::new("data", EffectfulMatcher::End, "done").consuming(false),
            );
        }
        EffectfulStateMachine::new(
            set(&["data", "done"]),
            set(&["a", "b"]),
            transitions,
            "data".to_string(),
            set(&["done"]),
        )
        .expect("machine is valid")
    };

    let mut tokenizer = Tokenizer::new(machine(true, "append_text(current)"));
    assert!(matches!(
        tokenizer.push("aaab"),
        Err(TokenizerError::Machine(_))
    ));
    let mut tokenizer = Tokenizer::new(machine(true, "no_such_action"));
    assert!(matches!(
        tokenizer.push("a"),
        Err(TokenizerError::UnknownAction(_))
    ));
    let mut tokenizer = Tokenizer::new(machine(false, "append_text(current)"));
    tokenizer.push("aaa").expect("input is accepted");
    assert!(matches!(
        tokenizer.finish(),
        Err(TokenizerError::Machine(_))
    ));

    // Control: the same input, with the machine complete, succeeds.
    let mut tokenizer = Tokenizer::new(machine(true, "append_text(current)"));
    assert_eq!(tokenizer.push("aaa"), Ok(()));
    assert_eq!(tokenizer.finish(), Ok(()));
    assert_eq!(tokenizer.push("a"), Err(TokenizerError::AlreadyFinished));
}

/// CWE-209: an error names states, actions and at most the one character the
/// machine refused. It never repeats the input it was given.
#[test]
fn cwe_209_errors_hold_no_run_of_the_input() {
    const SECRET: &str = "hunter2-session-token";
    let strict = || {
        EffectfulStateMachine::new(
            set(&["data"]),
            set(&[]),
            vec![EffectfulTransition::new(
                "data",
                EffectfulMatcher::Range {
                    start: '-',
                    end: 'z',
                },
                "data",
            )
            .with_effects(&["append_text(current)"])],
            "data".to_string(),
            set(&[]),
        )
        .expect("machine is valid")
    };
    let refused = format!("{SECRET}{{{SECRET}");
    let mut errors = vec![Tokenizer::new(strict()).push(&refused)];
    let mut tokenizer = Tokenizer::new(strict());
    tokenizer.push(SECRET).expect("letters are accepted");
    errors.push(tokenizer.finish());
    errors.push(
        Tokenizer::new(buffer_machine(&["no_such_action"]))
            .with_initial_state("data")
            .and_then(|mut tokenizer| {
                tokenizer.push(SECRET)?;
                tokenizer.finish()
            }),
    );

    for error in errors {
        let error = error.expect_err("refused");
        let text = format!("{error} {error:?}");
        assert!(
            !text.contains("hunter") && !text.contains("token-"),
            "{text}"
        );
    }
}

/// CWE-409: a named reference may stand for two characters, but the output
/// stays within a small multiple of the input.
#[test]
fn cwe_409_character_references_do_not_amplify() {
    for name in ["&nGt;", "&fjlig;", "&NotEqualTilde;", "&lt;", "&zzz;"] {
        let input = name.repeat(20_000);
        let found = tokens(reference_machine(), &input);
        let output = text_of(&found).len();
        assert!(
            output > 0 && output <= input.len() * 2,
            "{name}: {output} bytes from {}",
            input.len()
        );
    }
}

/// CWE-130: the only length the API takes is the chunk's, which `&str`
/// carries. A length written in the page is just text.
#[test]
fn cwe_130_a_length_in_the_document_is_not_believed() {
    for declared in ["0", "1", "4294967295", "18446744073709551616"] {
        let input = format!("<a length={declared}>tail");
        let found = tokens(markup_machine(), &input);
        assert_eq!(text_of(&found), "tail", "{declared}");
        assert_eq!(found.len(), 3, "{declared}");
    }
}

/// Old runtime and new give the same tokens for `input`.
fn same_as_reference(input: &str, name: &str) {
    let mut old = v0::Tokenizer::new(markup_machine());
    old.push(input).expect("reference accepts");
    old.finish().expect("reference finishes");
    let mut new = Tokenizer::new(markup_machine());
    new.push(input).expect("input is accepted");
    new.finish().expect("end of input is accepted");
    assert_eq!(
        format!("{:?} {:?}", old.drain_tokens(), old.diagnostics()),
        format!("{:?} {:?}", new.drain_tokens(), new.diagnostics()),
        "{name}: {input:.80}"
    );
}

/// CWE-131: the places where an off-by-one would hide: the last ASCII column,
/// and the attribute counts where the duplicate check changes its method (8)
/// and its index is replaced (64).
#[test]
fn cwe_131_both_sides_of_every_table_boundary() {
    for code in [0x7E, 0x7F, 0x80, 0x81] {
        let ch = char::from_u32(code).expect("a character");
        same_as_reference(&format!("<{ch} {ch}={ch}{ch}>{ch}"), "dispatch column");
    }
    for count in [0, 1, 7, 8, 9, 63, 64, 65, 129] {
        let attributes: String = (0..count).map(|n| format!(" k{n}")).collect();
        same_as_reference(
            &format!("<a{attributes} k0><b{attributes} k0><c k0 k0>"),
            "attribute count",
        );
    }
}

/// CWE-436: two readers of one page must agree. This runtime reads every
/// hostile shape as the one it replaced did.
#[test]
fn cwe_436_hostile_documents_are_read_as_the_reference_reads_them() {
    for (name, input) in hostile_inputs(4_000) {
        same_as_reference(&input, name);
    }
}

/// CWE-682: there is no arithmetic on document values; numbers that would be
/// non-finite if parsed pass through as the text they are.
#[test]
fn cwe_682_non_finite_looking_values_stay_text() {
    let input = "<a w=NaN h=inf x=-0.0 y=1e308>";
    let found = tokens(markup_machine(), input);
    let Token::StartTag { attributes, .. } = &found[0] else {
        panic!("expected a start tag, found {found:?}");
    };
    let values: Vec<&str> = attributes.iter().map(|a| a.value.as_str()).collect();
    assert_eq!(values, ["NaN", "inf", "-0.0", "1e308"]);
}

/// CWE-776: a reference is expanded once. `&amp;lt;` is the text `&lt;`, not
/// `<`.
#[test]
fn cwe_776_a_character_reference_is_not_expanded_again() {
    let once = |input: &str| text_of(&tokens(reference_machine(), input));
    assert_eq!(once("&amp;lt;"), "&lt;");
    assert_eq!(once("&amp;amp;amp;amp;"), "&amp;amp;amp;");

    // Control: expanding until nothing changes does reach `<`.
    let mut text = "&amp;lt;".to_string();
    loop {
        let next = once(&text);
        if next == text {
            break;
        }
        text = next;
    }
    assert_eq!(text, "<");
}

/// CWE-843: an action meant for one kind of token must be refused on another,
/// whatever the order of the machine's states.
#[test]
fn cwe_843_an_action_on_the_wrong_token_is_a_typed_error() {
    let machine = |action: &str| {
        EffectfulStateMachine::new(
            set(&["data"]),
            set(&[]),
            vec![
                EffectfulTransition::new("data", EffectfulMatcher::Any, "data")
                    .with_effects(&[action]),
            ],
            "data".to_string(),
            set(&[]),
        )
        .expect("machine is valid")
    };
    for action in [
        "append_tag_name(current)",
        "mark_self_closing",
        "mark_force_quirks",
        "append_comment(current)",
        "append_doctype_name(current)",
    ] {
        let mut tokenizer = Tokenizer::new(machine(action));
        tokenizer.set_current_processing_instruction("a", "b");
        assert!(
            matches!(
                tokenizer.push("x"),
                Err(TokenizerError::InvalidCurrentToken {
                    actual: "processing-instruction",
                    ..
                })
            ),
            "{action}"
        );
    }
    // Control: on the token it is meant for, the action succeeds.
    let mut tokenizer = Tokenizer::new(machine("append_comment(current)"));
    tokenizer.set_current_comment("c");
    assert_eq!(tokenizer.push("x"), Ok(()));
}

/// The dependencies in `manifest` that ship (normal and build, in any table
/// form): the paths of the repository ones, and the names of any others.
fn shipped_dependencies(manifest: &str) -> (Vec<String>, Vec<String>) {
    let (mut paths, mut others) = (Vec::new(), Vec::new());
    let mut in_list = false;
    // `[dependencies.x]`: the name, until a `path` line is seen.
    let mut pending: Option<String> = None;
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            others.extend(pending.take());
            let header = header.trim_end_matches(']');
            let shipped = !header.contains("dev-dependencies");
            in_list = shipped && header.ends_with("dependencies");
            pending = header
                .rsplit_once("dependencies.")
                .filter(|_| shipped)
                .map(|(_, name)| name.to_string());
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = line
            .split_once("path = \"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(path, _)| path.to_string());
        if in_list {
            match path {
                Some(path) => paths.push(path),
                None => others.push(line.split(['=', ' ']).next().unwrap_or(line).to_string()),
            }
        } else if pending.is_some() {
            if let Some(path) = path {
                paths.push(path);
                pending = None;
            }
        }
    }
    others.extend(pending);
    (paths, others)
}

/// CWE-1104: everything that ships with the tokenizer is repository-owned.
#[test]
fn cwe_1104_the_library_ships_only_repository_crates() {
    let mut queue = vec![Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()];
    let mut visited = HashSet::new();
    while let Some(directory) = queue.pop() {
        let directory = directory.canonicalize().expect("a crate directory");
        if !visited.insert(directory.clone()) {
            continue;
        }
        let manifest = std::fs::read_to_string(directory.join("Cargo.toml")).expect("a manifest");
        let (paths, others) = shipped_dependencies(&manifest);
        assert_eq!(others, Vec::<String>::new(), "{}", directory.display());
        queue.extend(paths.iter().map(|path| directory.join(path)));
    }
    let names: Vec<_> = visited.iter().filter_map(|path| path.file_name()).collect();
    for reached in ["state-machine-tokenizer", "state-machine", "graph"] {
        assert!(names.iter().any(|name| *name == reached), "{names:?}");
    }

    // Negative control: registry dependencies in the less usual table forms
    // are found; a dev-dependency is not.
    let (paths, others) = shipped_dependencies(
        "[dependencies]\nb = { path = \"../b\" }\n\
         [target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n\
         [build-dependencies]\ncc = \"1\"\n\
         [dependencies.serde]\nversion = \"1\"\n\
         [dev-dependencies]\nregex = \"1\"\n",
    );
    assert_eq!(paths, ["../b"]);
    assert_eq!(others, ["libc", "cc", "serde"]);
}
