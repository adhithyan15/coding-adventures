//! A Serde-free seam for Mosaic app cores (UI97 brick 27).
//!
//! An app core implements [`AppCore`]: events come in, slots go out, both as
//! bounded JSON values from `coding_adventures_bounded_json`. This crate has no
//! other dependency, and `tests/no_serde.rs` keeps it that way.
//!
//! ```text
//!   host ──bytes──> decode_event ──Event──> AppCore ──Slots──> encode_slots ──bytes──> host
//! ```
//!
//! A core can be driven in bytes with [`dispatch_bytes`], or by today's Mosaic
//! runtime through the separate `mosaic-app-core-adapter` crate, which is where
//! Serde lives.
//!
//! The contract is `code/specs/contracts/mosaic-app-seam`.
//!
//! ```
//! use mosaic_app_core::{dispatch_bytes, AppCore, Caps, Event, SeamError, Slots};
//!
//! #[derive(Clone, Default)]
//! struct Echo;
//!
//! impl AppCore for Echo {
//!     fn start(&mut self) -> Result<Slots, SeamError> {
//!         Ok(Slots::new())
//!     }
//!     fn dispatch(&mut self, event: &Event) -> Result<Slots, SeamError> {
//!         match event.name() {
//!             "onChange" => {
//!                 let mut slots = Slots::new();
//!                 slots.set("echo", event.text_field("value", 16)?)?;
//!                 Ok(slots)
//!             }
//!             _ => Err(SeamError::UnknownEvent),
//!         }
//!     }
//! }
//!
//! let out = dispatch_bytes(
//!     &mut Echo,
//!     br#"{"name":"onChange","payload":{"value":"hi"}}"#,
//!     &Caps::default(),
//! )?;
//! assert_eq!(out, br#"{"echo":"hi"}"#);
//! # Ok::<(), SeamError>(())
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod app;
mod error;
mod event;
mod limits;
mod name;
mod slots;
mod wire;

pub use app::{dispatch, dispatch_bytes, start, start_bytes, AppCore};
pub use coding_adventures_bounded_json::{JsonNumber, JsonValue};
pub use error::SeamError;
pub use event::{decode_event, encode_event, Event};
pub use limits::{check_value, Caps, Limits, DEPTH_CEILING};
pub use name::{is_name, MAX_NAME_BYTES};
pub use slots::{decode_slots, encode_slots, Slots};
pub use wire::{decode_value, encode_value};
