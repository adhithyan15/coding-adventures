//! # mosaic-a11y-check: can everyone use this screen? (UI96 sections 5.3, 5.7)
//!
//! Both functions here read the semantic tree and nothing else. Neither can
//! change it.
//!
//! * [`check`] lists what is wrong: an element nobody can name, operate or
//!   reach with the keyboard.
//! * [`transcript`] is what a screen reader would say, one line per element
//!   (two for a named group, its start and its end): `Save, button, dimmed`.
//!   It is the testable stand-in for "announced" before a real screen reader
//!   runs.
//!
//! ## Hidden means absent
//!
//! An element that is hidden, or inside one that is, is not presented to
//! anyone. Both functions skip it.
//!
//! ```
//! use mosaic_a11y_check::{check, lines};
//! use mosaic_semantics::{authored_name, ContainerRole, Limits, Node, SemanticTree};
//!
//! let mut tree = SemanticTree::new(1, Limits::default());
//! let root = tree.insert(None, Node::container(ContainerRole::Group))?;
//! let save = tree.insert(Some(root), Node::button(authored_name!("Save")))?;
//!
//! assert_eq!(lines(&tree), ["Save, button"]);
//! // The second argument is the order the host actually walks on Tab.
//! assert!(check(&tree, &[save]).is_empty());
//! # Ok::<(), mosaic_semantics::TreeError>(())
//! ```
//!
//! This crate is pure: no host service, no global, no `unsafe`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod check;
mod reader;
mod visible;

pub use check::{check, Finding, Problem};
pub use reader::{lines, transcript, Utterance, MAX_SUFFIX_BYTES};
pub use visible::{expected_focus_order, visible};
