//! Strict canonical relative path containment (`CWE-22`) for `audio-project-bundle` (`AUD10`).
//!
//! Pure string validation with zero filesystem access (`"capabilities": []`):
//!
//! | Rule | Accepted | Rejected |
//! |---|---|---|
//! | Length | `1..=512` bytes | `""`, `> 512` bytes |
//! | Slashes | Single `/` separator | Leading `/`, trailing `/`, `//`, any `\` (UNC `\\server\share`) |
//! | Drive / ADS | `audio/clip_01.wav` | `C:foo`, `C:/foo`, `clip.wav:Zone.Identifier`, `a:b/c` |
//! | Control / NUL | Printable UTF-8 | `\0`, `\r`, `\n`, `\t`, DEL, Unicode controls |
//! | Traversal | `a..b/c.wav`, `.hidden`? No: `.` & `..` rejected | `.`, `..`, `a/../b`, `a/./b` |
//! | Windows chars | `mix-01 (v2).wav` | `*`, `?`, `"`, `<`, `>`, `|` |
//! | Segment edge | `take_1.wav` | Leading/trailing `' '`, trailing `'.'` (`foo.`) |
//! | Device names | `console.wav`, `aux_bus.wav` | `CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9` (bare or with `.ext`) |

use crate::budget::WorkBudget;
use crate::error::{
    is_forbidden_control_or_bidi, BundleError, MAX_PATH_BYTES, MAX_PATH_SEGMENTS, MAX_SEGMENT_BYTES,
};

/// Validated canonical relative POSIX-style bundle path (`a/b/c.wav`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalRelPath(String);

impl CanonicalRelPath {
    /// Validate and construct a [`CanonicalRelPath`] under `budget`.
    pub fn parse(raw: &str, budget: &mut WorkBudget) -> Result<Self, BundleError> {
        validate_relative_path(raw, budget)
    }

    /// Borrow the validated canonical relative path string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Iterate over `/` path segments.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }
}

/// Return `true` if `segment` matches a Windows reserved DOS/Win32 device name
/// (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `CLOCK$`, `COM1..9`,
/// `LPT1..9`, and superscript `COM¹/²/³` / `LPT¹/²/³`), case-insensitively,
/// with or without any `.extension` (or trailing whitespace/dots).
#[must_use]
pub fn is_windows_reserved_device_name(segment: &str) -> bool {
    let trimmed = segment.trim_end_matches([' ', '.']);
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches([' ', '.']);
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "CLOCK$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "COM\u{00B9}"
            | "COM\u{00B2}"
            | "COM\u{00B3}"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
            | "LPT\u{00B9}"
            | "LPT\u{00B2}"
            | "LPT\u{00B3}"
    )
}

/// Reject symlink/junction/hardlink/device metadata markers in bundle entries (`CWE-22`).
pub fn validate_non_symlink_metadata(
    entry_kind: &str,
    is_symlink: Option<bool>,
    has_symlink_target: bool,
) -> Result<(), BundleError> {
    if is_symlink == Some(true) || has_symlink_target {
        return Err(BundleError::PathViolation {
            reason: "symlink/junction metadata is forbidden in project bundle",
        });
    }
    let lower = entry_kind.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "symlink" | "junction" | "hardlink" | "reparse" | "device" | "fifo" | "socket"
    ) {
        return Err(BundleError::PathViolation {
            reason: "non-regular entry kind (symlink/junction/device) is forbidden",
        });
    }
    Ok(())
}

/// Validate a strict canonical relative bundle path (`CWE-22`), charging `budget`.
pub fn validate_relative_path(
    raw: &str,
    budget: &mut WorkBudget,
) -> Result<CanonicalRelPath, BundleError> {
    budget.charge(1)?;
    if raw.is_empty() {
        return Err(BundleError::PathViolation {
            reason: "path must not be empty",
        });
    }
    if raw.len() > MAX_PATH_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_PATH_BYTES",
            actual: raw.len() as u64,
            max: MAX_PATH_BYTES as u64,
        });
    }

    let scan_work = (raw.len() as u64).div_ceil(8).max(1);
    budget.charge_both(scan_work, raw.len() as u64)?;

    if raw.starts_with('/') || raw.ends_with('/') {
        return Err(BundleError::PathViolation {
            reason: "leading or trailing '/' is forbidden",
        });
    }

    for ch in raw.chars() {
        if ch == '\0' || is_forbidden_control_or_bidi(ch) {
            return Err(BundleError::PathViolation {
                reason: "NUL, control, or Unicode BIDI/format character is forbidden",
            });
        }
        if ch == '\\' {
            return Err(BundleError::PathViolation {
                reason: "backslash '\\' and UNC paths are forbidden",
            });
        }
        if ch == ':' {
            return Err(BundleError::PathViolation {
                reason: "colon ':' (Windows drive prefix or NTFS ADS) is forbidden",
            });
        }
        if matches!(ch, '*' | '?' | '"' | '<' | '>' | '|') {
            return Err(BundleError::PathViolation {
                reason: "Windows reserved filename character is forbidden",
            });
        }
    }

    let mut seg_count = 0usize;
    for seg in raw.split('/') {
        seg_count += 1;
        if seg_count > MAX_PATH_SEGMENTS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_PATH_SEGMENTS",
                actual: seg_count as u64,
                max: MAX_PATH_SEGMENTS as u64,
            });
        }
        if seg.is_empty() {
            return Err(BundleError::PathViolation {
                reason: "empty path segment ('//') is forbidden",
            });
        }
        if seg.len() > MAX_SEGMENT_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_SEGMENT_BYTES",
                actual: seg.len() as u64,
                max: MAX_SEGMENT_BYTES as u64,
            });
        }
        if seg == "." || seg == ".." {
            return Err(BundleError::PathViolation {
                reason: "'.' and '..' traversal segments are forbidden",
            });
        }
        if seg.starts_with(' ') || seg.ends_with(' ') || seg.ends_with('.') {
            return Err(BundleError::PathViolation {
                reason: "leading/trailing space or trailing dot in segment is forbidden",
            });
        }
        if seg.chars().any(|c| c.is_whitespace() && c != ' ') {
            return Err(BundleError::PathViolation {
                reason: "non-ASCII or non-space whitespace in path segment is forbidden",
            });
        }
        if is_windows_reserved_device_name(seg) {
            return Err(BundleError::PathViolation {
                reason: "Windows reserved device name is forbidden",
            });
        }
    }

    Ok(CanonicalRelPath(raw.to_string()))
}
