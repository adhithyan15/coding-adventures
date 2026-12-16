//! VLT-PM03 pure password-manager domain model.
//!
//! This crate owns product identifiers, validated item documents, mergeable
//! metadata, no-loss conflict decisions, and default redacted host views. It
//! deliberately owns no clock, entropy, storage, transport, or cryptography.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use coding_adventures_vault_records::{
    AnyRecord, VaultRecordKind, API_KEY_V1, CARD_V1, DATABASE_CREDENTIAL_V1, LOGIN_V1,
    SECURE_NOTE_V1, TOTP_SEED_V1,
};
use coding_adventures_zeroize::Zeroize;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum bytes in a content-type identifier.
pub const MAX_CONTENT_TYPE_LEN: usize = 128;
/// Maximum present collection memberships per item.
pub const MAX_COLLECTIONS: usize = 64;
/// Maximum present tags per item.
pub const MAX_TAGS: usize = 64;
/// Maximum UTF-8 bytes in one tag.
pub const MAX_TAG_LEN: usize = 128;
/// Maximum present attachment memberships per item.
pub const MAX_ATTACHMENTS: usize = 64;
/// Maximum direct causal parents on one candidate.
pub const MAX_CAUSAL_PARENTS: usize = 16;
/// Maximum distinct values retained by one observed-remove set.
pub const MAX_OBSERVED_VALUES: usize = 256;
/// Maximum add-operation IDs retained by one observed-remove set.
pub const MAX_OBSERVED_ADD_OPERATIONS: usize = 1024;
/// Maximum removal tombstones retained by one observed-remove set.
pub const MAX_OBSERVED_TOMBSTONES: usize = 1024;

/// Closed, payload-free domain failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DomainError {
    /// An identifier was not canonical or had the wrong width.
    InvalidIdentifier,
    /// A content type was empty, oversized, or used forbidden bytes.
    InvalidContentType,
    /// An update, deletion, or resolution timestamp was inconsistent.
    InvalidTimestamp,
    /// A tag was empty, oversized, or contained a control character.
    InvalidTag,
    /// A bounded collection exceeded its V1 limit.
    BoundExceeded,
    /// Observed-set state reused an operation ID or referenced an unknown add.
    InvalidObservedSet,
    /// An item's declared schema did not match its VLT02 record.
    SchemaMismatch,
    /// Candidate item identities or immutable schemas disagreed.
    IdentityMismatch,
    /// Candidate relation or conflict resolution data was inconsistent.
    InvalidConflict,
    /// Attachment membership and attachment manifest references disagreed.
    ///
    /// VLT-PM47 §4.7. The two are one fact stored in two places, so every
    /// state in which they differ is a state with no meaning: a retained
    /// `AttachmentId` with no manifest is an attachment whose bytes cannot be
    /// found, and a manifest reference with no retained id is a pointer to
    /// bytes nothing claims. Merging two documents that name different
    /// manifests for one immutable attachment id is the same fault.
    AttachmentManifestMismatch,
}

impl core::fmt::Display for DomainError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let message = match self {
            Self::InvalidIdentifier => "vault-pm-domain: invalid identifier",
            Self::InvalidContentType => "vault-pm-domain: invalid content type",
            Self::InvalidTimestamp => "vault-pm-domain: invalid timestamp",
            Self::InvalidTag => "vault-pm-domain: invalid tag",
            Self::BoundExceeded => "vault-pm-domain: bound exceeded",
            Self::InvalidObservedSet => "vault-pm-domain: invalid observed set",
            Self::SchemaMismatch => "vault-pm-domain: record schema mismatch",
            Self::IdentityMismatch => "vault-pm-domain: immutable identity mismatch",
            Self::InvalidConflict => "vault-pm-domain: invalid conflict operation",
            Self::AttachmentManifestMismatch => {
                "vault-pm-domain: attachment manifest reference mismatch"
            }
        };
        f.write_str(message)
    }
}

impl std::error::Error for DomainError {}

const BASE32: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn encode_base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let mut buffer = 0u16;
    let mut bits = 0usize;
    for &byte in bytes {
        buffer = ((buffer & ((1u16 << bits) - 1)) << 8) | u16::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn decode_base32<const N: usize>(encoded: &str) -> Result<[u8; N], DomainError> {
    if encoded.len() != (N * 8).div_ceil(5) || !encoded.is_ascii() {
        return Err(DomainError::InvalidIdentifier);
    }
    let mut out = [0u8; N];
    let mut written = 0usize;
    let mut buffer = 0u16;
    let mut bits = 0usize;
    for byte in encoded.bytes() {
        let value = BASE32
            .iter()
            .position(|candidate| *candidate == byte)
            .ok_or(DomainError::InvalidIdentifier)? as u16;
        buffer = ((buffer & ((1u16 << bits) - 1)) << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out[written] = (buffer >> bits) as u8;
            written += 1;
        }
    }
    let residual_mask = (1u16 << bits) - 1;
    if written != N || buffer & residual_mask != 0 {
        return Err(DomainError::InvalidIdentifier);
    }
    Ok(out)
}

macro_rules! product_id {
    ($name:ident, $size:expr, $docs:literal) => {
        #[doc = $docs]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name([u8; $size]);

        impl $name {
            /// Construct an ID from its exact bytes.
            pub const fn new(bytes: [u8; $size]) -> Self {
                Self(bytes)
            }

            /// Borrow the exact bytes.
            pub const fn as_bytes(&self) -> &[u8; $size] {
                &self.0
            }

            /// Return the canonical user-boundary representation.
            pub fn to_user_string(self) -> String {
                encode_base32(&self.0)
            }

            /// Parse a strict canonical user-boundary representation.
            pub fn from_user_string(encoded: &str) -> Result<Self, DomainError> {
                decode_base32(encoded).map(Self)
            }
        }

        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                write!(f, concat!(stringify!($name), "(<redacted>)"))
            }
        }

        impl core::fmt::Display for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(concat!("<redacted ", stringify!($name), ">"))
            }
        }
    };
}

