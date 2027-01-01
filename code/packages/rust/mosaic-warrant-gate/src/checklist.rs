//! The UI95 section 3 checklist: what a contract must contain besides names.
//!
//! Which claim groups a component needs follows from its shape (UI95 left the
//! exact table to brick W1):
//!
//! ```text
//!   group      required when the component has
//!   render_    always
//!   a11y_      always
//!   hostile_   always
//!   event_     an event
//!   state_     an event, or a part with a `state` block
//!   paint_     a theme
//!   bound_     a list slot
//!   fault_     two or more list slots (their lengths can disagree)
//! ```

use std::collections::{HashMap, HashSet};

use coding_adventures_bounded_json::{parse_with_depth_limit, JsonValue};
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use coding_adventures_warrant_grammar::parser::{Declaration, ModelDecl, Version};

use crate::contract::Contract;
use crate::diag::{suggest, Code, Diagnostic};
use crate::names::{fields_of, stand_in};
use crate::sources::Declared;

/// The kernel's one copy of the prelude. Changing it is a new prelude version.
pub const KERNEL_PRELUDE: &str = include_str!("prelude-1.warrant.txt");

const PRELUDE_OPEN: &str = "-- >>> UI95 prelude 1";
const PRELUDE_CLOSE: &str = "-- <<< UI95 prelude 1 <<<";

/// Header sections, in order (UI95 section 3.1).
const SECTIONS: [&str; 9] = [
    "1. THE IDEA",
    "2. NAMES",
    "3. STATES",
    "4. ERRORS",
    "5. SEMANTICS",
    "6. FAULTS",
    "7. CWE MAP",
    "8. NOT EXPRESSIBLE TODAY",
    "9. FINDINGS",
];

/// The 1-based lines from the first prelude opening mark to the next closing
/// one, or nothing.
pub(crate) fn prelude_lines(text: &str) -> std::ops::Range<usize> {
    let find = |mark: &str, from: usize| {
        text.split('\n')
            .enumerate()
            .skip(from)
            .find(|(_, l)| l.trim_start().starts_with(mark))
            .map(|(i, _)| i)
    };
    let open = find(PRELUDE_OPEN, 0);
    match open.and_then(|a| find(PRELUDE_CLOSE, a).map(|b| (a, b))) {
        Some((a, b)) => a + 1..b + 2,
        None => 0..0,
    }
}

/// UI95 section 3.5 limits, as the prelude states them.
const MAX_TEXT_BYTES: usize = 16384;
const MAX_LIST_ITEMS: usize = 1024;

/// Node shape 1 (UI95 row C4).
const NODE_SHAPE: [(&str, &str); 8] = [
    ("depth", "Int"),
    ("tag", "Tag"),
    ("part", "Option<Part>"),
    ("role", "Role"),
    ("name", "Bytes"),
    ("text", "Bytes"),
    ("disabled", "Bool"),
    ("selected", "Option<Bool>"),
];

struct Shape {
    events: bool,
    states: bool,
    themes: bool,
    lists: usize,
}

struct Check<'a, 'c> {
    contract: &'a Contract<'c>,
    declared: &'a Declared,
    out: &'a mut Vec<Diagnostic>,
}

