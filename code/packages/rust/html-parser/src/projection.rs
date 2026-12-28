//! # What a projection may copy
//!
//! The browser projections answer questions such as "what labels this input?"
//! by writing the answer *into* each record. The page wrote that answer once,
//! but every record that refers to it gets its own copy:
//!
//! ```text
//!   <label for=q>a long label</label>
//!   <input id=q>   -> labels: ["a long label"]
//!   <input id=q>   -> labels: ["a long label"]     one copy per reference
//! ```
//!
//! `references × referenced bytes` grows with the *square* of the page
//! (CWE-407 for the time, CWE-400 for the heap). Two tools bound it:
//!
//! * **Share** what has its own type. A datalist's options are built once and
//!   every control holds the same [`Arc`].
//! * **Charge** the rest to a [`ProjectionBudget`], the same kind of budget the
//!   parser keeps for the elements it copies (see [`crate::copy_budget`]).
//!
//! Each reference is allowed [`FREE_BYTES`] without charge, so an ordinary
//! page never touches the budget however large it is: what goes uncharged is
//! at most `references × FREE_BYTES`, which is linear in the input. Only the
//! excess is charged, [`COPIES`] times over, because a projected string is
//! usually written into several records.
//!
//! Text has a third shape. A record about an element holds the text *below*
//! it, so nested elements repeat the same words once per level:
//!
//! ```text
//!   <nav><ul><li><ul><li> a word
//!   nav: "a word"   ul: "a word"   li: "a word"   ul: "a word"   ...
//! ```
//!
//! Every read of text goes through [`ProjectionBudget::visible_text`] or
//! [`ProjectionBudget::raw_text`]. The first read of an element that has no
//! element children is free: that is the text's own copy, and all of them
//! together are no more than the page. Every other read is taken from an
//! allowance of [`TEXT_ALLOWANCE`] times what the tree holds, then from a
//! copy budget of its own; past both, only a short prefix is read.
//!
//! **Form values are never cut short.** What a form submits or a script would
//! read as a value (the text of an `<option>`, `<textarea>` or `<output>`) is
//! given whole or not at all. Each such element's text is its own, so it is
//! free, however many of its own records read it. Only when one of these
//! elements holds another, so that both claim the inner text, is the outer one
//! charged; refused, it is empty and the projection says
//! `form-value-unavailable`.
//!
//! An attribute that one element writes and another element's record repeats
//! is a reference. Names and URLs go through [`ProjectionBudget::whole`], all
//! or nothing; text that is only shown, such as a group's label, goes through
//! [`ProjectionBudget::string`], which keeps a prefix.
//!
//! What is uncharged is therefore at most one copy of the page, the allowance,
//! and [`FREE_BYTES`] for each reference and record: linear in the page,
//! though the last term can be many times its size.
//!
//! The indexes here also answer each lookup in constant time. Searching the
//! whole tree once per reference is itself quadratic.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use std::rc::Rc;
use std::sync::Arc;

use dom_core::{Element, Node};

use crate::copy_budget::CopyBudget;
use crate::{BrowserDatalistOption, ParserDiagnostic};

/// Count tree nodes a projection reads, in unit tests, so that they can assert
/// how its cost grows without timing anything.
pub(crate) fn work(_units: usize) {
    #[cfg(test)]
    crate::open_stack::work::add(_units);
}

/// What one reference may copy before the budget is charged.
pub(crate) const FREE_BYTES: usize = 256;

/// How many records a projected string is assumed to be written into.
const COPIES: usize = 4;

/// How many times over a tree's own text may be repeated by the records of the
/// elements around it before the copy budget is charged.
const TEXT_ALLOWANCE: usize = 8;

/// What is below one element, read once.
#[derive(Clone, Copy, Default)]
struct Measure {
    /// Bytes of visible text, plus one for each node, so that markup with no
    /// text still has a size.
    visible: usize,
    /// The same for `textContent`, which keeps what `visible` leaves out.
    raw: usize,
    /// Whether the visible text is anything but whitespace.
    has_text: bool,
    /// What the datalist option records below would hold.
    options: usize,
    /// Whether there is an element with a form value here or below.
    holds_value: bool,
}

impl Measure {
    fn add(&mut self, other: Measure) {
        self.visible = self.visible.saturating_add(other.visible);
        self.raw = self.raw.saturating_add(other.raw);
        self.has_text |= other.has_text;
        self.options = self.options.saturating_add(other.options);
        self.holds_value |= other.holds_value;
    }
}

