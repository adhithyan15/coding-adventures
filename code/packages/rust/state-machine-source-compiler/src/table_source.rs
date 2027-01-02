//! Rust emission for `control/v1` definitions: enums and a `const` table for
//! `state_machine::table` (specs F01 "Table Runtime" and F09).
//!
//! Unlike the other generators, nothing is rebuilt at run time: the states,
//! events, guards and effects are enums, so a misspelled name is a compile
//! error in the crate that binds functions to them.
//!
//! A definition with any finding from `state_machine::analysis::check` is
//! refused here, which is what makes an unknown guard name an error at build.

use std::collections::{BTreeMap, BTreeSet};

use state_machine::{analysis, StateMachineDefinition, TransitionDefinition};

use crate::{comment_text, is_rust_reserved, rust_string_literal};
use crate::{Result, StateMachineSourceError};

/// `issue_token` and `issue-token` both become `IssueToken`.
fn camel_case(name: &str) -> String {
    name.split(['_', '-'])
        .flat_map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase())
                .into_iter()
                .chain(chars)
        })
        .collect()
}

fn ensure_identifier(name: &str) -> Result<()> {
    if state_machine::names::is_identifier(name) {
        Ok(())
    } else {
        Err(StateMachineSourceError::InvalidName {
            name: name.to_string(),
        })
    }
}

/// Name → variant, refusing two names that share one variant.
fn variants<'a>(names: &BTreeSet<&'a str>) -> Result<BTreeMap<&'a str, String>> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for &name in names {
        // Asserted again here, next to the code that pastes the name into
        // source, whatever the callers checked before.
        ensure_identifier(name)?;
        let variant = camel_case(name);
        if is_rust_reserved(&variant) {
            return Err(StateMachineSourceError::ReservedIdentifier {
                identifier: variant,
            });
        }
        if let Some(left) = seen.insert(variant.clone(), name) {
            return Err(StateMachineSourceError::IdentifierCollision {
                left: left.to_string(),
                right: name.to_string(),
                identifier: variant,
            });
        }
        out.insert(name, variant);
    }
    Ok(out)
}

fn emit_enum(out: &mut String, kind: &str, names: &BTreeMap<&str, String>) {
    out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n");
    if names.is_empty() {
        out.push_str(&format!("pub enum {kind} {{}}\n\n"));
    } else {
        out.push_str(&format!("pub enum {kind} {{\n"));
        for variant in names.values() {
            out.push_str(&format!("    {variant},\n"));
        }
        out.push_str("}\n\n");
    }
    out.push_str(&format!("impl Symbol for {kind} {{\n"));
    out.push_str("    const ALL: &'static [Self] = &[\n");
    for variant in names.values() {
        out.push_str(&format!("        Self::{variant},\n"));
    }
    out.push_str("    ];\n\n");
    out.push_str("    fn name(self) -> &'static str {\n");
    if names.is_empty() {
        out.push_str("        match self {}\n");
    } else {
        out.push_str("        match self {\n");
        for (name, variant) in names {
            out.push_str(&format!(
                "            Self::{variant} => {},\n",
                rust_string_literal(name)
            ));
        }
        out.push_str("        }\n");
    }
    out.push_str("    }\n}\n\n");
}

