use crate::initialize::{unlock_active_material, UnlockedActiveMaterial};
use crate::mutation::{
    activate_audit_epoch, add_item, attach_attachment, delete_item,
    import_opened_portable_snapshot, merge_item_conflict, publish_audited_access, replace_item,
    resolve_item_conflict, restore_item, AddItemRandomnessV1, AttachmentRandomnessV1,
    AuditedAccessRandomnessV1, DeleteItemRandomnessV1, PortableImportRandomnessV1,
    ReplaceItemRandomnessV1, ResolveItemConflictRandomnessV1, RestoreItemRandomnessV1,
};
use crate::search::SearchProjectionV1;
use crate::{
    open_object, ActiveStateV1, ApplicationError, ApplicationRepository,
    ApplicationRepositoryError, ApplicationRepositoryFactory, AttachmentContentV1,
    AttachmentSummaryV1, BootstrapLocator, BootstrapStore, BootstrapStoreError, CatalogV1,
    LocalSecretV1, LocalStateStore, LocalStateStoreError, LocalVaultStateV1, ObjectKind,
    RevealedSecretV1, SecretDisclosureIntentV1, SecretFieldV1, V1Keys,
};
use coding_adventures_vault_attachments::BlobId;
use coding_adventures_vault_pm_audit::{AuditActionV1, AuditOutcomeV1};
use coding_adventures_vault_pm_domain::{
    AttachmentId, AttachmentManifestId, CollectionId, ItemCandidate, ItemDocument, ItemId,
    ItemState, OperationId, RedactedItemView, RevisionId,
};
use coding_adventures_vault_pm_format::{DeviceId, ObjectId, VaultId};
use coding_adventures_vault_pm_repository::{OpenReport, PinnedHeads};
use coding_adventures_vault_records::{
    decode_record, encode_opaque, AnyRecord, ApiKey, Card, DatabaseCredential, Login, SecureNote,
    TotpSeed,
};
use coding_adventures_zeroize::{Zeroize, Zeroizing};
use core::fmt::{self, Debug, Formatter};
use std::collections::{BTreeMap, BTreeSet};

use crate::codec::MAX_CANDIDATES_PER_ITEM;
#[cfg(test)]
use crate::codec::MAX_CATALOG_ENTRIES;
use crate::codec::MAX_ENCODABLE_CATALOG_ENTRIES;

/// Default maximum number of historical revisions returned for one item.
pub const DEFAULT_ITEM_HISTORY_LIMIT: usize = 100;
/// Hard maximum number of historical revisions returned for one item.
pub const MAX_ITEM_HISTORY_LIMIT: usize = 4_096;
const MAX_LOGIN_URLS: usize = 16;
/// Largest complete API-key scope line accepted behind the audited boundary.
const MAX_API_KEY_SCOPE_LINE_BYTES: usize = 2_048;
/// Largest number of comma-separated components in one API-key scope line.
const MAX_API_KEY_SCOPES: usize = 64;
/// Largest single API-key scope component in UTF-8 bytes.
const MAX_API_KEY_SCOPE_BYTES: usize = 256;
/// Largest database engine identifier accepted behind the audited boundary.
const MAX_DATABASE_ENGINE_BYTES: usize = 32;
/// Largest canonical unpadded Base32 TOTP seed line, in ASCII characters.
///
/// 256 Base32 characters carry exactly 160 bytes, the ceiling VLT-PM29 places
/// on a stored seed, so this one bound enforces both the line and byte limits.
const MAX_TOTP_SECRET_BASE32_CHARS: usize = 256;
/// Largest TOTP time step accepted behind the audited boundary, in seconds.
const MAX_TOTP_PERIOD_SECONDS: u32 = 3_600;
/// Largest authored opaque-record payload line, in lowercase hex characters.
///
/// This matches the host's fixed 1,024-byte hidden-secret line ceiling. Two
/// characters spell one byte, so the same bound also caps a stored authored
/// payload at 512 bytes, and no separate byte limit is needed.
const MAX_OPAQUE_PAYLOAD_HEX_CHARS: usize = 1_024;

/// Owned wipe-on-drop caller fields for one complete login edit.
pub struct LoginEditInputV1 {
    title: Zeroizing<String>,
    username: Zeroizing<String>,
    password: Zeroizing<String>,
    urls: Vec<Zeroizing<String>>,
    notes: Option<Zeroizing<String>>,
}

/// Owned wipe-on-drop caller fields for one complete secure-note merge.
pub struct SecureNoteConflictMergeInputV1 {
    title: Zeroizing<String>,
    body: Zeroizing<String>,
}

/// Owned wipe-on-drop caller fields for one complete payment-card merge.
pub struct CardConflictMergeInputV1 {
    title: Zeroizing<String>,
    holder: Zeroizing<String>,
    number: Zeroizing<String>,
    expiry_month: Zeroizing<String>,
    expiry_year: Zeroizing<String>,
    cvv: Zeroizing<String>,
    billing_zip: Option<Zeroizing<String>>,
}

impl CardConflictMergeInputV1 {
    /// Take the complete bounded payment-card form collected by a trusted host.
    pub const fn new(
        title: Zeroizing<String>,
        holder: Zeroizing<String>,
        number: Zeroizing<String>,
        expiry_month: Zeroizing<String>,
        expiry_year: Zeroizing<String>,
        cvv: Zeroizing<String>,
        billing_zip: Option<Zeroizing<String>>,
    ) -> Self {
        Self {
            title,
            holder,
            number,
            expiry_month,
            expiry_year,
            cvv,
            billing_zip,
        }
    }
}

/// Owned wipe-on-drop caller fields for one complete API-key merge.
///
/// The scope line and expiry arrive exactly as the terminal collected them so
/// that their closed shape rules are re-checked behind the audited boundary
/// rather than being trusted from the host.
pub struct ApiKeyConflictMergeInputV1 {
    label: Zeroizing<String>,
    service: Zeroizing<String>,
    token: Zeroizing<String>,
    scopes: Zeroizing<String>,
    expiry: Zeroizing<String>,
}

impl ApiKeyConflictMergeInputV1 {
    /// Take the complete bounded API-key form collected by a trusted host.
    pub const fn new(
        label: Zeroizing<String>,
        service: Zeroizing<String>,
        token: Zeroizing<String>,
        scopes: Zeroizing<String>,
        expiry: Zeroizing<String>,
    ) -> Self {
        Self {
            label,
            service,
            token,
            scopes,
            expiry,
        }
    }
}

/// Owned wipe-on-drop caller fields for one complete database-credential merge.
///
/// The engine and port arrive exactly as the terminal collected them so that
/// their closed shape rules are re-checked behind the audited boundary rather
/// than being trusted from the host.
pub struct DatabaseCredentialConflictMergeInputV1 {
    label: Zeroizing<String>,
    engine: Zeroizing<String>,
    host: Zeroizing<String>,
    port: Zeroizing<String>,
    database: Option<Zeroizing<String>>,
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl DatabaseCredentialConflictMergeInputV1 {
    /// Take the complete bounded database-credential form from a trusted host.
    pub const fn new(
        label: Zeroizing<String>,
        engine: Zeroizing<String>,
        host: Zeroizing<String>,
        port: Zeroizing<String>,
        database: Option<Zeroizing<String>>,
        username: Zeroizing<String>,
        password: Zeroizing<String>,
    ) -> Self {
        Self {
            label,
            engine,
            host,
            port,
            database,
            username,
            password,
        }
    }
}

/// Owned wipe-on-drop caller fields for one complete TOTP merge.
///
/// Every field arrives exactly as the terminal collected it — the seed as its
/// Base32 line rather than as decoded bytes — so that the closed shape rules of
/// `VLT-PM29-cli-totp-create.md` are re-checked behind the audited boundary
/// rather than being trusted from the host.
pub struct TotpConflictMergeInputV1 {
    label: Zeroizing<String>,
    issuer: Option<Zeroizing<String>>,
    secret: Zeroizing<String>,
    algorithm: Zeroizing<String>,
    digits: Zeroizing<String>,
    period: Zeroizing<String>,
}

impl TotpConflictMergeInputV1 {
    /// Take the complete bounded TOTP form collected by a trusted host.
    pub const fn new(
        label: Zeroizing<String>,
        issuer: Option<Zeroizing<String>>,
        secret: Zeroizing<String>,
        algorithm: Zeroizing<String>,
        digits: Zeroizing<String>,
        period: Zeroizing<String>,
    ) -> Self {
        Self {
            label,
            issuer,
            secret,
            algorithm,
            digits,
            period,
        }
    }
}

/// Owned wipe-on-drop caller field for one complete opaque-record merge.
///
/// An opaque record is the one record type this product has no schema for, so
/// there is no field list to collect: the whole canonical-CBOR payload is the
/// authored value. It arrives exactly as the terminal collected it — as a
/// lowercase hexadecimal line rather than as decoded bytes — so that the closed
/// shape rules of `VLT-PM39-cli-authored-opaque-record-conflict-merge.md` are
/// checked behind the audited boundary rather than being trusted from the host.
///
/// The record's content type is deliberately absent. An item's schema is
/// immutable across its whole history, so the merged record can only carry the
/// base candidate's content type, and offering it as an authored field would
/// only offer a value that must be rejected.
pub struct OpaqueConflictMergeInputV1 {
    payload: Zeroizing<String>,
}

impl OpaqueConflictMergeInputV1 {
    /// Take the complete bounded opaque payload line collected by a trusted
    /// host.
    pub const fn new(payload: Zeroizing<String>) -> Self {
        Self { payload }
    }
}

impl SecureNoteConflictMergeInputV1 {
    /// Take the complete bounded secure-note form collected by a trusted host.
    pub const fn new(title: Zeroizing<String>, body: Zeroizing<String>) -> Self {
        Self { title, body }
    }
}

impl LoginEditInputV1 {
    /// Take the complete bounded login form collected by a trusted host.
    pub const fn new(
        title: Zeroizing<String>,
        username: Zeroizing<String>,
        password: Zeroizing<String>,
        urls: Vec<Zeroizing<String>>,
        notes: Option<Zeroizing<String>>,
    ) -> Self {
        Self {
            title,
            username,
            password,
            urls,
            notes,
        }
    }
}

struct LoginEditFailureAuditV1 {
    wall_time_ms: u64,
    randomness: AuditedAccessRandomnessV1,
}

type LoginEditSelectionV1 = (RevisionId, Zeroizing<ItemDocument>);
type LoginEditPreconditionV1 = (
    Result<LoginEditSelectionV1, ApplicationError>,
    Option<RevisionId>,
);

/// Opaque application-owned state for one validated login edit ceremony.
///
/// The current revision capability and secret-bearing document never cross
/// this boundary. The value intentionally implements neither `Debug` nor
/// `Clone` and is consumed by completion or audited failure recording.
pub struct LoginEditPreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    expected_revision: RevisionId,
    current: Zeroizing<ItemDocument>,
    failure_audit: Option<LoginEditFailureAuditV1>,
}