/// Where an element sits in the source it was parsed from.
///
/// The browser projections are built apart: one lists a form's controls, the
/// other what is rendered. Each records this position, so that a consumer can
/// tell that two records describe one element without comparing what the page
/// wrote on it, which need not be unique.
#[derive(Clone, Copy)]
struct SourcePosition {
    /// The element's index among all elements, in preorder.
    node: usize,
    /// For a `<form>` of the document, its index among those forms.
    form: Option<usize>,
}

/// Label texts and their [`strings_cost`].
type CostedTexts = (Rc<[String]>, usize);

/// The budget of one projection.
pub(crate) struct ProjectionBudget {
    budget: CopyBudget,
    /// Descendant text is charged apart from the other copies: the first
    /// refusal closes a [`CopyBudget`] for good, and nested text running out
    /// must not also drop labels or form controls.
    text_budget: CopyBudget,
    /// Form values that repeat another's text. Kept apart, so that nothing
    /// merely shown can use it up.
    value_budget: CopyBudget,
    value_lost: Cell<bool>,
    text_allowance: Cell<usize>,
    refused: Cell<bool>,
    /// The leaf texts already read once, by the address of their nodes.
    claimed: RefCell<HashSet<*const Node>>,
    /// See [`SourcePosition`].
    positions: HashMap<*const Element, SourcePosition>,
    /// [`Measure`] of each element asked about. The keys are addresses in the
    /// one tree being projected, which outlives the budget.
    measures: RefCell<HashMap<*const Element, Measure>>,
}

impl ProjectionBudget {
    pub(crate) fn new(bytes: usize) -> Self {
        Self {
            budget: CopyBudget::new(bytes),
            text_budget: CopyBudget::new(bytes),
            value_budget: CopyBudget::new(bytes),
            value_lost: Cell::new(false),
            text_allowance: Cell::new(0),
            refused: Cell::new(false),
            claimed: RefCell::default(),
            positions: HashMap::new(),
            measures: RefCell::default(),
        }
    }

    /// Give every element under `source` its position, and every `<form>`
    /// under `forms_in` its form index.
    ///
    /// `source` is the whole tree a caller passed, so that projections of
    /// different parts of one document agree. `forms_in` is the part whose
    /// forms are listed. A `<template>`'s contents are not in the document, so
    /// a form written there is not one of its forms.
    pub(crate) fn number_sources(&mut self, source: &[Node], forms_in: &[Node]) {
        for (node, element) in elements(source).enumerate() {
            self.positions
                .insert(element, SourcePosition { node, form: None });
        }
        let mut forms = 0;
        let mut stack: Vec<&Node> = forms_in.iter().rev().collect();
        while let Some(node) = stack.pop() {
            let Node::Element(element) = node else {
                continue;
            };
            if element.name == "template" {
                continue;
            }
            if element.name == "form" {
                if let Some(position) = self.positions.get_mut(&(element as *const Element)) {
                    position.form = Some(forms);
                    forms += 1;
                }
            }
            stack.extend(element.children.iter().rev());
        }
    }

    pub(crate) fn source_node(&self, element: &Element) -> Option<usize> {
        self.positions
            .get(&(element as *const Element))
            .map(|position| position.node)
    }

    pub(crate) fn form_index(&self, element: &Element) -> Option<usize> {
        self.positions
            .get(&(element as *const Element))
            .and_then(|position| position.form)
    }

    /// A budget for projecting `nodes`, with the text allowance their size
    /// earns.
    pub(crate) fn for_tree(bytes: usize, nodes: &[Node]) -> Self {
        let budget = Self::new(bytes);
        let size = budget.measure(nodes).raw;
        budget
            .text_allowance
            .set(size.saturating_mul(TEXT_ALLOWANCE));
        budget
    }

    /// May one reference copy `bytes`? Small copies always may.
    pub(crate) fn copy(&self, bytes: usize) -> bool {
        let excess = bytes.saturating_sub(FREE_BYTES);
        let allowed = excess == 0 || self.budget.charge(excess.saturating_mul(COPIES));
        if !allowed {
            self.refused.set(true);
        }
        allowed
    }

