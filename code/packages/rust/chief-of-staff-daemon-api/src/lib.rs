//! Authenticated WebSocket control API for the D18 Chief daemon.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use chief_of_staff_channel_endpoints::AgentId;
use chief_of_staff_host_control_protocol::{
    ChannelBinding, ChannelBindingAccess, LaunchBindings, LevelOneModelBinding,
};
use chief_of_staff_orchestrator_core::{
    ChannelWiringAuthorizer, HostHealth, OrchestratorCore, OrchestratorCoreError,
    PipelineWiringAuthorizer,
};
use chief_of_staff_pipeline_bindings::{
    HostPipelineBinding, LoadedHostPipelineBinding, PipelineId,
};
use chief_of_staff_service_reconciler::{
    bounded_cause, HostSupervisor, ReconcileAction, ReconcileReport, SupervisorObservation,
    SupervisorPhase,
};
use chief_of_staff_service_registry::{
    DesiredState, HostName, HostRegistration, HostStatus, LoadedHost, PackagePath,
    QuarantineDeadline, RegistryError, RegistryListEntry, RestartPolicy, Revision,
};
use chief_of_staff_trust_checker::TrustRequestContext;
use coding_adventures_json_parser::try_parse_json;
use coding_adventures_json_serializer::serialize;
use coding_adventures_json_value::{from_ast, JsonNumber, JsonValue};
use core::fmt::{self, Display, Formatter};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use transport_platform::TransportPlatform;
use websocket_core::{Frame, MessageEvent};
use websocket_runtime::{
    WebSocketClient, WebSocketClientOptions, WebSocketConnectionInfo, WebSocketHandlerResult,
    WebSocketRuntime, WebSocketRuntimeError, WebSocketServerOptions,
};

pub use tcp_runtime::BindAddress;

const PROTOCOL_VERSION: i64 = 1;
const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_REQUEST_ID_BYTES: usize = 64;
const MAX_CREDENTIAL_BYTES: usize = 4096;

/// One operation considered by the injected session authorization policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// Register immutable host package identity and initial intent.
    RegisterHost,
    /// Replace package identity for a stopped, supervisor-inactive host.
    ReloadHost,
    /// List durable host records.
    ListHosts,
    /// Change durable desired lifecycle state.
    SetDesiredState,
    /// Run one bounded reconciliation tick.
    ReconcileOnce,
    /// Inspect durable and authoritative host health.
    HealthCheck,
    /// Delete stopped, inactive host intent.
    DeregisterHost,
    /// Authorize and persist one exact host pipeline binding.
    WireHostPipeline,
    /// Authorize and remove one host's current pipeline binding.
    UnwireHostPipeline,
    /// Remove one corrupt host record at a named revision.
    DeregisterCorruptHost,
    /// Overwrite one corrupt host record at a named revision.
    ReplaceCorruptHost,
}

/// Authentication and per-operation authorization boundary.
pub trait SessionAuthorizer {
    /// Opaque connection-local session authority.
    type Session;
    /// Adapter-specific failure that is never returned over the wire.
    type Error;

    /// Exchange one bounded opaque credential for a connection-local session.
    fn authenticate(&self, credential: &str) -> Result<Self::Session, Self::Error>;

    /// Decide whether this authenticated session may perform one operation.
    fn authorize(&self, session: &Self::Session, operation: Operation)
        -> Result<bool, Self::Error>;

    /// Return the stable non-secret identity represented by an authenticated session.
    ///
    /// The daemon binds this identity and the protocol request ID into Trust
    /// Checker context for topology mutations; request parameters cannot
    /// override either value.
    fn requester_id<'a>(&self, session: &'a Self::Session) -> &'a str;
}

/// Stable payload-blind failure from the injected control plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlPlaneError {
    /// Caller input violated a control-plane invariant.
    InvalidInput,
    /// The named durable object does not exist.
    NotFound,
    /// Current durable or authoritative state conflicts with the request.
    Conflict,
    /// A trust boundary denied the operation.
    Forbidden,
    /// An adapter, storage backend, or process authority failed.
    Internal,
}

/// Host lifecycle surface consumed by the daemon protocol.
pub trait ChiefControlPlane {
    /// Register immutable package identity and initial desired state.
    fn register_host(
        &mut self,
        registration: HostRegistration,
        desired_state: DesiredState,
    ) -> Result<LoadedHost, ControlPlaneError>;

    /// Replace package identity for a stopped, supervisor-inactive host.
    fn reload_host(
        &mut self,
        registration: HostRegistration,
        desired_state: DesiredState,
    ) -> Result<LoadedHost, ControlPlaneError>;

    /// Return every durable record in stable key order, corrupt ones included.
    fn list_hosts(&mut self) -> Result<Vec<RegistryListEntry>, ControlPlaneError>;

    /// CAS-update one host's desired lifecycle state.
    fn set_desired_state(
        &mut self,
        host_name: &HostName,
        desired_state: DesiredState,
    ) -> Result<LoadedHost, ControlPlaneError>;

    /// Run one deterministic bounded reconciliation tick.
    fn reconcile_once(&mut self) -> Result<ReconcileReport, ControlPlaneError>;

    /// Run one tick on the daemon's own schedule.
    ///
    /// A control plane that backs off failing hosts does so here and not in
    /// [`Self::reconcile_once`], which is an operator asking for every host to
    /// be attempted. The default has no backoff.
    ///
    /// An implementation returns [`ControlPlaneError::Conflict`] from a tick
    /// only when its monotonic clock regressed; the daemon logs it as that.
    fn reconcile_scheduled(&mut self) -> Result<ReconcileReport, ControlPlaneError> {
        self.reconcile_once()
    }

    /// Return durable intent and fresh supervisor authority separately.
    fn health_check(&mut self, host_name: &HostName) -> Result<HostHealth, ControlPlaneError>;

    /// Safely delete stopped intent for an absent or exited host.
    fn deregister_host(&mut self, host_name: &HostName) -> Result<(), ControlPlaneError>;

    /// Remove the corrupt record at `revision`, after any process under its
    /// name has exited (D18R R2d).
    fn deregister_corrupt_host(
        &mut self,
        host_name: &HostName,
        revision: &Revision,
    ) -> Result<(), ControlPlaneError>;

    /// Overwrite the corrupt record at `revision` with a fresh registration.
    fn replace_corrupt_host(
        &mut self,
        registration: HostRegistration,
        desired_state: DesiredState,
        revision: &Revision,
    ) -> Result<LoadedHost, ControlPlaneError>;

    /// Authorize and persist one exact host pipeline binding.
    fn wire_host_pipeline(
        &mut self,
        context: &TrustRequestContext,
        binding: HostPipelineBinding,
    ) -> Result<LoadedHostPipelineBinding, ControlPlaneError>;

    /// Authorize and remove one host's current pipeline binding.
    fn unwire_host_pipeline(
        &mut self,
        context: &TrustRequestContext,
        host_name: &HostName,
    ) -> Result<Option<HostPipelineBinding>, ControlPlaneError>;
}

impl<S, A> ChiefControlPlane for OrchestratorCore<S, A>
where
    S: HostSupervisor,
    A: ChannelWiringAuthorizer + PipelineWiringAuthorizer,
{
    fn register_host(
        &mut self,
        registration: HostRegistration,
        desired_state: DesiredState,
    ) -> Result<LoadedHost, ControlPlaneError> {
        OrchestratorCore::register_host(self, registration, desired_state).map_err(map_core_error)
    }

    fn reload_host(
        &mut self,
        registration: HostRegistration,
        desired_state: DesiredState,
    ) -> Result<LoadedHost, ControlPlaneError> {
        OrchestratorCore::reload_host(self, registration, desired_state).map_err(map_core_error)
    }

    fn list_hosts(&mut self) -> Result<Vec<RegistryListEntry>, ControlPlaneError> {
        OrchestratorCore::list_host_entries(self).map_err(map_core_error)
    }

    fn set_desired_state(
        &mut self,
        host_name: &HostName,
        desired_state: DesiredState,
    ) -> Result<LoadedHost, ControlPlaneError> {
        OrchestratorCore::set_desired_state(self, host_name, desired_state).map_err(map_core_error)
    }

    fn reconcile_once(&mut self) -> Result<ReconcileReport, ControlPlaneError> {
        OrchestratorCore::reconcile_once(self).map_err(map_core_error)
    }

    fn reconcile_scheduled(&mut self) -> Result<ReconcileReport, ControlPlaneError> {
        OrchestratorCore::reconcile_scheduled(self).map_err(map_core_error)
    }

    fn health_check(&mut self, host_name: &HostName) -> Result<HostHealth, ControlPlaneError> {
        OrchestratorCore::health_check(self, host_name).map_err(map_core_error)
    }

    fn deregister_host(&mut self, host_name: &HostName) -> Result<(), ControlPlaneError> {
        OrchestratorCore::deregister_host(self, host_name).map_err(map_core_error)
    }

    fn deregister_corrupt_host(
        &mut self,
        host_name: &HostName,
        revision: &Revision,
    ) -> Result<(), ControlPlaneError> {
        OrchestratorCore::deregister_corrupt_host(self, host_name, revision).map_err(map_core_error)
    }

    fn replace_corrupt_host(
        &mut self,
        registration: HostRegistration,
        desired_state: DesiredState,
        revision: &Revision,
    ) -> Result<LoadedHost, ControlPlaneError> {
        OrchestratorCore::replace_corrupt_host(self, registration, desired_state, revision)
            .map_err(map_core_error)
    }

    fn wire_host_pipeline(
        &mut self,
        context: &TrustRequestContext,
        binding: HostPipelineBinding,
    ) -> Result<LoadedHostPipelineBinding, ControlPlaneError> {
        OrchestratorCore::wire_host_pipeline(self, context, &binding).map_err(map_core_error)
    }

    fn unwire_host_pipeline(
        &mut self,
        context: &TrustRequestContext,
        host_name: &HostName,
    ) -> Result<Option<HostPipelineBinding>, ControlPlaneError> {
        OrchestratorCore::unwire_host_pipeline(self, context, host_name).map_err(map_core_error)
    }
}

fn map_core_error<S, A>(error: OrchestratorCoreError<S, A>) -> ControlPlaneError {
    match error {
        OrchestratorCoreError::Registry(error) => map_registry_error(error),
        OrchestratorCoreError::Authorization(_)
        | OrchestratorCoreError::PipelineAuthorization(_) => ControlPlaneError::Forbidden,
        OrchestratorCoreError::HostDesiredRunning(_)
        | OrchestratorCoreError::HostStillActive(_)
        | OrchestratorCoreError::ClockRegressed => ControlPlaneError::Conflict,
        OrchestratorCoreError::Reconciliation(_)
        | OrchestratorCoreError::Supervisor { .. }
        | OrchestratorCoreError::Channel(_)
        | OrchestratorCoreError::Pipeline(_) => ControlPlaneError::Internal,
    }
}

fn map_registry_error(error: RegistryError) -> ControlPlaneError {
    match error {
        RegistryError::InvalidField { .. } => ControlPlaneError::InvalidInput,
        RegistryError::HostNotFound(_) => ControlPlaneError::NotFound,
        RegistryError::ConflictingRegistration(_)
        | RegistryError::ConcurrentUpdate(_)
        | RegistryError::NotCorrupt(_) => ControlPlaneError::Conflict,
        RegistryError::Storage(_)
        | RegistryError::CorruptRecord(_)
        | RegistryError::TooManyHosts => ControlPlaneError::Internal,
    }
}

/// Connection-local application state. It never retains the presented credential.
pub struct DaemonSession<S> {
    authority: Option<S>,
}

impl<S> Default for DaemonSession<S> {
    fn default() -> Self {
        Self { authority: None }
    }
}

impl<S> DaemonSession<S> {
    /// Whether this connection currently has authenticated authority.
    pub fn is_authenticated(&self) -> bool {
        self.authority.is_some()
    }
}

/// Thread-safe protocol dispatcher over one mutable orchestrator control plane.
pub struct DaemonApi<C, A> {
    control_plane: Mutex<C>,
    authorizer: A,
}

impl<C, A> DaemonApi<C, A> {
    /// Bind a control plane and authentication policy without opening a socket.
    pub fn new(control_plane: C, authorizer: A) -> Self {
        Self {
            control_plane: Mutex::new(control_plane),
            authorizer,
        }
    }

    /// Recover the owned adapters when no WebSocket handlers retain this API.
    pub fn into_parts(self) -> Result<(C, A), DaemonApiError> {
        self.control_plane
            .into_inner()
            .map(|control_plane| (control_plane, self.authorizer))
            .map_err(|_| DaemonApiError::Poisoned)
    }
}

