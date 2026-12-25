//! Checks and diagrams for transducer definitions (spec F01, "Checks").
//!
//! A control machine is only as good as its definition is complete. These
//! functions read a [`StateMachineDefinition`] and answer three questions a
//! reviewer would otherwise answer by eye:
//!
//! | question | finding when the answer is no |
//! |---|---|
//! | is every (state, event) pair decided? | `UnhandledPair`, `GuardedWithoutFallback` |
//! | can every state be entered, and finished from? | `Unreachable`, `NoPathToFinal` |
//! | is every name declared and used? | `UndeclaredGuard`, `UnusedGuard`, `BadName` |
//!
//! They also draw the machine, so the picture in a README cannot drift.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::definitions::{MatcherDefinition, StateMachineDefinition, TransitionDefinition};
use crate::transducer::ANY_INPUT;

pub use crate::names::is_identifier;

/// One thing wrong with a definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// Neither a transition nor a refusal.
    UnhandledPair { state: String, event: String },
    /// Both a transition and a refusal, or the refusal listed twice.
    RefusedAndHandled { state: String, event: String },
    /// The last transition of the pair has a guard, so all may fail.
    GuardedWithoutFallback { state: String, event: String },
    /// A transition after an unguarded one can never be taken.
    ShadowedTransition { state: String, event: String },
    /// No path from the initial state.
    Unreachable { state: String },
    /// A non-final state from which no final state can be reached.
    NoPathToFinal { state: String },
    /// A transition names a guard that `guards` does not declare.
    UndeclaredGuard { guard: String },
    /// A declared guard no transition names.
    UnusedGuard { guard: String },
    /// A machine, state, event, guard or effect name outside the grammar of
    /// [`crate::names`].
    BadName { name: String },
    /// A transition or refusal mentions a state or event that does not exist.
    UnknownSymbol { name: String },
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnhandledPair { state, event } => {
                write!(f, "no transition or refusal for {state} on {event}")
            }
            Self::RefusedAndHandled { state, event } => {
                write!(f, "{state} on {event} is refused twice or also handled")
            }
            Self::GuardedWithoutFallback { state, event } => {
                write!(
                    f,
                    "every transition for {state} on {event} can be guarded off"
                )
            }
            Self::ShadowedTransition { state, event } => {
                write!(f, "a transition for {state} on {event} can never be taken")
            }
            Self::Unreachable { state } => write!(f, "state {state} is unreachable"),
            Self::NoPathToFinal { state } => {
                write!(f, "no final state can be reached from {state}")
            }
            Self::UndeclaredGuard { guard } => write!(f, "guard {guard} is not declared"),
            Self::UnusedGuard { guard } => write!(f, "guard {guard} is declared and unused"),
            // Debug form: the name is hostile text and this line reaches logs.
            Self::BadName { name } => write!(f, "{name:?} is not an identifier"),
            Self::UnknownSymbol { name } => write!(f, "`{name}` is not a state or event"),
        }
    }
}

/// Whether the transition can be taken on the alphabet event.
fn covers(transition: &TransitionDefinition, event: &str) -> bool {
    let single = event.chars().count() == 1;
    match &transition.matcher {
        Some(MatcherDefinition::Anything) => true,
        Some(MatcherDefinition::Literal(value)) => value == event,
        Some(MatcherDefinition::OneOf(values)) => single && values.contains(event),
        Some(MatcherDefinition::Range { start, end }) => {
            single && start.as_str() <= event && event <= end.as_str()
        }
        Some(_) => false,
        None => transition
            .on
            .as_deref()
            .is_some_and(|on| on == event || on == ANY_INPUT),
    }
}

/// States reachable from `start` along `edges`.
fn walk<'a>(start: &[&'a str], edges: &BTreeMap<&'a str, Vec<&'a str>>) -> BTreeSet<&'a str> {
    let mut seen: BTreeSet<&str> = start.iter().copied().collect();
    let mut todo: Vec<&str> = start.to_vec();
    while let Some(state) = todo.pop() {
        for next in edges.get(state).into_iter().flatten().copied() {
            if seen.insert(next) {
                todo.push(next);
            }
        }
    }
    seen
}

