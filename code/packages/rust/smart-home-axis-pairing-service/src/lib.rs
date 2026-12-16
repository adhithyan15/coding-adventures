//! Actor-owned Axis credential verification and recoverable durable handoff.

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
use smart_home_axis_snapshot_host::{
    encode_axis_credentials, AxisSnapshotHostError, AXIS_VAULT_NAMESPACE, AXIS_VAULT_REF_PREFIX,
};
use smart_home_axis_vapix_integration::{
    AxisClient, AxisConfig, AxisCredentials, AxisError, AxisLanTransport, INTEGRATION_ID,
    PROTOCOL_ID,
};
use smart_home_controller_runtime::{ControllerPersistenceError, SmartHomeControllerRuntime};
use smart_home_core::{
    AgentId, Bridge, BridgeId, CapabilityId, EntityKind, IntegrationId, Metadata, ProtocolFamily,
    VaultRef,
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

pub const PAIR_REQUEST_CONTENT_TYPE: &str = "application/vnd.smart-home.axis-pairing-request+json";
const HTTPS_ENDPOINT_KIND: &str = "https_endpoint";
const SERIAL_KIND: &str = "serial";
const CAMERA_CHANNEL: &str = "1";

#[derive(Debug)]
pub enum AxisPairingServiceError {
    UnknownSession(RuntimePairingSessionId),
    SessionNotPending {
        session_id: RuntimePairingSessionId,
        status: PairingSessionStatus,
    },
    UnknownBridge(BridgeId),
    WrongIntegration(IntegrationId),
    MissingBridgeAddress(BridgeId),
    InvalidHttpsEndpoint(BridgeId),
    InvalidInstalledCamera(BridgeId),
    CameraCorrespondence,
    MissingCameraCapability,
    InvalidRequest(String),
    SecretInput(&'static str),
    Axis(AxisError),
    CredentialEncoding(AxisSnapshotHostError),
    Runtime(RuntimeError),
    Controller(ControllerPersistenceError),
    Transaction(PairingTransactionError),
    Entropy(String),
    MissingDurableRuntime,
    ExistingCredentialReference(VaultRef),
    TransactionRolledBack(String),
}

impl fmt::Display for AxisPairingServiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSession(session_id) => {
                write!(formatter, "unknown Axis pairing session {session_id}")
            }
            Self::SessionNotPending { session_id, status } => write!(
                formatter,
                "Axis pairing session {session_id} is not pending user presence ({status:?})"
            ),
            Self::UnknownBridge(bridge_id) => write!(formatter, "unknown Axis bridge {bridge_id}"),
            Self::WrongIntegration(integration_id) => write!(
                formatter,
                "pairing service only accepts Axis bridges, got integration {integration_id}"
            ),
            Self::MissingBridgeAddress(bridge_id) => {
                write!(formatter, "Axis bridge {bridge_id} has no HTTPS address")
            }
            Self::InvalidHttpsEndpoint(bridge_id) => write!(
                formatter,
                "Axis bridge {bridge_id} must have one exact HTTPS endpoint identifier"
            ),
            Self::InvalidInstalledCamera(bridge_id) => write!(
                formatter,
                "Axis bridge {bridge_id} has an ambiguous installed camera identity"
            ),
            Self::CameraCorrespondence => formatter.write_str(
                "Axis credential verification did not match the installed camera identity",
            ),
            Self::MissingCameraCapability => formatter.write_str(
                "Axis credential verification did not prove enabled camera-1 JPEG snapshots",
            ),
            Self::InvalidRequest(message) => {
                write!(formatter, "invalid Axis pairing request: {message}")
            }
            Self::SecretInput(message) => write!(formatter, "Axis secret input failed: {message}"),
            Self::Axis(error) => write!(formatter, "Axis credential verification failed: {error}"),
            Self::CredentialEncoding(_) => {
                formatter.write_str("Axis credential envelope encoding failed")
            }
            Self::Runtime(error) => write!(formatter, "Axis runtime completion failed: {error}"),
            Self::Controller(error) => write!(formatter, "Axis controller failed: {error}"),
            Self::Transaction(error) => write!(formatter, "Axis pairing transaction failed: {error}"),
            Self::Entropy(message) => write!(
                formatter,
                "Axis pairing transaction generation failed: {message}"
            ),
            Self::MissingDurableRuntime => {
                formatter.write_str("Axis pairing requires a durable runtime snapshot")
            }
            Self::ExistingCredentialReference(vault_ref) => write!(
                formatter,
                "existing Axis credential reference is outside the Axis Vault namespace: {vault_ref}"
            ),
            Self::TransactionRolledBack(transaction_id) => write!(
                formatter,
                "Axis pairing transaction {transaction_id} rolled back before runtime commit"
            ),
        }
    }
}

