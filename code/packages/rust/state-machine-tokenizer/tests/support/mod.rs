//! Machines and inputs shared by the tokenizer's tests.

// Each test binary uses its own part of this module.
#![allow(dead_code, clippy::integer_division_remainder_used)]

use std::collections::HashSet;

use state_machine::{EffectfulMatcher, EffectfulStateMachine, EffectfulTransition};

/// A small deterministic generator (xorshift64*). Seeds are written in the
/// tests, so every run sees the same cases.
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % bound
    }
}

pub const INPUT_CHARS: &[char] = &[
    'a',
    'A',
    'b',
    'x',
    '<',
    '&',
    ';',
    '=',
    '-',
    '\r',
    '\n',
    ' ',
    '\0',
    '\u{7f}',
    'é',
    'İ',
    '\u{2603}',
    '\u{1F600}',
];

const STATES: &[&str] = &[
    "data",
    "s1",
    "s2",
    "script_data",
    "script_data_escaped_x",
    "bogus_comment",
    "done",
];

const ACTIONS: &[&str] = &[
    "append_text(current)",
    "append_text_replacement",
    "append_attribute_value_replacement",
    "flush_text",
    "emit_current_as_text",
    "create_start_tag",
    "create_end_tag",
    "create_comment",
    "convert_temporary_buffer_to_comment",
    "finalize_processing_instruction_target",
    "create_doctype",
    "append_tag_name(current)",
    "append_tag_name(current_lowercase)",
    "append_tag_name_replacement",
    "start_attribute",
    "append_attribute_name(current)",
    "append_attribute_name(current_lowercase)",
    "append_attribute_name_replacement",
    "append_attribute_value(current)",
    "commit_attribute",
    "commit_attribute_dedup",
    "mark_self_closing",
    "append_comment(current)",
    "append_comment(current_lowercase)",
    "append_comment_replacement",
    "append_processing_instruction_data(current)",
    "append_doctype_name(current)",
    "append_doctype_name(current_lowercase)",
    "append_doctype_name_replacement",
    "set_doctype_public_identifier_empty",
    "append_doctype_public_identifier(current)",
    "append_doctype_public_identifier_replacement",
    "set_doctype_system_identifier_empty",
    "append_doctype_system_identifier(current)",
    "append_doctype_system_identifier_replacement",
    "mark_force_quirks",
    "clear_temporary_buffer",
    "append_temporary_buffer(current)",
    "append_temporary_buffer(current_lowercase)",
    "append_temporary_buffer_to_text",
    "append_temporary_buffer_to_attribute_value",
    "append_numeric_character_reference_to_text",
    "append_numeric_character_reference_to_attribute_value",
    "append_named_character_reference_to_text",
    "append_named_character_reference_to_attribute_value",
    "append_named_character_reference_or_temporary_buffer_to_text",
    "append_named_character_reference_or_temporary_buffer_to_attribute_value",
    "recover_named_character_reference_to_text",
    "recover_named_character_reference_to_attribute_value",
    "discard_current_token",
    "switch_to_return_state",
    "switch_to_if_temporary_buffer_equals(xml, s1, s2)",
    "switch_to_if_temporary_buffer_equals(a, nowhere, nowhere)",
    "switch_to_if_temporary_buffer_equals(a, s1)",
    "emit_current_token",
    "emit_rcdata_end_tag_or_text",
    "emit_rcdata_end_tag_with_trailing_solidus_or_text",
    "emit_rcdata_end_tag_with_whitespace_or_text",
    "emit_rcdata_end_tag_with_attributes_or_text",
    "emit(EOF)",
    "set_return_state(s2)",
    "set_return_state(nowhere)",
    "switch_to(s1)",
    "switch_to(nowhere)",
    "append_text(lit)",
    "append_attribute_name(lit)",
    "append_attribute_value(lit)",
    "append_comment(lit)",
    "append_processing_instruction_data(lit)",
    "append_doctype_name(lit)",
    "append_doctype_public_identifier(lit)",
    "append_doctype_system_identifier(lit)",
    "append_temporary_buffer(&am)",
    "switch_to_if_appropriate_end_tag(s1, s2)",
    "switch_to_if_appropriate_end_tag(s1)",
    "parse_error_if_appropriate_end_tag(code)",
    "parse_error(code)",
    "not_an_action",
];

fn set(values: &[&str]) -> HashSet<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn matcher(rng: &mut Rng) -> EffectfulMatcher {
    match rng.below(9) {
        0 => EffectfulMatcher::Event("a".to_string()),
        1 => EffectfulMatcher::Event("é".to_string()),
        2 => EffectfulMatcher::OneOf("<&-".to_string()),
        3 => EffectfulMatcher::OneOf("x\u{2603}".to_string()),
        4 => EffectfulMatcher::Range {
            start: 'a',
            end: 'z',
        },
        5 => EffectfulMatcher::Range {
            start: '=',
            end: '\u{2603}',
        },
        6 => EffectfulMatcher::End,
        _ => EffectfulMatcher::Any,
    }
}

pub fn random_machine(rng: &mut Rng) -> EffectfulStateMachine {
    let used = &STATES[..2 + rng.below(STATES.len() - 1)];
    let mut states = set(used);
    states.insert("data".to_string());
    let mut transitions = Vec::new();
    for _ in 0..4 + rng.below(30) {
        let source = used[rng.below(used.len())];
        // Self-loops are common, so bulk runs are exercised.
        let target = if rng.below(2) == 0 {
            source
        } else {
            used[rng.below(used.len())]
        };
        let matcher = matcher(rng);
        let count = [0, 1, 1, 1, 2, 3][rng.below(6)];
        let effects: Vec<&str> = (0..count)
            .map(|_| ACTIONS[rng.below(ACTIONS.len())])
            .collect();
        let consume = matcher != EffectfulMatcher::End && rng.below(5) != 0;
        transitions.push(
            EffectfulTransition::new(source, matcher, target)
                .with_effects(&effects)
                .consuming(consume),
        );
    }
    EffectfulStateMachine::new(
        states,
        set(&["a", "é", "b"]),
        transitions,
        "data".to_string(),
        set(if used.len() > 2 { &used[2..3] } else { &[] }),
    )
    .expect("generated machine is valid")
}