product_id!(ItemId, 16, "Random 128-bit stable item identifier.");
product_id!(CollectionId, 16, "Random 128-bit collection identifier.");
product_id!(
    AttachmentId,
    16,
    "Random 128-bit immutable attachment identifier."
);
product_id!(
    AttachmentManifestId,
    32,
    "Opaque 256-bit identifier of one attachment's manifest object.\n\nVLT-PM47 §4.3. This is the manifest object's repository `ObjectId` — the\nSHA-256 of its sealed frame — carried at domain level so an item document\ncan say *where* each of its attachments is without the domain package\ndepending on the repository format."
);
product_id!(ConflictId, 16, "Random 128-bit stable conflict identifier.");
product_id!(RevisionId, 32, "Opaque 256-bit item revision identifier.");
product_id!(
    OperationId,
    32,
    "Globally unique 256-bit metadata operation identifier."
);

/// Validated VLT02 content-type identifier.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentType(String);

impl ContentType {
    /// Validate and construct a content type.
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > MAX_CONTENT_TYPE_LEN
            || !value.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'-' | b'.' | b'/' | b'+' | b'_' | b':')
            })
        {
            return Err(DomainError::InvalidContentType);
        }
        Ok(Self(value))
    }

    /// Explicitly borrow the content type for application behavior or rendering.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl core::fmt::Debug for ContentType {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("ContentType(<redacted>)")
    }
}

impl core::fmt::Display for ContentType {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("<redacted content type>")
    }
}

/// Observed-remove set whose additions are named by globally unique operations.
#[derive(Clone, PartialEq, Eq)]
pub struct ObservedSet<T: Ord> {
    adds: BTreeMap<T, BTreeSet<OperationId>>,
    removals: BTreeMap<T, BTreeSet<OperationId>>,
}

impl<T: Ord> Default for ObservedSet<T> {
    fn default() -> Self {
        Self {
            adds: BTreeMap::new(),
            removals: BTreeMap::new(),
        }
    }
}

impl<T: Ord + Clone> ObservedSet<T> {
    /// Construct an empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Observe an idempotent add operation.
    pub fn add(&mut self, value: T, operation: OperationId) -> Result<bool, DomainError> {
        if self
            .adds
            .get(&value)
            .is_some_and(|operations| operations.contains(&operation))
        {
            return Ok(false);
        }
        if self
            .adds
            .iter()
            .any(|(candidate, operations)| candidate != &value && operations.contains(&operation))
        {
            return Err(DomainError::InvalidObservedSet);
        }
        if self.add_operation_count() == MAX_OBSERVED_ADD_OPERATIONS
            || (!self.adds.contains_key(&value)
                && self.retained_value_count() == MAX_OBSERVED_VALUES)
        {
            return Err(DomainError::BoundExceeded);
        }
        Ok(self.adds.entry(value).or_default().insert(operation))
    }

    /// Remove all add operations for `value` observed by this replica.
    pub fn remove(&mut self, value: &T) -> bool {
        let Some(observed) = self.adds.get(value) else {
            return false;
        };
        self.removals
            .entry(value.clone())
            .or_default()
            .extend(observed.iter().copied());
        true
    }

    /// Record one exact removal tombstone while reconstructing bounded state.
    ///
    /// The referenced add must already be present for the same value. This
    /// lets a persistent decoder rebuild mixed removed/re-added state without
    /// accepting dangling or cross-value operation IDs.
    pub fn observe_removal(
        &mut self,
        value: &T,
        operation: OperationId,
    ) -> Result<bool, DomainError> {
        if !self
            .adds
            .get(value)
            .is_some_and(|operations| operations.contains(&operation))
        {
            return Err(DomainError::InvalidObservedSet);
        }
        if self
            .removals
            .get(value)
            .is_some_and(|operations| operations.contains(&operation))
        {
            return Ok(false);
        }
        if self.tombstone_count() == MAX_OBSERVED_TOMBSTONES {
            return Err(DomainError::BoundExceeded);
        }
        Ok(self
            .removals
            .entry(value.clone())
            .or_default()
            .insert(operation))
    }

    /// Return whether at least one add remains unremoved.
    pub fn contains(&self, value: &T) -> bool {
        self.adds.get(value).is_some_and(|adds| {
            let removals = self.removals.get(value);
            adds.iter()
                .any(|operation| removals.is_none_or(|set| !set.contains(operation)))
        })
    }

    /// Return the number of currently present values.
    pub fn len(&self) -> usize {
        self.adds
            .keys()
            .filter(|value| self.contains(value))
            .count()
    }

    /// Return whether no value is currently present.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Borrow currently present values in deterministic order.
    pub fn values(&self) -> Vec<&T> {
        self.adds
            .keys()
            .filter(|value| self.contains(value))
            .collect()
    }

