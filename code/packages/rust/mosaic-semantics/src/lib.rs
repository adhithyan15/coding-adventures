//! # mosaic-semantics: what a UI *means* (UI96 section 5.1)
//!
//! A screen is pixels to a sighted person, but it is **meaning** to a screen
//! reader and to an agent: "a button called Save, currently dimmed". This
//! crate holds that meaning as one tree. Drawing, platform accessibility and
//! the agent surface all read it; none of them is derived from pixels.
//!
//! ```text
//!   Kit operation ──builds──► Node ──insert──► SemanticTree
//!                                                  │
//!                      trusted readers ◄───────────┼───────────► agent_view()
//!                   (drawing, platform a11y)       │          (filtered copy)
//! ```
//!
//! ## The pieces
//!
//! | Module | Holds |
//! |---|---|
//! | `text` | [`Name`] (never empty), [`Text`], who wrote a string ([`Provenance`]) |
//! | `role` | the closed sets: [`Role`], [`ActionKind`], [`RiskClass`] |
//! | `node` | [`Node`]: states, value, actions, the `sensitive` flag |
//! | `tree` | [`SemanticTree`], generation-tagged [`NodeId`], [`Limits`] |
//! | `view` | [`AgentNode`]: what an agent may read |
//! | `roster` | [`Primitive`]: each kernel primitive and its semantics table |
//!
//! ## Refusal through types
//!
//! UI96 F15: an unnamed button must not compile. Each block below is a
//! compile-fail test, and the first one is its control: the same code with a
//! name builds.
//!
//! ```
//! use mosaic_semantics::{authored_name, Node};
//! let save = Node::button(authored_name!("Save"));
//! assert!(save.name().is_some());
//! ```
//!
//! A button without a name:
//!
//! ```compile_fail,E0061
//! use mosaic_semantics::Node;
//! let save = Node::button();
//! ```
//!
//! A bare string is not a name (nothing has checked it):
//!
//! ```compile_fail,E0308
//! use mosaic_semantics::Node;
//! let save = Node::button("Save");
//! ```
//!
//! An empty literal, or one made only of invisible characters:
//!
//! ```compile_fail,E0080
//! use mosaic_semantics::{authored_name, Node};
//! let save = Node::button(authored_name!(""));
//! ```
//!
//! ```compile_fail,E0080
//! use mosaic_semantics::{authored_name, Node};
//! let save = Node::button(authored_name!(" \u{200B}"));
//! ```
//!
//! There is no default name to fall back on:
//!
//! ```compile_fail,E0599
//! use mosaic_semantics::{Name, Node};
//! let save = Node::button(Name::default());
//! ```
//!
//! A placeholder is ordinary [`Text`], and `Text` is not a name (decision
//! O21):
//!
//! ```compile_fail,E0308
//! use mosaic_semantics::{authored_text, Node, Role};
//! let placeholder = authored_text!("Search");
//! let field = Node::named(Role::TextField, placeholder);
//! ```
//!
//! Only the structural roles may be built without a name, and a button is not
//! one of them:
//!
//! ```compile_fail,E0599
//! use mosaic_semantics::{ContainerRole, Node};
//! let button = Node::container(ContainerRole::Button);
//! ```
//!
//! Nor can the struct be filled in by hand to skip the constructors:
//!
//! ```compile_fail,E0616
//! use mosaic_semantics::{authored_name, Node};
//! let mut save = Node::button(authored_name!("Save"));
//! save.name = None;
//! ```
//!
//! ## Text is never printed by accident
//!
//! Names and values can hold a user's data. `Debug` redacts them, and there is
//! no `Display`:
//!
//! ```compile_fail,E0277
//! use mosaic_semantics::authored_text;
//! println!("{}", authored_text!("hello"));
//! ```
//!
//! This crate is pure: no host service, no global, no `unsafe`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod marks;
mod node;
mod role;
mod roster;
mod text;
mod tree;
mod view;

pub use node::{Bounds, Checked, Node, Number, NumberError, Politeness, States, Structure, Value};
pub use role::{ActionKind, ContainerRole, RiskClass, Role, UnknownAction, UnknownRole};
pub use roster::{NameSource, Primitive, SemanticsTable, StateKind};
pub use text::{
    Name, NameSlot, Origin, Provenance, StaticName, Text, TextError, NAME_MAX_BYTES, TEXT_MAX_BYTES,
};
pub use tree::{Limits, NodeId, Reference, Relation, Renamed, SemanticTree, TreeError};
pub use view::{AgentNode, TextClasses, ViewText, ViewValue};