impl std::error::Error for AxisPairingServiceError {}

impl From<AxisError> for AxisPairingServiceError {
    fn from(error: AxisError) -> Self {
        Self::Axis(error)
    }
}

impl From<AxisSnapshotHostError> for AxisPairingServiceError {
    fn from(error: AxisSnapshotHostError) -> Self {
        Self::CredentialEncoding(error)
    }
}

impl From<RuntimeError> for AxisPairingServiceError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<ControllerPersistenceError> for AxisPairingServiceError {
    fn from(error: ControllerPersistenceError) -> Self {
        Self::Controller(error)
    }
}

impl From<PairingTransactionError> for AxisPairingServiceError {
    fn from(error: PairingTransactionError) -> Self {
        Self::Transaction(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxisPairingRequest {
    pub session_id: RuntimePairingSessionId,
    pub principal_id: AgentId,
    pub expected_runtime_revision: Revision,
    pub completed_at_ms: u64,
}

impl AxisPairingRequest {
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

    pub fn into_message(self, sender_id: &str) -> Result<Message, AxisPairingServiceError> {
        let payload = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1,
            "session_id": self.session_id.as_str(),
            "principal_id": self.principal_id.as_str(),
            "expected_runtime_revision": self.expected_runtime_revision.as_str(),
            "completed_at_ms": self.completed_at_ms,
        }))
        .map_err(|error| AxisPairingServiceError::InvalidRequest(error.to_string()))?;
        Ok(Message::new(
            sender_id,
            PAIR_REQUEST_CONTENT_TYPE,
            payload,
            None,
        ))
    }

    fn from_message(message: &Message) -> Result<Self, AxisPairingServiceError> {
        if message.content_type != PAIR_REQUEST_CONTENT_TYPE {
            return Err(AxisPairingServiceError::InvalidRequest(format!(
                "message content type must be `{PAIR_REQUEST_CONTENT_TYPE}`"
            )));
        }
        let value: serde_json::Value = serde_json::from_slice(&message.payload)
            .map_err(|error| AxisPairingServiceError::InvalidRequest(error.to_string()))?;
        let object = value.as_object().ok_or_else(|| {
            AxisPairingServiceError::InvalidRequest("message body must be an object".to_string())
        })?;
        if object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            != Some(1)
        {
            return Err(AxisPairingServiceError::InvalidRequest(
                "unsupported schema_version".to_string(),
            ));
        }
        Ok(Self::new(
            RuntimePairingSessionId::trusted(required_json_string(object, "session_id")?),
            AgentId::new(required_json_string(object, "principal_id")?)
                .map_err(|error| AxisPairingServiceError::InvalidRequest(error.to_string()))?,
            Revision::new(required_json_string(object, "expected_runtime_revision")?)
                .map_err(|error| AxisPairingServiceError::InvalidRequest(error.to_string()))?,
            object
                .get("completed_at_ms")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| {
                    AxisPairingServiceError::InvalidRequest(
                        "completed_at_ms must be a non-negative integer".to_string(),
                    )
                })?,
        ))
    }
}

pub struct AxisCredentialSecret {
    username: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl AxisCredentialSecret {
    pub fn new(
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, AxisPairingServiceError> {
        let username = Zeroizing::new(username.into());
        let password = Zeroizing::new(password.into());
        AxisCredentials::new(username.as_str(), password.as_str())?;
        Ok(Self { username, password })
    }

    fn username(&self) -> &str {
        self.username.as_str()
    }

    fn password(&self) -> &str {
        self.password.as_str()
    }
}

impl fmt::Debug for AxisCredentialSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AxisCredentialSecret([REDACTED])")
    }
}

pub trait AxisCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<AxisCredentialSecret, AxisPairingServiceError>;
}

pub struct OwnerOnlyAxisCredentialInput {
    bridge_id: BridgeId,
    username_path: PathBuf,
    username_length: usize,
    password_path: PathBuf,
    password_length: usize,
    consumed: bool,
}

impl OwnerOnlyAxisCredentialInput {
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

    fn read_utf8(path: &Path, length: usize) -> Result<Zeroizing<String>, AxisPairingServiceError> {
        let bytes = read_owner_only_secret(path, length).map_err(map_secret_file_error)?;
        let value = std::str::from_utf8(bytes.as_slice())
            .map_err(|_| AxisPairingServiceError::SecretInput("secret is not UTF-8"))?;
        Ok(Zeroizing::new(value.to_string()))
    }
}