    /// Iterate every retained value, including values hidden by removals.
    ///
    /// Persistent codecs must use this together with
    /// [`Self::retained_add_operations`] and
    /// [`Self::retained_removal_operations`] instead of serializing only
    /// [`Self::values`]. Dropping removed observations can resurrect a value
    /// after a later merge.
    pub fn retained_values(&self) -> impl ExactSizeIterator<Item = &T> {
        self.adds.keys()
    }

    /// Iterate the retained add operations for one exact retained value.
    ///
    /// The iterator is deterministically ordered. An unknown value produces
    /// an empty iterator.
    pub fn retained_add_operations<'a>(
        &'a self,
        value: &T,
    ) -> impl Iterator<Item = OperationId> + 'a {
        self.adds
            .get(value)
            .into_iter()
            .flat_map(|operations| operations.iter().copied())
    }

    /// Iterate the retained removal tombstones for one exact retained value.
    ///
    /// The iterator is deterministically ordered. An unknown or never-removed
    /// value produces an empty iterator.
    pub fn retained_removal_operations<'a>(
        &'a self,
        value: &T,
    ) -> impl Iterator<Item = OperationId> + 'a {
        self.removals
            .get(value)
            .into_iter()
            .flat_map(|operations| operations.iter().copied())
    }

    /// Return the number of distinct values retained on wire, including absent values.
    pub fn retained_value_count(&self) -> usize {
        self.adds.len()
    }

    /// Return the number of retained add-operation IDs.
    pub fn add_operation_count(&self) -> usize {
        self.adds.values().map(BTreeSet::len).sum()
    }

    /// Return the number of retained removal tombstones.
    pub fn tombstone_count(&self) -> usize {
        self.removals.values().map(BTreeSet::len).sum()
    }

    /// Merge by unioning add observations and removal tombstones.
    pub fn merge(&self, other: &Self) -> Result<Self, DomainError> {
        let mut merged = self.clone();
        for (value, operations) in &other.adds {
            for operation in operations {
                merged.add(value.clone(), *operation)?;
            }
        }
        for (value, operations) in &other.removals {
            for operation in operations {
                merged.observe_removal(value, *operation)?;
            }
        }
        Ok(merged)
    }

    /// Compact removed add/tombstone pairs proven causally stable by the repository.
    ///
    /// The predicate may return `true` only when every retained head has
    /// observed the removal and no authorized publisher can later reintroduce
    /// the pre-removal add. Without that external proof, callers must retain
    /// the pair. The return value is the number of compacted operation IDs.
    pub fn compact_stable_removals(
        &mut self,
        mut is_causally_stable: impl FnMut(OperationId) -> bool,
    ) -> usize {
        let mut compacted = 0;
        let removals = &mut self.removals;
        self.adds.retain(|value, adds| {
            let Some(tombstones) = removals.get_mut(value) else {
                return true;
            };
            adds.retain(|operation| {
                if tombstones.contains(operation) && is_causally_stable(*operation) {
                    tombstones.remove(operation);
                    compacted += 1;
                    false
                } else {
                    true
                }
            });
            !adds.is_empty()
        });
        self.removals.retain(|_, tombstones| !tombstones.is_empty());
        compacted
    }
}

impl ObservedSet<String> {
    fn validate_tags(&self) -> Result<(), DomainError> {
        if self.len() > MAX_TAGS {
            return Err(DomainError::BoundExceeded);
        }
        if self.adds.keys().any(|tag| {
            tag.is_empty() || tag.len() > MAX_TAG_LEN || tag.chars().any(char::is_control)
        }) {
            return Err(DomainError::InvalidTag);
        }
        Ok(())
    }

    fn zeroize_values(&mut self) {
        for (mut value, _) in core::mem::take(&mut self.adds) {
            value.zeroize();
        }
        for (mut value, _) in core::mem::take(&mut self.removals) {
            value.zeroize();
        }
    }
}

impl<T: Ord + Clone> core::fmt::Debug for ObservedSet<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ObservedSet")
            .field("present_count", &self.len())
            .field("retained_value_count", &self.retained_value_count())
            .field("add_operation_count", &self.add_operation_count())
            .field("tombstone_count", &self.tombstone_count())
            .finish()
    }
}

/// Deterministic last-writer-wins register.
#[derive(Clone, PartialEq, Eq)]
pub struct LwwRegister<T> {
    value: T,
    updated_at_ms: u64,
    operation: OperationId,
}

impl<T> LwwRegister<T> {
    /// Construct a register from a caller timestamp and unique operation ID.
    pub const fn new(value: T, updated_at_ms: u64, operation: OperationId) -> Self {
        Self {
            value,
            updated_at_ms,
            operation,
        }
    }

    /// Borrow the selected value.
    pub const fn value(&self) -> &T {
        &self.value
    }

    /// Return the selected caller timestamp.
    pub const fn updated_at_ms(&self) -> u64 {
        self.updated_at_ms
    }

    /// Return the selected operation ID.
    pub const fn operation(&self) -> OperationId {
        self.operation
    }
}

impl<T: Clone> LwwRegister<T> {
    /// Deterministically select the greater timestamp and operation pair.
    pub fn merge(&self, other: &Self) -> Self {
        if (other.updated_at_ms, other.operation) > (self.updated_at_ms, self.operation) {
            other.clone()
        } else {
            self.clone()
        }
    }
}

impl<T> core::fmt::Debug for LwwRegister<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LwwRegister")
            .field("value", &"<redacted>")
            .field("updated_at_ms", &self.updated_at_ms)
            .field("operation", &"<redacted>")
            .finish()
    }
}

