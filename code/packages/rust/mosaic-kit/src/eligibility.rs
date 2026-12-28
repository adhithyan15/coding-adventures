//! # May this element be operated right now?
//!
//! A person's press and an agent's request must agree on the answer, or an
//! agent could do what a person cannot (UI96 section 5.7). So there is **one**
//! function, and both paths call it: the recording kit's `press` and the agent
//! surface's `act`. It reads the tree as it is *now*, because states change in
//! place without giving the element a new generation: a reference taken while a
//! button was enabled stays live after the button is disabled.
//!
//! | Checked, in this order | Refused as |
//! |---|---|
//! | the element or anything around it is hidden | [`Ineligible::Hidden`] |
//! | the element or anything around it is disabled | [`Ineligible::Disabled`] |
//! | its name points at a node that is gone | [`Ineligible::Unnamed`] |
//! | a presented modal does not contain it | [`Ineligible::Blocked`] |
//!
//! **Which modal.** The last presented modal in reading order. A modal opened
//! from inside another comes later in that order, so the innermost wins; of two
//! side by side, the later one does.
//!
//! Disabling is checked on the ancestors too, although no container can be
//! disabled through the kit yet: the stricter reading is the safe one.

use mosaic_semantics::{NodeId, SemanticTree, TreeError};

/// Why an element cannot be operated now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ineligible {
    /// The element, or something around it, is not presented.
    Hidden,
    /// The element is disabled.
    Disabled,
    /// The element has lost its name, so nobody can say what it does.
    Unnamed,
    /// A modal element that does not contain it is presented.
    Blocked,
}

/// Whether `id`, or anything around it, satisfies `test`. The walk is as long
/// as the tree is deep, which the tree's limits bound.
fn any_around(
    tree: &SemanticTree,
    id: NodeId,
    test: impl Fn(NodeId) -> bool,
) -> Result<bool, TreeError> {
    let mut at = Some(id);
    while let Some(id) = at {
        if test(id) {
            return Ok(true);
        }
        at = tree.parent(id)?;
    }
    Ok(false)
}

/// Whether `id` is presented: live, and neither it nor anything around it is
/// hidden.
pub fn is_presented(tree: &SemanticTree, id: NodeId) -> Result<bool, TreeError> {
    let hidden = |id| tree.get(id).is_ok_and(|node| node.states().hidden);
    Ok(!any_around(tree, id, hidden)?)
}

/// The modal that currently contains interaction, if one is presented.
fn modal(tree: &SemanticTree) -> Option<NodeId> {
    // `is_modal` is asked first: most screens have none, and the walk upwards
    // is then never made.
    tree.preorder().into_iter().rev().find(|&id| {
        tree.get(id).is_ok_and(|node| node.is_modal()) && is_presented(tree, id) == Ok(true)
    })
}

/// The rule, ready to be asked about many elements of one tree: the modal is
/// found once, so checking every element costs no more than the tree's size
/// times its depth.
pub struct Eligibility<'t> {
    tree: &'t SemanticTree,
    modal: Option<NodeId>,
}

impl<'t> Eligibility<'t> {
    /// Look at `tree` as it is now.
    pub fn of(tree: &'t SemanticTree) -> Eligibility<'t> {
        Eligibility {
            tree,
            modal: modal(tree),
        }
    }

    /// The modal everything outside of which is blocked, if there is one.
    pub fn modal(&self) -> Option<NodeId> {
        self.modal
    }

    /// `Ok(Ok(()))` when `id` may be operated now, `Ok(Err(why))` when it may
    /// not, and the tree's error when `id` is not a live element.
    pub fn check(&self, id: NodeId) -> Result<Result<(), Ineligible>, TreeError> {
        let tree = self.tree;
        let node = tree.get(id)?;
        if !is_presented(tree, id)? {
            return Ok(Err(Ineligible::Hidden));
        }
        let disabled = |id| tree.get(id).is_ok_and(|node| node.states().disabled);
        if any_around(tree, id, disabled)? {
            return Ok(Err(Ineligible::Disabled));
        }
        if node.name().is_some() && !matches!(tree.resolve_name(id), Ok(Some(_))) {
            return Ok(Err(Ineligible::Unnamed));
        }
        if let Some(modal) = self.modal {
            if !any_around(tree, id, |at| at == modal)? {
                return Ok(Err(Ineligible::Blocked));
            }
        }
        Ok(Ok(()))
    }
}

/// [`Eligibility::check`] for one element.
pub fn eligibility(tree: &SemanticTree, id: NodeId) -> Result<Result<(), Ineligible>, TreeError> {
    Eligibility::of(tree).check(id)
}
