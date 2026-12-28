//! # mosaic-kit-fake: a kit that draws nothing and remembers everything
//!
//! A real kit turns a primitive into a widget. This one turns it into a node
//! of the semantic tree and writes down what happens to it, so a test can
//! mount a component, press it and ask what was dispatched, in microseconds
//! and with no toolkit (UI96 tier A2).
//!
//! ```text
//!   Kit::button, text, heading ──► RecordedNode ──mount──► Mounted ── SemanticTree
//!                                              │
//!            press / key ──► clock ──► DispatchSink ──► record log
//! ```
//!
//! ```
//! use mosaic_kit::{authored_name, Actor, Button, DispatchSink, EventName, Kit, NoAgent, SinkRefused};
//! use mosaic_kit_fake::{ClockFault, Mounted, Press, RecordClock, RecordingKit};
//! use mosaic_semantics::Limits;
//!
//! struct Zero;
//! impl RecordClock for Zero {
//!     fn now_millis(&mut self) -> Result<u64, ClockFault> { Ok(0) }
//! }
//! #[derive(Default)]
//! struct Seen(Vec<EventName>);
//! impl DispatchSink<NoAgent> for Seen {
//!     fn dispatch(&mut self, event: &EventName, _: &Actor<NoAgent>) -> Result<(), SinkRefused> {
//!         self.0.push(event.clone());
//!         Ok(())
//!     }
//! }
//!
//! let save = RecordingKit.button(Button {
//!     name: authored_name!("Save"),
//!     disabled: false,
//!     on_click: EventName::new("onSave").unwrap(),
//! });
//! let mut ui = Mounted::new(1, Limits::default(), [save], Zero, Seen::default())?;
//! let button = ui.buttons()[0];
//! assert_eq!(ui.press(button)?, Press::Dispatched);
//! assert_eq!(ui.sink().0.len(), 1);
//! # Ok::<(), mosaic_kit_fake::KitError>(())
//! ```
//!
//! **This crate is test support.** A shipped app links `mosaic-kit` and a
//! toolkit's kit, never this.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod agent;
mod driver;
mod kit;

pub use agent::AgentDriver;
pub use driver::InputDriver;
pub use kit::{
    ClockFault, Key, KitError, Mounted, Press, Record, RecordClock, RecordKind, RecordedBy,
    RecordedNode, RecordingKit, MAX_RECORDS,
};
/// Why a press did nothing: the kit contract's own reasons.
pub use mosaic_kit::Ineligible as Ignored;
