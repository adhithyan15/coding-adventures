//! The two-way name check (UI95 section 4).
//!
//! Two chains are closed here:
//!
//! ```text
//!   source name  ==  `--| [VER04aa]` line  ==  v1 stand-in declaration
//!        ^ C101/C102/C103/C104                        ^ C105
//! ```
//!
//! and every *use* of a stand-in is closed by the Warrant checker, which
//! refuses an undeclared constructor or field.

use std::collections::{BTreeMap, BTreeSet};

use coding_adventures_warrant_grammar::parser::{Declaration, FieldDecl, TypeExpr};

use crate::contract::{Contract, Name, Proposed};
use crate::diag::{suggest, Code, Diagnostic};
use crate::sources::{camel, Declared};

/// The roster the kernel prelude declares, not the component.
const KERNEL: &str = "mosaic.role";

/// The v1 spelling of a type, as far as a contract uses them.
pub fn type_text(t: &TypeExpr<'_>) -> String {
    match t {
        TypeExpr::Bytes { width: None, .. } => "Bytes".to_string(),
        TypeExpr::Named { name, .. } => (*name).to_string(),
        TypeExpr::List { inner, .. } => format!("List<{}>", type_text(inner)),
        TypeExpr::Option { inner, .. } => format!("Option<{}>", type_text(inner)),
        _ => "?".to_string(),
    }
}

/// `<Roster>_<name>`: `-` becomes `_`, the sigil is dropped.
pub fn stand_in(type_name: &str, name: &str) -> String {
    format!(
        "{type_name}_{}",
        name.trim_start_matches(['#', '.']).replace('-', "_")
    )
}