    /// A reference's copy of `value`: all of it while the budget lasts,
    /// otherwise a prefix of at most [`FREE_BYTES`].
    pub(crate) fn string(&self, value: &str) -> String {
        if self.copy(value.len()) {
            return value.to_string();
        }
        let mut end = FREE_BYTES;
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        value[..end].to_string()
    }

    /// Whether this is the first read of text that no other element owns.
    fn first_copy(&self, nodes: &[Node]) -> bool {
        !nodes.iter().any(|node| matches!(node, Node::Element(_)))
            && self.claimed.borrow_mut().insert(nodes.as_ptr())
    }

    /// Measure `nodes`, remembering each element, so that no subtree is read
    /// more than once however often it is asked about. Recursion is bounded by
    /// the tree depth the projections are given.
    fn measure(&self, nodes: &[Node]) -> Measure {
        let mut total = Measure::default();
        for node in nodes {
            match node {
                Node::Element(element) => total.add(self.measure_element(element)),
                Node::Text(text) => total.add(Measure {
                    visible: text.data.len().saturating_add(1),
                    raw: text.data.len().saturating_add(1),
                    has_text: !text.data.chars().all(char::is_whitespace),
                    options: 0,
                    holds_value: false,
                }),
                _ => total.add(Measure {
                    visible: 1,
                    raw: 1,
                    ..Measure::default()
                }),
            }
        }
        total
    }

    fn measure_element(&self, element: &Element) -> Measure {
        let key = element as *const Element;
        if let Some(&known) = self.measures.borrow().get(&key) {
            return known;
        }
        work(element.children.len());
        let mut measure = self.measure(&element.children);
        if crate::is_browser_invisible_element(&element.name) {
            measure = Measure {
                raw: measure.raw,
                // A datalist is not shown, but its options are still listed.
                options: measure.options,
                holds_value: measure.holds_value,
                ..Measure::default()
            };
        }
        measure.visible = measure.visible.saturating_add(1);
        measure.raw = measure.raw.saturating_add(1);
        measure.holds_value |= has_form_value(element);
        if element.name == "option" {
            // One record, its value, label and display text. Options inside
            // an option are not listed, so what is below does not add more.
            let attributes: usize = ["value", "label"]
                .iter()
                .filter_map(|name| element.attribute(name))
                .map(str::len)
                .sum();
            measure.options = size_of::<BrowserDatalistOption>()
                .saturating_add(attributes)
                .saturating_add(measure.visible.saturating_mul(2));
        }
        self.measures.borrow_mut().insert(key, measure);
        measure
    }

    /// May one record copy `bytes` of the text below an element?
    fn descendant_text(&self, bytes: usize) -> bool {
        let excess = bytes.saturating_sub(FREE_BYTES);
        if let Some(rest) = self.text_allowance.get().checked_sub(excess) {
            self.text_allowance.set(rest);
            return true;
        }
        let allowed = self.text_budget.charge(excess.saturating_mul(COPIES));
        if !allowed {
            self.refused.set(true);
        }
        allowed
    }

    /// A reference's copy of `value`, all of it or, past the budget, none.
    pub(crate) fn whole(&self, value: &str) -> Option<String> {
        self.copy(value.len()).then(|| value.to_string())
    }

    /// The whole text of an element that has a form value, or `None` when the
    /// text is shared with another such element and past the budget.
    pub(crate) fn value_text(&self, element: &Element, visible: bool) -> Option<String> {
        let below = self.measure(&element.children);
        let bytes = if visible { below.visible } else { below.raw };
        let excess = bytes.saturating_sub(FREE_BYTES);
        // With no other value below, the text is this element's alone.
        if below.holds_value
            && excess > 0
            && !self.value_budget.charge(excess.saturating_mul(COPIES))
        {
            self.refused.set(true);
            self.value_lost.set(true);
            return None;
        }
        Some(if visible {
            crate::visible_text_for_nodes(&element.children)
        } else {
            crate::element_raw_text(element)
        })
    }

    /// The visible text of `element`, for one record. A form value is whole or
    /// empty. Other text is whole within the allowance and budget, otherwise a
    /// prefix of about [`FREE_BYTES`].
    pub(crate) fn visible_text(&self, element: &Element) -> String {
        if has_form_value(element) {
            return self.value_text(element, true).unwrap_or_default();
        }
        let nodes = &element.children;
        if self.first_copy(nodes) || self.descendant_text(self.measure(nodes).visible) {
            crate::visible_text_for_nodes(nodes)
        } else {
            let mut text = String::new();
            prefix(nodes, true, &mut Prefix::new(), &mut text);
            crate::collapse_html_whitespace(&text)
        }
    }

