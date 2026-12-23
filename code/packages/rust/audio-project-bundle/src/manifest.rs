//! Deterministic canonical JSON project manifest and SHA-256 content-addressed
//! clip references (`AUD10`).
//!
//! All manifest construction, parsing, and serialization runs in memory under
//! [`WorkBudget`], enforcing `MAX_MANIFEST_BYTES = 16 MiB`, `MAX_ASSETS = 16,384`,
//! `MAX_JSON_DEPTH = 32`, strict `CWE-22` relative path containment, explicit
//! rejection of symlink/junction metadata, and lexicographic canonical key/asset
//! ordering.

use std::collections::{BTreeMap, BTreeSet};

use crate::budget::WorkBudget;
use crate::checksum::{
    decode_hex_digest, encode_hex_lower, sha256_bytes_budgeted, Sha256Hasher,
};
use crate::error::{
    validate_asset_id, validate_project_name, validate_sample_rate, BundleError, MAX_ASSETS,
    MAX_ASSET_BYTES, MAX_LABELS, MAX_MANIFEST_BYTES, MAX_TRACKS, SCHEMA_VERSION,
};
use crate::interchange::{
    format_audacity_labels, format_cmx3600_edl, parse_audacity_labels, parse_cmx3600_edl,
    AudacityLabel, EdlDocument, EdlFrameRate,
};
use crate::json::{parse_json_budgeted, write_escaped_str, JsonNumber, JsonValue};
use crate::path::{validate_non_symlink_metadata, validate_relative_path, CanonicalRelPath};

/// Allowed regular asset types inside a project bundle (symlinks/junctions forbidden).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssetKind {
    /// Uncompressed or container audio clip asset.
    AudioPcm,
    /// MIDI performance or sequence file.
    Midi,
    /// Automation envelope / lane data.
    Automation,
    /// Audacity label track text asset.
    LabelTrack,
    /// CMX 3600 EDL asset.
    Edl,
    /// Auxiliary project metadata blob.
    Metadata,
}

impl AssetKind {
    /// Parse a validated asset kind string, rejecting symlink/junction/device markers.
    pub fn parse(s: &str) -> Result<Self, BundleError> {
        validate_non_symlink_metadata(s, None, false)?;
        match s {
            "audio_pcm" => Ok(Self::AudioPcm),
            "midi" => Ok(Self::Midi),
            "automation" => Ok(Self::Automation),
            "label_track" => Ok(Self::LabelTrack),
            "edl" => Ok(Self::Edl),
            "metadata" => Ok(Self::Metadata),
            _ => Err(BundleError::InvalidInput {
                field: "kind",
                reason: format!("unsupported asset kind '{s}'"),
            }),
        }
    }

    /// Canonical string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AudioPcm => "audio_pcm",
            Self::Midi => "midi",
            Self::Automation => "automation",
            Self::LabelTrack => "label_track",
            Self::Edl => "edl",
            Self::Metadata => "metadata",
        }
    }
}

/// Content-addressed clip/asset reference binding `asset_id`, `byte_len`,
/// `rel_path`, and `content_sha256`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetRef {
    /// Canonical asset identifier (`1..=128` ASCII `[A-Za-z0-9_.-]`).
    pub asset_id: String,
    /// Regular asset kind.
    pub kind: AssetKind,
    /// Validated canonical relative path (`CWE-22` contained).
    pub rel_path: CanonicalRelPath,
    /// Exact byte length of referenced content (`0..=MAX_ASSET_BYTES`).
    pub byte_len: u64,
    /// FIPS 180-4 SHA-256 of the raw asset payload bytes.
    pub content_sha256: [u8; 32],
    /// Domain-separated SHA-256 binding `(asset_id, rel_path, byte_len, content_sha256)`.
    pub binding_sha256: [u8; 32],
}