/// Validated password-manager item document.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemDocument {
    id: ItemId,
    schema: ContentType,
    created_at_ms: u64,
    updated_at_ms: u64,
    favorite: LwwRegister<bool>,
    collection_ids: ObservedSet<CollectionId>,
    tags: ObservedSet<String>,
    payload: AnyRecord,
    attachments: ObservedSet<AttachmentId>,
    attachment_manifests: BTreeMap<AttachmentId, AttachmentManifestId>,
}

impl ItemDocument {
    /// Construct and validate a complete document.
    ///
    /// `attachment_manifests` must have exactly the key set of
    /// `attachments.retained_values()` — including values currently hidden by
    /// a removal tombstone, because a later merge can bring one back and a
    /// resurrected attachment whose manifest reference was dropped would name
    /// bytes nobody can find. See [`Self::validate`] and VLT-PM47 §4.7.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: ItemId,
        schema: ContentType,
        created_at_ms: u64,
        updated_at_ms: u64,
        favorite: LwwRegister<bool>,
        collection_ids: ObservedSet<CollectionId>,
        tags: ObservedSet<String>,
        payload: AnyRecord,
        attachments: ObservedSet<AttachmentId>,
        attachment_manifests: BTreeMap<AttachmentId, AttachmentManifestId>,
    ) -> Result<Self, DomainError> {
        let document = Self {
            id,
            schema,
            created_at_ms,
            updated_at_ms,
            favorite,
            collection_ids,
            tags,
            payload,
            attachments,
            attachment_manifests,
        };
        document.validate()?;
        Ok(document)
    }

    /// Validate document bounds and immutable schema agreement.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.updated_at_ms < self.created_at_ms
            || self.favorite.updated_at_ms() < self.created_at_ms
            || self.favorite.updated_at_ms() > self.updated_at_ms
        {
            return Err(DomainError::InvalidTimestamp);
        }
        if self.collection_ids.len() > MAX_COLLECTIONS || self.attachments.len() > MAX_ATTACHMENTS {
            return Err(DomainError::BoundExceeded);
        }
        // Attachment membership and manifest references are one fact recorded
        // twice, so the only legal relation between them is equality. A
        // one-directional check would admit the half-existing attachment this
        // pair exists to make impossible, in whichever direction it omitted.
        if self.attachment_manifests.len() != self.attachments.retained_value_count()
            || !self
                .attachments
                .retained_values()
                .all(|id| self.attachment_manifests.contains_key(id))
        {
            return Err(DomainError::AttachmentManifestMismatch);
        }
        self.tags.validate_tags()?;
        if record_content_type(&self.payload) != self.schema.as_str() {
            return Err(DomainError::SchemaMismatch);
        }
        Ok(())
    }

    /// Return the stable item ID.
    pub const fn id(&self) -> ItemId {
        self.id
    }

    /// Borrow the validated record content type.
    pub const fn schema(&self) -> &ContentType {
        &self.schema
    }

    /// Return the creation timestamp.
    pub const fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }

    /// Return the latest document timestamp.
    pub const fn updated_at_ms(&self) -> u64 {
        self.updated_at_ms
    }

    /// Borrow the favorite register.
    pub const fn favorite(&self) -> &LwwRegister<bool> {
        &self.favorite
    }

    /// Borrow collection membership.
    pub const fn collection_ids(&self) -> &ObservedSet<CollectionId> {
        &self.collection_ids
    }

    /// Borrow tag membership.
    pub const fn tags(&self) -> &ObservedSet<String> {
        &self.tags
    }

    /// Explicitly borrow the secret-bearing VLT02 payload.
    pub const fn payload(&self) -> &AnyRecord {
        &self.payload
    }

    /// Borrow attachment membership.
    pub const fn attachments(&self) -> &ObservedSet<AttachmentId> {
        &self.attachments
    }

    /// Borrow the manifest object reference for every retained attachment.
    pub const fn attachment_manifests(&self) -> &BTreeMap<AttachmentId, AttachmentManifestId> {
        &self.attachment_manifests
    }
}

/// Union two documents' attachment manifest references.
///
/// An `AttachmentId` is a random 128-bit value drawn once, and the manifest it
/// names is an immutable content address, so two replicas that both know an id
/// necessarily know the same manifest. Two that disagree have not produced a
/// conflict a person could resolve — one of them is wrong — so this is a fault
/// and not a merge outcome.
fn merge_attachment_manifests(
    left: &BTreeMap<AttachmentId, AttachmentManifestId>,
    right: &BTreeMap<AttachmentId, AttachmentManifestId>,
) -> Result<BTreeMap<AttachmentId, AttachmentManifestId>, DomainError> {
    let mut merged = left.clone();
    for (id, manifest) in right {
        match merged.insert(*id, *manifest) {
            Some(existing) if existing != *manifest => {
                return Err(DomainError::AttachmentManifestMismatch)
            }
            _ => {}
        }
    }
    Ok(merged)
}

impl core::fmt::Debug for ItemDocument {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ItemDocument")
            .field("id", &"<redacted>")
            .field("schema", &"<redacted>")
            .field("created_at_ms", &self.created_at_ms)
            .field("updated_at_ms", &self.updated_at_ms)
            .field("favorite", &self.favorite)
            .field("collection_count", &self.collection_ids.len())
            .field("tag_count", &self.tags.len())
            .field("payload", &"<redacted>")
            .field("attachment_count", &self.attachments.len())
            .finish()
    }
}

