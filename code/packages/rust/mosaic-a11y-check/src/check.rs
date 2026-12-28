//! # The checker, version 0 (UI96 section 15, brick 7)
//!
//! | Problem | Meaning |
//! |---|---|
//! | [`Problem::Unnamed`] | an element that can be operated, or an image that carries meaning, with no name, or whose `labelled-by` target is gone |
//! | [`Problem::RoleActionMismatch`] | offers `invoke` on a role that is not invoked |
//! | [`Problem::NotInvokable`] | a button or link that offers no `invoke` |
//! | [`Problem::NotFocusable`] | an enabled, operable element that does not offer `focus` |
//! | [`Problem::MissingFromFocusOrder`] | should be reached by Tab and is not |
//! | [`Problem::ExtraInFocusOrder`] | reached by Tab and should not be: hidden, disabled, gone or not focusable |
//! | [`Problem::RepeatedInFocusOrder`] | reached twice in one cycle |
//! | [`Problem::WrongFocusOrder`] | the right elements, in the wrong order |
//! | [`Problem::FocusOrderTooLong`] | more entries than the tree has nodes |
//!
//! | [`Problem::EmptyText`] | a text with nothing to show: its label is gone |
//! | [`Problem::EmptyHeading`] | a heading with no text |
//! | [`Problem::NoHeadingLevel`] | a heading that is at no level |
//! | [`Problem::SkippedHeadingLevel`] | a heading more than one level below the one before it, such as 1 then 3 |
//!
//! | [`Problem::EmptyContainer`] | a group, column or row with nothing in it |
//! | [`Problem::EmptyGroupName`] | a named group with no name text: its label is gone |
//! | [`Problem::TooDeeplyNested`] | an element below the depth cap |
//!
//! ## Containers
//!
//! A column, a row and a group are all of role `group` in the tree, so one
//! rule covers them: it must hold something.
//!
//! The depth cap is already **prevented by construction** twice: a kit cannot
//! build deeper children (`mosaic_kit::Children`), and the tree refuses an
//! insert past its own `Limits`. A host can raise those limits, so the checker
//! reports what is below [`DEFAULT_MAX_DEPTH`] all the same: once per element
//! at the first level past it, not once per descendant.
//!
//! ## Headings
//!
//! Screen-reader users move through a screen by its headings, and the levels
//! are its table of contents. Only presented headings count, in reading order.
//! The first heading may be at any level, because a component is often part of
//! a larger page. Going back up by any amount is not a skip.
//!
//! The roles themselves cannot be invalid: they are a closed enum. What can be
//! wrong is a role that says one thing while the actions say another.
//!
//! ## Why the focus order is an argument
//!
//! The checker works out the expected order itself and compares it with the
//! order the host reports. If it computed both, it would be checking itself.
//!
//! ## Not in version 0
//!
//! **Role and action pairing covers `invoke` only.** A `toggle` on a button, or
//! a text field without its own actions, is not reported.
//!
//! Keyboard traps and modals, live regions, contrast, text scale, motion and
//! per-platform role mappings (brick A4).

use std::collections::BTreeSet;

use mosaic_semantics::{
    ActionKind, HeadingLevel, Node, NodeId, Role, SemanticTree, DEFAULT_MAX_DEPTH,
};

use crate::visible::{expected_focus_order, visible_with_depth};

/// What is wrong. Closed, and carries no text from the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No accessible name.
    Unnamed,
    /// The role and the actions disagree.
    RoleActionMismatch,
    /// A button or link that cannot be pressed.
    NotInvokable,
    /// Operable, and not focusable.
    NotFocusable,
    /// Not reached by Tab.
    MissingFromFocusOrder,
    /// Reached by Tab, and must not be.
    ExtraInFocusOrder,
    /// Reached more than once.
    RepeatedInFocusOrder,
    /// Out of order.
    WrongFocusOrder,
    /// The reported order is longer than the tree.
    FocusOrderTooLong,
    /// A text with nothing to show.
    EmptyText,
    /// A heading with no text.
    EmptyHeading,
    /// A heading with no level.
    NoHeadingLevel,
    /// A heading two or more levels below the one before it.
    SkippedHeadingLevel,
    /// A container with no children.
    EmptyContainer,
    /// A named group whose name is gone.
    EmptyGroupName,
    /// Below the depth cap.
    TooDeeplyNested,
}

/// One problem and the element it is about. `FocusOrderTooLong` is about no
/// element in particular, so `id` is `None` there and only there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The element.
    pub id: Option<NodeId>,
    /// What is wrong.
    pub problem: Problem,
}

