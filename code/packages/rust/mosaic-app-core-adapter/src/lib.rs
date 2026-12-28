//! Run a Serde-free [`AppCore`] inside today's Mosaic runtime.
//!
//! This crate is the one place where the two worlds meet. The core speaks
//! `mosaic-app-core` values; the runtime, and the C and WebAssembly bridges
//! built on it, speak `serde_json`. [`CoreAdapter`] converts in both
//! directions and does nothing else.
//!
//! ```text
//!   runtime Event (serde_json) ──from_runtime──> Event ──> core
//!   runtime props (serde_json) <──to_runtime──── Slots <── core
//! ```
//!
//! Keep it out of the core's own crate: whatever builds the final host library
//! names both and wraps one in the other.
//!
//! ```
//! use mosaic_app_core::{AppCore, Event, SeamError, Slots};
//! use mosaic_app_core_adapter::CoreAdapter;
//! use mosaic_app_runtime::{MosaicRuntime, Platform, StartContext};
//!
//! #[derive(Clone)]
//! struct Blank;
//! impl AppCore for Blank {
//!     fn start(&mut self) -> Result<Slots, SeamError> {
//!         Ok(Slots::new())
//!     }
//!     fn dispatch(&mut self, _: &Event) -> Result<Slots, SeamError> {
//!         Err(SeamError::UnknownEvent)
//!     }
//! }
//!
//! let mut runtime = MosaicRuntime::new(CoreAdapter::new(Blank));
//! assert!(runtime.start(StartContext::new("en", Platform::Web)).is_ok());
//! ```
//!
//! # Which caps hold here
//!
//! Depth, values and text hold as on the byte path. The byte caps are judged
//! on what the adapter can measure:
//!
//! - **Slots.** Both the encoding `dispatch_bytes` would produce and the
//!   compact `serde_json` encoding of the props must be within
//!   `caps.slots.max_bytes`. The runtime's envelope around the props (revision
//!   and so on) is not counted.
//! - **Events.** The compact `serde_json` encoding of
//!   `{"name": ..., "payload": ...}` must be within `caps.event.max_bytes`.
//!   The request as the host sent it cannot be measured: the bridge parsed it
//!   before the runtime called, so whitespace, escape spellings, number
//!   spellings and dropped duplicate members are gone. A bridge's own limit is
//!   what bounds the raw request.
//!
//! # Numbers
//!
//! `dispatch_bytes` refuses an integer too large for 64 bits as `Malformed`.
//! A bridge's Serde parser reads the same digits as a float, so here it
//! arrives as a float.
//!
//! # Panics
//!
//! A panicking core is left unchanged, but the panic is not caught here. The C
//! bridge catches it; on `wasm32` it is an abort.
//!
//! # What an app gives up
//!
//! No snapshot (a restart starts afresh), no effects, no announcements, and
//! environment changes are ignored.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use mosaic_app_core::{AppCore, Caps, JsonNumber, JsonValue, Limits, SeamError, Slots};
use mosaic_app_runtime::{AppUpdate, Event, MosaicApp, Snapshot, StartContext};
use serde_json::{Map, Number, Value};
use std::io::{self, Write};

/// A [`MosaicApp`] made from an [`AppCore`].
#[derive(Debug, Clone)]
pub struct CoreAdapter<C> {
    core: C,
    caps: Caps,
}

impl<C: AppCore> CoreAdapter<C> {
    /// Adapt a core with the default caps.
    pub fn new(core: C) -> Self {
        Self::with_caps(core, Caps::default())
    }

    /// Adapt a core with the caps the application chose.
    pub fn with_caps(core: C, caps: Caps) -> Self {
        Self { core, caps }
    }

    /// The adapted core.
    pub fn core(&self) -> &C {
        &self.core
    }

    /// Run one step on a copy of the core, and keep the copy only if the
    /// slots fit on the wire too. The core crate's `start` and `dispatch`
    /// hand back values, so the byte cap is this crate's to judge.
    fn commit(
        &mut self,
        step: impl FnOnce(&mut C, &Caps) -> Result<Slots, SeamError>,
    ) -> Result<AppUpdate, SeamError> {
        let mut draft = self.core.clone();
        let slots = step(&mut draft, &self.caps)?;
        // The refusal `dispatch_bytes` would give.
        mosaic_app_core::encode_slots(&slots, &self.caps.slots)?;
        let update = to_runtime(slots);
        // What is actually sent is Serde's spelling, which for some floats is
        // a little longer.
        check_size(&update.props, self.caps.slots.max_bytes)?;
        self.core = draft;
        Ok(update)
    }
}

impl<C: AppCore> MosaicApp for CoreAdapter<C> {
    type Error = SeamError;

    /// The core takes no start context. A `restored_snapshot` is ignored: this
    /// adapter never makes one, and refusing a stale one would leave the app
    /// unable to start at all.
    fn start(&mut self, _context: StartContext) -> Result<AppUpdate, SeamError> {
        self.commit(mosaic_app_core::start)
    }