    /// The `textContent` of `element`, bounded as [`Self::visible_text`] is.
    pub(crate) fn raw_text(&self, element: &Element) -> String {
        if has_form_value(element) {
            return self.value_text(element, false).unwrap_or_default();
        }
        let nodes = &element.children;
        if self.first_copy(nodes) || self.descendant_text(self.measure(nodes).raw) {
            crate::element_raw_text(element)
        } else {
            let mut text = String::new();
            prefix(nodes, false, &mut Prefix::new(), &mut text);
            text
        }
    }

    /// [`Self::raw_text`] with its whitespace collapsed.
    pub(crate) fn element_text(&self, element: &Element) -> String {
        crate::collapse_html_whitespace(&self.raw_text(element))
    }

    /// Whether `element` has any visible text, without building it.
    fn has_text(&self, element: &Element) -> bool {
        self.measure(&element.children).has_text
    }

    /// The one diagnostic of a projection that left copies out.
    pub(crate) fn diagnostics(&self) -> Vec<ParserDiagnostic> {
        let mut diagnostics = Vec::new();
        if self.refused.get() {
            diagnostics.push(ParserDiagnostic::new(
                "projection-copy-limit",
                "text past the copy budget was not repeated into the projection",
            ));
        }
        if self.value_lost.get() {
            diagnostics.push(ParserDiagnostic::new(
                crate::FORM_VALUE_UNAVAILABLE,
                "a form value past the copy budget was left empty",
            ));
        }
        diagnostics
    }
}

/// Whether the text of `element` is what a form would submit, or what a script
/// reads as its value.
fn has_form_value(element: &Element) -> bool {
    matches!(element.name.as_str(), "option" | "output" | "textarea")
}

/// What a refused copy may still read. Nodes are counted apart from bytes so
/// that text under many wrappers is still reached, and both are constants, so
/// that a refused copy costs no more time than it does memory.
struct Prefix {
    bytes: usize,
    nodes: usize,
}

impl Prefix {
    fn new() -> Self {
        Self {
            bytes: FREE_BYTES,
            nodes: 4 * crate::MAX_TREE_DEPTH,
        }
    }
}

/// Gather the start of the text under `nodes`, within `left`.
fn prefix(nodes: &[Node], visible: bool, left: &mut Prefix, text: &mut String) {
    for node in nodes {
        if left.bytes == 0 || left.nodes == 0 {
            return;
        }
        left.nodes -= 1;
        match node {
            Node::Text(value) => {
                let mut end = value.data.len().min(left.bytes);
                while !value.data.is_char_boundary(end) {
                    end -= 1;
                }
                // A character that does not fit ends the prefix.
                left.bytes = if end < value.data.len() {
                    0
                } else {
                    left.bytes - end
                };
                text.push_str(&value.data[..end]);
            }
            Node::Element(element)
                if visible && crate::is_browser_invisible_element(&element.name) => {}
            Node::Element(element) => {
                prefix(&element.children, visible, left, text);
                if visible {
                    text.push(' ');
                }
            }
            _ => {}
        }
    }
}

/// What a list of strings holds.
pub(crate) fn strings_cost<'a>(strings: impl IntoIterator<Item = &'a String>) -> usize {
    strings.into_iter().fold(0, |total: usize, string| {
        work(1);
        total.saturating_add(string.len() + size_of::<String>())
    })
}

/// Every element under `nodes`, in document (preorder) order. A heap stack, so
/// the depth of the tree does not matter.
pub(crate) fn elements(nodes: &[Node]) -> impl Iterator<Item = &Element> {
    let mut stack = vec![nodes.iter()];
    std::iter::from_fn(move || loop {
        match stack.last_mut()?.next() {
            Some(Node::Element(element)) => {
                stack.push(element.children.iter());
                work(1);
                return Some(element);
            }
            Some(_) => {}
            None => {
                stack.pop();
            }
        }
    })
}

/// The texts of `<label for=…>`, by the id they name.
pub(crate) struct LabelIndex<'d> {
    budget: &'d ProjectionBudget,
    labels: HashMap<&'d str, Vec<&'d Element>>,
    /// The distinct texts for one id and what they cost to copy, read the
    /// first time the id is asked for. The cost is kept too: adding it up
    /// again for every control that shares the id would be quadratic.
    texts: RefCell<HashMap<&'d str, CostedTexts>>,
}

