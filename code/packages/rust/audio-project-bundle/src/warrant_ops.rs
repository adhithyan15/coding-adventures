//! Exact-domain integer validation operations matching
//! `code/specs/audio-project-bundle.warrant` (`AUD10` / `VER04h` / `VER15`).
//!
//! All 8 functions operate purely in checked `u64` arithmetic with zero heap
//! allocation, zero floating-point math, and zero panics.

use crate::error::{
    BundleError, MAX_ALLOC_BYTES, MAX_ASSETS, MAX_EDL_EVENTS, MAX_JOURNAL_ENTRIES, MAX_LABELS,
    MAX_MANIFEST_BYTES, MAX_PATH_BYTES, MAX_PATH_SEGMENTS, MAX_SEGMENT_BYTES, MAX_WORK_BUDGET,
};

/// Validated manifest byte length returned by [`validate_manifest_bytes_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManifestByteCount {
    /// Byte length of the serialized manifest (`1..=MAX_MANIFEST_BYTES`).
    pub bytes: u64,
}

/// Validated asset count returned by [`validate_asset_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetCount {
    /// Total assets after addition (`0..=MAX_ASSETS`).
    pub assets: u64,
}

/// Validated journal append step returned by [`validate_journal_step_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalStep {
    /// Entry count after appending (`1..=MAX_JOURNAL_ENTRIES`).
    pub count_after: u64,
    /// Next expected monotonic sequence number (`entry_seq + 1`).
    pub next_seq: u64,
}

/// Validated journal chain verification result returned by [`verify_chain_step_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainStep {
    /// Next expected sequence number (`seq + 1`).
    pub next_seq: u64,
}

/// Validated canonical path shape bounds returned by [`validate_path_bounds_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathBounds {
    /// Total path byte length (`1..=MAX_PATH_BYTES`).
    pub path_bytes: u64,
    /// Number of `/` segments (`1..=MAX_PATH_SEGMENTS`).
    pub segments: u64,
}

/// Validated resource budget step returned by [`validate_work_budget_u64`] and
/// [`validate_alloc_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetStep {
    /// Cumulative units or bytes used after the charge.
    pub used_after: u64,
    /// Remaining units or bytes before the cap.
    pub remaining: u64,
}

/// Validate that a serialized manifest byte length lies in `1..=MAX_MANIFEST_BYTES`.
pub fn validate_manifest_bytes_u64(len_bytes: u64) -> Result<ManifestByteCount, BundleError> {
    if len_bytes == 0 {
        return Err(BundleError::InvalidInput {
            field: "len_bytes",
            reason: "manifest byte length must be >= 1".to_string(),
        });
    }
    if len_bytes > MAX_MANIFEST_BYTES as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_MANIFEST_BYTES",
            actual: len_bytes,
            max: MAX_MANIFEST_BYTES as u64,
        });
    }
    Ok(ManifestByteCount { bytes: len_bytes })
}

/// Validate adding `delta_assets` to `current_assets` without overflowing `u64`
/// or exceeding `MAX_ASSETS` (`16,384`).
pub fn validate_asset_budget_u64(
    current_assets: u64,
    delta_assets: u64,
) -> Result<AssetCount, BundleError> {
    let total = current_assets
        .checked_add(delta_assets)
        .ok_or(BundleError::ArithmeticOverflow {
            context: "asset budget",
        })?;
    if total > MAX_ASSETS as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_ASSETS",
            actual: total,
            max: MAX_ASSETS as u64,
        });
    }
    Ok(AssetCount { assets: total })
}

/// Validate appending one journal entry at `entry_seq` when `current_count`
/// entries exist and `expected_seq` is expected next.
pub fn validate_journal_step_u64(
    current_count: u64,
    expected_seq: u64,
    entry_seq: u64,
) -> Result<JournalStep, BundleError> {
    let cap = MAX_JOURNAL_ENTRIES as u64;
    if current_count >= cap {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_JOURNAL_ENTRIES",
            actual: current_count,
            max: cap,
        });
    }
    if entry_seq != expected_seq {
        return Err(BundleError::SequenceError {
            expected: expected_seq,
            actual: entry_seq,
        });
    }
    let next_seq = expected_seq
        .checked_add(1)
        .ok_or(BundleError::ArithmeticOverflow {
            context: "journal sequence",
        })?;
    Ok(JournalStep {
        count_after: current_count + 1,
        next_seq,
    })
}

