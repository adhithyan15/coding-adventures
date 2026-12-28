//! # state-machine-markup-serializer
//!
//! State Machine Markup serialization for typed state-machine definitions.
//!
//! The core `state-machine` crate owns executable automata and a neutral
//! `StateMachineDefinition` data model.  This crate owns one file-format
//! concern: turning that typed definition into deterministic State Machine
//! Markup text.  Keeping the writer here prevents the runtime automata layer
//! from growing TOML, JSON, SCXML, or source-code output responsibilities.

use state_machine::{
    MachineKind, MatcherDefinition, StateMachineDefinition, TransitionDefinition, ANY_INPUT,
    END_INPUT,
};

/// The current State Machine Markup document version.
pub const STATE_MACHINE_MARKUP_FORMAT: &str = "state-machine/v1";

/// Convenience extension trait for serializing typed definitions.
pub trait StateMachineMarkupSerializer {
    /// Render this definition as deterministic TOML-compatible
    /// `.states.toml` text.
    fn to_states_toml(&self) -> String;
}

impl StateMachineMarkupSerializer for StateMachineDefinition {
    fn to_states_toml(&self) -> String {
        to_states_toml(self)
    }
}

/// Render a typed state-machine definition as State Machine Markup v1.
pub fn to_states_toml(definition: &StateMachineDefinition) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "format = {}",
        toml_string(STATE_MACHINE_MARKUP_FORMAT)
    ));
    lines.push(format!("name = {}", toml_string(&definition.name)));
    if let Some(version) = &definition.version {
        lines.push(format!("version = {}", toml_string(version)));
    }
    if let Some(profile) = &definition.profile {
        lines.push(format!("profile = {}", toml_string(profile)));
    }
    lines.push(format!("kind = {}", toml_string(definition.kind.as_str())));
    if let Some(runtime_min) = &definition.runtime_min {
        lines.push(format!("runtime_min = {}", toml_string(runtime_min)));
    }
    if let Some(initial) = &definition.initial {
        lines.push(format!("initial = {}", toml_string(initial)));
    }
    if let Some(done) = &definition.done {
        lines.push(format!("done = {}", toml_string(done)));
    }
    if !definition.alphabet.is_empty() {
        lines.push(format!("alphabet = {}", toml_array(&definition.alphabet)));
    }
    if !definition.stack_alphabet.is_empty() {
        lines.push(format!(
            "stack_alphabet = {}",
            toml_array(&definition.stack_alphabet)
        ));
    }
    if let Some(initial_stack) = &definition.initial_stack {
        lines.push(format!("initial_stack = {}", toml_string(initial_stack)));
    }

    if !definition.includes.is_empty() {
        lines.push(format!("includes = {}", toml_array(&definition.includes)));
    }

    // Lexer-profile declarations, in the order they were declared.
    for token in &definition.tokens {
        lines.push(String::new());
        lines.push("[[tokens]]".to_string());
        lines.push(format!("name = {}", toml_string(&token.name)));
        if !token.fields.is_empty() {
            lines.push(format!("fields = {}", toml_array(&token.fields)));
        }
    }
    for input in &definition.inputs {
        lines.push(String::new());
        lines.push("[[inputs]]".to_string());
        lines.push(format!("id = {}", toml_string(&input.id)));
        lines.push(format!("matcher = {}", toml_matcher(&input.matcher)));
    }
    for register in &definition.registers {
        lines.push(String::new());
        lines.push("[[registers]]".to_string());
        lines.push(format!("id = {}", toml_string(&register.id)));
        lines.push(format!("type = {}", toml_string(&register.type_name)));
    }

    // Guard declarations. Dropping these (or the `guard` on a transition below)
    // would turn a guarded edge into an unconditional one after a round trip,
    // because the importer can only refuse a guard it can see.
    let mut guards = definition.guards.clone();
    guards.sort_by(|a, b| a.id.cmp(&b.id));
    for guard in guards {
        lines.push(String::new());
        lines.push("[[guards]]".to_string());
        lines.push(format!("id = {}", toml_string(&guard.id)));
    }

    for fixture in &definition.fixtures {
        lines.push(String::new());
        lines.push("[[fixtures]]".to_string());
        lines.push(format!("name = {}", toml_string(&fixture.name)));
        lines.push(format!("input = {}", toml_string(&fixture.input)));
        if !fixture.tokens.is_empty() {
            lines.push(format!("tokens = {}", toml_array(&fixture.tokens)));
        }
    }

    let mut states = definition.states.clone();
    states.sort_by(|a, b| a.id.cmp(&b.id));
    for state in states {
        lines.push(String::new());
        lines.push("[[states]]".to_string());
        lines.push(format!("id = {}", toml_string(&state.id)));
        if state.initial {
            lines.push("initial = true".to_string());
        }
        if state.accepting {
            lines.push("accepting = true".to_string());
        }
        if state.final_state {
            lines.push("final = true".to_string());
        }
        if state.external_entry {
            lines.push("external_entry = true".to_string());
        }
    }

    let mut transitions = definition.transitions.clone();
    // A transducer tries its transitions in source order and takes the first
    // that fires (F08, "Transition Tables"), so that order is part of the
    // machine's meaning. Sorting could move an unguarded fallback ahead of a
    // guarded edge and leave the guard dead. The other kinds have no such
    // precedence and are sorted for canonical output.
    if definition.kind != MachineKind::Transducer {
        transitions.sort_by(|a, b| {
            (
                &a.from,
                a.on.as_deref().unwrap_or(""),
                &a.to,
                &a.stack_pop,
                &a.stack_push,
                &a.actions,
                a.consume,
            )
                .cmp(&(
                    &b.from,
                    b.on.as_deref().unwrap_or(""),
                    &b.to,
                    &b.stack_pop,
                    &b.stack_push,
                    &b.actions,
                    b.consume,
                ))
        });
    }
    for transition in transitions {
        lines.push(String::new());
        lines.push("[[transitions]]".to_string());
        lines.push(format!("from = {}", toml_string(&transition.from)));
        if definition.kind != MachineKind::Transducer && transition.matcher.is_some() {
            lines.push(format!("on = {}", toml_string(UNREADABLE_EVENT)));
        } else {
            if !event_is_redundant(&transition) {
                // An epsilon move gets its own field, so that the event named
                // "epsilon" keeps `on = "epsilon"` and the two never merge.
                lines.push(match &transition.on {
                    Some(event) => format!("on = {}", toml_string(event)),
                    None => "epsilon = true".to_string(),
                });
            }
            if let Some(matcher) = &transition.matcher {
                lines.push(format!("matcher = {}", toml_matcher(matcher)));
            }
        }
        if transition.to.len() == 1 {
            lines.push(format!("to = {}", toml_string(&transition.to[0])));
        } else {
            lines.push(format!("to = {}", toml_array(&transition.to)));
        }
        if let Some(guard) = &transition.guard {
            lines.push(format!("guard = {}", toml_string(guard)));
        }
        if let Some(stack_pop) = &transition.stack_pop {
            lines.push(format!("stack_pop = {}", toml_string(stack_pop)));
        }
        if !transition.stack_push.is_empty() || transition.stack_pop.is_some() {
            lines.push(format!(
                "stack_push = {}",
                toml_array(&transition.stack_push)
            ));
        }
        if !transition.actions.is_empty() {
            lines.push(format!("actions = {}", toml_array(&transition.actions)));
        }
        if !transition.consume {
            lines.push("consume = false".to_string());
        }
    }

    lines.push(String::new());
    lines.join("\n")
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

/// A matcher as the one-key inline table the deserializer reads.
fn toml_matcher(matcher: &MatcherDefinition) -> String {
    let (key, value) = match matcher {
        MatcherDefinition::Literal(value) => ("literal", toml_string(value)),
        MatcherDefinition::Eof => ("eof", "true".to_string()),
        MatcherDefinition::Anything => ("anything", "true".to_string()),
        MatcherDefinition::Class(id) => ("class", toml_string(id)),
        MatcherDefinition::OneOf(values) => ("one_of", toml_string(values)),
        MatcherDefinition::Range { start, end } => (
            "range",
            format!("[{}, {}]", toml_string(start), toml_string(end)),
        ),
        MatcherDefinition::AnyOfClasses(ids) => ("any_of_classes", toml_array(ids)),
        MatcherDefinition::Lookahead(inner) => ("lookahead", toml_matcher(inner)),
    };
    format!("{{ {key} = {value} }}")
}

fn toml_array(values: &[String]) -> String {
    let parts: Vec<String> = values.iter().map(|value| toml_string(value)).collect();
    format!("[{}]", parts.join(", "))
}

fn toml_string(value: &str) -> String {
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
