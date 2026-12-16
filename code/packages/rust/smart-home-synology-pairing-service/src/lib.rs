//! Actor-owned Synology credential verification and recoverable durable handoff.

#![forbid(unsafe_code)]

use std::any::Any;
use std::collections::BTreeSet;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use actor::{ActorError, ActorResult, ActorSystem, Message};
use chief_of_staff_daemon_secret_file::{read_owner_only_secret, SecretFileError};
use coding_adventures_csprng::random_array;
use coding_adventures_vault_sealed_store::SealedStore;
use coding_adventures_zeroize::Zeroizing;
use smart_home_controller_runtime::{ControllerPersistenceError, SmartHomeControllerRuntime};
use smart_home_core::{
    AgentId, Bridge, BridgeId, CapabilityId, EntityId, EntityKind, IntegrationId, Metadata,
    ProtocolFamily, VaultRef,
};
use smart_home_pairing_transaction::{
    PairingCredentialLocation, PairingTransactionCoordinator, PairingTransactionError,
    PairingTransactionOutcome, PairingTransactionRequest,
};
use smart_home_runtime::{
    PairingSessionStatus, RuntimeCompletePairingToolRequest, RuntimeError, RuntimePairingSessionId,
    SmartHomeRuntime,
};
use smart_home_synology_snapshot_host::{
    encode_synology_credentials, SynologySnapshotHostError, SYNOLOGY_VAULT_NAMESPACE,
    SYNOLOGY_VAULT_REF_PREFIX,
};
use smart_home_synology_surveillance_integration::{
    SynologyClient, SynologyConfig, SynologyCredentials, SynologyError, SynologyLanTransport,
    INTEGRATION_ID, PROTOCOL_ID,
};
use storage_core::{Revision, StorageBackend};
use url_parser::Url;

pub const PAIR_REQUEST_CONTENT_TYPE: &str =
    "application/vnd.smart-home.synology-pairing-request+json";
const HTTPS_ENDPOINT_KIND: &str = "https_endpoint";
const CAMERA_ID_KIND: &str = "camera_id";

#[derive(Debug)]
pub enum SynologyPairingServiceError {
    UnknownSession(RuntimePairingSessionId),
    SessionNotPending {
        session_id: RuntimePairingSessionId,
        status: PairingSessionStatus,
    },
    UnknownBridge(BridgeId),
    WrongIntegration(IntegrationId),
    MissingBridgeAddress(BridgeId),
    InvalidHttpsEndpoint(BridgeId),
    InvalidInstalledCameras(BridgeId),
    CameraCorrespondence,
    InvalidRequest(String),
    SecretInput(&'static str),
    Synology(SynologyError),
    CredentialEncoding(SynologySnapshotHostError),
    Runtime(RuntimeError),
    Controller(ControllerPersistenceError),
    Transaction(PairingTransactionError),
    Entropy(String),
    MissingDurableRuntime,
    ExistingCredentialReference(VaultRef),
    TransactionRolledBack(String),
}

impl fmt::Display for SynologyPairingServiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSession(session_id) => {
                write!(formatter, "unknown Synology pairing session {session_id}")
            }
            Self::SessionNotPending { session_id, status } => write!(
                formatter,
                "Synology pairing session {session_id} is not pending user presence ({status:?})"
            ),
            Self::UnknownBridge(bridge_id) => write!(formatter, "unknown Synology bridge {bridge_id}"),
            Self::WrongIntegration(integration_id) => write!(
                formatter,
                "pairing service only accepts Synology bridges, got integration {integration_id}"
            ),
            Self::MissingBridgeAddress(bridge_id) => {
                write!(formatter, "Synology bridge {bridge_id} has no HTTPS address")
            }
            Self::InvalidHttpsEndpoint(bridge_id) => write!(
                formatter,
                "Synology bridge {bridge_id} does not match the reviewed HTTPS connection target"
            ),
            Self::InvalidInstalledCameras(bridge_id) => write!(
                formatter,
                "Synology bridge {bridge_id} has ambiguous installed camera identifiers"
            ),
            Self::CameraCorrespondence => formatter.write_str(
                "Synology credential verification did not match the installed camera set",
            ),
            Self::InvalidRequest(message) => {
                write!(formatter, "invalid Synology pairing request: {message}")
            }
            Self::SecretInput(message) => write!(formatter, "Synology secret input failed: {message}"),
            Self::Synology(error) => write!(formatter, "Synology credential verification failed: {error}"),
            Self::CredentialEncoding(_) => {
                formatter.write_str("Synology credential envelope encoding failed")
            }
            Self::Runtime(error) => write!(formatter, "Synology runtime completion failed: {error}"),
            Self::Controller(error) => write!(formatter, "Synology controller failed: {error}"),
            Self::Transaction(error) => write!(formatter, "Synology pairing transaction failed: {error}"),
            Self::Entropy(message) => write!(
                formatter,
                "Synology pairing transaction generation failed: {message}"
            ),
            Self::MissingDurableRuntime => {
                formatter.write_str("Synology pairing requires a durable runtime snapshot")
            }
            Self::ExistingCredentialReference(vault_ref) => write!(
                formatter,
                "existing Synology credential reference is outside the Synology Vault namespace: {vault_ref}"
            ),
            Self::TransactionRolledBack(transaction_id) => write!(
                formatter,
                "Synology pairing transaction {transaction_id} rolled back before runtime commit"
            ),
        }
    }
}

