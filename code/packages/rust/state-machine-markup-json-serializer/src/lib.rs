//! # state-machine-markup-json-serializer
//!
//! Canonical JSON serialization for typed state-machine definitions.
//!
//! The core `state-machine` crate owns executable automata and the neutral
//! `StateMachineDefinition` model. This crate owns one narrow write concern:
//! turning that typed model into deterministic `.states.json` text for build
//! tools and source compiler snapshots. Keeping the writer here preserves the
//! format-agnostic runtime boundary and leaves JSON parsing to a separate,
//! defensive deserializer package.

use state_machine::{
    MachineKind, MatcherDefinition, StateMachineDefinition, TransitionDefinition, ANY_INPUT,
    END_INPUT,
};

/// The current State Machine Markup document version.
pub const STATE_MACHINE_MARKUP_FORMAT: &str = "state-machine/v1";

/// Convenience extension trait for serializing typed definitions.
pub trait StateMachineJsonSerializer {
    /// Render this definition as deterministic `.states.json` text.
    fn to_states_json(&self) -> String;
}

impl StateMachineJsonSerializer for StateMachineDefinition {
    fn to_states_json(&self) -> String {
        to_states_json(self)
    }
}

/// Render a typed state-machine definition as canonical State Machine Markup
/// JSON. The writer only emits trusted typed data; reading JSON is deliberately
/// a separate package because that path must enforce input limits and perform
/// validation before constructing a definition.
pub fn to_states_json(definition: &StateMachineDefinition) -> String {
    let mut fields = Vec::new();
    fields.push(json_property(
        "format",
        json_string(STATE_MACHINE_MARKUP_FORMAT),
    ));
    fields.push(json_property("name", json_string(&definition.name)));
    if let Some(version) = &definition.version {
        fields.push(json_property("version", json_string(version)));
    }
    if let Some(profile) = &definition.profile {
        fields.push(json_property("profile", json_string(profile)));
    }
    fields.push(json_property("kind", json_string(definition.kind.as_str())));
    if let Some(runtime_min) = &definition.runtime_min {
        fields.push(json_property("runtime_min", json_string(runtime_min)));
    }
    if let Some(initial) = &definition.initial {
        fields.push(json_property("initial", json_string(initial)));
    }
    if let Some(done) = &definition.done {
        fields.push(json_property("done", json_string(done)));
    }
    if !definition.alphabet.is_empty() {
        fields.push(json_property(
            "alphabet",
            json_array(&sorted_strings(&definition.alphabet)),
        ));
    }
    if !definition.stack_alphabet.is_empty() {
        fields.push(json_property(
            "stack_alphabet",
            json_array(&sorted_strings(&definition.stack_alphabet)),
        ));
    }
    if let Some(initial_stack) = &definition.initial_stack {
        fields.push(json_property("initial_stack", json_string(initial_stack)));
    }
    if !definition.includes.is_empty() {
        fields.push(json_property("includes", json_array(&definition.includes)));
    }
    push_profile_declarations(&mut fields, definition);
    // Guard declarations. Dropping these (or a transition's `guard`) would turn
    // a guarded edge into an unconditional one after a round trip, because the
    // importer can only refuse a guard it can see.
    if !definition.guards.is_empty() {
        fields.push(json_property("guards", json_guard_array(definition)));
    }
    if !definition.fixtures.is_empty() {
        let fixtures = definition.fixtures.iter().map(|fixture| {
            let mut entry = vec![
                json_property("name", json_string(&fixture.name)),
                json_property("input", json_string(&fixture.input)),
            ];
            if !fixture.tokens.is_empty() {
                entry.push(json_property("tokens", json_array(&fixture.tokens)));
            }
            entry
        });
        fields.push(json_property("fixtures", json_objects(fixtures)));
    }
    fields.push(json_property("states", json_state_array(definition)));
    fields.push(json_property(
        "transitions",
        json_transition_array(definition),
    ));

    let mut lines = Vec::new();
    lines.push("{".to_string());
    for (index, field) in fields.iter().enumerate() {
        let comma = if index + 1 == fields.len() { "" } else { "," };
        lines.push(format!("  {field}{comma}"));
    }
    lines.push("}".to_string());
    lines.push(String::new());
    lines.join("\n")
}