/// Verify one chained journal step's sequence number and checksum tag parity.
pub fn verify_chain_step_u64(
    prev_tag: u64,
    expected_tag: u64,
    seq: u64,
    expected_seq: u64,
) -> Result<ChainStep, BundleError> {
    if seq != expected_seq {
        return Err(BundleError::SequenceError {
            expected: expected_seq,
            actual: seq,
        });
    }
    if prev_tag != expected_tag {
        return Err(BundleError::ChecksumMismatch { seq });
    }
    if seq >= MAX_JOURNAL_ENTRIES as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_JOURNAL_ENTRIES",
            actual: seq,
            max: MAX_JOURNAL_ENTRIES as u64,
        });
    }
    Ok(ChainStep { next_seq: seq + 1 })
}

/// Validate canonical relative path size and segment bounds (`CWE-22 / CWE-400`).
pub fn validate_path_bounds_u64(
    path_bytes: u64,
    segments: u64,
    max_seg_bytes: u64,
) -> Result<PathBounds, BundleError> {
    if path_bytes == 0 || segments == 0 || max_seg_bytes == 0 {
        return Err(BundleError::InvalidInput {
            field: "path_bounds",
            reason: "path_bytes, segments, and max_seg_bytes must be >= 1".to_string(),
        });
    }
    if path_bytes > MAX_PATH_BYTES as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_PATH_BYTES",
            actual: path_bytes,
            max: MAX_PATH_BYTES as u64,
        });
    }
    if segments > MAX_PATH_SEGMENTS as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_PATH_SEGMENTS",
            actual: segments,
            max: MAX_PATH_SEGMENTS as u64,
        });
    }
    if max_seg_bytes > MAX_SEGMENT_BYTES as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_SEGMENT_BYTES",
            actual: max_seg_bytes,
            max: MAX_SEGMENT_BYTES as u64,
        });
    }
    let min_bytes = 2 * segments - 1;
    if path_bytes < min_bytes || max_seg_bytes > path_bytes {
        return Err(BundleError::InvalidInput {
            field: "path_bounds",
            reason: "inconsistent path byte length and segment count".to_string(),
        });
    }
    Ok(PathBounds {
        path_bytes,
        segments,
    })
}

/// Validate charging `charge_work` onto `spent_work` against `max_work <= MAX_WORK_BUDGET`.
pub fn validate_work_budget_u64(
    spent_work: u64,
    charge_work: u64,
    max_work: u64,
) -> Result<BudgetStep, BundleError> {
    if max_work > MAX_WORK_BUDGET {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            actual: max_work,
            max: MAX_WORK_BUDGET,
        });
    }
    if spent_work > max_work {
        return Err(BundleError::WorkBudgetExhausted {
            requested: charge_work,
            remaining: 0,
        });
    }
    let next = spent_work
        .checked_add(charge_work)
        .ok_or(BundleError::ArithmeticOverflow {
            context: "work budget",
        })?;
    if next > max_work {
        return Err(BundleError::WorkBudgetExhausted {
            requested: charge_work,
            remaining: max_work - spent_work,
        });
    }
    Ok(BudgetStep {
        used_after: next,
        remaining: max_work - next,
    })
}

/// Validate charging `charge_bytes` onto `used_bytes` against `max_alloc_bytes <= MAX_ALLOC_BYTES`.
pub fn validate_alloc_budget_u64(
    used_bytes: u64,
    charge_bytes: u64,
    max_alloc_bytes: u64,
) -> Result<BudgetStep, BundleError> {
    if max_alloc_bytes > MAX_ALLOC_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            actual: max_alloc_bytes,
            max: MAX_ALLOC_BYTES,
        });
    }
    if used_bytes > max_alloc_bytes {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            actual: used_bytes,
            max: max_alloc_bytes,
        });
    }
    let next = used_bytes
        .checked_add(charge_bytes)
        .ok_or(BundleError::ArithmeticOverflow {
            context: "allocation budget",
        })?;
    if next > max_alloc_bytes {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            actual: next,
            max: max_alloc_bytes,
        });
    }
    Ok(BudgetStep {
        used_after: next,
        remaining: max_alloc_bytes - next,
    })
}

/// Validate CMX 3600 EDL event count and Audacity label count against their caps.
pub fn validate_edl_label_bounds_u64(
    edl_events: u64,
    label_count: u64,
) -> Result<(u64, u64), BundleError> {
    if edl_events > MAX_EDL_EVENTS as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_EDL_EVENTS",
            actual: edl_events,
            max: MAX_EDL_EVENTS as u64,
        });
    }
    if label_count > MAX_LABELS as u64 {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_LABELS",
            actual: label_count,
            max: MAX_LABELS as u64,
        });
    }
    Ok((edl_events, label_count))
}
