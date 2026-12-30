//! Hand-written recognizers, one for each built-in, written from the standard
//! named in the module and sharing nothing with the SafeX text: they split
//! and count where SafeX concatenates and repeats.
//!
//! Each answers "has this whole text the form?".

#![allow(dead_code, unused_imports)]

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

/// Exactly `n` ASCII digits, as a number.
fn number(s: &str, n: usize) -> Option<u32> {
    (s.len() == n && digits(s))
        .then(|| s.parse().ok())
        .flatten()
}

/// RFC 3339 §5.6 `full-date`, with §5.7's limit on the day worked out by
/// arithmetic (appendix C), not by table.
pub fn full_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let &[year, month, day] = parts.as_slice() else {
        return false;
    };
    let (Some(y), Some(m), Some(d)) = (number(year, 4), number(month, 2), number(day, 2)) else {
        return false;
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1..=days).contains(&d)
}

/// `HH:MM`, to 23:59.
fn hour_minute(s: &str) -> bool {
    s.split_once(':').is_some_and(|(h, m)| {
        number(h, 2).is_some_and(|h| h < 24) && number(m, 2).is_some_and(|m| m < 60)
    })
}

/// `partial-time time-offset`.
pub fn full_time(s: &str) -> bool {
    let Some(at) = s.find(['Z', 'z', '+', '-']) else {
        return false;
    };
    let (time, offset) = s.split_at(at);
    let offset_ok =
        matches!(offset, "Z" | "z") || offset.strip_prefix(['+', '-']).is_some_and(hour_minute);
    let (whole, fraction) = match time.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (time, None),
    };
    let parts: Vec<&str> = whole.rsplitn(2, ':').collect();
    let &[second, rest] = parts.as_slice() else {
        return false;
    };
    offset_ok
        && fraction.is_none_or(digits)
        && hour_minute(rest)
        && number(second, 2).is_some_and(|s| s <= 60)
}

pub fn date_time(s: &str) -> bool {
    s.find(['T', 't'])
        .is_some_and(|at| full_date(&s[..at]) && full_time(&s[at + 1..]))
}

/// SemVer 2.0.0 `<numeric identifier>`.
fn numeric(s: &str) -> bool {
    digits(s) && (s == "0" || !s.starts_with('0'))
}

/// `<build identifier>`: any of `[0-9A-Za-z-]`, at least one.
fn build_identifier(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `<pre-release identifier>`: all digits means numeric, so no leading zero.
fn prerelease_identifier(s: &str) -> bool {
    build_identifier(s) && (!digits(s) || numeric(s))
}

pub fn semantic_version(s: &str) -> bool {
    let (s, build) = match s.split_once('+') {
        Some((v, b)) => (v, Some(b)),
        None => (s, None),
    };
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    core.split('.').count() == 3
        && core.split('.').all(numeric)
        && pre.is_none_or(|p| p.split('.').all(prerelease_identifier))
        && build.is_none_or(|b| b.split('.').all(build_identifier))
}

/// RFC 8259 §6 `int` without the sign: the same rule as a SemVer number.
pub fn unsigned_integer(s: &str) -> bool {
    numeric(s)
}

pub fn integer(s: &str) -> bool {
    unsigned_integer(s.strip_prefix('-').unwrap_or(s))
}

pub fn decimal_number(s: &str) -> bool {
    s.split_once('.')
        .is_some_and(|(whole, fraction)| integer(whole) && digits(fraction))
}

pub fn json_number(s: &str) -> bool {
    let (mantissa, exponent) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (s, None),
    };
    exponent.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
        && (integer(mantissa) || decimal_number(mantissa))
}

/// RFC 1123 §2.1 labels, at most 253 characters in all, and a last label that
/// starts with a letter, so that no address form is a name.
pub fn host_name(s: &str) -> bool {
    s.len() <= 253
        && s.split('.').all(label)
        && s.rsplit('.')
            .next()
            .is_some_and(|last| last.starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// The URL Standard's "URL code points".
fn url_code_point(c: char) -> bool {
    let n = u32::from(c);
    c.is_ascii_alphanumeric()
        || "!$&'()*+,-./:;=?@_~".contains(c)
        || (0xA0..=0x10_FFFD).contains(&n)
            && !(0xFDD0..=0xFDEF).contains(&n)
            && n & 0xFFFE != 0xFFFE
}

/// URL code points and percent-encoded bytes.
fn url_units(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        let ok = if c == '%' {
            (0..2).all(|_| chars.next().is_some_and(|h| h.is_ascii_hexdigit()))
        } else {
            url_code_point(c)
        };
        if !ok {
            return false;
        }
    }
    true
}

/// The domain of the subset: a host name with no `--` third and fourth in any
/// label.
fn url_domain(s: &str) -> bool {
    host_name(s) && s.split('.').all(|l| l.as_bytes().get(2..4) != Some(b"--"))
}

/// The subset of the URL Standard that `http_url` states, read the way a
/// parser reads: cut at `#`, then `?`, then the first `/` after `://`.
pub fn http_url(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    let (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && (ipv4_address(host) || url_domain(host))
        && port.bytes().all(|b| b.is_ascii_digit())
        && (port.trim_start_matches('0').is_empty() || port.parse::<u16>().is_ok())
        && url_units(path)
        && url_units(query)
        && url_units(fragment)
}

/// RFC 9110 §5.6.2 `token`: the length of the token `s` begins with.
fn token_length(s: &str) -> usize {
    s.bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b))
        .count()
}

fn after_token(s: &str) -> Option<&str> {
    let n = token_length(s);
    (n > 0).then(|| &s[n..])
}

/// What follows the `quoted-string` `s` begins with (§5.6.4).
fn after_quoted(s: &str) -> Option<&str> {
    let mut chars = s.strip_prefix('"')?.chars();
    let allowed = |c: char| matches!(c, '\t' | ' '..='~' | '\u{80}'..='\u{FF}');
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(chars.as_str()),
            '\\' => {
                if !chars.next().is_some_and(allowed) {
                    return None;
                }
            }
            c if allowed(c) => {}
            _ => return None,
        }
    }
    None
}

/// RFC 9110 §8.3.1 `media-type`, read left to right.
pub fn mime_type(s: &str) -> bool {
    let blank = [' ', '\t'];
    let Some(mut rest) = after_token(s)
        .and_then(|r| r.strip_prefix('/'))
        .and_then(after_token)
    else {
        return false;
    };
    while !rest.is_empty() {
        let Some(after) = rest.trim_start_matches(blank).strip_prefix(';') else {
            return false;
        };
        rest = after;
        let next = rest.trim_start_matches(blank);
        if next.is_empty() {
            return true;
        }
        if next.starts_with(';') {
            continue;
        }
        let Some(value) = after_token(next).and_then(|r| r.strip_prefix('=')) else {
            return false;
        };
        let Some(after) = after_quoted(value).or_else(|| after_token(value)) else {
            return false;
        };
        rest = after;
    }
    true
}

// The capture-free variants have the language of the built-in they are named
// after, so its recognizer is theirs.
pub use date_time as date_time_text;
pub use dot_atom_email_address as dot_atom_email_address_text;
pub use email_address as email_address_text;
pub use full_date as full_date_text;
pub use full_time as full_time_text;
pub use http_url as http_url_text;
pub use mime_type as mime_type_text;
pub use semantic_version as semantic_version_text;
