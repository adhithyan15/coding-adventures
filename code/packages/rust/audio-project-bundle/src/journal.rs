//! Checksummed incremental autosave and recovery journal (`AUD10`).
//!
//! Wire format (`AJR1`, version `1`):
//!
//! ```text
//!   Header (6 bytes):  b"AJR1" | version_u16_le (1)
//!   Entry  (81 + N):   seq_u64_le | op_u8 | payload_len_u32_le |
//!                      prev_chain_sha256 (32B) | entry_sha256 (32B) |
//!                      frame_crc32c_u32_le | payload (payload_len bytes)
//! ```
//!
//! Every entry chains via `prev_chain_sha256` and authenticates both its
//! framing (Castagnoli CRC32C) and its semantic record (`entry_sha256`).
//!
//! - [`AutosaveJournal::verify_bytes_strict`] fails closed on any tamper,
//!   checksum mismatch, sequence gap, or tail truncation.
//! - [`AutosaveJournal::recover_from_bytes`] deterministically recovers the
//!   longest intact prefix `0..k` up to the last valid entry before crash
//!   truncation or tail corruption.

use crate::budget::WorkBudget;
use crate::checksum::{crc32c_update, Sha256Hasher};
use crate::error::{
    validate_project_name, BundleError, MAX_JOURNAL_BYTES, MAX_JOURNAL_ENTRIES,
    MAX_JOURNAL_PAYLOAD_BYTES, MAX_TRACKS,
};
use crate::interchange::{
    parse_audacity_labels, parse_cmx3600_edl, AudacityLabel, EdlEvent, EdlFrameRate,
};
use crate::json::parse_json_budgeted;
use crate::manifest::{AssetRef, ProjectManifest};

const JOURNAL_MAGIC: [u8; 4] = *b"AJR1";
const JOURNAL_VERSION: u16 = 1;
const JOURNAL_HEADER_BYTES: usize = 6;
const ENTRY_HEADER_BYTES: usize = 81;

/// Incremental autosave operation kinds recorded in the recovery journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum JournalOpKind {
    /// Full canonical JSON manifest snapshot checkpoint.
    CheckpointManifest = 1,
    /// Add a content-addressed asset reference (JSON payload).
    AddAsset = 2,
    /// Remove an asset by `asset_id` (UTF-8 payload).
    RemoveAsset = 3,
    /// Update `project_name` and/or `tracks_count` (JSON payload).
    UpdateMetadata = 4,
    /// Append Audacity labels (tab-separated text payload).
    AddLabel = 5,
    /// Replace embedded CMX 3600 EDL (EDL text payload).
    UpdateEdl = 6,
}

impl JournalOpKind {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::CheckpointManifest),
            2 => Some(Self::AddAsset),
            3 => Some(Self::RemoveAsset),
            4 => Some(Self::UpdateMetadata),
            5 => Some(Self::AddLabel),
            6 => Some(Self::UpdateEdl),
            _ => None,
        }
    }
}

/// One checksummed entry in an [`AutosaveJournal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    /// Strictly monotonic sequence number (`0, 1, 2, ...`).
    pub seq: u64,
    /// Operation tag.
    pub op_kind: JournalOpKind,
    /// Bounded opaque operation payload (`<= MAX_JOURNAL_PAYLOAD_BYTES`).
    pub payload: Vec<u8>,
    /// Previous entry's `entry_sha256` (`[0u8; 32]` for `seq == 0`).
    pub prev_chain_sha256: [u8; 32],
    /// Domain-separated SHA-256 over `(seq, op_kind, payload, prev_chain_sha256)`.
    pub entry_sha256: [u8; 32],
    /// Castagnoli CRC32C over the serialized entry header + payload.
    pub frame_crc32c: u32,
}

/// Why [`AutosaveJournal::recover_from_bytes`] stopped reading a journal stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryStopReason {
    /// Reached exact end of buffer cleanly with zero corrupt tail.
    CleanEof,
    /// Crash-truncated partial frame at tail.
    TruncatedTail,
    /// CRC32C, SHA-256 chain, or op-tag corruption at `seq`.
    CorruptEntryAt { seq: u64 },
    /// Non-monotonic sequence number encountered at `actual`.
    SequenceErrorAt { expected: u64, actual: u64 },
}

