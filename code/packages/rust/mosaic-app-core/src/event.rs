//! One semantic event from a host.
//!
//! On the wire it is exactly two members, no more and no fewer:
//!
//! ```text
//!   {"name": "onChange", "payload": {"value": "CODE39"}}
//! ```

use crate::wire::{decode_value, encode_value};
use crate::{is_name, Limits, SeamError};
use coding_adventures_bounded_json::JsonValue;

/// A named event with its payload. The name always satisfies [`is_name`].
///
/// The payload is whatever JSON the host sent: a core reads it with
/// [`Event::text_field`] or [`Event::expect_no_payload`], which refuse
/// anything but the exact shape asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    name: String,
    payload: JsonValue,
}

impl Event {
    /// Build an event, refusing a bad name.
    pub fn new(name: &str, payload: JsonValue) -> Result<Self, SeamError> {
        if !is_name(name) {
            return Err(SeamError::BadName);
        }
        Ok(Self {
            name: name.to_owned(),
            payload,
        })
    }

    /// The event name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The raw payload.
    pub fn payload(&self) -> &JsonValue {
        &self.payload
    }

    /// Require an event that carries nothing: `null` or `{}`, the two ways a
    /// host says so.
    pub fn expect_no_payload(&self) -> Result<(), SeamError> {
        match &self.payload {
            JsonValue::Null => Ok(()),
            JsonValue::Object(members) if members.is_empty() => Ok(()),
            JsonValue::Object(_) => Err(SeamError::UnknownMember),
            _ => Err(SeamError::WrongType),
        }
    }

    /// Require a payload of exactly one string member named `field`, at most
    /// `max_bytes` long.
    pub fn text_field(&self, field: &str, max_bytes: usize) -> Result<&str, SeamError> {
        let members = self.payload.as_object().ok_or(SeamError::NotAnObject)?;
        if members.iter().any(|(name, _)| name != field) {
            return Err(SeamError::UnknownMember);
        }
        let [(_, value)] = members.as_slice() else {
            return Err(if members.is_empty() {
                SeamError::MissingMember
            } else {
                SeamError::DuplicateKey
            });
        };
        let text = value.as_str().ok_or(SeamError::WrongType)?;
        if text.len() > max_bytes {
            return Err(SeamError::TooMuchText);
        }
        Ok(text)
    }

    /// The wire form as a value: the envelope is what the caps apply to, so
    /// an event is within them exactly when its bytes are.
    fn to_value(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("name".to_owned(), JsonValue::String(self.name.clone())),
            ("payload".to_owned(), self.payload.clone()),
        ])
    }

    /// Judge the event against the depth, value and text caps without
    /// serializing it: for a host that hands over values, not bytes.
    pub fn check(&self, limits: &Limits) -> Result<(), SeamError> {
        crate::check_value(&self.to_value(), limits)
    }
}

/// Read an event from hostile bytes.
pub fn decode_event(bytes: &[u8], limits: &Limits) -> Result<Event, SeamError> {
    let JsonValue::Object(members) = decode_value(bytes, limits)? else {
        return Err(SeamError::NotAnObject);
    };
    let mut name = None;
    let mut payload = None;
    for (member, value) in members {
        // `decode_value` has already refused duplicates.
        match member.as_str() {
            "name" => name = Some(value),
            "payload" => payload = Some(value),
            _ => return Err(SeamError::UnknownMember),
        }
    }
    let (Some(name), Some(payload)) = (name, payload) else {
        return Err(SeamError::MissingMember);
    };
    Event::new(name.as_str().ok_or(SeamError::WrongType)?, payload)
}

/// Write an event in its wire form.
pub fn encode_event(event: &Event, limits: &Limits) -> Result<Vec<u8>, SeamError> {
    encode_value(&event.to_value(), limits)
}
