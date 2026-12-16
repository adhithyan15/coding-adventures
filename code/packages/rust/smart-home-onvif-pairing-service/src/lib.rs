//! Actor-owned ONVIF credential verification and recoverable durable handoff.

#![forbid(unsafe_code)]

use std::any::Any;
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
use smart_home_onvif_integration::{
    OnvifClient, OnvifCredentials, OnvifError, OnvifLanTransport, OnvifOriginPolicy,
};
use smart_home_onvif_snapshot_host::{
    encode_onvif_credentials, OnvifSnapshotHostError, ONVIF_VAULT_NAMESPACE, ONVIF_VAULT_REF_PREFIX,
};
use smart_home_pairing_transaction::{
    PairingCredentialLocation, PairingTransactionCoordinator, PairingTransactionError,
    PairingTransactionOutcome, PairingTransactionRequest,
};
use smart_home_runtime::{
    PairingSessionStatus, RuntimeCompletePairingToolRequest, RuntimeError, RuntimePairingSessionId,
    SmartHomeRuntime,
};
use storage_core::{Revision, StorageBackend};

pub const PAIR_REQUEST_CONTENT_TYPE: &str = "application/vnd.smart-home.onvif-pairing-request+json";
const ONVIF_INTEGRATION_ID: &str = "onvif";
const ENDPOINT_REFERENCE_KIND: &str = "endpoint_reference";

#[derive(Debug)]
pub enum OnvifPairingServiceError {
    UnknownSession(RuntimePairingSessionId),
    SessionNotPending {
        session_id: RuntimePairingSessionId,
        status: PairingSessionStatus,
    },
    UnknownBridge(BridgeId),
    WrongIntegration(IntegrationId),
    MissingBridgeAddress(BridgeId),
    InvalidEndpointReference(BridgeId),
    InvalidRequest(String),
    SecretInput(&'static str),
    Onvif(OnvifError),
    CredentialEncoding(OnvifSnapshotHostError),
    Runtime(RuntimeError),
    Controller(ControllerPersistenceError),
    Transaction(PairingTransactionError),
    Entropy(String),
    MissingDurableRuntime,
    ExistingCredentialReference(VaultRef),
    TransactionRolledBack(String),
}

impl fmt::Display for OnvifPairingServiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSession(session_id) => {
                write!(formatter, "unknown ONVIF pairing session {session_id}")
            }
            Self::SessionNotPending { session_id, status } => write!(
                formatter,
                "ONVIF pairing session {session_id} is not pending user presence ({status:?})"
            ),
            Self::UnknownBridge(bridge_id) => write!(formatter, "unknown ONVIF bridge {bridge_id}"),
            Self::WrongIntegration(integration_id) => write!(
                formatter,
                "pairing service only accepts ONVIF bridges, got integration {integration_id}"
            ),
            Self::MissingBridgeAddress(bridge_id) => {
                write!(formatter, "ONVIF bridge {bridge_id} has no device-service address")
            }
            Self::InvalidEndpointReference(bridge_id) => write!(
                formatter,
                "ONVIF bridge {bridge_id} must have exactly one endpoint reference"
            ),
            Self::InvalidRequest(message) => {
                write!(formatter, "invalid ONVIF pairing request: {message}")
            }
            Self::SecretInput(message) => write!(formatter, "ONVIF secret input failed: {message}"),
            Self::Onvif(error) => write!(formatter, "ONVIF credential verification failed: {error}"),
            Self::CredentialEncoding(_) => {
                formatter.write_str("ONVIF credential envelope encoding failed")
            }
            Self::Runtime(error) => write!(formatter, "ONVIF runtime completion failed: {error}"),
            Self::Controller(error) => write!(formatter, "ONVIF controller failed: {error}"),
            Self::Transaction(error) => write!(formatter, "ONVIF pairing transaction failed: {error}"),
            Self::Entropy(message) => write!(
                formatter,
                "ONVIF pairing transaction generation failed: {message}"
            ),
            Self::MissingDurableRuntime => {
                formatter.write_str("ONVIF pairing requires a durable runtime snapshot")
            }
            Self::ExistingCredentialReference(vault_ref) => write!(
                formatter,
                "existing ONVIF credential reference is outside the ONVIF Vault namespace: {vault_ref}"
            ),
            Self::TransactionRolledBack(transaction_id) => write!(
                formatter,
                "ONVIF pairing transaction {transaction_id} rolled back before runtime commit"
            ),
        }
    }
}