/// Exhaustiveness, reachability and closedness. An empty list is a pass.
pub fn check(definition: &StateMachineDefinition) -> Vec<Finding> {
    let mut findings = Vec::new();
    let states: BTreeSet<&str> = definition.states.iter().map(|s| s.id.as_str()).collect();
    let events: BTreeSet<&str> = definition.alphabet.iter().map(String::as_str).collect();

    // Names that must exist.
    let mut unknown = BTreeSet::new();
    for transition in &definition.transitions {
        for state in std::iter::once(&transition.from).chain(&transition.to) {
            if !states.contains(state.as_str()) {
                unknown.insert(state.clone());
            }
        }
    }
    for refusal in &definition.refusals {
        if !states.contains(refusal.from.as_str()) {
            unknown.insert(refusal.from.clone());
        }
        if !events.contains(refusal.on.as_str()) {
            unknown.insert(refusal.on.clone());
        }
    }
    match &definition.initial {
        Some(initial) if states.contains(initial.as_str()) => {}
        other => {
            unknown.insert(other.clone().unwrap_or_default());
        }
    }
    findings.extend(
        unknown
            .into_iter()
            .map(|name| Finding::UnknownSymbol { name }),
    );

    // Exhaustive.
    for &state in &states {
        for &event in &events {
            let rows: Vec<&TransitionDefinition> = definition
                .transitions
                .iter()
                .filter(|t| t.from == state && covers(t, event))
                .collect();
            let refused = definition
                .refusals
                .iter()
                .filter(|r| r.from == state && r.on == event)
                .count();
            let pair = || (state.to_string(), event.to_string());
            let (state, event) = pair();
            if refused > 1 || (refused == 1 && !rows.is_empty()) {
                findings.push(Finding::RefusedAndHandled { state, event });
            } else if rows.is_empty() {
                if refused == 0 {
                    findings.push(Finding::UnhandledPair { state, event });
                }
            } else if rows.last().is_some_and(|t| t.guard.is_some()) {
                findings.push(Finding::GuardedWithoutFallback { state, event });
            }
            if rows.iter().rev().skip(1).any(|t| t.guard.is_none()) {
                let (state, event) = pair();
                findings.push(Finding::ShadowedTransition { state, event });
            }
        }
    }

    // Reachable.
    let mut forward: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut backward: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for transition in &definition.transitions {
        for to in &transition.to {
            forward
                .entry(transition.from.as_str())
                .or_default()
                .push(to.as_str());
            backward
                .entry(to.as_str())
                .or_default()
                .push(transition.from.as_str());
        }
    }
    let initial: Vec<&str> = definition.initial.as_deref().into_iter().collect();
    let finals: Vec<&str> = definition
        .states
        .iter()
        .filter(|s| s.final_state || s.accepting)
        .map(|s| s.id.as_str())
        .collect();
    let entered = walk(&initial, &forward);
    let finishing = walk(&finals, &backward);
    for &state in &states {
        if !entered.contains(state) {
            findings.push(Finding::Unreachable {
                state: state.to_string(),
            });
        }
        if !finishing.contains(state) {
            findings.push(Finding::NoPathToFinal {
                state: state.to_string(),
            });
        }
    }

    // Closed.
    let declared: BTreeSet<&str> = definition.guards.iter().map(|g| g.id.as_str()).collect();
    let used: BTreeSet<&str> = definition
        .transitions
        .iter()
        .filter_map(|t| t.guard.as_deref())
        .collect();
    findings.extend(
        used.difference(&declared)
            .map(|g| Finding::UndeclaredGuard {
                guard: g.to_string(),
            }),
    );
    findings.extend(declared.difference(&used).map(|g| Finding::UnusedGuard {
        guard: g.to_string(),
    }));
    let mut names: BTreeSet<&str> = declared.union(&used).copied().collect();
    names.insert(&definition.name);
    names.extend(&states);
    names.extend(&events);
    for transition in &definition.transitions {
        names.extend(transition.actions.iter().map(String::as_str));
    }
    findings.extend(
        names
            .into_iter()
            .filter(|name| !is_identifier(name))
            .map(|name| Finding::BadName {
                name: name.to_string(),
            }),
    );
    findings
}

