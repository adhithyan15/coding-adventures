//! Selectors: turning a parsed `complex_selector` into something that can be
//! matched against an element and its ancestors.
//!
//! # The descendant combinator is whitespace
//!
//! The shared CSS grammar skips whitespace, so it cannot tell `.a.b` (one
//! element with two classes) from `.a .b` (a `.b` inside a `.a`): both arrive as
//! one `compound_selector` with two parts. Every token does carry its line and
//! column, so [`SourceMap`] looks back at the text between two parts and starts
//! a new compound when there is whitespace in it.
//!
//! ```text
//! .a.b     [ . a ][ . b ]     nothing between   -> one compound
//! .a .b    [ . a ] [ . b ]    a space between   -> `.a` , descendant , `.b`
//! .a/**/.b [ . a ][ . b ]     only a comment    -> one compound
//! ```
//!
//! # Specificity
//!
//! Specificity counts ids, then classes/attributes/pseudo-classes, then
//! types/pseudo-elements, compared in that order; a `style` attribute beats all
//! of them. A selector holds at most [`MAX_SELECTOR_PARTS`] parts, and each
//! counter saturates, so no page can overflow one.

use coding_adventures_css_lexer::decode_css_escapes;
use coding_adventures_html_parser::BrowserRenderNode;
use lexer::token::Token;
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

use crate::budget::WorkBudget;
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

/// The text a stylesheet was lexed from, addressable by token position.
pub(crate) struct SourceMap<'a> {
    text: &'a str,
    /// Byte offset of every character, so `(line, column)` is O(1).
    chars: Vec<usize>,
    /// Character index at which each line starts.
    lines: Vec<usize>,
}

impl<'a> SourceMap<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        // The lexer drops one byte order mark before it counts columns.
        let text = source.strip_prefix('\u{feff}').unwrap_or(source);
        let mut chars = Vec::with_capacity(text.len());
        let mut lines = vec![0];
        for (offset, character) in text.char_indices() {
            chars.push(offset);
            if character == '\n' {
                lines.push(chars.len());
            }
        }
        chars.push(text.len());
        Self { text, chars, lines }
    }

    fn offset(&self, token: &Token) -> Option<usize> {
        let line = self.lines.get(token.line.checked_sub(1)?)?;
        self.chars
            .get(line.checked_add(token.column.checked_sub(1)?)?)
            .copied()
    }

    /// Whether there is whitespace, outside comments, between the end of
    /// `before` and the start of `after`. `before` must not be a string token,
    /// whose value is shorter than its source.
    pub(crate) fn space_between(&self, before: &Token, after: &Token) -> bool {
        let gap = self
            .offset(before)
            .map(|start| start + before.value.len())
            .zip(self.offset(after))
            .and_then(|(start, end)| self.text.get(start..end));
        let Some(mut gap) = gap else {
            return false;
        };
        while !gap.is_empty() {
            let Some(comment) = gap.strip_prefix("/*") else {
                return true;
            };
            gap = comment.split_once("*/").map_or("", |(_, rest)| rest);
        }
        false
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
pub(crate) fn parse_selector(node: &GrammarASTNode, source: &SourceMap<'_>) -> Option<Selector> {
    let mut builder = Builder {
        source,
        compounds: Vec::new(),
        relations: Vec::new(),
        current: CompoundSelector::default(),
        previous: None,
        pending: None,
        parts: 0,
        specificity: Specificity::default(),
    };
    for child in child_nodes(node) {
        match child.rule_name.as_str() {
            "compound_selector" => {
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

struct Builder<'s, 'a> {
    source: &'s SourceMap<'a>,
    compounds: Vec<CompoundSelector>,
    relations: Vec<SelectorRelation>,
    current: CompoundSelector,
    /// Last token of the previous part.
    previous: Option<&'s Token>,
    /// A combinator seen since the previous part.
    pending: Option<SelectorRelation>,
    parts: usize,
    specificity: Specificity,
}

impl<'s> Builder<'s, '_> {
    fn add(&mut self, part: &'s GrammarASTNode) -> Option<()> {
        let mut tokens = Vec::new();
        collect(part, &mut tokens);
        let (first, last) = (*tokens.first()?, *tokens.last()?);
        self.parts += 1;
        if self.parts > MAX_SELECTOR_PARTS {
            return None;
        }
        if let Some(previous) = self.previous {
            let relation = self.pending.take().or_else(|| {
                self.source
                    .space_between(previous, first)
                    .then_some(SelectorRelation::Descendant)
            });
            if let Some(relation) = relation {
                // A pseudo-element ends its selector.
                if self.current.pseudo_element.is_some() {
                    return None;
                }
                self.compounds.push(std::mem::take(&mut self.current));
                self.relations.push(relation);
                if self.compounds.len() >= MAX_SELECTOR_COMPOUNDS {
                    return None;
                }
            }
        }
        self.previous = Some(last);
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
        ) && self.source.space_between(tokens.first()?, tokens.get(1)?)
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
                    "visited" => compound.link_state = Some(LinkState::Visited),
                    "link" => compound.link_state = Some(LinkState::Link),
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
        self.previous?;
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
    /// A descendant step may have several candidate ancestors. Taking the
    /// nearest is right unless a later `>` step then fails, so the matcher
    /// remembers the last descendant choice and retries one level higher, the
    /// way a glob matcher backtracks to its last `*`. Only the latest choice
    /// ever needs retrying, so the work is at most
    /// `compounds x ancestors`.
    pub(crate) fn matches<F>(
        &self,
        node: &BrowserRenderNode,
        ancestors: &[&BrowserRenderNode],
        position: Option<NodePosition>,
        is_visited: &F,
        work: &WorkBudget,
    ) -> bool
    where
        F: Fn(&str) -> bool + ?Sized,
    {
        let Some((last, rest)) = self.compounds.split_last() else {
            return false;
        };
        if !last.matches(node, position, is_visited, work) {
            return false;
        }
        // `pending` compounds of `rest` are still unmatched, and only the
        // first `limit` ancestors are available to them.
        let mut pending = rest.len();
        let mut limit = ancestors.len();
        let mut retry = None;
        while pending > 0 {
            let compound = &rest[pending - 1];
            let descendant = self.relations[pending - 1] == SelectorRelation::Descendant;
            let found = if descendant {
                (0..limit)
                    .rev()
                    .find(|at| compound.matches(ancestors[*at], None, is_visited, work))
            } else {
                limit
                    .checked_sub(1)
                    .filter(|at| compound.matches(ancestors[*at], None, is_visited, work))
            };
            match found {
                Some(at) => {
                    if descendant {
                        retry = Some((pending, at));
                    }
                    pending -= 1;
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
        let parts = self.ids.len()
            + self.classes.len()
            + self.attributes.len()
            + self.structural.len()
            + usize::from(self.tag.is_some());
        let comparisons = self.classes.len().saturating_mul(node.classes.len());
        parts.max(1) as u64 + comparisons as u64 / 64
    }

    fn matches<F>(
        &self,
        node: &BrowserRenderNode,
        position: Option<NodePosition>,
        is_visited: &F,
        work: &WorkBudget,
    ) -> bool
    where
        F: Fn(&str) -> bool + ?Sized,
    {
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
            Some(LinkState::Visited) => {
                node.role == "link"
                    && node
                        .resolved_href
                        .as_deref()
                        .or(node.href.as_deref())
                        .is_some_and(is_visited)
            }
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
        if !work.charge(actual.len() as u64 / 64) {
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
