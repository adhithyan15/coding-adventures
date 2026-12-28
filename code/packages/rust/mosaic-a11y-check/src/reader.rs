//! # The reader transcript (UI96 section 5.7)
//!
//! ```text
//!   <name>, <role words>[, state]...        Save, button, dimmed
//! ```
//!
//! | Element | Said as |
//! |---|---|
//! | a named element | its name, then its role words, then its states |
//! | a heading | its name, `heading`, `level 1` to `level 3`, then its states |
//! | text, list item | the name alone: those roles are not spoken |
//! | a named group | its name, `group`, then its states; and after its contents, its name, `end of group` |
//! | an unnamed container or decorative image | nothing |
//! | an element whose label is gone | its role and states, with no name made up |
//!
//! A column, a row and an unnamed group have no name, so they are silent and
//! their contents are read as if they were not there. A named group says where
//! it starts and ends, because a listener cannot see its border:
//!
//! ```text
//!   Delivery address, group
//!   Street, text field
//!   Delivery address, end of group
//! ```
//! | a hidden element or anything inside it | nothing |
//!
//! States come in a fixed order: `dimmed`, `selected`, `checked` /
//! `not checked` / `mixed`, `expanded` / `collapsed`, `busy`, `invalid`,
//! `read only`, `required`. `focused` is where the reader *is*, so it is not
//! said.
//!
//! **Values are not read yet.** No primitive on the roster has one. For a
//! sensitive node the states that follow from its value are left out too
//! (UI96 section 5.5).
//!
//! The text is for people and test expectations, not for parsing: a name may
//! itself contain ", button".

use std::fmt;

use mosaic_semantics::{Checked, HeadingLevel, NodeId, Role, SemanticTree};

use crate::visible::visible_with_depth;

/// The most the reader adds after a name, in bytes: the longest role words and
/// every state at once. A line is never longer than a name plus this. A test
/// walks every role and state to hold the number exact.
pub const MAX_SUFFIX_BYTES: usize = 96;

/// What is said about one element.
///
/// `Debug` never prints the line, which can hold a user's text.
#[derive(Clone, PartialEq, Eq)]
pub struct Utterance {
    /// The element.
    pub id: NodeId,
    line: String,
}

impl Utterance {
    /// The sentence.
    pub fn line(&self) -> &str {
        &self.line
    }
}

impl fmt::Debug for Utterance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Utterance({:?}, <redacted>)", self.id)
    }
}

/// The spoken form of a role. Exhaustive, so a new role must be given one.
fn role_words(role: Role) -> Option<&'static str> {
    match role {
        Role::Button => Some("button"),
        Role::Link => Some("link"),
        Role::Heading => Some("heading"),
        Role::TextField => Some("text field"),
        Role::Checkbox => Some("checkbox"),
        Role::Radio => Some("radio button"),
        Role::Switch => Some("switch"),
        Role::Slider => Some("slider"),
        Role::List => Some("list"),
        Role::Table => Some("table"),
        Role::Row => Some("row"),
        Role::Cell => Some("cell"),
        Role::Dialog => Some("dialog"),
        Role::Navigation => Some("navigation"),
        Role::Region => Some("region"),
        Role::Image => Some("image"),
        Role::Status => Some("status"),
        Role::Alert => Some("alert"),
        Role::Group => Some("group"),
        Role::Text | Role::ListItem => None,
    }
}

fn utterance(tree: &SemanticTree, id: NodeId) -> Option<Utterance> {
    let node = tree.get(id).ok()?;
    // Containers and decorative images have no name at all, and are silent. A
    // node whose label is gone has one, which resolves to nothing: it is still
    // there to be found, so it is spoken.
    node.name()?;
    let name = tree
        .resolve_name(id)
        .ok()
        .flatten()
        .map(|text| text.as_str());
    let states = node.states();
    let secret = node.is_sensitive();
    let checked = states.checked.filter(|_| !secret).map(|c| match c {
        Checked::On => "checked",
        Checked::Off => "not checked",
        Checked::Mixed => "mixed",
    });
    let expanded =
        states
            .expanded
            .filter(|_| !secret)
            .map(|open| if open { "expanded" } else { "collapsed" });
    let words = [
        name,
        role_words(node.role()),
        node.level().map(|level| match level {
            HeadingLevel::One => "level 1",
            HeadingLevel::Two => "level 2",
            HeadingLevel::Three => "level 3",
        }),
        states.disabled.then_some("dimmed"),
        (states.selected == Some(true) && !secret).then_some("selected"),
        checked,
        expanded,
        states.busy.then_some("busy"),
        (states.invalid && !secret).then_some("invalid"),
        states.read_only.then_some("read only"),
        states.required.then_some("required"),
    ];
    let line = words.into_iter().flatten().collect::<Vec<_>>().join(", ");
    (!line.is_empty()).then_some(Utterance { id, line })
}

/// What is said after the last thing in a named group.
const GROUP_END: &str = "end of group";

/// The closing line of `id`, if it is a named group. A group whose label is
/// gone closes without a name, as it opened.
fn closing(tree: &SemanticTree, id: NodeId) -> Option<Utterance> {
    let node = tree.get(id).ok()?;
    if node.role() != Role::Group {
        return None;
    }
    node.name()?;
    let name = tree
        .resolve_name(id)
        .ok()
        .flatten()
        .map(|text| text.as_str());
    let words = [name, Some(GROUP_END)];
    let line = words.into_iter().flatten().collect::<Vec<_>>().join(", ");
    Some(Utterance { id, line })
}

/// The whole screen, in reading order. A named group has two utterances under
/// one id: where it starts and where it ends.
///
/// This reads **every** name, user and remote text included, with no grant and
/// no filter. It must never be served through the agent surface.
pub fn transcript(tree: &SemanticTree) -> Vec<Utterance> {
    let mut out = Vec::new();
    // Named groups not yet closed, innermost last. A stack, not recursion.
    let mut open: Vec<(u32, Utterance)> = Vec::new();
    for (id, depth) in visible_with_depth(tree) {
        // Anything not below an open group comes after it has ended.
        while let Some((_, end)) = open.pop_if(|(at, _)| *at >= depth) {
            out.push(end);
        }
        out.extend(utterance(tree, id));
        open.extend(closing(tree, id).map(|end| (depth, end)));
    }
    out.extend(open.into_iter().rev().map(|(_, end)| end));
    out
}

/// The sentences alone. As with [`transcript`], never serve these through the
/// agent surface.
pub fn lines(tree: &SemanticTree) -> Vec<String> {
    transcript(tree).into_iter().map(|u| u.line).collect()
}
