//! Render an [`Allowlist`] as a deny-default macOS Seatbelt profile.
//!
//! # Shape of the profile
//!
//! Seatbelt evaluates rules in order and the *last* matching rule wins, so the
//! profile is: deny everything first, then add allows.
//!
//! ```text
//!   (version 1)
//!   (deny default (with message "TAG"))     <- the base deny; TAG ties every
//!                                              kernel log line to this run
//!   (allow file-read* ...system runtime...) <- just enough for dyld + libc
//!   (allow file-read* ...allowlist reads...)
//!   (allow file-write* ...allowlist writes...)
//!   (allow process-exec ...)  (allow process-fork)
//!   (allow network-outbound (remote tcp "*:PORT"))
//! ```
//!
//! `capability-os-sandbox` models this base as `macos.seatbelt.deny_default`
//! but its applier starts from `(allow default)`; this renderer is what
//! actually installs it.
//!
//! # Injection safety
//!
//! A profile is text. Every path is interpolated only inside a double-quoted
//! literal, `"` and `\` are escaped, and control characters are refused (the
//! policy layer already refuses them; this layer re-checks because it is the
//! one that writes the dangerous text). The tag is restricted to
//! `[A-Za-z0-9-]`.

use crate::policy::{Allowlist, ExecGrant, NetGrant, PathGrant};
use std::fmt;

/// Seatbelt base primitives this crate installs on macOS, as named by
/// `capability-os-sandbox`'s `BasePolicy`.
pub fn installed_base_primitives() -> Vec<&'static str> {
    capability_os_sandbox::BasePolicy::for_os(capability_os_sandbox::OsFamily::Macos).primitives
}

/// What a freshly exec'd dynamically-linked macOS process needs to start.
/// Deliberately not `$HOME`, not `/Users`, not `/private/etc` (so `/etc/ssl`,
/// `/etc/passwd` and friends are denied unless declared).
const SYSTEM_READ_SUBPATHS: &[&str] = &[
    "/usr/lib",
    "/usr/share",
    "/System/Library",
    "/System/Cryptexes",
    "/System/Volumes/Preboot/Cryptexes",
    "/private/var/db/dyld",
    "/bin",
    "/usr/bin",
    "/usr/libexec",
];

/// Single files and the symlinks macOS resolves on every path lookup.
const SYSTEM_READ_LITERALS: &[&str] = &[
    "/",
    "/dev/null",
    "/dev/zero",
    "/dev/urandom",
    "/dev/random",
    "/dev/dtracehelper",
    "/private/var/select/sh",
    // Identity and TLS defaults every libc/libcurl start-up reads. No secrets.
    "/private/etc/passwd",
    "/private/etc/ssl/openssl.cnf",
];

/// Metadata-only (stat) of the well-known top-level symlinks.
const SYSTEM_METADATA_LITERALS: &[&str] = &["/tmp", "/var", "/etc", "/private", "/usr", "/System"];

/// Why a profile could not be rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    /// A path contained a control character.
    ControlCharacter(String),
    /// The run tag was not `[A-Za-z0-9-]{8,64}`.
    BadTag(String),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfileError::ControlCharacter(p) => {
                write!(f, "profile literal contains a control character: {p:?}")
            }
            ProfileError::BadTag(t) => write!(f, "invalid run tag: {t:?}"),
        }
    }
}

impl std::error::Error for ProfileError {}

/// Escape one string for a Seatbelt double-quoted literal.
pub fn escape_literal(text: &str) -> Result<String, ProfileError> {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_control() {
            return Err(ProfileError::ControlCharacter(text.to_string()));
        }
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            other => out.push(other),
        }
    }
    Ok(out)
}

fn filter(grant: &PathGrant) -> Result<String, ProfileError> {
    let (kind, path) = match grant {
        PathGrant::Literal(p) => ("literal", p),
        PathGrant::Subpath(p) => ("subpath", p),
    };
    Ok(format!("({kind} \"{}\")", escape_literal(path)?))
}

fn allow_line(operation: &str, filters: &[String]) -> String {
    if filters.is_empty() {
        return String::new();
    }
    format!("(allow {operation}\n  {})\n", filters.join("\n  "))
}