impl<C, A> DaemonApi<C, A>
where
    C: ChiefControlPlane,
{
    /// The outer scheduler's tick, through the same serialized control plane.
    ///
    /// Like [`Self::reconcile_once`] it authenticates no session.
    pub fn reconcile_scheduled(&self) -> Result<ReconcileReport, ControlPlaneError> {
        self.control_plane
            .lock()
            .map_err(|_| ControlPlaneError::Internal)?
            .reconcile_scheduled()
    }

    /// Run one local reconciliation tick through the same serialized control
    /// plane used by authenticated WebSocket requests.
    ///
    /// This is for a caller inside the owning process. It does not
    /// authenticate a remote session because it is invoked only by the process
    /// that already owns the control plane.
    pub fn reconcile_once(&self) -> Result<ReconcileReport, ControlPlaneError> {
        self.control_plane
            .lock()
            .map_err(|_| ControlPlaneError::Internal)?
            .reconcile_once()
    }
}

/// Local API ownership failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaemonApiError {
    /// A control-plane operation panicked while holding the synchronization boundary.
    Poisoned,
}

impl Display for DaemonApiError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("chief daemon API control plane is unavailable")
    }
}

impl std::error::Error for DaemonApiError {}

impl<C, A> DaemonApi<C, A>
where
    C: ChiefControlPlane,
    A: SessionAuthorizer,
{
    /// Handle one complete WebSocket event for one connection-local session.
    pub fn handle(
        &self,
        session: &mut DaemonSession<A::Session>,
        event: MessageEvent,
    ) -> WebSocketHandlerResult {
        match event {
            MessageEvent::Text(text) => {
                WebSocketHandlerResult::send(Frame::text(self.handle_text(session, &text)))
            }
            MessageEvent::Binary(_) => WebSocketHandlerResult::close(Some(1003), "text required")
                .unwrap_or_else(|_| WebSocketHandlerResult {
                    frames: Vec::new(),
                    close: true,
                }),
            MessageEvent::Ping(_) | MessageEvent::Pong(_) | MessageEvent::Close(_) => {
                WebSocketHandlerResult::default()
            }
        }
    }

    fn handle_text(&self, session: &mut DaemonSession<A::Session>, text: &str) -> String {
        if text.len() > MAX_REQUEST_BYTES {
            return error_response("", PublicError::InvalidRequest);
        }
        let request = match decode_request(text) {
            Ok(request) => request,
            Err(error) => return error_response(&error.id, error.error),
        };
        if request.method == Method::Authenticate {
            return self.authenticate(session, request);
        }
        let Some(authority) = session.authority.as_ref() else {
            return error_response(&request.id, PublicError::Unauthenticated);
        };
        let operation = request
            .method
            .operation()
            .expect("non-auth method has operation");
        match self.authorizer.authorize(authority, operation) {
            Ok(true) => {}
            Ok(false) => return error_response(&request.id, PublicError::Forbidden),
            Err(_) => return error_response(&request.id, PublicError::Internal),
        }
        let trust_context = if request.method.requires_trust_context() {
            match TrustRequestContext::new(
                request.id.clone(),
                self.authorizer.requester_id(authority),
            ) {
                Ok(context) => Some(context),
                Err(_) => return error_response(&request.id, PublicError::Internal),
            }
        } else {
            None
        };
        let mut control_plane = match self.control_plane.lock() {
            Ok(control_plane) => control_plane,
            Err(_) => return error_response(&request.id, PublicError::Internal),
        };
        match dispatch(
            &mut *control_plane,
            request.method,
            &request.params,
            trust_context.as_ref(),
        ) {
            Ok(result) => success_response(&request.id, result),
            Err(error) => error_response(&request.id, error),
        }
    }

    fn authenticate(&self, session: &mut DaemonSession<A::Session>, request: Request) -> String {
        if session.authority.is_some() {
            return error_response(&request.id, PublicError::AlreadyAuthenticated);
        }
        let credential = match authenticate_credential(&request.params) {
            Ok(credential) => credential,
            Err(error) => return error_response(&request.id, error),
        };
        match self.authorizer.authenticate(credential) {
            Ok(authority) => {
                session.authority = Some(authority);
                success_response(
                    &request.id,
                    object(vec![("authenticated", JsonValue::Bool(true))]),
                )
            }
            Err(_) => error_response(&request.id, PublicError::AuthenticationFailed),
        }
    }
}

/// Bind an authenticated Chief API to the repository WebSocket reactor runtime.
pub fn bind_daemon<P, C, A>(
    platform: P,
    address: BindAddress,
    mut options: WebSocketServerOptions,
    api: Arc<DaemonApi<C, A>>,
) -> Result<WebSocketRuntime<P, DaemonSession<A::Session>>, WebSocketRuntimeError>
where
    P: TransportPlatform,
    C: ChiefControlPlane + Send + 'static,
    A: SessionAuthorizer + Send + Sync + 'static,
    A::Session: Send + 'static,
{
    options.max_frame_payload = options.max_frame_payload.min(MAX_REQUEST_BYTES);
    options.max_message_payload = options.max_message_payload.min(MAX_REQUEST_BYTES);
    let handler_api = Arc::clone(&api);
    WebSocketRuntime::bind_with_state(
        platform,
        address,
        options,
        |_| DaemonSession::default(),
        move |_info: WebSocketConnectionInfo, session, event| handler_api.handle(session, event),
        |_info, _session| {},
    )
}

/// Blocking typed client for the authenticated Chief daemon protocol.
pub struct DaemonClient {
    socket: WebSocketClient,
    next_request_id: u64,
}

impl DaemonClient {
    /// Connect and complete the RFC 6455 upgrade without authenticating yet.
    pub fn connect(
        host: &str,
        port: u16,
        target: &str,
        mut options: WebSocketClientOptions,
    ) -> Result<Self, DaemonClientError> {
        options.max_frame_payload = options.max_frame_payload.min(MAX_REQUEST_BYTES);
        options.max_message_payload = options.max_message_payload.min(MAX_REQUEST_BYTES);
        let socket = WebSocketClient::connect(host, port, target, options)
            .map_err(DaemonClientError::Transport)?;
        Ok(Self {
            socket,
            next_request_id: 1,
        })
    }

    /// Exchange one opaque bounded credential for connection-local authority.
    pub fn authenticate(&mut self, credential: &str) -> Result<JsonValue, DaemonClientError> {
        if credential.is_empty() || credential.len() > MAX_CREDENTIAL_BYTES {
            return Err(DaemonClientError::InvalidCredential);
        }
        self.call(
            "authenticate",
            object(vec![(
                "credential",
                JsonValue::String(credential.to_string()),
            )]),
        )
    }

    /// Register one immutable host package identity and its initial intent.
    pub fn register_host(
        &mut self,
        registration: &HostRegistration,
        desired_state: DesiredState,
    ) -> Result<JsonValue, DaemonClientError> {
        self.call(
            "register_host",
            registration_params(registration, desired_state),
        )
    }

    /// Safely replace one stopped host's package identity and post-reload intent.
    pub fn reload_host(
        &mut self,
        registration: &HostRegistration,
        desired_state: DesiredState,
    ) -> Result<JsonValue, DaemonClientError> {
        self.call(
            "reload_host",
            registration_params(registration, desired_state),
        )
    }

    /// List all durable host entries in stable host-name order.
    pub fn list_hosts(&mut self) -> Result<JsonValue, DaemonClientError> {
        self.call("list_hosts", object(Vec::new()))
    }

    /// Change one host's durable desired lifecycle state.
    pub fn set_desired_state(
        &mut self,
        host_name: &HostName,
        desired_state: DesiredState,
    ) -> Result<JsonValue, DaemonClientError> {
        self.call(
            "set_desired_state",
            object(vec![
                (
                    "host_name",
                    JsonValue::String(host_name.as_str().to_string()),
                ),
                (
                    "desired_state",
                    JsonValue::String(desired_state_name(desired_state).to_string()),
                ),
            ]),
        )
    }

    /// Run one bounded deterministic reconciliation tick.
    pub fn reconcile_once(&mut self) -> Result<JsonValue, DaemonClientError> {
        self.call("reconcile_once", object(Vec::new()))
    }

    /// Inspect durable intent and fresh process authority separately.
    pub fn health_check(&mut self, host_name: &HostName) -> Result<JsonValue, DaemonClientError> {
        self.call(
            "health_check",
            object(vec![(
                "host_name",
                JsonValue::String(host_name.as_str().to_string()),
            )]),
        )
    }

    /// Safely delete stopped intent for an absent or exited host.
    pub fn deregister_host(
        &mut self,
        host_name: &HostName,
    ) -> Result<JsonValue, DaemonClientError> {
        self.call(
            "deregister_host",
            object(vec![(
                "host_name",
                JsonValue::String(host_name.as_str().to_string()),
            )]),
        )
    }

    /// Remove the corrupt record that `list_hosts` showed at `revision`.
    pub fn deregister_corrupt_host(
        &mut self,
        host_name: &HostName,
        revision: &Revision,
    ) -> Result<JsonValue, DaemonClientError> {
        self.call(
            "deregister_corrupt_host",
            object(vec![
                (
                    "host_name",
                    JsonValue::String(host_name.as_str().to_string()),
                ),
                ("revision", JsonValue::String(revision.as_str().to_string())),
            ]),
        )
    }

    /// Overwrite the corrupt record that `list_hosts` showed at `revision`.
    pub fn replace_corrupt_host(
        &mut self,
        registration: &HostRegistration,
        desired_state: DesiredState,
        revision: &Revision,
    ) -> Result<JsonValue, DaemonClientError> {
        let mut params = registration_params(registration, desired_state);
        if let JsonValue::Object(fields) = &mut params {
            fields.push((
                "revision".to_string(),
                JsonValue::String(revision.as_str().to_string()),
            ));
        }
        self.call("replace_corrupt_host", params)
    }

    /// Authorize and persist one exact host pipeline binding.
    pub fn wire_host_pipeline(
        &mut self,
        binding: &HostPipelineBinding,
    ) -> Result<JsonValue, DaemonClientError> {
        self.call("wire_host_pipeline", pipeline_binding_params(binding))
    }

    /// Authorize and remove one host's current pipeline binding.
    pub fn unwire_host_pipeline(
        &mut self,
        host_name: &HostName,
    ) -> Result<JsonValue, DaemonClientError> {
        self.call(
            "unwire_host_pipeline",
            object(vec![(
                "host_name",
                JsonValue::String(host_name.as_str().to_string()),
            )]),
        )
    }

    /// Begin a normal WebSocket closing handshake.
    pub fn close(&mut self) -> Result<(), DaemonClientError> {
        self.socket
            .close(Some(1000), "done")
            .map_err(DaemonClientError::Transport)
    }

    fn call(&mut self, method: &str, params: JsonValue) -> Result<JsonValue, DaemonClientError> {
        let request_id = self.next_request_id.to_string();
        self.next_request_id = self
            .next_request_id
            .checked_add(1)
            .ok_or(DaemonClientError::RequestIdExhausted)?;
        let request = object(vec![
            (
                "version",
                JsonValue::Number(JsonNumber::Integer(PROTOCOL_VERSION)),
            ),
            ("id", JsonValue::String(request_id.clone())),
            ("method", JsonValue::String(method.to_string())),
            ("params", params),
        ]);
        let wire = serialize(&request).map_err(|_| DaemonClientError::InvalidResponse)?;
        self.socket
            .send_text(wire)
            .map_err(DaemonClientError::Transport)?;
        match self
            .socket
            .receive()
            .map_err(DaemonClientError::Transport)?
        {
            MessageEvent::Text(text) => decode_client_response(&text, &request_id),
            MessageEvent::Binary(_)
            | MessageEvent::Ping(_)
            | MessageEvent::Pong(_)
            | MessageEvent::Close(_) => Err(DaemonClientError::InvalidResponse),
        }
    }
}

/// Stable failure from the typed blocking daemon client.
#[derive(Debug)]
pub enum DaemonClientError {
    /// TCP, handshake, WebSocket, entropy, or close failure.
    Transport(WebSocketRuntimeError),
    /// Credential violates the public client bound.
    InvalidCredential,
    /// The local request-ID counter cannot advance without reuse.
    RequestIdExhausted,
    /// The daemon returned a malformed, mismatched, or unexpected response.
    InvalidResponse,
    /// The daemon returned one valid public error envelope.
    Remote {
        /// Stable machine-readable remote error code.
        code: String,
        /// Bounded public remote message. It is not included in `Display`.
        message: String,
    },
}

impl DaemonClientError {
    /// Borrow the remote machine-readable error code, when present.
    pub fn remote_code(&self) -> Option<&str> {
        match self {
            Self::Remote { code, .. } => Some(code),
            _ => None,
        }
    }

    /// Borrow the bounded public remote message, when present.
    pub fn remote_message(&self) -> Option<&str> {
        match self {
            Self::Remote { message, .. } => Some(message),
            _ => None,
        }
    }
}

impl Display for DaemonClientError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Transport(_) => "chief daemon client transport failed",
            Self::InvalidCredential => "chief daemon client credential is invalid",
            Self::RequestIdExhausted => "chief daemon client request IDs exhausted",
            Self::InvalidResponse => "chief daemon client received an invalid response",
            Self::Remote { .. } => "chief daemon rejected the request",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for DaemonClientError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Transport(error) => Some(error),
            Self::InvalidCredential
            | Self::RequestIdExhausted
            | Self::InvalidResponse
            | Self::Remote { .. } => None,
        }
    }
}