impl std::error::Error for SynologyPairingServiceError {}

impl From<SynologyError> for SynologyPairingServiceError {
    fn from(error: SynologyError) -> Self {
        Self::Synology(error)
    }
}

impl From<SynologySnapshotHostError> for SynologyPairingServiceError {
    fn from(error: SynologySnapshotHostError) -> Self {
        Self::CredentialEncoding(error)
    }
}

impl From<RuntimeError> for SynologyPairingServiceError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<ControllerPersistenceError> for SynologyPairingServiceError {
    fn from(error: ControllerPersistenceError) -> Self {
        Self::Controller(error)
    }
}

impl From<PairingTransactionError> for SynologyPairingServiceError {
    fn from(error: PairingTransactionError) -> Self {
        Self::Transaction(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynologyPairingRequest {
    pub session_id: RuntimePairingSessionId,
    pub principal_id: AgentId,
    pub expected_runtime_revision: Revision,
    pub completed_at_ms: u64,
}

impl SynologyPairingRequest {
    pub fn new(
        session_id: RuntimePairingSessionId,
        principal_id: AgentId,
        expected_runtime_revision: Revision,
        completed_at_ms: u64,
    ) -> Self {
        Self {
            session_id,
            principal_id,
            expected_runtime_revision,
            completed_at_ms,
        }
    }

    pub fn into_message(self, sender_id: &str) -> Result<Message, SynologyPairingServiceError> {
        let payload = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1,
            "session_id": self.session_id.as_str(),
            "principal_id": self.principal_id.as_str(),
            "expected_runtime_revision": self.expected_runtime_revision.as_str(),
            "completed_at_ms": self.completed_at_ms,
        }))
        .map_err(|error| SynologyPairingServiceError::InvalidRequest(error.to_string()))?;
        Ok(Message::new(
            sender_id,
            PAIR_REQUEST_CONTENT_TYPE,
            payload,
            None,
        ))
    }

    fn from_message(message: &Message) -> Result<Self, SynologyPairingServiceError> {
        if message.content_type != PAIR_REQUEST_CONTENT_TYPE {
            return Err(SynologyPairingServiceError::InvalidRequest(format!(
                "message content type must be `{PAIR_REQUEST_CONTENT_TYPE}`"
            )));
        }
        let value: serde_json::Value = serde_json::from_slice(&message.payload)
            .map_err(|error| SynologyPairingServiceError::InvalidRequest(error.to_string()))?;
        let object = value.as_object().ok_or_else(|| {
            SynologyPairingServiceError::InvalidRequest(
                "message body must be an object".to_string(),
            )
        })?;
        if object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            != Some(1)
        {
            return Err(SynologyPairingServiceError::InvalidRequest(
                "unsupported schema_version".to_string(),
            ));
        }
        Ok(Self::new(
            RuntimePairingSessionId::trusted(required_json_string(object, "session_id")?),
            AgentId::new(required_json_string(object, "principal_id")?)
                .map_err(|error| SynologyPairingServiceError::InvalidRequest(error.to_string()))?,
            Revision::new(required_json_string(object, "expected_runtime_revision")?)
                .map_err(|error| SynologyPairingServiceError::InvalidRequest(error.to_string()))?,
            object
                .get("completed_at_ms")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| {
                    SynologyPairingServiceError::InvalidRequest(
                        "completed_at_ms must be a non-negative integer".to_string(),
                    )
                })?,
        ))
    }
}