impl<'d> LabelIndex<'d> {
    pub(crate) fn new(nodes: &'d [Node], budget: &'d ProjectionBudget) -> Self {
        let mut labels: HashMap<&str, Vec<&Element>> = HashMap::new();
        for element in elements(nodes).filter(|element| element.name == "label") {
            if let Some(id) = element.attribute("for") {
                labels.entry(id).or_default().push(element);
            }
        }
        Self {
            budget,
            labels,
            texts: RefCell::default(),
        }
    }

    pub(crate) fn budget(&self) -> &'d ProjectionBudget {
        self.budget
    }

    /// The distinct label texts for `id`, in document order, and their
    /// [`strings_cost`].
    pub(crate) fn texts(&self, id: &str) -> CostedTexts {
        let Some((&id, labels)) = self.labels.get_key_value(id) else {
            return (Rc::from([]), 0);
        };
        let mut cache = self.texts.borrow_mut();
        let (texts, cost) = cache.entry(id).or_insert_with(|| {
            let mut seen = HashSet::new();
            let texts: Rc<[String]> = labels
                .iter()
                .map(|label| self.budget.visible_text(label))
                .filter(|text| !text.is_empty() && seen.insert(text.clone()))
                .collect();
            let cost = strings_cost(texts.iter());
            (texts, cost)
        });
        (Rc::clone(texts), *cost)
    }
}

/// The text of each element with an id, for `aria-labelledby` and its kin.
pub(crate) struct IdTextIndex<'d> {
    budget: &'d ProjectionBudget,
    elements: HashMap<&'d str, Vec<&'d Element>>,
    /// The first element with each id that has any text, found once: a page
    /// may repeat an id and refer to it any number of times.
    with_text: RefCell<HashMap<&'d str, Option<&'d Element>>>,
    /// Read the first time an id is referred to. Nested elements with ids would
    /// otherwise each store the text below them, referred to or not.
    texts: RefCell<HashMap<&'d str, Option<Rc<str>>>>,
}

impl<'d> IdTextIndex<'d> {
    pub(crate) fn new(nodes: &'d [Node], budget: &'d ProjectionBudget) -> Self {
        let mut by_id: HashMap<&str, Vec<&Element>> = HashMap::new();
        for element in elements(nodes) {
            if let Some(id) = element.attribute("id") {
                by_id.entry(id).or_default().push(element);
            }
        }
        Self {
            budget,
            elements: by_id,
            with_text: RefCell::default(),
            texts: RefCell::default(),
        }
    }

    pub(crate) fn budget(&self) -> &'d ProjectionBudget {
        self.budget
    }

    /// Whether `id` names an element with any visible text. Cheaper than
    /// [`Self::text`], and copies nothing.
    pub(crate) fn has_text(&self, id: &str) -> bool {
        self.first_with_text(id).is_some()
    }

    fn first_with_text(&self, id: &str) -> Option<&'d Element> {
        let (&id, found) = self.elements.get_key_value(id)?;
        *self.with_text.borrow_mut().entry(id).or_insert_with(|| {
            found
                .iter()
                .copied()
                .find(|element| self.budget.has_text(element))
        })
    }

    /// The text of the first element with `id` that has any.
    pub(crate) fn text(&self, id: &str) -> Option<Rc<str>> {
        let (&id, _) = self.elements.get_key_value(id)?;
        self.texts
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| {
                self.first_with_text(id)
                    .map(|element| Rc::from(self.budget.visible_text(element)))
            })
            .clone()
    }
}

/// The options of each `<datalist>`, built once and shared by every control
/// that names it.
///
/// The standard's suggestions are all `<option>` descendants of the datalist,
/// those inside a nested datalist included, so a nested list repeats options of
/// the one around it. Lists with no datalist around them are disjoint and cost
/// nothing; a nested list is charged to the budget before it is built.
pub(crate) struct DatalistIndex<'d> {
    budget: &'d ProjectionBudget,
    /// The first `<datalist>` with each id, and whether it is nested.
    elements: HashMap<&'d str, (&'d Element, bool)>,
    items: RefCell<HashMap<&'d str, Arc<[BrowserDatalistOption]>>>,
    values: RefCell<HashMap<&'d str, Arc<[String]>>>,
}