/// Deterministic prefix recovery result produced by [`AutosaveJournal::recover_from_bytes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalRecovery {
    /// Contiguous valid prefix of entries `0..entries.len()`.
    pub entries: Vec<JournalEntry>,
    /// Chain tip SHA-256 after the last valid entry (`[0u8; 32]` if empty).
    pub head_sha256: [u8; 32],
    /// Byte offset where valid entries ended.
    pub bytes_consumed: usize,
    /// Reason recovery stopped.
    pub stop_reason: RecoveryStopReason,
}

fn compute_entry_sha256(
    seq: u64,
    op_kind: JournalOpKind,
    payload: &[u8],
    prev_chain_sha256: &[u8; 32],
    budget: &mut WorkBudget,
) -> Result<[u8; 32], BundleError> {
    let blocks = (payload.len() as u64 + 64).div_ceil(64).max(1);
    budget.charge(blocks)?;
    let mut h = Sha256Hasher::new();
    h.update(b"AUD10-JOURNAL-ENTRY-v1\0");
    h.update(&seq.to_le_bytes());
    h.update(&[op_kind as u8]);
    h.update(&(payload.len() as u32).to_le_bytes());
    h.update(payload);
    h.update(prev_chain_sha256);
    Ok(h.finalize())
}

fn compute_frame_crc32c(
    seq: u64,
    op_kind: JournalOpKind,
    payload: &[u8],
    prev_chain_sha256: &[u8; 32],
    entry_sha256: &[u8; 32],
    budget: &mut WorkBudget,
) -> Result<u32, BundleError> {
    let total = 77usize + payload.len();
    let work = (total as u64).div_ceil(64).max(1);
    budget.charge(work)?;
    let mut crc = 0xffff_ffff_u32;
    crc = crc32c_update(crc, &seq.to_le_bytes());
    crc = crc32c_update(crc, &[op_kind as u8]);
    crc = crc32c_update(crc, &(payload.len() as u32).to_le_bytes());
    crc = crc32c_update(crc, prev_chain_sha256);
    crc = crc32c_update(crc, entry_sha256);
    crc = crc32c_update(crc, payload);
    Ok(!crc)
}

/// In-memory checksummed incremental autosave and recovery journal (`<= 65,536` entries).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveJournal {
    entries: Vec<JournalEntry>,
    head_sha256: [u8; 32],
}

impl Default for AutosaveJournal {
    fn default() -> Self {
        Self::new()
    }
}