fn registration_params(registration: &HostRegistration, desired_state: DesiredState) -> JsonValue {
    object(vec![
        (
            "host_name",
            JsonValue::String(registration.host_name().as_str().to_string()),
        ),
        (
            "package_path",
            JsonValue::String(registration.package_path().as_str().to_string()),
        ),
        (
            "package_hash",
            JsonValue::String(hex_bytes(registration.package_hash())),
        ),
        (
            "restart_policy",
            JsonValue::String(restart_policy_name(registration.restart_policy()).to_string()),
        ),
        (
            "desired_state",
            JsonValue::String(desired_state_name(desired_state).to_string()),
        ),
    ])
}

fn pipeline_binding_params(binding: &HostPipelineBinding) -> JsonValue {
    pipeline_binding_json(binding)
}

fn decode_client_response(
    text: &str,
    expected_request_id: &str,
) -> Result<JsonValue, DaemonClientError> {
    if text.len() > MAX_REQUEST_BYTES {
        return Err(DaemonClientError::InvalidResponse);
    }
    let ast = try_parse_json(text).map_err(|_| DaemonClientError::InvalidResponse)?;
    let value = from_ast(&ast).map_err(|_| DaemonClientError::InvalidResponse)?;
    if has_duplicate_object_keys(&value) {
        return Err(DaemonClientError::InvalidResponse);
    }
    let JsonValue::Object(fields) = value else {
        return Err(DaemonClientError::InvalidResponse);
    };
    if !matches!(
        field(&fields, "version"),
        Some(JsonValue::Number(JsonNumber::Integer(PROTOCOL_VERSION)))
    ) || !matches!(field(&fields, "id"), Some(JsonValue::String(id)) if id == expected_request_id)
    {
        return Err(DaemonClientError::InvalidResponse);
    }
    match field(&fields, "ok") {
        Some(JsonValue::Bool(true))
            if has_exact_fields(&fields, &["version", "id", "ok", "result"]) =>
        {
            field(&fields, "result")
                .cloned()
                .ok_or(DaemonClientError::InvalidResponse)
        }
        Some(JsonValue::Bool(false))
            if has_exact_fields(&fields, &["version", "id", "ok", "error"]) =>
        {
            decode_remote_error(field(&fields, "error"))
        }
        _ => Err(DaemonClientError::InvalidResponse),
    }
}

fn decode_remote_error(value: Option<&JsonValue>) -> Result<JsonValue, DaemonClientError> {
    let Some(JsonValue::Object(fields)) = value else {
        return Err(DaemonClientError::InvalidResponse);
    };
    if !has_exact_fields(fields, &["code", "message"]) {
        return Err(DaemonClientError::InvalidResponse);
    }
    let (Some(JsonValue::String(code)), Some(JsonValue::String(message))) =
        (field(fields, "code"), field(fields, "message"))
    else {
        return Err(DaemonClientError::InvalidResponse);
    };
    if code.is_empty()
        || code.len() > 64
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        || message.is_empty()
        || message.len() > 512
        || message.chars().any(char::is_control)
    {
        return Err(DaemonClientError::InvalidResponse);
    }
    Err(DaemonClientError::Remote {
        code: code.clone(),
        message: message.clone(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Authenticate,
    RegisterHost,
    ReloadHost,
    ListHosts,
    SetDesiredState,
    ReconcileOnce,
    HealthCheck,
    DeregisterHost,
    WireHostPipeline,
    UnwireHostPipeline,
    DeregisterCorruptHost,
    ReplaceCorruptHost,
}

impl Method {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "authenticate" => Some(Self::Authenticate),
            "register_host" => Some(Self::RegisterHost),
            "reload_host" => Some(Self::ReloadHost),
            "list_hosts" => Some(Self::ListHosts),
            "set_desired_state" => Some(Self::SetDesiredState),
            "reconcile_once" => Some(Self::ReconcileOnce),
            "health_check" => Some(Self::HealthCheck),
            "deregister_host" => Some(Self::DeregisterHost),
            "wire_host_pipeline" => Some(Self::WireHostPipeline),
            "unwire_host_pipeline" => Some(Self::UnwireHostPipeline),
            "deregister_corrupt_host" => Some(Self::DeregisterCorruptHost),
            "replace_corrupt_host" => Some(Self::ReplaceCorruptHost),
            _ => None,
        }
    }

    fn operation(self) -> Option<Operation> {
        match self {
            Self::Authenticate => None,
            Self::RegisterHost => Some(Operation::RegisterHost),
            Self::ReloadHost => Some(Operation::ReloadHost),
            Self::ListHosts => Some(Operation::ListHosts),
            Self::SetDesiredState => Some(Operation::SetDesiredState),
            Self::ReconcileOnce => Some(Operation::ReconcileOnce),
            Self::HealthCheck => Some(Operation::HealthCheck),
            Self::DeregisterHost => Some(Operation::DeregisterHost),
            Self::WireHostPipeline => Some(Operation::WireHostPipeline),
            Self::UnwireHostPipeline => Some(Operation::UnwireHostPipeline),
            Self::DeregisterCorruptHost => Some(Operation::DeregisterCorruptHost),
            Self::ReplaceCorruptHost => Some(Operation::ReplaceCorruptHost),
        }
    }

    fn requires_trust_context(self) -> bool {
        matches!(self, Self::WireHostPipeline | Self::UnwireHostPipeline)
    }
}

struct Request {
    id: String,
    method: Method,
    params: Vec<(String, JsonValue)>,
}

struct DecodeError {
    id: String,
    error: PublicError,
}

fn decode_request(text: &str) -> Result<Request, DecodeError> {
    let ast = try_parse_json(text).map_err(|_| DecodeError {
        id: String::new(),
        error: PublicError::InvalidRequest,
    })?;
    let value = from_ast(&ast).map_err(|_| DecodeError {
        id: String::new(),
        error: PublicError::InvalidRequest,
    })?;
    if has_duplicate_object_keys(&value) {
        return Err(DecodeError {
            id: String::new(),
            error: PublicError::InvalidRequest,
        });
    }
    let fields = match &value {
        JsonValue::Object(fields) => fields,
        _ => {
            return Err(DecodeError {
                id: String::new(),
                error: PublicError::InvalidRequest,
            })
        }
    };
    let id = valid_request_id(field(fields, "id")).unwrap_or_default();
    if !has_exact_fields(fields, &["version", "id", "method", "params"]) {
        return Err(DecodeError {
            id,
            error: PublicError::InvalidRequest,
        });
    }
    if !matches!(
        field(fields, "version"),
        Some(JsonValue::Number(JsonNumber::Integer(PROTOCOL_VERSION)))
    ) {
        return Err(DecodeError {
            id,
            error: PublicError::InvalidRequest,
        });
    }
    let Some(valid_id) = valid_request_id(field(fields, "id")) else {
        return Err(DecodeError {
            id: String::new(),
            error: PublicError::InvalidRequest,
        });
    };
    let method = match field(fields, "method") {
        Some(JsonValue::String(value)) => Method::parse(value),
        _ => None,
    }
    .ok_or_else(|| DecodeError {
        id: valid_id.clone(),
        error: PublicError::InvalidRequest,
    })?;
    let params = match field(fields, "params") {
        Some(JsonValue::Object(params)) => params.clone(),
        _ => {
            return Err(DecodeError {
                id: valid_id,
                error: PublicError::InvalidRequest,
            })
        }
    };
    Ok(Request {
        id: valid_id,
        method,
        params,
    })
}

fn valid_request_id(value: Option<&JsonValue>) -> Option<String> {
    let JsonValue::String(value) = value? else {
        return None;
    };
    if value.is_empty()
        || value.len() > MAX_REQUEST_ID_BYTES
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() || byte == b' ')
    {
        None
    } else {
        Some(value.clone())
    }
}

fn has_duplicate_object_keys(value: &JsonValue) -> bool {
    match value {
        JsonValue::Object(fields) => {
            let mut seen = HashSet::with_capacity(fields.len());
            fields.iter().any(|(name, _)| !seen.insert(name.as_str()))
                || fields
                    .iter()
                    .any(|(_, child)| has_duplicate_object_keys(child))
        }
        JsonValue::Array(values) => values.iter().any(has_duplicate_object_keys),
        JsonValue::String(_) | JsonValue::Number(_) | JsonValue::Bool(_) | JsonValue::Null => false,
    }
}

fn field<'a>(fields: &'a [(String, JsonValue)], name: &str) -> Option<&'a JsonValue> {
    fields
        .iter()
        .find_map(|(candidate, value)| (candidate == name).then_some(value))
}

fn has_exact_fields(fields: &[(String, JsonValue)], expected: &[&str]) -> bool {
    fields.len() == expected.len()
        && fields
            .iter()
            .all(|(name, _)| expected.iter().any(|candidate| name == candidate))
}

fn authenticate_credential(params: &[(String, JsonValue)]) -> Result<&str, PublicError> {
    if !has_exact_fields(params, &["credential"]) {
        return Err(PublicError::InvalidParams);
    }
    let Some(JsonValue::String(credential)) = field(params, "credential") else {
        return Err(PublicError::InvalidParams);
    };
    if credential.is_empty() || credential.len() > MAX_CREDENTIAL_BYTES {
        Err(PublicError::InvalidParams)
    } else {
        Ok(credential)
    }
}

fn dispatch<C: ChiefControlPlane>(
    control_plane: &mut C,
    method: Method,
    params: &[(String, JsonValue)],
    trust_context: Option<&TrustRequestContext>,
) -> Result<JsonValue, PublicError> {
    match method {
        Method::Authenticate => unreachable!("authentication dispatch is connection-local"),
        Method::RegisterHost => {
            let (registration, desired_state) = parse_registration(params)?;
            control_plane
                .register_host(registration, desired_state)
                .map(|host| loaded_host_json(&host))
                .map_err(PublicError::from)
        }
        Method::ReloadHost => {
            let (registration, desired_state) = parse_registration(params)?;
            control_plane
                .reload_host(registration, desired_state)
                .map(|host| loaded_host_json(&host))
                .map_err(PublicError::from)
        }
        Method::ListHosts => {
            require_empty(params)?;
            control_plane
                .list_hosts()
                .map(|entries| JsonValue::Array(entries.iter().map(list_entry_json).collect()))
                .map_err(PublicError::from)
        }
        Method::SetDesiredState => {
            if !has_exact_fields(params, &["host_name", "desired_state"]) {
                return Err(PublicError::InvalidParams);
            }
            let host_name = parse_host_name(field(params, "host_name"))?;
            let desired_state = parse_desired_state(field(params, "desired_state"))?;
            control_plane
                .set_desired_state(&host_name, desired_state)
                .map(|host| loaded_host_json(&host))
                .map_err(PublicError::from)
        }
        Method::ReconcileOnce => {
            require_empty(params)?;
            control_plane
                .reconcile_once()
                .map(|report| reconcile_report_json(&report))
                .map_err(PublicError::from)
        }
        Method::HealthCheck => {
            let host_name = parse_name_only(params)?;
            control_plane
                .health_check(&host_name)
                .map(|health| health_json(&health))
                .map_err(PublicError::from)
        }
        Method::DeregisterHost => {
            let host_name = parse_name_only(params)?;
            control_plane
                .deregister_host(&host_name)
                .map(|()| object(vec![("deregistered", JsonValue::Bool(true))]))
                .map_err(PublicError::from)
        }
        Method::DeregisterCorruptHost => {
            if !has_exact_fields(params, &["host_name", "revision"]) {
                return Err(PublicError::InvalidParams);
            }
            let host_name = parse_host_name(field(params, "host_name"))?;
            let revision = parse_revision(field(params, "revision"))?;
            control_plane
                .deregister_corrupt_host(&host_name, &revision)
                .map(|()| object(vec![("deregistered", JsonValue::Bool(true))]))
                .map_err(PublicError::from)
        }
        Method::ReplaceCorruptHost => {
            // A registration plus the revision it may overwrite.
            let revision = parse_revision(field(params, "revision"))?;
            let rest: Vec<(String, JsonValue)> = params
                .iter()
                .filter(|(name, _)| name != "revision")
                .cloned()
                .collect();
            let (registration, desired_state) = parse_registration(&rest)?;
            control_plane
                .replace_corrupt_host(registration, desired_state, &revision)
                .map(|host| loaded_host_json(&host))
                .map_err(PublicError::from)
        }
        Method::WireHostPipeline => {
            let context = trust_context.ok_or(PublicError::Internal)?;
            let binding = parse_pipeline_binding(params)?;
            control_plane
                .wire_host_pipeline(context, binding)
                .map(|loaded| loaded_pipeline_binding_json(&loaded))
                .map_err(PublicError::from)
        }
        Method::UnwireHostPipeline => {
            let context = trust_context.ok_or(PublicError::Internal)?;
            let host_name = parse_name_only(params)?;
            control_plane
                .unwire_host_pipeline(context, &host_name)
                .map(|binding| unwired_pipeline_json(binding.as_ref()))
                .map_err(PublicError::from)
        }
    }
}