/// Emit the module for a `control/v1` definition. The caller has already run
/// `validate_definition`.
pub(crate) fn emit(definition: &StateMachineDefinition) -> Result<String> {
    let findings = analysis::check(definition);
    if !findings.is_empty() {
        return Err(StateMachineSourceError::Rejected {
            findings: findings.iter().map(ToString::to_string).collect(),
        });
    }

    ensure_identifier(&definition.name)?;

    let states: BTreeSet<&str> = definition.states.iter().map(|s| s.id.as_str()).collect();
    let events: BTreeSet<&str> = definition.alphabet.iter().map(String::as_str).collect();
    let guards: BTreeSet<&str> = definition.guards.iter().map(|g| g.id.as_str()).collect();
    let effects: BTreeSet<&str> = definition
        .transitions
        .iter()
        .flat_map(|t| t.actions.iter().map(String::as_str))
        .collect();
    let states = variants(&states)?;
    let events = variants(&events)?;
    let guards = variants(&guards)?;
    let effects = variants(&effects)?;

    // Stable: rows of one pair keep their declaration order, which is priority.
    let mut rows: Vec<&TransitionDefinition> = definition.transitions.iter().collect();
    rows.sort_by(|a, b| (&a.from, &a.on).cmp(&(&b.from, &b.on)));

    let mut out = String::new();
    out.push_str(&format!(
        "//! Generated table for control machine `{}`.\n",
        comment_text(&definition.name)
    ));
    out.push_str("//!\n//! This file was generated by state-machine-source-compiler.\n");
    out.push_str("//! Do not edit by hand.\n\n");
    out.push_str("use state_machine::table::{Row, Symbol, Table, TableSpec};\n\n");
    emit_enum(&mut out, "State", &states);
    emit_enum(&mut out, "Event", &events);
    emit_enum(&mut out, "Guard", &guards);
    emit_enum(&mut out, "Effect", &effects);

    out.push_str("pub const TABLE: Table<State, Event, Guard, Effect> = Table {\n");
    out.push_str(&format!(
        "    name: {},\n",
        rust_string_literal(&definition.name)
    ));
    // `check` guarantees the initial state and every name below exist.
    let initial = definition.initial.as_deref().unwrap_or_default();
    out.push_str(&format!("    initial: State::{},\n", states[initial]));
    out.push_str("    final_states: &[\n");
    for (name, variant) in &states {
        if definition
            .states
            .iter()
            .any(|s| s.id == *name && (s.final_state || s.accepting))
        {
            out.push_str(&format!("        State::{variant},\n"));
        }
    }
    out.push_str("    ],\n    rows: &[\n");
    for row in rows {
        let guard = row.guard.as_deref().map_or_else(
            || "None".to_string(),
            |g| format!("Some(Guard::{})", guards[g]),
        );
        let actions: Vec<String> = row
            .actions
            .iter()
            .map(|a| format!("Effect::{}", effects[a.as_str()]))
            .collect();
        out.push_str(&format!(
            "        Row {{\n            from: State::{},\n            on: Event::{},\n            guard: {guard},\n            to: State::{},\n            effects: &[{}],\n        }},\n",
            states[row.from.as_str()],
            events[row.on.as_deref().unwrap_or_default()],
            states[row.to[0].as_str()],
            actions.join(", ")
        ));
    }
    out.push_str("    ],\n    refusals: &[\n");
    let refusals: BTreeSet<(&str, &str)> = definition
        .refusals
        .iter()
        .map(|r| (r.from.as_str(), r.on.as_str()))
        .collect();
    for (from, on) in refusals {
        out.push_str(&format!(
            "        (State::{}, Event::{}),\n",
            states[from], events[on]
        ));
    }
    out.push_str("    ],\n};\n\n");

    out.push_str("/// The table's marker type, for `TableRun` and `TableMachine`.\n");
    out.push_str("pub struct Spec;\n\n");
    out.push_str("impl TableSpec for Spec {\n");
    for kind in ["State", "Event", "Guard", "Effect"] {
        out.push_str(&format!("    type {kind} = {kind};\n"));
    }
    out.push_str("    const TABLE: &'static Table<State, Event, Guard, Effect> = &TABLE;\n}\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The public path refuses bad names earlier; this proves the generator
    /// refuses them by itself.
    #[test]
    fn the_generator_refuses_a_bad_name_on_its_own() {
        for name in ["", "a,}pub fn evil(){}", "a\"b", "a b", "\u{430}"] {
            assert_eq!(
                variants(&BTreeSet::from([name])),
                Err(StateMachineSourceError::InvalidName {
                    name: name.to_string()
                })
            );
        }
        for name in ["self", "Self"] {
            assert!(matches!(
                variants(&BTreeSet::from([name])),
                Err(StateMachineSourceError::ReservedIdentifier { .. })
            ));
        }
    }
}
