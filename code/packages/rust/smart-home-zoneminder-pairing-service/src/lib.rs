//! Actor-owned ZoneMinder credential verification and recoverable durable handoff.

#![forbid(unsafe_code)]

use std::any::Any;
use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use actor::{ActorError, ActorResult, ActorSystem, Message};
use chief_of_staff_daemon_secret_file::{read_owner_only_secret, SecretFileError};
use coding_adventures_csprng::random_array;
use coding_adventures_vault_sealed_store::SealedStore;
use coding_adventures_zeroize::Zeroizing;
use smart_home_controller_runtime::{ControllerPersistenceError, SmartHomeControllerRuntime};
use smart_home_core::{
    AgentId, Bridge, BridgeId, IntegrationId, Metadata, ProtocolFamily, VaultRef,
};
use smart_home_pairing_transaction::{
    PairingCredentialLocation, PairingTransactionCoordinator, PairingTransactionError,
    PairingTransactionOutcome, PairingTransactionRequest,
};
use smart_home_runtime::{
    PairingSessionStatus, RuntimeCompletePairingToolRequest, RuntimeError, RuntimePairingSessionId,
    SmartHomeRuntime,
};
use smart_home_zoneminder_integration::{
    ZoneMinderClient, ZoneMinderConfig, ZoneMinderCredentials, ZoneMinderError,
    ZoneMinderLanTransport, PROTOCOL_ID,
};
use smart_home_zoneminder_snapshot_host::{
    encode_zoneminder_credentials, ZoneMinderSnapshotHostError, ZONEMINDER_VAULT_NAMESPACE,
    ZONEMINDER_VAULT_REF_PREFIX,
};
use storage_core::{Revision, StorageBackend};

pub const PAIR_REQUEST_CONTENT_TYPE: &str =
    "application/vnd.smart-home.zoneminder-pairing-request+json";
const ZONEMINDER_INTEGRATION_ID: &str = "zoneminder";
const HTTPS_ENDPOINT_KIND: &str = "https_endpoint";
const MONITOR_ID_KIND: &str = "monitor_id";

#[derive(Debug)]
pub enum ZoneMinderPairingServiceError {
    UnknownSession(RuntimePairingSessionId),
    SessionNotPending {
        session_id: RuntimePairingSessionId,
        status: PairingSessionStatus,
    },
    UnknownBridge(BridgeId),
    WrongIntegration(IntegrationId),
    MissingBridgeAddress(BridgeId),
    InvalidHttpsEndpoint(BridgeId),
    InvalidInstalledMonitors(BridgeId),
    MonitorCorrespondence,
    InvalidRequest(String),
    SecretInput(&'static str),
    ZoneMinder(ZoneMinderError),
    CredentialEncoding(ZoneMinderSnapshotHostError),
    Runtime(RuntimeError),
    Controller(ControllerPersistenceError),
    Transaction(PairingTransactionError),
    Entropy(String),
    MissingDurableRuntime,
    ExistingCredentialReference(VaultRef),
    TransactionRolledBack(String),
}

impl fmt::Display for ZoneMinderPairingServiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSession(session_id) => {
                write!(formatter, "unknown ZoneMinder pairing session {session_id}")
            }
            Self::SessionNotPending { session_id, status } => write!(
                formatter,
                "ZoneMinder pairing session {session_id} is not pending user presence ({status:?})"
            ),
            Self::UnknownBridge(bridge_id) => write!(formatter, "unknown ZoneMinder bridge {bridge_id}"),
            Self::WrongIntegration(integration_id) => write!(
                formatter,
                "pairing service only accepts ZoneMinder bridges, got integration {integration_id}"
            ),
            Self::MissingBridgeAddress(bridge_id) => {
                write!(formatter, "ZoneMinder bridge {bridge_id} has no HTTPS address")
            }
            Self::InvalidHttpsEndpoint(bridge_id) => write!(
                formatter,
                "ZoneMinder bridge {bridge_id} must have one exact HTTPS endpoint identifier"
            ),
            Self::InvalidInstalledMonitors(bridge_id) => write!(
                formatter,
                "ZoneMinder bridge {bridge_id} has ambiguous installed monitor identifiers"
            ),
            Self::MonitorCorrespondence => formatter.write_str(
                "ZoneMinder credential verification did not match the installed monitor set",
            ),
            Self::InvalidRequest(message) => {
                write!(formatter, "invalid ZoneMinder pairing request: {message}")
            }
            Self::SecretInput(message) => write!(formatter, "ZoneMinder secret input failed: {message}"),
            Self::ZoneMinder(error) => write!(formatter, "ZoneMinder credential verification failed: {error}"),
            Self::CredentialEncoding(_) => {
                formatter.write_str("ZoneMinder credential envelope encoding failed")
            }
            Self::Runtime(error) => write!(formatter, "ZoneMinder runtime completion failed: {error}"),
            Self::Controller(error) => write!(formatter, "ZoneMinder controller failed: {error}"),
            Self::Transaction(error) => write!(formatter, "ZoneMinder pairing transaction failed: {error}"),
            Self::Entropy(message) => write!(
                formatter,
                "ZoneMinder pairing transaction generation failed: {message}"
            ),
            Self::MissingDurableRuntime => {
                formatter.write_str("ZoneMinder pairing requires a durable runtime snapshot")
            }
            Self::ExistingCredentialReference(vault_ref) => write!(
                formatter,
                "existing ZoneMinder credential reference is outside the ZoneMinder Vault namespace: {vault_ref}"
            ),
            Self::TransactionRolledBack(transaction_id) => write!(
                formatter,
                "ZoneMinder pairing transaction {transaction_id} rolled back before runtime commit"
            ),
        }
    }
}