impl Zeroize for ItemDocument {
    fn zeroize(&mut self) {
        self.payload.zeroize();
        self.tags.zeroize_values();
    }
}

impl Drop for ItemDocument {
    fn drop(&mut self) {
        self.zeroize();
    }
}

fn record_content_type(record: &AnyRecord) -> &str {
    match record {
        AnyRecord::Login(_) => LOGIN_V1,
        AnyRecord::SecureNote(_) => SECURE_NOTE_V1,
        AnyRecord::Card(_) => CARD_V1,
        AnyRecord::TotpSeed(_) => TOTP_SEED_V1,
        AnyRecord::ApiKey(_) => API_KEY_V1,
        AnyRecord::DatabaseCredential(_) => DATABASE_CREDENTIAL_V1,
        AnyRecord::Opaque { content_type, .. } => content_type,
        AnyRecord::Quarantined { content_type, .. } => content_type,
    }
}

/// Deleted item state retained as a causal tombstone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tombstone {
    /// Stable deleted item identity.
    pub item_id: ItemId,
    /// Caller-provided deletion timestamp.
    pub deleted_at_ms: u64,
}

impl core::fmt::Debug for Tombstone {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tombstone")
            .field("item_id", &"<redacted>")
            .field("deleted_at_ms", &self.deleted_at_ms)
            .finish()
    }
}

/// Live or deleted state of one item revision candidate.
#[derive(Clone, PartialEq, Eq)]
pub enum ItemState {
    /// Complete live document.
    Live(Box<ItemDocument>),
    /// Retained deletion marker.
    Tombstone(Tombstone),
}

impl ItemState {
    /// Return the stable item identity in either state.
    pub const fn item_id(&self) -> ItemId {
        match self {
            Self::Live(document) => document.id(),
            Self::Tombstone(tombstone) => tombstone.item_id,
        }
    }
}

impl core::fmt::Debug for ItemState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Live(_) => f.write_str("Live(<redacted>)"),
            Self::Tombstone(tombstone) => tombstone.fmt(f),
        }
    }
}

/// One repository revision candidate supplied to domain merge.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemCandidate {
    revision_id: RevisionId,
    causal_parents: BTreeSet<RevisionId>,
    state: ItemState,
}

impl ItemCandidate {
    /// Construct a bounded candidate.
    pub fn new(
        revision_id: RevisionId,
        causal_parents: impl IntoIterator<Item = RevisionId>,
        state: ItemState,
    ) -> Result<Self, DomainError> {
        let causal_parents: BTreeSet<_> = causal_parents.into_iter().collect();
        if causal_parents.len() > MAX_CAUSAL_PARENTS {
            return Err(DomainError::BoundExceeded);
        }
        if causal_parents.contains(&revision_id) {
            return Err(DomainError::InvalidConflict);
        }
        Ok(Self {
            revision_id,
            causal_parents,
            state,
        })
    }

    /// Return this candidate's revision ID.
    pub const fn revision_id(&self) -> RevisionId {
        self.revision_id
    }

    /// Borrow direct causal parents in deterministic order.
    pub const fn causal_parents(&self) -> &BTreeSet<RevisionId> {
        &self.causal_parents
    }

    /// Borrow the live or deleted state.
    pub const fn state(&self) -> &ItemState {
        &self.state
    }

    /// Return the stable item ID.
    pub const fn item_id(&self) -> ItemId {
        self.state.item_id()
    }
}

impl core::fmt::Debug for ItemCandidate {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ItemCandidate")
            .field("revision_id", &"<redacted>")
            .field("causal_parent_count", &self.causal_parents.len())
            .field("state", &self.state)
            .finish()
    }
}

/// Repository-proven relationship between two candidate revisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CausalRelation {
    /// Both arguments identify the same revision.
    Same,
    /// The left revision causally descends from the right.
    LeftDescends,
    /// The right revision causally descends from the left.
    RightDescends,
    /// Neither revision causally descends from the other.
    Concurrent,
}

/// Resolution state retained with both conflict candidates.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConflictState {
    /// No user-authored resolution revision exists.
    Unresolved,
    /// A later revision resolves the conflict while retaining both candidates.
    Resolved {
        /// New revision whose parents include both candidates.
        resolution_revision: RevisionId,
        /// Caller-provided resolution timestamp.
        resolved_at_ms: u64,
    },
}

impl core::fmt::Debug for ConflictState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unresolved => f.write_str("Unresolved"),
            Self::Resolved { resolved_at_ms, .. } => f
                .debug_struct("Resolved")
                .field("resolution_revision", &"<redacted>")
                .field("resolved_at_ms", resolved_at_ms)
                .finish(),
        }
    }
}

/// Stable no-loss item conflict containing both complete candidates.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemConflict {
    id: ConflictId,
    item_id: ItemId,
    left: ItemCandidate,
    right: ItemCandidate,
    discovered_at_ms: u64,
    state: ConflictState,
}

impl ItemConflict {
    fn new(
        id: ConflictId,
        left: ItemCandidate,
        right: ItemCandidate,
        discovered_at_ms: u64,
    ) -> Result<Self, DomainError> {
        if left.item_id() != right.item_id() || left.revision_id() == right.revision_id() {
            return Err(DomainError::InvalidConflict);
        }
        Ok(Self {
            id,
            item_id: left.item_id(),
            left,
            right,
            discovered_at_ms,
            state: ConflictState::Unresolved,
        })
    }

