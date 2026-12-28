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
//! # What an app gives up
//!
//! No snapshot (a restart starts afresh), no effects, no announcements, and
//! environment changes are ignored.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use mosaic_app_core::{AppCore, Caps, JsonNumber, JsonValue, Limits, SeamError, Slots};
use mosaic_app_runtime::{AppUpdate, Event, MosaicApp, Snapshot, StartContext};
use serde_json::{Map, Number, Value};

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
}

impl<C: AppCore> MosaicApp for CoreAdapter<C> {
    type Error = SeamError;

    /// The core takes no start context. A `restored_snapshot` is ignored: this
    /// adapter never makes one, and refusing a stale one would leave the app
    /// unable to start at all.
    fn start(&mut self, _context: StartContext) -> Result<AppUpdate, SeamError> {
        mosaic_app_core::start(&mut self.core, &self.caps).map(to_runtime)
    }

    fn dispatch(&mut self, event: Event) -> Result<AppUpdate, SeamError> {
        let payload = from_runtime(&event.payload, &self.caps.event)?;
        let event = mosaic_app_core::Event::new(&event.name, payload)?;
        mosaic_app_core::dispatch(&mut self.core, &event, &self.caps).map(to_runtime)
    }

    fn snapshot(&self) -> Result<Option<Snapshot>, SeamError> {
        Ok(None)
    }

    fn restore(&mut self, _snapshot: Snapshot) -> Result<AppUpdate, SeamError> {
        Err(SeamError::Unsupported)
    }
}

/// Copy a payload out of the runtime, giving up as soon as it passes a cap, so
/// that a huge payload is not held twice (CWE-770). The core's own check of
/// the whole event still follows and is the authority.
///
/// Duplicate member names cannot be seen here: the host bridge's parser has
/// already kept one of them.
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
