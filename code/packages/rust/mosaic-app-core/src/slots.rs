//! The values a screen renders, by slot name.
//!
//! On the wire they are one object:
//!
//! ```text
//!   {"encoded-text": "*AB*", "has-error": false}
//! ```

use crate::limits::check_object;
use crate::wire::{decode_value, encode_object};
use crate::{is_name, Limits, SeamError};
use coding_adventures_bounded_json::JsonValue;
use std::collections::BTreeMap;

/// A map from slot name to value. Names always satisfy [`is_name`] and are
/// unique; they are kept sorted, so equal slots have equal bytes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slots(BTreeMap<String, JsonValue>);

impl Slots {
    /// No slots.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set a slot, replacing any earlier value. Refuses a bad name.
    pub fn set(&mut self, name: &str, value: impl Into<JsonValue>) -> Result<(), SeamError> {
        if !is_name(name) {
            return Err(SeamError::BadName);
        }
        self.0.insert(name.to_owned(), value.into());
        Ok(())
    }

    /// Read one slot.
    pub fn get(&self, name: &str) -> Option<&JsonValue> {
        self.0.get(name)
    }

    /// Every slot, in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &JsonValue)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// The members of the wire object, by reference.
    fn members(&self) -> impl Iterator<Item = (&str, &JsonValue)> + Clone {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }

    /// Judge the slots against the depth, value and text caps without
    /// serializing or copying them: for a host that takes values, not bytes.
    /// `max_bytes` is not judged.
    pub fn check(&self, limits: &Limits) -> Result<(), SeamError> {
        check_object(self.members(), limits)
    }
}

/// Read slots from hostile bytes.
pub fn decode_slots(bytes: &[u8], limits: &Limits) -> Result<Slots, SeamError> {
    let JsonValue::Object(members) = decode_value(bytes, limits)? else {
        return Err(SeamError::NotAnObject);
    };
    let mut slots = Slots::new();
    for (name, value) in members {
        slots.set(&name, value)?;
    }
    Ok(slots)
}

/// Write slots in their wire form.
pub fn encode_slots(slots: &Slots, limits: &Limits) -> Result<Vec<u8>, SeamError> {
    encode_object(slots.members(), limits)
}