    /// Return the stable conflict ID.
    pub const fn id(&self) -> ConflictId {
        self.id
    }

    /// Return the stable item ID.
    pub const fn item_id(&self) -> ItemId {
        self.item_id
    }

    /// Borrow the left candidate.
    pub const fn left(&self) -> &ItemCandidate {
        &self.left
    }

    /// Borrow the right candidate.
    pub const fn right(&self) -> &ItemCandidate {
        &self.right
    }

    /// Return when the conflict was discovered.
    pub const fn discovered_at_ms(&self) -> u64 {
        self.discovered_at_ms
    }

    /// Return the resolution state.
    pub const fn state(&self) -> ConflictState {
        self.state
    }

    /// Mark resolved without deleting either candidate.
    pub fn resolve(
        &mut self,
        resolution_revision: RevisionId,
        resolved_at_ms: u64,
    ) -> Result<(), DomainError> {
        if !matches!(self.state, ConflictState::Unresolved)
            || resolved_at_ms < self.discovered_at_ms
            || resolution_revision == self.left.revision_id()
            || resolution_revision == self.right.revision_id()
        {
            return Err(DomainError::InvalidConflict);
        }
        self.state = ConflictState::Resolved {
            resolution_revision,
            resolved_at_ms,
        };
        Ok(())
    }
}

impl core::fmt::Debug for ItemConflict {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ItemConflict")
            .field("id", &"<redacted>")
            .field("item_id", &"<redacted>")
            .field("left", &self.left)
            .field("right", &self.right)
            .field("discovered_at_ms", &self.discovered_at_ms)
            .field("state", &self.state)
            .finish()
    }
}

/// Pure outcome of merging two item candidates.
#[derive(Clone, PartialEq, Eq)]
pub enum MergeDecision {
    /// One existing revision is causally or deterministically selected.
    Selected(ItemCandidate),
    /// Concurrent metadata was merged into a caller-named revision.
    AutoMerged(ItemCandidate),
    /// Both complete candidates require user resolution.
    Conflict(Box<ItemConflict>),
}

impl core::fmt::Debug for MergeDecision {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Selected(candidate) => f.debug_tuple("Selected").field(candidate).finish(),
            Self::AutoMerged(candidate) => f.debug_tuple("AutoMerged").field(candidate).finish(),
            Self::Conflict(conflict) => f.debug_tuple("Conflict").field(conflict).finish(),
        }
    }
}

/// Merge two repository-related candidates without storage or clock effects.
pub fn merge_candidates(
    left: &ItemCandidate,
    right: &ItemCandidate,
    relation: CausalRelation,
    merge_revision: RevisionId,
    conflict_id: ConflictId,
    now_ms: u64,
) -> Result<MergeDecision, DomainError> {
    if left.item_id() != right.item_id() {
        return Err(DomainError::IdentityMismatch);
    }
    if let (ItemState::Live(a), ItemState::Live(b)) = (left.state(), right.state()) {
        if a.schema() != b.schema() {
            return Err(DomainError::IdentityMismatch);
        }
    }
    match relation {
        CausalRelation::Same => {
            if left.revision_id() != right.revision_id() || left != right {
                return Err(DomainError::InvalidConflict);
            }
            Ok(MergeDecision::Selected(left.clone()))
        }
        CausalRelation::LeftDescends => Ok(MergeDecision::Selected(left.clone())),
        CausalRelation::RightDescends => Ok(MergeDecision::Selected(right.clone())),
        CausalRelation::Concurrent => {
            merge_concurrent(left, right, merge_revision, conflict_id, now_ms)
        }
    }
}

fn merge_concurrent(
    left: &ItemCandidate,
    right: &ItemCandidate,
    merge_revision: RevisionId,
    conflict_id: ConflictId,
    now_ms: u64,
) -> Result<MergeDecision, DomainError> {
    match (left.state(), right.state()) {
        (ItemState::Live(a), ItemState::Live(b)) if a.payload() == b.payload() => {
            let document = ItemDocument::new(
                a.id(),
                a.schema().clone(),
                a.created_at_ms().min(b.created_at_ms()),
                a.updated_at_ms().max(b.updated_at_ms()),
                a.favorite().merge(b.favorite()),
                a.collection_ids().merge(b.collection_ids())?,
                a.tags().merge(b.tags())?,
                a.payload().clone(),
                a.attachments().merge(b.attachments())?,
                merge_attachment_manifests(a.attachment_manifests(), b.attachment_manifests())?,
            )?;
            let candidate = ItemCandidate::new(
                merge_revision,
                [left.revision_id(), right.revision_id()],
                ItemState::Live(Box::new(document)),
            )?;
            Ok(MergeDecision::AutoMerged(candidate))
        }
        (ItemState::Tombstone(a), ItemState::Tombstone(b)) => {
            let choose_right =
                (b.deleted_at_ms, right.revision_id()) > (a.deleted_at_ms, left.revision_id());
            Ok(MergeDecision::Selected(if choose_right {
                right.clone()
            } else {
                left.clone()
            }))
        }
        _ => Ok(MergeDecision::Conflict(Box::new(ItemConflict::new(
            conflict_id,
            left.clone(),
            right.clone(),
            now_ms,
        )?))),
    }
}

/// Marker placed where a plaintext secret was intentionally omitted.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct RedactedSecret;

impl core::fmt::Debug for RedactedSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("<redacted>")
    }
}