impl std::error::Error for ZoneMinderPairingServiceError {}

impl From<ZoneMinderError> for ZoneMinderPairingServiceError {
    fn from(error: ZoneMinderError) -> Self {
        Self::ZoneMinder(error)
    }
}

impl From<ZoneMinderSnapshotHostError> for ZoneMinderPairingServiceError {
    fn from(error: ZoneMinderSnapshotHostError) -> Self {
        Self::CredentialEncoding(error)
    }
}

impl From<RuntimeError> for ZoneMinderPairingServiceError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<ControllerPersistenceError> for ZoneMinderPairingServiceError {
    fn from(error: ControllerPersistenceError) -> Self {
        Self::Controller(error)
    }
}

impl From<PairingTransactionError> for ZoneMinderPairingServiceError {
    fn from(error: PairingTransactionError) -> Self {
        Self::Transaction(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneMinderPairingRequest {
    pub session_id: RuntimePairingSessionId,
    pub principal_id: AgentId,
    pub expected_runtime_revision: Revision,
    pub completed_at_ms: u64,
}

impl ZoneMinderPairingRequest {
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

    pub fn into_message(self, sender_id: &str) -> Result<Message, ZoneMinderPairingServiceError> {
        let payload = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1,
            "session_id": self.session_id.as_str(),
            "principal_id": self.principal_id.as_str(),
            "expected_runtime_revision": self.expected_runtime_revision.as_str(),
            "completed_at_ms": self.completed_at_ms,
        }))
        .map_err(|error| ZoneMinderPairingServiceError::InvalidRequest(error.to_string()))?;
        Ok(Message::new(
            sender_id,
            PAIR_REQUEST_CONTENT_TYPE,
            payload,
            None,
        ))
    }

    fn from_message(message: &Message) -> Result<Self, ZoneMinderPairingServiceError> {
        if message.content_type != PAIR_REQUEST_CONTENT_TYPE {
            return Err(ZoneMinderPairingServiceError::InvalidRequest(format!(
                "message content type must be `{PAIR_REQUEST_CONTENT_TYPE}`"
            )));
        }
        let value: serde_json::Value = serde_json::from_slice(&message.payload)
            .map_err(|error| ZoneMinderPairingServiceError::InvalidRequest(error.to_string()))?;
        let object = value.as_object().ok_or_else(|| {
            ZoneMinderPairingServiceError::InvalidRequest(
                "message body must be an object".to_string(),
            )
        })?;
        if object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            != Some(1)
        {
            return Err(ZoneMinderPairingServiceError::InvalidRequest(
                "unsupported schema_version".to_string(),
            ));
        }
        Ok(Self::new(
            RuntimePairingSessionId::trusted(required_json_string(object, "session_id")?),
            AgentId::new(required_json_string(object, "principal_id")?).map_err(|error| {
                ZoneMinderPairingServiceError::InvalidRequest(error.to_string())
            })?,
            Revision::new(required_json_string(object, "expected_runtime_revision")?).map_err(
                |error| ZoneMinderPairingServiceError::InvalidRequest(error.to_string()),
            )?,
            object
                .get("completed_at_ms")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| {
                    ZoneMinderPairingServiceError::InvalidRequest(
                        "completed_at_ms must be a non-negative integer".to_string(),
                    )
                })?,
        ))
    }
}

