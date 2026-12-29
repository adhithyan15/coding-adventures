//! Closed target grammars of Spec 13 for the device categories and for the
//! `fs` `web-storage:<name>` form.
//!
//! Most targets are paths, hosts or names that each category interprets for
//! itself. Device targets are different: each has a small fixed shape, and a
//! string outside that shape is an error rather than a narrower or wider grant.
//!
//! ```text
//!   audio, gpu               "default", a label, or "*"
//!   clipboard, notification  "default"
//!   bluetooth                "service:<uuid>", a label, or "*"
//!   hid                      "<vid>:<pid>", "usage:<page>:<id>", or "*"
//!   serial                   a label, "COM<n>", or a /dev/ path or glob
//!   fs "web-storage:<name>"  read and write only
//! ```
//!
//! A label is chosen by the application (`studio-monitors`). It can hold no
//! `/`, `\`, `:` or `*`, so it can never be mistaken for a path, a `host:port`
//! or a pattern.

/// Prefix of the browser-persistence target form.
pub(crate) const WEB_STORAGE_PREFIX: &str = "web-storage:";

/// Whether `category` is one of the seven Spec 13 device categories.
pub(crate) fn is_device_category(category: &str) -> bool {
    matches!(
        category,
        "audio" | "clipboard" | "gpu" | "serial" | "bluetooth" | "hid" | "notification"
    )
}

/// Whether `target` fits the grammar of `(category, action)`. Categories
/// without a closed grammar accept any target here.
pub(crate) fn valid_target(category: &str, action: &str, target: &str) -> bool {
    let is_label = label(target) && target != "default";
    match category {
        "audio" | "gpu" => target == "*" || label(target),
        "clipboard" | "notification" => target == "default",
        "bluetooth" => target == "*" || is_label || service_uuid(target),
        "hid" => target == "*" || hid_id(target),
        // "COM<n>" is itself label-shaped, so it needs no case of its own.
        "serial" => is_label || serial_path(target),
        "fs" => match target.strip_prefix(WEB_STORAGE_PREFIX) {
            Some(name) => {
                matches!(action, "read" | "write")
                    && !name.is_empty()
                    && name.bytes().all(name_byte)
            }
            None => true,
        },
        _ => true,
    }
}

fn name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
}

/// `[A-Za-z0-9][A-Za-z0-9._-]*`
fn label(target: &str) -> bool {
    target
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && target.bytes().all(name_byte)
}

fn lower_hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `service:` and a 128-bit UUID in lowercase hyphenated form.
fn service_uuid(target: &str) -> bool {
    let Some(uuid) = target.strip_prefix("service:") else {
        return false;
    };
    let groups: Vec<&str> = uuid.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, length)| lower_hex(group, length))
}

/// `<vid>:<pid>` or `usage:<page>:<id>`, every number four lowercase hex digits.
fn hid_id(target: &str) -> bool {
    target
        .strip_prefix("usage:")
        .unwrap_or(target)
        .split_once(':')
        .is_some_and(|(first, second)| lower_hex(first, 4) && lower_hex(second, 4))
}

/// An absolute `/dev/` path, or one whose final segment is a restricted glob.
fn serial_path(target: &str) -> bool {
    let Some(rest) = target.strip_prefix("/dev/") else {
        return false;
    };
    let mut segments = rest.split('/').peekable();
    while let Some(segment) = segments.next() {
        if matches!(segment, "" | "." | "..") {
            return false;
        }
        if segment.bytes().all(name_byte) {
            continue;
        }
        if segments.peek().is_some() || !serial_glob_segment(segment) {
            return false;
        }
    }
    true
}

/// `tty` or `cu.`, at least one more character, then `*`s separated by
/// literals. `tty*`, `**` and a bare `*` are refused.
fn serial_glob_segment(segment: &str) -> bool {
    let Some(rest) = segment
        .strip_prefix("tty")
        .or_else(|| segment.strip_prefix("cu."))
    else {
        return false;
    };
    !rest.starts_with('*')
        && !rest.contains("**")
        && rest.contains('*')
        && rest.bytes().all(|b| b == b'*' || name_byte(b))
}
