//! What a component's sources declare.
//!
//! Every name here comes from the compiler that owns the file it is written
//! in (`mosmodel-compiler` for `.mil`, `moslayout-compiler` for `.mll`,
//! `mosstyle-compiler` for `.msl`), never from matching text. That matters:
//! the regular expressions of the prototype once read the `layout Button {`
//! header as a tag, and two negative controls survived.
//!
//! The result is a set of *rosters*, one per kind of name (UI95 section 4.2):
//!
//! ```text
//!   mosaic.slot               label, variant, size, disabled
//!   mosaic.value(variant)     .primary .secondary ...
//!   mosaic.event              onClick
//!   mosaic.part               #button
//!   mosaic.state(#button)     primary ... disabled sm md lg
//! ```

use std::collections::{BTreeMap, BTreeSet};

use moslayout_compiler::{LayoutNode, LayoutPropValue, CHILD_SLOT_MOUNT_TAG};
use mosmodel_compiler::{EmitPayloadType, ListInnerType, SlotType};

use crate::diag::{Code, Diagnostic};

/// Largest source file the gate reads. The biggest Mosaic source in the
/// repository is well under a tenth of this.
pub const MAX_SOURCE_BYTES: usize = 1024 * 1024;

/// Roster key -> the names in it.
pub type Rosters = BTreeMap<String, BTreeSet<String>>;

/// The sources of one component, as text.
#[derive(Debug, Clone)]
pub struct Sources {
    /// `(path, text)` for the interface file.
    pub mil: (String, String),
    pub mll: (String, String),
    /// Theme name -> `(path, text)`.
    pub themes: BTreeMap<String, (String, String)>,
}

/// What the sources declare.
#[derive(Debug, Clone, Default)]
pub struct Declared {
    pub rosters: Rosters,
    /// Slots in `.mil` order, with the Warrant type each maps to.
    pub slots: Vec<(String, SlotShape)>,
    /// Event name -> its parameters as `(name, Warrant type)`.
    pub events: Vec<(String, Vec<(String, String)>)>,
    /// Name -> `(file, line, column)` of its first appearance, for messages.
    pub positions: BTreeMap<String, (String, usize, usize)>,
}

/// The Warrant image of a slot type. `v1` differs from `proposed` only for
/// text, which is `Bytes` until VER04l's `Text` exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotShape {
    pub proposed: String,
    pub v1: String,
}

/// `selected-index` -> `SelectedIndex`, the variant name of a `one-of` slot.
pub fn camel(name: &str) -> String {
    name.split('-')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn scalar(proposed: &str, v1: &str) -> Option<SlotShape> {
    Some(SlotShape {
        proposed: proposed.to_string(),
        v1: v1.to_string(),
    })
}

/// `None` for types a contract cannot yet express (images, colours, child
/// nodes, named component types).
fn slot_shape(name: &str, ty: &SlotType) -> Option<SlotShape> {
    match ty {
        SlotType::Text => scalar("Text", "Bytes"),
        SlotType::Bool => scalar("Bool", "Bool"),
        SlotType::Number => scalar("Int", "Int"),
        SlotType::OneOf(_) => scalar(&camel(name), &camel(name)),
        SlotType::List(inner) => match inner.as_ref() {
            ListInnerType::Text => scalar("List<Text>", "List<Bytes>"),
            ListInnerType::Bool => scalar("List<Bool>", "List<Bool>"),
            ListInnerType::Number => scalar("List<Int>", "List<Int>"),
            _ => None,
        },
        _ => None,
    }
}

fn payload_type(ty: &EmitPayloadType) -> Option<&'static str> {
    match ty {
        EmitPayloadType::Text => Some("Text"),
        EmitPayloadType::Number => Some("Int"),
        EmitPayloadType::Bool => Some("Bool"),
        _ => None,
    }
}

fn walk_layout(node: &LayoutNode, tags: &mut BTreeSet<String>, parts: &mut BTreeSet<String>) {
    // If/Else/For are control flow, and a child-slot mount is a slot, not a tag.
    if !matches!(node.tag.as_str(), "If" | "Else" | "For") && node.tag != CHILD_SLOT_MOUNT_TAG {
        tags.insert(node.tag.clone());
    }
    if let Some(part) = &node.part_name {
        parts.insert(format!("#{part}"));
    }
    for child in &node.children {
        walk_layout(child, tags, parts);
    }
}