pub struct ZoneMinderCredentialSecret {
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl ZoneMinderCredentialSecret {
    pub fn new(
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, ZoneMinderPairingServiceError> {
        let username = Zeroizing::new(username.into());
        let password = Zeroizing::new(password.into());
        ZoneMinderCredentials::new(username.as_str(), password.as_str())?;
        Ok(Self { username, password })
    }

    fn username(&self) -> &str {
        self.username.as_str()
    }

    fn password(&self) -> &str {
        self.password.as_str()
    }
}

impl fmt::Debug for ZoneMinderCredentialSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ZoneMinderCredentialSecret([REDACTED])")
    }
}

pub trait ZoneMinderCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<ZoneMinderCredentialSecret, ZoneMinderPairingServiceError>;
}

pub struct OwnerOnlyZoneMinderCredentialInput {
    bridge_id: BridgeId,
    username_path: PathBuf,
    username_length: usize,
    password_path: PathBuf,
    password_length: usize,
    consumed: bool,
}

impl OwnerOnlyZoneMinderCredentialInput {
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
    ) -> Result<Zeroizing<String>, ZoneMinderPairingServiceError> {
        let bytes = read_owner_only_secret(path, length).map_err(map_secret_file_error)?;
        let value = std::str::from_utf8(bytes.as_slice())
            .map_err(|_| ZoneMinderPairingServiceError::SecretInput("secret is not UTF-8"))?;
        Ok(Zeroizing::new(value.to_string()))
    }
}

impl fmt::Debug for OwnerOnlyZoneMinderCredentialInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OwnerOnlyZoneMinderCredentialInput")
            .field("bridge_id", &self.bridge_id)
            .field("paths", &"[REDACTED]")
            .field("consumed", &self.consumed)
            .finish()
    }
}

impl ZoneMinderCredentialInput for OwnerOnlyZoneMinderCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<ZoneMinderCredentialSecret, ZoneMinderPairingServiceError> {
        if bridge.bridge_id != self.bridge_id {
            return Err(ZoneMinderPairingServiceError::SecretInput(
                "credential input is bound to another bridge",
            ));
        }
        if self.consumed {
            return Err(ZoneMinderPairingServiceError::SecretInput(
                "credential input was already consumed",
            ));
        }
        let username = Self::read_utf8(&self.username_path, self.username_length)?;
        let password = Self::read_utf8(&self.password_path, self.password_length)?;
        let secret = ZoneMinderCredentialSecret::new(username.as_str(), password.as_str())?;
        self.consumed = true;
        Ok(secret)
    }
}

fn map_secret_file_error(error: SecretFileError) -> ZoneMinderPairingServiceError {
    let message = match error {
        SecretFileError::InvalidPath => "secret path is invalid",
        SecretFileError::ParentUnavailable => "secret parent is unavailable",
        SecretFileError::AccessFailed => "secret file is unavailable",
        SecretFileError::UnsafeFileType => "secret file type is unsafe",
        SecretFileError::InsecureOwner => "secret file owner is unsafe",
        SecretFileError::InsecurePermissions => "secret file permissions are unsafe",
        SecretFileError::InvalidLength => "secret length is invalid",
    };
    ZoneMinderPairingServiceError::SecretInput(message)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedZoneMinderNvr {
    pub monitor_count: usize,
}

pub trait ZoneMinderPairingVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &ZoneMinderCredentialSecret,
        expected_monitor_ids: &BTreeSet<u64>,
    ) -> Result<VerifiedZoneMinderNvr, ZoneMinderPairingServiceError>;
}