impl core::fmt::Display for RedactedSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Secret-free, typed projection of a VLT02 record for normal host rendering.
#[derive(Clone, PartialEq, Eq)]
pub enum RedactedRecordView {
    /// Login metadata with password and notes omitted.
    Login {
        /// Display title.
        title: String,
        /// Username shown after unlock.
        username: String,
        /// Associated URLs shown after unlock.
        urls: Vec<String>,
        /// Password omission marker.
        password: RedactedSecret,
        /// Whether optional notes exist.
        has_notes: bool,
    },
    /// Secure-note title with body omitted.
    SecureNote {
        /// Display title.
        title: String,
        /// Body omission marker.
        body: RedactedSecret,
    },
    /// Payment-card metadata with PAN and CVV omitted.
    Card {
        /// Display title.
        title: String,
        /// Cardholder name.
        holder: String,
        /// Last four PAN characters, when available.
        last_four: String,
        /// Expiry month.
        expiry_month: u8,
        /// Expiry year.
        expiry_year: u16,
        /// PAN omission marker.
        number: RedactedSecret,
        /// CVV omission marker.
        cvv: RedactedSecret,
        /// Whether billing postal metadata exists.
        has_billing_zip: bool,
    },
    /// TOTP configuration metadata with seed omitted.
    TotpSeed {
        /// Display label.
        label: String,
        /// Optional issuer.
        issuer: Option<String>,
        /// HMAC algorithm.
        algorithm: String,
        /// Output digit count.
        digits: u8,
        /// Time step in seconds.
        period: u32,
        /// Seed omission marker.
        secret: RedactedSecret,
    },
    /// API-key metadata with token omitted.
    ApiKey {
        /// Display label.
        label: String,
        /// Service name.
        service: String,
        /// Granted scopes.
        scopes: Vec<String>,
        /// Optional expiry.
        expires_at: Option<u64>,
        /// Token omission marker.
        token: RedactedSecret,
    },
    /// Database connection metadata with password and lease ID omitted.
    DatabaseCredential {
        /// Display label.
        label: String,
        /// Database engine.
        engine: String,
        /// Database host.
        host: String,
        /// Database port.
        port: u16,
        /// Optional database/catalog name.
        database: Option<String>,
        /// Username shown after unlock.
        username: String,
        /// Optional expiry.
        expires_at: Option<u64>,
        /// Whether a lease ID exists.
        has_lease_id: bool,
        /// Password omission marker.
        password: RedactedSecret,
    },
    /// Unknown record metadata with all payload bytes omitted.
    Opaque {
        /// Validated unknown content type.
        content_type: ContentType,
        /// Canonical payload byte count.
        payload_bytes: usize,
        /// Payload omission marker.
        payload: RedactedSecret,
    },
    /// A record whose declared content type this crate recognises, but
    /// whose payload does not decode as that type's schema — a peer
    /// authored (by bug or by malice) a first-party-tagged record this
    /// client cannot materialise. See `AnyRecord::Quarantined`.
    Quarantined {
        /// The declared (but unreadable) content type.
        content_type: ContentType,
        /// Canonical payload byte count.
        payload_bytes: usize,
        /// Static, non-sensitive description of what failed to decode,
        /// e.g. `"Login.password missing"`. Safe to surface as-is: this
        /// is always one of a fixed set of literals this crate's own
        /// typed decoders define, never input-derived text.
        reason: &'static str,
        /// Payload omission marker.
        payload: RedactedSecret,
    },
}

impl RedactedRecordView {
    /// Build a view without cloning plaintext secret fields.
    pub fn from_record(record: &AnyRecord) -> Result<Self, DomainError> {
        Ok(match record {
            AnyRecord::Login(value) => Self::Login {
                title: value.title.clone(),
                username: value.username.clone(),
                urls: value.urls.clone(),
                password: RedactedSecret,
                has_notes: value.notes.is_some(),
            },
            AnyRecord::SecureNote(value) => Self::SecureNote {
                title: value.title.clone(),
                body: RedactedSecret,
            },
            AnyRecord::Card(value) => Self::Card {
                title: value.title.clone(),
                holder: value.holder.clone(),
                last_four: value
                    .number
                    .chars()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect(),
                expiry_month: value.expiry_month,
                expiry_year: value.expiry_year,
                number: RedactedSecret,
                cvv: RedactedSecret,
                has_billing_zip: value.billing_zip.is_some(),
            },
            AnyRecord::TotpSeed(value) => Self::TotpSeed {
                label: value.label.clone(),
                issuer: value.issuer.clone(),
                algorithm: value.algorithm.clone(),
                digits: value.digits,
                period: value.period,
                secret: RedactedSecret,
            },
            AnyRecord::ApiKey(value) => Self::ApiKey {
                label: value.label.clone(),
                service: value.service.clone(),
                scopes: value.scopes.clone(),
                expires_at: value.expires_at,
                token: RedactedSecret,
            },
            AnyRecord::DatabaseCredential(value) => Self::DatabaseCredential {
                label: value.label.clone(),
                engine: value.engine.clone(),
                host: value.host.clone(),
                port: value.port,
                database: value.database.clone(),
                username: value.username.clone(),
                expires_at: value.expires_at,
                has_lease_id: value.lease_id.is_some(),
                password: RedactedSecret,
            },
            AnyRecord::Opaque {
                content_type,
                payload_bytes,
            } => Self::Opaque {
                content_type: ContentType::new(content_type.clone())?,
                payload_bytes: payload_bytes.len(),
                payload: RedactedSecret,
            },
            AnyRecord::Quarantined {
                content_type,
                payload_bytes,
                reason,
            } => Self::Quarantined {
                content_type: ContentType::new(content_type.clone())?,
                payload_bytes: payload_bytes.len(),
                reason,
                payload: RedactedSecret,
            },
        })
    }