pub struct SynologyCredentialSecret {
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl SynologyCredentialSecret {
    pub fn new(
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, SynologyPairingServiceError> {
        let username = Zeroizing::new(username.into());
        let password = Zeroizing::new(password.into());
        SynologyCredentials::new(username.as_str(), password.as_str())?;
        Ok(Self { username, password })
    }

    fn username(&self) -> &str {
        self.username.as_str()
    }

    fn password(&self) -> &str {
        self.password.as_str()
    }
}

impl fmt::Debug for SynologyCredentialSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SynologyCredentialSecret([REDACTED])")
    }
}

pub trait SynologyCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<SynologyCredentialSecret, SynologyPairingServiceError>;
}

pub struct OwnerOnlySynologyCredentialInput {
    bridge_id: BridgeId,
    username_path: PathBuf,
    username_length: usize,
    password_path: PathBuf,
    password_length: usize,
    consumed: bool,
}

impl OwnerOnlySynologyCredentialInput {
    pub fn new(
        bridge_id: BridgeId,
        username_path: impl Into<PathBuf>,
        username_length: usize,
        password_path: impl Into<PathBuf>,
        password_length: usize,
    ) -> Self {
        Self {
            bridge_id,
            username_path: username_path.into(),
            username_length,
            password_path: password_path.into(),
            password_length,
            consumed: false,
        }
    }

    fn read_utf8(
        path: &Path,
        length: usize,
    ) -> Result<Zeroizing<String>, SynologyPairingServiceError> {
        let bytes = read_owner_only_secret(path, length).map_err(map_secret_file_error)?;
        let value = std::str::from_utf8(bytes.as_slice())
            .map_err(|_| SynologyPairingServiceError::SecretInput("secret is not UTF-8"))?;
        Ok(Zeroizing::new(value.to_string()))
    }
}

impl fmt::Debug for OwnerOnlySynologyCredentialInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OwnerOnlySynologyCredentialInput")
            .field("bridge_id", &self.bridge_id)
            .field("paths", &"[REDACTED]")
            .field("consumed", &self.consumed)
            .finish()
    }
}

impl SynologyCredentialInput for OwnerOnlySynologyCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<SynologyCredentialSecret, SynologyPairingServiceError> {
        if bridge.bridge_id != self.bridge_id {
            return Err(SynologyPairingServiceError::SecretInput(
                "credential input is bound to another bridge",
            ));
        }
        if self.consumed {
            return Err(SynologyPairingServiceError::SecretInput(
                "credential input was already consumed",
            ));
        }
        let username = Self::read_utf8(&self.username_path, self.username_length)?;
        let password = Self::read_utf8(&self.password_path, self.password_length)?;
        let secret = SynologyCredentialSecret::new(username.as_str(), password.as_str())?;
        self.consumed = true;
        Ok(secret)
    }
}