impl AutosaveJournal {
    /// Construct an empty journal with genesis chain hash `[0u8; 32]`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            head_sha256: [0u8; 32],
        }
    }

    /// Borrow all appended entries.
    #[must_use]
    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    /// Current chain head SHA-256 (`[0u8; 32]` when empty).
    #[must_use]
    pub fn head_sha256(&self) -> [u8; 32] {
        self.head_sha256
    }

    /// Append one checksummed entry under `budget` with strictly monotonic `seq`.
    pub fn append(
        &mut self,
        op_kind: JournalOpKind,
        payload: Vec<u8>,
        budget: &mut WorkBudget,
    ) -> Result<&JournalEntry, BundleError> {
        budget.charge(1)?;
        if self.entries.len() >= MAX_JOURNAL_ENTRIES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JOURNAL_ENTRIES",
                actual: (self.entries.len() + 1) as u64,
                max: MAX_JOURNAL_ENTRIES as u64,
            });
        }
        if payload.len() > MAX_JOURNAL_PAYLOAD_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JOURNAL_PAYLOAD_BYTES",
                actual: payload.len() as u64,
                max: MAX_JOURNAL_PAYLOAD_BYTES as u64,
            });
        }
        budget.charge_alloc((ENTRY_HEADER_BYTES + payload.len()) as u64)?;

        let seq = self.entries.len() as u64;
        let prev_chain_sha256 = self.head_sha256;
        let entry_sha256 =
            compute_entry_sha256(seq, op_kind, &payload, &prev_chain_sha256, budget)?;
        let frame_crc32c = compute_frame_crc32c(
            seq,
            op_kind,
            &payload,
            &prev_chain_sha256,
            &entry_sha256,
            budget,
        )?;

        self.head_sha256 = entry_sha256;
        self.entries.push(JournalEntry {
            seq,
            op_kind,
            payload,
            prev_chain_sha256,
            entry_sha256,
            frame_crc32c,
        });
        Ok(self.entries.last().expect("just pushed"))
    }

    /// Encode the entire journal to framed `AJR1` bytes under `budget`.
    pub fn encode_bytes(&self, budget: &mut WorkBudget) -> Result<Vec<u8>, BundleError> {
        budget.charge(1)?;
        if self.entries.len() > MAX_JOURNAL_ENTRIES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JOURNAL_ENTRIES",
                actual: self.entries.len() as u64,
                max: MAX_JOURNAL_ENTRIES as u64,
            });
        }
        let mut total = JOURNAL_HEADER_BYTES;
        let mut expected_prev = [0u8; 32];
        for (seq_idx, entry) in self.entries.iter().enumerate() {
            let expected_seq = seq_idx as u64;
            if entry.seq != expected_seq {
                return Err(BundleError::SequenceError {
                    expected: expected_seq,
                    actual: entry.seq,
                });
            }
            if entry.payload.len() > MAX_JOURNAL_PAYLOAD_BYTES {
                return Err(BundleError::LimitExceeded {
                    limit: "MAX_JOURNAL_PAYLOAD_BYTES",
                    actual: entry.payload.len() as u64,
                    max: MAX_JOURNAL_PAYLOAD_BYTES as u64,
                });
            }
            if entry.prev_chain_sha256 != expected_prev {
                return Err(BundleError::ChecksumMismatch { seq: entry.seq });
            }
            let expected_sha = compute_entry_sha256(
                entry.seq,
                entry.op_kind,
                &entry.payload,
                &entry.prev_chain_sha256,
                budget,
            )?;
            if expected_sha != entry.entry_sha256 {
                return Err(BundleError::ChecksumMismatch { seq: entry.seq });
            }
            let expected_crc = compute_frame_crc32c(
                entry.seq,
                entry.op_kind,
                &entry.payload,
                &entry.prev_chain_sha256,
                &entry.entry_sha256,
                budget,
            )?;
            if expected_crc != entry.frame_crc32c {
                return Err(BundleError::ChecksumMismatch { seq: entry.seq });
            }
            expected_prev = entry.entry_sha256;

            total = total
                .checked_add(ENTRY_HEADER_BYTES)
                .and_then(|v| v.checked_add(entry.payload.len()))
                .ok_or(BundleError::ArithmeticOverflow {
                    context: "journal encoded size",
                })?;
        }
        if total > MAX_JOURNAL_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JOURNAL_BYTES",
                actual: total as u64,
                max: MAX_JOURNAL_BYTES as u64,
            });
        }
        budget.charge_both((self.entries.len() as u64).max(1), total as u64)?;

        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&JOURNAL_MAGIC);
        out.extend_from_slice(&JOURNAL_VERSION.to_le_bytes());

        for e in &self.entries {
            out.extend_from_slice(&e.seq.to_le_bytes());
            out.push(e.op_kind as u8);
            out.extend_from_slice(&(e.payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&e.prev_chain_sha256);
            out.extend_from_slice(&e.entry_sha256);
            out.extend_from_slice(&e.frame_crc32c.to_le_bytes());
            out.extend_from_slice(&e.payload);
        }
        Ok(out)
    }

    /// Strictly decode and verify every entry in `bytes`; fails closed on any
    /// truncation, CRC32C mismatch, SHA-256 chain mismatch, or sequence gap.
    pub fn verify_bytes_strict(
        bytes: &[u8],
        budget: &mut WorkBudget,
    ) -> Result<Self, BundleError> {
        let rec = Self::recover_from_bytes(bytes, budget)?;
        match rec.stop_reason {
            RecoveryStopReason::CleanEof => Ok(Self {
                entries: rec.entries,
                head_sha256: rec.head_sha256,
            }),
            RecoveryStopReason::TruncatedTail => Err(BundleError::InvalidInput {
                field: "journal",
                reason: "truncated journal frame at tail".to_string(),
            }),
            RecoveryStopReason::CorruptEntryAt { seq } => {
                Err(BundleError::ChecksumMismatch { seq })
            }
            RecoveryStopReason::SequenceErrorAt { expected, actual } => {
                Err(BundleError::SequenceError { expected, actual })
            }
        }
    }

    /// Recover the longest contiguous valid entry prefix from `bytes` under `budget`.
    pub fn recover_from_bytes(
        bytes: &[u8],
        budget: &mut WorkBudget,
    ) -> Result<JournalRecovery, BundleError> {
        budget.charge(1)?;
        if bytes.len() > MAX_JOURNAL_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JOURNAL_BYTES",
                actual: bytes.len() as u64,
                max: MAX_JOURNAL_BYTES as u64,
            });
        }
        if bytes.len() < JOURNAL_HEADER_BYTES {
            return Err(BundleError::InvalidInput {
                field: "journal",
                reason: "journal smaller than 6-byte AJR1 header".to_string(),
            });
        }
        if bytes[..4] != JOURNAL_MAGIC {
            return Err(BundleError::InvalidInput {
                field: "journal",
                reason: "invalid AJR1 journal magic".to_string(),
            });
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != JOURNAL_VERSION {
            return Err(BundleError::InvalidInput {
                field: "journal",
                reason: format!("unsupported journal version {version}"),
            });
        }

        let mut offset = JOURNAL_HEADER_BYTES;
        let mut expected_seq = 0u64;
        let mut expected_prev = [0u8; 32];
        let mut entries: Vec<JournalEntry> = Vec::new();
        let mut stop_reason = RecoveryStopReason::CleanEof;

        while offset < bytes.len() {
            budget.charge(1)?;
            if entries.len() >= MAX_JOURNAL_ENTRIES {
                return Err(BundleError::LimitExceeded {
                    limit: "MAX_JOURNAL_ENTRIES",
                    actual: (entries.len() + 1) as u64,
                    max: MAX_JOURNAL_ENTRIES as u64,
                });
            }
            if offset + ENTRY_HEADER_BYTES > bytes.len() {
                stop_reason = RecoveryStopReason::TruncatedTail;
                break;
            }

            let hdr = &bytes[offset..offset + ENTRY_HEADER_BYTES];
            let seq = u64::from_le_bytes(hdr[0..8].try_into().expect("8 bytes"));
            if seq != expected_seq {
                stop_reason = RecoveryStopReason::SequenceErrorAt {
                    expected: expected_seq,
                    actual: seq,
                };
                break;
            }

            let Some(op_kind) = JournalOpKind::from_u8(hdr[8]) else {
                stop_reason = RecoveryStopReason::CorruptEntryAt { seq };
                break;
            };

            let payload_len = u32::from_le_bytes(hdr[9..13].try_into().expect("4 bytes")) as usize;
            if payload_len > MAX_JOURNAL_PAYLOAD_BYTES {
                stop_reason = RecoveryStopReason::CorruptEntryAt { seq };
                break;
            }
            let Some(frame_end) = offset
                .checked_add(ENTRY_HEADER_BYTES)
                .and_then(|v| v.checked_add(payload_len))
            else {
                stop_reason = RecoveryStopReason::TruncatedTail;
                break;
            };
            if frame_end > bytes.len() {
                stop_reason = RecoveryStopReason::TruncatedTail;
                break;
            }

            let mut prev_chain_sha256 = [0u8; 32];
            prev_chain_sha256.copy_from_slice(&hdr[13..45]);
            if prev_chain_sha256 != expected_prev {
                stop_reason = RecoveryStopReason::CorruptEntryAt { seq };
                break;
            }

            let mut entry_sha256 = [0u8; 32];
            entry_sha256.copy_from_slice(&hdr[45..77]);
            let frame_crc32c = u32::from_le_bytes(hdr[77..81].try_into().expect("4 bytes"));
            let payload_slice = &bytes[offset + ENTRY_HEADER_BYTES..frame_end];

            let actual_crc = compute_frame_crc32c(
                seq,
                op_kind,
                payload_slice,
                &prev_chain_sha256,
                &entry_sha256,
                budget,
            )?;
            if actual_crc != frame_crc32c {
                stop_reason = RecoveryStopReason::CorruptEntryAt { seq };
                break;
            }

            let actual_sha =
                compute_entry_sha256(seq, op_kind, payload_slice, &prev_chain_sha256, budget)?;
            if actual_sha != entry_sha256 {
                stop_reason = RecoveryStopReason::CorruptEntryAt { seq };
                break;
            }

            budget.charge_alloc((ENTRY_HEADER_BYTES + payload_len) as u64)?;
            entries.push(JournalEntry {
                seq,
                op_kind,
                payload: payload_slice.to_vec(),
                prev_chain_sha256,
                entry_sha256,
                frame_crc32c,
            });
            expected_prev = entry_sha256;
            expected_seq += 1;
            offset = frame_end;
        }

        Ok(JournalRecovery {
            entries,
            head_sha256: expected_prev,
            bytes_consumed: offset,
            stop_reason,
        })
    }

    /// Deterministically replay a slice of verified journal entries onto `base`.
    pub fn replay_manifest(
        base: &ProjectManifest,
        entries: &[JournalEntry],
        budget: &mut WorkBudget,
    ) -> Result<ProjectManifest, BundleError> {
        budget.charge(1)?;
        if entries.len() > MAX_JOURNAL_ENTRIES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_JOURNAL_ENTRIES",
                actual: entries.len() as u64,
                max: MAX_JOURNAL_ENTRIES as u64,
            });
        }
        let mut manifest = if entries
            .first()
            .is_some_and(|e| e.op_kind == JournalOpKind::CheckpointManifest)
        {
            ProjectManifest::new("checkpoint-pending", 48_000, EdlFrameRate::Fps30, 0)?
        } else {
            let assets_bytes: usize = base
                .assets
                .iter()
                .map(|a| {
                    std::mem::size_of::<AssetRef>()
                        + a.asset_id.len()
                        + a.rel_path.as_str().len()
                })
                .sum();
            let labels_bytes: usize = base
                .labels
                .iter()
                .map(|l| std::mem::size_of::<AudacityLabel>() + l.text.len())
                .sum();
            let edl_bytes: usize = base.edl.as_ref().map_or(0, |edl| {
                edl.title.len()
                    + edl
                        .events
                        .iter()
                        .map(|ev| {
                            std::mem::size_of::<EdlEvent>()
                                + ev.reel.len()
                                + ev.track.len()
                                + ev.clip_name.as_ref().map_or(0, String::len)
                                + ev.comment.as_ref().map_or(0, String::len)
                        })
                        .sum::<usize>()
            });
            let clone_bytes =
                base.schema_version.len() + base.project_name.len() + assets_bytes + labels_bytes + edl_bytes;
            let clone_work = (1
                + base.assets.len()
                + base.labels.len()
                + base.edl.as_ref().map_or(0, |e| e.events.len())) as u64;
            budget.charge_both(clone_work, clone_bytes as u64)?;
            base.clone()
        };
        let mut expected_prev = [0u8; 32];

        for (seq_idx, entry) in entries.iter().enumerate() {
            let expected_seq = seq_idx as u64;
            budget.charge(1)?;
            if entry.seq != expected_seq {
                return Err(BundleError::SequenceError {
                    expected: expected_seq,
                    actual: entry.seq,
                });
            }
            if entry.payload.len() > MAX_JOURNAL_PAYLOAD_BYTES {
                return Err(BundleError::LimitExceeded {
                    limit: "MAX_JOURNAL_PAYLOAD_BYTES",
                    actual: entry.payload.len() as u64,
                    max: MAX_JOURNAL_PAYLOAD_BYTES as u64,
                });
            }
            if entry.prev_chain_sha256 != expected_prev {
                return Err(BundleError::ChecksumMismatch { seq: entry.seq });
            }
            let expected_sha = compute_entry_sha256(
                entry.seq,
                entry.op_kind,
                &entry.payload,
                &entry.prev_chain_sha256,
                budget,
            )?;
            if expected_sha != entry.entry_sha256 {
                return Err(BundleError::ChecksumMismatch { seq: entry.seq });
            }
            let expected_crc = compute_frame_crc32c(
                entry.seq,
                entry.op_kind,
                &entry.payload,
                &entry.prev_chain_sha256,
                &entry.entry_sha256,
                budget,
            )?;
            if expected_crc != entry.frame_crc32c {
                return Err(BundleError::ChecksumMismatch { seq: entry.seq });
            }

            match entry.op_kind {
                JournalOpKind::CheckpointManifest => {
                    manifest = ProjectManifest::from_json_bytes(&entry.payload, budget)?;
                }
                JournalOpKind::AddAsset => {
                    let val = parse_json_budgeted(&entry.payload, budget)?;
                    let asset = AssetRef::from_json_value(&val, budget)?;
                    manifest.add_asset(asset, budget)?;
                }
                JournalOpKind::RemoveAsset => {
                    let id = std::str::from_utf8(&entry.payload).map_err(|_| {
                        BundleError::InvalidInput {
                            field: "asset_id",
                            reason: "RemoveAsset payload must be UTF-8".to_string(),
                        }
                    })?;
                    let _ = manifest.remove_asset(id, budget)?;
                }
                JournalOpKind::UpdateMetadata => {
                    let val = parse_json_budgeted(&entry.payload, budget)?;
                    let obj = val.as_object().ok_or(BundleError::InvalidInput {
                        field: "metadata",
                        reason: "UpdateMetadata payload must be a JSON object".to_string(),
                    })?;
                    if obj.is_empty() {
                        return Err(BundleError::InvalidInput {
                            field: "metadata",
                            reason: "UpdateMetadata payload must not be empty".to_string(),
                        });
                    }
                    for key in obj.keys() {
                        if !matches!(key.as_str(), "project_name" | "tracks_count") {
                            return Err(BundleError::InvalidInput {
                                field: "metadata",
                                reason: format!("unknown metadata key '{key}'"),
                            });
                        }
                    }
                    if let Some(name_val) = obj.get("project_name") {
                        let name = name_val.as_str().ok_or(BundleError::InvalidInput {
                            field: "project_name",
                            reason: "project_name must be a string".to_string(),
                        })?;
                        validate_project_name(name)?;
                        manifest.project_name = name.to_string();
                    }
                    if let Some(tracks_val) = obj.get("tracks_count") {
                        let tracks = tracks_val.as_u64().ok_or(BundleError::InvalidInput {
                            field: "tracks_count",
                            reason: "tracks_count must be an unsigned integer".to_string(),
                        })?;
                        let t = u32::try_from(tracks).map_err(|_| BundleError::LimitExceeded {
                            limit: "MAX_TRACKS",
                            actual: tracks,
                            max: u64::from(MAX_TRACKS),
                        })?;
                        if t > MAX_TRACKS {
                            return Err(BundleError::LimitExceeded {
                                limit: "MAX_TRACKS",
                                actual: u64::from(t),
                                max: u64::from(MAX_TRACKS),
                            });
                        }
                        manifest.tracks_count = t;
                    }
                }
                JournalOpKind::AddLabel => {
                    let txt = std::str::from_utf8(&entry.payload).map_err(|_| {
                        BundleError::InvalidInput {
                            field: "labels",
                            reason: "AddLabel payload must be UTF-8".to_string(),
                        }
                    })?;
                    let parsed = parse_audacity_labels(txt, budget)?;
                    if manifest.labels.len() + parsed.len() > crate::error::MAX_LABELS {
                        return Err(BundleError::LimitExceeded {
                            limit: "MAX_LABELS",
                            actual: (manifest.labels.len() + parsed.len()) as u64,
                            max: crate::error::MAX_LABELS as u64,
                        });
                    }
                    if let (Some(prev), Some(first)) = (manifest.labels.last(), parsed.first()) {
                        if first.start_sec < prev.start_sec {
                            return Err(BundleError::MalformedExchange {
                                line: 1,
                                reason: "appended label precedes existing label start_sec",
                            });
                        }
                    }
                    manifest.labels.extend(parsed);
                }
                JournalOpKind::UpdateEdl => {
                    let txt = std::str::from_utf8(&entry.payload).map_err(|_| {
                        BundleError::InvalidInput {
                            field: "edl",
                            reason: "UpdateEdl payload must be UTF-8".to_string(),
                        }
                    })?;
                    let edl = parse_cmx3600_edl(txt, manifest.frame_rate, budget)?;
                    manifest.edl = Some(edl);
                }
            }

            expected_prev = entry.entry_sha256;
        }

        Ok(manifest)
    }
}