impl fmt::Debug for OwnerOnlyAxisCredentialInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OwnerOnlyAxisCredentialInput")
            .field("bridge_id", &self.bridge_id)
            .field("paths", &"[REDACTED]")
            .field("consumed", &self.consumed)
            .finish()
    }
}

impl AxisCredentialInput for OwnerOnlyAxisCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<AxisCredentialSecret, AxisPairingServiceError> {
        if bridge.bridge_id != self.bridge_id {
            return Err(AxisPairingServiceError::SecretInput(
                "credential input is bound to another bridge",
            ));
        }
        if self.consumed {
            return Err(AxisPairingServiceError::SecretInput(
                "credential input was already consumed",
            ));
        }
        let username = Self::read_utf8(&self.username_path, self.username_length)?;
        let password = Self::read_utf8(&self.password_path, self.password_length)?;
        let secret = AxisCredentialSecret::new(username.as_str(), password.as_str())?;
        self.consumed = true;
        Ok(secret)
    }
}

fn map_secret_file_error(error: SecretFileError) -> AxisPairingServiceError {
    let message = match error {
        SecretFileError::InvalidPath => "secret path is invalid",
        SecretFileError::ParentUnavailable => "secret parent is unavailable",
        SecretFileError::AccessFailed => "secret file is unavailable",
        SecretFileError::UnsafeFileType => "secret file type is unsafe",
        SecretFileError::InsecureOwner => "secret file owner is unsafe",
        SecretFileError::InsecurePermissions => "secret file permissions are unsafe",
        SecretFileError::InvalidLength => "secret length is invalid",
    };
    AxisPairingServiceError::SecretInput(message)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedAxisCamera {
    pub serial_number: String,
}

pub trait AxisPairingVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &AxisCredentialSecret,
        expected_serial_number: Option<&str>,
    ) -> Result<VerifiedAxisCamera, AxisPairingServiceError>;
}

#[derive(Default)]
pub struct NativeAxisPairingVerifier;

impl AxisPairingVerifier for NativeAxisPairingVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        credentials: &AxisCredentialSecret,
        expected_serial_number: Option<&str>,
    ) -> Result<VerifiedAxisCamera, AxisPairingServiceError> {
        let address = bridge.address.as_deref().ok_or_else(|| {
            AxisPairingServiceError::MissingBridgeAddress(bridge.bridge_id.clone())
        })?;
        let config = AxisConfig::new(
            bridge.bridge_id.clone(),
            address,
            VaultRef::trusted("vault://smart-home/axis/verification-only"),
        )?;
        let credentials = AxisCredentials::new(credentials.username(), credentials.password())?;
        let mut client = AxisClient::new(config, credentials, AxisLanTransport::default())?;
        let snapshot = client.inspect()?;
        let serial_number = snapshot.device.serial_number.trim();
        validate_camera_correspondence(expected_serial_number, serial_number)?;
        if !snapshot
            .video
            .as_ref()
            .is_some_and(|video| video.supports_jpeg_snapshot())
        {
            return Err(AxisPairingServiceError::MissingCameraCapability);
        }
        Ok(VerifiedAxisCamera {
            serial_number: serial_number.to_string(),
        })
    }
}