#[derive(Default)]
pub struct NativeZoneMinderPairingVerifier;

impl ZoneMinderPairingVerifier for NativeZoneMinderPairingVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &ZoneMinderCredentialSecret,
        expected_monitor_ids: &BTreeSet<u64>,
    ) -> Result<VerifiedZoneMinderNvr, ZoneMinderPairingServiceError> {
        let address = bridge.address.as_deref().ok_or_else(|| {
            ZoneMinderPairingServiceError::MissingBridgeAddress(bridge.bridge_id.clone())
        })?;
        let config = ZoneMinderConfig::new(
            bridge.bridge_id.clone(),
            address,
            VaultRef::trusted("vault://smart-home/zoneminder/verification-only"),
        )?;
        let credentials =
            ZoneMinderCredentials::new(credentials.username(), credentials.password())?;
        let mut client =
            ZoneMinderClient::new(config, credentials, ZoneMinderLanTransport::default())?;
        let snapshot = client.inspect()?;
        let observed_monitor_ids = snapshot
            .monitors
            .iter()
            .map(|monitor| monitor.id)
            .collect::<BTreeSet<_>>();
        validate_monitor_correspondence(expected_monitor_ids, &observed_monitor_ids)?;
        Ok(VerifiedZoneMinderNvr {
            monitor_count: observed_monitor_ids.len(),
        })
    }
}