fn parse_revision(value: Option<&JsonValue>) -> Result<Revision, PublicError> {
    match value {
        Some(JsonValue::String(value)) => {
            Revision::new(value.clone()).map_err(|_| PublicError::InvalidParams)
        }
        _ => Err(PublicError::InvalidParams),
    }
}

/// One `list_hosts` element. A record that decodes is a host object, as before.
/// One that does not is `{host_name, corrupt, diagnostic, revision}`: enough to
/// see it and to repair it, and nothing from its bytes (D18R R2d).
fn list_entry_json(entry: &RegistryListEntry) -> JsonValue {
    match entry {
        RegistryListEntry::Loaded(host) => loaded_host_json(host),
        RegistryListEntry::Corrupt(corrupt) => object(vec![
            (
                "host_name",
                corrupt.host_name().map_or(JsonValue::Null, |name| {
                    JsonValue::String(name.as_str().to_string())
                }),
            ),
            ("corrupt", JsonValue::Bool(true)),
            (
                "diagnostic",
                JsonValue::String(bounded_cause(corrupt.diagnostic())),
            ),
            (
                "revision",
                JsonValue::String(corrupt.revision().as_str().to_string()),
            ),
        ]),
    }
}

fn require_empty(params: &[(String, JsonValue)]) -> Result<(), PublicError> {
    if params.is_empty() {
        Ok(())
    } else {
        Err(PublicError::InvalidParams)
    }
}

fn parse_name_only(params: &[(String, JsonValue)]) -> Result<HostName, PublicError> {
    if !has_exact_fields(params, &["host_name"]) {
        return Err(PublicError::InvalidParams);
    }
    parse_host_name(field(params, "host_name"))
}

fn parse_registration(
    params: &[(String, JsonValue)],
) -> Result<(HostRegistration, DesiredState), PublicError> {
    if !has_exact_fields(
        params,
        &[
            "host_name",
            "package_path",
            "package_hash",
            "restart_policy",
            "desired_state",
        ],
    ) {
        return Err(PublicError::InvalidParams);
    }
    let host_name = parse_host_name(field(params, "host_name"))?;
    let package_path = match field(params, "package_path") {
        Some(JsonValue::String(value)) => {
            PackagePath::new(value.clone()).map_err(|_| PublicError::InvalidParams)?
        }
        _ => return Err(PublicError::InvalidParams),
    };
    let package_hash = match field(params, "package_hash") {
        Some(JsonValue::String(value)) => decode_hash(value)?,
        _ => return Err(PublicError::InvalidParams),
    };
    let restart_policy = parse_restart_policy(field(params, "restart_policy"))?;
    let desired_state = parse_desired_state(field(params, "desired_state"))?;
    Ok((
        HostRegistration::new(host_name, package_path, package_hash, restart_policy),
        desired_state,
    ))
}

fn parse_pipeline_binding(
    params: &[(String, JsonValue)],
) -> Result<HostPipelineBinding, PublicError> {
    if !has_exact_fields(
        params,
        &[
            "pipeline_id",
            "host_name",
            "package_path",
            "package_hash",
            "restart_policy",
            "agent_id",
            "channels",
            "level_one_model",
        ],
    ) {
        return Err(PublicError::InvalidParams);
    }
    let pipeline_id = match field(params, "pipeline_id") {
        Some(JsonValue::String(value)) => PipelineId::new(decode_hex(value)?),
        _ => return Err(PublicError::InvalidParams),
    }
    .map_err(|_| PublicError::InvalidParams)?;
    let host_name = parse_host_name(field(params, "host_name"))?;
    let package_path = match field(params, "package_path") {
        Some(JsonValue::String(value)) => {
            PackagePath::new(value.clone()).map_err(|_| PublicError::InvalidParams)?
        }
        _ => return Err(PublicError::InvalidParams),
    };
    let package_hash = match field(params, "package_hash") {
        Some(JsonValue::String(value)) => decode_hash(value)?,
        _ => return Err(PublicError::InvalidParams),
    };
    let restart_policy = parse_restart_policy(field(params, "restart_policy"))?;
    let agent_id = match field(params, "agent_id") {
        Some(JsonValue::String(value)) => AgentId::new(decode_hex_vec(value)?),
        _ => return Err(PublicError::InvalidParams),
    }
    .map_err(|_| PublicError::InvalidParams)?;
    let channels = parse_channel_bindings(field(params, "channels"))?;
    let level_one_model = parse_level_one_model(field(params, "level_one_model"))?;
    let launch_bindings =
        LaunchBindings::new(channels, level_one_model).map_err(|_| PublicError::InvalidParams)?;
    Ok(HostPipelineBinding::new(
        pipeline_id,
        HostRegistration::new(host_name, package_path, package_hash, restart_policy),
        agent_id,
        launch_bindings,
    ))
}

fn parse_channel_bindings(value: Option<&JsonValue>) -> Result<Vec<ChannelBinding>, PublicError> {
    let Some(JsonValue::Array(values)) = value else {
        return Err(PublicError::InvalidParams);
    };
    values
        .iter()
        .map(|value| {
            let JsonValue::Object(fields) = value else {
                return Err(PublicError::InvalidParams);
            };
            if !has_exact_fields(fields, &["name", "access", "channel_id"]) {
                return Err(PublicError::InvalidParams);
            }
            let name = match field(fields, "name") {
                Some(JsonValue::String(value)) => value.clone(),
                _ => return Err(PublicError::InvalidParams),
            };
            let access = match field(fields, "access") {
                Some(JsonValue::String(value)) if value == "read" => ChannelBindingAccess::Read,
                Some(JsonValue::String(value)) if value == "write" => ChannelBindingAccess::Write,
                _ => return Err(PublicError::InvalidParams),
            };
            let channel_id = match field(fields, "channel_id") {
                Some(JsonValue::String(value)) => decode_hex(value)?,
                _ => return Err(PublicError::InvalidParams),
            };
            ChannelBinding::new(name, access, channel_id).map_err(|_| PublicError::InvalidParams)
        })
        .collect()
}

fn parse_level_one_model(
    value: Option<&JsonValue>,
) -> Result<Option<LevelOneModelBinding>, PublicError> {
    let fields = match value {
        Some(JsonValue::Null) => return Ok(None),
        Some(JsonValue::Object(fields)) => fields,
        _ => return Err(PublicError::InvalidParams),
    };
    if !has_exact_fields(fields, &["model", "temperature", "max_tokens"]) {
        return Err(PublicError::InvalidParams);
    }
    let model = match field(fields, "model") {
        Some(JsonValue::String(value)) => value.clone(),
        _ => return Err(PublicError::InvalidParams),
    };
    let temperature = match field(fields, "temperature") {
        Some(JsonValue::Number(JsonNumber::Integer(value))) => *value as f32,
        Some(JsonValue::Number(JsonNumber::UInteger(value))) => *value as f32,
        Some(JsonValue::Number(JsonNumber::Float(value))) => *value as f32,
        _ => return Err(PublicError::InvalidParams),
    };
    let max_tokens = match field(fields, "max_tokens") {
        Some(JsonValue::Number(JsonNumber::Integer(value))) => {
            u32::try_from(*value).map_err(|_| PublicError::InvalidParams)?
        }
        _ => return Err(PublicError::InvalidParams),
    };
    LevelOneModelBinding::new(model, temperature, max_tokens)
        .map(Some)
        .map_err(|_| PublicError::InvalidParams)
}

fn parse_host_name(value: Option<&JsonValue>) -> Result<HostName, PublicError> {
    match value {
        Some(JsonValue::String(value)) => {
            HostName::new(value.clone()).map_err(|_| PublicError::InvalidParams)
        }
        _ => Err(PublicError::InvalidParams),
    }
}

fn parse_restart_policy(value: Option<&JsonValue>) -> Result<RestartPolicy, PublicError> {
    match value {
        Some(JsonValue::String(value)) if value == "always" => Ok(RestartPolicy::Always),
        Some(JsonValue::String(value)) if value == "on_failure" => Ok(RestartPolicy::OnFailure),
        Some(JsonValue::String(value)) if value == "never" => Ok(RestartPolicy::Never),
        _ => Err(PublicError::InvalidParams),
    }
}

fn parse_desired_state(value: Option<&JsonValue>) -> Result<DesiredState, PublicError> {
    match value {
        Some(JsonValue::String(value)) if value == "running" => Ok(DesiredState::Running),
        Some(JsonValue::String(value)) if value == "stopped" => Ok(DesiredState::Stopped),
        _ => Err(PublicError::InvalidParams),
    }
}

fn decode_hash(value: &str) -> Result<[u8; 32], PublicError> {
    decode_hex(value)
}

fn decode_hex<const N: usize>(value: &str) -> Result<[u8; N], PublicError> {
    if value.len() != N * 2
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(PublicError::InvalidParams);
    }
    let mut output = [0_u8; N];
    for (index, byte) in output.iter_mut().enumerate() {
        let offset = index * 2;
        *byte =
            (hex_nibble(value.as_bytes()[offset]) << 4) | hex_nibble(value.as_bytes()[offset + 1]);
    }
    Ok(output)
}

fn decode_hex_vec(value: &str) -> Result<Vec<u8>, PublicError> {
    if value.is_empty()
        || !value.len().is_multiple_of(2)
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(PublicError::InvalidParams);
    }
    let mut output = Vec::with_capacity(value.len() / 2);
    for pair in value.as_bytes().as_chunks::<2>().0 {
        output.push((hex_nibble(pair[0]) << 4) | hex_nibble(pair[1]));
    }
    Ok(output)
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => 0,
    }
}

#[derive(Clone, Copy)]
enum PublicError {
    InvalidRequest,
    InvalidParams,
    Unauthenticated,
    AuthenticationFailed,
    AlreadyAuthenticated,
    Forbidden,
    NotFound,
    Conflict,
    Internal,
}

impl From<ControlPlaneError> for PublicError {
    fn from(error: ControlPlaneError) -> Self {
        match error {
            ControlPlaneError::InvalidInput => Self::InvalidParams,
            ControlPlaneError::NotFound => Self::NotFound,
            ControlPlaneError::Conflict => Self::Conflict,
            ControlPlaneError::Forbidden => Self::Forbidden,
            ControlPlaneError::Internal => Self::Internal,
        }
    }
}

impl PublicError {
    fn code(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidParams => "invalid_params",
            Self::Unauthenticated => "unauthenticated",
            Self::AuthenticationFailed => "authentication_failed",
            Self::AlreadyAuthenticated => "already_authenticated",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::Internal => "internal",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::InvalidRequest => "request envelope is invalid",
            Self::InvalidParams => "request parameters are invalid",
            Self::Unauthenticated => "connection is not authenticated",
            Self::AuthenticationFailed => "authentication failed",
            Self::AlreadyAuthenticated => "connection is already authenticated",
            Self::Forbidden => "operation is not authorized",
            Self::NotFound => "requested host was not found",
            Self::Conflict => "request conflicts with current state",
            Self::Internal => "operation failed",
        }
    }
}

fn success_response(id: &str, result: JsonValue) -> String {
    serialize(&object(vec![
        (
            "version",
            JsonValue::Number(JsonNumber::Integer(PROTOCOL_VERSION)),
        ),
        ("id", JsonValue::String(id.to_string())),
        ("ok", JsonValue::Bool(true)),
        ("result", result),
    ]))
    .expect("response values are finite JSON")
}

fn error_response(id: &str, error: PublicError) -> String {
    serialize(&object(vec![
        (
            "version",
            JsonValue::Number(JsonNumber::Integer(PROTOCOL_VERSION)),
        ),
        ("id", JsonValue::String(id.to_string())),
        ("ok", JsonValue::Bool(false)),
        (
            "error",
            object(vec![
                ("code", JsonValue::String(error.code().to_string())),
                ("message", JsonValue::String(error.message().to_string())),
            ]),
        ),
    ]))
    .expect("response values are finite JSON")
}

fn object(fields: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    )
}

fn loaded_host_json(host: &LoadedHost) -> JsonValue {
    let entry = host.entry();
    let registration = entry.registration();
    object(vec![
        (
            "host_name",
            JsonValue::String(registration.host_name().as_str().to_string()),
        ),
        (
            "package_path",
            JsonValue::String(registration.package_path().as_str().to_string()),
        ),
        (
            "package_hash",
            JsonValue::String(hex_bytes(registration.package_hash())),
        ),
        (
            "restart_policy",
            JsonValue::String(restart_policy_name(registration.restart_policy()).to_string()),
        ),
        (
            "desired_state",
            JsonValue::String(desired_state_name(entry.desired_state()).to_string()),
        ),
        ("observation", observation_json(entry.observation())),
        (
            "revision",
            JsonValue::String(host.revision().as_str().to_string()),
        ),
    ])
}