/// Compute the canonical domain-separated binding digest for an asset reference:
/// `SHA-256("AUD10-ASSET-BIND-v1\0" || u32_be(id_len) || asset_id || u32_be(path_len) || rel_path || u64_be(byte_len) || content_sha256)`.
pub fn compute_asset_binding_sha256(
    asset_id: &str,
    rel_path: &CanonicalRelPath,
    byte_len: u64,
    content_sha256: &[u8; 32],
) -> Result<[u8; 32], BundleError> {
    validate_asset_id(asset_id)?;
    if byte_len > MAX_ASSET_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_ASSET_BYTES",
            actual: byte_len,
            max: MAX_ASSET_BYTES,
        });
    }
    let mut h = Sha256Hasher::new();
    h.update(b"AUD10-ASSET-BIND-v1\0");
    h.update(&(asset_id.len() as u32).to_be_bytes());
    h.update(asset_id.as_bytes());
    h.update(&(rel_path.as_str().len() as u32).to_be_bytes());
    h.update(rel_path.as_str().as_bytes());
    h.update(&byte_len.to_be_bytes());
    h.update(content_sha256);
    Ok(h.finalize())
}

impl AssetRef {
    /// Construct and validate an [`AssetRef`] from an explicit content digest.
    pub fn new(
        asset_id: impl Into<String>,
        kind: AssetKind,
        rel_path_raw: &str,
        byte_len: u64,
        content_sha256: [u8; 32],
        budget: &mut WorkBudget,
    ) -> Result<Self, BundleError> {
        budget.charge(1)?;
        let asset_id = asset_id.into();
        validate_asset_id(&asset_id)?;
        let rel_path = validate_relative_path(rel_path_raw, budget)?;
        let binding_sha256 =
            compute_asset_binding_sha256(&asset_id, &rel_path, byte_len, &content_sha256)?;
        budget.charge_alloc(asset_id.len() as u64)?;
        Ok(Self {
            asset_id,
            kind,
            rel_path,
            byte_len,
            content_sha256,
            binding_sha256,
        })
    }