impl std::error::Error for OnvifPairingServiceError {}

impl From<OnvifError> for OnvifPairingServiceError {
    fn from(error: OnvifError) -> Self {
        Self::Onvif(error)
    }
}

impl From<OnvifSnapshotHostError> for OnvifPairingServiceError {
    fn from(error: OnvifSnapshotHostError) -> Self {
        Self::CredentialEncoding(error)
    }
}

impl From<RuntimeError> for OnvifPairingServiceError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<ControllerPersistenceError> for OnvifPairingServiceError {
    fn from(error: ControllerPersistenceError) -> Self {
        Self::Controller(error)
    }
}

impl From<PairingTransactionError> for OnvifPairingServiceError {
    fn from(error: PairingTransactionError) -> Self {
        Self::Transaction(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnvifPairingRequest {
    pub session_id: RuntimePairingSessionId,
    pub principal_id: AgentId,
    pub expected_runtime_revision: Revision,
    pub completed_at_ms: u64,
}

impl OnvifPairingRequest {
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

    pub fn into_message(self, sender_id: &str) -> Result<Message, OnvifPairingServiceError> {
        let payload = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1,
            "session_id": self.session_id.as_str(),
            "principal_id": self.principal_id.as_str(),
            "expected_runtime_revision": self.expected_runtime_revision.as_str(),
            "completed_at_ms": self.completed_at_ms,
        }))
        .map_err(|error| OnvifPairingServiceError::InvalidRequest(error.to_string()))?;
        Ok(Message::new(
            sender_id,
            PAIR_REQUEST_CONTENT_TYPE,
            payload,
            None,
        ))
    }

    fn from_message(message: &Message) -> Result<Self, OnvifPairingServiceError> {
        if message.content_type != PAIR_REQUEST_CONTENT_TYPE {
            return Err(OnvifPairingServiceError::InvalidRequest(format!(
                "message content type must be `{PAIR_REQUEST_CONTENT_TYPE}`"
            )));
        }
        let value: serde_json::Value = serde_json::from_slice(&message.payload)
            .map_err(|error| OnvifPairingServiceError::InvalidRequest(error.to_string()))?;
        let object = value.as_object().ok_or_else(|| {
            OnvifPairingServiceError::InvalidRequest("message body must be an object".to_string())
        })?;
        if object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            != Some(1)
        {
            return Err(OnvifPairingServiceError::InvalidRequest(
                "unsupported schema_version".to_string(),
            ));
        }
        Ok(Self::new(
            RuntimePairingSessionId::trusted(required_json_string(object, "session_id")?),
            AgentId::new(required_json_string(object, "principal_id")?)
                .map_err(|error| OnvifPairingServiceError::InvalidRequest(error.to_string()))?,
            Revision::new(required_json_string(object, "expected_runtime_revision")?)
                .map_err(|error| OnvifPairingServiceError::InvalidRequest(error.to_string()))?,
            object
                .get("completed_at_ms")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| {
                    OnvifPairingServiceError::InvalidRequest(
                        "completed_at_ms must be a non-negative integer".to_string(),
                    )
                })?,
        ))
    }
}

pub struct OnvifCredentialSecret {
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl OnvifCredentialSecret {
    pub fn new(
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, OnvifPairingServiceError> {
        let username = Zeroizing::new(username.into());
        let password = Zeroizing::new(password.into());
        OnvifCredentials::new(username.as_str(), password.as_str())?;
        Ok(Self { username, password })
    }

    fn username(&self) -> &str {
        self.username.as_str()
    }

    fn password(&self) -> &str {
        self.password.as_str()
    }
}

impl fmt::Debug for OnvifCredentialSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OnvifCredentialSecret([REDACTED])")
    }
}

