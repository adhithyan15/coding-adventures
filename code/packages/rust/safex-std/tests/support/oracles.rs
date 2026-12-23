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

/// RFC 9562 §4: groups of 8, 4, 4, 4 and 12 hexadecimal digits.
pub fn uuid(s: &str) -> bool {
    let groups: Vec<&str> = s.split('-').collect();
    groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|g| g.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The same, with a version of 1 to 8 and the variant bits `10`, read off the
/// 128-bit value.
pub fn versioned_uuid(s: &str) -> bool {
    uuid(s)
        && u128::from_str_radix(&s.replace('-', ""), 16)
            .is_ok_and(|v| (1..=8).contains(&((v >> 76) & 0xF)) && (v >> 62) & 0b11 == 0b10)
}

/// CSS Color 4 §5.2: `#` and 3, 4, 6 or 8 hexadecimal digits.
pub fn hex_colour(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| {
        [3, 4, 6, 8].contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// RFC 5322 §3.2.3 `atext`.
fn atext(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&b)
}

/// RFC 1123 §2.1 and RFC 1035 §2.3.4: a label of letters, digits and inner
/// hyphens, 1 to 63 octets.
fn label(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

/// WHATWG HTML, "valid email address".
pub fn email_address(s: &str) -> bool {
    s.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && local.bytes().all(|b| atext(b) || b == b'.')
            && domain.split('.').all(label)
    })
}

/// The same with a `dot-atom-text` local part.
pub fn dot_atom_email_address(s: &str) -> bool {
    email_address(s)
        && s.split_once('@')
            .is_some_and(|(local, _)| local.split('.').all(|atom| !atom.is_empty()))
}