/// One edge label: `event [guard] / effect, effect`.
fn label(transition: &TransitionDefinition) -> String {
    let mut text = transition.on.clone().unwrap_or_else(|| "match".to_string());
    if let Some(guard) = &transition.guard {
        text.push_str(&format!(" [{guard}]"));
    }
    if !transition.actions.is_empty() {
        text.push_str(&format!(" / {}", transition.actions.join(", ")));
    }
    text
}

/// Keeps a label on one line and out of the diagram syntax.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '"' | ':' | ';' | '\\' | '\n' | '\r' => ' ',
            c => c,
        })
        .collect()
}

/// States, then edges, in a stable order: rows of one pair keep priority order.
fn edges(definition: &StateMachineDefinition) -> Vec<&TransitionDefinition> {
    let mut edges: Vec<&TransitionDefinition> = definition.transitions.iter().collect();
    edges.sort_by(|a, b| (&a.from, &a.on).cmp(&(&b.from, &b.on)));
    edges
}

/// A Mermaid `stateDiagram-v2`, which GitHub renders inside a README.
/// Refused pairs are not drawn.
///
/// # Panics
///
/// If a `control/v1` definition has a name outside [`crate::names`]: the
/// readers refuse such a definition, so this is a hand-built one, and drawing
/// it could break out of the Markdown block.
pub fn to_mermaid(definition: &StateMachineDefinition) -> String {
    if definition.profile.as_deref() == Some("control/v1") {
        let bad = check(definition)
            .into_iter()
            .find(|finding| matches!(finding, Finding::BadName { .. }));
        assert!(bad.is_none(), "{bad:?}");
    }
    let mut out = String::from("stateDiagram-v2\n");
    // State ids may contain `-`, which Mermaid ids may not.
    let id = |name: &str| name.replace('-', "_");
    let mut states: Vec<_> = definition.states.iter().collect();
    states.sort_by(|a, b| a.id.cmp(&b.id));
    for state in &states {
        out.push_str(&format!(
            "    state \"{}\" as {}\n",
            state.id,
            id(&state.id)
        ));
    }
    if let Some(initial) = &definition.initial {
        out.push_str(&format!("    [*] --> {}\n", id(initial)));
    }
    for t in edges(definition) {
        for to in &t.to {
            out.push_str(&format!(
                "    {} --> {} : {}\n",
                id(&t.from),
                id(to),
                clean(&label(t))
            ));
        }
    }
    for state in states.iter().filter(|s| s.final_state || s.accepting) {
        out.push_str(&format!("    {} --> [*]\n", id(&state.id)));
    }
    out
}

/// A Graphviz `digraph`, like the DFA and NFA exports.
pub fn to_dot(definition: &StateMachineDefinition) -> String {
    let mut out = String::from("digraph transducer {\n    rankdir=LR;\n");
    out.push_str("    __start [shape=point];\n");
    let mut states: Vec<_> = definition.states.iter().collect();
    states.sort_by(|a, b| a.id.cmp(&b.id));
    for state in states {
        let shape = if state.final_state || state.accepting {
            "doublecircle"
        } else {
            "circle"
        };
        out.push_str(&format!("    \"{}\" [shape={shape}];\n", clean(&state.id)));
    }
    if let Some(initial) = &definition.initial {
        out.push_str(&format!("    __start -> \"{}\";\n", clean(initial)));
    }
    for t in edges(definition) {
        for to in &t.to {
            out.push_str(&format!(
                "    \"{}\" -> \"{}\" [label=\"{}\"];\n",
                clean(&t.from),
                clean(to),
                clean(&label(t))
            ));
        }
    }
    out.push_str("}\n");
    out
}

/// The block a document should carry for this definition's diagram.
pub fn diagram_block(definition: &StateMachineDefinition) -> String {
    format!(
        "<!-- state-diagram:{} -->\n```mermaid\n{}```\n<!-- /state-diagram -->\n",
        definition.name,
        to_mermaid(definition)
    )
}

/// Whether `document` embeds the diagram of `definition` exactly. A document
/// without the block is not current. Line endings may be CRLF.
pub fn diagram_is_current(document: &str, definition: &StateMachineDefinition) -> bool {
    document
        .replace("\r\n", "\n")
        .contains(&diagram_block(definition))
}