pub trait OnvifCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<OnvifCredentialSecret, OnvifPairingServiceError>;
}

pub struct OwnerOnlyOnvifCredentialInput {
    bridge_id: BridgeId,
    username_path: PathBuf,
    username_length: usize,
    password_path: PathBuf,
    password_length: usize,
    consumed: bool,
}

impl OwnerOnlyOnvifCredentialInput {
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
    ) -> Result<Zeroizing<String>, OnvifPairingServiceError> {
        let bytes = read_owner_only_secret(path, length).map_err(map_secret_file_error)?;
        let value = std::str::from_utf8(bytes.as_slice())
            .map_err(|_| OnvifPairingServiceError::SecretInput("secret is not UTF-8"))?;
        Ok(Zeroizing::new(value.to_string()))
    }
}

impl fmt::Debug for OwnerOnlyOnvifCredentialInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OwnerOnlyOnvifCredentialInput")
            .field("bridge_id", &self.bridge_id)
            .field("paths", &"[REDACTED]")
            .field("consumed", &self.consumed)
            .finish()
    }
}

impl OnvifCredentialInput for OwnerOnlyOnvifCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<OnvifCredentialSecret, OnvifPairingServiceError> {
        if bridge.bridge_id != self.bridge_id {
            return Err(OnvifPairingServiceError::SecretInput(
                "credential input is bound to another bridge",
            ));
        }
        if self.consumed {
            return Err(OnvifPairingServiceError::SecretInput(
                "credential input was already consumed",
            ));
        }
        let username = Self::read_utf8(&self.username_path, self.username_length)?;
        let password = Self::read_utf8(&self.password_path, self.password_length)?;
        let secret = OnvifCredentialSecret::new(username.as_str(), password.as_str())?;
        self.consumed = true;
        Ok(secret)
    }
}

fn map_secret_file_error(error: SecretFileError) -> OnvifPairingServiceError {
    let message = match error {
        SecretFileError::InvalidPath => "secret path is invalid",
        SecretFileError::ParentUnavailable => "secret parent is unavailable",
        SecretFileError::AccessFailed => "secret file is unavailable",
        SecretFileError::UnsafeFileType => "secret file type is unsafe",
        SecretFileError::InsecureOwner => "secret file owner is unsafe",
        SecretFileError::InsecurePermissions => "secret file permissions are unsafe",
        SecretFileError::InvalidLength => "secret length is invalid",
    };
    OnvifPairingServiceError::SecretInput(message)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedOnvifCamera {
    pub profile_count: usize,
}

pub trait OnvifPairingVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &OnvifCredentialSecret,
    ) -> Result<VerifiedOnvifCamera, OnvifPairingServiceError>;
}

#[derive(Default)]
pub struct NativeOnvifPairingVerifier;

