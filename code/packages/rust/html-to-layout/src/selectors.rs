//! Selectors: turning a parsed `complex_selector` into something that can be
//! matched against an element and its ancestors.
//!
//! # The descendant combinator is whitespace
//!
//! The lexer skips whitespace, so `css-parser` splits compound selectors where
//! the source had a gap. Here every `compound_selector` node is one compound,
//! and two that follow each other with no `>` between them are a descendant
//! step.
//!
//! # Specificity
//!
//! Specificity counts ids, then classes/attributes/pseudo-classes, then
//! types/pseudo-elements, compared in that order; a `style` attribute beats all
//! of them. A selector holds at most [`MAX_SELECTOR_PARTS`] parts, and each
//! counter saturates, so no page can overflow one.

use coding_adventures_css_lexer::decode_css_escapes;
use coding_adventures_html_parser::BrowserRenderNode;
use lexer::token::{Token, TOKEN_PRECEDED_BY_SPACE};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

use crate::budget::{units, WorkBudget};
use crate::limits::{MAX_SELECTOR_COMPOUNDS, MAX_SELECTOR_PARTS};
use crate::{child_nodes, node_attribute};

/// How much a declaration weighs in the cascade. The derived order is the CSS
/// one: fields are compared first to last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Specificity {
    /// True only for a `style` attribute.
    pub inline: bool,
    pub ids: u32,
    pub classes: u32,
    pub types: u32,
}

impl Specificity {
    pub(crate) const INLINE: Self = Self {
        inline: true,
        ids: 0,
        classes: 0,
        types: 0,
    };

