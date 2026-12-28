//! The props of `Text` and `Heading` (UI97 brick 4).
//!
//! Both show one run of text, and that text **is** the accessible name: there
//! is no second field that could say something else to a screen reader than
//! the screen says to the eye.
//!
//! | The content is | It is built with | Provenance |
//! |---|---|---|
//! | static, written by the developer | [`authored_shown!`](crate::authored_shown) | `Authored` |
//! | bound to a slot, typed or loaded | [`shown_from_host`](crate::shown_from_host) | `User` or `Remote` |
//!
//! ```
//! use mosaic_kit::{
//!     authored_shown, name_slot, shown_from_host, Heading, HeadingLevel, Kit, Origin, Text,
//! };
//!
//! fn render<K: Kit>(kit: &K, value: &str) -> Vec<K::Node> {
//!     let mut nodes = vec![kit.heading(Heading {
//!         content: authored_shown!("Code 39 Visualizer"),
//!         level: HeadingLevel::One,
//!     })];
//!     // Bound text can be empty or hostile: then there is nothing to show.
//!     if let Ok(content) = shown_from_host(name_slot!("value"), value, Origin::User) {
//!         nodes.push(kit.text(Text { content }));
//!     }
//!     nodes
//! }
//! ```
//!
//! A bare string is not content, and a heading needs a level of the closed
//! set:
//!
//! ```compile_fail,E0308
//! use mosaic_kit::Text;
//! let unchecked = Text { content: "Title" };
//! ```
//!
//! ```compile_fail,E0308
//! use mosaic_kit::{authored_shown, Heading};
//! let numbered = Heading { content: authored_shown!("Title"), level: 1 };
//! ```

use mosaic_semantics::{HeadingLevel, ShownText};

/// The props of a `Text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    /// What is drawn, and what is heard.
    pub content: ShownText,
}

/// The props of a `Heading`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// What is drawn, and what is heard.
    pub content: ShownText,
    /// Level 1, 2 or 3.
    pub level: HeadingLevel,
}