impl<'c> Check<'_, 'c> {
    fn fail(&mut self, code: Code, message: String) {
        self.out
            .push(Diagnostic::file(code, self.contract.path, &message));
    }

    fn missing(&mut self, what: &str) {
        self.fail(Code::C109, format!("checklist row missing: {what}"));
    }

    // ---- prelude and header ------------------------------------------------

    fn prelude(&mut self) {
        let lines: Vec<&str> = self.contract.text.split('\n').collect();
        let at = |mark: &str| -> Vec<usize> {
            lines
                .iter()
                .enumerate()
                .filter(|(_, l)| l.trim_start().starts_with(mark))
                .map(|(i, _)| i)
                .collect()
        };
        let (open, close) = (at(PRELUDE_OPEN), at(PRELUDE_CLOSE));
        let same = match (open.as_slice(), close.as_slice()) {
            // After the header line, or the block would not be declarations.
            ([a], [b]) if a < b && *a >= self.contract.header_line => {
                // The kernel copy may have been checked out with CRLF.
                lines[*a..=*b].join("\n") == KERNEL_PRELUDE.replace("\r\n", "\n").trim_end()
            }
            _ => false,
        };
        if !same {
            let line = open.first().map_or(0, |i| i + 1);
            self.out.push(Diagnostic::new(
                Code::C107,
                self.contract.path,
                line,
                1,
                "the UI95 prelude block is not byte-identical to the kernel's copy",
            ));
        }
    }

    fn sections(&mut self) {
        let header = self.contract.header_line.saturating_sub(1);
        let titles: Vec<&str> = self
            .contract
            .text
            .lines()
            .take(header)
            .filter_map(|l| l.strip_prefix("--"))
            .map(str::trim_start)
            .collect();
        let mut from = 0;
        for section in SECTIONS {
            match titles[from..].iter().position(|t| t.starts_with(section)) {
                Some(i) => from += i + 1,
                None => self.missing(&format!("header section `{section}` (in order)")),
            }
        }
    }

    // ---- declarations --------------------------------------------------------

    fn module(&mut self, package: &str, export: &str) {
        let want = format!("{}_{export}", package.replace('-', "_"));
        if self.contract.file.name != want {
            self.fail(
                Code::C101,
                format!(
                    "the module is `{}`; the contract of {export} in package {package} is `{want}`{}",
                    self.contract.file.name,
                    suggest(self.contract.file.name, &[want.as_str()])
                ),
            );
        }
        if self.contract.file.version != Version::V1 {
            self.missing("a `v1` header");
        }
    }

    fn declarations(&mut self, shape: &Shape) {
        let decls = &self.contract.file.declarations;
        let mut models = HashSet::new();
        let mut ops = HashSet::new();
        let mut labels = HashSet::new();
        let mut inputs = HashSet::new();
        let mut bounds = HashSet::new();
        let mut claims = Vec::new();
        let (mut node, mut view) = (None, false);
        for d in decls {
            match d {
                Declaration::Model(m) => {
                    models.insert(m.name);
                }
                Declaration::Op(o) => {
                    ops.insert(o.name);
                }
                Declaration::Labels(l) => {
                    labels.insert(l.name);
                }
                Declaration::Input(i) => {
                    if let Some(op) = i.target.segments.first() {
                        inputs.insert(*op);
                    }
                }
                Declaration::Bound(b) => {
                    bounds.insert(b.name);
                }
                Declaration::Claim(c) => claims.push(c.name),
                Declaration::Record(r) if r.name == "Node" => node = Some(fields_of(&r.fields)),
                Declaration::Variant(v) if v.name == "View" => view = true,
                _ => {}
            }
        }
        let shape_ok = node.is_some_and(|n| {
            n.len() == NODE_SHAPE.len()
                && n.iter()
                    .zip(NODE_SHAPE)
                    .all(|((n, t), (wn, wt))| n == wn && t == wt)
        });
        if !shape_ok {
            self.missing("`record Node` in node shape 1 (C4)");
        }
        if !view {
            self.missing("`variant View` (C5)");
        }
        for model in ["m_view", "m_count", "m_node"] {
            if !models.contains(model) {
                self.missing(&format!("model `{model}` (C5, C6)"));
            }
        }
        if shape.events {
            for model in ["m_fires", "m_next"] {
                if !models.contains(model) {
                    self.missing(&format!("model `{model}` (C6)"));
                }
            }
            if !models.contains("m_focus") && !models.contains("m_focus_at") {
                self.missing("model `m_focus` or `m_focus_at` (C6)");
            }
        }
        if shape.states && !models.contains("m_states") {
            self.missing("model `m_states` (C6)");
        }
        let mut wanted = vec!["render"];
        if shape.events {
            wanted.extend(["activate", "focus_order"]);
        }
        if shape.states {
            wanted.push("states");
        }
        if shape.themes {
            wanted.push("paint");
        }
        for op in wanted {
            if !ops.contains(op) {
                self.missing(&format!("operation `{op}` (C9)"));
            }
        }
        let mut ops: Vec<&str> = ops.into_iter().collect();
        ops.sort_unstable();
        for op in ops {
            for (block, set) in [("labels", &labels), ("input", &inputs), ("bound", &bounds)] {
                if !set.contains(op) {
                    self.missing(&format!("a `{block}` block for operation `{op}` (C9)"));
                }
            }
        }
        let mut groups = vec!["render_", "a11y_", "hostile_"];
        if shape.events {
            groups.push("event_");
        }
        if shape.events || shape.states {
            groups.push("state_");
        }
        if shape.themes {
            groups.push("paint_");
        }
        if shape.lists > 0 {
            groups.push("bound_");
        }
        if shape.lists > 1 {
            groups.push("fault_");
        }
        for group in groups {
            if !claims.iter().any(|c| c.starts_with(group)) {
                self.missing(&format!("a claim in group `{group}` (C12)"));
            }
        }
    }

    // ---- examples ------------------------------------------------------------

    fn examples(&mut self) {
        let file = self.contract.file;
        let ops: HashSet<&str> = file
            .declarations
            .iter()
            .filter_map(|d| match d {
                Declaration::Op(o) => Some(o.name),
                _ => None,
            })
            .collect();
        let mut used = std::collections::BTreeSet::new();
        let mut model_examples = 0;
        for d in &file.declarations {
            let Declaration::Example(e) = d else { continue };
            if e.name.starts_with("model_") {
                model_examples += 1;
                let mut eval = Evaluator::new(file, CodegenLimits::default());
                match eval.eval(&e.body, &HashMap::new()) {
                    Ok(EvalValue::Bool(true)) => {}
                    Ok(_) => self.fail(Code::C109, format!("example `{}` is false", e.name)),
                    Err(err) => self.fail(
                        Code::C109,
                        format!("example `{}` does not evaluate: {err}", e.name),
                    ),
                }
            } else {
                let before = used.len();
                let mut mentioned = std::collections::BTreeSet::new();
                e.body.mentioned_names(&ops, &mut mentioned);
                if mentioned.is_empty() && before == used.len() {
                    self.missing(&format!(
                        "example `{}` calls no operation; a model example is named `model_*`",
                        e.name
                    ));
                }
                used.extend(mentioned);
            }
        }
        if model_examples == 0 {
            self.missing("a `model_*` example (C10)");
        }
        let mut ops: Vec<&str> = ops.into_iter().collect();
        ops.sort_unstable();
        // `paint` is excused: a contract never states a colour (section 3.3),
        // so it has no expected value to write; `paint_` claims cover it.
        for op in ops {
            if op != "paint" && !used.contains(op) {
                self.missing(&format!("a subject example of `{op}` (C11)"));
            }
        }
    }

    // ---- stories and hostile fixtures ---------------------------------------

    /// The nullary models whose name starts with `prefix`.
    fn fixtures(&self, prefix: &str) -> Vec<&'c ModelDecl<'c>>
    where
        Self: 'c,
    {
        self.contract
            .file
            .declarations
            .iter()
            .filter_map(|d| match d {
                Declaration::Model(m) if m.params.is_empty() && m.name.starts_with(prefix) => {
                    Some(m)
                }
                _ => None,
            })
            .collect()
    }

    /// Evaluate a fixture to the fields of its `Slots`, in slot order.
    fn slots_of(&mut self, model: &ModelDecl<'_>) -> Option<Vec<EvalValue>> {
        let file = self.contract.file;
        // Find the same model again so the borrow has the file's lifetime.
        let body = file.declarations.iter().find_map(|d| match d {
            Declaration::Model(m) if m.name == model.name => m.body.as_ref(),
            _ => None,
        })?;
        let mut eval = Evaluator::new(file, CodegenLimits::default());
        match eval.eval(body, &HashMap::new()) {
            Ok(EvalValue::Con { ty, fields, .. })
                if ty == "Slots" && fields.len() == self.declared.slots.len() =>
            {
                Some(fields)
            }
            Ok(_) => {
                self.fail(
                    Code::C109,
                    format!("fixture `{}` is not a complete `Slots`", model.name),
                );
                None
            }
            Err(e) => {
                self.fail(
                    Code::C109,
                    format!("fixture `{}` does not evaluate: {e}", model.name),
                );
                None
            }
        }
    }

    /// Does the model value equal what the stories file holds for this slot?
    fn equal(&self, value: &EvalValue, json: &JsonValue, slot: &str) -> bool {
        match (value, json) {
            (EvalValue::Bytes(b), JsonValue::String(s)) => b == s.as_bytes(),
            (EvalValue::Bool(b), _) => json.as_bool() == Some(*b),
            (EvalValue::Int(i), _) => json.as_i64().is_some_and(|j| i128::from(j) == *i),
            (EvalValue::Nat(n), _) => json.as_u64() == Some(*n),
            (EvalValue::List(items), JsonValue::Array(others)) => {
                items.len() == others.len()
                    && items
                        .iter()
                        .zip(others)
                        .all(|(a, b)| self.equal(a, b, slot))
            }
            (EvalValue::Con { ty, ctor, .. }, JsonValue::String(s)) => {
                let roster = self.declared.rosters.get(&format!("mosaic.value({slot})"));
                roster.is_some_and(|r| {
                    r.iter()
                        .any(|v| &stand_in(ty, v) == ctor && v.trim_start_matches('.') == s)
                })
            }
            _ => false,
        }
    }

    fn stories(&mut self, path: &str, text: &str) {
        let story_error = |message: String| Diagnostic::file(Code::C108, path, &message);
        let parsed = parse_with_depth_limit(text, 16);
        let Ok(json) = parsed else {
            self.out.push(Diagnostic::file(
                Code::C100,
                path,
                "the stories file is not valid JSON",
            ));
            return;
        };
        let top = json.as_object();
        let Some(stories) = json
            .get("stories")
            .and_then(JsonValue::as_array)
            .filter(|_| top.is_some_and(|o| o.len() == 1))
        else {
            self.out.push(story_error(
                "expected exactly one key, `stories`".to_string(),
            ));
            return;
        };
        let models = self.fixtures("story_");
        let model_names: Vec<&str> = models.iter().map(|m| m.name).collect();
        let slot_names: Vec<String> = self.declared.slots.iter().map(|(n, _)| n.clone()).collect();
        let mut seen = HashSet::new();
        if stories.is_empty() {
            self.out
                .push(story_error("there are no stories".to_string()));
        }
        for story in stories {
            let keys_ok = story.as_object().is_some_and(|o| {
                o.len() == 2 && o.iter().all(|(k, _)| k == "name" || k == "fixtures")
            });
            let (Some(name), Some(fixtures), true) = (
                story.get("name").and_then(JsonValue::as_str),
                story.get("fixtures").and_then(JsonValue::as_object),
                keys_ok,
            ) else {
                self.out.push(story_error(
                    "a story has exactly `name` and `fixtures`".to_string(),
                ));
                continue;
            };
            let model = story_model(name);
            if !seen.insert(model.clone()) {
                self.out
                    .push(story_error(format!("two stories are named `{name}`")));
                continue;
            }
            let Some(m) = models.iter().find(|m| m.name == model) else {
                self.out.push(story_error(format!(
                    "story `{name}` has no `{model}` model{}",
                    suggest(&model, &model_names)
                )));
                continue;
            };
            if name != display_name(&model) {
                self.out.push(story_error(format!(
                    "story `{name}` is spelt differently from the name `{model}` gives it, `{}`",
                    display_name(&model)
                )));
            }
            let Some(values) = self.slots_of(m) else {
                continue;
            };
            let mut keys = HashSet::new();
            for (key, expected) in fixtures {
                if !keys.insert(key) {
                    self.out
                        .push(story_error(format!("`{name}` sets `{key}` twice")));
                }
                let Some(i) = slot_names.iter().position(|s| s == key) else {
                    self.out.push(Diagnostic::file(
                        Code::C101,
                        path,
                        &format!(
                            "story `{name}` sets `{key}`, which is not a slot{}",
                            suggest(key, &slot_names)
                        ),
                    ));
                    continue;
                };
                if !self.equal(&values[i], expected, key) {
                    self.out.push(story_error(format!(
                        "story `{name}`: `{key}` differs between the stories file and `{model}`"
                    )));
                }
            }
        }
    }

    /// The UI95 section 3.4 kernel list, as far as the component's slot types
    /// let a fixture express it.
    fn hostile(&mut self) {
        let models = self.fixtures("hostile_");
        if models.is_empty() {
            self.missing("a `hostile_*` fixture (C8)");
            return;
        }
        let mut rows = Vec::new();
        for m in models {
            if let Some(values) = self.slots_of(m) {
                rows.push(values);
            }
        }
        let shapes: Vec<String> = self
            .declared
            .slots
            .iter()
            .map(|(_, s)| s.v1.clone())
            .collect();
        let has = |ty: &str| shapes.iter().any(|s| s == ty);
        let mut texts: Vec<&[u8]> = Vec::new();
        let mut scalar_texts: Vec<usize> = Vec::new();
        let mut lists: Vec<usize> = Vec::new();
        let mut indices: Vec<(i128, usize)> = Vec::new();
        for row in &rows {
            let longest = row
                .iter()
                .filter_map(|v| match v {
                    EvalValue::List(items) => Some(items.len()),
                    _ => None,
                })
                .max()
                .unwrap_or(0);
            for value in row {
                match value {
                    EvalValue::Bytes(b) => {
                        texts.push(b);
                        scalar_texts.push(b.len());
                    }
                    EvalValue::List(items) => {
                        lists.push(items.len());
                        texts.extend(items.iter().filter_map(|i| match i {
                            EvalValue::Bytes(b) => Some(b.as_slice()),
                            _ => None,
                        }));
                    }
                    EvalValue::Int(i) => indices.push((*i, longest)),
                    _ => {}
                }
            }
        }
        let contains = |needle: &[u8]| {
            texts
                .iter()
                .any(|t| t.windows(needle.len()).any(|w| w == needle))
        };
        let mut wanted: Vec<(bool, &str)> = Vec::new();
        if has("Bytes") || has("List<Bytes>") {
            wanted.push((texts.iter().any(|t| t.is_empty()), "empty text"));
            wanted.push((
                contains("\u{202e}".as_bytes()),
                "a bidirectional override (U+202E)",
            ));
            wanted.push((
                contains(b"<") || contains(b"{{"),
                "text that looks like markup",
            ));
            wanted.push((
                texts.iter().any(|t| t.iter().any(|&c| c < 0x20)),
                "NUL or control bytes",
            ));
        }
        if has("Bytes") {
            wanted.push((scalar_texts.contains(&MAX_TEXT_BYTES), "text at the limit"));
            wanted.push((
                scalar_texts.iter().any(|&n| n > MAX_TEXT_BYTES),
                "text one byte over the limit",
            ));
        }
        if shapes.iter().any(|s| s.starts_with("List<")) {
            wanted.push((lists.contains(&0), "an empty list"));
            wanted.push((
                lists.iter().any(|&n| n > MAX_LIST_ITEMS),
                "a list over the limit",
            ));
            if has("Int") {
                wanted.push((indices.iter().any(|(i, _)| *i < 0), "a negative index"));
                wanted.push((
                    indices.iter().any(|(i, n)| *i >= *n as i128),
                    "an index past the end",
                ));
            }
        }
        for (found, what) in wanted {
            if !found {
                self.missing(&format!("a hostile fixture with {what} (C8)"));
            }
        }
    }
}

