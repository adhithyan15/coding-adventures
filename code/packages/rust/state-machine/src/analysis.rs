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
//!
//! The definition is untrusted, so the work and the answer are bounded:
//! [`MAX_PAIRS`] and [`MAX_MATCHER_WORK`] are tested before any pair is looked
//! at, and at most [`MAX_FINDINGS`] findings are kept.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::definitions::{MatcherDefinition, StateMachineDefinition, TransitionDefinition};
use crate::transducer::ANY_INPUT;

pub use crate::names::is_identifier;

/// The most (state, event) pairs [`check`] will walk.
pub const MAX_PAIRS: usize = 65_536;
/// The most matcher work: every row that is not a plain event name, plus the
/// length of its matcher, times the number of events.
pub const MAX_MATCHER_WORK: usize = 1 << 22;
/// The most findings [`check`] returns, before the [`Finding::Truncated`] one.
pub const MAX_FINDINGS: usize = 256;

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
    /// The definition is over a limit, so nothing else was checked.
    TooLarge {
        what: &'static str,
        size: usize,
        max: usize,
    },
    /// More findings than [`MAX_FINDINGS`]; this many were left out.
    Truncated { omitted: usize },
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
            Self::UnknownSymbol { name } => write!(f, "{name:?} is not a state or event"),
            Self::TooLarge { what, size, max } => {
                write!(f, "too large: {size} {what}, the limit is {max}")
            }
            Self::Truncated { omitted } => write!(f, "{omitted} more findings"),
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

/// The findings kept so far. Past the cap only a count grows, and the finding
/// is never built.
#[derive(Default)]
struct Findings {
    kept: Vec<Finding>,
    omitted: usize,
}

impl Findings {
    fn push(&mut self, finding: impl FnOnce() -> Finding) {
        if self.kept.len() < MAX_FINDINGS {
            self.kept.push(finding());
        } else {
            self.omitted += 1;
        }
    }

    fn finish(mut self) -> Vec<Finding> {
        if self.omitted > 0 {
            self.kept.push(Finding::Truncated {
                omitted: self.omitted,
            });
        }
        self.kept
    }
}

/// The length of the text a matcher compares each event with.
fn matcher_bytes(matcher: Option<&MatcherDefinition>) -> usize {
    match matcher {
        Some(MatcherDefinition::OneOf(values)) => values.len(),
        Some(MatcherDefinition::Range { start, end }) => start.len() + end.len(),
        _ => 0,
    }
}

