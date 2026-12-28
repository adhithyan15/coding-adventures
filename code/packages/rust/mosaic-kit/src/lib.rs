//! # mosaic-kit: what generated code is written against (UI96 sections 7.3, 8)
//!
//! A Mosaic component says *what* is on screen. It must not say *how* one
//! platform draws it. So generated code never names a toolkit: it calls a
//! **kit**, which it is handed.
//!
//! ```text
//!   generated code ──calls──► Kit (this crate, a trait)
//!                               ├── mosaic-kit-fake   records; used by tests
//!                               └── mosaic-kit-<toolkit>   the only importer
//!                                                          of that toolkit
//!   user presses ──► host ──► DispatchSink (this crate) ──► app core
//!                              with an Actor: who caused it
//! ```
//!
//! This is the whole contract, and it is small on purpose: a shipped app links
//! this crate, so anything here is in every app.
//!
//! ## Generated code, in miniature
//!
//! ```
//! use mosaic_kit::{authored_name, Button, EventName, Kit};
//!
//! fn render<K: Kit>(kit: &K, busy: bool, on_save: EventName) -> K::Node {
//!     kit.button(Button {
//!         name: authored_name!("Save"),
//!         disabled: busy,
//!         on_click: on_save,
//!     })
//! }
//! ```
//!
//! ## A nameless button does not compile (UI96 rule F15)
//!
//! The control first, then the mistake:
//!
//! ```
//! use mosaic_kit::{authored_name, Button, EventName};
//! let on_click = EventName::new("onSave").unwrap();
//! let ok = Button { name: authored_name!("Save"), disabled: false, on_click };
//! ```
//!
//! ```compile_fail,E0063
//! use mosaic_kit::{Button, EventName};
//! let on_click = EventName::new("onSave").unwrap();
//! let nameless = Button { disabled: false, on_click };
//! ```
//!
//! ```compile_fail,E0308
//! use mosaic_kit::{Button, EventName};
//! let on_click = EventName::new("onSave").unwrap();
//! let unchecked = Button { name: "Save", disabled: false, on_click };
//! ```
//!
//! A slot name is declared with a literal, never with data read while running
//! (its `Debug` output prints it):
//!
//! ```
//! use mosaic_kit::name_slot;
//! let slot = name_slot!("label");
//! ```
//!
//! ```compile_fail
//! use mosaic_kit::name_slot;
//! let typed: &'static str = Box::leak(String::from("secret").into_boxed_str());
//! let slot = name_slot!(typed);
//! ```
//!
//! This crate is pure: no host service, no global, no `unsafe`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod actor;
mod container;
mod eligibility;
mod event;
mod host_name;
mod text;

pub use actor::{Actor, NoAgent};
pub use container::{
    Children, Column, ContainerError, Extent, Group, Nested, Row, CONTAINER_MAX_CHILDREN,
    NODE_MAX_LEVELS, NODE_MAX_NODES,
};
pub use eligibility::{eligibility, is_presented, Eligibility, Ineligible};
pub use event::{DispatchSink, EventName, EventNameError, SinkRefused, EVENT_NAME_MAX_BYTES};
pub use host_name::{name_from_host, shown_from_host, HOST_NAME_MAX_BYTES};
/// Re-exported so generated code needs one import for names and text.
pub use mosaic_semantics::{
    authored_name, authored_shown, HeadingLevel, HeadingLevelError, Name, NameSlot, Origin,
    Provenance, ShownText, TextError, SHOWN_TEXT_MAX_CHARS,
};
pub use text::{Heading, Text};

/// Declare a [`NameSlot`] from a literal. Generated code uses this so that a
/// slot's identifier can never be built from run-time data. It is a
/// convention: `NameSlot::declare` is public and hand-written code can call it.
#[macro_export]
macro_rules! name_slot {
    ($slot:literal) => {
        $crate::NameSlot::declare($slot)
    };
}

/// The props of a `HostButton`, as the kit receives them.
///
/// Every field is required. `name` has no default and no empty value, so there
/// is no way to write a button that a screen reader cannot announce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    /// The accessible name, which is also the visible label.
    pub name: Name,
    /// Whether it cannot be pressed now.
    pub disabled: bool,
    /// The event dispatched when it is pressed. It carries no payload.
    pub on_click: EventName,
}

/// One operation per kernel primitive.
///
/// The roster holds `HostButton`, `Text`, `Heading`, `Column`, `Row` and
/// `Group`, so there are six operations. A new primitive adds a method here,
/// and every kit stops compiling until it handles it.
///
/// A container operation takes [`Children`] already within the bounds, so it
/// cannot fail. It must keep their order.
pub trait Kit {
    /// What the kit builds: a widget for a toolkit, a value for the recorder.
    /// It says how big it is, so that containers of it stay bounded.
    type Node: Nested;

    /// A `HostButton`.
    fn button(&self, button: Button) -> Self::Node;

    /// A `Text`, static or bound.
    fn text(&self, text: Text) -> Self::Node;

    /// A `Heading`, static or bound, at level 1 to 3.
    fn heading(&self, heading: Heading) -> Self::Node;

    /// A `Column`.
    fn column(&self, column: Column<Self::Node>) -> Self::Node;

    /// A `Row`.
    fn row(&self, row: Row<Self::Node>) -> Self::Node;

    /// A `Group`, named or not.
    fn group(&self, group: Group<Self::Node>) -> Self::Node;
}