fn validate_camera_correspondence(
    expected_serial_number: Option<&str>,
    observed_serial_number: &str,
) -> Result<(), AxisPairingServiceError> {
    if observed_serial_number.is_empty()
        || expected_serial_number.is_some_and(|expected| expected != observed_serial_number)
    {
        Err(AxisPairingServiceError::CameraCorrespondence)
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AxisPairingServiceSnapshot {
    pub request_count: u64,
    pub completed_count: u64,
    pub failed_count: u64,
    pub recovered_transaction_count: u64,
    pub last_completed_at_ms: Option<u64>,
    pub last_bridge_id: Option<BridgeId>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxisPairingReport {
    pub session_id: RuntimePairingSessionId,
    pub bridge_id: BridgeId,
    pub vault_ref: VaultRef,
    pub completed_at_ms: u64,
    pub serial_number: String,
}

pub struct AxisPairingServiceActorState<I, V, J, R> {
    controller: SmartHomeControllerRuntime<R>,
    journal_backend: J,
    vault: Arc<SealedStore>,
    credential_input: I,
    verifier: V,
    snapshot: AxisPairingServiceSnapshot,
    last_report: Option<AxisPairingReport>,
}

impl<I, V, J, R> AxisPairingServiceActorState<I, V, J, R>
where
    I: AxisCredentialInput,
    V: AxisPairingVerifier,
    J: StorageBackend,
    R: StorageBackend,
{
    pub fn restore(
        journal_backend: J,
        vault: Arc<SealedStore>,
        controller: SmartHomeControllerRuntime<R>,
        credential_input: I,
        verifier: V,
    ) -> Result<Self, AxisPairingServiceError> {
        controller
            .durable_snapshot()?
            .ok_or(AxisPairingServiceError::MissingDurableRuntime)?;
        let recovered_transaction_count = {
            let coordinator =
                PairingTransactionCoordinator::new(&journal_backend, &vault, &controller);
            let pending = coordinator.pending_transaction_ids()?;
            let recovered_count = pending.len() as u64;
            for transaction_id in pending {
                let _ = coordinator.recover(&transaction_id)?;
            }
            if !coordinator.pending_transaction_ids()?.is_empty() {
                return Err(AxisPairingServiceError::InvalidRequest(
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
            snapshot: AxisPairingServiceSnapshot {
                recovered_transaction_count,
                ..AxisPairingServiceSnapshot::default()
            },
            last_report: None,
        })
    }

    pub fn runtime(&self) -> Result<SmartHomeRuntime, AxisPairingServiceError> {
        Ok(self
            .controller
            .durable_snapshot()?
            .ok_or(AxisPairingServiceError::MissingDurableRuntime)?
            .runtime)
    }

    pub fn runtime_revision(&self) -> Result<Revision, AxisPairingServiceError> {
        self.controller
            .revision()?
            .ok_or(AxisPairingServiceError::MissingDurableRuntime)
    }

    pub fn snapshot(&self) -> &AxisPairingServiceSnapshot {
        &self.snapshot
    }

    pub fn last_report(&self) -> Option<&AxisPairingReport> {
        self.last_report.as_ref()
    }

    pub fn pair(
        &mut self,
        request: AxisPairingRequest,
    ) -> Result<&AxisPairingReport, AxisPairingServiceError> {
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
        request: AxisPairingRequest,
    ) -> Result<AxisPairingReport, AxisPairingServiceError> {
        let restored = self
            .controller
            .durable_snapshot()?
            .ok_or(AxisPairingServiceError::MissingDurableRuntime)?;
        let session = restored
            .runtime
            .pairing_session(&request.session_id)
            .cloned()
            .ok_or_else(|| AxisPairingServiceError::UnknownSession(request.session_id.clone()))?;
        if session.status != PairingSessionStatus::PendingUserPresence {
            return Err(AxisPairingServiceError::SessionNotPending {
                session_id: session.session_id,
                status: session.status,
            });
        }
        let bridge = restored
            .runtime
            .registry()
            .bridge(&session.bridge_id)
            .cloned()
            .ok_or_else(|| AxisPairingServiceError::UnknownBridge(session.bridge_id.clone()))?;
        if bridge.integration_id.as_str() != INTEGRATION_ID {
            return Err(AxisPairingServiceError::WrongIntegration(
                bridge.integration_id,
            ));
        }
        let https_endpoint = exact_https_endpoint(&bridge)?;
        let expected_serial_number = installed_camera_serial(&restored.runtime, &bridge)?;
        AxisConfig::new(
            bridge.bridge_id.clone(),
            https_endpoint.as_str(),
            VaultRef::trusted("vault://smart-home/axis/validation-only"),
        )?;
        if request.expected_runtime_revision != restored.revision {
            return Err(AxisPairingServiceError::InvalidRequest(
                "expected runtime revision is stale".to_string(),
            ));
        }

        let authorization_probe = RuntimeCompletePairingToolRequest::new(
            request.session_id.clone(),
            VaultRef::trusted("vault://smart-home/axis/authorization-preflight"),
            request.completed_at_ms,
        );
        restored.runtime.clone().execute_complete_pairing_tool(
            request.principal_id.clone(),
            authorization_probe,
            request.completed_at_ms,
        )?;

        let credentials = self.credential_input.take_for_bridge(&bridge)?;
        let verified =
            self.verifier
                .verify(&bridge, &credentials, expected_serial_number.as_deref())?;
        let payload = encode_axis_credentials(credentials.username(), credentials.password())?;
        let transaction_id = new_transaction_id()?;
        let vault_key = format!("{}/{}", bridge.bridge_id.as_str(), transaction_id);
        let vault_ref = VaultRef::trusted(format!("{AXIS_VAULT_REF_PREFIX}{vault_key}"));
        let new_credential =
            PairingCredentialLocation::new(vault_ref.clone(), AXIS_VAULT_NAMESPACE, vault_key)?;
        let previous_credential = bridge
            .auth_ref
            .as_ref()
            .map(axis_credential_location)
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
            Metadata::new("axis.pairing.verified", "true"),
            Metadata::new("axis.pairing.https_endpoint", https_endpoint),
            Metadata::new("axis.pairing.serial_number", verified.serial_number.clone()),
            Metadata::new("axis.pairing.camera", CAMERA_CHANNEL),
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
            return Err(AxisPairingServiceError::TransactionRolledBack(
                transaction_id,
            ));
        };
        Ok(AxisPairingReport {
            session_id: request.session_id,
            bridge_id: bridge.bridge_id,
            vault_ref,
            completed_at_ms: request.completed_at_ms,
            serial_number: verified.serial_number,
        })
    }
}

pub fn install_axis_pairing_service_actor<I, V, J, R>(
    system: &mut ActorSystem,
    actor_id: &str,
    state: AxisPairingServiceActorState<I, V, J, R>,
) -> Result<String, ActorError>
where
    I: AxisCredentialInput + 'static,
    V: AxisPairingVerifier + 'static,
    J: StorageBackend + 'static,
    R: StorageBackend + 'static,
{
    system.create_actor(
        actor_id,
        Box::new(state),
        Box::new(|state: Box<dyn Any>, message| {
            let mut state = *state
                .downcast::<AxisPairingServiceActorState<I, V, J, R>>()
                .expect("Axis pairing actor received the wrong state type");
            match AxisPairingRequest::from_message(message) {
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
    vault_ref.as_str().strip_prefix(AXIS_VAULT_REF_PREFIX)
}

fn exact_https_endpoint(bridge: &Bridge) -> Result<String, AxisPairingServiceError> {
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
        return Err(AxisPairingServiceError::InvalidHttpsEndpoint(
            bridge.bridge_id.clone(),
        ));
    }
    Ok(matches[0].value.clone())
}

fn installed_camera_serial(
    runtime: &SmartHomeRuntime,
    bridge: &Bridge,
) -> Result<Option<String>, AxisPairingServiceError> {
    let expected_family = ProtocolFamily::Vendor(PROTOCOL_ID.to_string());
    let devices = runtime
        .registry()
        .devices_for_bridge(&bridge.bridge_id)
        .collect::<Vec<_>>();
    if devices.is_empty() {
        return Ok(None);
    }
    if devices.len() != 1 {
        return Err(AxisPairingServiceError::InvalidInstalledCamera(
            bridge.bridge_id.clone(),
        ));
    }
    let device = devices[0];
    let serials = device
        .identifiers
        .iter()
        .filter(|identifier| identifier.family == expected_family && identifier.kind == SERIAL_KIND)
        .collect::<Vec<_>>();
    if serials.len() != 1 || serials[0].value.trim().is_empty() || device.entity_ids.len() != 1 {
        return Err(AxisPairingServiceError::InvalidInstalledCamera(
            bridge.bridge_id.clone(),
        ));
    }
    let entity = runtime
        .registry()
        .entity(&device.entity_ids[0])
        .ok_or_else(|| AxisPairingServiceError::InvalidInstalledCamera(bridge.bridge_id.clone()))?;
    let camera_one = entity.kind == EntityKind::Camera
        && entity.metadata.iter().any(|metadata| {
            metadata.key == "axis.video_channel" && metadata.value == CAMERA_CHANNEL
        })
        && entity
            .capabilities
            .iter()
            .any(|capability| capability.capability_id == CapabilityId::trusted("camera.snapshot"));
    if !camera_one {
        return Err(AxisPairingServiceError::InvalidInstalledCamera(
            bridge.bridge_id.clone(),
        ));
    }
    Ok(Some(serials[0].value.clone()))
}

fn axis_credential_location(
    vault_ref: &VaultRef,
) -> Result<PairingCredentialLocation, AxisPairingServiceError> {
    let key = vault_record_key(vault_ref)
        .ok_or_else(|| AxisPairingServiceError::ExistingCredentialReference(vault_ref.clone()))?;
    Ok(PairingCredentialLocation::new(
        vault_ref.clone(),
        AXIS_VAULT_NAMESPACE,
        key,
    )?)
}

fn new_transaction_id() -> Result<String, AxisPairingServiceError> {
    let random: [u8; 24] =
        random_array().map_err(|error| AxisPairingServiceError::Entropy(error.to_string()))?;
    let mut suffix = String::with_capacity(random.len() * 2);
    for byte in random {
        use std::fmt::Write as _;
        write!(&mut suffix, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(format!("axis-{suffix}"))
}

fn required_json_string(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<String, AxisPairingServiceError> {
    object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            AxisPairingServiceError::InvalidRequest(format!("`{field}` must be a string"))
        })
}

#[cfg(test)]
mod tests;