fn pipeline_binding_json(binding: &HostPipelineBinding) -> JsonValue {
    let registration = binding.registration();
    let launch_bindings = binding.launch_bindings();
    object(vec![
        (
            "pipeline_id",
            JsonValue::String(hex_bytes(binding.pipeline_id().as_bytes())),
        ),
        (
            "host_name",
            JsonValue::String(registration.host_name().as_str().to_string()),
        ),
        (
            "package_path",
            JsonValue::String(registration.package_path().as_str().to_string()),
        ),
        (
            "package_hash",
            JsonValue::String(hex_bytes(registration.package_hash())),
        ),
        (
            "restart_policy",
            JsonValue::String(restart_policy_name(registration.restart_policy()).to_string()),
        ),
        (
            "agent_id",
            JsonValue::String(hex_bytes(binding.agent_id().as_bytes())),
        ),
        (
            "channels",
            JsonValue::Array(
                launch_bindings
                    .channels()
                    .iter()
                    .map(channel_binding_json)
                    .collect(),
            ),
        ),
        (
            "level_one_model",
            launch_bindings
                .level_one_model()
                .map_or(JsonValue::Null, level_one_model_json),
        ),
    ])
}

fn channel_binding_json(binding: &ChannelBinding) -> JsonValue {
    object(vec![
        ("name", JsonValue::String(binding.name().to_string())),
        (
            "access",
            JsonValue::String(
                match binding.access() {
                    ChannelBindingAccess::Read => "read",
                    ChannelBindingAccess::Write => "write",
                }
                .to_string(),
            ),
        ),
        (
            "channel_id",
            JsonValue::String(hex_bytes(&binding.channel_id())),
        ),
    ])
}

fn level_one_model_json(binding: &LevelOneModelBinding) -> JsonValue {
    object(vec![
        ("model", JsonValue::String(binding.model().to_string())),
        (
            "temperature",
            JsonValue::Number(JsonNumber::Float(f64::from(binding.temperature()))),
        ),
        (
            "max_tokens",
            JsonValue::Number(JsonNumber::Integer(i64::from(binding.max_tokens()))),
        ),
    ])
}

fn loaded_pipeline_binding_json(binding: &LoadedHostPipelineBinding) -> JsonValue {
    object(vec![
        ("binding", pipeline_binding_json(binding.binding())),
        (
            "revision",
            JsonValue::String(binding.revision().as_str().to_string()),
        ),
    ])
}

fn unwired_pipeline_json(binding: Option<&HostPipelineBinding>) -> JsonValue {
    object(vec![
        ("unwired", JsonValue::Bool(binding.is_some())),
        (
            "binding",
            binding.map_or(JsonValue::Null, pipeline_binding_json),
        ),
    ])
}

fn observation_json(observation: &chief_of_staff_service_registry::HostObservation) -> JsonValue {
    object(vec![
        ("status", status_json(observation.status())),
        ("process_id", optional_u32(observation.process_id())),
        ("started_at_ns", optional_u64(observation.started_at_ns())),
        (
            "last_heartbeat_ns",
            optional_u64(observation.last_heartbeat_ns()),
        ),
        (
            "control_channel_id",
            optional_channel(observation.control_channel_id()),
        ),
        (
            "restart_count",
            JsonValue::Number(JsonNumber::Integer(i64::from(observation.restart_count()))),
        ),
        (
            "last_restart_ns",
            optional_u64(observation.last_restart_ns()),
        ),
    ])
}

fn status_json(status: &HostStatus) -> JsonValue {
    match status {
        HostStatus::Starting => object(vec![("kind", JsonValue::String("starting".to_string()))]),
        HostStatus::Running => object(vec![("kind", JsonValue::String("running".to_string()))]),
        HostStatus::Restarting => {
            object(vec![("kind", JsonValue::String("restarting".to_string()))])
        }
        HostStatus::Stopping => object(vec![("kind", JsonValue::String("stopping".to_string()))]),
        HostStatus::Stopped => object(vec![("kind", JsonValue::String("stopped".to_string()))]),
        HostStatus::Crashed { exit_code } => object(vec![
            ("kind", JsonValue::String("crashed".to_string())),
            ("exit_code", optional_i32(*exit_code)),
        ]),
        // `until_ns` is reported only when the quarantine actually lifts.
        // `permanent` and `expired` together say which of the three cases this
        // is; neither alone does. The reading is monotonic and
        // scoped to the daemon run named by `boot_id`, so a client must not
        // compare it against anything of its own -- reporting it bare would
        // invite exactly that.
        HostStatus::Quarantined { until, reason } => object(match until {
            QuarantineDeadline::Permanent => vec![
                ("kind", JsonValue::String("quarantined".to_string())),
                ("permanent", JsonValue::Bool(true)),
                ("reason", JsonValue::String(reason.clone())),
            ],
            // A lapsed deadline reports as already expired: it came from a
            // record whose deadline this daemon cannot place on its own clock,
            // and there is no number to give a client that would mean anything.
            QuarantineDeadline::Lapsed => vec![
                ("kind", JsonValue::String("quarantined".to_string())),
                ("permanent", JsonValue::Bool(false)),
                ("expired", JsonValue::Bool(true)),
                ("reason", JsonValue::String(reason.clone())),
            ],
            QuarantineDeadline::Until { boot_id, ns } => vec![
                ("kind", JsonValue::String("quarantined".to_string())),
                ("permanent", JsonValue::Bool(false)),
                ("boot_id", JsonValue::String(boot_id.to_string())),
                ("until_ns", JsonValue::String(ns.to_string())),
                ("reason", JsonValue::String(reason.clone())),
            ],
        }),
    }
}

fn reconcile_report_json(report: &ReconcileReport) -> JsonValue {
    let hosts = report.outcomes().iter().map(|outcome| {
        object(vec![
            (
                "host_name",
                JsonValue::String(outcome.host_name().as_str().to_string()),
            ),
            (
                "action",
                JsonValue::String(reconcile_action_name(outcome.action()).to_string()),
            ),
            // `null` when the host's registry record was undecodable: there is
            // no stored status to report (D18R R2a).
            (
                "status",
                outcome.status().map_or(JsonValue::Null, status_json),
            ),
            // Present only for a failed outcome.
            (
                "failure",
                outcome.failure().map_or(JsonValue::Null, |failure| {
                    JsonValue::String(failure.to_string())
                }),
            ),
        ])
    });
    // A record whose key was unusable has no host. It is still listed -- as a
    // failed entry with a null host name -- so a damaged registry never reads
    // as a clean one.
    let unreadable = report.unreadable_records().iter().map(|record| {
        object(vec![
            ("host_name", JsonValue::Null),
            (
                "action",
                JsonValue::String(reconcile_action_name(ReconcileAction::Failed).to_string()),
            ),
            ("status", JsonValue::Null),
            (
                "failure",
                JsonValue::String(record.diagnostic().to_string()),
            ),
        ])
    });
    JsonValue::Array(hosts.chain(unreadable).collect())
}

fn health_json(health: &HostHealth) -> JsonValue {
    object(vec![
        ("durable", loaded_host_json(health.durable())),
        ("authoritative", authority_json(health.authoritative())),
    ])
}

fn authority_json(authority: &SupervisorObservation) -> JsonValue {
    match authority {
        SupervisorObservation::Absent => {
            object(vec![("kind", JsonValue::String("absent".to_string()))])
        }
        SupervisorObservation::Instance(instance) => object(vec![
            ("kind", JsonValue::String("instance".to_string())),
            (
                "package_hash",
                JsonValue::String(hex_bytes(instance.package_hash())),
            ),
            ("phase", supervisor_phase_json(instance.phase())),
            ("process_id", optional_u32(instance.process_id())),
            ("started_at_ns", optional_u64(instance.started_at_ns())),
            (
                "last_heartbeat_ns",
                optional_u64(instance.last_heartbeat_ns()),
            ),
            (
                "control_channel_id",
                optional_channel(instance.control_channel_id()),
            ),
        ]),
    }
}

fn supervisor_phase_json(phase: SupervisorPhase) -> JsonValue {
    match phase {
        SupervisorPhase::Starting => {
            object(vec![("kind", JsonValue::String("starting".to_string()))])
        }
        SupervisorPhase::Running => {
            object(vec![("kind", JsonValue::String("running".to_string()))])
        }
        SupervisorPhase::Stopping => {
            object(vec![("kind", JsonValue::String("stopping".to_string()))])
        }
        SupervisorPhase::Exited { exit_code } => object(vec![
            ("kind", JsonValue::String("exited".to_string())),
            ("exit_code", optional_i32(exit_code)),
        ]),
    }
}

fn optional_u64(value: Option<u64>) -> JsonValue {
    value.map_or(JsonValue::Null, |value| {
        JsonValue::String(value.to_string())
    })
}

fn optional_u32(value: Option<u32>) -> JsonValue {
    value.map_or(JsonValue::Null, |value| {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    })
}

fn optional_i32(value: Option<i32>) -> JsonValue {
    value.map_or(JsonValue::Null, |value| {
        JsonValue::Number(JsonNumber::Integer(i64::from(value)))
    })
}

fn optional_channel(value: Option<chief_of_staff_channel_crypto::ChannelId>) -> JsonValue {
    value.map_or(JsonValue::Null, |value| {
        JsonValue::String(hex_bytes(&value.0))
    })
}

fn hex_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[usize::from(byte >> 4)]));
        output.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    output
}

fn restart_policy_name(policy: RestartPolicy) -> &'static str {
    match policy {
        RestartPolicy::Always => "always",
        RestartPolicy::OnFailure => "on_failure",
        RestartPolicy::Never => "never",
    }
}

fn desired_state_name(state: DesiredState) -> &'static str {
    match state {
        DesiredState::Running => "running",
        DesiredState::Stopped => "stopped",
    }
}