fn map_secret_file_error(error: SecretFileError) -> SynologyPairingServiceError {
    let message = match error {
        SecretFileError::InvalidPath => "secret path is invalid",
        SecretFileError::ParentUnavailable => "secret parent is unavailable",
        SecretFileError::AccessFailed => "secret file is unavailable",
        SecretFileError::UnsafeFileType => "secret file type is unsafe",
        SecretFileError::InsecureOwner => "secret file owner is unsafe",
        SecretFileError::InsecurePermissions => "secret file permissions are unsafe",
        SecretFileError::InvalidLength => "secret length is invalid",
    };
    SynologyPairingServiceError::SecretInput(message)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedSynologyNvr {
    pub camera_count: usize,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynologyPairingConnectionTarget {
    pub bridge_id: BridgeId,
    pub canonical_host: String,
    pub pinned_address: SocketAddr,
}

impl SynologyPairingConnectionTarget {
    pub fn new(
        bridge_id: BridgeId,
        canonical_host: impl Into<String>,
        pinned_address: SocketAddr,
    ) -> Result<Self, SynologyPairingServiceError> {
        let canonical_host = canonical_host.into();
        if canonical_host.trim().is_empty()
            || canonical_host.chars().any(char::is_control)
            || canonical_host.contains(['/', '@', '?', '#'])
        {
            return Err(SynologyPairingServiceError::InvalidHttpsEndpoint(bridge_id));
        }
        Ok(Self {
            bridge_id,
            canonical_host,
            pinned_address,
        })
    }

    fn validate(&self, bridge: &Bridge) -> Result<String, SynologyPairingServiceError> {
        if bridge.bridge_id != self.bridge_id {
            return Err(SynologyPairingServiceError::InvalidHttpsEndpoint(
                bridge.bridge_id.clone(),
            ));
        }
        let address = bridge.address.as_deref().ok_or_else(|| {
            SynologyPairingServiceError::MissingBridgeAddress(bridge.bridge_id.clone())
        })?;
        let parsed = Url::parse(address).map_err(|_| {
            SynologyPairingServiceError::InvalidHttpsEndpoint(bridge.bridge_id.clone())
        })?;
        let host = parsed.host.as_deref().ok_or_else(|| {
            SynologyPairingServiceError::InvalidHttpsEndpoint(bridge.bridge_id.clone())
        })?;
        let loopback_test = parsed.scheme == "http"
            && is_loopback_host(host)
            && self.pinned_address.ip().is_loopback();
        if (parsed.scheme != "https" && !loopback_test)
            || !host.eq_ignore_ascii_case(&self.canonical_host)
            || parsed.effective_port() != Some(self.pinned_address.port())
            || !matches!(parsed.path.as_str(), "" | "/")
            || parsed.userinfo.is_some()
            || parsed.query.is_some()
            || parsed.fragment.is_some()
        {
            return Err(SynologyPairingServiceError::InvalidHttpsEndpoint(
                bridge.bridge_id.clone(),
            ));
        }
        let endpoints = bridge
            .identifiers
            .iter()
            .filter(|identifier| {
                identifier.family == ProtocolFamily::Vendor(PROTOCOL_ID.to_string())
                    && identifier.kind == HTTPS_ENDPOINT_KIND
            })
            .collect::<Vec<_>>();
        if endpoints.len() > 1
            || endpoints
                .first()
                .is_some_and(|identifier| identifier.value != address)
        {
            return Err(SynologyPairingServiceError::InvalidHttpsEndpoint(
                bridge.bridge_id.clone(),
            ));
        }
        Ok(address.trim_end_matches('/').to_string())
    }
}

pub trait SynologyPairingVerifier {
    fn preflight(&self, bridge: &Bridge) -> Result<String, SynologyPairingServiceError>;

    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &SynologyCredentialSecret,
        expected_camera_ids: &BTreeSet<u64>,
    ) -> Result<VerifiedSynologyNvr, SynologyPairingServiceError>;
}

pub struct NativeSynologyPairingVerifier {
    target: SynologyPairingConnectionTarget,
}

impl NativeSynologyPairingVerifier {
    pub fn new(target: SynologyPairingConnectionTarget) -> Self {
        Self { target }
    }
}

impl SynologyPairingVerifier for NativeSynologyPairingVerifier {
    fn preflight(&self, bridge: &Bridge) -> Result<String, SynologyPairingServiceError> {
        self.target.validate(bridge)
    }

    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &SynologyCredentialSecret,
        expected_camera_ids: &BTreeSet<u64>,
    ) -> Result<VerifiedSynologyNvr, SynologyPairingServiceError> {
        let address = self.target.validate(bridge)?;
        let config = SynologyConfig::new(
            bridge.bridge_id.clone(),
            address,
            VaultRef::trusted("vault://smart-home/synology/verification-only"),
        )?;
        let credentials = SynologyCredentials::new(credentials.username(), credentials.password())?;
        let mut client = SynologyClient::new(
            config,
            credentials,
            SynologyLanTransport::default().with_pinned_address(self.target.pinned_address),
        )?;
        let snapshot = client.inspect()?;
        if snapshot.info.allow_snapshot != Some(true) {
            return Err(SynologyPairingServiceError::CameraCorrespondence);
        }
        let observed_camera_ids = snapshot
            .cameras
            .iter()
            .map(|camera| camera.id)
            .collect::<BTreeSet<_>>();
        validate_camera_correspondence(expected_camera_ids, &observed_camera_ids)?;
        Ok(VerifiedSynologyNvr {
            camera_count: observed_camera_ids.len(),
            version: snapshot.info.version,
        })
    }
}