/// Audited result of validating one login edit target.
pub enum AuditedLoginEditPreparationV1 {
    /// The application retains the current revision and document for editing.
    Ready(Box<LoginEditPreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedLoginEditPreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(self) -> Result<LoginEditPreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

impl LoginEditPreparationV1 {
    fn replacement_document(
        &self,
        input: LoginEditInputV1,
        updated_at_ms: u64,
    ) -> Result<ItemDocument, ApplicationError> {
        replacement_login_document(&self.current, input, updated_at_ms)
    }

    /// Complete a validated pre-audit login edit as one replacement mutation.
    pub fn complete(
        self,
        input: LoginEditInputV1,
        wall_time_ms: u64,
        randomness: ReplaceItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let document = match self.replacement_document(input, wall_time_ms) {
            Ok(document) => document,
            Err(error) if self.failure_audit.is_some() => {
                let failed = self.publish_audited_failure(error, local_state_store)?;
                return match failed.into_operation() {
                    Ok(()) => Err(ApplicationError::InternalInvariant),
                    Err(error) => Err(error),
                };
            }
            Err(error) => return Err(error),
        };
        self.session.replace_item(
            self.expected_revision,
            document,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Complete an audited login edit, publishing failure before any error.
    pub fn complete_audited(
        self,
        input: LoginEditInputV1,
        randomness: ReplaceItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let wall_time_ms = self
            .failure_audit
            .as_ref()
            .ok_or(ApplicationError::InvalidInput)?
            .wall_time_ms;
        let document = match self.replacement_document(input, wall_time_ms) {
            Ok(document) => document,
            Err(error) => return self.publish_audited_failure(error, local_state_store),
        };
        let active = self.session.replace_item(
            self.expected_revision,
            document,
            wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let audit = self.failure_audit.ok_or(ApplicationError::InvalidInput)?;
        self.session.finish_audited_access(
            AuditActionV1::ItemUpdate,
            Some(self.item_id),
            Some(self.expected_revision),
            audit.wall_time_ms,
            audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

fn replacement_login_document(
    current: &ItemDocument,
    input: LoginEditInputV1,
    updated_at_ms: u64,
) -> Result<ItemDocument, ApplicationError> {
    let AnyRecord::Login(_) = current.payload() else {
        return Err(ApplicationError::InternalInvariant);
    };
    if input.urls.len() > MAX_LOGIN_URLS {
        return Err(ApplicationError::InvalidInput);
    }
    ItemDocument::new(
        current.id(),
        current.schema().clone(),
        current.created_at_ms(),
        updated_at_ms.max(current.updated_at_ms()),
        current.favorite().clone(),
        current.collection_ids().clone(),
        current.tags().clone(),
        AnyRecord::Login(Login {
            title: input.title.into_inner(),
            username: input.username.into_inner(),
            password: input.password.into_inner(),
            urls: input.urls.into_iter().map(Zeroizing::into_inner).collect(),
            notes: input.notes.map(Zeroizing::into_inner),
        }),
        current.attachments().clone(),
        current.attachment_manifests().clone(),
    )
    .map_err(|_| ApplicationError::InvalidInput)
}

struct ConflictMergeFailureAuditV1 {
    wall_time_ms: u64,
    randomness: AuditedAccessRandomnessV1,
}

/// Opaque application-owned state for one validated authored login conflict
/// merge.
///
/// The base revision and complete secret-bearing base document never cross
/// this boundary. The value intentionally implements neither `Debug` nor
/// `Clone` and is consumed by completion or audited failure recording.
pub struct LoginConflictMergePreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    base: Zeroizing<ItemDocument>,
    failure_audit: ConflictMergeFailureAuditV1,
}

/// Opaque application-owned state for one validated authored secure-note
/// conflict merge.
pub struct SecureNoteConflictMergePreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    base: Zeroizing<ItemDocument>,
    failure_audit: ConflictMergeFailureAuditV1,
}

/// Opaque application-owned state for one validated authored payment-card
/// conflict merge.
pub struct CardConflictMergePreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    base: Zeroizing<ItemDocument>,
    failure_audit: ConflictMergeFailureAuditV1,
}

/// Audited result of validating one authored payment-card conflict merge.
pub enum AuditedCardConflictMergePreparationV1 {
    /// The application retains the base document and complete conflict set.
    Ready(Box<CardConflictMergePreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedCardConflictMergePreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(self) -> Result<CardConflictMergePreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

/// Opaque application-owned state for one validated authored API-key conflict
/// merge.
pub struct ApiKeyConflictMergePreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    base: Zeroizing<ItemDocument>,
    failure_audit: ConflictMergeFailureAuditV1,
}

/// Audited result of validating one authored API-key conflict merge.
pub enum AuditedApiKeyConflictMergePreparationV1 {
    /// The application retains the base document and complete conflict set.
    Ready(Box<ApiKeyConflictMergePreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedApiKeyConflictMergePreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(self) -> Result<ApiKeyConflictMergePreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

/// Opaque application-owned state for one validated authored
/// database-credential conflict merge.
pub struct DatabaseCredentialConflictMergePreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    base: Zeroizing<ItemDocument>,
    failure_audit: ConflictMergeFailureAuditV1,
}

/// Audited result of validating one authored database-credential merge.
pub enum AuditedDatabaseCredentialConflictMergePreparationV1 {
    /// The application retains the base document and complete conflict set.
    Ready(Box<DatabaseCredentialConflictMergePreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedDatabaseCredentialConflictMergePreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(
        self,
    ) -> Result<DatabaseCredentialConflictMergePreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

/// Opaque application-owned state for one validated authored TOTP conflict
/// merge.
pub struct TotpConflictMergePreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    base: Zeroizing<ItemDocument>,
    failure_audit: ConflictMergeFailureAuditV1,
}

/// Audited result of validating one authored TOTP conflict merge target.
pub enum AuditedTotpConflictMergePreparationV1 {
    /// The application retains the base document and complete conflict set.
    Ready(Box<TotpConflictMergePreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedTotpConflictMergePreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(self) -> Result<TotpConflictMergePreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

/// Opaque application-owned state for one validated authored opaque-record
/// conflict merge.
///
/// "Opaque" is doing two unrelated jobs in that sentence, and both are
/// deliberate: the preparation is opaque to the CLI in the same way every other
/// merge preparation is, and the record it will replace is opaque to this
/// product because its content type is not one of the six first-party schemas.
pub struct OpaqueConflictMergePreparationV1 {
    session: UnlockedVaultV1,
    item_id: ItemId,
    base: Zeroizing<ItemDocument>,
    failure_audit: ConflictMergeFailureAuditV1,
}

/// Audited result of validating one authored opaque-record conflict merge
/// target.
pub enum AuditedOpaqueConflictMergePreparationV1 {
    /// The application retains the base document and complete conflict set.
    Ready(Box<OpaqueConflictMergePreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedOpaqueConflictMergePreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(self) -> Result<OpaqueConflictMergePreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

/// Audited result of validating one authored secure-note conflict merge target.
pub enum AuditedSecureNoteConflictMergePreparationV1 {
    /// The application retains the base document and complete conflict set.
    Ready(Box<SecureNoteConflictMergePreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedSecureNoteConflictMergePreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(
        self,
    ) -> Result<SecureNoteConflictMergePreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

/// Audited result of validating one authored login conflict merge target.
pub enum AuditedLoginConflictMergePreparationV1 {
    /// The application retains the base document and complete conflict set.
    Ready(Box<LoginConflictMergePreparationV1>),
    /// The closed precondition failure and its next owner state are durable.
    Failed(Box<crate::AuditedAccessResultV1<()>>),
}

impl AuditedLoginConflictMergePreparationV1 {
    /// Return the opaque preparation or its already-durable operation failure.
    pub fn into_preparation(self) -> Result<LoginConflictMergePreparationV1, ApplicationError> {
        match self {
            Self::Ready(preparation) => Ok(*preparation),
            Self::Failed(failure) => match failure.into_operation() {
                Ok(()) => Err(ApplicationError::InternalInvariant),
                Err(error) => Err(error),
            },
        }
    }
}

impl LoginConflictMergePreparationV1 {
    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    /// Complete the user-authored login merge, publishing validation failure
    /// before returning it and success atomically with the merged revision.
    pub fn complete_audited(
        self,
        input: LoginEditInputV1,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let document =
            match replacement_login_document(&self.base, input, self.failure_audit.wall_time_ms) {
                Ok(document) => document,
                Err(error) => return self.publish_audited_failure(error, local_state_store),
            };
        let active = self.session.merge_item_conflict(
            document,
            self.failure_audit.wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.session.finish_audited_access(
            AuditActionV1::ItemConflictMerge,
            Some(self.item_id),
            None,
            self.failure_audit.wall_time_ms,
            self.failure_audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

impl SecureNoteConflictMergePreparationV1 {
    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    /// Complete the user-authored secure-note merge and its atomic audit event.
    pub fn complete_audited(
        self,
        input: SecureNoteConflictMergeInputV1,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let document = match replacement_secure_note_document(
            &self.base,
            input,
            self.failure_audit.wall_time_ms,
        ) {
            Ok(document) => document,
            Err(error) => return self.publish_audited_failure(error, local_state_store),
        };
        let active = self.session.merge_item_conflict(
            document,
            self.failure_audit.wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.session.finish_audited_access(
            AuditActionV1::ItemConflictMerge,
            Some(self.item_id),
            None,
            self.failure_audit.wall_time_ms,
            self.failure_audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

impl CardConflictMergePreparationV1 {
    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    /// Complete the user-authored payment-card merge and its atomic audit event.
    pub fn complete_audited(
        self,
        input: CardConflictMergeInputV1,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let document =
            match replacement_card_document(&self.base, input, self.failure_audit.wall_time_ms) {
                Ok(document) => document,
                Err(error) => return self.publish_audited_failure(error, local_state_store),
            };
        let active = self.session.merge_item_conflict(
            document,
            self.failure_audit.wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.session.finish_audited_access(
            AuditActionV1::ItemConflictMerge,
            Some(self.item_id),
            None,
            self.failure_audit.wall_time_ms,
            self.failure_audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

fn replacement_card_document(
    current: &ItemDocument,
    input: CardConflictMergeInputV1,
    updated_at_ms: u64,
) -> Result<ItemDocument, ApplicationError> {
    let AnyRecord::Card(_) = current.payload() else {
        return Err(ApplicationError::InternalInvariant);
    };
    if !(8..=19).contains(&input.number.len())
        || !input.number.bytes().all(|byte| byte.is_ascii_digit())
        || !(3..=4).contains(&input.cvv.len())
        || !input.cvv.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(ApplicationError::InvalidInput);
    }
    let expiry_month = input
        .expiry_month
        .parse::<u8>()
        .map_err(|_| ApplicationError::InvalidInput)?;
    if !(1..=12).contains(&expiry_month) || expiry_month.to_string() != input.expiry_month.as_str()
    {
        return Err(ApplicationError::InvalidInput);
    }
    if input.expiry_year.len() != 4 || !input.expiry_year.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(ApplicationError::InvalidInput);
    }
    let expiry_year = input
        .expiry_year
        .parse::<u16>()
        .map_err(|_| ApplicationError::InvalidInput)?;
    if expiry_year == 0 {
        return Err(ApplicationError::InvalidInput);
    }
    ItemDocument::new(
        current.id(),
        current.schema().clone(),
        current.created_at_ms(),
        updated_at_ms.max(current.updated_at_ms()),
        current.favorite().clone(),
        current.collection_ids().clone(),
        current.tags().clone(),
        AnyRecord::Card(Card {
            title: input.title.into_inner(),
            holder: input.holder.into_inner(),
            number: input.number.into_inner(),
            expiry_month,
            expiry_year,
            cvv: input.cvv.into_inner(),
            billing_zip: input.billing_zip.map(Zeroizing::into_inner),
        }),
        current.attachments().clone(),
        current.attachment_manifests().clone(),
    )
    .map_err(|_| ApplicationError::InvalidInput)
}

impl ApiKeyConflictMergePreparationV1 {
    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    /// Complete the user-authored API-key merge and its atomic audit event.
    pub fn complete_audited(
        self,
        input: ApiKeyConflictMergeInputV1,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let document = match replacement_api_key_document(
            &self.base,
            input,
            self.failure_audit.wall_time_ms,
        ) {
            Ok(document) => document,
            Err(error) => return self.publish_audited_failure(error, local_state_store),
        };
        let active = self.session.merge_item_conflict(
            document,
            self.failure_audit.wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.session.finish_audited_access(
            AuditActionV1::ItemConflictMerge,
            Some(self.item_id),
            None,
            self.failure_audit.wall_time_ms,
            self.failure_audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

/// Split one already-bounded API-key scope line into its closed component list.
///
/// The line is authoritative exactly as typed: it is split only on commas, and
/// every component must already be trimmed. Rejecting untrimmed components
/// instead of silently trimming them keeps one scope line from denoting two
/// different records depending on who normalized it.
fn parse_api_key_scope_line(line: &str) -> Result<Vec<String>, ApplicationError> {
    if line.len() > MAX_API_KEY_SCOPE_LINE_BYTES {
        return Err(ApplicationError::InvalidInput);
    }
    if line.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = BTreeSet::new();
    let mut scopes: Vec<String> = Vec::new();
    for scope in line.split(',') {
        if scopes.len() == MAX_API_KEY_SCOPES
            || scope.is_empty()
            || scope.trim() != scope
            || scope.len() > MAX_API_KEY_SCOPE_BYTES
            || !seen.insert(scope)
        {
            // A rejected line is still authored user data. The components
            // accepted before the rejection are owned plaintext copies, and on
            // this path they never reach the zeroizing record that would wipe
            // them, so wipe them here rather than freeing them intact.
            scopes.iter_mut().for_each(Zeroize::zeroize);
            return Err(ApplicationError::InvalidInput);
        }
        scopes.push(scope.to_owned());
    }
    Ok(scopes)
}

/// Interpret one already-bounded API-key expiry line as optional Unix seconds.
///
/// An empty line means "no expiry". Anything else must be one canonical
/// unsigned decimal: no sign, no leading zero, and not zero itself, so a single
/// stored instant always has exactly one accepted spelling.
fn parse_api_key_expiry_line(line: &str) -> Result<Option<u64>, ApplicationError> {
    if line.is_empty() {
        return Ok(None);
    }
    if line.starts_with('0') || !line.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ApplicationError::InvalidInput);
    }
    let seconds = line
        .parse::<u64>()
        .map_err(|_| ApplicationError::InvalidInput)?;
    (seconds != 0)
        .then_some(Some(seconds))
        .ok_or(ApplicationError::InvalidInput)
}

fn replacement_api_key_document(
    current: &ItemDocument,
    input: ApiKeyConflictMergeInputV1,
    updated_at_ms: u64,
) -> Result<ItemDocument, ApplicationError> {
    let AnyRecord::ApiKey(_) = current.payload() else {
        return Err(ApplicationError::InternalInvariant);
    };
    let expires_at = parse_api_key_expiry_line(&input.expiry)?;
    // Parsed last so that on the success path the owned plaintext scope copies
    // are handed straight to the zeroizing record with no fallible step in
    // between; the parser wipes them itself when it rejects the line.
    let scopes = parse_api_key_scope_line(&input.scopes)?;
    ItemDocument::new(
        current.id(),
        current.schema().clone(),
        current.created_at_ms(),
        updated_at_ms.max(current.updated_at_ms()),
        current.favorite().clone(),
        current.collection_ids().clone(),
        current.tags().clone(),
        AnyRecord::ApiKey(ApiKey {
            label: input.label.into_inner(),
            service: input.service.into_inner(),
            token: input.token.into_inner(),
            scopes,
            expires_at,
        }),
        current.attachments().clone(),
        current.attachment_manifests().clone(),
    )
    .map_err(|_| ApplicationError::InvalidInput)
}

impl DatabaseCredentialConflictMergePreparationV1 {
    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    /// Complete the authored database-credential merge and its atomic event.
    pub fn complete_audited(
        self,
        input: DatabaseCredentialConflictMergeInputV1,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let document = match replacement_database_credential_document(
            &self.base,
            input,
            self.failure_audit.wall_time_ms,
        ) {
            Ok(document) => document,
            Err(error) => return self.publish_audited_failure(error, local_state_store),
        };
        let active = self.session.merge_item_conflict(
            document,
            self.failure_audit.wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.session.finish_audited_access(
            AuditActionV1::ItemConflictMerge,
            Some(self.item_id),
            None,
            self.failure_audit.wall_time_ms,
            self.failure_audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

/// Check one already-bounded database engine against its closed identifier
/// shape.
///
/// The identifier is provider neutral by construction: a lowercase ASCII letter
/// followed only by lowercase letters, digits, `-`, or `_`. Accepting exactly
/// one spelling per engine keeps `postgres`, `Postgres`, and `postgres ` from
/// denoting three different engines in the same vault, and the closed alphabet
/// leaves no room for a value that a later consumer might read as a URL scheme,
/// a path, or a driver argument.
fn validate_database_engine(engine: &str) -> Result<(), ApplicationError> {
    let mut bytes = engine.bytes();
    let Some(first) = bytes.next() else {
        return Err(ApplicationError::InvalidInput);
    };
    if engine.len() > MAX_DATABASE_ENGINE_BYTES
        || !first.is_ascii_lowercase()
        || !bytes
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
    {
        return Err(ApplicationError::InvalidInput);
    }
    Ok(())
}

/// Interpret one already-bounded database port line as a TCP port.
///
/// The line must be one canonical unsigned decimal in `1..=65535`: no sign, no
/// leading zero, and not zero itself, so a single stored port always has
/// exactly one accepted spelling.
fn parse_database_port_line(line: &str) -> Result<u16, ApplicationError> {
    if line.starts_with('0') || !line.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ApplicationError::InvalidInput);
    }
    let port = line
        .parse::<u16>()
        .map_err(|_| ApplicationError::InvalidInput)?;
    (port != 0)
        .then_some(port)
        .ok_or(ApplicationError::InvalidInput)
}

fn replacement_database_credential_document(
    current: &ItemDocument,
    input: DatabaseCredentialConflictMergeInputV1,
    updated_at_ms: u64,
) -> Result<ItemDocument, ApplicationError> {
    let AnyRecord::DatabaseCredential(_) = current.payload() else {
        return Err(ApplicationError::InternalInvariant);
    };
    validate_database_engine(&input.engine)?;
    let port = parse_database_port_line(&input.port)?;
    ItemDocument::new(
        current.id(),
        current.schema().clone(),
        current.created_at_ms(),
        updated_at_ms.max(current.updated_at_ms()),
        current.favorite().clone(),
        current.collection_ids().clone(),
        current.tags().clone(),
        AnyRecord::DatabaseCredential(DatabaseCredential {
            label: input.label.into_inner(),
            engine: input.engine.into_inner(),
            host: input.host.into_inner(),
            port,
            database: input.database.map(Zeroizing::into_inner),
            username: input.username.into_inner(),
            password: input.password.into_inner(),
            // An authored credential is static. VLT-PM28 already rules that a
            // locally typed credential has no lease, and carrying a base
            // candidate's lease forward would attach dynamic-issuance state to
            // a secret that no issuer ever vouched for.
            lease_id: None,
            expires_at: None,
        }),
        current.attachments().clone(),
        current.attachment_manifests().clone(),
    )
    .map_err(|_| ApplicationError::InvalidInput)
}

impl TotpConflictMergePreparationV1 {
    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    /// Complete the authored TOTP merge and its atomic event.
    pub fn complete_audited(
        self,
        input: TotpConflictMergeInputV1,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let document =
            match replacement_totp_document(&self.base, input, self.failure_audit.wall_time_ms) {
                Ok(document) => document,
                Err(error) => return self.publish_audited_failure(error, local_state_store),
            };
        let active = self.session.merge_item_conflict(
            document,
            self.failure_audit.wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.session.finish_audited_access(
            AuditActionV1::ItemConflictMerge,
            Some(self.item_id),
            None,
            self.failure_audit.wall_time_ms,
            self.failure_audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

/// Check one already-bounded TOTP algorithm line against its closed set.
///
/// The three names are the only HMAC constructions RFC 6238 defines for TOTP,
/// and they are accepted in exactly one spelling each so that `SHA1` and `sha1`
/// cannot denote two different records in the same vault.
fn validate_totp_algorithm(line: &str) -> Result<(), ApplicationError> {
    matches!(line, "SHA1" | "SHA256" | "SHA512")
        .then_some(())
        .ok_or(ApplicationError::InvalidInput)
}

/// Interpret one already-bounded TOTP digit-count line.
///
/// Six and eight are the only widths interoperable authenticators emit. The
/// record schema itself admits `4..=10`, so this narrower closed set is the
/// authored form's own rule, matching `VLT-PM29-cli-totp-create.md`.
fn parse_totp_digits_line(line: &str) -> Result<u8, ApplicationError> {
    match line {
        "6" => Ok(6),
        "8" => Ok(8),
        _ => Err(ApplicationError::InvalidInput),
    }
}

/// Interpret one already-bounded TOTP period line as a time step in seconds.
///
/// The line must be one canonical unsigned decimal in `1..=3600`: no sign, no
/// leading zero, and not zero itself, so a single stored period always has
/// exactly one accepted spelling.
fn parse_totp_period_line(line: &str) -> Result<u32, ApplicationError> {
    if line.starts_with('0') || !line.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ApplicationError::InvalidInput);
    }
    let period = line
        .parse::<u32>()
        .map_err(|_| ApplicationError::InvalidInput)?;
    (period != 0 && period <= MAX_TOTP_PERIOD_SECONDS)
        .then_some(period)
        .ok_or(ApplicationError::InvalidInput)
}

/// Decode one already-bounded TOTP seed line from canonical unpadded Base32.
///
/// Base32 packs five bits per character, so eight characters carry five bytes:
///
/// ```text
///   characters  J  B  S  W  Y  3  D  P
///   5-bit       01001 00001 11001 10110 11000 11011 00011 01111
///   8-bit       01001000 01110011 01101100 01101000 11011001 111
///   bytes       'H'      's'      'l'      'h'      0xd9     ^^^ 3 unused bits
/// ```
///
/// The three bits left over at the end must be zero: a nonzero remainder means
/// the line could not have been produced by encoding any byte string, so it is
/// not a spelling of a seed at all. Re-encoding the decoded bytes and requiring
/// the exact typed line back enforces the same one-spelling-per-seed rule the
/// rest of this module applies to ports, expiries, and engines — it rejects
/// lowercase, `=` padding, and impossible lengths in one comparison.
///
/// The output accumulates into a wipe-on-drop buffer sized so that it never
/// reallocates: `n` Base32 characters decode to exactly `n * 5 / 8` bytes, so a
/// rejected line can leave no intact copy of a partially decoded seed behind in
/// a stale allocation. The five-bit bit accumulator is wiped on every exit for
/// the same reason.
fn decode_totp_secret_line(line: &str) -> Result<Zeroizing<Vec<u8>>, ApplicationError> {
    if line.is_empty() || line.len() > MAX_TOTP_SECRET_BASE32_CHARS {
        return Err(ApplicationError::InvalidInput);
    }
    let mut output = Zeroizing::new(Vec::with_capacity(line.len() * 5 / 8));
    let mut buffer = 0_u16;
    let mut bits = 0_u8;
    for byte in line.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'2'..=b'7' => byte - b'2' + 26,
            _ => {
                buffer.zeroize();
                bits.zeroize();
                return Err(ApplicationError::InvalidInput);
            }
        };
        buffer = (buffer << 5) | u16::from(digit);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push((buffer >> bits) as u8);
            buffer &= (1_u16 << bits) - 1;
        }
    }
    let rejected = output.is_empty()
        || (bits != 0 && buffer != 0)
        || encode_totp_secret_base32(&output).as_str() != line;
    buffer.zeroize();
    bits.zeroize();
    if rejected {
        return Err(ApplicationError::InvalidInput);
    }
    Ok(output)
}

/// Re-encode decoded seed bytes as canonical unpadded RFC 4648 Base32.
///
/// This exists only to decide canonicality inside
/// [`decode_totp_secret_line`], so its result is a wipe-on-drop buffer that
/// never leaves the comparison.
fn encode_totp_secret_base32(value: &[u8]) -> Zeroizing<String> {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut output = Zeroizing::new(String::with_capacity((value.len() * 8).div_ceil(5)));
    let mut buffer = 0_u16;
    let mut bits = 0_u8;
    for byte in value {
        buffer = (buffer << 8) | u16::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            output.push(ALPHABET[((buffer >> bits) & 0x1f) as usize] as char);
            buffer &= (1_u16 << bits) - 1;
        }
    }
    if bits != 0 {
        output.push(ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize] as char);
    }
    buffer.zeroize();
    bits.zeroize();
    output
}

fn replacement_totp_document(
    current: &ItemDocument,
    input: TotpConflictMergeInputV1,
    updated_at_ms: u64,
) -> Result<ItemDocument, ApplicationError> {
    let AnyRecord::TotpSeed(_) = current.payload() else {
        return Err(ApplicationError::InternalInvariant);
    };
    validate_totp_algorithm(&input.algorithm)?;
    let digits = parse_totp_digits_line(&input.digits)?;
    let period = parse_totp_period_line(&input.period)?;
    // Decoded last so that on the success path the owned seed bytes are handed
    // straight to the zeroizing record with no fallible step in between; on
    // every rejection path the wipe-on-drop buffer is dropped instead.
    let secret = decode_totp_secret_line(&input.secret)?;
    ItemDocument::new(
        current.id(),
        current.schema().clone(),
        current.created_at_ms(),
        updated_at_ms.max(current.updated_at_ms()),
        current.favorite().clone(),
        current.collection_ids().clone(),
        current.tags().clone(),
        // Every `TOTP_SEED_V1` field is authored by this form. Unlike the
        // database credential of VLT-PM37, the schema has no lease or other
        // issuance-only attribute, so nothing is inherited from the base
        // candidate and nothing resets to a static default.
        AnyRecord::TotpSeed(TotpSeed {
            label: input.label.into_inner(),
            issuer: input.issuer.map(Zeroizing::into_inner),
            secret: secret.into_inner(),
            algorithm: input.algorithm.into_inner(),
            digits,
            period,
        }),
        current.attachments().clone(),
        current.attachment_manifests().clone(),
    )
    .map_err(|_| ApplicationError::InvalidInput)
}

impl OpaqueConflictMergePreparationV1 {
    /// Record a host-side prompt or entropy failure before exposing it.
    pub fn record_audited_host_failure(
        self,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let audited =
            self.publish_audited_failure(ApplicationError::InvalidInput, local_state_store)?;
        Ok(audited.into_parts().0)
    }

    /// Complete the authored opaque-record merge and its atomic event.
    pub fn complete_audited(
        self,
        input: OpaqueConflictMergeInputV1,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        let document =
            match replacement_opaque_document(&self.base, input, self.failure_audit.wall_time_ms) {
                Ok(document) => document,
                Err(error) => return self.publish_audited_failure(error, local_state_store),
            };
        let active = self.session.merge_item_conflict(
            document,
            self.failure_audit.wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
    }

    fn publish_audited_failure(
        self,
        error: ApplicationError,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.session.finish_audited_access(
            AuditActionV1::ItemConflictMerge,
            Some(self.item_id),
            None,
            self.failure_audit.wall_time_ms,
            self.failure_audit.randomness,
            local_state_store,
            Err(error),
        )
    }
}

/// Decode one already-bounded opaque-record payload line from lowercase hex.
///
/// Hexadecimal is the transport for this ceremony because an opaque payload is
/// arbitrary binary — canonical CBOR of a schema this product cannot read — and
/// a terminal line has to carry it losslessly. Two characters spell one byte:
///
/// ```text
///   characters  a  1  0  0  4  2
///   nibbles     1010 0001 0000 0000 0100 0010
///   bytes       0xa1      0x00      0x42
/// ```
///
/// Requiring lowercase and an even length makes the encoding canonical by
/// construction: every byte string has exactly one spelling, so unlike the
/// Base32 of `decode_totp_secret_line` there are no unused trailing bits to
/// check and no re-encode comparison to make. Canonicality still has to be
/// decided one level down, for the CBOR these bytes spell, and
/// [`canonical_opaque_payload`] does that.
///
/// The output accumulates into a wipe-on-drop buffer sized so that it never
/// reallocates — `n` hex characters decode to exactly `n / 2` bytes — so a
/// rejected line can leave no intact copy of a partially decoded payload behind
/// in a stale allocation. The pending high nibble is wiped on every exit for the
/// same reason.
fn decode_opaque_payload_line(line: &str) -> Result<Zeroizing<Vec<u8>>, ApplicationError> {
    if line.is_empty() || line.len() > MAX_OPAQUE_PAYLOAD_HEX_CHARS || !line.len().is_multiple_of(2)
    {
        return Err(ApplicationError::InvalidInput);
    }
    let mut output = Zeroizing::new(Vec::with_capacity(line.len() / 2));
    let mut high = 0_u8;
    let mut have_high = false;
    for byte in line.bytes() {
        let nibble = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => {
                high.zeroize();
                return Err(ApplicationError::InvalidInput);
            }
        };
        if have_high {
            output.push((high << 4) | nibble);
            have_high = false;
        } else {
            high = nibble;
            have_high = true;
        }
    }
    // The even-length check above already guarantees this, but stating it as a
    // fact the reader can check keeps the invariant local to the loop it
    // constrains.
    debug_assert!(!have_high, "an even-length line leaves no pending nibble");
    high.zeroize();
    Ok(output)
}

/// Require that decoded payload bytes are already canonical CBOR under one
/// inherited content type, and return them back as the accepted payload.
///
/// The check is a round trip through the same two functions the storage codec
/// uses: `encode_opaque` wraps the typed bytes in the base's content type,
/// which rejects anything that is not decodable CBOR or that carries trailing
/// bytes, and `decode_record` returns the canonical re-encoding of what was
/// wrapped. Requiring that re-encoding to equal the typed bytes is what makes
/// one stored payload have exactly one accepted spelling, and it is also the
/// property the codec needs, since the codec will re-encode this value again
/// every time the revision is sealed.
///
/// A round trip that does not come back as an opaque record means the content
/// type was one of the six first-party schemas, which cannot happen for a base
/// that decoded as opaque in the first place. Refusing it anyway makes it
/// structurally impossible to author a first-party record — a login, say —
/// through the one command that performs no schema validation.
fn canonical_opaque_payload(
    content_type: &str,
    typed: &[u8],
) -> Result<Zeroizing<Vec<u8>>, ApplicationError> {
    let wire = Zeroizing::new(
        encode_opaque(content_type, typed).map_err(|_| ApplicationError::InvalidInput)?,
    );
    let mut round_tripped = decode_record(&wire).map_err(|_| ApplicationError::InvalidInput)?;
    // The payload is moved out into wipe-on-drop ownership before anything can
    // return, and whatever remains — including a wrong-variant record's secret
    // fields on the refused path — is wiped unconditionally.
    let accepted = match &mut round_tripped {
        AnyRecord::Opaque {
            content_type: round_tripped_type,
            payload_bytes,
        } if round_tripped_type == content_type => {
            Some(Zeroizing::new(core::mem::take(payload_bytes)))
        }
        _ => None,
    };
    round_tripped.zeroize();
    let accepted = accepted.ok_or(ApplicationError::InternalInvariant)?;
    if accepted.as_slice() != typed {
        return Err(ApplicationError::InvalidInput);
    }
    Ok(accepted)
}

fn replacement_opaque_document(
    current: &ItemDocument,
    input: OpaqueConflictMergeInputV1,
    updated_at_ms: u64,
) -> Result<ItemDocument, ApplicationError> {
    let AnyRecord::Opaque { content_type, .. } = current.payload() else {
        return Err(ApplicationError::InternalInvariant);
    };
    let typed = decode_opaque_payload_line(&input.payload)?;
    let payload_bytes = canonical_opaque_payload(content_type, &typed)?;
    ItemDocument::new(
        current.id(),
        current.schema().clone(),
        current.created_at_ms(),
        updated_at_ms.max(current.updated_at_ms()),
        current.favorite().clone(),
        current.collection_ids().clone(),
        current.tags().clone(),
        // The content type is inherited from the base rather than authored. An
        // item's schema is immutable across its whole history: the document
        // validator requires the record's content type to equal the document
        // schema, and `merge_item_conflict` requires that schema to equal every
        // retained live candidate's. Exactly one field of this record is
        // therefore authored, which is the mirror image of VLT-PM38's TOTP
        // merge, where every field was.
        AnyRecord::Opaque {
            content_type: content_type.clone(),
            payload_bytes: payload_bytes.into_inner(),
        },
        current.attachments().clone(),
        current.attachment_manifests().clone(),
    )
    .map_err(|_| ApplicationError::InvalidInput)
}

fn replacement_secure_note_document(
    current: &ItemDocument,
    input: SecureNoteConflictMergeInputV1,
    updated_at_ms: u64,
) -> Result<ItemDocument, ApplicationError> {
    let AnyRecord::SecureNote(_) = current.payload() else {
        return Err(ApplicationError::InternalInvariant);
    };
    ItemDocument::new(
        current.id(),
        current.schema().clone(),
        current.created_at_ms(),
        updated_at_ms.max(current.updated_at_ms()),
        current.favorite().clone(),
        current.collection_ids().clone(),
        current.tags().clone(),
        AnyRecord::SecureNote(SecureNote {
            title: input.title.into_inner(),
            body: input.body.into_inner(),
        }),
        current.attachments().clone(),
        current.attachment_manifests().clone(),
    )
    .map_err(|_| ApplicationError::InvalidInput)
}

/// One secret-free historical item revision projection.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemHistoryViewV1 {
    revision_id: RevisionId,
    redacted_item: Option<RedactedItemView>,
    causal_parent_count: usize,
    advisory_time_ms: u64,
}

impl ItemHistoryViewV1 {
    fn from_candidate(candidate: &ItemCandidate) -> Result<Self, ApplicationError> {
        let (redacted_item, advisory_time_ms) = match candidate.state() {
            ItemState::Live(document) => (
                Some(
                    RedactedItemView::from_document(document)
                        .map_err(|_| ApplicationError::InternalInvariant)?,
                ),
                document.updated_at_ms(),
            ),
            ItemState::Tombstone(tombstone) => (None, tombstone.deleted_at_ms),
        };
        Ok(Self {
            revision_id: candidate.revision_id(),
            redacted_item,
            causal_parent_count: candidate.causal_parents().len(),
            advisory_time_ms,
        })
    }

    /// Return the exact encrypted revision object identity.
    pub const fn revision_id(&self) -> RevisionId {
        self.revision_id
    }

    /// Borrow safe live metadata, or `None` when this revision is a tombstone.
    pub const fn redacted_item(&self) -> Option<&RedactedItemView> {
        self.redacted_item.as_ref()
    }

    /// Return whether this historical revision is a deletion marker.
    pub const fn is_deleted(&self) -> bool {
        self.redacted_item.is_none()
    }

    /// Return the number of direct causal parents named by this revision.
    pub const fn causal_parent_count(&self) -> usize {
        self.causal_parent_count
    }

    /// Return the document-update or tombstone-deletion advisory time.
    pub const fn advisory_time_ms(&self) -> u64 {
        self.advisory_time_ms
    }
}

impl Debug for ItemHistoryViewV1 {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ItemHistoryViewV1")
            .field("revision_id", &"<redacted>")
            .field("is_deleted", &self.is_deleted())
            .field("causal_parent_count", &self.causal_parent_count)
            .field("advisory_time_ms", &self.advisory_time_ms)
            .finish_non_exhaustive()
    }
}

struct CurrentCatalogV1 {
    items: BTreeMap<ItemId, Vec<ItemCandidate>>,
    candidate_count: usize,
}

impl CurrentCatalogV1 {
    fn item_count(&self) -> usize {
        self.items.len()
    }

    const fn candidate_count(&self) -> usize {
        self.candidate_count
    }

    fn conflicted_item_count(&self) -> usize {
        self.items
            .values()
            .filter(|candidates| candidates.len() > 1)
            .count()
    }
}

/// One authenticated active-vault session with live keys and a verified
/// repository view.
///
/// Dropping the session wipes its application keys and owner/device secrets.
/// The repository owns a separate wipe-on-drop verifier key set.
pub struct UnlockedVaultV1 {
    active: ActiveStateV1,
    report: OpenReport,
    current_catalog: CurrentCatalogV1,
    search: SearchProjectionV1,
    _keys: V1Keys,
    _local_secret: LocalSecretV1,
    _repository: Box<dyn ApplicationRepository>,
}

impl UnlockedVaultV1 {
    pub(crate) const fn active_state(&self) -> &ActiveStateV1 {
        &self.active
    }

    pub(crate) const fn bootstrap_locator(&self) -> BootstrapLocator {
        self.active.bootstrap_locator()
    }

    /// Return the authenticated vault identity.
    pub const fn vault_id(&self) -> VaultId {
        self.active.vault_id()
    }

    /// Return the authenticated local device identity.
    pub const fn device_id(&self) -> DeviceId {
        self.active.device_id()
    }

    /// Borrow the durable local head pins used to anchor this open.
    pub const fn local_pins(&self) -> &PinnedHeads {
        self.active.pinned_heads()
    }

    /// Return whether this vault has entered its durable operation-audit epoch.
    pub const fn audit_enabled(&self) -> bool {
        self.active.audit_event_head().is_some()
    }

    /// Begin the durable signed operation-audit epoch for a pre-audit vault.
    ///
    /// The unlocked session is consumed and the successful genesis event is
    /// published through the crash-resumable audit-only journal before the
    /// next owner state is returned. An already activated vault fails closed.
    /// Hosts must expose this transition only after all authenticated access
    /// and mutation paths can continue the epoch or fail closed.
    pub fn activate_audit_epoch(
        self,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        activate_audit_epoch(
            &self.active,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Borrow the complete payload-free verified repository report.
    pub const fn open_report(&self) -> &OpenReport {
        &self.report
    }

    /// Return the number of distinct current item identities without exposing
    /// any identity or item metadata.
    pub fn item_count(&self) -> usize {
        self.current_catalog.item_count()
    }

    /// Return the number of retained current revision candidates across all
    /// items. A value larger than [`Self::item_count`] indicates conflicts.
    pub const fn candidate_count(&self) -> usize {
        self.current_catalog.candidate_count()
    }

    /// Return how many current items retain more than one revision candidate.
    pub fn conflicted_item_count(&self) -> usize {
        self.current_catalog.conflicted_item_count()
    }

    /// Return how many current live revisions hold at least one attachment.
    ///
    /// An aggregate count and nothing else — no identity, no name, no size —
    /// which is what VLT-PM00 §20 permits a host to observe. It exists for one
    /// caller: a portable export has to be able to say that it did not carry
    /// something. VLT-PM47 §8.3 records why attachments do not travel, and a
    /// backup that quietly is not one is the failure this count prevents.
    pub fn attachment_bearing_item_count(&self) -> usize {
        self.current_catalog
            .items
            .values()
            .filter(|candidates| {
                candidates.iter().any(|candidate| {
                    matches!(candidate.state(), ItemState::Live(document)
                        if !document.attachments().is_empty())
                })
            })
            .count()
    }

    /// Re-verify the complete reachable vault and return aggregate counts.
    ///
    /// This repeats repository discovery relative to durable local pins,
    /// checks the local writer counter/catalog anchor, walks complete verified
    /// ancestry from every head, and decrypts every distinct catalog and
    /// catalog-referenced revision. It returns no identities or item metadata.
    pub fn audit_verify(&self) -> Result<crate::AuditVerificationV1, ApplicationError> {
        crate::audit::audit_verify(&self.active, &self._keys, self._repository.as_ref())
    }

    /// Re-verify the complete reachable vault and release its aggregate report
    /// only after the verification-access event and next owner state are
    /// durable.
    ///
    /// A verification failure is recorded as a failed authenticated attempt
    /// when the repository remains able to publish the event. Publication
    /// failure supersedes and withholds both the report and original error.
    pub fn audited_verify(
        self,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<crate::AuditVerificationV1>, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = self.audit_verify();
        self.finish_audited_access(
            AuditActionV1::VaultVerify,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Return newest-first redacted audit history after logging this access.
    ///
    /// The limit must be between one and
    /// [`crate::MAX_AUDIT_HISTORY_LIMIT`], inclusive. The session is consumed
    /// and a successful vault-scoped `AuditRead` event is made durable first.
    /// The application then re-verifies and projects the complete chain from
    /// that newly advanced owner state, so the returned bounded view includes
    /// the event that authorized it without recursively auditing itself.
    pub fn audited_audit_history(
        self,
        limit: usize,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Vec<crate::AuditEventViewV1>>, ApplicationError> {
        self.require_audit_epoch()?;
        if limit == 0 || limit > crate::MAX_AUDIT_HISTORY_LIMIT {
            return Err(ApplicationError::BoundExceeded);
        }
        let active = publish_audited_access(
            &self.active,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            AuditActionV1::AuditRead,
            AuditOutcomeV1::Succeeded,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
        )?;
        let operation =
            crate::audit::audit_history(&active, &self._keys, self._repository.as_ref(), limit);
        Ok(crate::AuditedAccessResultV1::new(active, operation))
    }

    /// Return one redacted event selected by trace after logging this access.
    ///
    /// The successful `AuditRead` access event is published before the exact
    /// newly advanced chain is re-verified. `None` is a successful redacted
    /// lookup with no matching trace. The returned view never contains vault,
    /// device, repository, provider, path, signature, or secret payload data.
    pub fn audited_audit_event(
        self,
        trace_id: OperationId,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Option<crate::AuditEventViewV1>>, ApplicationError>
    {
        self.require_audit_epoch()?;
        let active = publish_audited_access(
            &self.active,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            AuditActionV1::AuditRead,
            AuditOutcomeV1::Succeeded,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
        )?;
        let operation =
            crate::audit::audit_event(&active, &self._keys, self._repository.as_ref(), trace_id);
        Ok(crate::AuditedAccessResultV1::new(active, operation))
    }

    /// Build one canonical authenticated encrypted snapshot for host persistence.
    ///
    /// The passphrase must be collected separately from the live vault
    /// passphrase. The host supplies fresh salt/nonce randomness and chooses the
    /// destination only after this method returns. Every current live,
    /// tombstone, and conflicted candidate is included; local private state,
    /// provider credentials, pins, and search projections are excluded.
    ///
    /// Fails the whole export, unmodified, leaving the vault untouched, the
    /// instant one current candidate cannot be re-encoded (`BoundExceeded`)
    /// — the original, still-default behavior this method has always had.
    /// [`Self::export_portable_with_passphrase_best_effort`] is the new,
    /// explicit, opt-in alternative that continues past such a candidate
    /// instead (VLT-PM05 §13.9).
    pub fn export_portable_with_passphrase(
        &self,
        exact_bootstrap: &[u8],
        passphrase: Zeroizing<Vec<u8>>,
        policy: crate::PortableExportPolicyV1,
        randomness: crate::PortableExportRandomnessV1,
    ) -> Result<crate::PortableExportArtifactV1, ApplicationError> {
        crate::export::export_portable_with_passphrase(
            &self.current_catalog.items,
            &self.active,
            exact_bootstrap,
            passphrase,
            policy,
            randomness,
            crate::PortableExportCompletenessV1::Strict,
        )
        .map(crate::PortableExportOutcomeV1::into_artifact)
    }

    /// Build one canonical authenticated encrypted snapshot, excluding any
    /// item this build cannot re-encode instead of failing the whole export.
    ///
    /// VLT-PM05 §13.9. This is the explicit, opt-in answer to "one poisoned
    /// record blocks the whole export" (VLT-PM05 §13.2): an item whose
    /// current candidate set includes one candidate too large, or otherwise
    /// unable, to re-encode is left out of the snapshot in its entirety and
    /// named in the returned outcome's `excluded_item_ids`; every other item
    /// still exports normally. Nothing about the *vault* changes — this is
    /// exactly as read-only as [`Self::export_portable_with_passphrase`],
    /// which remains the default an operator gets without asking for this
    /// one by name, so a caller who does not know about this method sees no
    /// behavior change at all.
    pub fn export_portable_with_passphrase_best_effort(
        &self,
        exact_bootstrap: &[u8],
        passphrase: Zeroizing<Vec<u8>>,
        policy: crate::PortableExportPolicyV1,
        randomness: crate::PortableExportRandomnessV1,
    ) -> Result<crate::PortableExportOutcomeV1, ApplicationError> {
        crate::export::export_portable_with_passphrase(
            &self.current_catalog.items,
            &self.active,
            exact_bootstrap,
            passphrase,
            policy,
            randomness,
            crate::PortableExportCompletenessV1::BestEffort,
        )
    }

    /// Build and release one encrypted portable artifact only after its export
    /// access event and next owner state are durable.
    ///
    /// The separately collected passphrase and export randomness retain their
    /// existing owned wipe-on-drop behavior. Invalid export inputs are audited
    /// as failed attempts; audit-publication failure withholds the encrypted
    /// artifact and original operation error.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_export_portable_with_passphrase(
        self,
        exact_bootstrap: &[u8],
        passphrase: Zeroizing<Vec<u8>>,
        policy: crate::PortableExportPolicyV1,
        export_randomness: crate::PortableExportRandomnessV1,
        wall_time_ms: u64,
        audit_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<crate::PortableExportArtifactV1>, ApplicationError>
    {
        self.require_audit_epoch()?;
        let operation = self.export_portable_with_passphrase(
            exact_bootstrap,
            passphrase,
            policy,
            export_randomness,
        );
        self.finish_audited_access(
            AuditActionV1::PortableExport,
            None,
            None,
            wall_time_ms,
            audit_randomness,
            local_state_store,
            operation,
        )
    }

    /// The [`Self::export_portable_with_passphrase_best_effort`] counterpart
    /// of [`Self::audited_export_portable_with_passphrase`].
    ///
    /// Reuses the identical `PortableExport` audit action — this is the same
    /// user-visible operation, only with a different completeness policy, so
    /// VLT-PM49 §4's "no new audit event kind for a new completion mode"
    /// precedent applies here too.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_export_portable_with_passphrase_best_effort(
        self,
        exact_bootstrap: &[u8],
        passphrase: Zeroizing<Vec<u8>>,
        policy: crate::PortableExportPolicyV1,
        export_randomness: crate::PortableExportRandomnessV1,
        wall_time_ms: u64,
        audit_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<crate::PortableExportOutcomeV1>, ApplicationError>
    {
        self.require_audit_epoch()?;
        let operation = self.export_portable_with_passphrase_best_effort(
            exact_bootstrap,
            passphrase,
            policy,
            export_randomness,
        );
        self.finish_audited_access(
            AuditActionV1::PortableExport,
            None,
            None,
            wall_time_ms,
            audit_randomness,
            local_state_store,
            operation,
        )
    }

    /// Durably record a host-side portable-export input failure.
    ///
    /// The caller reserves the wall time and complete audit randomness before
    /// authentication, then uses this boundary if later collection of the
    /// distinct export passphrase fails. No partial passphrase or destination
    /// crosses into the event. The session is consumed and the closed failure
    /// becomes observable only after its audit-only commit is durable.
    pub fn record_audited_portable_export_host_failure(
        self,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.require_audit_epoch()?;
        let audited = self.finish_audited_access(
            AuditActionV1::PortableExport,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            Err::<(), _>(ApplicationError::InvalidInput),
        )?;
        Ok(audited.into_parts().0)
    }

    /// Re-wrap the vault root key under a newly collected master passphrase.
    ///
    /// VLT-PM43. This is the whole of §14.8's "password rotation rewraps the
    /// VRK without re-encrypting every item body": it reads no item, opens no
    /// catalog, and publishes no repository object. It replaces one 32-byte
    /// ciphertext in one signed bootstrap record and moves the owner state's
    /// pin to it.
    ///
    /// The session is consumed because its `bootstrap_id` pin is stale the
    /// moment the rotation is durable. Its *keys* remain perfectly valid — the
    /// root key did not change — which is exactly why the operation is
    /// constant-time in the size of the vault.
    ///
    /// `current_passphrase` must be the one this session was opened with; see
    /// [`crate::prepare_passphrase_rotation`] for why it is collected again
    /// rather than retained. A vault whose audit epoch is active must use
    /// [`Self::audited_rotate_passphrase`] instead, so that the event is
    /// durable before the effect.
    #[allow(clippy::too_many_arguments)]
    pub fn rotate_passphrase(
        self,
        exact_bootstrap: &[u8],
        current_passphrase: &Zeroizing<Vec<u8>>,
        new_passphrase: &Zeroizing<Vec<u8>>,
        policy: crate::PassphraseRotationPolicyV1,
        randomness: crate::PassphraseRotationRandomnessV1,
        local_state_store: &dyn LocalStateStore,
        bootstrap_store: &dyn BootstrapStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let prepared = crate::rotate::prepare_passphrase_rotation(
            &self.active,
            exact_bootstrap,
            current_passphrase,
            new_passphrase,
            policy,
            &randomness,
            &self._local_secret,
        )?;
        crate::rotate::commit_passphrase_rotation(
            &self.active,
            prepared,
            local_state_store,
            bootstrap_store,
        )
    }

    /// Rotate the master passphrase only after the rotation event is durable.
    ///
    /// # Ordering
    ///
    /// ```text
    ///   prepare (pure)  ──▶  publish audit event  ──▶  durable rotation
    /// ```
    ///
    /// The audit event is published *before* the effect, per VLT-PM00 §3.9, and
    /// through the same crash-resumable audit-only journal every other audited
    /// ceremony uses. A preparation failure — a mismatched root key, an
    /// out-of-bounds Argon2id policy — is recorded as a failed attempt and then
    /// returned. An audit-publication failure supersedes and withholds the
    /// original error, because an unaudited rotation is worse than a reported
    /// one.
    ///
    /// The audit publication advances the owner state, so the durable rotation
    /// below is committed against *that* state rather than the one this session
    /// was opened with. [`crate::PreparedPassphraseRotationV1`] carries no
    /// owner state precisely so that this rebasing needs no special handling.
    ///
    /// The event carries no item, revision, salt, KDF parameter, generation
    /// number, or bootstrap identifier.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_rotate_passphrase(
        self,
        exact_bootstrap: &[u8],
        current_passphrase: &Zeroizing<Vec<u8>>,
        new_passphrase: &Zeroizing<Vec<u8>>,
        policy: crate::PassphraseRotationPolicyV1,
        randomness: crate::PassphraseRotationRandomnessV1,
        wall_time_ms: u64,
        audit_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
        bootstrap_store: &dyn BootstrapStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.require_audit_epoch()?;
        let prepared = crate::rotate::prepare_passphrase_rotation(
            &self.active,
            exact_bootstrap,
            current_passphrase,
            new_passphrase,
            policy,
            &randomness,
            &self._local_secret,
        );
        let (audited_active, prepared) = self
            .finish_audited_access(
                AuditActionV1::PassphraseRotate,
                None,
                None,
                wall_time_ms,
                audit_randomness,
                local_state_store,
                prepared,
            )?
            .into_parts();
        crate::rotate::commit_passphrase_rotation(
            &audited_active,
            prepared?,
            local_state_store,
            bootstrap_store,
        )
    }

    /// Durably record a host-side passphrase-rotation input failure.
    ///
    /// The caller reserves the wall time and complete audit randomness before
    /// authentication, then uses this boundary if collecting or confirming the
    /// new passphrase fails outside the application. No partial passphrase and
    /// no confirmation state crosses into the event.
    pub fn record_audited_passphrase_rotation_host_failure(
        self,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.require_audit_epoch()?;
        let audited = self.finish_audited_access(
            AuditActionV1::PassphraseRotate,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            Err::<(), _>(ApplicationError::InvalidInput),
        )?;
        Ok(audited.into_parts().0)
    }

    /// Durably record a host-side portable-import input failure.
    ///
    /// This boundary is used after an active-epoch target unlock when artifact
    /// reading, passphrase collection, no-write opening, or entropy collection
    /// fails outside the application. No source path, artifact bytes, partial
    /// passphrase, or target item identity enters the itemless event.
    pub fn record_audited_portable_import_host_failure(
        self,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.require_audit_epoch()?;
        let audited = self.finish_audited_access(
            AuditActionV1::PortableImport,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            Err::<(), _>(ApplicationError::InvalidInput),
        )?;
        Ok(audited.into_parts().0)
    }

    /// Durably record a host-side portable-restore verification input failure.
    ///
    /// This boundary is used after an active-epoch target unlock when artifact
    /// reading, passphrase collection, no-write opening, or expectation
    /// preparation fails outside the target comparison. No source path,
    /// artifact bytes, partial passphrase, target identity, or mismatch detail
    /// enters the itemless event.
    pub fn record_audited_portable_restore_verify_host_failure(
        self,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.require_audit_epoch()?;
        let audited = self.finish_audited_access(
            AuditActionV1::PortableRestoreVerify,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            Err::<(), _>(ApplicationError::InvalidInput),
        )?;
        Ok(audited.into_parts().0)
    }

    /// Run authenticated low-resolution diagnostics and release the coarse
    /// report only after its access event and next owner state are durable.
    ///
    /// Diagnostic health is report data rather than operation failure: a
    /// completed diagnostic is a successful access even when its coarse state
    /// reports an unavailable or unhealthy dependency. If audit publication
    /// fails, no diagnostic report is released.
    pub fn audited_doctor(
        self,
        local_state_store: &dyn LocalStateStore,
        bootstrap_store: &dyn BootstrapStore,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
    ) -> Result<crate::AuditedAccessResultV1<crate::VaultDoctorReportV1>, ApplicationError> {
        self.require_audit_epoch()?;
        let access = crate::VaultAccessV1::Unlocked(Box::new(self));
        let report = access.doctor(local_state_store, bootstrap_store);
        let session = access
            .into_unlocked()
            .map_err(|_| ApplicationError::InternalInvariant)?;
        session.finish_audited_access(
            AuditActionV1::VaultDiagnose,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            Ok(report),
        )
    }

    /// Consume an authenticated portable snapshot into this untouched target
    /// vault and return the resulting durable active owner state.
    ///
    /// The target must still be the empty generation-zero vault. Every source
    /// item and retained live, tombstone, or conflicted candidate receives a
    /// new target item/revision/object identity and is encrypted by the target
    /// vault's independent keys. Source causal-parent identities are not
    /// copied. The complete import is one crash-resumable publication, and the
    /// session, opaque snapshot, and owned randomness are consumed on every
    /// return path.
    pub fn import_opened_portable_snapshot(
        self,
        snapshot: crate::OpenedPortableSnapshotV1,
        wall_time_ms: u64,
        randomness: PortableImportRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        import_opened_portable_snapshot(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            snapshot,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Atomically import an opened snapshot or publish its failed target-side attempt.
    ///
    /// Success uses the mutation's own `PortableImport` event in the same
    /// repository publication as every re-identified candidate. A target
    /// precondition, identity, bound, or repository-preparation failure instead
    /// advances the audit-only chain before the closed error is returned.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_import_opened_portable_snapshot(
        self,
        snapshot: crate::OpenedPortableSnapshotV1,
        wall_time_ms: u64,
        import_randomness: PortableImportRandomnessV1,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = import_opened_portable_snapshot(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            snapshot,
            wall_time_ms,
            import_randomness,
            local_state_store,
        );
        match operation {
            Ok(active) => Ok(active),
            Err(error) => {
                self.finish_audited_access(
                    AuditActionV1::PortableImport,
                    None,
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err::<(), _>(error),
                )?
                .into_operation()?;
                Err(ApplicationError::InternalInvariant)
            }
        }
    }

    /// Independently compare a reopened target with its authenticated source semantics.
    ///
    /// The expectation is opaque to hosts and normalizes only identities that
    /// cross-vault import must replace. Match or mismatch publishes a dedicated
    /// itemless audit event before the aggregate report or closed error can be
    /// observed. Source/target identity overlap, retained causal parents, and
    /// any schema, timestamp, deletion, grouping, CRDT, or record-value change
    /// fail with the same integrity class.
    pub fn audited_verify_portable_restore(
        self,
        expectation: crate::PortableRestoreExpectationV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<crate::PortableRestoreVerificationV1>, ApplicationError>
    {
        self.require_audit_epoch()?;
        let operation =
            expectation.verify_target(self.active.vault_id(), &self.current_catalog.items);
        self.finish_audited_access(
            AuditActionV1::PortableRestoreVerify,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Return the ordinary redacted view for one unambiguous live item.
    ///
    /// A missing item and a current tombstone both return `None`. Multiple
    /// retained candidates fail closed with [`ApplicationError::ConflictRequired`]
    /// rather than selecting a winner or exposing only part of the conflict.
    pub fn get_item(&self, item_id: ItemId) -> Result<Option<RedactedItemView>, ApplicationError> {
        let Some(candidates) = self.current_catalog.items.get(&item_id) else {
            return Ok(None);
        };
        project_current_item(candidates)
    }

    /// Return one current redacted item only after its access event and next
    /// owner state are durable.
    ///
    /// Missing and tombstoned items become the closed `NotFound` operation
    /// result. A successful event binds the exact selected live revision;
    /// conflicts are recorded as failed attempts. Event-publication failure
    /// releases none of those results.
    pub fn audited_get_item(
        self,
        item_id: ItemId,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<RedactedItemView>, ApplicationError> {
        self.require_audit_epoch()?;
        let (operation, selected_revision) = match self.current_catalog.items.get(&item_id) {
            None => (Err(ApplicationError::NotFound), None),
            Some(candidates) => {
                let operation = project_current_item(candidates)
                    .and_then(|view| view.ok_or(ApplicationError::NotFound));
                let selected_revision = operation.is_ok().then(|| candidates[0].revision_id());
                (operation, selected_revision)
            }
        };
        self.finish_audited_access(
            AuditActionV1::ItemRead,
            Some(item_id),
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Return the exact sole current live revision for optimistic mutation.
    ///
    /// A missing item and a current tombstone both return `None`. Multiple
    /// retained candidates fail closed with [`ApplicationError::ConflictRequired`].
    /// The revision identity is an application capability for a later
    /// compare-and-swap mutation and is not an ordinary display value.
    pub fn current_item_revision(
        &self,
        item_id: ItemId,
    ) -> Result<Option<RevisionId>, ApplicationError> {
        let Some(candidates) = self.current_catalog.items.get(&item_id) else {
            return Ok(None);
        };
        let [candidate] = candidates.as_slice() else {
            return Err(ApplicationError::ConflictRequired);
        };
        Ok(matches!(candidate.state(), ItemState::Live(_)).then_some(candidate.revision_id()))
    }

    /// A revision identifying `item_id` for deletion, tolerant of conflict.
    ///
    /// Unlike [`Self::current_item_revision`], a conflicted item does not
    /// fail here: [`delete_item`] (the free function) tombstones *every*
    /// current candidate as a causal parent regardless of which one is
    /// named, so any one live candidate identifies the item just as well as
    /// the sole candidate would in the unconflicted case. `None` means
    /// there is nothing live to delete — the item is missing, or every
    /// current candidate (one or, after a concurrent double-delete, several)
    /// is already a tombstone — which callers already treat as `NotFound`,
    /// matching `current_item_revision`'s own `None` for a lone tombstone.
    fn current_item_revision_for_delete(&self, item_id: ItemId) -> Option<RevisionId> {
        self.current_catalog
            .items
            .get(&item_id)
            .and_then(|candidates| {
                candidates
                    .iter()
                    .find(|candidate| matches!(candidate.state(), ItemState::Live(_)))
                    .map(ItemCandidate::revision_id)
            })
    }

    /// Return the exact sole current live revision capability only after its
    /// item-read event and next owner state are durable.
    ///
    /// Missing and tombstoned items become audited `NotFound` failures, while
    /// current conflicts become audited `ConflictRequired` failures. A
    /// successful event binds the exact returned revision. Publication failure
    /// withholds both the capability and original operation error.
    pub fn audited_current_item_revision(
        self,
        item_id: ItemId,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<RevisionId>, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = self
            .current_item_revision(item_id)
            .and_then(|revision| revision.ok_or(ApplicationError::NotFound));
        let selected_revision = operation.as_ref().ok().copied();
        self.finish_audited_access(
            AuditActionV1::ItemRead,
            Some(item_id),
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Return every unambiguous live item as an ordinary redacted view.
    ///
    /// Views are ordered by exact item-ID bytes. A current conflict aborts the
    /// complete read with [`ApplicationError::ConflictRequired`]; no partial
    /// list is returned and every retained candidate remains in the session.
    pub fn list_items(&self) -> Result<Vec<RedactedItemView>, ApplicationError> {
        let mut views = Vec::with_capacity(self.current_catalog.items.len());
        for candidates in self.current_catalog.items.values() {
            if let Some(view) = project_current_item(candidates)? {
                views.push(view);
            }
        }
        Ok(views)
    }

    /// Return the redacted item list only after its audit event and next owner
    /// state are durable.
    ///
    /// This consumes the session so callers cannot keep reading from stale
    /// pins after the audit-only commit advances the repository. Both a
    /// successful list and a post-authentication list failure are recorded;
    /// the latter is returned inside [`crate::AuditedAccessResultV1`] with the
    /// durable next state. If event publication fails, this method returns that
    /// storage or integrity error directly and releases no list or original
    /// operation failure. Pre-audit sessions reject the boundary until an
    /// explicit migration epoch has been installed.
    pub fn audited_list_items(
        self,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Vec<RedactedItemView>>, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = self.list_items();
        self.finish_audited_access(
            AuditActionV1::ItemList,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Search unambiguous live items using only approved redacted metadata.
    ///
    /// The owned query is wiped on every return path. It must contain 1–256
    /// UTF-8 bytes and no control characters. Results optionally require
    /// membership in one explicit collection and are ordered by normalized
    /// display title, schema, then exact item-ID bytes. Any current conflict
    /// aborts the complete search without returning partial results.
    pub fn search_items(
        &self,
        query: Zeroizing<String>,
        collection: Option<CollectionId>,
        limit: usize,
    ) -> Result<Vec<RedactedItemView>, ApplicationError> {
        if self.current_catalog.conflicted_item_count() != 0 {
            return Err(ApplicationError::ConflictRequired);
        }
        self.search
            .search(query, collection, limit, &self.current_catalog.items)
    }

    /// Return a redacted search result only after its access event and next
    /// owner state are durable.
    ///
    /// Invalid queries, bounds, and current conflicts are recorded as failed
    /// post-authentication attempts. The owned query remains wipe-on-drop, and
    /// event-publication failure releases no search result or original error.
    pub fn audited_search_items(
        self,
        query: Zeroizing<String>,
        collection: Option<CollectionId>,
        limit: usize,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Vec<RedactedItemView>>, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = self.search_items(query, collection, limit);
        self.finish_audited_access(
            AuditActionV1::ItemSearch,
            None,
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Return how many unambiguous live items are held in the wipe-on-lock
    /// search projection without exposing item identities or indexed text.
    pub fn search_item_count(&self) -> usize {
        self.search.len()
    }

    /// Return bounded secret-free history for one item across every current
    /// repository head.
    ///
    /// Traversal is newest ancestry depth first. Commits at the same depth and
    /// revisions in the same catalog are ordered by exact object ID. Revisions
    /// reached through more than one head are returned once. `limit` must be
    /// between 1 and [`MAX_ITEM_HISTORY_LIMIT`], inclusive.
    pub fn item_history(
        &self,
        item_id: ItemId,
        limit: usize,
    ) -> Result<Vec<ItemHistoryViewV1>, ApplicationError> {
        materialize_item_history_candidates(
            &self._keys,
            self._repository.as_ref(),
            &self.report,
            self.active.vault_id(),
            item_id,
            limit,
        )?
        .iter()
        .map(ItemHistoryViewV1::from_candidate)
        .collect()
    }

    /// Return one item's redacted history only after its access event and next
    /// owner state are durable.
    ///
    /// Invalid bounds and repository/integrity failures are represented only
    /// after a failed history-access event can be published. Publication
    /// failure supersedes and withholds the history result.
    pub fn audited_item_history(
        self,
        item_id: ItemId,
        limit: usize,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Vec<ItemHistoryViewV1>>, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = self.item_history(item_id, limit);
        self.finish_audited_access(
            AuditActionV1::ItemHistoryRead,
            Some(item_id),
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Return every retained current candidate for one conflicted item as a
    /// deterministic secret-free view.
    ///
    /// Candidates are ordered by exact revision ID. A missing item returns
    /// `NotFound`; an item with fewer than two current candidates returns
    /// `ConflictRequired`. No candidate is selected or discarded.
    pub fn conflict_candidates(
        &self,
        item_id: ItemId,
    ) -> Result<Vec<ItemHistoryViewV1>, ApplicationError> {
        let candidates = self
            .current_catalog
            .items
            .get(&item_id)
            .ok_or(ApplicationError::NotFound)?;
        if candidates.len() < 2 {
            return Err(ApplicationError::ConflictRequired);
        }
        candidates
            .iter()
            .map(ItemHistoryViewV1::from_candidate)
            .collect()
    }

    /// Return current redacted conflict candidates only after their history
    /// access event and next owner state are durable.
    ///
    /// Missing and unconflicted items remain closed operation failures, but
    /// become observable only after their failed access event is durable.
    pub fn audited_conflict_candidates(
        self,
        item_id: ItemId,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Vec<ItemHistoryViewV1>>, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = self.conflict_candidates(item_id);
        self.finish_audited_access(
            AuditActionV1::ItemHistoryRead,
            Some(item_id),
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    fn require_audit_epoch(&self) -> Result<(), ApplicationError> {
        self.active
            .audit_event_head()
            .map(|_| ())
            .ok_or(ApplicationError::InvalidInput)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_audited_access<T>(
        self,
        action: AuditActionV1,
        item_id: Option<ItemId>,
        selected_revision: Option<RevisionId>,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
        operation: Result<T, ApplicationError>,
    ) -> Result<crate::AuditedAccessResultV1<T>, ApplicationError> {
        let outcome = if operation.is_ok() {
            AuditOutcomeV1::Succeeded
        } else {
            AuditOutcomeV1::Failed
        };
        self.finish_audited_access_with_outcome(
            action,
            outcome,
            item_id,
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_audited_access_with_outcome<T>(
        self,
        action: AuditActionV1,
        outcome: AuditOutcomeV1,
        item_id: Option<ItemId>,
        selected_revision: Option<RevisionId>,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
        operation: Result<T, ApplicationError>,
    ) -> Result<crate::AuditedAccessResultV1<T>, ApplicationError> {
        if operation.is_ok() != (outcome == AuditOutcomeV1::Succeeded) {
            return Err(ApplicationError::InternalInvariant);
        }
        let active = publish_audited_access(
            &self.active,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            action,
            outcome,
            item_id,
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
        )?;
        Ok(crate::AuditedAccessResultV1::new(active, operation))
    }

    /// Explicitly reveal one reachable live revision inside an owned
    /// wipe-on-drop wrapper.
    ///
    /// The exact revision must appear in a catalog reachable within the hard
    /// history bound from a current head. Tombstones return `InvalidInput` and
    /// unreachable revisions return `NotFound`. The wrapper deliberately has
    /// no `Debug`, `Display`, or `Clone` implementation.
    pub fn reveal_item_revision(
        &self,
        selected_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let selected = find_reachable_historical_candidate(
            &self._keys,
            self._repository.as_ref(),
            &self.report,
            self.active.vault_id(),
            selected_revision,
        )?;
        let ItemState::Live(document) = selected.state() else {
            return Err(ApplicationError::InvalidInput);
        };
        Ok(Zeroizing::new(document.as_ref().clone()))
    }

    /// Reveal one exact live revision for an item only after its item-read
    /// event and next owner state are durable.
    ///
    /// The caller supplies the item identity explicitly so the event can bind
    /// the complete resource. A mismatched, unreachable, or tombstoned
    /// revision is retained as a closed failed attempt without releasing a
    /// document. The successful owned document remains wipe-on-drop.
    pub fn audited_reveal_item_revision(
        self,
        item_id: ItemId,
        selected_revision: RevisionId,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Zeroizing<ItemDocument>>, ApplicationError> {
        self.require_audit_epoch()?;
        let operation = self
            .reveal_item_revision(selected_revision)
            .and_then(|document| {
                if document.id() != item_id {
                    return Err(ApplicationError::InvalidInput);
                }
                Ok(document)
            });
        let event_revision = operation.is_ok().then_some(selected_revision);
        self.finish_audited_access(
            AuditActionV1::ItemRead,
            Some(item_id),
            event_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Select and authorize disclosure of one secret-bearing field from one
    /// exact reachable live revision.
    ///
    /// Policy is checked before repository traversal. The returned value is
    /// owned, non-printable, non-cloneable, and wipe-on-drop. The host remains
    /// responsible for its controlling-TTY facts, warning output, and secure
    /// clipboard ownership/clear behavior.
    pub fn reveal_item_revision_field(
        &self,
        selected_revision: RevisionId,
        field: SecretFieldV1,
        intent: SecretDisclosureIntentV1,
    ) -> Result<RevealedSecretV1, ApplicationError> {
        intent.authorize()?;
        let document = self.reveal_item_revision(selected_revision)?;
        crate::disclosure::select_secret(document.payload(), field)
    }

    /// Authorize and reveal one secret field only after its item-read event and
    /// next owner state are durable.
    ///
    /// A refused disclosure ceremony publishes a `Denied` event without
    /// traversing the selected revision. Authorized selection failures publish
    /// `Failed`; success binds the exact item and revision and holds the owned
    /// non-printable secret until publication completes.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_reveal_item_revision_field(
        self,
        item_id: ItemId,
        selected_revision: RevisionId,
        field: SecretFieldV1,
        intent: SecretDisclosureIntentV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<RevealedSecretV1>, ApplicationError> {
        self.require_audit_epoch()?;
        let (outcome, event_revision, operation) = match intent.authorize() {
            Err(error) => (AuditOutcomeV1::Denied, None, Err(error)),
            Ok(()) => match self.reveal_item_revision(selected_revision) {
                Err(error) => (AuditOutcomeV1::Failed, None, Err(error)),
                Ok(document) if document.id() != item_id => (
                    AuditOutcomeV1::Failed,
                    None,
                    Err(ApplicationError::InvalidInput),
                ),
                Ok(document) => {
                    let operation = crate::disclosure::select_secret(document.payload(), field);
                    let outcome = if operation.is_ok() {
                        AuditOutcomeV1::Succeeded
                    } else {
                        AuditOutcomeV1::Failed
                    };
                    (outcome, Some(selected_revision), operation)
                }
            },
        };
        self.finish_audited_access_with_outcome(
            AuditActionV1::ItemRead,
            outcome,
            Some(item_id),
            event_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Authorize and reveal one secret field from one exact current conflict
    /// candidate only after its item-read event and next owner state are
    /// durable.
    ///
    /// Refusal publishes `Denied` without traversing the candidate. Missing or
    /// unconflicted items and revisions outside the current conflict set
    /// publish `Failed` without accepting a historical revision as a current
    /// candidate. Once membership is authenticated, tombstone and field
    /// selection failures bind the exact revision; success holds the owned
    /// non-printable secret until publication completes.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_reveal_conflict_candidate_field(
        self,
        item_id: ItemId,
        selected_revision: RevisionId,
        field: SecretFieldV1,
        intent: SecretDisclosureIntentV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<RevealedSecretV1>, ApplicationError> {
        self.require_audit_epoch()?;
        let (outcome, event_revision, operation) = match intent.authorize() {
            Err(error) => (AuditOutcomeV1::Denied, None, Err(error)),
            Ok(()) => match self.conflict_candidate_validation(item_id, selected_revision) {
                Err(error) => (AuditOutcomeV1::Failed, None, Err(error)),
                Ok(()) => {
                    let operation =
                        self.reveal_item_revision(selected_revision)
                            .and_then(|document| {
                                if document.id() != item_id {
                                    return Err(ApplicationError::InvalidInput);
                                }
                                crate::disclosure::select_secret(document.payload(), field)
                            });
                    let outcome = if operation.is_ok() {
                        AuditOutcomeV1::Succeeded
                    } else {
                        AuditOutcomeV1::Failed
                    };
                    (outcome, Some(selected_revision), operation)
                }
            },
        };
        self.finish_audited_access_with_outcome(
            AuditActionV1::ItemRead,
            outcome,
            Some(item_id),
            event_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    fn conflict_candidate_validation(
        &self,
        item_id: ItemId,
        selected_revision: RevisionId,
    ) -> Result<(), ApplicationError> {
        let candidates = self
            .current_catalog
            .items
            .get(&item_id)
            .ok_or(ApplicationError::NotFound)?;
        if candidates.len() < 2 {
            return Err(ApplicationError::ConflictRequired);
        }
        if !candidates
            .iter()
            .any(|candidate| candidate.revision_id() == selected_revision)
        {
            return Err(ApplicationError::NotFound);
        }
        Ok(())
    }

    /// Select and authorize one secret field from the sole current live item
    /// only after its item-read event and next owner state are durable.
    ///
    /// The current revision capability never crosses the application boundary.
    /// A refused ceremony publishes `Denied` without traversing the item;
    /// missing, tombstoned, conflicted, and schema-mismatched selections
    /// publish `Failed`; success binds the exact current revision and retains
    /// the owned non-printable secret until publication completes.
    pub fn audited_reveal_current_item_field(
        self,
        item_id: ItemId,
        field: SecretFieldV1,
        intent: SecretDisclosureIntentV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<RevealedSecretV1>, ApplicationError> {
        self.audited_current_item_disclosure(
            item_id,
            intent,
            wall_time_ms,
            randomness,
            local_state_store,
            |record| crate::disclosure::select_secret(record, field),
        )
    }

    /// Compute and disclose the current RFC 6238 code for one stored TOTP item
    /// only after its item-read event and next owner state are durable.
    ///
    /// This is the same ceremony as [`Self::audited_reveal_current_item_field`]
    /// — the same `ItemRead` action, the same `Denied`/`Failed`/`Succeeded`
    /// outcomes, the same publish-before-release ordering — because VLT-PM15 §2
    /// classifies TOTP display as an access alongside every other reveal. A
    /// six-digit code lives about thirty seconds and does not let its holder
    /// produce the next one, which makes its blast radius smaller than the
    /// seed's; it does not make the read less of a read. See VLT-PM45 §3.
    ///
    /// `code_time_ms` is a *second, fresh* clock reading, deliberately not the
    /// `wall_time_ms` reserved for the audit event. VLT-PM45 §4.1: an Argon2id
    /// unlock and a human typing `yes` sit between the pre-authentication
    /// reservation and this call, so the reserved reading is stale by
    /// construction and a whole period is easily reachable in the gap.
    ///
    /// The decoded seed never leaves this boundary. What the caller receives is
    /// the finished code and its remaining window.
    pub fn audited_current_item_totp_code(
        self,
        item_id: ItemId,
        intent: SecretDisclosureIntentV1,
        code_time_ms: u64,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<crate::TotpCodeV1>, ApplicationError> {
        self.audited_current_item_disclosure(
            item_id,
            intent,
            wall_time_ms,
            randomness,
            local_state_store,
            |record| crate::totp::current_code(record, code_time_ms),
        )
    }

    /// The one copy of the current-item disclosure ceremony.
    ///
    /// Every audited disclosure from the sole current live revision — a secret
    /// field, a TOTP code, and whatever the next one turns out to be — shares
    /// this control flow, and it is shared rather than copied on purpose. The
    /// mapping from situation to audit outcome *is* the security property:
    ///
    /// | Situation | Outcome | Revision bound |
    /// |---|---|---|
    /// | disclosure ceremony refused | `Denied` | none |
    /// | no such item | `Failed` | none |
    /// | tombstoned | `Failed` | none |
    /// | more than one current candidate | `Failed` | none |
    /// | selection failed on a live revision | `Failed` | exact current |
    /// | selection succeeded | `Succeeded` | exact current |
    ///
    /// A second copy of that table would be a second thing to keep correct, and
    /// the failure mode of getting it subtly wrong is an access that happened
    /// and left no trace. The current revision capability never escapes: the
    /// selector sees the decrypted payload and nothing else, and returns only
    /// what it built from it.
    fn audited_current_item_disclosure<T>(
        self,
        item_id: ItemId,
        intent: SecretDisclosureIntentV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
        select: impl FnOnce(&AnyRecord) -> Result<T, ApplicationError>,
    ) -> Result<crate::AuditedAccessResultV1<T>, ApplicationError> {
        self.audited_current_item_document_disclosure(
            item_id,
            intent,
            wall_time_ms,
            randomness,
            local_state_store,
            |document, _, _| select(document.payload()),
        )
    }

    /// The same ceremony, with the selector given the whole live document and
    /// the capabilities needed to follow a reference out of it.
    ///
    /// An attachment's bytes are not in the record — they are in objects the
    /// document points at — so the selector needs the vault keys and the
    /// repository as well. It still never escapes: it borrows them for the
    /// duration of the selection and returns only what it built.
    ///
    /// This is the layer that owns the outcome table, and
    /// [`Self::audited_current_item_disclosure`] delegates to it rather than
    /// keeping a second copy, because the mapping from situation to audit
    /// outcome *is* the security property.
    fn audited_current_item_document_disclosure<T>(
        self,
        item_id: ItemId,
        intent: SecretDisclosureIntentV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
        select: impl FnOnce(
            &ItemDocument,
            &V1Keys,
            &dyn ApplicationRepository,
        ) -> Result<T, ApplicationError>,
    ) -> Result<crate::AuditedAccessResultV1<T>, ApplicationError> {
        self.require_audit_epoch()?;
        let (outcome, selected_revision, operation) = match intent.authorize() {
            Err(error) => (AuditOutcomeV1::Denied, None, Err(error)),
            Ok(()) => match self.current_catalog.items.get(&item_id) {
                None => (
                    AuditOutcomeV1::Failed,
                    None,
                    Err(ApplicationError::NotFound),
                ),
                Some(candidates) => match candidates.as_slice() {
                    [candidate] => match candidate.state() {
                        ItemState::Tombstone(_) => (
                            AuditOutcomeV1::Failed,
                            None,
                            Err(ApplicationError::NotFound),
                        ),
                        ItemState::Live(document) => {
                            let revision = candidate.revision_id();
                            let operation =
                                select(document, &self._keys, self._repository.as_ref());
                            let outcome = if operation.is_ok() {
                                AuditOutcomeV1::Succeeded
                            } else {
                                AuditOutcomeV1::Failed
                            };
                            (outcome, Some(revision), operation)
                        }
                    },
                    _ => (
                        AuditOutcomeV1::Failed,
                        None,
                        Err(ApplicationError::ConflictRequired),
                    ),
                },
            },
        };
        self.finish_audited_access_with_outcome(
            AuditActionV1::ItemRead,
            outcome,
            Some(item_id),
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Add one new item through the exact crash-resumable publication state
    /// machine and return the resulting durable active owner state.
    ///
    /// The session is consumed so a successful caller cannot keep using stale
    /// pins, catalog contents, or search state. The document and randomness
    /// are owned and wiped on every return path. Hosts must reopen a new
    /// session after success or recover the durable pending journal after an
    /// interrupted provider/local effect.
    pub fn add_item(
        self,
        document: ItemDocument,
        wall_time_ms: u64,
        randomness: AddItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        add_item(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            document,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Durably record a host-side failure while collecting a new item.
    ///
    /// The caller must reserve the complete add-item randomness before
    /// authentication. This boundary derives and binds the item identity from
    /// that owned block, then wipes the unused mutation material. No partially
    /// collected record field crosses the boundary. The session is consumed,
    /// and the closed failure becomes observable only after its audit-only
    /// commit is durable.
    pub fn record_audited_item_create_host_failure(
        self,
        add_randomness: AddItemRandomnessV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.require_audit_epoch()?;
        let item_id = add_randomness.item_id();
        let audited = self.finish_audited_access(
            AuditActionV1::ItemCreate,
            Some(item_id),
            None,
            wall_time_ms,
            randomness,
            local_state_store,
            Err::<(), _>(ApplicationError::InvalidInput),
        )?;
        Ok(audited.into_parts().0)
    }

    /// Replace the sole expected current live revision and return the resulting
    /// durable active owner state.
    ///
    /// The replacement preserves item identity, content schema, and creation
    /// time. Its new revision directly names `expected_revision` as its causal
    /// parent. A missing item returns `NotFound`; a stale, tombstoned, or
    /// conflicted current candidate returns `ConflictRequired`. The session and
    /// all owned mutation inputs are consumed on every return path.
    pub fn replace_item(
        self,
        expected_revision: RevisionId,
        document: ItemDocument,
        wall_time_ms: u64,
        randomness: ReplaceItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        replace_item(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            expected_revision,
            document,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Validate one current login edit without releasing its revision or body.
    ///
    /// Missing and tombstoned items return `NotFound`; current conflicts return
    /// `ConflictRequired`; non-login records and logins with more than one URL
    /// return `Unsupported`. A successful opaque preparation owns this session,
    /// the exact current revision, and the wipe-on-drop current document.
    pub fn prepare_login_edit(
        self,
        item_id: ItemId,
    ) -> Result<LoginEditPreparationV1, ApplicationError> {
        let (operation, _) = self.login_edit_precondition(item_id);
        let (expected_revision, current) = operation?;
        Ok(LoginEditPreparationV1 {
            session: self,
            item_id,
            expected_revision,
            current,
            failure_audit: None,
        })
    }

    /// Validate one login edit or durably publish its failed precondition.
    pub fn prepare_audited_login_edit(
        self,
        item_id: ItemId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedLoginEditPreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        let (operation, selected_revision) = self.login_edit_precondition(item_id);
        match operation {
            Ok((expected_revision, current)) => Ok(AuditedLoginEditPreparationV1::Ready(Box::new(
                LoginEditPreparationV1 {
                    session: self,
                    item_id,
                    expected_revision,
                    current,
                    failure_audit: Some(LoginEditFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    }),
                },
            ))),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemUpdate,
                    Some(item_id),
                    selected_revision,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| AuditedLoginEditPreparationV1::Failed(Box::new(failure))),
        }
    }

    fn login_edit_precondition(&self, item_id: ItemId) -> LoginEditPreconditionV1 {
        let expected_revision = match self.current_item_revision(item_id) {
            Ok(Some(revision)) => revision,
            Ok(None) => return (Err(ApplicationError::NotFound), None),
            Err(error) => return (Err(error), None),
        };
        let current = match self.reveal_item_revision(expected_revision) {
            Ok(current) => current,
            Err(error) => return (Err(error), Some(expected_revision)),
        };
        let AnyRecord::Login(_) = current.payload() else {
            return (Err(ApplicationError::Unsupported), Some(expected_revision));
        };
        (Ok((expected_revision, current)), Some(expected_revision))
    }

    /// Delete the item `expected_revision` currently belongs to by
    /// publishing a causal tombstone, and return the resulting durable
    /// active owner state.
    ///
    /// `expected_revision` must name that item's current *live* candidate; a
    /// revision absent from the current catalog returns `NotFound`, and a
    /// revision that names an already-tombstoned candidate (a lone
    /// tombstone, or every candidate of a concurrent double-delete) returns
    /// `ConflictRequired`. Otherwise this succeeds however many candidates
    /// are current: a conflicted item is not a precondition failure any
    /// more, and the resulting tombstone names *every* current candidate —
    /// live or tombstone — as a causal parent (VLT-PM05 §13.8), the same
    /// multi-parent shape [`Self::resolve_item_conflict`] already uses to
    /// fold a conflict into one outcome. Advisory deletion and commit times
    /// are supplied separately and do not establish causality. The session
    /// and randomness are consumed on every return path.
    pub fn delete_item(
        self,
        expected_revision: RevisionId,
        deleted_at_ms: u64,
        wall_time_ms: u64,
        randomness: DeleteItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        delete_item(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            expected_revision,
            deleted_at_ms,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Delete an item selected internally by item ID, whether it currently
    /// has one candidate or is mid-conflict.
    ///
    /// This keeps the exact optimistic-mutation revision capability inside
    /// the application boundary, using the delete-tolerant candidate lookup
    /// rather than [`Self::current_item_revision`] — the latter fails
    /// closed on any conflict, which is exactly the precondition VLT-PM05
    /// §13.8 relaxed here. A missing item, or one with no live candidate at
    /// all, returns `NotFound`; every other case deletes the item outright,
    /// folding all of its current candidates into the tombstone's causal
    /// parents.
    pub fn delete_current_item(
        self,
        item_id: ItemId,
        deleted_at_ms: u64,
        wall_time_ms: u64,
        randomness: DeleteItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let expected_revision = self
            .current_item_revision_for_delete(item_id)
            .ok_or(ApplicationError::NotFound)?;
        self.delete_item(
            expected_revision,
            deleted_at_ms,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Delete an item selected internally by item ID, recording failed
    /// preconditions.
    ///
    /// Successful deletion uses the ordinary atomic mutation publication, so
    /// the `ItemDelete` event and tombstone share one causal commit. Missing
    /// items and items with no live candidate at all instead publish a
    /// failed `ItemDelete` event before the closed operation error becomes
    /// observable. A conflicted item with at least one live candidate is no
    /// longer such a failure (VLT-PM05 §13.8): it deletes normally, naming
    /// every current candidate as a causal parent. Audit-event publication
    /// failure supersedes and withholds that operation error.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_delete_current_item(
        self,
        item_id: ItemId,
        deleted_at_ms: u64,
        wall_time_ms: u64,
        mutation_randomness: DeleteItemRandomnessV1,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.require_audit_epoch()?;
        let expected_revision = self
            .current_item_revision_for_delete(item_id)
            .ok_or(ApplicationError::NotFound);
        match expected_revision {
            Ok(expected_revision) => {
                let active = self.delete_item(
                    expected_revision,
                    deleted_at_ms,
                    wall_time_ms,
                    mutation_randomness,
                    local_state_store,
                )?;
                Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
            }
            Err(error) => self.finish_audited_access(
                AuditActionV1::ItemDelete,
                Some(item_id),
                None,
                wall_time_ms,
                failure_randomness,
                local_state_store,
                Err(error),
            ),
        }
    }

    /// Attach one file to the sole current live revision of one item.
    ///
    /// Successful attachment uses the ordinary atomic mutation publication, so
    /// every sealed chunk, the manifest, the new revision, the rebuilt
    /// catalog, and the `ItemUpdate` event share one causal commit — which is
    /// what makes VLT-PM41's crash matrix and VLT-PM42's recovery apply to
    /// this ceremony without a second durable state machine (VLT-PM47 §5).
    ///
    /// Missing, tombstoned, and conflicted items instead publish a failed
    /// `ItemUpdate` event before the closed operation error becomes
    /// observable, exactly as deletion does.
    ///
    /// The plaintext, its chunking, and the per-attachment key never leave
    /// this boundary; what the caller receives is the new `AttachmentId`.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_attach_attachment(
        self,
        item_id: ItemId,
        name: String,
        plaintext: &[u8],
        wall_time_ms: u64,
        mutation_randomness: AttachmentRandomnessV1,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<AttachmentId>, ApplicationError> {
        self.require_audit_epoch()?;
        // The precondition is sampled before the mutation so a failure can be
        // audited rather than merely returned. `current_item_revision` reports
        // `None` for both a missing and a tombstoned item, and
        // `ConflictRequired` for a conflicted one.
        let precondition = self
            .current_item_revision(item_id)
            .and_then(|revision| revision.ok_or(ApplicationError::NotFound));
        match precondition {
            Ok(_) => {
                let (active, attachment_id) = attach_attachment(
                    &self.active,
                    &self.report,
                    &self.current_catalog.items,
                    &self._keys,
                    &self._local_secret,
                    self._repository.as_ref(),
                    item_id,
                    name,
                    plaintext,
                    wall_time_ms,
                    mutation_randomness,
                    local_state_store,
                )?;
                Ok(crate::AuditedAccessResultV1::new(active, Ok(attachment_id)))
            }
            Err(error) => self.finish_audited_access(
                AuditActionV1::ItemUpdate,
                Some(item_id),
                None,
                wall_time_ms,
                failure_randomness,
                local_state_store,
                Err(error),
            ),
        }
    }

    /// List one item's attachment metadata after a durable `ItemRead` event.
    ///
    /// Reads the manifests and nothing else, so listing a 16 MiB attachment
    /// costs one small object read rather than 256. No confirmation ceremony,
    /// for the reason `item show` needs none: a name is the same class of
    /// metadata as a title, and the content hash is a hash of plaintext the
    /// operator can already obtain (VLT-PM47 §6.2).
    pub fn audited_list_attachments(
        self,
        item_id: ItemId,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<Vec<AttachmentSummaryV1>>, ApplicationError> {
        self.require_audit_epoch()?;
        let (operation, selected_revision) = match self.current_catalog.items.get(&item_id) {
            None => (Err(ApplicationError::NotFound), None),
            Some(candidates) => match candidates.as_slice() {
                [candidate] => match candidate.state() {
                    ItemState::Tombstone(_) => (Err(ApplicationError::NotFound), None),
                    ItemState::Live(document) => (
                        list_attachment_summaries(&self._keys, self._repository.as_ref(), document),
                        Some(candidate.revision_id()),
                    ),
                },
                _ => (Err(ApplicationError::ConflictRequired), None),
            },
        };
        self.finish_audited_access(
            AuditActionV1::ItemRead,
            Some(item_id),
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
            operation,
        )
    }

    /// Reassemble one attachment and release it only after its `ItemRead`
    /// event and next owner state are durable.
    ///
    /// This is `audited_reveal_current_item_field`'s ceremony with a different
    /// payload: the same `ItemRead` action, the same outcome table, the same
    /// `InteractiveReveal` intent, the same publish-before-release ordering.
    /// VLT-PM15 §2 already classifies attachment export as an access, so it is
    /// the full ceremony rather than a lighter one, and VLT-PM46 §3.0's reason
    /// keeps the intent naming the *fact* of a disclosure rather than the door
    /// it leaves by.
    ///
    /// Reassembly happens before publication and the bytes are held in a local
    /// binding across it; a publication failure drops and wipes them without
    /// the caller ever seeing them.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_export_attachment(
        self,
        item_id: ItemId,
        attachment_id: AttachmentId,
        intent: SecretDisclosureIntentV1,
        wall_time_ms: u64,
        randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<AttachmentContentV1>, ApplicationError> {
        self.audited_current_item_document_disclosure(
            item_id,
            intent,
            wall_time_ms,
            randomness,
            local_state_store,
            |document, keys, repository| {
                read_attachment_content(keys, repository, document, attachment_id)
            },
        )
    }

    /// Restore one reachable historical live revision as a new current live
    /// revision and return the resulting durable active owner state.
    ///
    /// The selected revision must be reachable within the hard history bound,
    /// belong to an item with exactly one current candidate, and differ from
    /// that current revision. Tombstones cannot be restored. The new revision
    /// copies the selected live document and names only the selected revision
    /// as its direct causal parent; repository heads are never rewound.
    pub fn restore_item(
        self,
        selected_revision: RevisionId,
        wall_time_ms: u64,
        randomness: RestoreItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        let selected = find_reachable_historical_candidate(
            &self._keys,
            self._repository.as_ref(),
            &self.report,
            self.active.vault_id(),
            selected_revision,
        )?;
        restore_item(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            selected,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Restore one bounded historical live revision bound to an item ID.
    ///
    /// Selection, item binding, tombstone rejection, current-conflict checks,
    /// and same-revision rejection all remain inside the application boundary.
    /// `history_limit` has the same strict bounds and deterministic ancestry
    /// semantics as [`Self::item_history`].
    #[allow(clippy::too_many_arguments)]
    pub fn restore_item_for_item(
        self,
        item_id: ItemId,
        selected_revision: RevisionId,
        history_limit: usize,
        wall_time_ms: u64,
        randomness: RestoreItemRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        self.restore_selection_validation(item_id, selected_revision, history_limit)
            .0?;
        self.restore_item(
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Restore one item-bound historical revision after durable audit outcome.
    ///
    /// A successful `ItemRestore` event and its new live revision share the
    /// causal mutation publication. Invalid bounds, missing or cross-item
    /// selectors, tombstone selectors, same-revision requests, and current
    /// conflicts publish a failed event before their closed operation error is
    /// observable. Audit publication failure supersedes and withholds that
    /// operation error.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_restore_item_for_item(
        self,
        item_id: ItemId,
        selected_revision: RevisionId,
        history_limit: usize,
        wall_time_ms: u64,
        mutation_randomness: RestoreItemRandomnessV1,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.require_audit_epoch()?;
        let (validation, event_revision) =
            self.restore_selection_validation(item_id, selected_revision, history_limit);
        match validation {
            Ok(()) => {
                let active = self.restore_item(
                    selected_revision,
                    wall_time_ms,
                    mutation_randomness,
                    local_state_store,
                )?;
                Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
            }
            Err(error) => self.finish_audited_access(
                AuditActionV1::ItemRestore,
                Some(item_id),
                event_revision,
                wall_time_ms,
                failure_randomness,
                local_state_store,
                Err(error),
            ),
        }
    }

    fn restore_selection_validation(
        &self,
        item_id: ItemId,
        selected_revision: RevisionId,
        history_limit: usize,
    ) -> (Result<(), ApplicationError>, Option<RevisionId>) {
        let history = match self.item_history(item_id, history_limit) {
            Ok(history) => history,
            Err(error) => return (Err(error), None),
        };
        let Some(selected) = history
            .into_iter()
            .find(|candidate| candidate.revision_id() == selected_revision)
        else {
            return (Err(ApplicationError::NotFound), None);
        };
        let event_revision = Some(selected_revision);
        if selected.is_deleted() {
            return (Err(ApplicationError::InvalidInput), event_revision);
        }
        let Some(current) = self.current_catalog.items.get(&item_id) else {
            return (Err(ApplicationError::NotFound), event_revision);
        };
        let [current] = current.as_slice() else {
            return (Err(ApplicationError::ConflictRequired), event_revision);
        };
        if current.revision_id() == selected_revision {
            return (Err(ApplicationError::InvalidInput), event_revision);
        }
        (Ok(()), event_revision)
    }

    /// Resolve one current conflict by choosing an existing authenticated
    /// candidate and publishing it as a new current revision.
    ///
    /// The selected revision must be one of at least two current candidates.
    /// The resolution revision copies its complete live document or tombstone
    /// and names every retained current candidate as a direct causal parent.
    /// This consumes the session and never deletes the losing immutable bytes.
    pub fn resolve_item_conflict(
        self,
        selected_revision: RevisionId,
        wall_time_ms: u64,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        resolve_item_conflict(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            selected_revision,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }

    /// Resolve one item-bound current conflict after a durable audit outcome.
    ///
    /// The selected revision must belong to the named item's current conflict
    /// set. Success publishes the `ItemConflictResolve` event atomically with
    /// the new resolution revision. Missing items, unconflicted items, and
    /// missing or cross-item candidate selectors publish a failed event before
    /// their closed operation error becomes observable.
    #[allow(clippy::too_many_arguments)]
    pub fn audited_resolve_item_conflict_for_item(
        self,
        item_id: ItemId,
        selected_revision: RevisionId,
        wall_time_ms: u64,
        mutation_randomness: ResolveItemConflictRandomnessV1,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<crate::AuditedAccessResultV1<()>, ApplicationError> {
        self.require_audit_epoch()?;
        let (validation, event_revision) =
            self.conflict_resolution_validation(item_id, selected_revision);
        match validation {
            Ok(()) => {
                let active = self.resolve_item_conflict(
                    selected_revision,
                    wall_time_ms,
                    mutation_randomness,
                    local_state_store,
                )?;
                Ok(crate::AuditedAccessResultV1::new(active, Ok(())))
            }
            Err(error) => self.finish_audited_access(
                AuditActionV1::ItemConflictResolve,
                Some(item_id),
                event_revision,
                wall_time_ms,
                failure_randomness,
                local_state_store,
                Err(error),
            ),
        }
    }

    fn conflict_resolution_validation(
        &self,
        item_id: ItemId,
        selected_revision: RevisionId,
    ) -> (Result<(), ApplicationError>, Option<RevisionId>) {
        let Some(candidates) = self.current_catalog.items.get(&item_id) else {
            return (Err(ApplicationError::NotFound), None);
        };
        if candidates.len() < 2 {
            return (Err(ApplicationError::ConflictRequired), None);
        }
        if candidates
            .iter()
            .any(|candidate| candidate.revision_id() == selected_revision)
        {
            (Ok(()), Some(selected_revision))
        } else {
            (Err(ApplicationError::NotFound), None)
        }
    }

    /// Validate one exact current live login as the opaque metadata base for
    /// an authored conflict merge, or publish the failed precondition before
    /// releasing its closed error.
    ///
    /// The complete base document remains application-owned. Every retained
    /// live candidate must share its schema and creation time so completion can
    /// safely publish through the all-current-parent merge primitive.
    pub fn prepare_audited_login_conflict_merge(
        self,
        item_id: ItemId,
        base_revision: RevisionId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedLoginConflictMergePreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        match self.login_conflict_merge_precondition(item_id, base_revision) {
            Ok(base) => Ok(AuditedLoginConflictMergePreparationV1::Ready(Box::new(
                LoginConflictMergePreparationV1 {
                    session: self,
                    item_id,
                    base,
                    failure_audit: ConflictMergeFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    },
                },
            ))),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemConflictMerge,
                    Some(item_id),
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| AuditedLoginConflictMergePreparationV1::Failed(Box::new(failure))),
        }
    }

    fn login_conflict_merge_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let base = self.conflict_merge_base_precondition(item_id, base_revision)?;
        let AnyRecord::Login(_) = base.payload() else {
            return Err(ApplicationError::Unsupported);
        };
        Ok(base)
    }

    /// Validate one exact current live secure note as the opaque metadata base
    /// for an authored conflict merge, or publish the failed precondition.
    pub fn prepare_audited_secure_note_conflict_merge(
        self,
        item_id: ItemId,
        base_revision: RevisionId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedSecureNoteConflictMergePreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        match self.secure_note_conflict_merge_precondition(item_id, base_revision) {
            Ok(base) => Ok(AuditedSecureNoteConflictMergePreparationV1::Ready(
                Box::new(SecureNoteConflictMergePreparationV1 {
                    session: self,
                    item_id,
                    base,
                    failure_audit: ConflictMergeFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    },
                }),
            )),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemConflictMerge,
                    Some(item_id),
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| {
                    AuditedSecureNoteConflictMergePreparationV1::Failed(Box::new(failure))
                }),
        }
    }

    fn secure_note_conflict_merge_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let base = self.conflict_merge_base_precondition(item_id, base_revision)?;
        let AnyRecord::SecureNote(_) = base.payload() else {
            return Err(ApplicationError::Unsupported);
        };
        Ok(base)
    }

    /// Validate one exact current live payment card as the opaque metadata base
    /// for an authored conflict merge, or publish the failed precondition.
    pub fn prepare_audited_card_conflict_merge(
        self,
        item_id: ItemId,
        base_revision: RevisionId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedCardConflictMergePreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        match self.card_conflict_merge_precondition(item_id, base_revision) {
            Ok(base) => Ok(AuditedCardConflictMergePreparationV1::Ready(Box::new(
                CardConflictMergePreparationV1 {
                    session: self,
                    item_id,
                    base,
                    failure_audit: ConflictMergeFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    },
                },
            ))),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemConflictMerge,
                    Some(item_id),
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| AuditedCardConflictMergePreparationV1::Failed(Box::new(failure))),
        }
    }

    fn card_conflict_merge_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let base = self.conflict_merge_base_precondition(item_id, base_revision)?;
        let AnyRecord::Card(_) = base.payload() else {
            return Err(ApplicationError::Unsupported);
        };
        Ok(base)
    }

    /// Validate one exact current live API key as the opaque metadata base for
    /// an authored conflict merge, or publish the failed precondition.
    pub fn prepare_audited_api_key_conflict_merge(
        self,
        item_id: ItemId,
        base_revision: RevisionId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedApiKeyConflictMergePreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        match self.api_key_conflict_merge_precondition(item_id, base_revision) {
            Ok(base) => Ok(AuditedApiKeyConflictMergePreparationV1::Ready(Box::new(
                ApiKeyConflictMergePreparationV1 {
                    session: self,
                    item_id,
                    base,
                    failure_audit: ConflictMergeFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    },
                },
            ))),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemConflictMerge,
                    Some(item_id),
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| AuditedApiKeyConflictMergePreparationV1::Failed(Box::new(failure))),
        }
    }

    fn api_key_conflict_merge_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let base = self.conflict_merge_base_precondition(item_id, base_revision)?;
        let AnyRecord::ApiKey(_) = base.payload() else {
            return Err(ApplicationError::Unsupported);
        };
        Ok(base)
    }

    /// Validate one exact current live database credential as the opaque
    /// metadata base for an authored conflict merge, or publish the failed
    /// precondition.
    pub fn prepare_audited_database_credential_conflict_merge(
        self,
        item_id: ItemId,
        base_revision: RevisionId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedDatabaseCredentialConflictMergePreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        match self.database_credential_conflict_merge_precondition(item_id, base_revision) {
            Ok(base) => Ok(AuditedDatabaseCredentialConflictMergePreparationV1::Ready(
                Box::new(DatabaseCredentialConflictMergePreparationV1 {
                    session: self,
                    item_id,
                    base,
                    failure_audit: ConflictMergeFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    },
                }),
            )),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemConflictMerge,
                    Some(item_id),
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| {
                    AuditedDatabaseCredentialConflictMergePreparationV1::Failed(Box::new(failure))
                }),
        }
    }

    fn database_credential_conflict_merge_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let base = self.conflict_merge_base_precondition(item_id, base_revision)?;
        let AnyRecord::DatabaseCredential(_) = base.payload() else {
            return Err(ApplicationError::Unsupported);
        };
        Ok(base)
    }

    /// Validate one exact current live TOTP seed as the opaque metadata base
    /// for an authored conflict merge, or publish the failed precondition.
    pub fn prepare_audited_totp_conflict_merge(
        self,
        item_id: ItemId,
        base_revision: RevisionId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedTotpConflictMergePreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        match self.totp_conflict_merge_precondition(item_id, base_revision) {
            Ok(base) => Ok(AuditedTotpConflictMergePreparationV1::Ready(Box::new(
                TotpConflictMergePreparationV1 {
                    session: self,
                    item_id,
                    base,
                    failure_audit: ConflictMergeFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    },
                },
            ))),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemConflictMerge,
                    Some(item_id),
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| AuditedTotpConflictMergePreparationV1::Failed(Box::new(failure))),
        }
    }

    fn totp_conflict_merge_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let base = self.conflict_merge_base_precondition(item_id, base_revision)?;
        let AnyRecord::TotpSeed(_) = base.payload() else {
            return Err(ApplicationError::Unsupported);
        };
        Ok(base)
    }

    /// Validate one exact current live opaque record as the metadata base for
    /// an authored conflict merge, or publish the failed precondition.
    pub fn prepare_audited_opaque_conflict_merge(
        self,
        item_id: ItemId,
        base_revision: RevisionId,
        wall_time_ms: u64,
        failure_randomness: AuditedAccessRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<AuditedOpaqueConflictMergePreparationV1, ApplicationError> {
        self.require_audit_epoch()?;
        match self.opaque_conflict_merge_precondition(item_id, base_revision) {
            Ok(base) => Ok(AuditedOpaqueConflictMergePreparationV1::Ready(Box::new(
                OpaqueConflictMergePreparationV1 {
                    session: self,
                    item_id,
                    base,
                    failure_audit: ConflictMergeFailureAuditV1 {
                        wall_time_ms,
                        randomness: failure_randomness,
                    },
                },
            ))),
            Err(error) => self
                .finish_audited_access(
                    AuditActionV1::ItemConflictMerge,
                    Some(item_id),
                    None,
                    wall_time_ms,
                    failure_randomness,
                    local_state_store,
                    Err(error),
                )
                .map(|failure| AuditedOpaqueConflictMergePreparationV1::Failed(Box::new(failure))),
        }
    }

    fn opaque_conflict_merge_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let base = self.conflict_merge_base_precondition(item_id, base_revision)?;
        // Every first-party schema has its own authored merge with its own
        // closed field rules, so an item this product does understand is
        // refused here rather than being routed through the one ceremony that
        // validates no fields.
        let AnyRecord::Opaque { .. } = base.payload() else {
            return Err(ApplicationError::Unsupported);
        };
        Ok(base)
    }

    fn conflict_merge_base_precondition(
        &self,
        item_id: ItemId,
        base_revision: RevisionId,
    ) -> Result<Zeroizing<ItemDocument>, ApplicationError> {
        let candidates = self
            .current_catalog
            .items
            .get(&item_id)
            .ok_or(ApplicationError::NotFound)?;
        if candidates.len() < 2 {
            return Err(ApplicationError::ConflictRequired);
        }
        let selected = candidates
            .iter()
            .find(|candidate| candidate.revision_id() == base_revision)
            .ok_or(ApplicationError::NotFound)?;
        let ItemState::Live(base) = selected.state() else {
            return Err(ApplicationError::InvalidInput);
        };
        if base.id() != item_id {
            return Err(ApplicationError::InvalidInput);
        }
        for candidate in candidates {
            if let ItemState::Live(current) = candidate.state() {
                if current.id() != item_id
                    || current.schema() != base.schema()
                    || current.created_at_ms() != base.created_at_ms()
                {
                    return Err(ApplicationError::InvalidInput);
                }
            }
        }
        Ok(Zeroizing::new((**base).clone()))
    }

    /// Resolve one current conflict with a complete caller-authored document.
    ///
    /// The document must name an item with at least two current candidates and
    /// preserve the schema and creation time of every retained live candidate.
    /// At least one live candidate is required. The new revision names the
    /// complete current conflict set as direct causal parents, consumes the
    /// session and owned secret-bearing document, and never deletes immutable
    /// candidate bytes.
    pub fn merge_item_conflict(
        self,
        document: ItemDocument,
        wall_time_ms: u64,
        randomness: ResolveItemConflictRandomnessV1,
        local_state_store: &dyn LocalStateStore,
    ) -> Result<ActiveStateV1, ApplicationError> {
        merge_item_conflict(
            &self.active,
            &self.report,
            &self.current_catalog.items,
            &self._keys,
            &self._local_secret,
            self._repository.as_ref(),
            document,
            wall_time_ms,
            randomness,
            local_state_store,
        )
    }
}

fn project_current_item(
    candidates: &[ItemCandidate],
) -> Result<Option<RedactedItemView>, ApplicationError> {
    let [candidate] = candidates else {
        return Err(ApplicationError::ConflictRequired);
    };
    match candidate.state() {
        ItemState::Live(document) => RedactedItemView::from_document(document)
            .map(Some)
            .map_err(|_| ApplicationError::InternalInvariant),
        ItemState::Tombstone(_) => Ok(None),
    }
}

impl Debug for UnlockedVaultV1 {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UnlockedVaultV1")
            .field("local_pin_count", &self.active.pinned_heads().len())
            .field("verified_head_count", &self.report.heads().len())
            .field("item_count", &self.current_catalog.item_count())
            .field("candidate_count", &self.current_catalog.candidate_count())
            .field(
                "conflicted_item_count",
                &self.current_catalog.conflicted_item_count(),
            )
            .field("search_item_count", &self.search.len())
            .finish_non_exhaustive()
    }
}

/// Authenticated-reopen one stable `Active` vault from injected byte stores.
///
/// This slice deliberately accepts only `Active`; callers must complete a
/// `PreparedInit` or recover a `PendingPublication` before invoking it. The
/// latest bootstrap must exactly match the locally pinned signed generation,
/// the passphrase must authenticate its root wrap, all private seeds must
/// reproduce pinned public identities, and the repository must open relative
/// to non-empty local pins.
pub fn open_active_vault(
    passphrase: Zeroizing<Vec<u8>>,
    locator: BootstrapLocator,
    local_state_store: &dyn LocalStateStore,
    bootstrap_store: &dyn BootstrapStore,
    repository_factory: &dyn ApplicationRepositoryFactory,
) -> Result<UnlockedVaultV1, ApplicationError> {
    let exact_state = local_state_store
        .load(locator)
        .map_err(map_local_state_store)?
        .ok_or(ApplicationError::NotInitialized)?;
    let LocalVaultStateV1::Active(active) = LocalVaultStateV1::decode(&exact_state)? else {
        return Err(ApplicationError::InvalidInput);
    };
    if active.bootstrap_locator() != locator {
        return Err(ApplicationError::IntegrityFailure);
    }

    let exact_bootstrap = bootstrap_store
        .load_latest(locator)
        .map_err(map_bootstrap_store)?
        .ok_or(ApplicationError::IntegrityFailure)?;
    let material = unlock_active_material(passphrase, &active, &exact_bootstrap)?;
    let repository = repository_factory
        .connect(material.repository_address, Box::new(material.verifier))
        .map_err(map_repository)?;
    repository.initialize().map_err(map_repository)?;
    let report = repository
        .open(active.pinned_heads())
        .map_err(map_repository)?;
    if report.fresh_device_unanchored() || report.heads().is_empty() {
        return Err(ApplicationError::IntegrityFailure);
    }
    let current_catalog = materialize_current_catalog(
        &material.keys,
        repository.as_ref(),
        &report,
        active.vault_id(),
    )?;
    let search = SearchProjectionV1::build(&current_catalog.items)?;

    Ok(UnlockedVaultV1 {
        active,
        report,
        current_catalog,
        search,
        _keys: material.keys,
        _local_secret: material.local_secret,
        _repository: repository,
    })
}

/// Merge every reachable head's catalog into the one current view.
///
/// # Why the merge cap is `MAX_ENCODABLE_CATALOG_ENTRIES`, not `MAX_CATALOG_ENTRIES`
///
/// Each catalog object decoded here already passed `CatalogV1::decode`'s own
/// bound at the same value (VLT-PM05 §13.2's derivation), so a single head
/// can never contribute more than that many distinct items. This loop's own
/// check exists for the case of *several* unreconciled concurrent heads
/// whose entries only partly overlap: the union across heads can in
/// principle exceed what any one of them could encode alone. Using the
/// proven, unmargined ceiling here (rather than the tighter admission bound)
/// keeps that union check from denying `open_active_vault` over a size any
/// honest set of heads could legitimately reach — VLT-PM05 §13.3 already
/// established that open must not fail closed over size where a narrower,
/// correctly-calibrated bound suffices. A merged view that does exceed even
/// this proven ceiling cannot have come from any device honouring this wire
/// format, so denying open here is deliberate: VLT-PM05 §13.3 names exactly
/// this case — "a catalog with more entries than `MAX_CATALOG_ENTRIES`" —
/// as one of the things open should still fail closed on.
fn materialize_current_catalog(
    keys: &V1Keys,
    repository: &dyn ApplicationRepository,
    report: &OpenReport,
    vault_id: VaultId,
) -> Result<CurrentCatalogV1, ApplicationError> {
    let mut materialized = BTreeMap::<ItemId, BTreeMap<RevisionId, ItemCandidate>>::new();
    let mut seen_catalogs = BTreeSet::new();

    for head_id in report.heads().iter().copied() {
        let commit = repository.read_commit(head_id).map_err(map_repository)?;
        if commit.id() != head_id || commit.vault_id() != vault_id {
            return Err(ApplicationError::IntegrityFailure);
        }
        let catalog_id = commit.catalog_root();
        if !seen_catalogs.insert(catalog_id) {
            continue;
        }
        let catalog_object = repository.read_object(catalog_id).map_err(map_repository)?;
        if catalog_object.id() != catalog_id {
            return Err(ApplicationError::IntegrityFailure);
        }
        let catalog_plaintext = open_object(keys, ObjectKind::Catalog, catalog_object.frame())?;
        let catalog = CatalogV1::decode(&catalog_plaintext)?;

        for (item_id, revision_ids) in catalog.entries() {
            if !materialized.contains_key(item_id)
                && materialized.len() == MAX_ENCODABLE_CATALOG_ENTRIES
            {
                return Err(ApplicationError::IntegrityFailure);
            }
            let candidates = materialized.entry(*item_id).or_default();
            for revision_id in revision_ids {
                if candidates.contains_key(revision_id) {
                    continue;
                }
                if candidates.len() == MAX_CANDIDATES_PER_ITEM {
                    return Err(ApplicationError::IntegrityFailure);
                }
                let candidate = read_candidate(keys, repository, *revision_id)?;
                if candidate.item_id() != *item_id {
                    return Err(ApplicationError::IntegrityFailure);
                }
                for parent_id in candidate.causal_parents() {
                    let parent = read_candidate(keys, repository, *parent_id)?;
                    if parent.item_id() != *item_id {
                        return Err(ApplicationError::IntegrityFailure);
                    }
                }
                candidates.insert(*revision_id, candidate);
            }
        }
    }

    let candidate_count = materialized.values().map(BTreeMap::len).sum();
    Ok(CurrentCatalogV1 {
        items: materialized
            .into_iter()
            .map(|(item_id, candidates)| (item_id, candidates.into_values().collect()))
            .collect(),
        candidate_count,
    })
}

/// Read and open one attachment manifest object.
///
/// The manifest id comes from the item revision, which the catalog pins and a
/// signed commit covers, so this is a reference the vault vouched for. It is
/// still opened with the kind bound into the AEAD associated data, so a frame
/// of any other kind at that address is an integrity failure rather than a
/// value that decodes into the wrong shape.
fn read_attachment_manifest(
    keys: &V1Keys,
    repository: &dyn ApplicationRepository,
    manifest_id: AttachmentManifestId,
) -> Result<crate::AttachmentManifestV1, ApplicationError> {
    let object_id = ObjectId::new(*manifest_id.as_bytes());
    let object = repository.read_object(object_id).map_err(map_repository)?;
    if object.id() != object_id {
        return Err(ApplicationError::IntegrityFailure);
    }
    let plaintext = open_object(keys, ObjectKind::AttachmentManifest, object.frame())?;
    crate::AttachmentManifestV1::decode(&plaintext)
}

/// Project one live document's attachments into their non-secret summaries.
fn list_attachment_summaries(
    keys: &V1Keys,
    repository: &dyn ApplicationRepository,
    document: &ItemDocument,
) -> Result<Vec<AttachmentSummaryV1>, ApplicationError> {
    let mut summaries = Vec::with_capacity(document.attachments().len());
    // `values()` rather than `retained_values()`: a removed attachment is
    // retained on the wire so a later merge cannot resurrect it without its
    // reference, but it is not something the person still has.
    for attachment_id in document.attachments().values() {
        let manifest_id = document
            .attachment_manifests()
            .get(attachment_id)
            .copied()
            .ok_or(ApplicationError::IntegrityFailure)?;
        let manifest = read_attachment_manifest(keys, repository, manifest_id)?;
        if manifest.attachment_id() != *attachment_id {
            return Err(ApplicationError::IntegrityFailure);
        }
        summaries.push(AttachmentSummaryV1::new(
            *attachment_id,
            manifest.name().to_string(),
            manifest.total_plaintext_len(),
            *manifest.content_sha256(),
        ));
    }
    Ok(summaries)
}

/// Reassemble one named attachment of one live document.
///
/// Every chunk is fetched by the exact object id the manifest names and opened
/// under the attachment-chunk kind, then handed to VLT14's decryptor in index
/// order. The reassembler re-derives the length and the content hash, for the
/// reason VLT-PM47 §4.4 records: VLT14 v1 does not authenticate the total
/// length, and its documentation names verifying it as the caller's duty.
fn read_attachment_content(
    keys: &V1Keys,
    repository: &dyn ApplicationRepository,
    document: &ItemDocument,
    attachment_id: AttachmentId,
) -> Result<AttachmentContentV1, ApplicationError> {
    if !document.attachments().contains(&attachment_id) {
        return Err(ApplicationError::NotFound);
    }
    let manifest_id = document
        .attachment_manifests()
        .get(&attachment_id)
        .copied()
        .ok_or(ApplicationError::IntegrityFailure)?;
    let manifest = read_attachment_manifest(keys, repository, manifest_id)?;
    if manifest.attachment_id() != attachment_id {
        return Err(ApplicationError::IntegrityFailure);
    }
    let chunk_ids = manifest.chunks().to_vec();
    let bytes = crate::attachment::reassemble_attachment(
        BlobId(*attachment_id.as_bytes()),
        Zeroizing::new(**manifest.dek()),
        manifest.total_plaintext_len(),
        manifest.content_sha256(),
        chunk_ids.len(),
        |index| {
            let object_id = chunk_ids
                .get(index)
                .copied()
                .ok_or(ApplicationError::IntegrityFailure)?;
            let object = repository.read_object(object_id).map_err(map_repository)?;
            if object.id() != object_id {
                return Err(ApplicationError::IntegrityFailure);
            }
            let plaintext = open_object(keys, ObjectKind::AttachmentChunk, object.frame())?;
            crate::decode_attachment_chunk(&plaintext)
        },
    )?;
    Ok(AttachmentContentV1::new(manifest.name().to_string(), bytes))
}

pub(crate) fn read_candidate(
    keys: &V1Keys,
    repository: &dyn ApplicationRepository,
    revision_id: RevisionId,
) -> Result<ItemCandidate, ApplicationError> {
    let object_id = ObjectId::new(*revision_id.as_bytes());
    let revision_object = repository.read_object(object_id).map_err(map_repository)?;
    if revision_object.id() != object_id {
        return Err(ApplicationError::IntegrityFailure);
    }
    let revision_plaintext = open_object(keys, ObjectKind::ItemRevision, revision_object.frame())?;
    crate::decode_item_revision(revision_id, &revision_plaintext)
}

fn materialize_item_history_candidates(
    keys: &V1Keys,
    repository: &dyn ApplicationRepository,
    report: &OpenReport,
    vault_id: VaultId,
    item_id: ItemId,
    limit: usize,
) -> Result<Vec<ItemCandidate>, ApplicationError> {
    if limit == 0 {
        return Err(ApplicationError::InvalidInput);
    }
    if limit > MAX_ITEM_HISTORY_LIMIT {
        return Err(ApplicationError::BoundExceeded);
    }

    let mut histories = Vec::with_capacity(report.heads().len());
    for head_id in report.heads().iter().copied() {
        let history = repository.history(head_id, limit).map_err(map_repository)?;
        if history.first().map(|commit| commit.id()) != Some(head_id) {
            return Err(ApplicationError::IntegrityFailure);
        }
        histories.push(history);
    }

    let mut seen_commits = BTreeSet::new();
    let mut seen_catalogs = BTreeSet::new();
    let mut seen_revisions = BTreeSet::new();
    let mut candidates = Vec::new();

    for depth in 0..limit {
        let mut commits = histories
            .iter()
            .filter_map(|history| history.get(depth))
            .filter(|commit| !seen_commits.contains(&commit.id()))
            .collect::<Vec<_>>();
        commits.sort_unstable_by_key(|commit| commit.id());

        for commit in commits {
            if !seen_commits.insert(commit.id()) {
                continue;
            }
            if commit.vault_id() != vault_id {
                return Err(ApplicationError::IntegrityFailure);
            }
            let catalog_id = commit.catalog_root();
            if !seen_catalogs.insert(catalog_id) {
                continue;
            }
            let catalog_object = repository.read_object(catalog_id).map_err(map_repository)?;
            if catalog_object.id() != catalog_id {
                return Err(ApplicationError::IntegrityFailure);
            }
            let catalog_plaintext = open_object(keys, ObjectKind::Catalog, catalog_object.frame())?;
            let catalog = CatalogV1::decode(&catalog_plaintext)?;
            let Some(revision_ids) = catalog.entries().get(&item_id) else {
                continue;
            };

            for revision_id in revision_ids {
                if seen_revisions.contains(revision_id) {
                    continue;
                }
                let candidate = read_candidate(keys, repository, *revision_id)?;
                if candidate.item_id() != item_id {
                    return Err(ApplicationError::IntegrityFailure);
                }
                for parent_id in candidate.causal_parents() {
                    let parent = read_candidate(keys, repository, *parent_id)?;
                    if parent.item_id() != item_id {
                        return Err(ApplicationError::IntegrityFailure);
                    }
                }
                seen_revisions.insert(*revision_id);
                candidates.push(candidate);
                if candidates.len() == limit {
                    return Ok(candidates);
                }
            }
        }
    }

    Ok(candidates)
}

fn find_reachable_historical_candidate(
    keys: &V1Keys,
    repository: &dyn ApplicationRepository,
    report: &OpenReport,
    vault_id: VaultId,
    selected_revision: RevisionId,
) -> Result<ItemCandidate, ApplicationError> {
    let mut histories = Vec::with_capacity(report.heads().len());
    for head_id in report.heads().iter().copied() {
        let history = repository
            .history(head_id, MAX_ITEM_HISTORY_LIMIT)
            .map_err(map_repository)?;
        if history.first().map(|commit| commit.id()) != Some(head_id) {
            return Err(ApplicationError::IntegrityFailure);
        }
        histories.push(history);
    }

    let mut seen_commits = BTreeSet::new();
    let mut seen_catalogs = BTreeSet::new();
    for depth in 0..MAX_ITEM_HISTORY_LIMIT {
        let mut commits = histories
            .iter()
            .filter_map(|history| history.get(depth))
            .filter(|commit| !seen_commits.contains(&commit.id()))
            .collect::<Vec<_>>();
        commits.sort_unstable_by_key(|commit| commit.id());

        for commit in commits {
            if !seen_commits.insert(commit.id()) {
                continue;
            }
            if commit.vault_id() != vault_id {
                return Err(ApplicationError::IntegrityFailure);
            }
            let catalog_id = commit.catalog_root();
            if !seen_catalogs.insert(catalog_id) {
                continue;
            }
            let catalog_object = repository.read_object(catalog_id).map_err(map_repository)?;
            if catalog_object.id() != catalog_id {
                return Err(ApplicationError::IntegrityFailure);
            }
            let catalog_plaintext = open_object(keys, ObjectKind::Catalog, catalog_object.frame())?;
            let catalog = CatalogV1::decode(&catalog_plaintext)?;
            let Some((item_id, _)) = catalog
                .entries()
                .iter()
                .find(|(_, revisions)| revisions.binary_search(&selected_revision).is_ok())
            else {
                continue;
            };

            let candidate = read_candidate(keys, repository, selected_revision)?;
            if candidate.item_id() != *item_id {
                return Err(ApplicationError::IntegrityFailure);
            }
            for parent_id in candidate.causal_parents() {
                let parent = read_candidate(keys, repository, *parent_id)?;
                if parent.item_id() != *item_id {
                    return Err(ApplicationError::IntegrityFailure);
                }
            }
            return Ok(candidate);
        }
    }

    Err(ApplicationError::NotFound)
}

/// Replay one exact durable `PendingPublication` and atomically advance it to
/// `Active` only after the repository returns the journal's expected pins.
///
/// Provider ambiguity leaves the exact journal untouched for another retry.
/// A concurrent local writer is accepted only when it installed the identical
/// intended `Active` bytes; every other winner fails closed.
pub fn recover_pending_publication(
    passphrase: Zeroizing<Vec<u8>>,
    locator: BootstrapLocator,
    local_state_store: &dyn LocalStateStore,
    bootstrap_store: &dyn BootstrapStore,
    repository_factory: &dyn ApplicationRepositoryFactory,
) -> Result<ActiveStateV1, ApplicationError> {
    let exact_pending = local_state_store
        .load(locator)
        .map_err(map_local_state_store)?
        .ok_or(ApplicationError::NotInitialized)?;
    let LocalVaultStateV1::PendingPublication {
        active,
        publication,
    } = LocalVaultStateV1::decode(&exact_pending)?
    else {
        return Err(ApplicationError::InvalidInput);
    };
    if active.bootstrap_locator() != locator {
        return Err(ApplicationError::IntegrityFailure);
    }

    let exact_bootstrap = bootstrap_store
        .load_latest(locator)
        .map_err(map_bootstrap_store)?
        .ok_or(ApplicationError::IntegrityFailure)?;
    let UnlockedActiveMaterial {
        repository_address,
        keys: _keys,
        local_secret: _local_secret,
        verifier,
    } = unlock_active_material(passphrase, &active, &exact_bootstrap)?;
    let repository = repository_factory
        .connect(repository_address, Box::new(verifier))
        .map_err(map_repository)?;
    repository.initialize().map_err(map_repository)?;
    let receipt = repository
        .publish(publication.publication(), publication.base_heads())
        .map_err(map_repository)?;
    if receipt.heads() != publication.expected_heads() {
        return Err(ApplicationError::IntegrityFailure);
    }

    let intended_active = active.after_publication(&publication)?;
    let exact_active = LocalVaultStateV1::Active(intended_active.clone()).encode()?;
    match local_state_store.compare_exchange(locator, Some(&exact_pending), &exact_active) {
        Ok(()) => Ok(intended_active),
        Err(LocalStateStoreError::ConcurrentHost) => {
            match local_state_store
                .load(locator)
                .map_err(map_local_state_store)?
            {
                Some(observed) if observed == exact_active => Ok(intended_active),
                _ => Err(ApplicationError::ConcurrentHost),
            }
        }
        Err(error) => Err(map_local_state_store(error)),
    }
}

fn map_bootstrap_store(error: BootstrapStoreError) -> ApplicationError {
    match error {
        BootstrapStoreError::Unavailable => ApplicationError::StorageUnavailable,
        BootstrapStoreError::Conflict | BootstrapStoreError::Corruption => {
            ApplicationError::IntegrityFailure
        }
    }
}

fn map_local_state_store(error: LocalStateStoreError) -> ApplicationError {
    match error {
        LocalStateStoreError::Unavailable => ApplicationError::StorageUnavailable,
        LocalStateStoreError::ConcurrentHost => ApplicationError::ConcurrentHost,
        LocalStateStoreError::Corruption => ApplicationError::IntegrityFailure,
    }
}

fn map_repository(error: ApplicationRepositoryError) -> ApplicationError {
    match error {
        ApplicationRepositoryError::NotInitialized => ApplicationError::NotInitialized,
        ApplicationRepositoryError::InvalidInput => ApplicationError::InvalidInput,
        ApplicationRepositoryError::BoundExceeded => ApplicationError::BoundExceeded,
        ApplicationRepositoryError::StorageUnavailable => ApplicationError::StorageUnavailable,
        ApplicationRepositoryError::IntegrityFailure => ApplicationError::IntegrityFailure,
    }
}

#[cfg(test)]
#[path = "open_tests.rs"]
mod tests;