    pub(crate) fn add(self, other: Self) -> Self {
        Self {
            inline: self.inline | other.inline,
            ids: self.ids.saturating_add(other.ids),
            classes: self.classes.saturating_add(other.classes),
            types: self.types.saturating_add(other.types),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Selector {
    compounds: Vec<CompoundSelector>,
    /// `relations[i]` joins `compounds[i]` to `compounds[i + 1]`.
    relations: Vec<SelectorRelation>,
    pub(crate) specificity: Specificity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectorRelation {
    Descendant,
    Child,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct CompoundSelector {
    tag: Option<String>,
    ids: Vec<String>,
    classes: Vec<String>,
    attributes: Vec<AttributeSelector>,
    link_state: Option<LinkState>,
    structural: Vec<StructuralPseudo>,
    root: bool,
    pseudo_element: Option<PseudoElement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PseudoElement {
    Before,
    After,
    Marker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AttributeSelector {
    name: String,
    /// The matcher and its operand; `[disabled]` has neither.
    test: Option<(String, String)>,
    case_insensitive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StructuralPseudo {
    First,
    Last,
    Nth(usize),
}

/// Where a link leads: what history is asked about.
pub(crate) fn link_target(node: &BrowserRenderNode) -> Option<&str> {
    node.resolved_href.as_deref().or(node.href.as_deref())
}

/// Where an element sits among its element siblings, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NodePosition {
    pub index: usize,
    pub count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkState {
    Link,
    Visited,
}

/// Read one `complex_selector`. `None` means the selector is invalid or names
/// something this crate does not support, so it must never match: unlike a
/// forgiven declaration, a forgiven selector part would widen the match.
pub(crate) fn parse_selector(node: &GrammarASTNode) -> Option<Selector> {
    let mut builder = Builder {
        compounds: Vec::new(),
        relations: Vec::new(),
        current: CompoundSelector::default(),
        pending: None,
        parts: 0,
        specificity: Specificity::default(),
    };
    for child in child_nodes(node) {
        match child.rule_name.as_str() {
            "compound_selector" => {
                builder.start_compound(first_token(child)?)?;
                for part in child_nodes(child) {
                    builder.add(part)?;
                }
            }
            "combinator" => {
                // `+` and `~` look sideways, which the layout walk cannot.
                (first_token(child)?.value == ">").then_some(())?;
                builder.pending = Some(SelectorRelation::Child);
            }
            _ => {}
        }
    }
    builder.finish()
}

struct Builder {
    compounds: Vec<CompoundSelector>,
    relations: Vec<SelectorRelation>,
    current: CompoundSelector,
    /// A combinator seen since the previous compound.
    pending: Option<SelectorRelation>,
    parts: usize,
    specificity: Specificity,
}

impl Builder {
    /// Close the current compound, if it holds anything, before the next one.
    fn start_compound(&mut self, first: &Token) -> Option<()> {
        if self.parts == 0 {
            return Some(());
        }
        // Two compounds need something between them. The grammar also reads
        // `div/**/p` as two, which CSS does not.
        let spaced = first.flags.unwrap_or(0) & TOKEN_PRECEDED_BY_SPACE != 0;
        if self.pending.is_none() && !spaced {
            return None;
        }
        // A pseudo-element ends its selector.
        if self.current.pseudo_element.is_some() {
            return None;
        }
        self.compounds.push(std::mem::take(&mut self.current));
        self.relations
            .push(self.pending.take().unwrap_or(SelectorRelation::Descendant));
        (self.compounds.len() < MAX_SELECTOR_COMPOUNDS).then_some(())
    }

    fn add(&mut self, part: &GrammarASTNode) -> Option<()> {
        let mut tokens = Vec::new();
        collect(part, &mut tokens);
        self.parts = self.parts.saturating_add(1);
        if self.parts > MAX_SELECTOR_PARTS {
            return None;
        }
        self.simple(part, &tokens)
    }

    /// Add one simple or subclass selector to the current compound.
    fn simple(&mut self, part: &GrammarASTNode, tokens: &[&Token]) -> Option<()> {
        // `subclass_selector` wraps the node that says which kind this is.
        let node = if part.rule_name == "subclass_selector" {
            child_nodes(part).into_iter().next()?
        } else {
            part
        };
        // `. a` and `: first-child` are not selectors.
        if matches!(
            node.rule_name.as_str(),
            "class_selector" | "pseudo_class" | "pseudo_element"
        ) && tokens.get(1)?.flags.unwrap_or(0) & TOKEN_PRECEDED_BY_SPACE != 0
        {
            return None;
        }
        let mut weight = Specificity::default();
        let compound = &mut self.current;
        match node.rule_name.as_str() {
            "simple_selector" => {
                let tag = type_selector_name(&tokens.first()?.value);
                weight.types = u32::from(tag != "*");
                compound.tag = Some(tag);
            }
            "class_selector" => {
                compound
                    .classes
                    .push(decode_css_escapes(&tokens.get(1)?.value).into_owned());
                weight.classes = 1;
            }
            "id_selector" => {
                let id = tokens.first()?.value.trim_start_matches('#');
                compound.ids.push(decode_css_escapes(id).into_owned());
                weight.ids = 1;
            }
            "attribute_selector" => {
                compound.attributes.push(parse_attribute_selector(tokens)?);
                weight.classes = 1;
            }
            "pseudo_class" => {
                weight.classes = 1;
                let name = tokens.get(1)?.value.to_ascii_lowercase();
                match name.as_str() {
                    "visited" => compound.set_link_state(LinkState::Visited)?,
                    "link" => compound.set_link_state(LinkState::Link)?,
                    "root" => compound.root = true,
                    "first-child" => compound.structural.push(StructuralPseudo::First),
                    "last-child" => compound.structural.push(StructuralPseudo::Last),
                    // Only a plain position; `2n+1`, `odd` are unsupported.
                    "nth-child(" if tokens.len() == 4 => {
                        let index = tokens.get(2)?.value.parse().ok()?;
                        compound.structural.push(StructuralPseudo::Nth(index));
                    }
                    _ => return None,
                }
            }
            "pseudo_element" => {
                weight.types = 1;
                compound.pseudo_element =
                    Some(match tokens.get(1)?.value.to_ascii_lowercase().as_str() {
                        "before" => PseudoElement::Before,
                        "after" => PseudoElement::After,
                        "marker" => PseudoElement::Marker,
                        _ => return None,
                    });
            }
            _ => return None,
        }
        self.specificity = self.specificity.add(weight);
        Some(())
    }

    fn finish(mut self) -> Option<Selector> {
        (self.parts > 0).then_some(())?;
        self.compounds.push(self.current);
        Some(Selector {
            compounds: self.compounds,
            relations: self.relations,
            specificity: self.specificity,
        })
    }
}

fn collect<'a>(node: &'a GrammarASTNode, tokens: &mut Vec<&'a Token>) {
    for child in &node.children {
        match child {
            ASTNodeOrToken::Node(node) => collect(node, tokens),
            ASTNodeOrToken::Token(token) => tokens.push(token),
        }
    }
}

fn first_token(node: &GrammarASTNode) -> Option<&Token> {
    let mut tokens = Vec::new();
    collect(node, &mut tokens);
    tokens.first().copied()
}

/// The element name a type selector asks for.
///
/// `\*` is an element literally named `*`, not the universal selector, so it
/// stays as written and matches nothing.
fn type_selector_name(written: &str) -> String {
    let decoded = decode_css_escapes(written).to_ascii_lowercase();
    if decoded == "*" && written != "*" {
        written.to_string()
    } else {
        decoded
    }
}

/// `[`, name, then optionally matcher, operand and flag, then `]`. The
/// brackets are removed by position: a string operand may itself be `]`.
fn parse_attribute_selector(tokens: &[&Token]) -> Option<AttributeSelector> {
    let inner = tokens.get(1..tokens.len().checked_sub(1)?)?;
    let name = decode_css_escapes(&inner.first()?.value).to_ascii_lowercase();
    let test = match inner.get(1..3) {
        Some([operator, value]) => Some((
            operator.value.clone(),
            decode_css_escapes(&value.value).into_owned(),
        )),
        _ => None,
    };
    let case_insensitive = inner
        .get(3)
        .is_some_and(|flag| flag.value.eq_ignore_ascii_case("i"));
    Some(AttributeSelector {
        name,
        test,
        case_insensitive,
    })
}

impl Selector {
    pub(crate) fn pseudo_element(&self) -> Option<PseudoElement> {
        self.compounds
            .last()
            .and_then(|compound| compound.pseudo_element)
    }

    /// Match right to left: the last compound against `node`, the others
    /// against its `ancestors` (outermost first).
    ///
    /// Matching never asks about history: `:visited` matches every link, and
    /// `chosen` is told which element each compound took (its index, then the
    /// element), so the caller can ask about exactly those links afterwards.
    /// A compound tried again after backtracking is reported again; the last
    /// report per index is the one the match stands on.
    ///
    /// A descendant step may have several candidate ancestors. Taking the
    /// nearest is right unless a later `>` step then fails, so the matcher
    /// remembers the last descendant choice and retries one level higher, the
    /// way a glob matcher backtracks to its last `*`. Only the latest choice
    /// ever needs retrying, so the work is at most
    /// `compounds x ancestors`.
    pub(crate) fn matches<'n>(
        &self,
        node: &'n BrowserRenderNode,
        ancestors: &[&'n BrowserRenderNode],
        position: Option<NodePosition>,
        work: &WorkBudget,
        chosen: &mut impl FnMut(usize, &'n BrowserRenderNode),
    ) -> bool {
        let Some((last, rest)) = self.compounds.split_last() else {
            return false;
        };
        if !last.matches(node, position, work) {
            return false;
        }
        chosen(rest.len(), node);
        // `pending` compounds of `rest` are still unmatched, and only the
        // first `limit` ancestors are available to them.
        let mut pending = rest.len();
        let mut limit = ancestors.len();
        let mut retry = None;
        while pending > 0 {
            let below = pending.saturating_sub(1);
            let (Some(compound), Some(relation)) = (rest.get(below), self.relations.get(below))
            else {
                return false;
            };
            let descendant = *relation == SelectorRelation::Descendant;
            let ancestor = |at: usize| ancestors.get(at).copied();
            let found = if descendant {
                (0..limit)
                    .rev()
                    .find(|at| {
                        ancestor(*at)
                            .is_some_and(|node| compound.matches(node, None, work))
                    })
            } else {
                limit
                    .checked_sub(1)
                    .filter(|at| {
                        ancestor(*at)
                            .is_some_and(|node| compound.matches(node, None, work))
                    })
            };
            match found {
                Some(at) => {
                    if let Some(node) = ancestor(at) {
                        chosen(below, node);
                    }
                    if descendant {
                        retry = Some((pending, at));
                    }
                    pending = below;
                    limit = at;
                }
                // A descendant step that found nothing has already searched
                // every ancestor, so no earlier choice can help it.
                None if descendant => return false,
                None => match retry.take() {
                    Some(choice) => (pending, limit) = choice,
                    None => return false,
                },
            }
        }
        true
    }

    /// The number of compounds, which is one past the largest index
    /// [`Selector::matches`] reports.
    pub(crate) fn compound_count(&self) -> usize {
        self.compounds.len()
    }

    /// The link whose history `element`, taken by compound `index`, depends
    /// on. `None` for a compound that does not say `:visited`.
    pub(crate) fn history_link<'n>(
        &self,
        index: usize,
        element: &'n BrowserRenderNode,
    ) -> Option<&'n BrowserRenderNode> {
        let compound = self.compounds.get(index)?;
        (compound.link_state == Some(LinkState::Visited) && link_target(element).is_some())
            .then_some(element)
    }

    /// Whether matching this selector asks which links were visited.
    pub(crate) fn uses_history(&self) -> bool {
        self.compounds
            .iter()
            .any(|compound| matches!(compound.link_state, Some(LinkState::Visited)))
    }

    /// Whether this selector styles the synthetic document box: a lone
    /// `body` or `:root`.
    pub(crate) fn matches_virtual_body(&self) -> bool {
        let [compound] = self.compounds.as_slice() else {
            return false;
        };
        let named = match compound.tag.as_deref() {
            Some("body") => true,
            None | Some("*") => compound.root,
            _ => false,
        };
        named
            && compound.ids.is_empty()
            && compound.classes.is_empty()
            && compound.attributes.is_empty()
            && compound.link_state.is_none()
            && compound.structural.is_empty()
            && compound.pseudo_element.is_none()
    }
}

impl CompoundSelector {
    /// One unit per simple selector (at least one), plus the class comparisons, which grow
    /// with the element's class list as well as the selector's.
    fn cost(&self, node: &BrowserRenderNode) -> u64 {
        let parts = self
            .ids
            .len()
            .saturating_add(self.classes.len())
            .saturating_add(self.attributes.len())
            .saturating_add(self.structural.len())
            .saturating_add(usize::from(self.tag.is_some()));
        let comparisons = self.classes.len().saturating_mul(node.classes.len());
        (units(comparisons) >> 6).saturating_add(units(parts.max(1)))
    }

    /// `:link` and `:visited` exclude each other, so a compound asking for
    /// both is one that can never match: `None`.
    fn set_link_state(&mut self, state: LinkState) -> Option<()> {
        let other = self.link_state.replace(state);
        other.is_none_or(|other| other == state).then_some(())
    }

    fn matches(
        &self,
        node: &BrowserRenderNode,
        position: Option<NodePosition>,
        work: &WorkBudget,
    ) -> bool {
        // Each test of a compound against an element is paid for first, by
        // its size.
        if !work.charge(self.cost(node)) {
            return false;
        }
        // Selectors match elements. A text run has no name and only inherits,
        // so `*` must not restyle it over its parent's winner. The document
        // root is the synthetic box, never a rendered node.
        if node.name.is_none() || self.root {
            return false;
        }
        if self
            .tag
            .as_deref()
            .is_some_and(|tag| tag != "*" && node.name.as_deref() != Some(tag))
        {
            return false;
        }
        if self.ids.iter().any(|id| node.id.as_ref() != Some(id)) {
            return false;
        }
        if self.classes.iter().any(|class| !node.classes.contains(class)) {
            return false;
        }
        if self
            .attributes
            .iter()
            .any(|selector| !selector.matches(node, work))
        {
            return false;
        }
        if self
            .structural
            .iter()
            .any(|selector| !selector.matches(position))
        {
            return false;
        }
        match self.link_state {
            Some(LinkState::Link) => node.role == "link",
            // Whether it *was* visited is asked by the caller, afterwards.
            Some(LinkState::Visited) => node.role == "link" && link_target(node).is_some(),
            None => true,
        }
    }
}

impl AttributeSelector {
    fn matches(&self, node: &BrowserRenderNode, work: &WorkBudget) -> bool {
        let Some(actual) = node_attribute(node, &self.name) else {
            return false;
        };
        // The value is copied and searched, so a long one costs more.
        if !work.charge(units(actual.len()) >> 6) {
            return false;
        }
        let Some((operator, expected)) = self.test.as_ref() else {
            return true;
        };
        let (actual, expected) = if self.case_insensitive {
            (actual.to_ascii_lowercase(), expected.to_ascii_lowercase())
        } else {
            (actual, expected.clone())
        };
        // Selectors 4: an empty operand matches nothing for the substring
        // matchers.
        match operator.as_str() {
            "=" => actual == expected,
            "~=" => actual.split_whitespace().any(|part| part == expected),
            "|=" => actual == expected || actual.starts_with(&format!("{expected}-")),
            "^=" => !expected.is_empty() && actual.starts_with(&expected),
            "$=" => !expected.is_empty() && actual.ends_with(&expected),
            "*=" => !expected.is_empty() && actual.contains(&expected),
            _ => false,
        }
    }
}

impl StructuralPseudo {
    fn matches(self, position: Option<NodePosition>) -> bool {
        let Some(position) = position else {
            return false;
        };
        match self {
            Self::First => position.index == 1,
            Self::Last => position.index == position.count,
            Self::Nth(index) => position.index == index,
        }
    }
}
