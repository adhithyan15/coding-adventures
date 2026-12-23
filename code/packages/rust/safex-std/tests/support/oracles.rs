//! Hand-written recognizers, one for each built-in, written from the standard
//! named in the module and sharing nothing with the SafeX text: they split
//! and count where SafeX concatenates and repeats.
//!
//! Each answers "has this whole text the form?".

#![allow(dead_code)]

/// All ASCII digits, and at least one.
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// RFC 3986 §3.2.2 `dec-octet`: a number to 255 that is written the way it
/// prints.
fn octet(s: &str) -> bool {
    digits(s) && s.parse::<u8>().is_ok_and(|n| n.to_string() == s)
}

pub fn ipv4_address(s: &str) -> bool {
    s.split('.').count() == 4 && s.split('.').all(octet)
}