impl OnvifPairingVerifier for NativeOnvifPairingVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &OnvifCredentialSecret,
    ) -> Result<VerifiedOnvifCamera, OnvifPairingServiceError> {
        let address = bridge.address.as_deref().ok_or_else(|| {
            OnvifPairingServiceError::MissingBridgeAddress(bridge.bridge_id.clone())
        })?;
        let origin = OnvifOriginPolicy::review_with_system_resolver(address, false)?;
        let credentials = OnvifCredentials::new(credentials.username(), credentials.password())?;
        let mut client = OnvifClient::new(OnvifLanTransport::default(), origin);
        let snapshot = client.inspect_camera(address, &credentials)?;
        Ok(VerifiedOnvifCamera {
            profile_count: snapshot.profiles.len(),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnvifPairingServiceSnapshot {
    pub request_count: u64,
    pub completed_count: u64,
    pub failed_count: u64,
    pub recovered_transaction_count: u64,
    pub last_completed_at_ms: Option<u64>,
    pub last_bridge_id: Option<BridgeId>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnvifPairingReport {
    pub session_id: RuntimePairingSessionId,
    pub bridge_id: BridgeId,
    pub vault_ref: VaultRef,
    pub completed_at_ms: u64,
    pub profile_count: usize,
}

pub struct OnvifPairingServiceActorState<I, V, J, R> {
    controller: SmartHomeControllerRuntime<R>,
    journal_backend: J,
    vault: Arc<SealedStore>,
    credential_input: I,
    verifier: V,
    snapshot: OnvifPairingServiceSnapshot,
    last_report: Option<OnvifPairingReport>,
}

impl<I, V, J, R> OnvifPairingServiceActorState<I, V, J, R>
where
    I: OnvifCredentialInput,
    V: OnvifPairingVerifier,
    J: StorageBackend,
    R: StorageBackend,
{
    pub fn restore(
        journal_backend: J,
        vault: Arc<SealedStore>,
        controller: SmartHomeControllerRuntime<R>,
        credential_input: I,
        verifier: V,
    ) -> Result<Self, OnvifPairingServiceError> {
        controller
            .durable_snapshot()?
            .ok_or(OnvifPairingServiceError::MissingDurableRuntime)?;
        let recovered_transaction_count = {
            let coordinator =
                PairingTransactionCoordinator::new(&journal_backend, &vault, &controller);
            let pending = coordinator.pending_transaction_ids()?;
            let recovered_count = pending.len() as u64;
            for transaction_id in pending {
                let _ = coordinator.recover(&transaction_id)?;
            }
            if !coordinator.pending_transaction_ids()?.is_empty() {
                return Err(OnvifPairingServiceError::InvalidRequest(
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
            snapshot: OnvifPairingServiceSnapshot {
                recovered_transaction_count,
                ..OnvifPairingServiceSnapshot::default()
            },
            last_report: None,
        })
    }

    pub fn runtime(&self) -> Result<SmartHomeRuntime, OnvifPairingServiceError> {
        Ok(self
            .controller
            .durable_snapshot()?
            .ok_or(OnvifPairingServiceError::MissingDurableRuntime)?
            .runtime)
    }

    pub fn runtime_revision(&self) -> Result<Revision, OnvifPairingServiceError> {
        self.controller
            .revision()?
            .ok_or(OnvifPairingServiceError::MissingDurableRuntime)
    }

    pub fn snapshot(&self) -> &OnvifPairingServiceSnapshot {
        &self.snapshot
    }

    pub fn last_report(&self) -> Option<&OnvifPairingReport> {
        self.last_report.as_ref()
    }

    pub fn pair(
        &mut self,
        request: OnvifPairingRequest,
    ) -> Result<&OnvifPairingReport, OnvifPairingServiceError> {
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
        request: OnvifPairingRequest,
    ) -> Result<OnvifPairingReport, OnvifPairingServiceError> {
        let restored = self
            .controller
            .durable_snapshot()?
            .ok_or(OnvifPairingServiceError::MissingDurableRuntime)?;
        let session = restored
            .runtime
            .pairing_session(&request.session_id)
            .cloned()
            .ok_or_else(|| OnvifPairingServiceError::UnknownSession(request.session_id.clone()))?;
        if session.status != PairingSessionStatus::PendingUserPresence {
            return Err(OnvifPairingServiceError::SessionNotPending {
                session_id: session.session_id,
                status: session.status,
            });
        }
        let bridge = restored
            .runtime
            .registry()
            .bridge(&session.bridge_id)
            .cloned()
            .ok_or_else(|| OnvifPairingServiceError::UnknownBridge(session.bridge_id.clone()))?;
        if bridge.integration_id.as_str() != ONVIF_INTEGRATION_ID {
            return Err(OnvifPairingServiceError::WrongIntegration(
                bridge.integration_id,
            ));
        }
        let endpoint_reference = exact_endpoint_reference(&bridge)?;
        if bridge.address.as_deref().is_none_or(str::is_empty) {
            return Err(OnvifPairingServiceError::MissingBridgeAddress(
                bridge.bridge_id,
            ));
        }
        if request.expected_runtime_revision != restored.revision {
            return Err(OnvifPairingServiceError::InvalidRequest(
                "expected runtime revision is stale".to_string(),
            ));
        }

        let authorization_probe = RuntimeCompletePairingToolRequest::new(
            request.session_id.clone(),
            VaultRef::trusted("vault://smart-home/onvif/authorization-preflight"),
            request.completed_at_ms,
        );
        restored.runtime.clone().execute_complete_pairing_tool(
            request.principal_id.clone(),
            authorization_probe,
            request.completed_at_ms,
        )?;

        let credentials = self.credential_input.take_for_bridge(&bridge)?;
        let verified = self.verifier.verify(&bridge, &credentials)?;
        let payload = encode_onvif_credentials(credentials.username(), credentials.password())?;
        let transaction_id = new_transaction_id()?;
        let vault_key = format!("{}/{}", bridge.bridge_id.as_str(), transaction_id);
        let vault_ref = VaultRef::trusted(format!("{ONVIF_VAULT_REF_PREFIX}{vault_key}"));
        let new_credential =
            PairingCredentialLocation::new(vault_ref.clone(), ONVIF_VAULT_NAMESPACE, vault_key)?;
        let previous_credential = bridge
            .auth_ref
            .as_ref()
            .map(onvif_credential_location)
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
            Metadata::new("onvif.pairing.verified", "true"),
            Metadata::new("onvif.pairing.endpoint_reference", endpoint_reference),
            Metadata::new(
                "onvif.pairing.profile_count",
                verified.profile_count.to_string(),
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
            return Err(OnvifPairingServiceError::TransactionRolledBack(
                transaction_id,
            ));
        };
        Ok(OnvifPairingReport {
            session_id: request.session_id,
            bridge_id: bridge.bridge_id,
            vault_ref,
            completed_at_ms: request.completed_at_ms,
            profile_count: verified.profile_count,
        })
    }
}

pub fn install_onvif_pairing_service_actor<I, V, J, R>(
    system: &mut ActorSystem,
    actor_id: &str,
    state: OnvifPairingServiceActorState<I, V, J, R>,
) -> Result<String, ActorError>
where
    I: OnvifCredentialInput + 'static,
    V: OnvifPairingVerifier + 'static,
    J: StorageBackend + 'static,
    R: StorageBackend + 'static,
{
    system.create_actor(
        actor_id,
        Box::new(state),
        Box::new(|state: Box<dyn Any>, message| {
            let mut state = *state
                .downcast::<OnvifPairingServiceActorState<I, V, J, R>>()
                .expect("ONVIF pairing actor received the wrong state type");
            match OnvifPairingRequest::from_message(message) {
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
    vault_ref.as_str().strip_prefix(ONVIF_VAULT_REF_PREFIX)
}

fn exact_endpoint_reference(bridge: &Bridge) -> Result<String, OnvifPairingServiceError> {
    let matches = bridge
        .identifiers
        .iter()
        .filter(|identifier| {
            identifier.family == ProtocolFamily::Onvif && identifier.kind == ENDPOINT_REFERENCE_KIND
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 || matches[0].value.trim().is_empty() {
        return Err(OnvifPairingServiceError::InvalidEndpointReference(
            bridge.bridge_id.clone(),
        ));
    }
    Ok(matches[0].value.clone())
}

fn onvif_credential_location(
    vault_ref: &VaultRef,
) -> Result<PairingCredentialLocation, OnvifPairingServiceError> {
    let key = vault_record_key(vault_ref)
        .ok_or_else(|| OnvifPairingServiceError::ExistingCredentialReference(vault_ref.clone()))?;
    Ok(PairingCredentialLocation::new(
        vault_ref.clone(),
        ONVIF_VAULT_NAMESPACE,
        key,
    )?)
}

fn new_transaction_id() -> Result<String, OnvifPairingServiceError> {
    let random: [u8; 24] =
        random_array().map_err(|error| OnvifPairingServiceError::Entropy(error.to_string()))?;
    let mut suffix = String::with_capacity(random.len() * 2);
    for byte in random {
        use std::fmt::Write as _;
        write!(&mut suffix, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(format!("onvif-{suffix}"))
}

fn required_json_string(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<String, OnvifPairingServiceError> {
    object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            OnvifPairingServiceError::InvalidRequest(format!("`{field}` must be a string"))
        })
}

#[cfg(test)]
mod tests;