/// Lexer-profile declarations, in the order they were declared.
fn push_profile_declarations(fields: &mut Vec<String>, definition: &StateMachineDefinition) {
    if !definition.tokens.is_empty() {
        let tokens = definition.tokens.iter().map(|token| {
            let mut entry = vec![json_property("name", json_string(&token.name))];
            if !token.fields.is_empty() {
                entry.push(json_property("fields", json_array(&token.fields)));
            }
            entry
        });
        fields.push(json_property("tokens", json_objects(tokens)));
    }
    if !definition.inputs.is_empty() {
        let inputs = definition.inputs.iter().map(|input| {
            vec![
                json_property("id", json_string(&input.id)),
                json_property("matcher", json_matcher(&input.matcher)),
            ]
        });
        fields.push(json_property("inputs", json_objects(inputs)));
    }
    if !definition.registers.is_empty() {
        let registers = definition.registers.iter().map(|register| {
            vec![
                json_property("id", json_string(&register.id)),
                json_property("type", json_string(&register.type_name)),
            ]
        });
        fields.push(json_property("registers", json_objects(registers)));
    }
}

/// A one-line array of objects, each given as its already-rendered properties.
fn json_objects(objects: impl Iterator<Item = Vec<String>>) -> String {
    let parts: Vec<String> = objects
        .map(|properties| format!("{{{}}}", properties.join(", ")))
        .collect();
    format!("[{}]", parts.join(", "))
}

/// Whether a transition's `matcher` already says everything, so `on` must not
/// be written. A document may carry one or the other, never both.
///
/// `to_definition` fills both, with `on` as a coarse label: a `range` or
/// `one_of` edge is labelled `$any`. Writing that label instead of the matcher
/// would let the edge accept any input. A label that is not the one derived
/// from the matcher is a contradiction; it is written too, so that reading the
/// document fails instead of one of the two being silently chosen.
fn event_is_redundant(transition: &TransitionDefinition) -> bool {
    let Some(matcher) = &transition.matcher else {
        return false;
    };
    let Some(on) = &transition.on else {
        return true;
    };
    match matcher {
        MatcherDefinition::Literal(value) => on == value,
        MatcherDefinition::OneOf(_)
        | MatcherDefinition::Range { .. }
        | MatcherDefinition::Anything => on == ANY_INPUT,
        MatcherDefinition::Eof => on == END_INPUT,
        _ => false,
    }
}

/// Stands in for the event of a transition no document can express: a DFA, NFA
/// or PDA edge that carries a `matcher`. Only transducers have matchers, so the
/// writer emits `on` alone for the other kinds. Leaving the edge without an
/// event would turn it into an epsilon move, and picking one would be a guess.
/// No alphabet may hold an empty symbol, so reading the document fails.
const UNREADABLE_EVENT: &str = "";

/// A matcher as the one-key object the deserializer reads.
fn json_matcher(matcher: &MatcherDefinition) -> String {
    let (key, value) = match matcher {
        MatcherDefinition::Literal(value) => ("literal", json_string(value)),
        MatcherDefinition::Eof => ("eof", "true".to_string()),
        MatcherDefinition::Anything => ("anything", "true".to_string()),
        MatcherDefinition::Class(id) => ("class", json_string(id)),
        MatcherDefinition::OneOf(values) => ("one_of", json_string(values)),
        MatcherDefinition::Range { start, end } => (
            "range",
            format!("[{}, {}]", json_string(start), json_string(end)),
        ),
        MatcherDefinition::AnyOfClasses(ids) => ("any_of_classes", json_array(ids)),
        MatcherDefinition::Lookahead(inner) => ("lookahead", json_matcher(inner)),
    };
    format!("{{{}}}", json_property(key, value))
}

fn json_guard_array(definition: &StateMachineDefinition) -> String {
    let ids: Vec<String> = definition
        .guards
        .iter()
        .map(|guard| guard.id.clone())
        .collect();
    let objects: Vec<String> = sorted_strings(&ids)
        .iter()
        .map(|id| format!("{{{}}}", json_property("id", json_string(id))))
        .collect();
    format!("[{}]", objects.join(", "))
}

fn json_state_array(definition: &StateMachineDefinition) -> String {
    let mut states = definition.states.clone();
    states.sort_by(|a, b| a.id.cmp(&b.id));

    if states.is_empty() {
        return "[]".to_string();
    }

    let mut lines = Vec::new();
    lines.push("[".to_string());
    for (index, state) in states.iter().enumerate() {
        let mut fields = Vec::new();
        fields.push(json_property("id", json_string(&state.id)));
        if state.initial {
            fields.push(json_property("initial", "true".to_string()));
        }
        if state.accepting {
            fields.push(json_property("accepting", "true".to_string()));
        }
        if state.final_state {
            fields.push(json_property("final", "true".to_string()));
        }
        if state.external_entry {
            fields.push(json_property("external_entry", "true".to_string()));
        }
        let comma = if index + 1 == states.len() { "" } else { "," };
        lines.push(format!("    {{{}}}{comma}", fields.join(", ")));
    }
    lines.push("  ]".to_string());
    lines.join("\n")
}