/// Counts the work the tokenizer reports.
#[derive(Default)]
pub struct Work(pub usize);

impl state_machine_tokenizer::WorkMeter for Work {
    fn charge(&mut self, units: usize) {
        self.0 = self.0.saturating_add(units);
    }
}

/// A machine that copies all input into the temporary buffer and, at the end,
/// runs `at_end` on it.
pub fn buffer_machine(at_end: &[&str]) -> EffectfulStateMachine {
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

/// A small markup tokenizer in the shape of the HTML one: text, start tags
/// with attributes, comments opened by `<!`, and a diagnostic for NUL.
pub fn markup_machine() -> EffectfulStateMachine {
    let on = |ch: &str| EffectfulMatcher::Event(ch.to_string());
    let any = || EffectfulMatcher::Any;
    let t = |source: &str, matcher: EffectfulMatcher, target: &str, effects: &[&str]| {
        let consume = matcher != EffectfulMatcher::End;
        EffectfulTransition::new(source, matcher, target)
            .with_effects(effects)
            .consuming(consume)
    };
    let end = |source: &str| {
        t(
            source,
            EffectfulMatcher::End,
            "done",
            &["flush_text", "emit(EOF)"],
        )
    };
    let commit = "commit_attribute_dedup";
    let transitions = vec![
        t("data", on("<"), "tag_open", &["flush_text"]),
        t(
            "data",
            on("\0"),
            "data",
            &[
                "parse_error(unexpected-null-character)",
                "append_text(current)",
            ],
        ),
        t("data", any(), "data", &["append_text(current)"]),
        end("data"),
        t("tag_open", on("!"), "comment", &["create_comment"]),
        t(
            "tag_open",
            any(),
            "tag_name",
            &["create_start_tag", "append_tag_name(current_lowercase)"],
        ),
        end("tag_open"),
        t("tag_name", on(" "), "before_attribute", &[]),
        t("tag_name", on(">"), "data", &["emit_current_token"]),
        t(
            "tag_name",
            any(),
            "tag_name",
            &["append_tag_name(current_lowercase)"],
        ),
        end("tag_name"),
        t("before_attribute", on(" "), "before_attribute", &[]),
        t("before_attribute", on(">"), "data", &["emit_current_token"]),
        t(
            "before_attribute",
            any(),
            "attribute_name",
            &["start_attribute", "append_attribute_name(current)"],
        ),
        end("before_attribute"),
        t("attribute_name", on("="), "attribute_value", &[]),
        t("attribute_name", on(" "), "before_attribute", &[commit]),
        t(
            "attribute_name",
            on(">"),
            "data",
            &[commit, "emit_current_token"],
        ),
        t(
            "attribute_name",
            any(),
            "attribute_name",
            &["append_attribute_name(current)"],
        ),
        end("attribute_name"),
        t("attribute_value", on(" "), "before_attribute", &[commit]),
        t(
            "attribute_value",
            on(">"),
            "data",
            &[commit, "emit_current_token"],
        ),
        t(
            "attribute_value",
            any(),
            "attribute_value",
            &["append_attribute_value(current)"],
        ),
        end("attribute_value"),
        t("comment", on(">"), "data", &["emit_current_token"]),
        t("comment", any(), "comment", &["append_comment(current)"]),
        end("comment"),
    ];
    let states = set(&[
        "data",
        "tag_open",
        "tag_name",
        "before_attribute",
        "attribute_name",
        "attribute_value",
        "comment",
        "done",
    ]);
    EffectfulStateMachine::new(
        states,
        set(&["<", ">", "!", " ", "=", "\0"]),
        transitions,
        "data".to_string(),
        set(&["done"]),
    )
    .expect("markup machine is valid")
}

/// Hostile documents of about `bytes` bytes, by name.
pub fn hostile_inputs(bytes: usize) -> Vec<(&'static str, String)> {
    let repeat = |unit: &str| unit.repeat(bytes / unit.len());
    let mut distinct = String::from("<a");
    let mut n = 0usize;
    while distinct.len() < bytes {
        distinct.push_str(&format!(" a{n}"));
        n += 1;
    }
    distinct.push('>');
    // One tag with very many attributes, then many tags with enough
    // attributes to use the duplicate index again.
    let mut wide_then_many = distinct[..distinct[..bytes / 2].rfind(' ').unwrap_or(0)].to_string();
    wide_then_many.push('>');
    while wide_then_many.len() < bytes {
        wide_then_many.push_str("<b a b c d e f g h i j>");
    }
    vec![
        ("text", repeat("lorem ipsum ")),
        ("non-ascii text", repeat("é\u{2603}")),
        ("tags", repeat("<a>")),
        ("one long tag name", format!("<{}>", repeat("A"))),
        ("one long attribute value", format!("<a v={}>", repeat("x"))),
        ("one long comment", format!("<!{}>", repeat("-"))),
        ("unclosed tag", format!("<a {}", repeat("x "))),
        ("nul diagnostics", repeat("\0")),
        ("duplicate attributes", format!("<a{}>", repeat(" d"))),
        ("distinct attributes", distinct),
        ("wide tag then many tags", wide_then_many),
    ]
}