/// `Size sm` -> `story_size_sm`.
pub fn story_model(name: &str) -> String {
    let mut out = String::from("story_");
    let mut gap = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.ends_with('_') {
                out.push('_');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    out
}

/// `story_size_sm` -> `Size sm` (UI95 section 5.2).
pub fn display_name(model: &str) -> String {
    let words = model
        .strip_prefix("story_")
        .unwrap_or(model)
        .replace('_', " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
        None => words,
    }
}

/// Every checklist row for one contract. `stories` is `(path, text)` of the
/// component's `.stories.json`, if it has one.
pub fn check(
    contract: &Contract<'_>,
    declared: &Declared,
    package: &str,
    export: &str,
    stories: Option<(&str, &str)>,
    out: &mut Vec<Diagnostic>,
) {
    let lists = declared
        .slots
        .iter()
        .filter(|(_, s)| s.v1.starts_with("List<"))
        .count();
    let nonempty = |prefix: &str| {
        declared
            .rosters
            .iter()
            .any(|(k, v)| k.starts_with(prefix) && !v.is_empty())
    };
    let shape = Shape {
        events: !declared.events.is_empty(),
        states: nonempty("mosaic.state("),
        themes: nonempty("mosaic.theme"),
        lists,
    };
    let mut check = Check {
        contract,
        declared,
        out,
    };
    check.module(package, export);
    check.prelude();
    check.sections();
    check.declarations(&shape);
    check.examples();
    check.hostile();
    match stories {
        Some((path, text)) => check.stories(path, text),
        None => check.fail(
            Code::C108,
            "the component has no `.stories.json` for its stories".to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn story_names_and_models_round_trip() {
        for name in ["Primary", "Size sm", "Eight options"] {
            assert_eq!(display_name(&story_model(name)), name);
        }
        assert_eq!(story_model(" A--b "), "story_a_b");
        assert_eq!(display_name("story_"), "");
    }
}
