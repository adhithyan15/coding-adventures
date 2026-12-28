//! Bytes to values and back, under [`Limits`].
//!
//! ```text
//!   decode:  length cap -> UTF-8 -> bounded parse (depth) -> walk (values, text, duplicates)
//!   encode:  walk (the same checks) -> serialize -> length cap
//! ```
//!
//! Both directions run the same walk, so whatever this module writes it can
//! also read.

use crate::limits::{check_object, check_value};
use crate::{Limits, SeamError};
use coding_adventures_bounded_json::{
    parse_with_depth_limit, serialize_with_depth_limit, JsonErrorKind, JsonSerializeErrorKind,
    JsonValue,
};

/// Parse one hostile document. The refusal says which rule was broken and
/// nothing about the bytes.
pub fn decode_value(bytes: &[u8], limits: &Limits) -> Result<JsonValue, SeamError> {
    if bytes.len() > limits.max_bytes {
        return Err(SeamError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| SeamError::NotUtf8)?;
    let value =
        parse_with_depth_limit(text, limits.depth()).map_err(|error| match error.kind() {
            JsonErrorKind::DepthLimit => SeamError::TooDeep,
            JsonErrorKind::UnexpectedEnd => SeamError::Truncated,
            JsonErrorKind::UnexpectedToken
            | JsonErrorKind::InvalidString
            | JsonErrorKind::InvalidNumber
            | JsonErrorKind::TrailingData => SeamError::Malformed,
        })?;
    check_value(&value, limits)?;
    Ok(value)
}

/// Write one document that [`decode_value`] accepts under the same limits.
pub fn encode_value(value: &JsonValue, limits: &Limits) -> Result<Vec<u8>, SeamError> {
    check_value(value, limits)?;
    let text = serialize(value, limits.depth())?;
    if text.len() > limits.max_bytes {
        return Err(SeamError::TooLarge);
    }
    Ok(text.into_bytes())
}

/// [`encode_value`] for an object held by reference, with the same bytes and
/// the same refusals.
///
/// Every member name must be distinct and satisfy [`crate::is_name`], whose
/// alphabet needs no JSON escaping.
pub(crate) fn encode_object<'a>(
    members: impl IntoIterator<Item = (&'a str, &'a JsonValue)> + Clone,
    limits: &Limits,
) -> Result<Vec<u8>, SeamError> {
    check_object(members.clone(), limits)?;
    let mut text = String::from("{");
    for (name, value) in members {
        if text.len() > 1 {
            text.push(',');
        }
        text.push('"');
        text.push_str(name);
        text.push_str("\":");
        // `check_object` passed, so the depth is at least 1.
        text.push_str(&serialize(value, limits.depth() - 1)?);
        if text.len() > limits.max_bytes {
            return Err(SeamError::TooLarge);
        }
    }
    text.push('}');
    if text.len() > limits.max_bytes {
        return Err(SeamError::TooLarge);
    }
    Ok(text.into_bytes())
}

fn serialize(value: &JsonValue, max_depth: usize) -> Result<String, SeamError> {
    serialize_with_depth_limit(value, max_depth).map_err(|error| match error.kind() {
        JsonSerializeErrorKind::DepthLimit => SeamError::TooDeep,
        JsonSerializeErrorKind::NonFiniteNumber => SeamError::BadNumber,
    })
}