fn json_transition_array(definition: &StateMachineDefinition) -> String {
    let mut transitions: Vec<JsonTransition> = definition
        .transitions
        .iter()
        .map(|transition| JsonTransition::from_definition(&definition.kind, transition))
        .collect();
    // A transducer tries its transitions in source order and takes the first
    // that fires (F08, "Transition Tables"), so that order is part of the
    // machine's meaning. Sorting could move an unguarded fallback ahead of a
    // guarded edge and leave the guard dead. The other kinds have no such
    // precedence and are sorted for canonical output.
    if definition.kind != MachineKind::Transducer {
        transitions.sort_by(|left, right| {
            (
                &left.from,
                &left.on_sort,
                &left.to,
                &left.stack_pop,
                &left.stack_push,
                &left.actions,
                left.consume,
            )
                .cmp(&(
                    &right.from,
                    &right.on_sort,
                    &right.to,
                    &right.stack_pop,
                    &right.stack_push,
                    &right.actions,
                    right.consume,
                ))
        });
    }

    if transitions.is_empty() {
        return "[]".to_string();
    }

    let mut lines = Vec::new();
    lines.push("[".to_string());
    for (index, transition) in transitions.iter().enumerate() {
        let mut fields = Vec::new();
        fields.push(json_property("from", json_string(&transition.from)));
        if transition.write_on {
            fields.push(json_property("on", json_event(&transition.on)));
        }
        if let Some(matcher) = &transition.matcher {
            fields.push(json_property("matcher", json_matcher(matcher)));
        }
        if transition.to.len() == 1 {
            fields.push(json_property("to", json_string(&transition.to[0])));
        } else {
            fields.push(json_property("to", json_array(&transition.to)));
        }
        if let Some(guard) = &transition.guard {
            fields.push(json_property("guard", json_string(guard)));
        }
        if let Some(stack_pop) = &transition.stack_pop {
            fields.push(json_property("stack_pop", json_string(stack_pop)));
        }
        if !transition.stack_push.is_empty() || transition.stack_pop.is_some() {
            fields.push(json_property(
                "stack_push",
                json_array(&transition.stack_push),
            ));
        }
        if !transition.actions.is_empty() {
            fields.push(json_property("actions", json_array(&transition.actions)));
        }
        if !transition.consume {
            fields.push(json_property("consume", "false".to_string()));
        }
        let comma = if index + 1 == transitions.len() {
            ""
        } else {
            ","
        };
        lines.push(format!("    {{{}}}{comma}", fields.join(", ")));
    }
    lines.push("  ]".to_string());
    lines.join("\n")
}

struct JsonTransition {
    from: String,
    on: Option<String>,
    on_sort: String,
    write_on: bool,
    matcher: Option<MatcherDefinition>,
    to: Vec<String>,
    guard: Option<String>,
    stack_pop: Option<String>,
    stack_push: Vec<String>,
    actions: Vec<String>,
    consume: bool,
}

impl JsonTransition {
    fn from_definition(kind: &MachineKind, transition: &TransitionDefinition) -> Self {
        let mut to = transition.to.clone();
        if to.len() > 1 {
            to.sort();
        }

        // Only a transducer may write a matcher (see `UNREADABLE_EVENT`).
        let unreadable = *kind != MachineKind::Transducer && transition.matcher.is_some();
        let (on, matcher) = if unreadable {
            (Some(UNREADABLE_EVENT.to_string()), None)
        } else {
            (transition.on.clone(), transition.matcher.clone())
        };

        Self {
            from: transition.from.clone(),
            on,
            on_sort: transition.on.clone().unwrap_or_default(),
            write_on: unreadable || !event_is_redundant(transition),
            matcher,
            to,
            guard: transition.guard.clone(),
            stack_pop: transition.stack_pop.clone(),
            stack_push: transition.stack_push.clone(),
            actions: transition.actions.clone(),
            consume: transition.consume,
        }
    }
}

fn json_event(event: &Option<String>) -> String {
    match event {
        Some(event) => json_string(event),
        None => "null".to_string(),
    }
}

fn sorted_strings(values: &[String]) -> Vec<String> {
    let mut sorted = values.to_vec();
    sorted.sort();
    sorted
}

fn json_property(name: &str, value: String) -> String {
    format!("{}: {value}", json_string(name))
}

fn json_array(values: &[String]) -> String {
    let parts: Vec<String> = values.iter().map(|value| json_string(value)).collect();
    format!("[{}]", parts.join(", "))
}

fn json_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04X}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
