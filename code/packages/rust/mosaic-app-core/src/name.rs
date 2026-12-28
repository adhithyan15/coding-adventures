//! The rule for event names and slot names.

/// Most bytes in an event or slot name.
pub const MAX_NAME_BYTES: usize = 64;

/// Whether `name` may name an event or a slot: 1 to 64 bytes, an ASCII letter
/// first, then letters, digits, `-` or `_`.
///
/// The names in use are `camelCase` events (`onChange`) and `kebab-case` slots
/// (`draft-error`). Requiring a letter first keeps `__proto__` and friends out
/// of anything a web host later assigns by name.
///
/// ```
/// use mosaic_app_core::is_name;
/// assert!(is_name("draft-error"));
/// assert!(!is_name("__proto__"));
/// assert!(!is_name(""));
/// ```
pub fn is_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_NAME_BYTES
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}