impl<'d> DatalistIndex<'d> {
    pub(crate) fn new(nodes: &'d [Node], budget: &'d ProjectionBudget) -> Self {
        let mut by_id = HashMap::new();
        // Each node still to visit, and whether a datalist is around it.
        let mut stack: Vec<(&Node, bool)> = nodes.iter().rev().map(|node| (node, false)).collect();
        while let Some((node, nested)) = stack.pop() {
            let Node::Element(element) = node else {
                continue;
            };
            work(1);
            let is_datalist = element.name == "datalist";
            if is_datalist {
                if let Some(id) = element.attribute("id") {
                    by_id.entry(id).or_insert((element, nested));
                }
            }
            stack.extend(
                element
                    .children
                    .iter()
                    .rev()
                    .map(|child| (child, nested || is_datalist)),
            );
        }
        Self {
            budget,
            elements: by_id,
            items: RefCell::default(),
            values: RefCell::default(),
        }
    }

    /// Whether the list may be built.
    fn affords(&self, element: &Element, nested: bool) -> bool {
        !nested
            || self
                .budget
                .copy(self.budget.measure(&element.children).options)
    }

    pub(crate) fn items(&self, id: &str) -> Arc<[BrowserDatalistOption]> {
        let Some((&id, &(element, nested))) = self.elements.get_key_value(id) else {
            return Arc::default();
        };
        Arc::clone(self.items.borrow_mut().entry(id).or_insert_with(|| {
            if self.affords(element, nested) {
                crate::collect_datalist_option_items(&element.children, self.budget).into()
            } else {
                Arc::default()
            }
        }))
    }

    pub(crate) fn values(&self, id: &str) -> Arc<[String]> {
        let Some((&id, &(element, nested))) = self.elements.get_key_value(id) else {
            return Arc::default();
        };
        Arc::clone(self.values.borrow_mut().entry(id).or_insert_with(|| {
            if self.affords(element, nested) {
                crate::collect_datalist_options(&element.children, self.budget).into()
            } else {
                Arc::default()
            }
        }))
    }
}

/// The base URL and base target a projection resolves with.
///
/// `nodes` must hold every element the projection resolves, the head's
/// included, and the answer must be had before any of them is resolved.
///
/// Both are written once in `<base>` and copied into every link, so their
/// excess is charged for all the references at once. A base that does not fit
/// is not used: relative URLs stay unresolved, which is safer than resolving
/// only the first of them.
pub(crate) fn affordable_base<'a>(
    nodes: &[Node],
    base_href: Option<&'a str>,
    base_target: Option<&'a str>,
    budget: &ProjectionBudget,
) -> (Option<&'a str>, Option<&'a str>) {
    let href_len = base_href.map_or(0, str::len);
    let target_len = base_target.map_or(0, str::len);
    if href_len <= FREE_BYTES && target_len <= FREE_BYTES {
        return (base_href, base_target);
    }
    // A reference that keeps the query copies the whole base; others only
    // what precedes it.
    let path_len = base_href
        .and_then(|href| href.split(['?', '#']).next())
        .map_or(0, str::len);
    let mut href_cost: usize = 0;
    let mut target_cost: usize = 0;
    for element in elements(nodes) {
        for attribute in &element.attributes {
            let references = match attribute.name.as_str() {
                "href" | "src" | "action" | "formaction" | "data" | "cite" | "poster"
                | "itemid" => 1,
                "ping" | "srcset" | "imagesrcset" | "attributionsrc" => attribute
                    .value
                    .split(|c: char| c.is_ascii_whitespace() || c == ',')
                    .filter(|token| !token.is_empty())
                    .count(),
                _ => continue,
            };
            let copied = if attribute.value.trim_start().starts_with(['#', '?']) {
                href_len
            } else {
                path_len
            };
            href_cost = href_cost
                .saturating_add(copied.saturating_sub(FREE_BYTES).saturating_mul(references));
        }
        // Any element can be a command element, which repeats the base target.
        target_cost = target_cost.saturating_add(target_len.saturating_sub(FREE_BYTES));
    }
    // `copy` forgives `FREE_BYTES` once, which the sum can bear.
    (
        base_href.filter(|_| budget.copy(href_cost)),
        base_target.filter(|_| budget.copy(target_cost)),
    )
}