    fn dispatch(&mut self, event: Event) -> Result<AppUpdate, SeamError> {
        let payload = from_runtime(&event.payload, &self.caps.event)?;
        let checked = mosaic_app_core::Event::new(&event.name, payload)?;
        // After the copy above, so the depth is already bounded. A good name
        // needs no escaping, so the envelope is a fixed frame around it.
        let frame = r#"{"name":"","payload":}"#.len() + event.name.len();
        let room = self.caps.event.max_bytes.checked_sub(frame);
        check_size(&event.payload, room.ok_or(SeamError::TooLarge)?)?;
        self.commit(|draft, caps| mosaic_app_core::dispatch(draft, &checked, caps))
    }

    fn snapshot(&self) -> Result<Option<Snapshot>, SeamError> {
        Ok(None)
    }

    fn restore(&mut self, _snapshot: Snapshot) -> Result<AppUpdate, SeamError> {
        Err(SeamError::Unsupported)
    }
}

/// Refuse a value whose compact Serde encoding is over `max_bytes`, counting
/// the bytes as they are written and keeping none.
fn check_size(value: &Value, max_bytes: usize) -> Result<(), SeamError> {
    struct Room(usize);
    impl Write for Room {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or(io::ErrorKind::WriteZero)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    // Writing a `Value` can only fail if the writer does.
    serde_json::to_writer(Room(max_bytes), value).map_err(|_| SeamError::TooLarge)
}

/// Copy a payload out of the runtime, giving up as soon as it passes a cap, so
/// that a huge payload is not held twice (CWE-770). The core's own check of
/// the whole event still follows and is the authority.
///
/// This judges depth, values and text only; the byte cap is judged afterwards
/// by `check_size`. Duplicate member names cannot be seen here: the host
/// bridge's parser has already kept one of them.
fn from_runtime(value: &Value, limits: &Limits) -> Result<JsonValue, SeamError> {
    struct Budget {
        depth: usize,
        values: usize,
        text: usize,
    }

    fn walk(value: &Value, depth: usize, budget: &mut Budget) -> Result<JsonValue, SeamError> {
        budget.values = budget
            .values
            .checked_sub(1)
            .ok_or(SeamError::TooManyValues)?;
        let mut spend = |bytes: usize| {
            budget.text = budget
                .text
                .checked_sub(bytes)
                .ok_or(SeamError::TooMuchText)?;
            Ok::<(), SeamError>(())
        };
        Ok(match value {
            Value::Null => JsonValue::Null,
            Value::Bool(flag) => JsonValue::Bool(*flag),
            Value::Number(number) => from_number(number)?,
            Value::String(text) => {
                spend(text.len())?;
                JsonValue::String(text.clone())
            }
            Value::Array(items) => {
                if depth >= budget.depth {
                    return Err(SeamError::TooDeep);
                }
                JsonValue::Array(
                    items
                        .iter()
                        .map(|item| walk(item, depth + 1, budget))
                        .collect::<Result<_, _>>()?,
                )
            }
            Value::Object(members) => {
                if depth >= budget.depth {
                    return Err(SeamError::TooDeep);
                }
                let mut copied = Vec::new();
                for (name, member) in members {
                    budget.text = budget
                        .text
                        .checked_sub(name.len())
                        .ok_or(SeamError::TooMuchText)?;
                    copied.push((name.clone(), walk(member, depth + 1, budget)?));
                }
                JsonValue::Object(copied)
            }
        })
    }

    let mut budget = Budget {
        // The event envelope is one level of the cap.
        depth: limits
            .max_depth
            .min(mosaic_app_core::DEPTH_CEILING)
            .saturating_sub(1),
        values: limits.max_values,
        text: limits.max_text_bytes,
    };
    walk(value, 0, &mut budget)
}

fn from_number(number: &Number) -> Result<JsonValue, SeamError> {
    if let Some(signed) = number.as_i64() {
        Ok(JsonValue::from(signed))
    } else if let Some(unsigned) = number.as_u64() {
        Ok(JsonValue::from(unsigned))
    } else {
        number
            .as_f64()
            .map(JsonValue::from)
            .ok_or(SeamError::BadNumber)
    }
}

/// Slots that passed the caps, as the runtime's props object.
fn to_runtime(slots: Slots) -> AppUpdate {
    fn value(source: &JsonValue) -> Value {
        match source {
            JsonValue::Null => Value::Null,
            JsonValue::Bool(flag) => Value::Bool(*flag),
            JsonValue::String(text) => Value::String(text.clone()),
            JsonValue::Number(JsonNumber::Integer(number)) => Value::from(*number),
            JsonValue::Number(JsonNumber::UInteger(number)) => Value::from(*number),
            // Finite: the slots passed `check`, which refuses the rest.
            JsonValue::Number(JsonNumber::Float(number)) => {
                debug_assert!(number.is_finite(), "slots passed the check");
                Number::from_f64(*number).map_or(Value::Null, Value::Number)
            }
            JsonValue::Array(items) => Value::Array(items.iter().map(value).collect()),
            JsonValue::Object(members) => Value::Object(
                members
                    .iter()
                    .map(|(name, member)| (name.clone(), value(member)))
                    .collect(),
            ),
        }
    }

    let props: Map<String, Value> = slots
        .iter()
        .map(|(name, slot)| (name.to_owned(), value(slot)))
        .collect();
    AppUpdate::new(Value::Object(props))
}