/// Every `slot: x` and `emit: x` in the layout must name a declared slot or
/// event, and nothing may be read out of it with a `.`.
///
/// `moslayout-compiler` checks this for a plain reference, but `slot: lab.el`
/// parses as an expression, which it does not check, so a slip of one key
/// would compile. The triple is found with the layout compiler's own lexer.
fn check_references(path: &str, text: &str, declared: &Declared) -> Result<(), Vec<Diagnostic>> {
    let tokens = moslayout_compiler::tokenize(text)
        .map_err(|e| vec![Diagnostic::file(Code::C100, path, &e.message)])?;
    let mut problems = Vec::new();
    for window in tokens.windows(4) {
        let [kind, colon, name, after] = window else {
            continue;
        };
        if colon.value != ":" {
            continue;
        }
        let known: Vec<&str> = match kind.value.as_str() {
            "slot" => declared.slots.iter().map(|(n, _)| n.as_str()).collect(),
            "emit" => declared.events.iter().map(|(n, _)| n.as_str()).collect(),
            _ => continue,
        };
        if !known.contains(&name.value.as_str()) || after.value == "." {
            problems.push(Diagnostic::new(
                Code::C101,
                path,
                name.line,
                name.column,
                &format!(
                    "`{}: {}{}` does not name a declared {}{}",
                    kind.value,
                    name.value,
                    if after.value == "." { "." } else { "" },
                    kind.value,
                    crate::diag::suggest(&name.value, &known)
                ),
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// One token of an expression, as the layout compiler's lexer sees it.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Name,
    Dot,
    Text,
    OpenBracket,
    CloseBracket,
    Other,
}

type Lex<'a> = dyn Fn(&str) -> Option<Vec<(String, Kind)>> + 'a;

/// The names an expression reads that nothing binds.
///
/// The layout compiler checks a bare `prop: name`, but not the names inside
/// an expression such as `( bodies[i] )` or `when: i == selectedIndex`, so a
/// typo there would compile. A name must be a slot (in either spelling) or be
/// bound by an enclosing `For`. No slot shape the gate admits has members, so
/// any `.` reading one is refused: there is nothing `.length` could name.
fn unbound_in_expressions(
    node: &LayoutNode,
    slots: &[&str],
    bound: &mut Vec<String>,
    out: &mut BTreeSet<String>,
    members: &mut BTreeSet<String>,
    lex: &Lex<'_>,
) {
    let is_slot = |word: &str| {
        slots.iter().any(|slot| {
            let camel = camel(slot);
            let mut lower = camel.chars();
            let lower = lower
                .next()
                .map(|c| c.to_ascii_lowercase().to_string() + lower.as_str());
            *slot == word || lower.as_deref() == Some(word)
        })
    };
    for prop in &node.props {
        let LayoutPropValue::Expr(text) = &prop.value else {
            continue;
        };
        let Some(tokens) = lex(text) else {
            out.insert(text.clone());
            continue;
        };
        let mut after_dot = false;
        // How many `[` are open. A string anywhere inside one is a member read
        // spelt as an index, however it is reached (`[0 || "length"]`,
        // `[!"x"]`): the grammar has no array literals to make it anything else.
        let mut depth_in_index = 0usize;
        for (word, kind) in &tokens {
            let word = word.as_str();
            // Operators share the plain token type, hence the first letter.
            let is_name = *kind == Kind::Name
                && word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
            if depth_in_index > 0 && *kind == Kind::Text {
                members.insert(format!(
                    "an expression indexes with the string `{word}`; no slot or binding has members"
                ));
            } else if after_dot {
                members.insert(format!(
                    "an expression reads a member `.{word}`; no slot or binding has members"
                ));
            } else if is_name
                && !matches!(word, "true" | "false")
                && !is_slot(word)
                && !bound.iter().any(|b| b == word)
            {
                out.insert(word.to_string());
            }
            after_dot = *kind == Kind::Dot;
            match kind {
                Kind::OpenBracket => depth_in_index += 1,
                Kind::CloseBracket => depth_in_index = depth_in_index.saturating_sub(1),
                _ => {}
            }
        }
    }
    let depth = bound.len();
    if node.tag == "For" {
        for prop in &node.props {
            if let ("as" | "index", LayoutPropValue::Keyword(name)) =
                (prop.name.as_str(), &prop.value)
            {
                bound.push(name.clone());
            }
        }
    }
    for child in &node.children {
        unbound_in_expressions(child, slots, bound, out, members, lex);
    }
    bound.truncate(depth);
}

/// Record where each name is first written, using the compiler's own lexer.
fn positions(
    out: &mut BTreeMap<String, (String, usize, usize)>,
    file: &str,
    tokens: Vec<(String, usize, usize)>,
) {
    for (value, line, column) in tokens {
        out.entry(value)
            .or_insert_with(|| (file.to_string(), line, column));
    }
}

/// Parse the sources and collect every roster, or say why they could not be
/// read. A source that does not parse yields no rosters at all, so it can
/// never be taken for a component that declares nothing.
pub fn extract(sources: &Sources) -> Result<Declared, Vec<Diagnostic>> {
    let fail = |file: &str, message: String| vec![Diagnostic::file(Code::C100, file, &message)];
    let mut out = Declared::default();

    // ---- the interface ---------------------------------------------------
    let (mil_path, mil_text) = &sources.mil;
    let mil = mosmodel_compiler::compile(mil_text).map_err(|errors| {
        errors
            .iter()
            .take(4)
            .map(|e| Diagnostic::file(Code::C100, mil_path, &e.to_string()))
            .collect::<Vec<_>>()
    })?;
    let mut slot_names = BTreeSet::new();
    for slot in &mil.component.slots {
        slot_names.insert(slot.name.clone());
        let shape = slot_shape(&slot.name, &slot.r#type).ok_or_else(|| {
            vec![Diagnostic::file(
                Code::C104,
                mil_path,
                &format!(
                    "slot `{}` has a type a contract cannot express yet",
                    slot.name
                ),
            )]
        })?;
        if let SlotType::OneOf(values) = &slot.r#type {
            out.rosters.insert(
                format!("mosaic.value({})", slot.name),
                values.iter().map(|v| format!(".{v}")).collect(),
            );
        }
        out.slots.push((slot.name.clone(), shape));
    }
    out.rosters.insert("mosaic.slot".to_string(), slot_names);

    let mut event_names = BTreeSet::new();
    for emit in &mil.component.emits {
        event_names.insert(emit.name.clone());
        let mut params = Vec::new();
        for p in &emit.params {
            let ty = payload_type(&p.r#type).ok_or_else(|| {
                vec![Diagnostic::file(
                    Code::C104,
                    mil_path,
                    &format!(
                        "event `{}` has a payload type a contract cannot express yet",
                        emit.name
                    ),
                )]
            })?;
            params.push((p.name.clone(), ty.to_string()));
        }
        if !params.is_empty() {
            out.rosters.insert(
                format!("mosaic.payload({})", emit.name),
                params.iter().map(|(n, _)| n.clone()).collect(),
            );
        }
        out.events.push((emit.name.clone(), params));
    }
    out.rosters.insert("mosaic.event".to_string(), event_names);

    // ---- the layout ------------------------------------------------------
    let (mll_path, mll_text) = &sources.mll;
    let layout =
        moslayout_compiler::compile(mll_text, Some(&mil.descriptor_json)).map_err(|errors| {
            errors
                .iter()
                .take(4)
                .map(|e| Diagnostic::file(Code::C100, mll_path, &e.message))
                .collect::<Vec<_>>()
        })?;
    let (mut tags, mut parts) = (BTreeSet::new(), BTreeSet::new());
    walk_layout(&layout.def.root, &mut tags, &mut parts);
    if layout.def.component_name != mil.component.component {
        return Err(fail(
            mll_path,
            "the layout and the interface name different components".to_string(),
        ));
    }
    check_references(mll_path, mll_text, &out)?;
    let mut unbound = BTreeSet::new();
    let slots: Vec<&str> = out.slots.iter().map(|(n, _)| n.as_str()).collect();
    // What names, punctuation and strings lex as, asked of the lexer itself (once:
    // building a lexer is the costly part).
    let probe = moslayout_compiler::tokenize("a.b[\"x\"]")
        .map_err(|e| fail(mll_path, e.message))?
        .into_iter()
        .map(|t| (t.type_, t.type_name))
        .collect::<Vec<_>>();
    let lex = |text: &str| -> Option<Vec<(String, Kind)>> {
        let tokens = moslayout_compiler::tokenize(text).ok()?;
        Some(
            tokens
                .into_iter()
                .map(|t| {
                    let is = |i: usize| {
                        probe
                            .get(i)
                            .is_some_and(|(k, n)| *k == t.type_ && *n == t.type_name)
                    };
                    let kind = if is(1) && t.value == "." {
                        Kind::Dot
                    } else if is(3) && t.value == "[" {
                        Kind::OpenBracket
                    } else if is(5) && t.value == "]" {
                        Kind::CloseBracket
                    } else if is(4) {
                        Kind::Text
                    } else if is(0) {
                        Kind::Name
                    } else {
                        Kind::Other
                    };
                    (t.value, kind)
                })
                .collect(),
        )
    };
    let mut members = BTreeSet::new();
    unbound_in_expressions(
        &layout.def.root,
        &slots,
        &mut Vec::new(),
        &mut unbound,
        &mut members,
        &lex,
    );
    if !unbound.is_empty() || !members.is_empty() {
        let mut problems: Vec<Diagnostic> = unbound
            .iter()
            .map(|name| {
                Diagnostic::file(
                    Code::C101,
                    mll_path,
                    &format!(
                        "an expression reads `{name}`, which is neither a slot nor a `For` binding{}",
                        crate::diag::suggest(name, &slots)
                    ),
                )
            })
            .collect();
        problems.extend(
            members
                .iter()
                .map(|message| Diagnostic::file(Code::C101, mll_path, message)),
        );
        return Err(problems);
    }
    out.rosters.insert("mosaic.tag".to_string(), tags);
    out.rosters.insert("mosaic.part".to_string(), parts.clone());

    // ---- the themes ------------------------------------------------------
    let mut theme_problems = Vec::new();
    for (theme, (path, text)) in &sources.themes {
        let style = mosstyle_compiler::parse_style(text)
            .map_err(|e| fail(path, e))
            .and_then(|ast| mosstyle_compiler::analyze(&ast).map_err(|e| fail(path, e.message)))?;
        let mut styled = BTreeSet::new();
        for part in &style.parts {
            let name = format!("#{}", part.name);
            styled.insert(name.clone());
            for state in &part.states {
                out.rosters
                    .entry(format!("mosaic.state({name})"))
                    .or_default()
                    .insert(state.state.clone());
            }
        }
        // UI94 section 3.6: parts both ways, theme by theme.
        for name in styled.difference(&parts) {
            theme_problems.push(Diagnostic::file(
                Code::C101,
                path,
                &format!(
                    "theme `{theme}` styles `{name}`, which the layout does not declare{}",
                    crate::diag::suggest(name, &parts.iter().collect::<Vec<_>>())
                ),
            ));
        }
        for name in parts.difference(&styled) {
            theme_problems.push(Diagnostic::file(
                Code::C102,
                path,
                &format!("theme `{theme}` does not style `{name}`, which the layout declares"),
            ));
        }
    }
    out.rosters.insert(
        "mosaic.theme".to_string(),
        sources.themes.keys().cloned().collect(),
    );
    if !theme_problems.is_empty() {
        return Err(theme_problems);
    }

    // ---- positions, for messages only ------------------------------------
    // A macro, not a function: naming the token type would need a dependency
    // on the lexer crate only to read three fields of it.
    macro_rules! note {
        ($file:expr, $tokens:expr) => {
            if let Ok(tokens) = $tokens {
                let found = tokens.into_iter().map(|t| (t.value, t.line, t.column));
                positions(&mut out.positions, $file, found.collect());
            }
        };
    }
    note!(mil_path, mosmodel_compiler::tokenize(mil_text));
    note!(mll_path, moslayout_compiler::tokenize(mll_text));
    for (path, text) in sources.themes.values() {
        note!(path, mosstyle_compiler::tokenize(text));
    }
    Ok(out)
}
