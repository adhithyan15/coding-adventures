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

/// The budget of one projection.
pub(crate) struct ProjectionBudget {
    budget: CopyBudget,
    refused: Cell<bool>,
}

impl ProjectionBudget {
    pub(crate) fn new(bytes: usize) -> Self {
        Self {
            budget: CopyBudget::new(bytes),
            refused: Cell::new(false),
        }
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

    /// The one diagnostic of a projection that left copies out.
    pub(crate) fn diagnostics(&self) -> Vec<ParserDiagnostic> {
        if !self.refused.get() {
            return Vec::new();
        }
        vec![ParserDiagnostic::new(
            "projection-copy-limit",
            "text past the copy budget was not repeated into the projection",
        )]
    }
}

/// What a list of strings holds.
pub(crate) fn strings_cost<'a>(strings: impl IntoIterator<Item = &'a String>) -> usize {
    strings.into_iter().fold(0, |total: usize, string| {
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
    /// The distinct texts for one id, read the first time it is asked for.
    texts: RefCell<HashMap<&'d str, Rc<[String]>>>,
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

    /// The distinct label texts for `id`, in document order.
    pub(crate) fn texts(&self, id: &str) -> Rc<[String]> {
        let Some((&id, labels)) = self.labels.get_key_value(id) else {
            return Rc::from([]);
        };
        Rc::clone(self.texts.borrow_mut().entry(id).or_insert_with(|| {
            let mut seen = HashSet::new();
            labels
                .iter()
                .map(|label| crate::visible_text_for_nodes(&label.children))
                .filter(|text| !text.is_empty() && seen.insert(text.clone()))
                .collect()
        }))
    }
}

/// The text of each element with an id, for `aria-labelledby` and its kin.
pub(crate) struct IdTextIndex<'d> {
    budget: &'d ProjectionBudget,
    elements: HashMap<&'d str, Vec<&'d Element>>,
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
            texts: RefCell::default(),
        }
    }

    pub(crate) fn budget(&self) -> &'d ProjectionBudget {
        self.budget
    }

    /// The text of the first element with `id` that has any.
    pub(crate) fn text(&self, id: &str) -> Option<Rc<str>> {
        let (&id, found) = self.elements.get_key_value(id)?;
        self.texts
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| {
                found
                    .iter()
                    .map(|element| crate::visible_text_for_nodes(&element.children))
                    .find(|text| !text.is_empty())
                    .map(Rc::from)
            })
            .clone()
    }
}

/// The options of each `<datalist>`, built once and shared by every control
/// that names it.
pub(crate) struct DatalistIndex<'d> {
    /// The first `<datalist>` with each id.
    elements: HashMap<&'d str, &'d Element>,
    items: RefCell<HashMap<&'d str, Arc<[BrowserDatalistOption]>>>,
    values: RefCell<HashMap<&'d str, Arc<[String]>>>,
}

impl<'d> DatalistIndex<'d> {
    pub(crate) fn new(nodes: &'d [Node]) -> Self {
        let mut by_id = HashMap::new();
        for element in elements(nodes).filter(|element| element.name == "datalist") {
            if let Some(id) = element.attribute("id") {
                by_id.entry(id).or_insert(element);
            }
        }
        Self {
            elements: by_id,
            items: RefCell::default(),
            values: RefCell::default(),
        }
    }

    pub(crate) fn items(&self, id: &str) -> Arc<[BrowserDatalistOption]> {
        let Some((&id, element)) = self.elements.get_key_value(id) else {
            return Arc::default();
        };
        Arc::clone(
            self.items
                .borrow_mut()
                .entry(id)
                .or_insert_with(|| crate::collect_datalist_option_items(&element.children).into()),
        )
    }

    pub(crate) fn values(&self, id: &str) -> Arc<[String]> {
        let Some((&id, element)) = self.elements.get_key_value(id) else {
            return Arc::default();
        };
        Arc::clone(
            self.values
                .borrow_mut()
                .entry(id)
                .or_insert_with(|| crate::collect_datalist_options(&element.children).into()),
        )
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
