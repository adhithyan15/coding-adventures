//! Audacity Label Track (`.txt`) parser and formatter (**AUD06**).
//!
//! Audacity exports point and region labels as tab-separated UTF-8 lines:
//!
//! ```text
//! start_sec\tend_sec\tlabel
//! ```
//!
//! This implementation uses zero regular expressions (**CWE-1333**), zero
//! recursion (**CWE-674**), strict finite timestamp bounds
//! (`0.0 <= start_sec <= end_sec`), and upfront limits (`<= MAX_LABELS`,
//! line length `<= MAX_TEXT_BYTES`).

use crate::error::{
    validate_clean_text, ContainerError, MAX_CONTAINER_BYTES, MAX_LABELS, MAX_TEXT_BYTES,
};
use crate::warrant_ops::validate_label_count;
use std::fmt::Write as _;

/// A single validated Audacity label entry (`start_sec`, `end_sec`, `label`).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioLabel {
    /// Start timestamp in seconds (`>= 0.0`, finite).
    pub start_sec: f64,
    /// End timestamp in seconds (`>= start_sec`, finite).
    pub end_sec: f64,
    /// Label text (UTF-8, bounded `<= MAX_TEXT_BYTES`, no NUL/control characters).
    pub label: String,
}

impl AudioLabel {
    /// Construct and validate a single [`AudioLabel`].
    pub fn new(start_sec: f64, end_sec: f64, label: impl Into<String>) -> Result<Self, ContainerError> {
        let label = label.into();
        validate_label_fields(start_sec, end_sec, &label)?;
        Ok(Self {
            start_sec: if start_sec == 0.0 { 0.0 } else { start_sec },
            end_sec: if end_sec == 0.0 { 0.0 } else { end_sec },
            label,
        })
    }
}

fn validate_label_fields(start_sec: f64, end_sec: f64, label: &str) -> Result<(), ContainerError> {
    if !start_sec.is_finite() || start_sec < 0.0 {
        return Err(ContainerError::InvalidParameter {
            field: "start_sec",
            reason: format!("label start_sec must be finite and >= 0.0, got {start_sec}"),
        });
    }
    if !end_sec.is_finite() || end_sec < start_sec {
        return Err(ContainerError::InvalidParameter {
            field: "end_sec",
            reason: format!(
                "label end_sec ({end_sec}) must be finite and >= start_sec ({start_sec})"
            ),
        });
    }
    validate_clean_text("audacity label", label)
}

fn parse_finite_timestamp(field: &'static str, raw: &str) -> Result<f64, ContainerError> {
    if raw.is_empty() || raw.trim() != raw {
        return Err(ContainerError::InvalidText {
            context: field,
            reason: "timestamp must be non-empty without surrounding whitespace".to_string(),
        });
    }
    let val: f64 = raw.parse().map_err(|_| ContainerError::InvalidText {
        context: field,
        reason: format!("invalid floating-point timestamp '{raw}'"),
    })?;
    if !val.is_finite() || val < 0.0 {
        return Err(ContainerError::InvalidParameter {
            field,
            reason: format!("timestamp must be finite and >= 0.0, got {val}"),
        });
    }
    Ok(if val == 0.0 { 0.0 } else { val })
}

/// Parse an Audacity Label Track `.txt` UTF-8 string into validated [`AudioLabel`] entries.
///
/// Enforces:
/// - Input byte length `<= MAX_CONTAINER_BYTES`
/// - Each line length `<= MAX_TEXT_BYTES` (`4096` bytes)
/// - Exact 3 tab-separated columns (`start_sec\tend_sec\tlabel`), zero regex
/// - `0.0 <= start_sec <= end_sec`, finite
/// - Total labels `<= MAX_LABELS` (`16,384`)
pub fn parse_audacity_labels(text: &str) -> Result<Vec<AudioLabel>, ContainerError> {
    if text.len() > MAX_CONTAINER_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: text.len() as u64,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    let trimmed = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text);
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let mut labels = Vec::new();
    for raw_line in trimmed.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            return Err(ContainerError::InvalidText {
                context: "audacity label line",
                reason: "unexpected empty line in label track".to_string(),
            });
        }
        if line.len() > MAX_TEXT_BYTES {
            return Err(ContainerError::LimitExceeded {
                limit: "MAX_TEXT_BYTES",
                actual: line.len() as u64,
                max: MAX_TEXT_BYTES as u64,
            });
        }
        let mut parts = line.split('\t');
        let start_str = parts.next().ok_or(ContainerError::InvalidText {
            context: "audacity label line",
            reason: "missing start_sec column".to_string(),
        })?;
        let end_str = parts.next().ok_or(ContainerError::InvalidText {
            context: "audacity label line",
            reason: "missing end_sec column".to_string(),
        })?;
        let label_str = parts.next().ok_or(ContainerError::InvalidText {
            context: "audacity label line",
            reason: "missing label column".to_string(),
        })?;
        if parts.next().is_some() {
            return Err(ContainerError::InvalidText {
                context: "audacity label line",
                reason: "unexpected extra tab column".to_string(),
            });
        }

        let start_sec = parse_finite_timestamp("start_sec", start_str)?;
        let end_sec = parse_finite_timestamp("end_sec", end_str)?;
        if end_sec < start_sec {
            return Err(ContainerError::InvalidParameter {
                field: "end_sec",
                reason: format!("end_sec ({end_sec}) < start_sec ({start_sec})"),
            });
        }
        validate_clean_text("audacity label", label_str)?;
        let _ = validate_label_count(labels.len() as u64, 1)?;
        labels.push(AudioLabel {
            start_sec,
            end_sec,
            label: label_str.to_string(),
        });
    }
    Ok(labels)
}

/// Parse an Audacity Label Track `.txt` allowing a single trailing newline (`\n` or `\r\n`).
///
/// Convenience wrapper when raw files end with a standard line terminator.
pub fn parse_audacity_labels_bytes(bytes: &[u8]) -> Result<Vec<AudioLabel>, ContainerError> {
    if bytes.len() > MAX_CONTAINER_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: bytes.len() as u64,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|e| ContainerError::InvalidText {
        context: "audacity label track",
        reason: format!("invalid UTF-8: {e}"),
    })?;
    parse_audacity_labels(text)
}

/// Format validated [`AudioLabel`] entries into canonical Audacity `.txt` format.
pub fn format_audacity_labels(labels: &[AudioLabel]) -> Result<String, ContainerError> {
    if labels.len() > MAX_LABELS {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_LABELS",
            actual: labels.len() as u64,
            max: MAX_LABELS as u64,
        });
    }
    let mut out = String::new();
    for entry in labels {
        validate_label_fields(entry.start_sec, entry.end_sec, &entry.label)?;
        let s = if entry.start_sec == 0.0 {
            0.0
        } else {
            entry.start_sec
        };
        let e = if entry.end_sec == 0.0 {
            0.0
        } else {
            entry.end_sec
        };
        let _ = writeln!(out, "{s:.6}\t{e:.6}\t{}", entry.label);
    }
    if out.len() > MAX_CONTAINER_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: out.len() as u64,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    Ok(out)
}