fn validate_monitor_correspondence(
    expected_monitor_ids: &BTreeSet<u64>,
    observed_monitor_ids: &BTreeSet<u64>,
) -> Result<(), ZoneMinderPairingServiceError> {
    if observed_monitor_ids.is_empty()
        || (!expected_monitor_ids.is_empty() && observed_monitor_ids != expected_monitor_ids)
    {
        Err(ZoneMinderPairingServiceError::MonitorCorrespondence)
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoneMinderPairingServiceSnapshot {
    pub request_count: u64,
    pub completed_count: u64,
    pub failed_count: u64,
    pub recovered_transaction_count: u64,
    pub last_completed_at_ms: Option<u64>,
    pub last_bridge_id: Option<BridgeId>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneMinderPairingReport {
    pub session_id: RuntimePairingSessionId,
    pub bridge_id: BridgeId,
    pub vault_ref: VaultRef,
    pub completed_at_ms: u64,
    pub monitor_count: usize,
}

pub struct ZoneMinderPairingServiceActorState<I, V, J, R> {
    controller: SmartHomeControllerRuntime<R>,
    journal_backend: J,
    vault: Arc<SealedStore>,
    credential_input: I,
    verifier: V,
    snapshot: ZoneMinderPairingServiceSnapshot,
    last_report: Option<ZoneMinderPairingReport>,
}

impl<I, V, J, R> ZoneMinderPairingServiceActorState<I, V, J, R>
where
    I: ZoneMinderCredentialInput,
    V: ZoneMinderPairingVerifier,
    J: StorageBackend,
    R: StorageBackend,
{
    pub fn restore(
        journal_backend: J,
        vault: Arc<SealedStore>,
        controller: SmartHomeControllerRuntime<R>,
        credential_input: I,
        verifier: V,
    ) -> Result<Self, ZoneMinderPairingServiceError> {
        controller
            .durable_snapshot()?
            .ok_or(ZoneMinderPairingServiceError::MissingDurableRuntime)?;
        let recovered_transaction_count = {
            let coordinator =
                PairingTransactionCoordinator::new(&journal_backend, &vault, &controller);
            let pending = coordinator.pending_transaction_ids()?;
            let recovered_count = pending.len() as u64;
            for transaction_id in pending {
                let _ = coordinator.recover(&transaction_id)?;
            }
            if !coordinator.pending_transaction_ids()?.is_empty() {
                return Err(ZoneMinderPairingServiceError::InvalidRequest(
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
            snapshot: ZoneMinderPairingServiceSnapshot {
                recovered_transaction_count,
                ..ZoneMinderPairingServiceSnapshot::default()
            },
            last_report: None,
        })
    }

    pub fn runtime(&self) -> Result<SmartHomeRuntime, ZoneMinderPairingServiceError> {
        Ok(self
            .controller
            .durable_snapshot()?
            .ok_or(ZoneMinderPairingServiceError::MissingDurableRuntime)?
            .runtime)
    }

    pub fn runtime_revision(&self) -> Result<Revision, ZoneMinderPairingServiceError> {
        self.controller
            .revision()?
            .ok_or(ZoneMinderPairingServiceError::MissingDurableRuntime)
    }

    pub fn snapshot(&self) -> &ZoneMinderPairingServiceSnapshot {
        &self.snapshot
    }

    pub fn last_report(&self) -> Option<&ZoneMinderPairingReport> {
        self.last_report.as_ref()
    }

    pub fn pair(
        &mut self,
        request: ZoneMinderPairingRequest,
    ) -> Result<&ZoneMinderPairingReport, ZoneMinderPairingServiceError> {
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
        request: ZoneMinderPairingRequest,
    ) -> Result<ZoneMinderPairingReport, ZoneMinderPairingServiceError> {
        let restored = self
            .controller
            .durable_snapshot()?
            .ok_or(ZoneMinderPairingServiceError::MissingDurableRuntime)?;
        let session = restored
            .runtime
            .pairing_session(&request.session_id)
            .cloned()
            .ok_or_else(|| {
                ZoneMinderPairingServiceError::UnknownSession(request.session_id.clone())
            })?;
        if session.status != PairingSessionStatus::PendingUserPresence {
            return Err(ZoneMinderPairingServiceError::SessionNotPending {
                session_id: session.session_id,
                status: session.status,
            });
        }
        let bridge = restored
            .runtime
            .registry()
            .bridge(&session.bridge_id)
            .cloned()
            .ok_or_else(|| {
                ZoneMinderPairingServiceError::UnknownBridge(session.bridge_id.clone())
            })?;
        if bridge.integration_id.as_str() != ZONEMINDER_INTEGRATION_ID {
            return Err(ZoneMinderPairingServiceError::WrongIntegration(
                bridge.integration_id,
            ));
        }
        let https_endpoint = exact_https_endpoint(&bridge)?;
        let expected_monitor_ids = installed_monitor_ids(&restored.runtime, &bridge)?;
        ZoneMinderConfig::new(
            bridge.bridge_id.clone(),
            https_endpoint.as_str(),
            VaultRef::trusted("vault://smart-home/zoneminder/validation-only"),
        )?;
        if request.expected_runtime_revision != restored.revision {
            return Err(ZoneMinderPairingServiceError::InvalidRequest(
                "expected runtime revision is stale".to_string(),
            ));
        }

        let authorization_probe = RuntimeCompletePairingToolRequest::new(
            request.session_id.clone(),
            VaultRef::trusted("vault://smart-home/zoneminder/authorization-preflight"),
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
            .verify(&bridge, &credentials, &expected_monitor_ids)?;
        let payload =
            encode_zoneminder_credentials(credentials.username(), credentials.password())?;
        let transaction_id = new_transaction_id()?;
        let vault_key = format!("{}/{}", bridge.bridge_id.as_str(), transaction_id);
        let vault_ref = VaultRef::trusted(format!("{ZONEMINDER_VAULT_REF_PREFIX}{vault_key}"));
        let new_credential = PairingCredentialLocation::new(
            vault_ref.clone(),
            ZONEMINDER_VAULT_NAMESPACE,
            vault_key,
        )?;
        let previous_credential = bridge
            .auth_ref
            .as_ref()
            .map(zoneminder_credential_location)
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
            Metadata::new("zoneminder.pairing.verified", "true"),
            Metadata::new("zoneminder.pairing.https_endpoint", https_endpoint),
            Metadata::new(
                "zoneminder.pairing.monitor_count",
                verified.monitor_count.to_string(),
            ),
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
            return Err(ZoneMinderPairingServiceError::TransactionRolledBack(
                transaction_id,
            ));
        };
        Ok(ZoneMinderPairingReport {
            session_id: request.session_id,
            bridge_id: bridge.bridge_id,
            vault_ref,
            completed_at_ms: request.completed_at_ms,
            monitor_count: verified.monitor_count,
        })
    }
}

pub fn install_zoneminder_pairing_service_actor<I, V, J, R>(
    system: &mut ActorSystem,
    actor_id: &str,
    state: ZoneMinderPairingServiceActorState<I, V, J, R>,
) -> Result<String, ActorError>
where
    I: ZoneMinderCredentialInput + 'static,
    V: ZoneMinderPairingVerifier + 'static,
    J: StorageBackend + 'static,
    R: StorageBackend + 'static,
{
    system.create_actor(
        actor_id,
        Box::new(state),
        Box::new(|state: Box<dyn Any>, message| {
            let mut state = *state
                .downcast::<ZoneMinderPairingServiceActorState<I, V, J, R>>()
                .expect("ZoneMinder pairing actor received the wrong state type");
            match ZoneMinderPairingRequest::from_message(message) {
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
    vault_ref.as_str().strip_prefix(ZONEMINDER_VAULT_REF_PREFIX)
}

fn exact_https_endpoint(bridge: &Bridge) -> Result<String, ZoneMinderPairingServiceError> {
    let matches = bridge
        .identifiers
        .iter()
        .filter(|identifier| {
            identifier.family == ProtocolFamily::Vendor(PROTOCOL_ID.to_string())
                && identifier.kind == HTTPS_ENDPOINT_KIND
        })
        .collect::<Vec<_>>();
    if matches.len() != 1
        || bridge.address.as_deref() != Some(matches[0].value.as_str())
        || !matches[0].value.starts_with("https://")
    {
        return Err(ZoneMinderPairingServiceError::InvalidHttpsEndpoint(
            bridge.bridge_id.clone(),
        ));
    }
    Ok(matches[0].value.clone())
}

fn installed_monitor_ids(
    runtime: &SmartHomeRuntime,
    bridge: &Bridge,
) -> Result<BTreeSet<u64>, ZoneMinderPairingServiceError> {
    let expected_family = ProtocolFamily::Vendor(PROTOCOL_ID.to_string());
    let mut monitor_ids = BTreeSet::new();
    for device in runtime.registry().devices_for_bridge(&bridge.bridge_id) {
        let matches = device
            .identifiers
            .iter()
            .filter(|identifier| {
                identifier.family == expected_family && identifier.kind == MONITOR_ID_KIND
            })
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(ZoneMinderPairingServiceError::InvalidInstalledMonitors(
                bridge.bridge_id.clone(),
            ));
        }
        let monitor_id = matches[0]
            .value
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| {
                ZoneMinderPairingServiceError::InvalidInstalledMonitors(bridge.bridge_id.clone())
            })?;
        if !monitor_ids.insert(monitor_id) {
            return Err(ZoneMinderPairingServiceError::InvalidInstalledMonitors(
                bridge.bridge_id.clone(),
            ));
        }
    }
    Ok(monitor_ids)
}

fn zoneminder_credential_location(
    vault_ref: &VaultRef,
) -> Result<PairingCredentialLocation, ZoneMinderPairingServiceError> {
    let key = vault_record_key(vault_ref).ok_or_else(|| {
        ZoneMinderPairingServiceError::ExistingCredentialReference(vault_ref.clone())
    })?;
    Ok(PairingCredentialLocation::new(
        vault_ref.clone(),
        ZONEMINDER_VAULT_NAMESPACE,
        key,
    )?)
}

fn new_transaction_id() -> Result<String, ZoneMinderPairingServiceError> {
    let random: [u8; 24] = random_array()
        .map_err(|error| ZoneMinderPairingServiceError::Entropy(error.to_string()))?;
    let mut suffix = String::with_capacity(random.len() * 2);
    for byte in random {
        use std::fmt::Write as _;
        write!(&mut suffix, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(format!("zoneminder-{suffix}"))
}

fn required_json_string(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<String, ZoneMinderPairingServiceError> {
    object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            ZoneMinderPairingServiceError::InvalidRequest(format!("`{field}` must be a string"))
        })
}

#[cfg(test)]
mod tests;