/// `(name, type)` of each field.
pub fn fields_of(fields: &[FieldDecl<'_>]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|f| (f.name.to_string(), type_text(&f.ty)))
        .collect()
}

/// The type name a roster must use, where the kind fixes one.
fn required_type_name(key: &str) -> Option<String> {
    Some(match key {
        "mosaic.slot" => "Slots".to_string(),
        "mosaic.event" => "Event".to_string(),
        "mosaic.part" => "Part".to_string(),
        "mosaic.tag" => "Tag".to_string(),
        "mosaic.theme" => "Theme".to_string(),
        _ => camel(key.strip_prefix("mosaic.value(")?.strip_suffix(')')?),
    })
}

struct Check<'a, 'c> {
    contract: &'a Contract<'c>,
    declared: &'a Declared,
    out: &'a mut Vec<Diagnostic>,
}

impl Check<'_, '_> {
    fn at(&mut self, code: Code, line: usize, column: usize, message: String) {
        self.out.push(Diagnostic::new(
            code,
            self.contract.path,
            line,
            column,
            &message,
        ));
    }

    /// "(declared at Button.mil:12:3)" for a name the sources declare.
    fn origin(&self, name: &str) -> String {
        let bare = name.trim_start_matches(['#', '.']);
        match self.declared.positions.get(bare) {
            Some((file, line, column)) => format!(" (declared at {file}:{line}:{column})"),
            None => String::new(),
        }
    }

    fn roster(&mut self, key: &str, line: Option<&Proposed>) {
        let empty = BTreeSet::new();
        let want = self.declared.rosters.get(key).unwrap_or(&empty);
        let Some(line) = line else {
            if !want.is_empty() {
                let names: Vec<&str> = want.iter().map(String::as_str).collect();
                self.at(
                    Code::C103,
                    0,
                    0,
                    format!(
                        "uncovered roster {key}: the component declares {names:?} and the contract has no `--| [VER04aa]` line for it{}",
                        self.origin(names[0])
                    ),
                );
            }
            return;
        };
        let have: BTreeSet<&str> = line.members.iter().map(|m| m.text.as_str()).collect();
        let wanted: Vec<&str> = want.iter().map(String::as_str).collect();
        let mut seen = BTreeSet::new();
        for Name { text, line, column } in &line.members {
            if !seen.insert(text.as_str()) {
                self.at(
                    Code::C101,
                    *line,
                    *column,
                    format!("{key}: `{text}` is listed twice"),
                );
            } else if !want.contains(text) {
                self.at(
                    Code::C101,
                    *line,
                    *column,
                    format!(
                        "unknown name in {key}: `{text}` is in the contract but the component does not declare it{}",
                        suggest(text, &wanted)
                    ),
                );
            }
        }
        let near: Vec<&str> = have.iter().copied().collect();
        for name in &wanted {
            if !have.contains(name) {
                let origin = self.origin(name);
                self.at(
                    Code::C102,
                    line.line,
                    1,
                    format!(
                        "uncovered name in {key}: the component declares `{name}` and the contract does not cover it{}{origin}",
                        suggest(name, &near)
                    ),
                );
            }
        }
    }

    /// Slot order, proposed types, and the stand-in `record Slots`.
    fn slots(&mut self, line: &Proposed) {
        let proposed: &[(String, String)] = line.fields.get("Slots").map_or(&[], Vec::as_slice);
        let order: Vec<&str> = self
            .declared
            .slots
            .iter()
            .map(|(n, _)| n.as_str())
            .collect();
        let written: Vec<&str> = proposed.iter().map(|(n, _)| n.as_str()).collect();
        let same_set = order.iter().collect::<BTreeSet<_>>() == written.iter().collect();
        if same_set && order != written {
            self.at(
                Code::C104,
                line.line,
                1,
                format!("slot order differs: the .mil has {order:?} and the contract {written:?}"),
            );
        }
        let shapes: BTreeMap<&str, _> = self
            .declared
            .slots
            .iter()
            .map(|(n, s)| (n.as_str(), s.clone()))
            .collect();
        for (name, ty) in proposed {
            if let Some(shape) = shapes.get(name.as_str()) {
                if &shape.proposed != ty {
                    self.at(
                        Code::C104,
                        line.line,
                        1,
                        format!(
                            "slot `{name}` is `{ty}` in the contract; its .mil type means `{}`",
                            shape.proposed
                        ),
                    );
                }
            }
        }
        let record = self
            .contract
            .file
            .declarations
            .iter()
            .find_map(|d| match d {
                Declaration::Record(r) if r.name == "Slots" => Some(fields_of(&r.fields)),
                _ => None,
            });
        let Some(record) = record else {
            self.at(
                Code::C105,
                line.line,
                1,
                "no `record Slots` stand-in".to_string(),
            );
            return;
        };
        let want_names: Vec<String> = written.iter().map(|n| n.replace('-', "_")).collect();
        let got_names: Vec<String> = record.iter().map(|(n, _)| n.clone()).collect();
        if want_names != got_names {
            self.at(
                Code::C105,
                line.line,
                1,
                format!(
                    "record Slots has fields {got_names:?}, the proposed line means {want_names:?}"
                ),
            );
            return;
        }
        for (name, (_, got)) in written.iter().zip(&record) {
            if let Some(shape) = shapes.get(name) {
                if &shape.v1 != got {
                    self.at(
                        Code::C104,
                        line.line,
                        1,
                        format!(
                            "record Slots gives slot `{name}` the type `{got}`, expected `{}`",
                            shape.v1
                        ),
                    );
                }
            }
        }
    }

    /// The stand-in variant of one roster line.
    fn stand_ins(&mut self, line: &Proposed) {
        let variant = self
            .contract
            .file
            .declarations
            .iter()
            .find_map(|d| match d {
                Declaration::Variant(v) if v.name == line.type_name => Some(v),
                _ => None,
            });
        let Some(variant) = variant else {
            self.at(
                Code::C105,
                line.line,
                1,
                format!("no `variant {}` stand-in", line.type_name),
            );
            return;
        };
        let got: Vec<&str> = variant.ctors.iter().map(|c| c.name).collect();
        let mut want: Vec<String> = line
            .members
            .iter()
            .map(|m| stand_in(&line.type_name, &m.text))
            .collect();
        // A v1 variant needs two constructors, so one name gets a pad.
        if line.members.len() == 1 {
            want.push(format!("{}_v1_pad", line.type_name));
        }
        if got != want {
            self.at(
                Code::C105,
                line.line,
                1,
                format!(
                    "variant {} has {got:?}, the proposed line means {want:?}",
                    line.type_name
                ),
            );
            return;
        }
        for (ctor, member) in variant.ctors.iter().zip(&line.members) {
            let got = fields_of(&ctor.fields);
            let proposed = line.fields.get(&member.text).cloned().unwrap_or_default();
            let v1: Vec<(String, String)> = proposed
                .iter()
                .map(|(n, t)| {
                    let t = if t == "Text" { "Bytes" } else { t };
                    (n.replace('-', "_"), t.to_string())
                })
                .collect();
            if got != v1 {
                self.at(
                    Code::C105,
                    member.line,
                    member.column,
                    format!(
                        "constructor {} has fields {got:?}, the proposed line means {v1:?}",
                        ctor.name
                    ),
                );
            }
            if line.key == "mosaic.event" {
                let declared = self
                    .declared
                    .events
                    .iter()
                    .find(|(n, _)| n == &member.text)
                    .map(|(_, p)| p);
                if let Some(declared) = declared {
                    if declared != &proposed {
                        self.at(
                            Code::C104,
                            member.line,
                            member.column,
                            format!(
                                "event `{}` carries {declared:?} in the .mil and {proposed:?} in the contract",
                                member.text
                            ),
                        );
                    }
                }
            }
        }
    }
}

/// Compare the contract's rosters with the component's, both ways.
pub fn check(contract: &Contract<'_>, declared: &Declared, out: &mut Vec<Diagnostic>) {
    let mut check = Check {
        contract,
        declared,
        out,
    };
    let prelude = crate::checklist::prelude_lines(contract.text);
    let mut lines: BTreeMap<&str, &Proposed> = BTreeMap::new();
    for line in &contract.comments.rosters {
        // The kernel's one line is inside the prelude, whose bytes are
        // checked. Anywhere else the same words would go unread.
        if line.key.starts_with(KERNEL) {
            if !(line.key == KERNEL && prelude.contains(&line.line)) {
                check.at(
                    Code::C101,
                    line.line,
                    1,
                    format!("roster {} belongs to the kernel prelude", line.key),
                );
            }
            continue;
        }
        if lines.insert(&line.key, line).is_some() {
            check.at(
                Code::C101,
                line.line,
                1,
                format!("roster {} appears twice", line.key),
            );
        }
    }
    let mut keys: BTreeSet<&str> = lines.keys().copied().collect();
    keys.extend(declared.rosters.keys().map(String::as_str));
    for key in keys {
        check.roster(key, lines.get(key).copied());
    }

    let mut type_names = BTreeSet::new();
    for (key, line) in &lines {
        if key.starts_with("mosaic.payload(") {
            continue;
        }
        if let Some(required) = required_type_name(key) {
            if required != line.type_name {
                check.at(
                    Code::C105,
                    line.line,
                    1,
                    format!(
                        "roster {key} must be the type `{required}`, not `{}`",
                        line.type_name
                    ),
                );
            }
        }
        if !type_names.insert(line.type_name.as_str()) {
            check.at(
                Code::C105,
                line.line,
                1,
                format!("two rosters use the type `{}`", line.type_name),
            );
        }
        if *key == "mosaic.slot" {
            check.slots(line);
        } else {
            check.stand_ins(line);
        }
    }

    // A stand-in whose proposed line was dropped would otherwise go unread.
    let mut roster_types: BTreeSet<String> = ["Event", "Part", "Tag", "Theme", "State"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    roster_types.extend(
        declared
            .rosters
            .keys()
            .filter(|k| k.starts_with("mosaic.value("))
            .filter_map(|k| required_type_name(k)),
    );
    for decl in &contract.file.declarations {
        if let Declaration::Variant(v) = decl {
            if roster_types.contains(v.name) && !type_names.contains(v.name) {
                check.at(
                    Code::C105,
                    0,
                    0,
                    format!("variant {} has no `--| [VER04aa]` line", v.name),
                );
            }
        }
    }
}
