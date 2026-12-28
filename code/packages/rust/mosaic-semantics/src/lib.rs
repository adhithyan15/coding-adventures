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
//! | `text` | [`Name`] (never empty), [`ShownText`] (drawn text), [`Text`], who wrote a string ([`Provenance`]) |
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

//!
//! ## Authored means a constant of the program
//!
//! The functions behind the macros take no run-time argument. They take a
//! type whose associated constant is the value, and a constant cannot be
//! computed from anything read while running:
//!
//! ```
//! use mosaic_semantics::{__private::Literal, Text};
//! struct L;
//! impl Literal for L {
//!     const TEXT: &'static str = "Save";
//! }
//! assert_eq!(Text::__from::<L>().as_str(), "Save");
//! ```
//!
//! ```compile_fail,E0015
//! use mosaic_semantics::{__private::Literal, Text};
//! struct L;
//! impl Literal for L {
//!     const TEXT: &'static str = Box::leak(String::from("downloaded").into_boxed_str());
//! }
//! let text = Text::__from::<L>();
//! ```
//!
//! ```compile_fail,E0015
//! use mosaic_semantics::{__private::NumberLiteral, Number};
//! struct L;
//! impl NumberLiteral for L {
//!     const VALUE: f64 = "5".parse().unwrap();
//!     const MIN: f64 = 0.0;
//!     const MAX: f64 = 10.0;
//!     const STEP: f64 = 1.0;
//! }
//! let number = Number::__from::<L>();
//! ```
//!
//! An empty or invisible name stops the build:
//!
//! ```compile_fail,E0080
//! let name = mosaic_semantics::authored_name!("");
//! ```
//!
//! ```compile_fail,E0080
//! let number = mosaic_semantics::authored_number!(11.0, 0.0, 10.0, 1.0);
//! ```
//!
//! `cargo check` reports them too, even in code that is never instantiated:
//!
//! ```compile_fail,E0080
//! fn never_called<T>() {
//!     let name = mosaic_semantics::authored_name!("");
//! }
//! ```
//!
//! ```compile_fail,E0080
//! fn never_called<T>() {
//!     let number = mosaic_semantics::authored_number!(11.0, 0.0, 10.0, 1.0);
//! }
//! ```
//!
//! A macro of the caller's own called `assert` does not turn that check off:
//!
//! ```compile_fail,E0080
//! macro_rules! assert {
//!     ($($ignored:tt)*) => {
//!         ()
//!     };
//! }
//! fn never_called<T>() {
//!     let name = mosaic_semantics::authored_name!("");
//! }
//! ```
//!
//! A nameless element cannot be had as a [`Node`] outside this crate, so it
//! cannot be given an action or a value:
//!
//! ```compile_fail,E0277
//! use mosaic_semantics::{ContainerRole, Node};
//! let group: Node = Node::container(ContainerRole::Group).into();
//! ```
//!
//! ```compile_fail,E0507
//! use mosaic_semantics::{ActionKind, ContainerRole, Limits, Node, SemanticTree};
//! let mut tree = SemanticTree::new(1, Limits::default());
//! let root = tree.insert(None, Node::container(ContainerRole::Group))?;
//! let armed = tree.get(root)?.clone().with_action(ActionKind::Invoke);
//! # Ok::<(), mosaic_semantics::TreeError>(())
//! ```
//!
//! ```compile_fail,E0061
//! use mosaic_semantics::{ContainerRole, IntoNode, Node};
//! fn open(element: impl IntoNode) -> Node {
//!     element.into_node()
//! }
//! ```
//!
//! The older run-time functions are gone:
//!
//! ```compile_fail,E0599
//! use mosaic_semantics::Text;
//! let leaked: &'static str = Box::leak(String::from("downloaded").into_boxed_str());
//! let text = Text::__authored(leaked);
//! ```
//!
//! ```compile_fail,E0433
//! let leaked: &'static str = Box::leak(String::from("downloaded").into_boxed_str());
//! let name = mosaic_semantics::StaticName::__new(leaked);
//! ```
//!
//! ```compile_fail,E0599
//! use mosaic_semantics::Number;
//! let parsed = std::hint::black_box(5.0);
//! let number = Number::__authored(parsed, 0.0, 10.0, 1.0);
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod marks;
mod node;
mod role;
mod roster;
mod text;
mod tree;
mod view;

/// What the macros expand to. Not part of the API.
#[doc(hidden)]
pub mod __private {
    /// Whether `text` passes the name rule.
    pub const fn is_name(text: &str) -> bool {
        crate::text::check_name(text).is_ok()
    }

    /// Whether `text` may be [`crate::ShownText`].
    pub const fn is_shown(text: &str) -> bool {
        crate::text::check_shown(text).is_ok()
    }

    /// Whether `text` is short enough to be [`crate::Text`].
    pub const fn is_text(text: &str) -> bool {
        text.len() <= crate::TEXT_MAX_BYTES
    }

    /// Whether these make a [`crate::Number`].
    pub const fn is_number(value: f64, min: f64, max: f64, step: f64) -> bool {
        crate::Number::checked(value, min, max, step, crate::Provenance::Authored).is_ok()
    }

    /// A string that is a constant of the program.
    pub trait Literal {
        /// The string.
        const TEXT: &'static str;
    }

    /// A number and its range, all constants of the program.
    pub trait NumberLiteral {
        /// The value.
        const VALUE: f64;
        /// The smallest value.
        const MIN: f64;
        /// The largest value.
        const MAX: f64;
        /// The step.
        const STEP: f64;
    }
}

pub use node::{
    Bounds, Checked, IntoNode, Node, Number, NumberError, Politeness, States, Structure, Value,
};
pub use role::{
    ActionKind, ContainerRole, HeadingLevel, HeadingLevelError, RiskClass, Role, UnknownAction,
    UnknownRole,
};
pub use roster::{NameSource, Primitive, SemanticsTable, StateKind};
pub use text::{
    attaches_to_previous, check_accessible_name, check_spoken_line, Name, NameSlot, Origin,
    Provenance, ShownText, Text, TextError, NAME_MAX_BYTES, SHOWN_TEXT_MAX_BYTES,
    SHOWN_TEXT_MAX_CHARS, TEXT_MAX_BYTES,
};
pub use tree::{
    Limits, NodeId, Reference, Relation, Renamed, SemanticTree, TreeError, DEFAULT_MAX_DEPTH,
    DEFAULT_MAX_NODES,
};
pub use view::{AgentNode, TextClasses, ViewText, ViewValue};