/// Roles a person operates, so each must have a name.
fn is_interactive(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Link
            | Role::TextField
            | Role::Checkbox
            | Role::Radio
            | Role::Switch
            | Role::Slider
    )
}

/// Actions that change something or start something. `focus` and
/// `scroll-into-view` only move attention.
fn is_operable(node: &Node) -> bool {
    node.actions()
        .any(|(kind, _)| !matches!(kind, ActionKind::Focus | ActionKind::ScrollIntoView))
}

/// `previous` is the level of the last heading before this node that had one.
fn check_node(
    tree: &SemanticTree,
    id: NodeId,
    depth: u32,
    node: &Node,
    previous: &mut Option<HeadingLevel>,
    out: &mut Vec<Finding>,
) {
    let mut report = |problem| {
        out.push(Finding {
            id: Some(id),
            problem,
        })
    };
    let role = node.role();
    let needs_name =
        is_interactive(role) || is_operable(node) || matches!(role, Role::Image | Role::Dialog);
    // A dangling or unnamed label resolves to an error; a nameless container
    // to `None`.
    // The tree refuses an empty name, so text goes missing only when it came
    // from a label that is gone.
    let nameless = || !matches!(tree.resolve_name(id), Ok(Some(text)) if !text.as_str().is_empty());
    if needs_name && nameless() {
        report(Problem::Unnamed);
    }
    if role == Role::Group {
        if node.name().is_some() && !needs_name && nameless() {
            report(Problem::EmptyGroupName);
        }
        if tree.children(id).is_ok_and(|children| children.is_empty()) {
            report(Problem::EmptyContainer);
        }
    }
    if depth == DEFAULT_MAX_DEPTH + 1 {
        report(Problem::TooDeeplyNested);
    }
    if role == Role::Text && !needs_name && nameless() {
        report(Problem::EmptyText);
    }
    if role == Role::Heading {
        if nameless() {
            report(Problem::EmptyHeading);
        }
        match node.level() {
            None => report(Problem::NoHeadingLevel),
            Some(level) => {
                if previous.is_some_and(|last| level.number() > last.number() + 1) {
                    report(Problem::SkippedHeadingLevel);
                }
                *previous = Some(level);
            }
        }
    }
    let invokable = matches!(role, Role::Button | Role::Link);
    let offers_invoke = node.risk(ActionKind::Invoke).is_some();
    if offers_invoke && !invokable {
        report(Problem::RoleActionMismatch);
    }
    if invokable && !offers_invoke {
        report(Problem::NotInvokable);
    }
    let operable = is_operable(node) || is_interactive(role);
    if operable && !node.states().disabled && node.risk(ActionKind::Focus).is_none() {
        report(Problem::NotFocusable);
    }
}

/// Compare the order a host walks with the order it should walk.
fn check_order(tree: &SemanticTree, observed: &[NodeId], out: &mut Vec<Finding>) {
    // Bounds the work and the report however long the slice is (CWE-770).
    if observed.len() > tree.len() {
        out.push(Finding {
            id: None,
            problem: Problem::FocusOrderTooLong,
        });
        return;
    }
    let expected = expected_focus_order(tree);
    let wanted: BTreeSet<NodeId> = expected.iter().copied().collect();
    let mut seen = BTreeSet::new();
    let mut report = |id, problem| {
        out.push(Finding {
            id: Some(id),
            problem,
        })
    };
    let mut clean = true;
    for &id in observed {
        if !seen.insert(id) {
            report(id, Problem::RepeatedInFocusOrder);
            clean = false;
        } else if !wanted.contains(&id) {
            report(id, Problem::ExtraInFocusOrder);
            clean = false;
        }
    }
    for &id in &expected {
        if !seen.contains(&id) {
            report(id, Problem::MissingFromFocusOrder);
            clean = false;
        }
    }
    // Same members, once each: any difference left is the order.
    if clean {
        if let Some((&id, _)) = observed.iter().zip(&expected).find(|(a, b)| a != b) {
            report(id, Problem::WrongFocusOrder);
        }
    }
}

/// Every problem found: first element by element in reading order, then in the
/// focus order. An empty list means version 0 found nothing, not that the
/// screen is accessible.
///
/// `focus_order` is one full Tab cycle as the host walks it.
pub fn check(tree: &SemanticTree, focus_order: &[NodeId]) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut previous = None;
    for (id, depth) in visible_with_depth(tree) {
        if let Ok(node) = tree.get(id) {
            check_node(tree, id, depth, node, &mut previous, &mut out);
        }
    }
    check_order(tree, focus_order, &mut out);
    out
}