/// Exhaustiveness, reachability and closedness. An empty list is a pass.
///
/// A definition over [`MAX_PAIRS`] or [`MAX_MATCHER_WORK`] gets the single
/// finding [`Finding::TooLarge`].
pub fn check(definition: &StateMachineDefinition) -> Vec<Finding> {
    let states: BTreeSet<&str> = definition.states.iter().map(|s| s.id.as_str()).collect();
    let events: BTreeSet<&str> = definition.alphabet.iter().map(String::as_str).collect();

    // Rows that name one event are found by (state, event). The others (a
    // matcher, or `$any`) have to be tried against every event of their state.
    let mut named: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    let mut matching: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut work = 0usize;
    for (index, t) in definition.transitions.iter().enumerate() {
        match (&t.matcher, t.on.as_deref()) {
            (None, Some(on)) if on != ANY_INPUT => {
                named.entry((&t.from, on)).or_default().push(index);
            }
            (None, None) => {}
            (matcher, _) => {
                work = work.saturating_add(1 + matcher_bytes(matcher.as_ref()));
                matching.entry(&t.from).or_default().push(index);
            }
        }
    }

    // The limits, before any loop whose length is a product.
    for (what, size, max) in [
        (
            "state and event pairs",
            states.len().saturating_mul(events.len()),
            MAX_PAIRS,
        ),
        (
            "units of matcher work",
            work.saturating_mul(events.len()),
            MAX_MATCHER_WORK,
        ),
    ] {
        if size > max {
            return vec![Finding::TooLarge { what, size, max }];
        }
    }

    let mut findings = Findings::default();

    // Names that must exist.
    let control = definition.profile.as_deref() == Some("control/v1");
    let mut unknown: BTreeSet<&str> = BTreeSet::new();
    for transition in &definition.transitions {
        for state in std::iter::once(&transition.from).chain(&transition.to) {
            if !states.contains(state.as_str()) {
                unknown.insert(state);
            }
        }
        if let (true, Some(on)) = (control, transition.on.as_deref()) {
            if !events.contains(on) {
                unknown.insert(on);
            }
        }
    }
    let mut refusals: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for refusal in &definition.refusals {
        if !states.contains(refusal.from.as_str()) {
            unknown.insert(&refusal.from);
        }
        if !events.contains(refusal.on.as_str()) {
            unknown.insert(&refusal.on);
        }
        *refusals.entry((&refusal.from, &refusal.on)).or_default() += 1;
    }
    match &definition.initial {
        Some(initial) if states.contains(initial.as_str()) => {}
        other => {
            unknown.insert(other.as_deref().unwrap_or_default());
        }
    }
    for name in unknown {
        findings.push(|| Finding::UnknownSymbol {
            name: name.to_string(),
        });
    }

    // Exhaustive.
    for &state in &states {
        for &event in &events {
            let mut indexes: Vec<usize> = named.get(&(state, event)).cloned().unwrap_or_default();
            indexes.extend(
                matching
                    .get(state)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|&i| covers(&definition.transitions[i], event)),
            );
            // Declaration order is priority.
            indexes.sort_unstable();
            let rows: Vec<&TransitionDefinition> = indexes
                .iter()
                .map(|&i| &definition.transitions[i])
                .collect();
            let refused = refusals.get(&(state, event)).copied().unwrap_or(0);
            let pair = || (state.to_string(), event.to_string());
            if refused > 1 || (refused == 1 && !rows.is_empty()) {
                findings.push(|| {
                    let (state, event) = pair();
                    Finding::RefusedAndHandled { state, event }
                });
            } else if rows.is_empty() {
                if refused == 0 {
                    findings.push(|| {
                        let (state, event) = pair();
                        Finding::UnhandledPair { state, event }
                    });
                }
            } else if rows.last().is_some_and(|t| t.guard.is_some()) {
                findings.push(|| {
                    let (state, event) = pair();
                    Finding::GuardedWithoutFallback { state, event }
                });
            }
            if rows.iter().rev().skip(1).any(|t| t.guard.is_none()) {
                findings.push(|| {
                    let (state, event) = pair();
                    Finding::ShadowedTransition { state, event }
                });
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
            findings.push(|| Finding::Unreachable {
                state: state.to_string(),
            });
        }
        if !finishing.contains(state) {
            findings.push(|| Finding::NoPathToFinal {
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
    for guard in used.difference(&declared) {
        findings.push(|| Finding::UndeclaredGuard {
            guard: guard.to_string(),
        });
    }
    for guard in declared.difference(&used) {
        findings.push(|| Finding::UnusedGuard {
            guard: guard.to_string(),
        });
    }
    let mut names: BTreeSet<&str> = declared.union(&used).copied().collect();
    names.insert(&definition.name);
    names.extend(&states);
    names.extend(&events);
    for transition in &definition.transitions {
        names.extend(transition.actions.iter().map(String::as_str));
    }
    for name in names.into_iter().filter(|name| !is_identifier(name)) {
        findings.push(|| Finding::BadName {
            name: name.to_string(),
        });
    }
    findings.finish()
}

/// The first reason this definition cannot be drawn: a string that would be
/// pasted into the diagram is not an identifier, or refers to nothing.
///
/// Separate from [`check`], whose list is capped and may stop early.
fn drawing_fault(definition: &StateMachineDefinition) -> Option<Finding> {
    let control = definition.profile.as_deref() == Some("control/v1");
    let states: BTreeSet<&str> = definition.states.iter().map(|s| s.id.as_str()).collect();
    let events: BTreeSet<&str> = definition.alphabet.iter().map(String::as_str).collect();
    let guards: BTreeSet<&str> = definition.guards.iter().map(|g| g.id.as_str()).collect();

    // Declared names that reach the output.
    let mut declared: Vec<&str> = states.iter().copied().collect();
    if control {
        declared.push(&definition.name);
        declared.extend(events.iter().chain(&guards).copied());
        for t in &definition.transitions {
            declared.extend(t.actions.iter().map(String::as_str));
        }
    }
    if let Some(name) = declared.into_iter().find(|name| !is_identifier(name)) {
        return Some(Finding::BadName {
            name: name.to_string(),
        });
    }

    // References: each must be one of the names just checked.
    let mut state_refs: Vec<&str> = definition.initial.as_deref().into_iter().collect();
    let mut event_refs: Vec<&str> = Vec::new();
    for t in &definition.transitions {
        state_refs.push(&t.from);
        state_refs.extend(t.to.iter().map(String::as_str));
        if control {
            event_refs.extend(t.on.as_deref());
            if let Some(guard) = t.guard.as_deref().filter(|g| !guards.contains(g)) {
                return Some(Finding::UndeclaredGuard {
                    guard: guard.to_string(),
                });
            }
        }
    }
    for refusal in &definition.refusals {
        state_refs.push(&refusal.from);
        event_refs.push(&refusal.on);
    }
    state_refs
        .into_iter()
        .filter(|name| !states.contains(name))
        .chain(event_refs.into_iter().filter(|name| !events.contains(name)))
        .next()
        .map(|name| Finding::UnknownSymbol {
            name: name.to_string(),
        })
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
/// If a state id, or a reference to a state, is not a declared identifier
/// ([`crate::names`]); for `control/v1` also every other name, and every event
/// and guard reference. Drawing such text could break out of the Markdown
/// block. The control readers refuse these, so it is a hand-built definition.
pub fn to_mermaid(definition: &StateMachineDefinition) -> String {
    let fault = drawing_fault(definition);
    assert!(fault.is_none(), "{fault:?}");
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
///
/// # Panics
///
/// As [`to_mermaid`], and if the machine name is not an identifier: it is
/// written into an HTML comment.
pub fn diagram_block(definition: &StateMachineDefinition) -> String {
    assert!(
        is_identifier(&definition.name),
        "{:.64?} is not an identifier",
        definition.name
    );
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