    /// Construct a content-addressed [`AssetRef`] directly by hashing `data` under `budget`.
    pub fn from_bytes(
        asset_id: impl Into<String>,
        kind: AssetKind,
        rel_path_raw: &str,
        data: &[u8],
        budget: &mut WorkBudget,
    ) -> Result<Self, BundleError> {
        let byte_len = data.len() as u64;
        if byte_len > MAX_ASSET_BYTES {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_ASSET_BYTES",
                actual: byte_len,
                max: MAX_ASSET_BYTES,
            });
        }
        let content_sha256 = sha256_bytes_budgeted(data, budget)?;
        Self::new(
            asset_id,
            kind,
            rel_path_raw,
            byte_len,
            content_sha256,
            budget,
        )
    }

    /// Convert this [`AssetRef`] into a canonical [`JsonValue`] object.
    pub fn to_json_value(&self) -> JsonValue {
        let mut obj = BTreeMap::new();
        obj.insert(
            "asset_id".to_string(),
            JsonValue::String(self.asset_id.clone()),
        );
        obj.insert(
            "binding_sha256".to_string(),
            JsonValue::String(encode_hex_lower(&self.binding_sha256)),
        );
        obj.insert(
            "byte_len".to_string(),
            if self.byte_len <= i64::MAX as u64 {
                JsonValue::Number(JsonNumber::Int(self.byte_len as i64))
            } else {
                JsonValue::Number(JsonNumber::UInt(self.byte_len))
            },
        );
        obj.insert(
            "content_sha256".to_string(),
            JsonValue::String(encode_hex_lower(&self.content_sha256)),
        );
        obj.insert(
            "kind".to_string(),
            JsonValue::String(self.kind.as_str().to_string()),
        );
        obj.insert(
            "rel_path".to_string(),
            JsonValue::String(self.rel_path.as_str().to_string()),
        );
        JsonValue::Object(obj)
    }

    /// Re-verify `asset_id`, `byte_len`, and `binding_sha256` integrity.
    pub fn validate_integrity(&self) -> Result<(), BundleError> {
        let expected = compute_asset_binding_sha256(
            &self.asset_id,
            &self.rel_path,
            self.byte_len,
            &self.content_sha256,
        )?;
        if expected != self.binding_sha256 {
            return Err(BundleError::ChecksumMismatch { seq: 0 });
        }
        Ok(())
    }

    pub(crate) fn from_json_value(
        val: &JsonValue,
        budget: &mut WorkBudget,
    ) -> Result<Self, BundleError> {
        let obj = val.as_object().ok_or(BundleError::InvalidInput {
            field: "asset",
            reason: "asset entry must be a JSON object".to_string(),
        })?;

        if obj.contains_key("is_symlink") || obj.contains_key("symlink_target") {
            return Err(BundleError::PathViolation {
                reason: "symlink/junction metadata is forbidden in project bundle",
            });
        }
        let kind_raw = obj.get("kind").and_then(JsonValue::as_str).unwrap_or("");
        validate_non_symlink_metadata(kind_raw, None, false)?;

        for key in obj.keys() {
            if !matches!(
                key.as_str(),
                "asset_id"
                    | "binding_sha256"
                    | "byte_len"
                    | "content_sha256"
                    | "kind"
                    | "rel_path"
            ) {
                return Err(BundleError::InvalidInput {
                    field: "asset",
                    reason: format!("unknown asset field '{key}'"),
                });
            }
        }

        let asset_id = obj
            .get("asset_id")
            .and_then(JsonValue::as_str)
            .ok_or(BundleError::InvalidInput {
                field: "asset_id",
                reason: "missing string field".to_string(),
            })?;
        let kind = AssetKind::parse(kind_raw)?;
        let rel_path = obj
            .get("rel_path")
            .and_then(JsonValue::as_str)
            .ok_or(BundleError::InvalidInput {
                field: "rel_path",
                reason: "missing string field".to_string(),
            })?;
        let byte_len = obj
            .get("byte_len")
            .and_then(JsonValue::as_u64)
            .ok_or(BundleError::InvalidInput {
                field: "byte_len",
                reason: "missing unsigned integer field".to_string(),
            })?;
        let content_hex = obj
            .get("content_sha256")
            .and_then(JsonValue::as_str)
            .ok_or(BundleError::InvalidInput {
                field: "content_sha256",
                reason: "missing 64-hex string field".to_string(),
            })?;
        let content_sha256 = decode_hex_digest(content_hex)?;
        let binding_hex = obj
            .get("binding_sha256")
            .and_then(JsonValue::as_str)
            .ok_or(BundleError::InvalidInput {
                field: "binding_sha256",
                reason: "missing 64-hex binding_sha256 field".to_string(),
            })?;
        let claimed_binding = decode_hex_digest(binding_hex)?;

        let asset = Self::new(asset_id, kind, rel_path, byte_len, content_sha256, budget)?;
        if claimed_binding != asset.binding_sha256 {
            return Err(BundleError::ChecksumMismatch { seq: 0 });
        }

        Ok(asset)
    }
}

/// Verify in-memory clip `data` against an [`AssetRef`]'s `byte_len`,
/// `content_sha256`, and `binding_sha256` under `budget`.
pub fn verify_asset_bytes(
    asset: &AssetRef,
    data: &[u8],
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    budget.charge(1)?;
    if data.len() as u64 != asset.byte_len {
        return Err(BundleError::ChecksumMismatch { seq: 0 });
    }
    let expected_binding = compute_asset_binding_sha256(
        &asset.asset_id,
        &asset.rel_path,
        asset.byte_len,
        &asset.content_sha256,
    )?;
    if expected_binding != asset.binding_sha256 {
        return Err(BundleError::ChecksumMismatch { seq: 0 });
    }
    let actual_digest = sha256_bytes_budgeted(data, budget)?;
    if actual_digest != asset.content_sha256 {
        return Err(BundleError::ChecksumMismatch { seq: 0 });
    }
    Ok(())
}