/// Render the profile for `allow`, tagging every denial with `tag`.
pub fn render(allow: &Allowlist, tag: &str) -> Result<String, ProfileError> {
    let tag_ok =
        (8..=64).contains(&tag.len()) && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !tag_ok {
        return Err(ProfileError::BadTag(tag.to_string()));
    }

    let mut out = String::new();
    out.push_str("(version 1)\n");
    out.push_str(&format!("(deny default (with message \"{tag}\"))\n"));

    // System runtime: enough to start a process, nothing about the user.
    let mut system = Vec::new();
    for p in SYSTEM_READ_SUBPATHS {
        system.push(format!("(subpath \"{p}\")"));
    }
    for p in SYSTEM_READ_LITERALS {
        system.push(format!("(literal \"{p}\")"));
    }
    out.push_str(&allow_line("file-read*", &system));
    let meta: Vec<String> = SYSTEM_METADATA_LITERALS
        .iter()
        .map(|p| format!("(literal \"{p}\")"))
        .collect();
    out.push_str(&allow_line("file-read-metadata", &meta));
    out.push_str(
        "(allow file-write-data (literal \"/dev/null\") (literal \"/dev/dtracehelper\"))\n",
    );
    // The system shell is a variant selector that execs /bin/bash; shells
    // are always runnable (a script run by sh gains nothing by running sh).
    out.push_str("(allow process-exec (literal \"/bin/sh\") (literal \"/bin/bash\"))\n");
    out.push_str("(allow sysctl-read)\n");
    // dyld/libc start-up chatter, scoped to the exact service and device.
    out.push_str(
        "(allow ipc-posix-shm-read-data (ipc-posix-name \"apple.shm.notification_center\"))\n",
    );
    out.push_str("(allow file-ioctl (literal \"/dev/dtracehelper\"))\n");
    out.push_str(
        "(allow mach-lookup (global-name \"com.apple.system.notification_center\") \
         (global-name \"com.apple.system.opendirectoryd.libinfo\") \
         (global-name \"com.apple.logd\"))\n",
    );
    // A process may signal itself (shells do); never another process.
    out.push_str("(allow signal (target self))\n");
    out.push_str("(allow process-fork)\n");

    let reads: Result<Vec<String>, _> = allow.read.iter().map(filter).collect();
    out.push_str(&allow_line("file-read*", &reads?));
    let writes: Result<Vec<String>, _> = allow.write.iter().map(filter).collect();
    out.push_str(&allow_line("file-write*", &writes?));

    match &allow.exec {
        ExecGrant::Any => out.push_str("(allow process-exec)\n"),
        ExecGrant::Only(list) => {
            let filters: Result<Vec<String>, _> = list.iter().map(filter).collect();
            out.push_str(&allow_line("process-exec", &filters?));
        }
    }

    let net: Vec<String> = allow
        .net
        .iter()
        .map(|g| match g {
            NetGrant::AnyHostPort(port) => format!("(remote tcp \"*:{port}\")"),
            NetGrant::LocalhostPort(port) => format!("(remote tcp \"localhost:{port}\")"),
        })
        .collect();
    out.push_str(&allow_line("network-outbound", &net));
    Ok(out)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const TAG: &str = "is-test-0123456789";

    #[test]
    fn profile_starts_with_the_tagged_base_deny() {
        let p = render(&Allowlist::empty(), TAG).unwrap();
        assert!(
            p.starts_with("(version 1)\n(deny default (with message \"is-test-0123456789\"))\n")
        );
        assert!(!p.contains("(allow default)"));
        // Nothing user-specific is readable by default.
        assert!(!p.contains("/Users"));
        assert!(!p.contains("network-outbound"));
        // Only the system shells are executable without a grant.
        assert!(!p.contains("(allow process-exec)"));
        assert!(!p.contains("/usr/bin/curl"));
    }

    #[test]
    fn grants_are_rendered_exactly() {
        let mut a = Allowlist::empty();
        a.allow_write("/tmp").unwrap();
        a.allow_connect("localhost:9").unwrap();
        a.allow_connect("*:443").unwrap();
        a.allow_exec("/bin/sh").unwrap();
        let p = render(&a, TAG).unwrap();
        // Grants are canonicalised: /tmp is /private/tmp on macOS but stays
        // /tmp on Linux, so the expectation is computed, not hard-coded.
        let tmp = std::fs::canonicalize("/tmp").unwrap();
        let expected = format!("(allow file-write*\n  (subpath \"{}\")", tmp.display());
        assert!(p.contains(&expected), "missing {expected:?} in {p}");
        assert!(p.contains("(remote tcp \"localhost:9\")"));
        assert!(p.contains("(remote tcp \"*:443\")"));
        assert!(p.contains("(allow process-exec\n"));
    }

    #[test]
    fn quotes_parens_and_backslashes_cannot_break_out_of_the_literal() {
        let hostile = "/tmp/x\") (allow default) (literal \"y";
        assert_eq!(
            escape_literal(hostile).unwrap(),
            "/tmp/x\\\") (allow default) (literal \\\"y"
        );
        let mut a = Allowlist::empty();
        a.read.push(PathGrant::Literal(hostile.to_string()));
        let p = render(&a, TAG).unwrap();
        // The only `(allow default)` text is inside an escaped literal.
        assert!(!p.lines().any(|l| l.trim() == "(allow default)"));
        assert!(p.contains("(literal \"/tmp/x\\\") (allow default) (literal \\\"y\")"));
        assert_eq!(escape_literal("a\\b").unwrap(), "a\\\\b");
    }

    #[test]
    fn control_characters_and_bad_tags_are_refused() {
        assert!(escape_literal("a\nb").is_err());
        assert!(escape_literal("a\0b").is_err());
        let mut a = Allowlist::empty();
        a.read.push(PathGrant::Literal("/tmp/a\nb".to_string()));
        assert!(render(&a, TAG).is_err());
        for bad in ["", "short", "has space-0123456789", "q\"uote-0123456789"] {
            assert!(render(&Allowlist::empty(), bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn any_exec_grant_is_unfiltered_and_base_primitives_are_named() {
        let mut a = Allowlist::empty();
        a.allow_exec("*").unwrap();
        assert!(render(&a, TAG).unwrap().contains("(allow process-exec)\n"));
        assert!(installed_base_primitives().contains(&"macos.seatbelt.deny_default"));
    }
}