fn reconcile_action_name(action: ReconcileAction) -> &'static str {
    match action {
        ReconcileAction::Observed => "observed",
        ReconcileAction::Started => "started",
        ReconcileAction::Stopped => "stopped",
        ReconcileAction::Deferred => "deferred",
        ReconcileAction::Failed => "failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chief_of_staff_orchestrator_core::{ChannelWiringRequest, PipelineWiringRequest};
    use chief_of_staff_process_supervisor::MonotonicClock;
    use chief_of_staff_service_reconciler::{ReconcileConfig, SupervisorObservation};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;
    use storage_core::InMemoryStorageBackend;
    use websocket_runtime::{WebSocketClient, WebSocketClientOptions};

    #[derive(Default)]
    struct FakeSupervisor {
        observations: BTreeMap<String, SupervisorObservation>,
    }

    impl HostSupervisor for FakeSupervisor {
        // A per-host failure is reported rather than raised, so the error has
        // to be describable. This fake never produces one.
        type Error = String;

        fn inspect(
            &mut self,
            registration: &HostRegistration,
        ) -> Result<SupervisorObservation, Self::Error> {
            Ok(self
                .observations
                .get(registration.host_name().as_str())
                .cloned()
                .unwrap_or_else(SupervisorObservation::absent))
        }

        fn start(&mut self, _registration: &HostRegistration) -> Result<(), Self::Error> {
            Ok(())
        }

        fn is_active(&mut self, _host_name: &HostName) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn stop(&mut self, _host_name: &HostName) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    struct TestClock(AtomicU64);

    impl TestClock {
        fn new() -> Self {
            Self(AtomicU64::new(100))
        }
    }

    impl MonotonicClock for TestClock {
        fn now_ns(&self) -> u64 {
            self.0.fetch_add(1, Ordering::SeqCst)
        }
    }

    struct NoopWiring;

    impl ChannelWiringAuthorizer for NoopWiring {
        type Error = ();

        fn authorize(
            &mut self,
            _context: &chief_of_staff_trust_checker::TrustRequestContext,
            _request: ChannelWiringRequest<'_>,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    impl PipelineWiringAuthorizer for NoopWiring {
        type Error = ();

        fn authorize_pipeline(
            &mut self,
            _context: &TrustRequestContext,
            _request: PipelineWiringRequest<'_>,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn owned_process_core_satisfies_threaded_daemon_handler_bounds() {
        fn assert_control_plane<C: ChiefControlPlane + Send + 'static>() {}
        type OwnedCore = chief_of_staff_orchestrator_core::ProcessOrchestratorCore<NoopWiring>;
        assert_control_plane::<OwnedCore>();
    }

    #[derive(Clone)]
    struct TestAuthorizer {
        accept_credential: bool,
        allow_operation: bool,
        fail_authorize: bool,
        seen_credentials: Arc<Mutex<Vec<String>>>,
        operations: Arc<Mutex<Vec<Operation>>>,
    }

    impl TestAuthorizer {
        fn allowing() -> Self {
            Self {
                accept_credential: true,
                allow_operation: true,
                fail_authorize: false,
                seen_credentials: Arc::new(Mutex::new(Vec::new())),
                operations: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl SessionAuthorizer for TestAuthorizer {
        type Session = String;
        type Error = ();

        fn authenticate(&self, credential: &str) -> Result<Self::Session, Self::Error> {
            self.seen_credentials
                .lock()
                .expect("credentials mutex poisoned")
                .push(credential.to_string());
            if self.accept_credential && credential == "secret" {
                Ok("operator".to_string())
            } else {
                Err(())
            }
        }

        fn authorize(
            &self,
            session: &Self::Session,
            operation: Operation,
        ) -> Result<bool, Self::Error> {
            assert_eq!(session, "operator");
            self.operations
                .lock()
                .expect("operations mutex poisoned")
                .push(operation);
            if self.fail_authorize {
                Err(())
            } else {
                Ok(self.allow_operation)
            }
        }

        fn requester_id<'a>(&self, session: &'a Self::Session) -> &'a str {
            session
        }
    }

    fn core(backend: Arc<InMemoryStorageBackend>) -> OrchestratorCore<FakeSupervisor, NoopWiring> {
        OrchestratorCore::new(
            backend,
            FakeSupervisor::default(),
            NoopWiring,
            Arc::new(TestClock::new()),
            ReconcileConfig::new(1, 50).expect("valid reconcile config"),
        )
    }

    fn request(id: &str, method: &str, params: &str) -> String {
        format!("{{\"version\":1,\"id\":\"{id}\",\"method\":\"{method}\",\"params\":{params}}}")
    }

    fn uuid_v7(tag: u8) -> [u8; 16] {
        let mut bytes = [tag; 16];
        bytes[6] = 0x70;
        bytes[8] = 0x80;
        bytes
    }

    fn test_pipeline_binding(registration: HostRegistration) -> HostPipelineBinding {
        HostPipelineBinding::new(
            PipelineId::new(uuid_v7(9)).unwrap(),
            registration,
            AgentId::new(b"typed-agent".to_vec()).unwrap(),
            LaunchBindings::new(
                vec![
                    ChannelBinding::new("input", ChannelBindingAccess::Read, uuid_v7(1)).unwrap(),
                    ChannelBinding::new("output", ChannelBindingAccess::Write, uuid_v7(2)).unwrap(),
                ],
                Some(LevelOneModelBinding::new("model:one", 0.25, 512).unwrap()),
            )
            .unwrap(),
        )
    }

    fn authenticate<C: ChiefControlPlane>(
        api: &DaemonApi<C, TestAuthorizer>,
        session: &mut DaemonSession<String>,
    ) -> String {
        api.handle_text(
            session,
            &request("auth", "authenticate", r#"{"credential":"secret"}"#),
        )
    }

    /// A damaged registry is reported through the wire, not hidden by it: a
    /// readable-name record is a failed host with a null status, and an
    /// unusable-key record is a failed entry with a null host name (D18R R2a).
    #[test]
    fn reconcile_report_lists_corrupt_records_with_null_status_and_host() {
        use storage_core::{StorageBackend, StorageMetadata, StoragePutInput};
        let backend = Arc::new(InMemoryStorageBackend::new());
        for key in ["hosts/rotten-host", "hosts/Bad_KEY-leak"] {
            backend
                .put(
                    StoragePutInput::new(
                        "chief-service-registry",
                        key,
                        "application/vnd.coding-adventures.chief-host-v1",
                        StorageMetadata::Object(Vec::new()),
                        b"SECRET".to_vec(),
                    )
                    .unwrap(),
                )
                .unwrap();
        }
        let api = DaemonApi::new(core(Arc::clone(&backend)), TestAuthorizer::allowing());
        let mut session = DaemonSession::default();
        authenticate(&api, &mut session);
        let reconciled = api.handle_text(&mut session, &request("tick", "reconcile_once", "{}"));
        assert!(reconciled.contains(r#""ok":true"#), "{reconciled}");
        assert!(
            reconciled.contains(r#""host_name":"rotten-host""#),
            "{reconciled}"
        );
        assert!(reconciled.contains(r#""host_name":null"#), "{reconciled}");
        assert!(reconciled.contains(r#""status":null"#), "{reconciled}");
        assert_eq!(reconciled.matches(r#""action":"failed""#).count(), 2);
        assert!(!reconciled.contains("SECRET"));
        assert!(!reconciled.contains("leak"));
    }

    #[test]
    fn authenticated_host_lifecycle_round_trips_all_core_operations() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let authorizer = TestAuthorizer::allowing();
        let operations = Arc::clone(&authorizer.operations);
        let seen = Arc::clone(&authorizer.seen_credentials);
        let api = DaemonApi::new(core(Arc::clone(&backend)), authorizer);
        let mut session = DaemonSession::default();

        let authenticated = authenticate(&api, &mut session);
        assert!(authenticated.contains(r#""ok":true"#));
        assert!(!authenticated.contains("secret"));
        assert!(session.is_authenticated());
        assert_eq!(*seen.lock().unwrap(), ["secret"]);

        let hash = "11".repeat(32);
        let registered = api.handle_text(
            &mut session,
            &request(
                "register",
                "register_host",
                &format!(
                    r#"{{"host_name":"agent-one","package_path":"/agents/one","package_hash":"{hash}","restart_policy":"always","desired_state":"stopped"}}"#
                ),
            ),
        );
        assert!(registered.contains(r#""host_name":"agent-one""#));
        assert!(registered.contains(r#""revision":"r1""#));
        assert!(registered.contains(r#""started_at_ns":null"#));

        let replacement_hash = "22".repeat(32);
        let reloaded = api.handle_text(
            &mut session,
            &request(
                "reload",
                "reload_host",
                &format!(
                    r#"{{"host_name":"agent-one","package_path":"/agents/two","package_hash":"{replacement_hash}","restart_policy":"on_failure","desired_state":"stopped"}}"#
                ),
            ),
        );
        assert!(reloaded.contains(&replacement_hash));
        assert!(reloaded.contains("/agents/two"));

        let pipeline_id = hex_bytes(&uuid_v7(9));
        let wired = api.handle_text(
            &mut session,
            &request(
                "wire",
                "wire_host_pipeline",
                &format!(
                    r#"{{"pipeline_id":"{pipeline_id}","host_name":"agent-one","package_path":"/agents/two","package_hash":"{replacement_hash}","restart_policy":"on_failure","agent_id":"6167656e742d6f6e65","channels":[],"level_one_model":null}}"#
                ),
            ),
        );
        assert!(wired.contains(r#""pipeline_id""#), "{wired}");
        assert!(wired.contains(r#""revision""#), "{wired}");
        let unwired = api.handle_text(
            &mut session,
            &request(
                "unwire",
                "unwire_host_pipeline",
                r#"{"host_name":"agent-one"}"#,
            ),
        );
        assert!(unwired.contains(r#""unwired":true"#), "{unwired}");
        assert!(unwired.contains(&pipeline_id), "{unwired}");

        let listed = api.handle_text(&mut session, &request("list", "list_hosts", "{}"));
        assert!(listed.contains(r#""host_name":"agent-one""#));

        let running = api.handle_text(
            &mut session,
            &request(
                "state",
                "set_desired_state",
                r#"{"host_name":"agent-one","desired_state":"running"}"#,
            ),
        );
        assert!(running.contains(r#""desired_state":"running""#));

        let reconciled = api.handle_text(&mut session, &request("tick", "reconcile_once", "{}"));
        assert!(reconciled.contains(r#""action":"started""#));

        let health = api.handle_text(
            &mut session,
            &request("health", "health_check", r#"{"host_name":"agent-one"}"#),
        );
        assert!(health.contains(r#""durable""#));
        assert!(health.contains(r#""authoritative":{"kind":"absent"}"#));

        let stopped = api.handle_text(
            &mut session,
            &request(
                "stop",
                "set_desired_state",
                r#"{"host_name":"agent-one","desired_state":"stopped"}"#,
            ),
        );
        assert!(stopped.contains(r#""desired_state":"stopped""#));
        let deregistered = api.handle_text(
            &mut session,
            &request("remove", "deregister_host", r#"{"host_name":"agent-one"}"#),
        );
        assert!(deregistered.contains(r#""deregistered":true"#));
        assert_eq!(
            *operations.lock().unwrap(),
            [
                Operation::RegisterHost,
                Operation::ReloadHost,
                Operation::WireHostPipeline,
                Operation::UnwireHostPipeline,
                Operation::ListHosts,
                Operation::SetDesiredState,
                Operation::ReconcileOnce,
                Operation::HealthCheck,
                Operation::SetDesiredState,
                Operation::DeregisterHost,
            ]
        );

        let (core, _authorizer) = api.into_parts().expect("unpoisoned API");
        assert!(core.list_hosts().unwrap().is_empty());
    }

    #[test]
    fn requests_require_authentication_and_each_authorization_decision() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let mut denied = TestAuthorizer::allowing();
        denied.allow_operation = false;
        let api = DaemonApi::new(core(Arc::clone(&backend)), denied);
        let mut session = DaemonSession::default();

        let unauthenticated = api.handle_text(&mut session, &request("1", "list_hosts", "{}"));
        assert!(unauthenticated.contains(r#""code":"unauthenticated""#));
        authenticate(&api, &mut session);
        let forbidden = api.handle_text(&mut session, &request("2", "list_hosts", "{}"));
        assert!(forbidden.contains(r#""code":"forbidden""#));

        let backend = Arc::new(InMemoryStorageBackend::new());
        let mut failed = TestAuthorizer::allowing();
        failed.fail_authorize = true;
        let api = DaemonApi::new(core(Arc::clone(&backend)), failed);
        let mut session = DaemonSession::default();
        authenticate(&api, &mut session);
        let internal = api.handle_text(&mut session, &request("3", "list_hosts", "{}"));
        assert!(internal.contains(r#""code":"internal""#));
    }

    #[test]
    fn authentication_is_bounded_connection_local_and_never_echoed() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let mut authorizer = TestAuthorizer::allowing();
        authorizer.accept_credential = false;
        let api = DaemonApi::new(core(Arc::clone(&backend)), authorizer);
        let mut first = DaemonSession::default();
        let failed = api.handle_text(
            &mut first,
            &request("1", "authenticate", r#"{"credential":"do-not-echo"}"#),
        );
        assert!(failed.contains(r#""code":"authentication_failed""#));
        assert!(!failed.contains("do-not-echo"));
        assert!(!first.is_authenticated());

        let backend = Arc::new(InMemoryStorageBackend::new());
        let api = DaemonApi::new(core(Arc::clone(&backend)), TestAuthorizer::allowing());
        let mut first = DaemonSession::default();
        authenticate(&api, &mut first);
        let repeated = authenticate(&api, &mut first);
        assert!(repeated.contains(r#""code":"already_authenticated""#));
        let second = DaemonSession::<String>::default();
        assert!(!second.is_authenticated());

        for params in [
            "{}".to_string(),
            r#"{"credential":1}"#.to_string(),
            r#"{"credential":""}"#.to_string(),
            format!(
                r#"{{"credential":"{}"}}"#,
                "x".repeat(MAX_CREDENTIAL_BYTES + 1)
            ),
            r#"{"credential":"secret","extra":true}"#.to_string(),
        ] {
            let mut session = DaemonSession::default();
            let response =
                api.handle_text(&mut session, &request("bound", "authenticate", &params));
            assert!(response.contains(r#""code":"invalid_params""#));
        }
    }

    #[test]
    fn untrusted_json_and_envelopes_are_strictly_bounded() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let api = DaemonApi::new(core(Arc::clone(&backend)), TestAuthorizer::allowing());
        let cases = [
            "not json".to_string(),
            "[]".to_string(),
            r#"{"version":1,"id":"x","id":"y","method":"list_hosts","params":{}}"#.to_string(),
            r#"{"version":1,"id":"x","method":"list_hosts","params":{"nested":{"a":1,"a":2}}}"#
                .to_string(),
            r#"{"version":1,"id":"x","method":"list_hosts","params":{},"extra":1}"#.to_string(),
            r#"{"version":1.0,"id":"x","method":"list_hosts","params":{}}"#.to_string(),
            r#"{"version":1,"id":"","method":"list_hosts","params":{}}"#.to_string(),
            r#"{"version":1,"id":"x","method":"unknown","params":{}}"#.to_string(),
            r#"{"version":1,"id":"x","method":"list_hosts","params":[]}"#.to_string(),
        ];
        for input in cases {
            let mut session = DaemonSession::default();
            let response = api.handle_text(&mut session, &input);
            assert!(response.contains(r#""code":"invalid_request""#), "{input}");
        }

        let mut deep = "0".to_string();
        for _ in 0..140 {
            deep = format!("[{deep}]");
        }
        let mut session = DaemonSession::default();
        assert!(api
            .handle_text(&mut session, &deep)
            .contains(r#""code":"invalid_request""#));
        assert!(api
            .handle_text(&mut session, &"x".repeat(MAX_REQUEST_BYTES + 1))
            .contains(r#""code":"invalid_request""#));
    }

    #[test]
    fn parameter_validation_and_control_plane_errors_are_stable() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let api = DaemonApi::new(core(Arc::clone(&backend)), TestAuthorizer::allowing());
        let mut session = DaemonSession::default();
        authenticate(&api, &mut session);

        for (method, params) in [
            ("list_hosts", r#"{"extra":true}"#),
            (
                "set_desired_state",
                r#"{"host_name":"A","desired_state":"running"}"#,
            ),
            (
                "set_desired_state",
                r#"{"host_name":"valid-host","desired_state":"paused"}"#,
            ),
            ("health_check", "{}"),
            ("deregister_host", r#"{"host_name":1}"#),
            ("register_host", r#"{"host_name":"valid-host"}"#),
        ] {
            let response = api.handle_text(&mut session, &request("bad", method, params));
            assert!(response.contains(r#""code":"invalid_params""#), "{method}");
        }

        for hash in ["0".repeat(63), "A".repeat(64), "g".repeat(64)] {
            let params = format!(
                r#"{{"host_name":"valid-host","package_path":"/x","package_hash":"{hash}","restart_policy":"never","desired_state":"stopped"}}"#
            );
            assert!(api
                .handle_text(&mut session, &request("hash", "register_host", &params))
                .contains(r#""code":"invalid_params""#));
        }

        let missing = api.handle_text(
            &mut session,
            &request("missing", "health_check", r#"{"host_name":"missing-host"}"#),
        );
        assert!(missing.contains(r#""code":"not_found""#));
    }

    #[test]
    fn pipeline_parameters_are_exact_bounded_and_cannot_spoof_requester_context() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let api = DaemonApi::new(core(backend), TestAuthorizer::allowing());
        let mut session = DaemonSession::default();
        authenticate(&api, &mut session);
        let pipeline_id = hex_bytes(&uuid_v7(9));
        let channel_id = hex_bytes(&uuid_v7(1));
        let hash = "11".repeat(32);
        let base = format!(
            r#""pipeline_id":"{pipeline_id}","host_name":"agent-one","package_path":"/agents/one","package_hash":"{hash}","restart_policy":"always","agent_id":"6167656e742d6f6e65""#
        );
        let valid = format!(r#"{{{base},"channels":[],"level_one_model":null}}"#);
        let invalid = [
            "{}".to_string(),
            format!(r#"{{{base},"channels":[],"level_one_model":null,"requested_by":"attacker"}}"#),
            valid.replacen(&pipeline_id, &"00".repeat(16), 1),
            valid.replacen("6167656e742d6f6e65", "0", 1),
            format!(
                r#"{{{base},"channels":[{{"name":"input","access":"execute","channel_id":"{channel_id}"}}],"level_one_model":null}}"#
            ),
            format!(
                r#"{{{base},"channels":[{{"name":"input","access":"read","channel_id":"{channel_id}"}},{{"name":"input","access":"write","channel_id":"{}"}}],"level_one_model":null}}"#,
                hex_bytes(&uuid_v7(2))
            ),
            format!(
                r#"{{{base},"channels":[],"level_one_model":{{"model":"one","temperature":2.1,"max_tokens":512}}}}"#
            ),
            format!(
                r#"{{{base},"channels":[],"level_one_model":{{"model":"one","temperature":0.5,"max_tokens":0}}}}"#
            ),
        ];
        for params in invalid {
            let response = api.handle_text(
                &mut session,
                &request("pipeline-invalid", "wire_host_pipeline", &params),
            );
            assert!(
                response.contains(r#""code":"invalid_params""#),
                "{params}: {response}"
            );
        }
    }

    #[test]
    fn websocket_events_are_text_only_and_control_events_are_runtime_owned() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let api = DaemonApi::new(core(Arc::clone(&backend)), TestAuthorizer::allowing());
        let mut session = DaemonSession::default();
        assert!(
            api.handle(&mut session, MessageEvent::Binary(vec![1, 2]))
                .close
        );
        assert!(!api.handle(&mut session, MessageEvent::Ping(vec![1])).close);
        assert!(!api.handle(&mut session, MessageEvent::Pong(vec![1])).close);
    }

    struct EmptyControlPlane;

    impl ChiefControlPlane for EmptyControlPlane {
        fn register_host(
            &mut self,
            _registration: HostRegistration,
            _desired_state: DesiredState,
        ) -> Result<LoadedHost, ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn reload_host(
            &mut self,
            _registration: HostRegistration,
            _desired_state: DesiredState,
        ) -> Result<LoadedHost, ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn list_hosts(&mut self) -> Result<Vec<RegistryListEntry>, ControlPlaneError> {
            Ok(Vec::new())
        }

        fn set_desired_state(
            &mut self,
            _host_name: &HostName,
            _desired_state: DesiredState,
        ) -> Result<LoadedHost, ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn reconcile_once(&mut self) -> Result<ReconcileReport, ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn health_check(&mut self, _host_name: &HostName) -> Result<HostHealth, ControlPlaneError> {
            Err(ControlPlaneError::NotFound)
        }

        fn deregister_host(&mut self, _host_name: &HostName) -> Result<(), ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn deregister_corrupt_host(
            &mut self,
            _host_name: &HostName,
            _revision: &Revision,
        ) -> Result<(), ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn replace_corrupt_host(
            &mut self,
            _registration: HostRegistration,
            _desired_state: DesiredState,
            _revision: &Revision,
        ) -> Result<LoadedHost, ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn wire_host_pipeline(
            &mut self,
            _context: &TrustRequestContext,
            _binding: HostPipelineBinding,
        ) -> Result<LoadedHostPipelineBinding, ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }

        fn unwire_host_pipeline(
            &mut self,
            _context: &TrustRequestContext,
            _host_name: &HostName,
        ) -> Result<Option<HostPipelineBinding>, ControlPlaneError> {
            Err(ControlPlaneError::Internal)
        }
    }

    #[test]
    fn local_scheduler_reconciliation_uses_the_serialized_control_plane() {
        let api = DaemonApi::new(EmptyControlPlane, TestAuthorizer::allowing());
        assert_eq!(api.reconcile_once(), Err(ControlPlaneError::Internal));
    }

    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    type HostPlatform = transport_platform::bsd::KqueueTransportPlatform;
    #[cfg(target_os = "linux")]
    type HostPlatform = transport_platform::linux::EpollTransportPlatform;
    #[cfg(target_os = "windows")]
    type HostPlatform = transport_platform::windows::WindowsTransportPlatform;

    fn host_platform() -> HostPlatform {
        HostPlatform::new().expect("host platform")
    }

    #[test]
    fn real_loopback_client_authenticates_and_lists_over_websocket() {
        let api = Arc::new(DaemonApi::new(
            EmptyControlPlane,
            TestAuthorizer::allowing(),
        ));
        let mut runtime = bind_daemon(
            host_platform(),
            BindAddress::Ip("127.0.0.1:0".parse().unwrap()),
            WebSocketServerOptions::default(),
            api,
        )
        .expect("bind daemon");
        let address = runtime.local_addr();
        let stop = runtime.stop_handle();
        let server = thread::spawn(move || runtime.serve().expect("serve daemon"));
        let mut client = WebSocketClient::connect(
            "127.0.0.1",
            address.port(),
            "/chief",
            WebSocketClientOptions::default(),
        )
        .expect("connect client");

        client
            .send_text(request(
                "auth",
                "authenticate",
                r#"{"credential":"secret"}"#,
            ))
            .unwrap();
        let MessageEvent::Text(authenticated) = client.receive().unwrap() else {
            panic!("expected authentication text response")
        };
        assert!(authenticated.contains(r#""authenticated":true"#));
        client
            .send_text(request("list", "list_hosts", "{}"))
            .unwrap();
        let MessageEvent::Text(listed) = client.receive().unwrap() else {
            panic!("expected list text response")
        };
        assert!(listed.contains(r#""result":[]"#));
        client.close(Some(1000), "done").unwrap();
        let _ = client.receive();
        stop.stop();
        server.join().unwrap();
    }

    #[test]
    fn typed_client_constructs_all_requests_and_decodes_remote_errors() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        struct RecordingControlPlane(Arc<Mutex<Vec<&'static str>>>);
        impl RecordingControlPlane {
            fn record(&self, operation: &'static str) {
                self.0.lock().unwrap().push(operation);
            }
        }
        impl ChiefControlPlane for RecordingControlPlane {
            fn register_host(
                &mut self,
                registration: HostRegistration,
                desired_state: DesiredState,
            ) -> Result<LoadedHost, ControlPlaneError> {
                assert_eq!(registration.host_name().as_str(), "typed-host");
                assert_eq!(registration.package_path().as_str(), "/agents/typed");
                assert_eq!(registration.package_hash(), &[0xab; 32]);
                assert_eq!(registration.restart_policy(), RestartPolicy::OnFailure);
                assert_eq!(desired_state, DesiredState::Stopped);
                self.record("register");
                Err(ControlPlaneError::Internal)
            }

            fn reload_host(
                &mut self,
                registration: HostRegistration,
                desired_state: DesiredState,
            ) -> Result<LoadedHost, ControlPlaneError> {
                assert_eq!(registration.host_name().as_str(), "typed-host");
                assert_eq!(registration.package_path().as_str(), "/agents/typed");
                assert_eq!(registration.package_hash(), &[0xab; 32]);
                assert_eq!(registration.restart_policy(), RestartPolicy::OnFailure);
                assert_eq!(desired_state, DesiredState::Stopped);
                self.record("reload");
                Err(ControlPlaneError::Conflict)
            }

            fn list_hosts(&mut self) -> Result<Vec<RegistryListEntry>, ControlPlaneError> {
                self.record("list");
                Ok(Vec::new())
            }

            fn set_desired_state(
                &mut self,
                host_name: &HostName,
                desired_state: DesiredState,
            ) -> Result<LoadedHost, ControlPlaneError> {
                assert_eq!(host_name.as_str(), "typed-host");
                assert_eq!(desired_state, DesiredState::Running);
                self.record("set");
                Err(ControlPlaneError::Conflict)
            }

            fn reconcile_once(&mut self) -> Result<ReconcileReport, ControlPlaneError> {
                self.record("reconcile");
                Err(ControlPlaneError::Internal)
            }

            fn health_check(
                &mut self,
                host_name: &HostName,
            ) -> Result<HostHealth, ControlPlaneError> {
                assert_eq!(host_name.as_str(), "typed-host");
                self.record("health");
                Err(ControlPlaneError::NotFound)
            }

            fn deregister_host(&mut self, host_name: &HostName) -> Result<(), ControlPlaneError> {
                assert_eq!(host_name.as_str(), "typed-host");
                self.record("deregister");
                Err(ControlPlaneError::Forbidden)
            }

            fn deregister_corrupt_host(
                &mut self,
                _host_name: &HostName,
                _revision: &Revision,
            ) -> Result<(), ControlPlaneError> {
                Err(ControlPlaneError::Internal)
            }

            fn replace_corrupt_host(
                &mut self,
                _registration: HostRegistration,
                _desired_state: DesiredState,
                _revision: &Revision,
            ) -> Result<LoadedHost, ControlPlaneError> {
                Err(ControlPlaneError::Internal)
            }

            fn wire_host_pipeline(
                &mut self,
                context: &TrustRequestContext,
                binding: HostPipelineBinding,
            ) -> Result<LoadedHostPipelineBinding, ControlPlaneError> {
                assert_eq!(context.requested_by(), "operator");
                assert_eq!(context.request_id(), "9");
                assert_eq!(binding.pipeline_id().as_bytes(), &uuid_v7(9));
                assert_eq!(binding.registration().host_name().as_str(), "typed-host");
                assert_eq!(
                    binding.registration().package_path().as_str(),
                    "/agents/typed"
                );
                assert_eq!(binding.registration().package_hash(), &[0xab; 32]);
                assert_eq!(binding.agent_id().as_bytes(), b"typed-agent");
                let channels = binding.launch_bindings().channels();
                assert_eq!(channels.len(), 2);
                assert_eq!(channels[0].name(), "input");
                assert_eq!(channels[0].access(), ChannelBindingAccess::Read);
                assert_eq!(channels[0].channel_id(), uuid_v7(1));
                assert_eq!(channels[1].name(), "output");
                assert_eq!(channels[1].access(), ChannelBindingAccess::Write);
                assert_eq!(channels[1].channel_id(), uuid_v7(2));
                let model = binding.launch_bindings().level_one_model().unwrap();
                assert_eq!(model.model(), "model:one");
                assert_eq!(model.temperature(), 0.25);
                assert_eq!(model.max_tokens(), 512);
                self.record("wire_pipeline");
                Err(ControlPlaneError::Forbidden)
            }

            fn unwire_host_pipeline(
                &mut self,
                context: &TrustRequestContext,
                host_name: &HostName,
            ) -> Result<Option<HostPipelineBinding>, ControlPlaneError> {
                assert_eq!(context.requested_by(), "operator");
                assert_eq!(context.request_id(), "10");
                assert_eq!(host_name.as_str(), "typed-host");
                self.record("unwire_pipeline");
                Ok(None)
            }
        }

        let api = Arc::new(DaemonApi::new(
            RecordingControlPlane(Arc::clone(&calls)),
            TestAuthorizer::allowing(),
        ));
        let mut runtime = bind_daemon(
            host_platform(),
            BindAddress::Ip("127.0.0.1:0".parse().unwrap()),
            WebSocketServerOptions::default(),
            api,
        )
        .unwrap();
        let address = runtime.local_addr();
        let stop = runtime.stop_handle();
        let server = thread::spawn(move || runtime.serve().unwrap());
        let mut client = DaemonClient::connect(
            "127.0.0.1",
            address.port(),
            "/chief",
            WebSocketClientOptions::default(),
        )
        .unwrap();
        assert!(matches!(
            client.authenticate(""),
            Err(DaemonClientError::InvalidCredential)
        ));
        let auth = client.authenticate("secret").unwrap();
        assert!(matches!(auth, JsonValue::Object(_)));
        assert_eq!(client.list_hosts().unwrap(), JsonValue::Array(Vec::new()));

        let host_name = HostName::new("typed-host").unwrap();
        let registration = HostRegistration::new(
            host_name.clone(),
            PackagePath::new("/agents/typed").unwrap(),
            [0xab; 32],
            RestartPolicy::OnFailure,
        );
        let register = client
            .register_host(&registration, DesiredState::Stopped)
            .unwrap_err();
        assert_eq!(register.remote_code(), Some("internal"));
        assert_eq!(register.remote_message(), Some("operation failed"));
        assert_eq!(register.to_string(), "chief daemon rejected the request");
        assert_eq!(
            client
                .reload_host(&registration, DesiredState::Stopped)
                .unwrap_err()
                .remote_code(),
            Some("conflict")
        );

        assert_eq!(
            client
                .set_desired_state(&host_name, DesiredState::Running)
                .unwrap_err()
                .remote_code(),
            Some("conflict")
        );
        assert_eq!(
            client.reconcile_once().unwrap_err().remote_code(),
            Some("internal")
        );
        assert_eq!(
            client.health_check(&host_name).unwrap_err().remote_code(),
            Some("not_found")
        );
        assert_eq!(
            client
                .deregister_host(&host_name)
                .unwrap_err()
                .remote_code(),
            Some("forbidden")
        );
        let pipeline = test_pipeline_binding(registration);
        assert_eq!(
            client
                .wire_host_pipeline(&pipeline)
                .unwrap_err()
                .remote_code(),
            Some("forbidden")
        );
        let unwired = client.unwire_host_pipeline(&host_name).unwrap();
        let serialized = serialize(&unwired).unwrap();
        assert!(serialized.contains(r#""unwired":false"#));
        assert!(serialized.contains(r#""binding":null"#));
        assert_eq!(
            *calls.lock().unwrap(),
            [
                "list",
                "register",
                "reload",
                "set",
                "reconcile",
                "health",
                "deregister",
                "wire_pipeline",
                "unwire_pipeline"
            ]
        );
        client.close().unwrap();
        stop.stop();
        server.join().unwrap();
    }

    #[test]
    fn typed_client_rejects_malformed_or_mismatched_responses() {
        let invalid = [
            "not json".to_string(),
            "[]".to_string(),
            r#"{"version":2,"id":"1","ok":true,"result":{}}"#.to_string(),
            r#"{"version":1,"id":"2","ok":true,"result":{}}"#.to_string(),
            r#"{"version":1,"id":"1","ok":true,"result":{},"extra":1}"#.to_string(),
            r#"{"version":1,"id":"1","ok":true,"result":{"x":1,"x":2}}"#.to_string(),
            r#"{"version":1,"id":"1","ok":false,"error":[]}"#.to_string(),
            r#"{"version":1,"id":"1","ok":false,"error":{"code":"BAD","message":"bad"}}"#
                .to_string(),
            r#"{"version":1,"id":"1","ok":false,"error":{"code":"bad","message":"line\nfeed"}}"#
                .to_string(),
        ];
        for response in invalid {
            assert!(matches!(
                decode_client_response(&response, "1"),
                Err(DaemonClientError::InvalidResponse)
            ));
        }
        assert!(matches!(
            decode_client_response(&"x".repeat(MAX_REQUEST_BYTES + 1), "1"),
            Err(DaemonClientError::InvalidResponse)
        ));
        let remote = decode_client_response(
            r#"{"version":1,"id":"1","ok":false,"error":{"code":"forbidden","message":"operation is not authorized"}}"#,
            "1",
        )
        .unwrap_err();
        assert_eq!(remote.remote_code(), Some("forbidden"));
        assert_eq!(remote.remote_message(), Some("operation is not authorized"));
        assert!(std::error::Error::source(&remote).is_none());
        assert_eq!(
            DaemonClientError::RequestIdExhausted.to_string(),
            "chief daemon client request IDs exhausted"
        );
        assert_eq!(
            DaemonClientError::InvalidResponse.to_string(),
            "chief daemon client received an invalid response"
        );
    }

    #[test]
    fn helpers_cover_precision_safe_variants_and_payload_blind_displays() {
        assert_eq!(hex_bytes(&[0, 15, 16, 255]), "000f10ff");
        assert_eq!(restart_policy_name(RestartPolicy::OnFailure), "on_failure");
        assert_eq!(desired_state_name(DesiredState::Stopped), "stopped");
        assert_eq!(reconcile_action_name(ReconcileAction::Deferred), "deferred");
        assert_eq!(reconcile_action_name(ReconcileAction::Failed), "failed");
        assert_eq!(
            DaemonApiError::Poisoned.to_string(),
            "chief daemon API control plane is unavailable"
        );
        assert_eq!(
            map_registry_error(RegistryError::TooManyHosts),
            ControlPlaneError::Internal
        );
        assert_eq!(
            PublicError::from(ControlPlaneError::Forbidden).code(),
            "forbidden"
        );
        let statuses = [
            HostStatus::Starting,
            HostStatus::Running,
            HostStatus::Restarting,
            HostStatus::Stopping,
            HostStatus::Stopped,
            HostStatus::Crashed { exit_code: Some(7) },
            HostStatus::Quarantined {
                until: QuarantineDeadline::Permanent,
                reason: "policy".to_string(),
            },
            HostStatus::Quarantined {
                until: QuarantineDeadline::Until {
                    boot_id: 11,
                    ns: u64::MAX,
                },
                reason: "policy".to_string(),
            },
        ];
        let text = statuses
            .iter()
            .map(status_json)
            .map(|value| serialize(&value).unwrap())
            .collect::<String>();
        // A u64 is serialised as a string, so full precision survives.
        assert!(text.contains(&u64::MAX.to_string()));
        assert!(text.contains("quarantined"));
        // A permanent quarantine reports no deadline at all -- there is no
        // sentinel number for a client to compare against its own clock.
        assert!(text.contains("\"permanent\":true"));
        assert!(text.contains("\"boot_id\":\"11\""));
        for phase in [
            SupervisorPhase::Starting,
            SupervisorPhase::Running,
            SupervisorPhase::Stopping,
            SupervisorPhase::Exited { exit_code: None },
        ] {
            assert!(matches!(supervisor_phase_json(phase), JsonValue::Object(_)));
        }
    }

    #[test]
    fn poisoned_control_plane_maps_to_stable_internal_failure() {
        struct PanickingControlPlane;
        impl ChiefControlPlane for PanickingControlPlane {
            fn register_host(
                &mut self,
                _: HostRegistration,
                _: DesiredState,
            ) -> Result<LoadedHost, ControlPlaneError> {
                unreachable!()
            }
            fn reload_host(
                &mut self,
                _: HostRegistration,
                _: DesiredState,
            ) -> Result<LoadedHost, ControlPlaneError> {
                unreachable!()
            }
            fn list_hosts(&mut self) -> Result<Vec<RegistryListEntry>, ControlPlaneError> {
                panic!("poison")
            }
            fn set_desired_state(
                &mut self,
                _: &HostName,
                _: DesiredState,
            ) -> Result<LoadedHost, ControlPlaneError> {
                unreachable!()
            }
            fn reconcile_once(&mut self) -> Result<ReconcileReport, ControlPlaneError> {
                unreachable!()
            }
            fn health_check(&mut self, _: &HostName) -> Result<HostHealth, ControlPlaneError> {
                unreachable!()
            }
            fn deregister_host(&mut self, _: &HostName) -> Result<(), ControlPlaneError> {
                unreachable!()
            }
            fn deregister_corrupt_host(
                &mut self,
                _host_name: &HostName,
                _revision: &Revision,
            ) -> Result<(), ControlPlaneError> {
                Err(ControlPlaneError::Internal)
            }

            fn replace_corrupt_host(
                &mut self,
                _registration: HostRegistration,
                _desired_state: DesiredState,
                _revision: &Revision,
            ) -> Result<LoadedHost, ControlPlaneError> {
                Err(ControlPlaneError::Internal)
            }

            fn wire_host_pipeline(
                &mut self,
                _: &TrustRequestContext,
                _: HostPipelineBinding,
            ) -> Result<LoadedHostPipelineBinding, ControlPlaneError> {
                unreachable!()
            }
            fn unwire_host_pipeline(
                &mut self,
                _: &TrustRequestContext,
                _: &HostName,
            ) -> Result<Option<HostPipelineBinding>, ControlPlaneError> {
                unreachable!()
            }
        }
        let api = DaemonApi::new(PanickingControlPlane, TestAuthorizer::allowing());
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut session = DaemonSession::default();
            authenticate(&api, &mut session);
            let _ = api.handle_text(&mut session, &request("x", "list_hosts", "{}"));
        }));
        assert!(panic.is_err());
        assert!(matches!(api.into_parts(), Err(DaemonApiError::Poisoned)));
    }

    /// The whole operator path over the wire: see the corrupt record without its
    /// bytes, then repair it by naming the revision shown (D18R R2d).
    #[test]
    fn corrupt_records_are_listed_and_repaired_over_the_wire() {
        use storage_core::{StorageBackend, StorageMetadata, StoragePutInput};
        let backend = Arc::new(InMemoryStorageBackend::new());
        let rot = |host: &str| {
            backend
                .put(
                    StoragePutInput::new(
                        "chief-service-registry",
                        format!("hosts/{host}"),
                        "application/vnd.coding-adventures.chief-host-v1",
                        StorageMetadata::Object(Vec::new()),
                        b"SECRET".to_vec(),
                    )
                    .unwrap(),
                )
                .unwrap()
                .revision
        };
        let authorizer = TestAuthorizer::allowing();
        let operations = Arc::clone(&authorizer.operations);
        let api = DaemonApi::new(core(Arc::clone(&backend)), authorizer);
        let mut session = DaemonSession::default();
        authenticate(&api, &mut session);
        let gone = rot("gone-host");
        let kept = rot("kept-host");

        let listed = api.handle_text(&mut session, &request("list", "list_hosts", "{}"));
        assert!(listed.contains(r#""ok":true"#), "{listed}");
        assert!(listed.contains(r#""corrupt":true"#), "{listed}");
        assert!(listed.contains(r#""host_name":"gone-host""#), "{listed}");
        assert!(
            listed.contains(&format!(r#""revision":"{gone}""#)),
            "{listed}"
        );
        assert!(!listed.contains("SECRET"));

        let deregister =
            |revision: &Revision| format!(r#"{{"host_name":"gone-host","revision":"{revision}"}}"#);
        let stale = api.handle_text(
            &mut session,
            &request("stale", "deregister_corrupt_host", &deregister(&kept)),
        );
        assert!(stale.contains(r#""code":"conflict""#), "{stale}");
        let removed = api.handle_text(
            &mut session,
            &request("remove", "deregister_corrupt_host", &deregister(&gone)),
        );
        assert!(removed.contains(r#""deregistered":true"#), "{removed}");

        let replacement = format!(
            r#"{{"host_name":"kept-host","package_path":"pkg/agent","package_hash":"{}","restart_policy":"never","desired_state":"stopped","revision":"{kept}"}}"#,
            "22".repeat(32)
        );
        let replaced = api.handle_text(
            &mut session,
            &request("replace", "replace_corrupt_host", &replacement),
        );
        assert!(replaced.contains(r#""ok":true"#), "{replaced}");
        // Now valid, so the same request cannot overwrite it again.
        let again = api.handle_text(
            &mut session,
            &request("again", "replace_corrupt_host", &replacement),
        );
        assert!(again.contains(r#""code":"conflict""#), "{again}");
        let listed = api.handle_text(&mut session, &request("list2", "list_hosts", "{}"));
        assert!(!listed.contains("corrupt"), "{listed}");
        assert!(listed.contains(r#""host_name":"kept-host""#), "{listed}");

        for params in [
            r#"{"host_name":"gone-host"}"#,
            r#"{"host_name":"gone-host","revision":7}"#,
            r#"{"host_name":"gone-host","revision":""}"#,
        ] {
            let rejected = api.handle_text(
                &mut session,
                &request("bad", "deregister_corrupt_host", params),
            );
            assert!(
                rejected.contains(r#""code":"invalid_params""#),
                "{rejected}"
            );
        }
        // Each repair is its own authorization decision.
        let operations = operations.lock().unwrap();
        assert!(operations.contains(&Operation::DeregisterCorruptHost));
        assert!(operations.contains(&Operation::ReplaceCorruptHost));
    }
}