/// Canonical audio project bundle manifest (`aud10-project-bundle-v1`).
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectManifest {
    /// Schema identifier (`"aud10-project-bundle-v1"`).
    pub schema_version: String,
    /// Project display/bundle name (`1..=256` chars, no control characters).
    pub project_name: String,
    /// Project sample rate in `[8000, 384000]` Hz.
    pub sample_rate_hz: u32,
    /// Project timeline frame rate for SMPTE/EDL interchange.
    pub frame_rate: EdlFrameRate,
    /// Declared track count (`0..=MAX_TRACKS`).
    pub tracks_count: u32,
    /// Content-addressed assets sorted canonically by `asset_id` (`<= MAX_ASSETS`).
    pub assets: Vec<AssetRef>,
    /// Optional embedded Audacity labels (`<= MAX_LABELS`).
    pub labels: Vec<AudacityLabel>,
    /// Optional embedded CMX 3600 EDL document.
    pub edl: Option<EdlDocument>,
}

impl ProjectManifest {
    /// Create a validated empty [`ProjectManifest`].
    pub fn new(
        project_name: impl Into<String>,
        sample_rate_hz: u32,
        frame_rate: EdlFrameRate,
        tracks_count: u32,
    ) -> Result<Self, BundleError> {
        let project_name = project_name.into();
        validate_project_name(&project_name)?;
        validate_sample_rate(sample_rate_hz)?;
        if tracks_count > MAX_TRACKS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_TRACKS",
                actual: u64::from(tracks_count),
                max: u64::from(MAX_TRACKS),
            });
        }
        Ok(Self {
            schema_version: SCHEMA_VERSION.to_string(),
            project_name,
            sample_rate_hz,
            frame_rate,
            tracks_count,
            assets: Vec::new(),
            labels: Vec::new(),
            edl: None,
        })
    }

    /// Add a content-addressed [`AssetRef`], keeping `assets` sorted by `asset_id`
    /// and rejecting duplicate `asset_id` or `rel_path`.
    pub fn add_asset(
        &mut self,
        asset: AssetRef,
        budget: &mut WorkBudget,
    ) -> Result<(), BundleError> {
        budget.charge(1)?;
        asset.validate_integrity()?;
        if self.assets.len() >= MAX_ASSETS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_ASSETS",
                actual: (self.assets.len() + 1) as u64,
                max: MAX_ASSETS as u64,
            });
        }
        let alloc_cost = (std::mem::size_of::<AssetRef>()
            + asset.asset_id.len()
            + asset.rel_path.as_str().len()) as u64;
        budget.charge_both((self.assets.len() as u64).max(1), alloc_cost)?;
        for existing in &self.assets {
            if existing.asset_id == asset.asset_id {
                return Err(BundleError::DuplicateKey {
                    key: asset.asset_id,
                });
            }
            if existing.rel_path == asset.rel_path {
                return Err(BundleError::DuplicateKey {
                    key: asset.rel_path.as_str().to_string(),
                });
            }
        }
        let pos = self
            .assets
            .binary_search_by(|a| a.asset_id.cmp(&asset.asset_id))
            .unwrap_or_else(|p| p);
        self.assets.insert(pos, asset);
        Ok(())
    }

    /// Remove an asset by `asset_id`.
    pub fn remove_asset(
        &mut self,
        asset_id: &str,
        budget: &mut WorkBudget,
    ) -> Result<AssetRef, BundleError> {
        budget.charge(1)?;
        let idx = self
            .assets
            .binary_search_by(|a| a.asset_id.as_str().cmp(asset_id))
            .map_err(|_| BundleError::InvalidInput {
                field: "asset_id",
                reason: format!("asset '{asset_id}' not found"),
            })?;
        let shift_work = (self.assets.len() - idx).max(1) as u64;
        budget.charge(shift_work)?;
        Ok(self.assets.remove(idx))
    }

    /// Look up an asset by `asset_id` in `O(log N)`.
    #[must_use]
    pub fn get_asset(&self, asset_id: &str) -> Option<&AssetRef> {
        self.assets
            .binary_search_by(|a| a.asset_id.as_str().cmp(asset_id))
            .ok()
            .map(|idx| &self.assets[idx])
    }

    /// Serialize into canonical compact deterministic JSON bytes under `budget`.
    pub fn to_canonical_json_bytes(&self, budget: &mut WorkBudget) -> Result<Vec<u8>, BundleError> {
        budget.charge(1)?;
        if self.schema_version != SCHEMA_VERSION {
            return Err(BundleError::InvalidInput {
                field: "schema_version",
                reason: format!("expected '{SCHEMA_VERSION}'"),
            });
        }
        validate_project_name(&self.project_name)?;
        validate_sample_rate(self.sample_rate_hz)?;
        if self.tracks_count > MAX_TRACKS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_TRACKS",
                actual: u64::from(self.tracks_count),
                max: u64::from(MAX_TRACKS),
            });
        }
        if self.assets.len() > MAX_ASSETS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_ASSETS",
                actual: self.assets.len() as u64,
                max: MAX_ASSETS as u64,
            });
        }
        if self.labels.len() > MAX_LABELS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_LABELS",
                actual: self.labels.len() as u64,
                max: MAX_LABELS as u64,
            });
        }

        let refs_alloc = (self.assets.len() * std::mem::size_of::<&AssetRef>()) as u64;
        let sort_work = (self.assets.len().max(1) * 2) as u64;
        budget.charge_both(sort_work, refs_alloc)?;

        let mut sorted_refs: Vec<&AssetRef> = self.assets.iter().collect();
        sorted_refs.sort_by(|a, b| a.asset_id.cmp(&b.asset_id));

        let mut seen_ids = BTreeSet::new();
        let mut seen_paths = BTreeSet::new();
        for a in &sorted_refs {
            budget.charge(1)?;
            a.validate_integrity()?;
            if !seen_ids.insert(a.asset_id.as_str()) {
                return Err(BundleError::DuplicateKey {
                    key: a.asset_id.clone(),
                });
            }
            if !seen_paths.insert(a.rel_path.as_str()) {
                return Err(BundleError::DuplicateKey {
                    key: a.rel_path.as_str().to_string(),
                });
            }
        }

        let edl_str = match &self.edl {
            Some(edl) => Some(format_cmx3600_edl(edl, budget)?),
            None => None,
        };
        let labels_str = if !self.labels.is_empty() {
            Some(format_audacity_labels(&self.labels, budget)?)
        } else {
            None
        };

        let mut out = String::new();
        append_json_chunk(&mut out, "{\"assets\":[", budget)?;
        for (idx, a) in sorted_refs.iter().enumerate() {
            budget.charge(1)?;
            if idx > 0 {
                append_json_chunk(&mut out, ",", budget)?;
            }
            append_json_chunk(&mut out, "{\"asset_id\":", budget)?;
            write_escaped_str(&mut out, &a.asset_id, budget)?;
            append_json_chunk(&mut out, ",\"binding_sha256\":\"", budget)?;
            append_json_chunk(&mut out, &encode_hex_lower(&a.binding_sha256), budget)?;
            append_json_chunk(&mut out, "\",\"byte_len\":", budget)?;
            append_json_chunk(&mut out, &a.byte_len.to_string(), budget)?;
            append_json_chunk(&mut out, ",\"content_sha256\":\"", budget)?;
            append_json_chunk(&mut out, &encode_hex_lower(&a.content_sha256), budget)?;
            append_json_chunk(&mut out, "\",\"kind\":\"", budget)?;
            append_json_chunk(&mut out, a.kind.as_str(), budget)?;
            append_json_chunk(&mut out, "\",\"rel_path\":", budget)?;
            write_escaped_str(&mut out, a.rel_path.as_str(), budget)?;
            append_json_chunk(&mut out, "}", budget)?;
        }
        append_json_chunk(&mut out, "]", budget)?;

        if let Some(edl) = &edl_str {
            append_json_chunk(&mut out, ",\"edl\":", budget)?;
            write_escaped_str(&mut out, edl, budget)?;
        }
        append_json_chunk(&mut out, ",\"frame_rate\":\"", budget)?;
        append_json_chunk(&mut out, self.frame_rate.as_str(), budget)?;
        append_json_chunk(&mut out, "\"", budget)?;
        if let Some(lbl) = &labels_str {
            append_json_chunk(&mut out, ",\"labels\":", budget)?;
            write_escaped_str(&mut out, lbl, budget)?;
        }
        append_json_chunk(&mut out, ",\"project_name\":", budget)?;
        write_escaped_str(&mut out, &self.project_name, budget)?;
        append_json_chunk(&mut out, ",\"sample_rate_hz\":", budget)?;
        append_json_chunk(&mut out, &self.sample_rate_hz.to_string(), budget)?;
        append_json_chunk(&mut out, ",\"schema_version\":", budget)?;
        write_escaped_str(&mut out, &self.schema_version, budget)?;
        append_json_chunk(&mut out, ",\"tracks_count\":", budget)?;
        append_json_chunk(&mut out, &self.tracks_count.to_string(), budget)?;
        append_json_chunk(&mut out, "}", budget)?;

        Ok(out.into_bytes())
    }

    /// Compute the FIPS 180-4 SHA-256 digest of [`Self::to_canonical_json_bytes`].
    pub fn manifest_sha256(&self, budget: &mut WorkBudget) -> Result<[u8; 32], BundleError> {
        let bytes = self.to_canonical_json_bytes(budget)?;
        sha256_bytes_budgeted(&bytes, budget)
    }

    /// Parse and strictly validate a [`ProjectManifest`] from JSON bytes under `budget`.
    pub fn from_json_bytes(bytes: &[u8], budget: &mut WorkBudget) -> Result<Self, BundleError> {
        let val = parse_json_budgeted(bytes, budget)?;
        let obj = val.as_object().ok_or(BundleError::InvalidInput {
            field: "manifest",
            reason: "root JSON value must be an object".to_string(),
        })?;

        if obj.contains_key("is_symlink") || obj.contains_key("symlink_target") {
            return Err(BundleError::PathViolation {
                reason: "symlink/junction metadata is forbidden in project manifest",
            });
        }

        for key in obj.keys() {
            if !matches!(
                key.as_str(),
                "schema_version"
                    | "project_name"
                    | "sample_rate_hz"
                    | "frame_rate"
                    | "tracks_count"
                    | "assets"
                    | "labels"
                    | "edl"
            ) {
                return Err(BundleError::InvalidInput {
                    field: "manifest",
                    reason: format!("unknown manifest key '{key}'"),
                });
            }
        }

        let schema_version = obj
            .get("schema_version")
            .and_then(JsonValue::as_str)
            .ok_or(BundleError::InvalidInput {
                field: "schema_version",
                reason: "missing string field".to_string(),
            })?;
        if schema_version != SCHEMA_VERSION {
            return Err(BundleError::InvalidInput {
                field: "schema_version",
                reason: format!("expected '{SCHEMA_VERSION}', got '{schema_version}'"),
            });
        }

        let project_name = obj
            .get("project_name")
            .and_then(JsonValue::as_str)
            .ok_or(BundleError::InvalidInput {
                field: "project_name",
                reason: "missing string field".to_string(),
            })?;

        let sr_u64 = obj
            .get("sample_rate_hz")
            .and_then(JsonValue::as_u64)
            .ok_or(BundleError::InvalidInput {
                field: "sample_rate_hz",
                reason: "missing integer field".to_string(),
            })?;
        let sample_rate_hz = u32::try_from(sr_u64).map_err(|_| BundleError::InvalidInput {
            field: "sample_rate_hz",
            reason: "sample_rate_hz out of u32 bounds".to_string(),
        })?;

        let frame_rate_str = match obj.get("frame_rate") {
            None => "30",
            Some(v) => v.as_str().ok_or(BundleError::InvalidInput {
                field: "frame_rate",
                reason: "frame_rate must be a string".to_string(),
            })?,
        };
        let frame_rate = EdlFrameRate::parse_label(frame_rate_str)?;

        let tracks_u64 = obj
            .get("tracks_count")
            .and_then(JsonValue::as_u64)
            .ok_or(BundleError::InvalidInput {
                field: "tracks_count",
                reason: "missing integer field".to_string(),
            })?;
        let tracks_count = u32::try_from(tracks_u64).map_err(|_| BundleError::LimitExceeded {
            limit: "MAX_TRACKS",
            actual: tracks_u64,
            max: u64::from(MAX_TRACKS),
        })?;

        let mut manifest = Self::new(project_name, sample_rate_hz, frame_rate, tracks_count)?;

        let assets_arr = obj
            .get("assets")
            .and_then(JsonValue::as_array)
            .ok_or(BundleError::InvalidInput {
                field: "assets",
                reason: "missing array field".to_string(),
            })?;
        if assets_arr.len() > MAX_ASSETS {
            return Err(BundleError::LimitExceeded {
                limit: "MAX_ASSETS",
                actual: assets_arr.len() as u64,
                max: MAX_ASSETS as u64,
            });
        }
        budget.charge_alloc((assets_arr.len() * std::mem::size_of::<AssetRef>()) as u64)?;

        let mut seen_ids = BTreeSet::new();
        let mut seen_paths = BTreeSet::new();
        for item in assets_arr {
            let asset = AssetRef::from_json_value(item, budget)?;
            if !seen_ids.insert(asset.asset_id.clone()) {
                return Err(BundleError::DuplicateKey {
                    key: asset.asset_id,
                });
            }
            if !seen_paths.insert(asset.rel_path.as_str().to_string()) {
                return Err(BundleError::DuplicateKey {
                    key: asset.rel_path.as_str().to_string(),
                });
            }
            manifest.assets.push(asset);
        }
        manifest.assets.sort_by(|a, b| a.asset_id.cmp(&b.asset_id));

        if let Some(labels_val) = obj.get("labels") {
            let labels_txt = labels_val.as_str().ok_or(BundleError::InvalidInput {
                field: "labels",
                reason: "labels must be an Audacity label track string".to_string(),
            })?;
            manifest.labels = parse_audacity_labels(labels_txt, budget)?;
        }

        if let Some(edl_val) = obj.get("edl") {
            let edl_txt = edl_val.as_str().ok_or(BundleError::InvalidInput {
                field: "edl",
                reason: "edl must be a CMX 3600 EDL string".to_string(),
            })?;
            manifest.edl = Some(parse_cmx3600_edl(edl_txt, frame_rate, budget)?);
        }

        Ok(manifest)
    }
}

fn append_json_chunk(
    out: &mut String,
    chunk: &str,
    budget: &mut WorkBudget,
) -> Result<(), BundleError> {
    let next_len = out.len().checked_add(chunk.len()).ok_or(BundleError::ArithmeticOverflow {
        context: "manifest JSON byte size",
    })?;
    if next_len > MAX_MANIFEST_BYTES {
        return Err(BundleError::LimitExceeded {
            limit: "MAX_MANIFEST_BYTES",
            actual: next_len as u64,
            max: MAX_MANIFEST_BYTES as u64,
        });
    }
    budget.charge_alloc(chunk.len() as u64)?;
    out.push_str(chunk);
    Ok(())
}