    /// Return the value-redacted VLT02 kind.
    pub const fn kind(&self) -> VaultRecordKind {
        match self {
            Self::Login { .. } => VaultRecordKind::Login,
            Self::SecureNote { .. } => VaultRecordKind::SecureNote,
            Self::Card { .. } => VaultRecordKind::Card,
            Self::TotpSeed { .. } => VaultRecordKind::TotpSeed,
            Self::ApiKey { .. } => VaultRecordKind::ApiKey,
            Self::DatabaseCredential { .. } => VaultRecordKind::DatabaseCredential,
            Self::Opaque { .. } => VaultRecordKind::Opaque,
            Self::Quarantined { .. } => VaultRecordKind::Quarantined,
        }
    }
}

impl core::fmt::Debug for RedactedRecordView {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Login {
                urls, has_notes, ..
            } => f
                .debug_struct("Login")
                .field("display_values", &"<redacted>")
                .field("url_count", &urls.len())
                .field("has_notes", has_notes)
                .finish(),
            Self::SecureNote { .. } => f.write_str("SecureNote(<redacted>)"),
            Self::Card { .. } => f.write_str("Card(<redacted>)"),
            Self::TotpSeed { .. } => f.write_str("TotpSeed(<redacted>)"),
            Self::ApiKey { scopes, .. } => f
                .debug_struct("ApiKey")
                .field("display_values", &"<redacted>")
                .field("scope_count", &scopes.len())
                .finish(),
            Self::DatabaseCredential { .. } => f.write_str("DatabaseCredential(<redacted>)"),
            Self::Opaque { payload_bytes, .. } => f
                .debug_struct("Opaque")
                .field("content_type", &"<redacted>")
                .field("payload_bytes", payload_bytes)
                .finish(),
            Self::Quarantined {
                payload_bytes,
                reason,
                ..
            } => f
                .debug_struct("Quarantined")
                .field("content_type", &"<redacted>")
                .field("payload_bytes", payload_bytes)
                .field("reason", reason)
                .finish(),
        }
    }
}

impl Zeroize for RedactedRecordView {
    fn zeroize(&mut self) {
        match self {
            Self::Login {
                title,
                username,
                urls,
                ..
            } => {
                title.zeroize();
                username.zeroize();
                for url in urls.iter_mut() {
                    url.zeroize();
                }
                *urls = Vec::new();
            }
            Self::SecureNote { title, .. } => title.zeroize(),
            Self::Card {
                title,
                holder,
                last_four,
                ..
            } => {
                title.zeroize();
                holder.zeroize();
                last_four.zeroize();
            }
            Self::TotpSeed {
                label,
                issuer,
                algorithm,
                ..
            } => {
                label.zeroize();
                issuer.zeroize();
                algorithm.zeroize();
            }
            Self::ApiKey {
                label,
                service,
                scopes,
                ..
            } => {
                label.zeroize();
                service.zeroize();
                for scope in scopes.iter_mut() {
                    scope.zeroize();
                }
                *scopes = Vec::new();
            }
            Self::DatabaseCredential {
                label,
                engine,
                host,
                database,
                username,
                ..
            } => {
                label.zeroize();
                engine.zeroize();
                host.zeroize();
                database.zeroize();
                username.zeroize();
            }
            Self::Opaque { content_type, .. } => content_type.0.zeroize(),
            Self::Quarantined { content_type, .. } => content_type.0.zeroize(),
        }
    }
}

impl Drop for RedactedRecordView {
    fn drop(&mut self) {
        self.zeroize();
    }
}

/// Default secret-free item projection for an unlocked host.
#[derive(Clone, PartialEq, Eq)]
pub struct RedactedItemView {
    /// Stable item identity, rendered only through its explicit method.
    pub item_id: ItemId,
    /// Validated content type.
    pub schema: ContentType,
    /// Record-specific redacted view.
    pub record: RedactedRecordView,
    /// Selected favorite value.
    pub favorite: bool,
    /// Present collection count.
    pub collection_count: usize,
    /// Present tag count.
    pub tag_count: usize,
    /// Present attachment count.
    pub attachment_count: usize,
    /// Latest item update time.
    pub updated_at_ms: u64,
}

impl RedactedItemView {
    /// Project a validated item without copying its plaintext secret fields.
    pub fn from_document(document: &ItemDocument) -> Result<Self, DomainError> {
        Ok(Self {
            item_id: document.id(),
            schema: document.schema().clone(),
            record: RedactedRecordView::from_record(document.payload())?,
            favorite: *document.favorite().value(),
            collection_count: document.collection_ids().len(),
            tag_count: document.tags().len(),
            attachment_count: document.attachments().len(),
            updated_at_ms: document.updated_at_ms(),
        })
    }
}

impl core::fmt::Debug for RedactedItemView {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RedactedItemView")
            .field("item_id", &"<redacted>")
            .field("schema", &"<redacted>")
            .field("record", &self.record)
            .field("favorite", &self.favorite)
            .field("collection_count", &self.collection_count)
            .field("tag_count", &self.tag_count)
            .field("attachment_count", &self.attachment_count)
            .field("updated_at_ms", &self.updated_at_ms)
            .finish()
    }
}

#[cfg(test)]
mod tests;
