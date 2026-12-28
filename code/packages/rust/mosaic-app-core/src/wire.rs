//! Bytes to values and back, under [`Limits`].
//!
//! ```text
//!   decode:  length cap -> UTF-8 -> bounded parse (depth) -> walk (values, text, duplicates)
//!   encode:  walk (the same checks) -> serialize -> length cap
//! ```
//!
//! Both directions run the same walk, so whatever this module writes it can
//! also read.

use crate::limits::check_value;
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
    let text =
        serialize_with_depth_limit(value, limits.depth()).map_err(|error| match error.kind() {
            JsonSerializeErrorKind::DepthLimit => SeamError::TooDeep,
            JsonSerializeErrorKind::NonFiniteNumber => SeamError::BadNumber,
        })?;
    if text.len() > limits.max_bytes {
        return Err(SeamError::TooLarge);
    }
    Ok(text.into_bytes())
}