fn validate_camera_correspondence(
    expected_camera_ids: &BTreeSet<u64>,
    observed_camera_ids: &BTreeSet<u64>,
) -> Result<(), SynologyPairingServiceError> {
    if observed_camera_ids.is_empty()
        || (!expected_camera_ids.is_empty() && observed_camera_ids != expected_camera_ids)
    {
        Err(SynologyPairingServiceError::CameraCorrespondence)
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SynologyPairingServiceSnapshot {
    pub request_count: u64,
    pub completed_count: u64,
    pub failed_count: u64,
    pub recovered_transaction_count: u64,
    pub last_completed_at_ms: Option<u64>,
    pub last_bridge_id: Option<BridgeId>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynologyPairingReport {
    pub session_id: RuntimePairingSessionId,
    pub bridge_id: BridgeId,
    pub vault_ref: VaultRef,
    pub completed_at_ms: u64,
    pub camera_count: usize,
    pub version: String,
}

pub struct SynologyPairingServiceActorState<I, V, J, R> {
    controller: SmartHomeControllerRuntime<R>,
    journal_backend: J,
    vault: Arc<SealedStore>,
    credential_input: I,
    verifier: V,
    snapshot: SynologyPairingServiceSnapshot,
    last_report: Option<SynologyPairingReport>,
}

impl<I, V, J, R> SynologyPairingServiceActorState<I, V, J, R>
where
    I: SynologyCredentialInput,
    V: SynologyPairingVerifier,
    J: StorageBackend,
    R: StorageBackend,
{
    pub fn restore(
        journal_backend: J,
        vault: Arc<SealedStore>,
        controller: SmartHomeControllerRuntime<R>,
        credential_input: I,
        verifier: V,
    ) -> Result<Self, SynologyPairingServiceError> {
        controller
            .durable_snapshot()?
            .ok_or(SynologyPairingServiceError::MissingDurableRuntime)?;
        let recovered_transaction_count = {
            let coordinator =
                PairingTransactionCoordinator::new(&journal_backend, &vault, &controller);
            let pending = coordinator.pending_transaction_ids()?;
            let recovered_count = pending.len() as u64;
            for transaction_id in pending {
                let _ = coordinator.recover(&transaction_id)?;
            }
            if !coordinator.pending_transaction_ids()?.is_empty() {
                return Err(SynologyPairingServiceError::InvalidRequest(
                    "pairing transaction recovery left unresolved journals".to_string(),
                ));
            }
            recovered_count
        };
        Ok(Self {
            controller,
            journal_backend,
            vault,
            credential_input,
            verifier,
            snapshot: SynologyPairingServiceSnapshot {
                recovered_transaction_count,
                ..SynologyPairingServiceSnapshot::default()
            },
            last_report: None,
        })
    }

    pub fn runtime(&self) -> Result<SmartHomeRuntime, SynologyPairingServiceError> {
        Ok(self
            .controller
            .durable_snapshot()?
            .ok_or(SynologyPairingServiceError::MissingDurableRuntime)?
            .runtime)
    }

    pub fn runtime_revision(&self) -> Result<Revision, SynologyPairingServiceError> {
        self.controller
            .revision()?
            .ok_or(SynologyPairingServiceError::MissingDurableRuntime)
    }

    pub fn snapshot(&self) -> &SynologyPairingServiceSnapshot {
        &self.snapshot
    }

    pub fn last_report(&self) -> Option<&SynologyPairingReport> {
        self.last_report.as_ref()
    }

    pub fn pair(
        &mut self,
        request: SynologyPairingRequest,
    ) -> Result<&SynologyPairingReport, SynologyPairingServiceError> {
        self.snapshot.request_count = self.snapshot.request_count.saturating_add(1);
        match self.execute_pairing(request) {
            Ok(report) => {
                self.snapshot.completed_count = self.snapshot.completed_count.saturating_add(1);
                self.snapshot.last_completed_at_ms = Some(report.completed_at_ms);
                self.snapshot.last_bridge_id = Some(report.bridge_id.clone());
                self.snapshot.last_error = None;
                self.last_report = Some(report);
                Ok(self
                    .last_report
                    .as_ref()
                    .expect("pairing report was assigned"))
            }
            Err(error) => {
                self.snapshot.failed_count = self.snapshot.failed_count.saturating_add(1);
                self.snapshot.last_error = Some(error.to_string());
                Err(error)
            }
        }
    }

    fn execute_pairing(
        &mut self,
        request: SynologyPairingRequest,
    ) -> Result<SynologyPairingReport, SynologyPairingServiceError> {
        let restored = self
            .controller
            .durable_snapshot()?
            .ok_or(SynologyPairingServiceError::MissingDurableRuntime)?;
        let session = restored
            .runtime
            .pairing_session(&request.session_id)
            .cloned()
            .ok_or_else(|| {
                SynologyPairingServiceError::UnknownSession(request.session_id.clone())
            })?;
        if session.status != PairingSessionStatus::PendingUserPresence {
            return Err(SynologyPairingServiceError::SessionNotPending {
                session_id: session.session_id,
                status: session.status,
            });
        }
        let bridge = restored
            .runtime
            .registry()
            .bridge(&session.bridge_id)
            .cloned()
            .ok_or_else(|| SynologyPairingServiceError::UnknownBridge(session.bridge_id.clone()))?;
        if bridge.integration_id.as_str() != INTEGRATION_ID {
            return Err(SynologyPairingServiceError::WrongIntegration(
                bridge.integration_id,
            ));
        }
        let https_endpoint = self.verifier.preflight(&bridge)?;
        let expected_camera_ids = installed_camera_ids(&restored.runtime, &bridge)?;
        SynologyConfig::new(
            bridge.bridge_id.clone(),
            https_endpoint.as_str(),
            VaultRef::trusted("vault://smart-home/synology/validation-only"),
        )?;
        if request.expected_runtime_revision != restored.revision {
            return Err(SynologyPairingServiceError::InvalidRequest(
                "expected runtime revision is stale".to_string(),
            ));
        }

        let authorization_probe = RuntimeCompletePairingToolRequest::new(
            request.session_id.clone(),
            VaultRef::trusted("vault://smart-home/synology/authorization-preflight"),
            request.completed_at_ms,
        );
        restored.runtime.clone().execute_complete_pairing_tool(
            request.principal_id.clone(),
            authorization_probe,
            request.completed_at_ms,
        )?;

        let credentials = self.credential_input.take_for_bridge(&bridge)?;
        let verified = self
            .verifier
            .verify(&bridge, &credentials, &expected_camera_ids)?;
        let payload = encode_synology_credentials(credentials.username(), credentials.password())?;
        let transaction_id = new_transaction_id()?;
        let vault_key = format!("{}/{}", bridge.bridge_id.as_str(), transaction_id);
        let vault_ref = VaultRef::trusted(format!("{SYNOLOGY_VAULT_REF_PREFIX}{vault_key}"));
        let new_credential =
            PairingCredentialLocation::new(vault_ref.clone(), SYNOLOGY_VAULT_NAMESPACE, vault_key)?;
        let previous_credential = bridge
            .auth_ref
            .as_ref()
            .map(synology_credential_location)
            .transpose()?;
        let transaction = PairingTransactionRequest::new(
            transaction_id.clone(),
            request.principal_id,
            bridge.bridge_id.clone(),
            request.session_id.clone(),
            new_credential,
            request.completed_at_ms,
            request.expected_runtime_revision,
        )?
        .with_metadata(vec![
            Metadata::new("synology.pairing.verified", "true"),
            Metadata::new("synology.pairing.https_endpoint", https_endpoint),
            Metadata::new(
                "synology.pairing.camera_count",
                verified.camera_count.to_string(),
            ),
            Metadata::new("synology.pairing.version", verified.version.clone()),
        ]);
        let transaction = match previous_credential {
            Some(previous) => transaction.with_previous_credential(previous),
            None => transaction,
        };
        let outcome = PairingTransactionCoordinator::new(
            &self.journal_backend,
            &self.vault,
            &self.controller,
        )
        .execute(transaction, payload.as_bytes())?;
        let PairingTransactionOutcome::Committed { .. } = outcome else {
            return Err(SynologyPairingServiceError::TransactionRolledBack(
                transaction_id,
            ));
        };
        Ok(SynologyPairingReport {
            session_id: request.session_id,
            bridge_id: bridge.bridge_id,
            vault_ref,
            completed_at_ms: request.completed_at_ms,
            camera_count: verified.camera_count,
            version: verified.version,
        })
    }
}

pub fn install_synology_pairing_service_actor<I, V, J, R>(
    system: &mut ActorSystem,
    actor_id: &str,
    state: SynologyPairingServiceActorState<I, V, J, R>,
) -> Result<String, ActorError>
where
    I: SynologyCredentialInput + 'static,
    V: SynologyPairingVerifier + 'static,
    J: StorageBackend + 'static,
    R: StorageBackend + 'static,
{
    system.create_actor(
        actor_id,
        Box::new(state),
        Box::new(|state: Box<dyn Any>, message| {
            let mut state = *state
                .downcast::<SynologyPairingServiceActorState<I, V, J, R>>()
                .expect("Synology pairing actor received the wrong state type");
            match SynologyPairingRequest::from_message(message) {
                Ok(request) => {
                    let _ = state.pair(request);
                }
                Err(error) => {
                    state.snapshot.request_count = state.snapshot.request_count.saturating_add(1);
                    state.snapshot.failed_count = state.snapshot.failed_count.saturating_add(1);
                    state.snapshot.last_error = Some(error.to_string());
                }
            }
            ActorResult {
                new_state: Box::new(state),
                messages_to_send: Vec::new(),
                actors_to_create: Vec::new(),
                stop: false,
            }
        }),
    )
}

pub fn vault_record_key(vault_ref: &VaultRef) -> Option<&str> {
    vault_ref.as_str().strip_prefix(SYNOLOGY_VAULT_REF_PREFIX)
}

fn installed_camera_ids(
    runtime: &SmartHomeRuntime,
    bridge: &Bridge,
) -> Result<BTreeSet<u64>, SynologyPairingServiceError> {
    let expected_family = ProtocolFamily::Vendor(PROTOCOL_ID.to_string());
    let mut camera_ids = BTreeSet::new();
    for device in runtime.registry().devices_for_bridge(&bridge.bridge_id) {
        let matches = device
            .identifiers
            .iter()
            .filter(|identifier| {
                identifier.family == expected_family && identifier.kind == CAMERA_ID_KIND
            })
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(SynologyPairingServiceError::InvalidInstalledCameras(
                bridge.bridge_id.clone(),
            ));
        }
        let camera_id = matches[0]
            .value
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| {
                SynologyPairingServiceError::InvalidInstalledCameras(bridge.bridge_id.clone())
            })?;
        if !camera_ids.insert(camera_id) {
            return Err(SynologyPairingServiceError::InvalidInstalledCameras(
                bridge.bridge_id.clone(),
            ));
        }
        let expected_entity_id =
            EntityId::trusted(format!("synology-surveillance:{camera_id}:camera"));
        if device.entity_ids.len() != 1 || device.entity_ids[0] != expected_entity_id {
            return Err(SynologyPairingServiceError::InvalidInstalledCameras(
                bridge.bridge_id.clone(),
            ));
        }
        let entity = runtime
            .registry()
            .entity(&expected_entity_id)
            .ok_or_else(|| {
                SynologyPairingServiceError::InvalidInstalledCameras(bridge.bridge_id.clone())
            })?;
        if entity.device_id != device.device_id
            || entity.kind != EntityKind::Camera
            || !entity.capabilities.iter().any(|capability| {
                capability.capability_id == CapabilityId::trusted("camera.snapshot")
            })
        {
            return Err(SynologyPairingServiceError::InvalidInstalledCameras(
                bridge.bridge_id.clone(),
            ));
        }
    }
    Ok(camera_ids)
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn synology_credential_location(
    vault_ref: &VaultRef,
) -> Result<PairingCredentialLocation, SynologyPairingServiceError> {
    let key = vault_record_key(vault_ref).ok_or_else(|| {
        SynologyPairingServiceError::ExistingCredentialReference(vault_ref.clone())
    })?;
    Ok(PairingCredentialLocation::new(
        vault_ref.clone(),
        SYNOLOGY_VAULT_NAMESPACE,
        key,
    )?)
}

fn new_transaction_id() -> Result<String, SynologyPairingServiceError> {
    let random: [u8; 24] =
        random_array().map_err(|error| SynologyPairingServiceError::Entropy(error.to_string()))?;
    let mut suffix = String::with_capacity(random.len() * 2);
    for byte in random {
        use std::fmt::Write as _;
        write!(&mut suffix, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(format!("synology-{suffix}"))
}

fn required_json_string(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<String, SynologyPairingServiceError> {
    object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            SynologyPairingServiceError::InvalidRequest(format!("`{field}` must be a string"))
        })
}

#[cfg(test)]
mod tests;
