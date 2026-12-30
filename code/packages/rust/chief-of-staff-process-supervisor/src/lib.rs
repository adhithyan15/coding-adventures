//! Verified OS-process supervision for D18 Chief hosts.
//!
//! The service registry contains durable intent, not process authority. This
//! adapter re-verifies packages, owns child handles, carries the secure control
//! protocol over bounded pipes, and fails closed on transport or protocol error.
//!
//! ## Nothing here waits for a host
//!
//! The daemon calls this adapter while holding its control-plane lock, which
//! every API request and every reconcile tick needs. So `start` and `stop`
//! only *begin* something, and `refresh` (which `inspect` runs) later looks
//! at how far it got (issue 22138):
//!
//! ```text
//! start ──▶ Starting ──── Ready seen by refresh ─────▶ Running
//!              │  the broker's relay verifies and starts  │
//!              │  the broker, and checks its Ready        │
//!              │  the host's pump then does the handshake │
//!              │  Ready not seen by the deadline          │ stop
//!              ▼                                          ▼
//!           Exited ◀── host exited, or deadline passed ─ Stopping
//! ```
//!
//! Nor does `start` read the agent's package (issue 22681). Verifying it means
//! reading and hashing every file in it, so the first `start` only hands that
//! to a preparation thread and returns. The launch itself is made by a later
//! `start`, which the reconciler calls for as long as the host is still wanted:
//!
//! ```text
//!   start ──▶ preparing ── start again, verdict in ──▶ commit ──▶ Starting
//!             (no process;      (under the lock: bindings, broker check,
//!              a thread          spawn)
//!              verifies)
//!                 └── stop ──▶ nothing was ever spawned
//! ```
//!
//! `inspect` never commits. It reports a host being prepared as `Starting`
//! with no process id, so a query, or a tick for a host the operator has since
//! stopped, cannot launch anything.
//!
//! Nor does `start` do a broker's disk work (issues 22659 and 22681): checking
//! the secret directories, abandoning the previous broker's reservations,
//! opening the key files, hashing the broker binary and running it all happen
//! on the broker's relay thread. What stays under the lock is what must agree
//! with state the lock protects: resolving the binding (so an unwire or rewire
//! cannot slip between it and the spawn), the one-live-broker check, and the
//! spawn of the host that those two authorise.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use chief_of_staff_broker_callbacks::InFlight;
use chief_of_staff_broker_launcher::{
    abandon_pending_on_write_channels, spawn as spawn_broker, start_relay_launching,
    BrokerKeyFiles, BrokerProgram, BrokerRelay, BrokerSlot, ConfinementKind, HostGone, LaunchError,
    PinnedBindingResolver, RelayConfig, ResponseSink,
};
use chief_of_staff_channel_crypto::ChannelId;
use chief_of_staff_channel_endpoints::MessageMetadataSource;
use chief_of_staff_host_control_protocol::{
    ChannelBindingAccess, ChildControl, ChildEvent, CompletionCall, DataPlaneFailure,
    DataPlaneRequest, DataPlaneResponse, LaunchBindings, ModelToolCall, OrchestratorControl,
    OrchestratorEvent, PackageTrust, PackageTrustType, ToolCompletionCall,
};
use chief_of_staff_host_data_plane::HostDataPlaneDispatcher;
use chief_of_staff_host_runtime::{
    check_package_manifest, verify_agent_package, AgentPackageRuntime, HostRuntimeError,
    PackageKeyType, PackageKeyring, TrustedPackageKey,
};
use chief_of_staff_pipeline_bindings::{HostPipelineBinding, PipelineBindingStore, PipelineId};
use chief_of_staff_secure_host_channel::{
    BootstrapOffer, ChildBootstrap, ClientHello, HostId, OrchestratorBootstrap, SessionId,
};
use chief_of_staff_service_reconciler::{HostSupervisor, SupervisorObservation};
use chief_of_staff_service_registry::{HostName, HostRegistration};
use chief_of_staff_tool_api::PrivilegeTier;
use coding_adventures_x3dh::IdentityKeyPair;
use core::fmt::{self, Display, Formatter};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use storage_core::StorageBackend;

mod request_budget;
use request_budget::TokenBucket;
pub use request_budget::{FrameBudget, RequestBudget};

const MAX_RECORD_BYTES: usize = 1024 * 1024;
const MAX_FIXED_ARGUMENTS: usize = 128;
const MAX_PENDING_RECORDS: usize = 64;
const PACKAGE_RUNTIME_ARGUMENT: &str = "--package-runtime";

/// Stable, input-independent process-supervision failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessSupervisorError {
    /// Program, argument, or timeout configuration is invalid.
    InvalidConfiguration,
    /// Signed-package verification failed.
    PackageVerification,
    /// The verified package identity differs from the registered hash.
    PackageMismatch,
    /// The signed manifest does not parse, or no host profile can be derived
    /// from it (D18V V-D2a).
    PackageManifest,
    /// The signed manifest claims a privilege tier above the ceiling of the
    /// key that signed the package (D18V V-D2a).
    PackageTierExceeded,
    /// A fresh valid UUID-v7 session could not be produced.
    SessionGeneration,
    /// Secure-channel bootstrap construction or authentication failed.
    Bootstrap,
    /// Process creation or required pipe acquisition failed.
    Spawn,
    /// A pipe read, write, flush, or process-management operation failed.
    ProcessIo,
    /// The child did not complete secure bootstrap before the deadline.
    /// Reported by the first call that looks at the host after it, not by
    /// `start`, which does not wait.
    BootstrapTimeout,
    /// A length-prefixed stream record was invalid or incomplete.
    Framing,
    /// Authenticated host-control processing failed closed.
    Control,
    /// The orchestrator requested graceful termination during a data-plane exchange.
    Terminated,
    /// Pipeline launch bindings were absent, invalid, or incompatible with the package runtime.
    LaunchBindings,
    /// A different package is already active under this host name.
    ActivePackageMismatch,
    /// No supervised process exists under the requested host name.
    HostNotFound,
    /// The host was asked to stop and has not exited yet; try again later.
    StillStopping,
    /// The agent's broker could not be launched, or its keys did not match
    /// its channel definitions (D18S P2.6d). `start` returns it only if a
    /// bound channel has no key declared. A broker that cannot be started
    /// (pending reservations, secret directory, key file, binary,
    /// confinement, spawn), misses its ready deadline, sends a wrong `Ready`
    /// or exits is reported by the first call that looks at the host
    /// afterwards.
    BrokerLaunch,
    /// The agent's previous broker has not finished yet; try again later.
    BrokerBusy,
    /// The host's previous incarnation still has a dispatch running; try
    /// again later (D18S P2.6d-4).
    DispatchBusy,
    /// The agent's broker ended or misbehaved; its host was ended with it.
    Broker,
    /// The broker's grant ledger could not be used, so it was not launched
    /// and its host was ended (issue 22162; D18S, grant ledger). Any other
    /// failure to launch is [`Self::BrokerLaunch`].
    BrokerLedger,
    /// An access entry an earlier broker left could not be removed, so the
    /// next was not launched and its host was ended (issue 22162).
    BrokerStaleAccess,
    /// A broker was ended, but an access entry it held could not be taken
    /// back (issue 22162). Reported once, by the first call that looks at
    /// its host afterwards. The grant ledger still names the file, and the
    /// agent's next broker is refused while the entry stays.
    BrokerRevoke,
    /// The host is bound to a channel, and no channel brokers are
    /// configured to hold its keys (D18S P2.6d-2c). Only refused when
    /// [`ProcessHostSupervisor::refusing_unbrokered_channels`] is set.
    ChannelsNeedBroker,
}

impl Display for ProcessSupervisorError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidConfiguration => "process-supervisor: invalid configuration",
            Self::PackageVerification => "process-supervisor: package verification failed",
            Self::PackageMismatch => "process-supervisor: package identity mismatch",
            Self::PackageManifest => "process-supervisor: signed package manifest refused",
            Self::PackageTierExceeded => {
                "process-supervisor: package privilege tier exceeds its signing key's ceiling"
            }
            Self::SessionGeneration => "process-supervisor: session generation failed",
            Self::Bootstrap => "process-supervisor: secure bootstrap failed",
            Self::Spawn => "process-supervisor: child spawn failed",
            Self::ProcessIo => "process-supervisor: process I/O failed",
            Self::BootstrapTimeout => "process-supervisor: bootstrap timed out",
            Self::Framing => "process-supervisor: invalid framed record",
            Self::Control => "process-supervisor: host-control failure",
            Self::Terminated => "process-supervisor: graceful termination requested",
            Self::LaunchBindings => "process-supervisor: launch bindings unavailable",
            Self::ActivePackageMismatch => "process-supervisor: active package identity mismatch",
            Self::HostNotFound => "process-supervisor: host not found",
            Self::StillStopping => "process-supervisor: host is still stopping",
            Self::BrokerLaunch => "process-supervisor: broker launch failed",
            Self::BrokerBusy => "process-supervisor: previous broker still finishing",
            Self::DispatchBusy => "process-supervisor: previous dispatch still finishing",
            Self::Broker => "process-supervisor: broker ended",
            Self::BrokerLedger => {
                "process-supervisor: broker not launched: grant ledger refused (storage \
                 namespace chief-of-staff/windows-grants)"
            }
            Self::BrokerStaleAccess => {
                "process-supervisor: broker not launched: an old access entry could not be \
                 removed (storage namespace chief-of-staff/windows-grants)"
            }
            Self::BrokerRevoke => {
                "process-supervisor: a broker's access entry could not be removed (storage \
                 namespace chief-of-staff/windows-grants)"
            }
            Self::ChannelsNeedBroker => "process-supervisor: channels need a broker",
        })
    }
}

impl std::error::Error for ProcessSupervisorError {}

/// Redacted failure returned by a manifest-blind launch-binding authority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaunchBindingProviderError;

impl Display for LaunchBindingProviderError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("host launch bindings unavailable")
    }
}

impl std::error::Error for LaunchBindingProviderError {}

/// Injected manifest-blind authority for one registered host's launch bindings.
///
/// Implementations are expected to resolve durable pipeline wiring by immutable
/// host and package identity. The independently verifying child remains
/// responsible for matching returned names to its signed manifest.
pub trait HostLaunchBindingProvider: Send + Sync {
    /// Return the exact authorized bindings for this registered package launch.
    fn launch_bindings(
        &self,
        registration: &HostRegistration,
        runtime: AgentPackageRuntime,
    ) -> Result<LaunchBindings, LaunchBindingProviderError>;

    /// The whole resolved pipeline binding, which a broker serves (D18S
    /// P2.6d). Providers without durable bindings refuse.
    fn pipeline_binding(
        &self,
        _registration: &HostRegistration,
    ) -> Result<HostPipelineBinding, LaunchBindingProviderError> {
        Err(LaunchBindingProviderError)
    }
}

/// Fail-closed launch-binding provider for compositions without pipeline wiring.
#[derive(Default)]
pub struct DenyHostLaunchBindings;

impl HostLaunchBindingProvider for DenyHostLaunchBindings {
    fn launch_bindings(
        &self,
        _registration: &HostRegistration,
        _runtime: AgentPackageRuntime,
    ) -> Result<LaunchBindings, LaunchBindingProviderError> {
        Err(LaunchBindingProviderError)
    }
}

/// Storage-backed manifest-blind launch authority for production composition.
pub struct DurableHostLaunchBindings {
    backend: Arc<dyn StorageBackend>,
}

impl DurableHostLaunchBindings {
    /// Bind launch resolution to the daemon's durable storage backend.
    pub fn new(backend: Arc<dyn StorageBackend>) -> Self {
        Self { backend }
    }
}

impl HostLaunchBindingProvider for DurableHostLaunchBindings {
    fn launch_bindings(
        &self,
        registration: &HostRegistration,
        _runtime: AgentPackageRuntime,
    ) -> Result<LaunchBindings, LaunchBindingProviderError> {
        PipelineBindingStore::new(self.backend.as_ref())
            .resolve_launch(registration)
            .map_err(|_| LaunchBindingProviderError)
    }

    fn pipeline_binding(
        &self,
        registration: &HostRegistration,
    ) -> Result<HostPipelineBinding, LaunchBindingProviderError> {
        PipelineBindingStore::new(self.backend.as_ref())
            .resolve_launch_binding(registration)
            .map_err(|_| LaunchBindingProviderError)
    }
}

/// One shell-free executable plus bounded fixed arguments used for every host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostProgram {
    executable: PathBuf,
    arguments: Vec<OsString>,
}

impl HostProgram {
    /// Validate a host executable and its fixed arguments.
    pub fn new<I, S>(
        executable: impl Into<PathBuf>,
        arguments: I,
    ) -> Result<Self, ProcessSupervisorError>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        let executable = executable.into();
        let arguments = arguments.into_iter().map(Into::into).collect::<Vec<_>>();
        if !executable.is_absolute() || arguments.len() > MAX_FIXED_ARGUMENTS {
            return Err(ProcessSupervisorError::InvalidConfiguration);
        }
        Ok(Self {
            executable,
            arguments,
        })
    }

    /// Return the configured executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Return the shell-free fixed argument list.
    pub fn arguments(&self) -> &[OsString] {
        &self.arguments
    }
}

/// Validated launch and deadline configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessSupervisorConfig {
    program: HostProgram,
    bootstrap_timeout: Duration,
    graceful_stop_timeout: Duration,
}

impl ProcessSupervisorConfig {
    /// Construct configuration with non-zero bounded waits.
    pub fn new(
        program: HostProgram,
        bootstrap_timeout: Duration,
        graceful_stop_timeout: Duration,
    ) -> Result<Self, ProcessSupervisorError> {
        if bootstrap_timeout.is_zero() || graceful_stop_timeout.is_zero() {
            return Err(ProcessSupervisorError::InvalidConfiguration);
        }
        Ok(Self {
            program,
            bootstrap_timeout,
            graceful_stop_timeout,
        })
    }

    /// Return the configured host program.
    pub fn program(&self) -> &HostProgram {
        &self.program
    }

    /// Return the secure-bootstrap deadline.
    pub fn bootstrap_timeout(&self) -> Duration {
        self.bootstrap_timeout
    }

    /// Return the graceful-stop deadline.
    pub fn graceful_stop_timeout(&self) -> Duration {
        self.graceful_stop_timeout
    }
}

/// Trusted monotonic nanosecond source.
pub trait MonotonicClock: Send + Sync {
    /// Sample opaque monotonic nanoseconds.
    fn now_ns(&self) -> u64;
}

/// How a host's pump waits when the host is over its frame budget (issue
/// 22506).
///
/// Injected, so a test can stand in a pacer that moves a fake clock instead of
/// sleeping.
pub trait Pacer: Send + Sync {
    /// Wait for about `duration`. The pump asks for short waits only, and
    /// looks at its stop flag between them.
    fn pause(&self, duration: Duration);
}

/// The production [`Pacer`]: sleep the calling thread. The supervisor never
/// builds one itself; the application boundary does, where it builds its
/// clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct ThreadPacer;

impl Pacer for ThreadPacer {
    fn pause(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

/// How long an unanswered request counts as proof that its host is alive,
/// unless [`ProcessHostSupervisor::with_max_in_flight`] says otherwise.
///
/// The longest legitimate request is a model completion. The daemon lets an
/// operator give an Ollama model a timeout of at most five minutes
/// (`chief-of-staff-daemon-config`), and that timeout applies to each socket
/// step, not to the whole request: connecting, writing and then reading a
/// reply that is not streamed can take about five minutes each. Tool calls
/// are far shorter (seconds; an approval about a minute). Fifteen minutes is
/// three of those steps: above anything legitimate, and still an end.
pub const DEFAULT_MAX_IN_FLIGHT: Duration = Duration::from_secs(15 * 60);

/// Everything the supervisor needs to give each agent its own broker (D18S
/// P2.6d-2b). Without it, channel requests go to the in-daemon dispatcher,
/// as before.
pub struct ChannelBrokers {
    program: Arc<BrokerProgram>,
    keys: BrokerKeyFiles,
    backend: Arc<dyn StorageBackend>,
    metadata: Arc<dyn MessageMetadataSource>,
    relay: RelayConfig,
    /// How long a new broker has to send its `Ready`. The host's bootstrap
    /// timeout caps it.
    ready_timeout: Duration,
}

impl ChannelBrokers {
    /// Brokers launched from `program`, holding the keys `keys` names, over
    /// `backend`, with message ids and timestamps from `metadata`.
    pub fn new(
        program: Arc<BrokerProgram>,
        keys: BrokerKeyFiles,
        backend: Arc<dyn StorageBackend>,
        metadata: Arc<dyn MessageMetadataSource>,
        relay: RelayConfig,
        ready_timeout: Duration,
    ) -> Self {
        Self {
            program,
            keys,
            backend,
            metadata,
            relay,
            ready_timeout,
        }
    }
}

/// Asked at two points of a launch, and able only to delay or refuse them.
///
/// It never sees or supplies a byte of a package, so it cannot make one pass:
/// the same rule as the broker launcher's read gate. Tests use it to hold a
/// verification open, or to fail a launch late. Without one, nothing is asked.
pub trait LaunchGate: Send + Sync {
    /// Asked on the preparation thread before it reads the package. Return
    /// once it may be read; `false` refuses it.
    fn admit_verification(&self, registration: &HostRegistration) -> bool;

    /// Asked at commit, under the caller's lock, before the host's pump is
    /// started; `false` fails the launch. A gate in production must not wait
    /// here.
    fn admit_pump(&self, _registration: &HostRegistration) -> bool {
        true
    }
}

/// How many packages are verified at once unless
/// [`ProcessHostSupervisor::with_max_concurrent_verifications`] says
/// otherwise.
///
/// A verification holds its whole package in memory and keeps a disk busy.
/// At daemon start every wanted host asks at once, so without a bound that is
/// all of their packages together. Four is enough that one slow package does
/// not make every other host wait, and small enough to keep the peak modest.
pub const DEFAULT_MAX_CONCURRENT_VERIFICATIONS: NonZeroUsize = match NonZeroUsize::new(4) {
    Some(limit) => limit,
    None => NonZeroUsize::MIN,
};

/// What verifying a package yields, carried from the preparation thread back to
/// the control-plane lock. Everything here comes from the package and the
/// (immutable) keyring; nothing from durable state, which is read at commit.
struct PreparedPackage {
    runtime: AgentPackageRuntime,
    directory: PathBuf,
    trust: PackageTrust,
}

/// One host between its first `start` and its spawn (issue 22681).
///
/// A request first waits for one of the verification slots (`thread` is
/// `None`), oldest `ticket` first. The thread only reads, so there is nothing
/// to undo when its result is not wanted: the result is dropped. Two flags say
/// what became of the request:
///
/// | `wanted` | `stale` | meaning                                        |
/// |----------|---------|------------------------------------------------|
/// | yes      | no      | commit the verdict at the next `start`         |
/// | no       | yes     | stopped: nothing will be launched              |
/// | yes      | yes     | stopped or changed, then asked again: verify   |
/// |          |         | afresh once this thread has finished           |
///
/// A withdrawn entry is removed once it has no thread running. Until then it
/// is kept, so one host never has two preparation threads at once, however
/// often it is stopped and started while its storage is slow.
struct PendingLaunch {
    registration: HostRegistration,
    ticket: u64,
    thread: Option<JoinHandle<Result<PreparedPackage, ProcessSupervisorError>>>,
    wanted: bool,
    stale: bool,
}

impl PendingLaunch {
    /// Whether its thread is still reading, and so holds a slot.
    fn is_verifying(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }
}

/// Verify one package. Runs on the preparation thread, off the control-plane
/// lock: it reads the files at the registered path and hashes all of them.
///
/// Verifying early and spawning later opens no new hole. What runs is decided
/// by the host, which verifies the package again for itself and must report
/// the registered digest before it is `Ready`; a package changed after this
/// check therefore fails that launch.
fn prepare_package(
    registration: &HostRegistration,
    keyring: &PackageKeyring,
    gate: Option<&dyn LaunchGate>,
) -> Result<PreparedPackage, ProcessSupervisorError> {
    if gate.is_some_and(|gate| !gate.admit_verification(registration)) {
        return Err(ProcessSupervisorError::PackageVerification);
    }
    let package_path = Path::new(registration.package_path().as_str());
    let package = verify_agent_package(package_path, keyring)
        .map_err(|_| ProcessSupervisorError::PackageVerification)?;
    if package.digest() != *registration.package_hash() {
        return Err(ProcessSupervisorError::PackageMismatch);
    }
    // D18V V-D2a. The signature proves who sealed these bytes, not that
    // the signer may claim what they claim. Refuse here, before bindings
    // are resolved, a broker launched or a host spawned: the host gets
    // model and channel access from those, whatever tools it is offered.
    check_package_manifest(&package).map_err(|error| match error {
        HostRuntimeError::PackageTierExceeded { .. } => ProcessSupervisorError::PackageTierExceeded,
        _ => ProcessSupervisorError::PackageManifest,
    })?;
    let trust = keyring
        .trusted_key(package.key_id())
        .ok_or(ProcessSupervisorError::PackageVerification)
        .and_then(package_trust_record)?;
    Ok(PreparedPackage {
        runtime: package.runtime(),
        directory: package.path().to_path_buf(),
        trust,
    })
}

/// Monotonic clock measured from one process-local `Instant` origin.
pub struct SystemMonotonicClock {
    origin: Instant,
}

impl SystemMonotonicClock {
    /// Create a fresh process-local origin.
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemMonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MonotonicClock for SystemMonotonicClock {
    fn now_ns(&self) -> u64 {
        self.origin.elapsed().as_nanos().min(u64::MAX as u128) as u64
    }
}

/// Source of fresh valid UUID-v7 secure-session identities.
pub trait SessionIdSource: Send {
    /// Return the next per-spawn session.
    fn next_session(&mut self) -> Result<SessionId, ProcessSupervisorError>;
}

/// Production UUID-v7 session source.
#[derive(Default)]
pub struct UuidV7SessionIdSource;

impl SessionIdSource for UuidV7SessionIdSource {
    fn next_session(&mut self) -> Result<SessionId, ProcessSupervisorError> {
        let uuid =
            coding_adventures_uuid::v7().map_err(|_| ProcessSupervisorError::SessionGeneration)?;
        SessionId::new(uuid.bytes()).map_err(|_| ProcessSupervisorError::SessionGeneration)
    }
}

enum ReaderEvent {
    Record { bytes: Vec<u8>, received_at_ns: u64 },
    Failure(ProcessSupervisorError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InstancePhase {
    Starting,
    Running,
    Stopping,
    Exited { exit_code: Option<i32> },
}

/// The host's end of the secure channel: its control state, the writer to
/// its stdin, and the request awaiting an answer.
///
/// Shared, because two threads answer the host: the supervisor's, for the
/// dispatcher, and a broker's relay thread, for channel operations (D18S
/// P2.6d-2b). Encrypting a response and queueing it happen under one lock,
/// so frames reach the host in the order the secure channel numbered them.
/// The writer only queues (`try_send`), so the lock is never held across
/// blocking I/O.
struct HostLink {
    control: Option<OrchestratorControl>,
    writer: Option<RecordWriter>,
    pending: Option<DataPlaneRequest>,
    /// The supervisor's clock reading when the pending request arrived, set
    /// and cleared with `pending`. It bounds how long the request counts as
    /// liveness (issue 22506).
    pending_since_ns: Option<u64>,
    /// The pending request is being answered elsewhere: by the agent's
    /// broker's relay (P2.6d-2b), or by the host's dispatch worker
    /// (P2.6d-4). It is not offered to `pending_data_plane_request`, and
    /// `respond_data_plane` may not answer it (P2.6d-2b review round 1).
    delegated: bool,
    /// Why the dispatch worker could not answer, if it could not. The next
    /// refresh ends the host with it (P2.6d-4).
    fault: Option<ProcessSupervisorError>,
    /// The supervisor's clock, to stamp an answer as it goes out.
    clock: Arc<dyn MonotonicClock>,
    /// When the supervisor last answered the host. Without it, liveness
    /// would fall back from "now" to the request's arrival the moment the
    /// answer cleared `pending`, and a host just answered after a long
    /// request would read as stale until its next frame (issue 22136).
    last_answered_ns: Option<u64>,
}

type SharedLink = Arc<Mutex<HostLink>>;

fn lock(link: &SharedLink) -> Result<MutexGuard<'_, HostLink>, ProcessSupervisorError> {
    link.lock().map_err(|_| ProcessSupervisorError::Control)
}

/// Lock a link to close it. Poisoning does not matter here: the handles are
/// only dropped, never used again.
fn lock_for_teardown(link: &SharedLink) -> MutexGuard<'_, HostLink> {
    link.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Answer the host's pending request on its link.
fn respond_on(
    link: &SharedLink,
    response: DataPlaneResponse,
) -> Result<(), ProcessSupervisorError> {
    // The injected clock is never called with the link locked, so a clock
    // that panics cannot poison the link.
    let clock = Arc::clone(&lock(link)?.clock);
    let answered_ns = clock.now_ns();
    let mut link = lock(link)?;
    let frame = link
        .control
        .as_mut()
        .ok_or(ProcessSupervisorError::Control)?
        .respond(response)
        .map_err(|_| ProcessSupervisorError::Control)?;
    link.writer
        .as_ref()
        .ok_or(ProcessSupervisorError::ProcessIo)?
        .send(frame)?;
    // Cleared and stamped under one lock: a liveness read sees one or the
    // other, never neither.
    link.pending = None;
    link.pending_since_ns = None;
    link.delegated = false;
    link.last_answered_ns = Some(answered_ns);
    Ok(())
}

/// One host's dispatch worker (D18S P2.6d-4).
///
/// Completions and tool calls can take seconds or minutes. Served on the
/// supervisor's thread, one slow request held every other host's requests
/// and heartbeats behind it. The worker takes the host's admitted
/// non-channel requests one at a time (the control protocol allows only
/// one outstanding request per host, so the queue holds one) and answers
/// through the shared link, as a broker's relay does.
struct DispatchWorker {
    /// `None` once the host has ended: nothing more is handed over.
    requests: Option<mpsc::SyncSender<DataPlaneRequest>>,
    /// Kept so a restart can wait for a dispatch still running (review
    /// round 1, L3): one host never has two workers at once.
    thread: JoinHandle<()>,
}

impl DispatchWorker {
    fn start(
        dispatcher: Arc<dyn HostDataPlaneDispatcher>,
        registration: HostRegistration,
        link: SharedLink,
    ) -> Result<Self, ProcessSupervisorError> {
        let (requests, queue) = mpsc::sync_channel::<DataPlaneRequest>(1);
        let thread = thread::Builder::new()
            .name("host-dispatch".into())
            .spawn(move || {
                let fail = |error| {
                    // The supervisor's thread ends the host on its next
                    // refresh, as the synchronous path did.
                    if let Ok(mut link) = link.lock() {
                        link.fault.get_or_insert(error);
                    }
                };
                // Ends when the host's end drops the sender. A dispatch
                // already running finishes first, bounded by the
                // dispatcher's own timeouts, and then finds the link closed.
                for request in queue {
                    // A request queued just before its host ended is not
                    // run for a host that is gone (review round 1, L4).
                    if link.lock().map_or(true, |link| link.control.is_none()) {
                        break;
                    }
                    // A dispatcher that panics must not leave the host
                    // waiting forever for an answer (review round 1, M1).
                    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        dispatcher.dispatch(&registration, &request)
                    }));
                    let Ok(response) = response else {
                        fail(ProcessSupervisorError::Control);
                        break;
                    };
                    if let Err(error) = respond_on(&link, response) {
                        fail(error);
                        break;
                    }
                }
            })
            .map_err(|_| ProcessSupervisorError::ProcessIo)?;
        Ok(Self {
            requests: Some(requests),
            thread,
        })
    }

    /// Stop handing over requests. A dispatch already running finishes.
    fn close(&mut self) {
        self.requests = None;
    }

    /// A handle the host's pump hands requests through. The pump is ended
    /// (and its handle dropped) before [`Self::close`], so closing still
    /// ends the worker's queue.
    fn handle(&self) -> Option<mpsc::SyncSender<DataPlaneRequest>> {
        self.requests.clone()
    }

    /// Whether a dispatch may still be running.
    fn is_busy(&self) -> bool {
        !self.thread.is_finished()
    }
}

/// Where a broker's relay delivers: the host's link.
struct LinkSink(SharedLink);

impl ResponseSink for LinkSink {
    fn deliver(&mut self, response: DataPlaneResponse) -> Result<(), HostGone> {
        respond_on(&self.0, response).map_err(|_| HostGone)
    }
}

/// What a broker that never passed its `Ready` check is reported as. A
/// refusal the operator has to act on keeps its own name.
fn launch_failure(error: &LaunchError) -> ProcessSupervisorError {
    match error {
        LaunchError::Confinement(failure) => match failure.kind {
            ConfinementKind::Ledger => ProcessSupervisorError::BrokerLedger,
            ConfinementKind::Revoke => ProcessSupervisorError::BrokerStaleAccess,
            ConfinementKind::Other => ProcessSupervisorError::BrokerLaunch,
        },
        _ => ProcessSupervisorError::BrokerLaunch,
    }
}

/// One agent's broker, while its host lives (D18S P2.6d-2b). Its process
/// is the launcher's [`BrokerChild`], the same on every OS (P2.8b-2).
struct OwnedBroker {
    /// Where the relay thread puts the process once it has started it, and
    /// where it is killed and reaped from.
    process: BrokerSlot,
    /// Shared with the host's pump, which hands channel requests over
    /// (`try_send`, never blocking). Locked only briefly, except while the
    /// relay is stopped.
    relay: Arc<Mutex<BrokerRelay>>,
    identity: (PipelineId, Vec<u8>),
    /// The channels it may write, and so whose reservations it, or the thread
    /// still launching it, may abandon or commit.
    write_channels: Vec<[u8; 16]>,
    /// Latched once an end is seen: the relay's report is consumed when it
    /// is read, and the host must still be ended on a later refresh if
    /// ending it failed this time (P2.6d-2b review round 1).
    ended: Option<ProcessSupervisorError>,
    /// A teardown failure not yet reported: the next refresh takes it.
    unreported: Option<ProcessSupervisorError>,
}

impl OwnedBroker {
    /// Kill and reap the broker, then stop its relay. Killing first is what
    /// lets the relay's joins finish at once.
    ///
    /// A broker not started yet is cancelled instead, and its relay thread is
    /// not waited for: it may be in a slow disk read, and this runs under the
    /// daemon's control-plane lock (issue 22659). Until the thread finishes,
    /// [`Self::is_live`] keeps the agent from getting another broker.
    fn end(&mut self) {
        // An error means a broker was started (and is now ended), so its
        // relay is stopped like any other.
        let started = match self.process.end() {
            Ok(started) => started,
            Err(_) => {
                self.unreported = Some(ProcessSupervisorError::BrokerRevoke);
                true
            }
        };
        // A relay poisoned by a pump panic must still be stopped: teardown
        // only stops it, so recovering the lock cannot act on half-done work.
        let mut relay = self.relay.lock().unwrap_or_else(PoisonError::into_inner);
        if started {
            let _ = relay.stop();
        } else {
            relay.close();
        }
    }

    /// Whether anything of it may still act: the process, or a relay thread
    /// that has not finished (it commits on the broker's behalf).
    fn is_live(&self) -> bool {
        // Read through a poisoned lock too, or a relay poisoned by a pump panic
        // would read as live forever and block every relaunch with BrokerBusy.
        self.process.is_occupied()
            || !self
                .relay
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_finished()
    }

    /// Why it has ended on its own, if it has: its relay reported an end,
    /// or its process exited. The exit is seen without reaping, so the
    /// session kill that follows still reaches the right group.
    ///
    /// An end before the broker passed its `Ready` check is a launch
    /// failure (`BrokerLaunch`); after it, a broker fault (`Broker`).
    fn end_reason(&mut self) -> Option<ProcessSupervisorError> {
        if self.ended.is_none() {
            let exited = self.process.has_exited();
            // A poisoned relay can relay nothing: that is an end too.
            let (reported, verdict) = self.relay.lock().map_or((true, None), |relay| {
                // The verdict is read after the end, so a broker that passed
                // and then ended is not taken for one that never passed.
                let reported = relay.ended().is_some();
                (reported, relay.readiness())
            });
            if exited || reported || matches!(verdict, Some(Err(_))) {
                self.ended = Some(match verdict {
                    Some(Ok(())) => ProcessSupervisorError::Broker,
                    Some(Err(error)) => launch_failure(&error),
                    None => ProcessSupervisorError::BrokerLaunch,
                });
            }
        }
        self.ended
    }

    /// Whether its `Ready` has been checked and accepted.
    fn is_ready(&self) -> bool {
        self.relay
            .lock()
            .is_ok_and(|relay| relay.readiness() == Some(Ok(())))
    }
}

/// What a host's pump has learned, for `refresh` and the observation.
#[derive(Default)]
struct PumpState {
    /// The host sent an authenticated Ready or Heartbeat.
    ready: bool,
    last_heartbeat_ns: Option<u64>,
    /// The last authenticated frame of any kind: a request is proof of life.
    last_activity_ns: Option<u64>,
    /// Why the pump stopped, for `refresh` to end the host with.
    failure: Option<ProcessSupervisorError>,
}

#[derive(Default)]
struct PumpShared {
    state: Mutex<PumpState>,
    /// How many requests the budget refused (D18S S-K5).
    rate_limited: AtomicU64,
    /// How many frames waited for the frame budget (issue 22506).
    paced: AtomicU64,
    /// Set once the host is gone: what is left in its queue is finite, and
    /// whoever is ending the host is waiting for it to be read, so the pump
    /// stops pacing.
    draining: AtomicBool,
}

/// One host's request pump (D18R, host-request pump; issue 22136).
///
/// Before it, the host's requests were read only inside `refresh`, which
/// only the reconcile tick calls: each round trip waited for a tick, and a
/// host blocked on its reply could not heartbeat, so a busy host looked
/// stale. The pump is the only reader of the host's record queue. It
/// authenticates each frame, applies the request budget and hands the
/// request to the broker relay or the dispatch worker, none of which it
/// waits on, and it never touches the daemon's control-plane lock.
///
/// It ends when the queue closes, on a fault (recorded for `refresh`), or
/// when its instance finishes. The instance joins it, so no pump outlives a
/// restart.
struct HostPump {
    shared: Arc<PumpShared>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Counts a pump thread while it runs, however it ends.
struct PumpCount(Arc<AtomicUsize>);

impl Drop for PumpCount {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What a new host's secure bootstrap needs, carried to its pump.
///
/// `start` used to do this itself and waited for the host's hello, holding the
/// daemon's control-plane lock for up to the bootstrap timeout (issue 22138).
/// The pump is already the only reader of the host's records and never
/// touches that lock, so the wait lives there.
struct Handshake {
    identity: Arc<IdentityKeyPair>,
    host: HostId,
    session: SessionId,
    package_hash: [u8; 32],
    package_trust: PackageTrust,
    launch_bindings: LaunchBindings,
    /// A hello not read by now is refused. The same instant ends a host that
    /// has not said it is ready (see [`OwnedInstance::ready_deadline`]).
    deadline: Instant,
}

/// Everything a pump needs, moved into its thread.
struct PumpTask {
    /// Taken by [`PumpTask::run`] before it serves anything.
    handshake: Option<Handshake>,
    records: Receiver<ReaderEvent>,
    link: SharedLink,
    requests: TokenBucket,
    /// Charged for every frame, before it is decrypted (issue 22506).
    frames: TokenBucket,
    clock: Arc<dyn MonotonicClock>,
    pacer: Arc<dyn Pacer>,
    worker: Option<mpsc::SyncSender<DataPlaneRequest>>,
    relay: Option<Arc<Mutex<BrokerRelay>>>,
    shared: Arc<PumpShared>,
    stop: Arc<AtomicBool>,
}

/// Record why a pump stopped; the first reason wins. A poisoned state is
/// written all the same, or the reason for the poisoning would be lost.
fn record_pump_failure(shared: &PumpShared, error: ProcessSupervisorError) {
    shared
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .failure
        .get_or_insert(error);
}

impl PumpTask {
    fn run(mut self) {
        if let Some(handshake) = self.handshake.take() {
            // The host is offered nothing until its broker has passed its
            // check: the host's process exists, and waits.
            let started = self
                .await_broker(handshake.deadline)
                .and_then(|ready| match ready {
                    true => self.bootstrap(handshake),
                    false => Ok(false),
                });
            match started {
                Ok(true) => {}
                // Told to stop: the host is being ended for another reason.
                Ok(false) => return,
                Err(error) => {
                    record_pump_failure(&self.shared, error);
                    return;
                }
            }
        }
        while !self.stop.load(Ordering::SeqCst) {
            let result = match self.records.recv_timeout(PUMP_POLL) {
                Ok(ReaderEvent::Record {
                    bytes,
                    received_at_ns,
                }) => {
                    // Before `handle`, so before the frame is decrypted.
                    if !self.admit() {
                        return;
                    }
                    self.handle(&bytes, received_at_ns)
                }
                Ok(ReaderEvent::Failure(error)) => Err(error),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if let Err(error) = result {
                record_pump_failure(&self.shared, error);
                return;
            }
        }
    }

    /// Charge one frame to the host's frame budget, waiting for a token if
    /// there is none (issue 22506). Returns `false` if the pump was stopped
    /// while waiting.
    ///
    /// Every frame is charged, whatever it turns out to be, because its kind is
    /// only known once it has been decrypted, and decrypting is the cost being
    /// bounded. One record is held while waiting; the pump reads no other, so
    /// the queue fills, the reader blocks, and the host's write blocks on a
    /// full pipe.
    ///
    /// This cannot deadlock against what the supervisor writes to the host:
    /// that is only queued, never written on this thread ([`RecordWriter`]).
    /// Nor does it hold up any deadline, which `refresh` enforces by killing
    /// the host, not through the pump.
    ///
    /// The handshake's one record, the hello, is not charged: a host sends it
    /// once, and any record before the offer ends the host.
    fn admit(&mut self) -> bool {
        let mut waited = false;
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return false;
            }
            if self.shared.draining.load(Ordering::SeqCst) {
                return true;
            }
            if self.frames.take(self.clock.now_ns()) {
                return true;
            }
            if !waited {
                waited = true;
                self.shared.paced.fetch_add(1, Ordering::SeqCst);
            }
            // In slices no longer than the stop flag's poll, so a stop is
            // seen as soon as an idle pump would see it.
            let wait = self
                .frames
                .ns_until_token()
                .map_or(PUMP_POLL, Duration::from_nanos);
            self.pacer.pause(wait.min(PUMP_POLL));
        }
    }

    /// Wait for the host's broker, if it has one, to pass its `Ready` check.
    /// Its relay thread does the checking (issue 22645); this only watches
    /// for the verdict, the stop flag, the deadline and the host's own end.
    ///
    /// Returns `false` if the pump was stopped first.
    fn await_broker(&self, deadline: Instant) -> Result<bool, ProcessSupervisorError> {
        let Some(relay) = self.relay.as_ref() else {
            return Ok(true);
        };
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Ok(false);
            }
            let (finished, verdict) = {
                let relay = relay
                    .lock()
                    .map_err(|_| ProcessSupervisorError::BrokerLaunch)?;
                // In this order: a thread seen finished has already written
                // any verdict it was going to write.
                (relay.is_finished(), relay.readiness())
            };
            match verdict {
                Some(Ok(())) => return Ok(true),
                Some(Err(_)) => return Err(ProcessSupervisorError::BrokerLaunch),
                None if finished || Instant::now() >= deadline => {
                    return Err(ProcessSupervisorError::BrokerLaunch)
                }
                None => {}
            }
            // Waiting on the host's queue paces the loop and sees a host
            // that dies meanwhile. A record now would be a host speaking
            // before it was offered a channel.
            match self.records.recv_timeout(PUMP_POLL) {
                Ok(ReaderEvent::Record { .. }) => return Err(ProcessSupervisorError::Bootstrap),
                Ok(ReaderEvent::Failure(error)) => return Err(error),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(ProcessSupervisorError::ProcessIo)
                }
            }
        }
    }

    /// Offer the secure channel, wait for the host's hello, authenticate it,
    /// and hand the host its package trust and launch bindings.
    ///
    /// Returns `false` if the pump was stopped first.
    fn bootstrap(&self, handshake: Handshake) -> Result<bool, ProcessSupervisorError> {
        let bootstrap = OrchestratorBootstrap::new(
            handshake.identity.as_ref(),
            handshake.host,
            handshake.session,
        )
        .map_err(|_| ProcessSupervisorError::Bootstrap)?;
        let offer = bootstrap
            .offer()
            .map_err(|_| ProcessSupervisorError::Bootstrap)?;
        lock(&self.link)?
            .writer
            .as_ref()
            .ok_or(ProcessSupervisorError::ProcessIo)?
            .send(offer.as_bytes().to_vec())?;
        let hello = loop {
            if self.stop.load(Ordering::SeqCst) {
                return Ok(false);
            }
            if Instant::now() >= handshake.deadline {
                return Err(ProcessSupervisorError::BootstrapTimeout);
            }
            match self.records.recv_timeout(PUMP_POLL) {
                Ok(ReaderEvent::Record { bytes, .. }) => {
                    break ClientHello::from_bytes(&bytes)
                        .map_err(|_| ProcessSupervisorError::Bootstrap)?
                }
                Ok(ReaderEvent::Failure(error)) => return Err(error),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(ProcessSupervisorError::ProcessIo)
                }
            }
        };
        let channel = bootstrap
            .accept(&hello)
            .map_err(|_| ProcessSupervisorError::Bootstrap)?;
        let mut control = OrchestratorControl::new(channel, handshake.package_hash)
            .map_err(|_| ProcessSupervisorError::Control)?;
        let trust = control
            .provide_package_trust(handshake.package_trust)
            .map_err(|_| ProcessSupervisorError::Control)?;
        let bindings = control
            .provide_launch_bindings(handshake.launch_bindings)
            .map_err(|_| ProcessSupervisorError::Control)?;
        // Queued and published under one lock, so a concurrent `stop` cannot
        // number its Terminate ahead of these two frames.
        let mut link = lock(&self.link)?;
        let writer = link
            .writer
            .as_ref()
            .ok_or(ProcessSupervisorError::ProcessIo)?;
        writer.send(trust)?;
        writer.send(bindings)?;
        link.control = Some(control);
        Ok(true)
    }

    fn note(&self, update: impl FnOnce(&mut PumpState)) -> Result<(), ProcessSupervisorError> {
        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| ProcessSupervisorError::Control)?;
        update(&mut state);
        Ok(())
    }

    fn handle(&mut self, bytes: &[u8], received_at_ns: u64) -> Result<(), ProcessSupervisorError> {
        let event = lock(&self.link).and_then(|mut link| {
            link.control
                .as_mut()
                .ok_or(ProcessSupervisorError::Control)?
                .receive_child(bytes, received_at_ns)
                .map_err(|_| ProcessSupervisorError::Control)
        })?;
        match event {
            ChildEvent::Ready { received_at_ns, .. } | ChildEvent::Heartbeat { received_at_ns } => {
                self.note(|state| {
                    state.ready = true;
                    state.last_heartbeat_ns = Some(received_at_ns);
                    state.last_activity_ns = Some(received_at_ns);
                })
            }
            ChildEvent::Request(request) => {
                self.note(|state| state.last_activity_ns = Some(received_at_ns))?;
                // Over budget: answered at once, never queued or dispatched.
                // Hosts treat Unavailable as "idle, retry later", so a
                // polite host never notices.
                if !self.requests.take(received_at_ns) {
                    self.shared.rate_limited.fetch_add(1, Ordering::SeqCst);
                    return respond_on(
                        &self.link,
                        DataPlaneResponse::Failed {
                            id: request.id(),
                            failure: DataPlaneFailure::Unavailable,
                        },
                    );
                }
                // A channel operation goes to the agent's broker, never
                // waited on here: its relay answers the host itself (D18S
                // P2.6d-2b). Everything else goes to the dispatch worker,
                // also never waited on here (D18S P2.6d-4).
                let relayed = self.relay.is_some() && InFlight::for_request(&request).is_some();
                let delegated = relayed || self.worker.is_some();
                {
                    let mut link = lock(&self.link)?;
                    link.pending = Some(request.clone());
                    link.pending_since_ns = Some(received_at_ns);
                    link.delegated = delegated;
                }
                if let Some(relay) = self.relay.as_ref().filter(|_| relayed) {
                    return relay
                        .lock()
                        .map_err(|_| ProcessSupervisorError::Broker)?
                        .relay(request)
                        .map_err(|_| ProcessSupervisorError::Broker);
                }
                if let Some(worker) = self.worker.as_ref() {
                    worker
                        .try_send(request)
                        .map_err(|_| ProcessSupervisorError::ProcessIo)?;
                }
                Ok(())
            }
        }
    }
}

impl HostPump {
    fn start(task: PumpTask, running: &Arc<AtomicUsize>) -> Result<Self, ProcessSupervisorError> {
        let shared = Arc::clone(&task.shared);
        let stop = Arc::clone(&task.stop);
        running.fetch_add(1, Ordering::SeqCst);
        let count = PumpCount(Arc::clone(running));
        let thread = thread::Builder::new()
            .name("host-pump".into())
            .spawn(move || {
                let _count = count;
                let shared = Arc::clone(&task.shared);
                // A pump that panics serves nothing more. Unrecorded, its
                // host would be reported alive while it waited for good, so
                // the panic is a failure like any other (as in the dispatch
                // worker).
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task.run())).is_err() {
                    record_pump_failure(&shared, ProcessSupervisorError::Control);
                }
            })
            .map_err(|_| ProcessSupervisorError::ProcessIo)?;
        Ok(Self {
            shared,
            stop,
            thread: Some(thread),
        })
    }

    /// Stop pacing: the host is gone, so what it wrote is finite, and ending
    /// it waits for the pump to read it.
    fn release(&self) {
        self.shared.draining.store(true, Ordering::SeqCst);
    }

    /// Give the pump a bounded time to work through what is queued and end
    /// on the closed queue, then stop it if it has not.
    fn finish_draining(&mut self) {
        self.join(false);
    }

    /// Stop the pump, and join it (bounded).
    fn stop(&mut self) {
        self.join(true);
    }

    fn join(&mut self, stop_now: bool) {
        if stop_now {
            self.stop.store(true, Ordering::SeqCst);
        }
        if let Some(thread) = self.thread.take() {
            let deadline = Instant::now() + READER_JOIN_DEADLINE;
            while !thread.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            // Past the deadline the thread is told to stop and left to
            // notice within one poll interval: it never blocks.
            self.stop.store(true, Ordering::SeqCst);
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }
}

impl Drop for HostPump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

struct OwnedInstance {
    package_hash: [u8; 32],
    child: Option<Child>,
    reader: Option<JoinHandle<()>>,
    /// The reader's queue, until the pump takes it over (see [`HostPump`]).
    records: Option<Receiver<ReaderEvent>>,
    /// Serves this host's requests as they arrive, whatever the reconcile
    /// cadence (D18R, host-request pump).
    pump: Option<HostPump>,
    clock: Arc<dyn MonotonicClock>,
    link: SharedLink,
    broker: Option<OwnedBroker>,
    /// Serves the host's non-channel requests, when a dispatcher is set.
    worker: Option<DispatchWorker>,
    phase: InstancePhase,
    process_id: u32,
    started_at_ns: u64,
    last_heartbeat_ns: Option<u64>,
    channel_id: ChannelId,
    /// This host's request budget (D18S S-K5, P2.6b), until the pump owns it.
    requests: Option<TokenBucket>,
    /// How fast the pump reads this host.
    frame_budget: FrameBudget,
    pacer: Arc<dyn Pacer>,
    /// How long a pending request counts as liveness.
    max_in_flight: Duration,
    /// The secure bootstrap still to do, until the pump owns it.
    handshake: Option<Handshake>,
    /// When a host still `Stopping` is killed. Set by `stop`, and so also the
    /// record that a stop was asked for.
    stop_deadline: Option<Instant>,
    /// The host ended while its launch was still under way: it never said it
    /// was ready, and nobody had asked it to stop.
    ended_before_ready: bool,
    /// When a host still `Starting` is ended: it has had the bootstrap
    /// timeout to say it is ready (review round 9).
    ready_deadline: Instant,
}

impl OwnedInstance {
    fn is_active(&self) -> bool {
        !matches!(self.phase, InstancePhase::Exited { .. })
    }

    /// Reap the host if it has exited, killing its session first.
    ///
    /// Whatever the host left behind dies with it (review round 8): a
    /// descendant holding its stdout would keep the reader from end-of-file,
    /// and one holding its stdin would keep the writer blocked. The exit is
    /// seen with `has_exited`, which does not reap, so the session kill runs
    /// while the pid, and so the group id, is still the host's (round 9).
    fn try_reap(&mut self) -> Result<Option<ExitStatus>, ProcessSupervisorError> {
        let Some(child) = self.child.as_mut() else {
            return Ok(None);
        };
        // On Unix, reap only an exit `has_exited` saw, so no reap can slip
        // in between the check and the kill (review round 10). An error
        // means the child was already reaped (ECHILD), and `try_wait`
        // returns its cached status. On Windows `has_exited` is always
        // false, and `try_wait` decides alone.
        #[cfg(unix)]
        match chief_of_staff_spawn_isolation::has_exited(child) {
            Ok(false) => return Ok(None),
            Ok(true) => {
                let _ = chief_of_staff_spawn_isolation::kill_session(child);
            }
            Err(_) => {}
        }
        child
            .try_wait()
            .map_err(|_| ProcessSupervisorError::ProcessIo)
    }

    /// Settle a reaped host: close its pipes and threads, and end what it
    /// owned.
    ///
    /// A host that ended while still `Starting`, before the secure bootstrap
    /// finished, never ran as this host. It is recorded with no exit code,
    /// which restart policy reads as a failed launch: a clean `exit(0)` there
    /// must not pass for a deliberate exit and keep an `on-failure` host down.
    fn finish_exit(&mut self, status: ExitStatus) {
        self.child.take();
        lock_for_teardown(&self.link).writer.take();
        // A paced pump would leave the reader blocked on a full queue, and
        // this thread waiting for the reader.
        if let Some(pump) = self.pump.as_ref() {
            pump.release();
        }
        if let Some(reader) = self.reader.take() {
            join_bounded(reader);
        }
        // The pump is stopped before the link is cleared: still running, it
        // could set `pending` again for a host that is gone. It is stopped
        // after the reader's join, which needs the pump to keep draining.
        if let Some(pump) = self.pump.as_mut() {
            pump.stop();
        }
        let bootstrapped = {
            let mut link = lock_for_teardown(&self.link);
            link.pending = None;
            link.pending_since_ns = None;
            link.delegated = false;
            link.control.take().is_some()
        };
        // The host's end ends its broker, and closes its dispatch worker's
        // queue. A dispatch already running is left to finish: it then
        // finds the link closed.
        if let Some(broker) = self.broker.as_mut() {
            broker.end();
        }
        if let Some(worker) = self.worker.as_mut() {
            worker.close();
        }
        // The pump, now stopped, may have seen Ready since the last refresh.
        let said_ready = self.pump.as_ref().is_some_and(|pump| {
            pump.shared
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .ready
        });
        // A stop before the handshake ends the host while it is still
        // `Starting`; that was asked for, so it is not a failed launch.
        self.ended_before_ready =
            self.phase == InstancePhase::Starting && !said_ready && self.stop_deadline.is_none();
        let failed_launch = self.phase == InstancePhase::Starting && !bootstrapped;
        self.phase = InstancePhase::Exited {
            exit_code: status.code().filter(|_| !failed_launch),
        };
    }

    fn hard_kill_and_reap(&mut self) -> Result<(), ProcessSupervisorError> {
        lock_for_teardown(&self.link).writer.take();
        let status = match self.try_reap()? {
            Some(status) => status,
            None => {
                let Some(child) = self.child.as_mut() else {
                    return Ok(());
                };
                // The whole session, then the child itself (a no-op if the
                // group kill already reached it), both before the reap.
                let _ = chief_of_staff_spawn_isolation::kill_session(child);
                child
                    .kill()
                    .map_err(|_| ProcessSupervisorError::ProcessIo)?;
                child
                    .wait()
                    .map_err(|_| ProcessSupervisorError::ProcessIo)?
            }
        };
        self.finish_exit(status);
        Ok(())
    }

    /// Look at the host and its broker, and report what has gone wrong.
    ///
    /// A teardown that left an access entry behind is reported after
    /// whatever else there is to say: at once if nothing is, and otherwise
    /// by the next call, even once the host has exited.
    fn refresh(&mut self) -> Result<(), ProcessSupervisorError> {
        self.refresh_phase()?;
        match self.broker.as_mut().and_then(|b| b.unreported.take()) {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }

    fn refresh_phase(&mut self) -> Result<(), ProcessSupervisorError> {
        match self.phase {
            InstancePhase::Exited { .. } => return Ok(()),
            // Nothing the host does now changes what happens to it, so no
            // fault is looked for: a host closing its pipes on the way out
            // is not a failure.
            InstancePhase::Stopping => return self.advance_stop(),
            InstancePhase::Starting | InstancePhase::Running => {}
        }
        // The host's pump serves its requests on a thread of its own, so a
        // host writing faster than the supervisor decrypts no longer holds
        // up this thread (review round 7), or any other host.
        self.end_on_fault()?;
        self.absorb_pump()?;
        self.end_on_fault()?;

        // The broker's end, or misbehaviour, ends its host.
        // The broker is ended here, whatever happens to the host: if
        // ending the host fails, the latched end tries again next refresh.
        if let Some(reason) = self.broker.as_mut().and_then(OwnedBroker::end_reason) {
            if let Some(broker) = self.broker.as_mut() {
                broker.end();
            }
            let _ = self.hard_kill_and_reap();
            return Err(reason);
        }

        if let Some(status) = self.try_reap()? {
            // `try_reap` has already killed the host's session, so the
            // reader sees end-of-file.
            //
            // The child can exit between the drain above and this
            // `try_wait`, while the reader thread is still on its way to
            // delivering the child's last records or the end-of-stream
            // failure.  Once the phase is `Exited`, `refresh` never looks
            // at the channel again, so settling now would silently turn
            // "exited before ready" into a clean exit:
            //
            //   supervisor                 reader thread
            //   ----------                 -------------
            //   drain: channel empty
            //                              read_record -> EOF
            //   try_wait: exited
            //   finish_exit -> Exited      send(Failure)   <- never read
            //
            // Joining the reader first means every event it will ever
            // send is already queued. The pump then works through them and
            // ends on its own, as the queue closes; waiting for it is what
            // the second absorb is for. A failure found here reaps through
            // `hard_kill_and_reap`, which sees the exit status and
            // finishes the exit itself.
            if let Some(pump) = self.pump.as_ref() {
                pump.release();
            }
            if let Some(reader) = self.reader.take() {
                join_bounded(reader);
            }
            if let Some(pump) = self.pump.as_mut() {
                pump.finish_draining();
            }
            self.absorb_pump()?;
            self.finish_exit(status);
            return Ok(());
        }
        // A host that never becomes ready is ended (review round 9). It has
        // had the bootstrap timeout to send Ready since its spawn.
        if self.phase == InstancePhase::Starting && Instant::now() >= self.ready_deadline {
            // A host still waiting on its broker was offered nothing: the
            // broker is what failed.
            let broker_pending = self.broker.as_ref().is_some_and(|b| !b.is_ready());
            let _ = self.hard_kill_and_reap();
            return Err(if broker_pending {
                ProcessSupervisorError::BrokerLaunch
            } else {
                ProcessSupervisorError::BootstrapTimeout
            });
        }
        Ok(())
    }

    /// Reap a `Stopping` host that has exited, or kill one that has had its
    /// graceful-stop time.
    fn advance_stop(&mut self) -> Result<(), ProcessSupervisorError> {
        if let Some(status) = self.try_reap()? {
            self.finish_exit(status);
            return Ok(());
        }
        match self.stop_deadline {
            Some(deadline) if Instant::now() < deadline => Ok(()),
            // Past the deadline, or a kill that failed when `stop` could not
            // even ask: kill now.
            _ => self.hard_kill_and_reap(),
        }
    }

    /// Ask the host to stop, without waiting for it.
    fn begin_stop(&mut self, graceful: Duration) -> Result<(), ProcessSupervisorError> {
        // Before the handshake there is no channel to ask through, and the
        // host has done nothing to wind down.
        if lock(&self.link)?.control.is_none() {
            self.stop_deadline = Some(Instant::now());
            return self.hard_kill_and_reap();
        }
        self.phase = InstancePhase::Stopping;
        self.stop_deadline = Some(Instant::now() + graceful);
        let write_result = lock(&self.link).and_then(|mut link| {
            let frame = link
                .control
                .as_mut()
                .ok_or(ProcessSupervisorError::Control)?
                .terminate()
                .map_err(|_| ProcessSupervisorError::Control)?;
            link.writer
                .as_ref()
                .ok_or(ProcessSupervisorError::ProcessIo)?
                .send(frame)
        });
        if let Err(error) = write_result {
            self.stop_deadline = None;
            let _ = self.hard_kill_and_reap();
            return Err(error);
        }
        Ok(())
    }

    /// Start the pump that serves this host's requests. Called once, after
    /// the broker and dispatch worker are in place.
    fn start_pump(&mut self, running: &Arc<AtomicUsize>) -> Result<(), ProcessSupervisorError> {
        let (Some(records), Some(requests)) = (self.records.take(), self.requests.take()) else {
            return Err(ProcessSupervisorError::Control);
        };
        let shared = Arc::new(PumpShared::default());
        let task = PumpTask {
            handshake: self.handshake.take(),
            records,
            link: Arc::clone(&self.link),
            requests,
            frames: TokenBucket::new(self.frame_budget.into()),
            clock: Arc::clone(&self.clock),
            pacer: Arc::clone(&self.pacer),
            worker: self.worker.as_ref().and_then(DispatchWorker::handle),
            relay: self.broker.as_ref().map(|broker| Arc::clone(&broker.relay)),
            shared,
            stop: Arc::new(AtomicBool::new(false)),
        };
        self.pump = Some(HostPump::start(task, running)?);
        Ok(())
    }

    /// Take what the host's pump has learned since the last refresh: the
    /// host became ready, and its latest heartbeat. A fault the pump found
    /// (framing, control, broker, dispatch) fails closed here: hard kill +
    /// reap.
    ///
    /// The pump serves the requests itself, so this only reports state and
    /// ends the host; it no longer reads the record queue.
    fn absorb_pump(&mut self) -> Result<(), ProcessSupervisorError> {
        let Some(pump) = self.pump.as_ref() else {
            return Ok(());
        };
        // The failure stays latched, so if ending the host fails now the
        // next refresh tries again. A poisoned state is itself a failure:
        // returning early would leave the host running.
        let (ready, heartbeat, failure) = match pump.shared.state.lock() {
            Ok(state) => (state.ready, state.last_heartbeat_ns, state.failure),
            Err(poisoned) => {
                let state = poisoned.into_inner();
                let failure = state.failure.or(Some(ProcessSupervisorError::Control));
                (state.ready, state.last_heartbeat_ns, failure)
            }
        };
        if ready && self.phase == InstancePhase::Starting {
            self.phase = InstancePhase::Running;
        }
        if heartbeat.is_some() {
            self.last_heartbeat_ns = heartbeat;
        }
        match failure {
            Some(error) => {
                let _ = self.hard_kill_and_reap();
                Err(error)
            }
            None => Ok(()),
        }
    }

    /// When the host was last known to be alive: its last heartbeat or
    /// authenticated frame, the supervisor's last answer to it, and *now*
    /// while a request of its is unanswered. A host waiting for its reply is
    /// blocked on the supervisor, not hung, and cannot heartbeat (D18R,
    /// host-request pump).
    ///
    /// That last reading has an end (issue 22506). A dispatch that never
    /// returns would otherwise keep its host "alive" for good:
    ///
    /// ```text
    ///   since                        since + max_in_flight
    ///     ├──── reported: now ───────────┼──── reported: stays here ────▶ now
    ///                                    and ages like any silent host's,
    ///                                    until the reconciler sees it stale
    /// ```
    fn liveness_ns(&self) -> Option<u64> {
        let (heartbeat, activity) = self.pump.as_ref().map_or((None, None), |pump| {
            pump.shared.state.lock().map_or((None, None), |state| {
                (state.last_heartbeat_ns, state.last_activity_ns)
            })
        });
        let (since, answered) = self.link.lock().map_or((None, None), |link| {
            (link.pending_since_ns, link.last_answered_ns)
        });
        let bound = u64::try_from(self.max_in_flight.as_nanos()).unwrap_or(u64::MAX);
        let busy = since.map(|since| self.clock.now_ns().min(since.saturating_add(bound)));
        [self.last_heartbeat_ns, heartbeat, activity, answered, busy]
            .into_iter()
            .flatten()
            .max()
    }

    /// A response the dispatch worker could not deliver ends the host, as
    /// it did when dispatch ran here (D18S P2.6d-4). The fault stays latched
    /// on the link, so if ending the host fails now, the next refresh tries
    /// again (review round 1, L2); once the host has exited, refresh no
    /// longer looks.
    fn end_on_fault(&mut self) -> Result<(), ProcessSupervisorError> {
        // A poisoned link can answer nothing, so it ends the host too:
        // returning early would leave the host running.
        let fault = match self.link.lock() {
            Ok(link) => link.fault,
            Err(_) => Some(ProcessSupervisorError::Control),
        };
        match fault {
            Some(fault) => {
                let _ = self.hard_kill_and_reap();
                Err(fault)
            }
            None => Ok(()),
        }
    }

    fn send_data_plane_response(
        &mut self,
        response: DataPlaneResponse,
    ) -> Result<(), ProcessSupervisorError> {
        respond_on(&self.link, response)
    }

    fn observation(&self) -> Result<SupervisorObservation, ProcessSupervisorError> {
        let result = match self.phase {
            InstancePhase::Starting => SupervisorObservation::starting(
                self.package_hash,
                self.process_id,
                self.started_at_ns,
                None,
                None,
            ),
            InstancePhase::Running => SupervisorObservation::running(
                self.package_hash,
                self.process_id,
                self.started_at_ns,
                self.liveness_ns().ok_or(ProcessSupervisorError::Control)?,
                self.channel_id,
            ),
            InstancePhase::Stopping => SupervisorObservation::stopping(
                self.package_hash,
                self.process_id,
                self.started_at_ns,
                self.liveness_ns(),
                Some(self.channel_id),
            ),
            InstancePhase::Exited { exit_code } => SupervisorObservation::exited(
                self.package_hash,
                exit_code,
                Some(self.started_at_ns),
                self.last_heartbeat_ns,
            ),
        };
        result.map_err(|_| ProcessSupervisorError::Control)
    }
}

/// Concrete verified process authority for the D18 service reconciler.
pub struct ProcessHostSupervisor {
    config: ProcessSupervisorConfig,
    keyring: Arc<PackageKeyring>,
    launch_bindings: Arc<dyn HostLaunchBindingProvider>,
    identity: Arc<IdentityKeyPair>,
    clock: Arc<dyn MonotonicClock>,
    sessions: Box<dyn SessionIdSource>,
    data_plane_dispatcher: Option<Arc<dyn HostDataPlaneDispatcher>>,
    channel_brokers: Option<ChannelBrokers>,
    refuse_unbrokered_channels: bool,
    request_budget: RequestBudget,
    frame_budget: FrameBudget,
    pacer: Arc<dyn Pacer>,
    max_in_flight: Duration,
    pumps_running: Arc<AtomicUsize>,
    instances: BTreeMap<String, OwnedInstance>,
    /// Hosts whose package is being, or waiting to be, verified (issue 22681).
    launches: BTreeMap<String, PendingLaunch>,
    next_ticket: u64,
    max_verifications: NonZeroUsize,
    /// Ended brokers whose relay thread had not finished when their host was
    /// relaunched. Kept so the one-live-broker check still sees them.
    retired_brokers: Vec<OwnedBroker>,
    launch_gate: Option<Arc<dyn LaunchGate>>,
}

impl ProcessHostSupervisor {
    /// Construct a supervisor around injected package trust, identity, time,
    /// waiting and sessions.
    pub fn new(
        config: ProcessSupervisorConfig,
        keyring: Arc<PackageKeyring>,
        launch_bindings: Arc<dyn HostLaunchBindingProvider>,
        identity: Arc<IdentityKeyPair>,
        clock: Arc<dyn MonotonicClock>,
        pacer: Arc<dyn Pacer>,
        sessions: Box<dyn SessionIdSource>,
    ) -> Self {
        Self {
            config,
            keyring,
            launch_bindings,
            identity,
            clock,
            sessions,
            data_plane_dispatcher: None,
            channel_brokers: None,
            refuse_unbrokered_channels: false,
            request_budget: RequestBudget::DEFAULT,
            frame_budget: FrameBudget::DEFAULT,
            pacer,
            max_in_flight: DEFAULT_MAX_IN_FLIGHT,
            pumps_running: Arc::new(AtomicUsize::new(0)),
            instances: BTreeMap::new(),
            launches: BTreeMap::new(),
            retired_brokers: Vec::new(),
            next_ticket: 0,
            max_verifications: DEFAULT_MAX_CONCURRENT_VERIFICATIONS,
            launch_gate: None,
        }
    }

    /// Ask `gate` at its two points of each launch. The default asks nobody.
    pub fn with_launch_gate(mut self, gate: Arc<dyn LaunchGate>) -> Self {
        self.launch_gate = Some(gate);
        self
    }

    /// Set how many packages may be verified at once; the default is
    /// [`DEFAULT_MAX_CONCURRENT_VERIFICATIONS`]. Hosts beyond it wait, still
    /// preparing, oldest first.
    pub fn with_max_concurrent_verifications(mut self, limit: NonZeroUsize) -> Self {
        self.max_verifications = limit;
        self
    }

    /// How many preparation threads are reading a package now: for the audit
    /// record and for tests.
    pub fn running_verifications(&self) -> usize {
        self.launches
            .values()
            .filter(|pending| pending.is_verifying())
            .count()
    }

    /// How many hosts have a preparation entry, wanted or not yet removed:
    /// for the audit record and for tests.
    pub fn pending_launches(&self) -> usize {
        self.launches.len()
    }

    /// Set the per-host request budget (D18S S-K5). Applies to hosts
    /// started afterwards; the default is [`RequestBudget::DEFAULT`].
    /// A zero `burst` refuses every request, and a zero `per_second` refuses
    /// every request after the first burst: both are fail-closed
    /// misconfigurations, not unlimited.
    pub fn with_request_budget(mut self, budget: RequestBudget) -> Self {
        self.request_budget = budget;
        self
    }

    /// Set how fast each host's frames are read, heartbeats and refused
    /// requests included (issue 22506). Applies to hosts started afterwards;
    /// the default is [`FrameBudget::DEFAULT`]. A zero `burst` reads nothing,
    /// and a zero `per_second` nothing after the first burst: fail-closed
    /// misconfigurations, after which the host reads as stale.
    pub fn with_frame_budget(mut self, budget: FrameBudget) -> Self {
        self.frame_budget = budget;
        self
    }

    /// Set how long an unanswered request counts as proof that its host is
    /// alive. Applies to hosts started afterwards; the default is
    /// [`DEFAULT_MAX_IN_FLIGHT`].
    pub fn with_max_in_flight(mut self, max_in_flight: Duration) -> Self {
        self.max_in_flight = max_in_flight;
        self
    }

    /// How many of a host's frames waited for its frame budget, for the audit
    /// record.
    pub fn paced_frames(&self, host_name: &HostName) -> Result<u64, ProcessSupervisorError> {
        self.instances
            .get(host_name.as_str())
            .map(|instance| {
                instance
                    .pump
                    .as_ref()
                    .map_or(0, |pump| pump.shared.paced.load(Ordering::SeqCst))
            })
            .ok_or(ProcessSupervisorError::HostNotFound)
    }

    /// How many of a host's data-plane requests its budget has refused,
    /// for the audit record.
    pub fn rate_limited_requests(
        &self,
        host_name: &HostName,
    ) -> Result<u64, ProcessSupervisorError> {
        self.instances
            .get(host_name.as_str())
            .map(|instance| {
                instance
                    .pump
                    .as_ref()
                    .map_or(0, |pump| pump.shared.rate_limited.load(Ordering::SeqCst))
            })
            .ok_or(ProcessSupervisorError::HostNotFound)
    }

    /// How many host-request pump threads are running, for the audit record
    /// and for tests: it returns to zero once every host has ended.
    pub fn running_host_pumps(&self) -> usize {
        self.pumps_running.load(Ordering::SeqCst)
    }

    /// Give every agent with bound channels its own broker (D18S P2.6d-2b).
    ///
    /// Each such agent gets a broker holding only that agent's channel keys,
    /// and the host is offered its secure channel only once the broker has
    /// passed its `Ready` check. `start` waits for neither: the broker is
    /// verified and started on its relay's thread, so the host's process may
    /// well exist first. The host's Receive, Publish and
    /// Acknowledge requests go to it; everything else still goes to the
    /// dispatcher. The host's end ends the broker, and the broker's end, or
    /// any misbehaviour, ends the host.
    pub fn with_channel_brokers(mut self, brokers: ChannelBrokers) -> Self {
        self.channel_brokers = Some(brokers);
        self
    }

    /// Refuse to launch a host bound to any channel unless channel brokers
    /// are configured (D18S P2.6d-2c), with `ChannelsNeedBroker`.
    ///
    /// Channel keys live only in per-agent brokers, and the daemon serves
    /// no channel operation itself. A host bound to a channel with no
    /// broker could therefore only fail each channel request; refusing the
    /// launch fails it once, before any of its code runs. With brokers
    /// configured, a channel with no key slot already fails the broker's
    /// launch, so the host never runs in either case.
    ///
    /// The orchestrator always sets this. It is opt-in only so that this
    /// crate's own tests can answer channel requests through the manual
    /// adapter API ([`Self::pending_data_plane_request`]).
    pub fn refusing_unbrokered_channels(mut self) -> Self {
        self.refuse_unbrokered_channels = true;
        self
    }

    /// Whether a host's package is still being verified, so that the next
    /// `start` is what launches it (issue 22681): for the audit record and for
    /// tests.
    pub fn is_preparing(&self, host_name: &HostName) -> bool {
        self.launches
            .get(host_name.as_str())
            .is_some_and(|pending| pending.wanted)
    }

    /// The process id of a host's broker, while it runs: for the audit
    /// record and for tests. `None` for a moment after `start`, until the
    /// broker has been verified and started (issue 22659).
    pub fn broker_process_id(&self, host_name: &HostName) -> Option<u32> {
        self.instances
            .get(host_name.as_str())?
            .broker
            .as_ref()?
            .process
            .id()
    }

    /// Automatically answer authenticated child requests through one injected dispatcher.
    pub fn with_data_plane_dispatcher(
        mut self,
        dispatcher: Arc<dyn HostDataPlaneDispatcher>,
    ) -> Self {
        self.data_plane_dispatcher = Some(dispatcher);
        self
    }

    /// Queue `registration` for verification and return.
    fn begin_launch(&mut self, registration: &HostRegistration) {
        self.next_ticket += 1;
        self.launches.insert(
            registration.host_name().as_str().to_owned(),
            PendingLaunch {
                registration: registration.clone(),
                ticket: self.next_ticket,
                thread: None,
                wanted: true,
                stale: false,
            },
        );
        self.fill_verification_slots();
    }

    /// Remove the withdrawn requests that have no thread running: a host
    /// stopped, and perhaps since deregistered, leaves nothing behind.
    fn prune_launches(&mut self) {
        self.launches
            .retain(|_, pending| pending.wanted || pending.is_verifying());
    }

    /// Start waiting verifications while slots are free, oldest first. All of
    /// them are considered, not only the caller's, so a host early in the
    /// reconciler's walk cannot keep taking the slot a later one waited for.
    ///
    /// A thread that cannot be created leaves its host queued for the next
    /// call.
    fn fill_verification_slots(&mut self) {
        while self.running_verifications() < self.max_verifications.get() {
            let Some(pending) = self
                .launches
                .values_mut()
                .filter(|pending| pending.wanted && pending.thread.is_none())
                .min_by_key(|pending| pending.ticket)
            else {
                return;
            };
            let keyring = Arc::clone(&self.keyring);
            let gate = self.launch_gate.clone();
            let prepare = pending.registration.clone();
            let Ok(thread) = thread::Builder::new()
                .name("host-prepare".into())
                .spawn(move || prepare_package(&prepare, &keyring, gate.as_deref()))
            else {
                return;
            };
            pending.thread = Some(thread);
            // The thread reads the registration as it is now.
            pending.stale = false;
        }
    }

    /// Ask again for a host that is being prepared. Called by `start`, under
    /// the control-plane lock, so what is checked here still holds when the
    /// host is spawned.
    ///
    /// Without a finished verdict this only records that the host is still
    /// wanted. With one, the launch is committed: once, since the entry is
    /// taken out first.
    fn advance_launch(
        &mut self,
        registration: &HostRegistration,
    ) -> Result<(), ProcessSupervisorError> {
        let name = registration.host_name().as_str();
        self.prune_launches();
        let Some(pending) = self.launches.get_mut(name) else {
            self.begin_launch(registration);
            return Ok(());
        };
        if pending.wanted && pending.registration.package_hash() != registration.package_hash() {
            return Err(ProcessSupervisorError::ActivePackageMismatch);
        }
        // Revalidation. A verdict is only for the registration it was asked
        // for: a different one (a reload, a repaired record) is verified
        // afresh.
        if pending.registration != *registration {
            pending.registration = registration.clone();
            pending.stale = true;
        }
        pending.wanted = true;
        if pending.thread.is_none() || pending.is_verifying() {
            self.fill_verification_slots();
            return Ok(());
        }
        let Some(pending) = self.launches.remove(name) else {
            return Ok(());
        };
        let Some(thread) = pending.thread.filter(|_| !pending.stale) else {
            self.begin_launch(registration);
            return Ok(());
        };
        // Its thread has finished, so a waiting host may have its slot.
        self.fill_verification_slots();
        // A preparation that panicked verified nothing.
        let prepared = thread
            .join()
            .unwrap_or(Err(ProcessSupervisorError::PackageVerification))?;
        let instance = self.commit_launch(registration, prepared)?;
        let replaced = self.instances.insert(name.to_owned(), instance);
        self.retired_brokers.retain(OwnedBroker::is_live);
        if let Some(broker) = replaced.and_then(|mut old| old.broker.take()) {
            if broker.is_live() {
                self.retired_brokers.push(broker);
            }
        }
        Ok(())
    }

    /// Launch a verified package. Everything read from durable state is read
    /// here, under the lock, and not on the preparation thread: a binding
    /// unwired or rewired while the package was being hashed is seen.
    fn commit_launch(
        &mut self,
        registration: &HostRegistration,
        prepared: PreparedPackage,
    ) -> Result<OwnedInstance, ProcessSupervisorError> {
        let launch_bindings = self
            .launch_bindings
            .launch_bindings(registration, prepared.runtime)
            .map_err(|_| ProcessSupervisorError::LaunchBindings)?;
        validate_runtime_bindings(prepared.runtime, &launch_bindings)?;

        let broker = self.prepare_broker_for(registration, &launch_bindings)?;
        // The spawn stays under the lock. It must follow the binding read and
        // the broker check above in one critical section, or it could launch
        // on authority since withdrawn. It waits on nothing but, briefly, the
        // process-wide spawn lock.
        let mut instance = self.spawn_host(
            registration,
            prepared.runtime,
            prepared.directory,
            prepared.trust,
            launch_bindings,
        )?;
        if let Some((binding, identity)) = broker {
            let write_channels = write_channels(binding.launch_bindings());
            match self.start_broker(registration, binding, &instance) {
                Ok((process, relay)) => {
                    instance.broker = Some(OwnedBroker {
                        process,
                        relay: Arc::new(Mutex::new(relay)),
                        identity,
                        write_channels,
                        ended: None,
                        unreported: None,
                    });
                }
                Err(error) => {
                    let _ = instance.hard_kill_and_reap();
                    return Err(error);
                }
            }
        }
        // Last, so the pump sees the broker and the worker it hands to. It
        // begins with the secure bootstrap; the host waits for the offer.
        let admitted = self
            .launch_gate
            .as_ref()
            .is_none_or(|gate| gate.admit_pump(registration));
        let started = if admitted {
            instance.start_pump(&self.pumps_running)
        } else {
            Err(ProcessSupervisorError::ProcessIo)
        };
        if let Err(error) = started {
            let _ = instance.hard_kill_and_reap();
            // The broker's thread may still be abandoning: keep its claim.
            if let Some(mut broker) = instance.broker.take() {
                broker.end();
                if broker.is_live() {
                    self.retired_brokers.push(broker);
                }
            }
            return Err(error);
        }
        Ok(instance)
    }

    /// Everything a broker launch needs from the state the control-plane
    /// lock protects, if brokers are configured and the agent has bound
    /// channels (D18S P2.6d-2b). No file of the broker's is touched here.
    ///
    /// At most one live broker per agent, and per writable channel: while a
    /// previous one, or its relay thread, is still finishing, the launch is
    /// refused and the reconciler retries. That claim is what lets the new
    /// relay thread abandon pending reservations off the lock (issue 22681):
    /// until it finishes, no other broker that could reserve on those
    /// channels is launched. The channels are compared as well as the agent
    /// because a rewire can hand a channel to another agent while the old
    /// thread is still about to abandon on it.
    #[allow(clippy::type_complexity)]
    fn prepare_broker_for(
        &self,
        registration: &HostRegistration,
        launch_bindings: &LaunchBindings,
    ) -> Result<Option<(HostPipelineBinding, (PipelineId, Vec<u8>))>, ProcessSupervisorError> {
        let Some(brokers) = self.channel_brokers.as_ref() else {
            if self.refuse_unbrokered_channels && !launch_bindings.channels().is_empty() {
                return Err(ProcessSupervisorError::ChannelsNeedBroker);
            }
            return Ok(None);
        };
        let binding = self
            .launch_bindings
            .pipeline_binding(registration)
            .map_err(|_| ProcessSupervisorError::LaunchBindings)?;
        // Host and broker must see one resolution, not two.
        if binding.launch_bindings() != launch_bindings {
            return Err(ProcessSupervisorError::LaunchBindings);
        }
        if binding.launch_bindings().channels().is_empty() {
            return Ok(None);
        }
        let identity = (
            binding.pipeline_id(),
            binding.agent_id().as_bytes().to_vec(),
        );
        let writes = write_channels(binding.launch_bindings());
        let busy = self
            .instances
            .values()
            .filter_map(|instance| instance.broker.as_ref())
            .chain(&self.retired_brokers)
            .any(|broker| {
                (broker.identity == identity
                    || broker.write_channels.iter().any(|id| writes.contains(id)))
                    && broker.is_live()
            });
        if busy {
            return Err(ProcessSupervisorError::BrokerBusy);
        }
        // Which key goes where is a lookup in memory, so a channel with no
        // key declared is still refused before any process exists.
        brokers
            .keys
            .slots_for(&binding)
            .map_err(|_| ProcessSupervisorError::BrokerLaunch)?;
        Ok(Some((binding, identity)))
    }

    /// Hand the launch to a relay thread for `instance`, without waiting for
    /// any of it (issues 22645 and 22659).
    ///
    /// On that thread, one step after another: abandon the agent's pending
    /// reservations (safe there because of the claim
    /// [`Self::prepare_broker_for`] took), check the secret directories,
    /// open the key files, hash the broker binary through its open
    /// descriptor, execute that descriptor, Bootstrap, check `Ready`. None of
    /// it needs the control-plane lock, and because the hash and the exec are
    /// still adjacent steps of one thread, moving them opens no new window
    /// between them.
    fn start_broker(
        &self,
        registration: &HostRegistration,
        binding: HostPipelineBinding,
        instance: &OwnedInstance,
    ) -> Result<(BrokerSlot, BrokerRelay), ProcessSupervisorError> {
        let brokers = self
            .channel_brokers
            .as_ref()
            .ok_or(ProcessSupervisorError::BrokerLaunch)?;
        let provider = Arc::clone(&self.launch_bindings);
        let resolve_as = registration.clone();
        let resolver = PinnedBindingResolver::new(
            move || provider.pipeline_binding(&resolve_as).ok(),
            &binding,
        );
        let program = Arc::clone(&brokers.program);
        let keys = brokers.keys.clone();
        let storage = Arc::clone(&brokers.backend);
        start_relay_launching(
            Box::new(move || {
                // Before the broker exists, so before it can reserve.
                abandon_pending_on_write_channels(storage.as_ref(), &binding)?;
                spawn_broker(&program, &binding, &keys)
            }),
            Arc::clone(&brokers.backend),
            Arc::clone(&brokers.metadata),
            Box::new(resolver),
            Box::new(LinkSink(Arc::clone(&instance.link))),
            brokers.relay,
            // The broker's own deadline, never later than the host's.
            brokers.ready_timeout,
            instance.ready_deadline,
        )
        .map_err(|_| ProcessSupervisorError::BrokerLaunch)
    }

    /// Spawn the host process, without waiting for it: its pump does the
    /// secure bootstrap once [`OwnedInstance::start_pump`] runs.
    fn spawn_host(
        &mut self,
        registration: &HostRegistration,
        runtime: AgentPackageRuntime,
        package_dir: PathBuf,
        package_trust: PackageTrust,
        launch_bindings: LaunchBindings,
    ) -> Result<OwnedInstance, ProcessSupervisorError> {
        let request_budget = self.request_budget;
        let frame_budget = self.frame_budget;
        let pacer = Arc::clone(&self.pacer);
        let max_in_flight = self.max_in_flight;
        let ready_timeout = self.config.bootstrap_timeout;
        let dispatcher = self.data_plane_dispatcher.clone();
        let session = self.sessions.next_session()?;
        let host = HostId::new(registration.host_name().as_str().to_owned())
            .map_err(|_| ProcessSupervisorError::Bootstrap)?;

        let mut command = Command::new(self.config.program.executable());
        command
            .args(self.config.program.arguments())
            .arg(PACKAGE_RUNTIME_ARGUMENT)
            .arg(package_runtime_label(runtime))
            .current_dir(&package_dir)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        // D18S S-I2, S-I3. fd 2 goes to /dev/null rather than the daemon's own
        // stderr, which may be a terminal or the journal: an agent-to-
        // supervisor byte channel the broker never sees. Nothing above fd 2
        // is inherited, and a terminal on fd 0-2 refuses the spawn.
        chief_of_staff_spawn_isolation::isolate(&mut command);
        // Under the spawn lock: on Windows this child inherits every
        // inheritable handle, so it must not be created inside the
        // applier's inheritable span (D18S P2.8b-1).
        let mut child = chief_of_staff_spawn_isolation::spawn(&mut command)
            .map_err(|_| ProcessSupervisorError::Spawn)?;
        let process_id = child.id();
        let started_at_ns = self.clock.now_ns();
        let child_stdin = match child.stdin.take() {
            Some(stdin) => stdin,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ProcessSupervisorError::Spawn);
            }
        };
        let child_stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                drop(child_stdin);
                let _ = child.kill();
                let _ = child.wait();
                return Err(ProcessSupervisorError::Spawn);
            }
        };
        // From the first byte, the host's stdin is written by its own thread
        // (review round 8, L2): a host that never reads cannot block whoever
        // queues for it. A frame it never reads leaves the deadline (no
        // hello, or no Ready) to end it.
        let stdin = match RecordWriter::start(BufWriter::new(child_stdin)) {
            Ok(stdin) => stdin,
            Err(error) => {
                let _ = chief_of_staff_spawn_isolation::kill_session(&child);
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        let (sender, records) = mpsc::sync_channel(MAX_PENDING_RECORDS);
        let clock = Arc::clone(&self.clock);
        let reader = thread::spawn(move || {
            let mut stdout = BufReader::new(child_stdout);
            loop {
                match read_record(&mut stdout) {
                    Ok(bytes) => {
                        let received_at_ns = clock.now_ns();
                        if sender
                            .send(ReaderEvent::Record {
                                bytes,
                                received_at_ns,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(ReaderEvent::Failure(error));
                        break;
                    }
                }
            }
        });

        let link = Arc::new(Mutex::new(HostLink {
            control: None,
            writer: Some(stdin),
            pending: None,
            pending_since_ns: None,
            delegated: false,
            fault: None,
            clock: Arc::clone(&self.clock),
            last_answered_ns: None,
        }));
        // D18S P2.6d-4: the host's non-channel requests are served off the
        // supervisor's thread.
        let worker = match dispatcher
            .map(|dispatcher| {
                DispatchWorker::start(dispatcher, registration.clone(), Arc::clone(&link))
            })
            .transpose()
        {
            Ok(worker) => worker,
            Err(error) => {
                if let Ok(mut link) = link.lock() {
                    link.writer.take();
                }
                let _ = chief_of_staff_spawn_isolation::kill_session(&child);
                let _ = child.kill();
                let _ = child.wait();
                join_bounded(reader);
                return Err(error);
            }
        };
        let ready_deadline = Instant::now() + ready_timeout;
        Ok(OwnedInstance {
            package_hash: *registration.package_hash(),
            child: Some(child),
            reader: Some(reader),
            records: Some(records),
            pump: None,
            clock: Arc::clone(&self.clock),
            channel_id: ChannelId(session.as_bytes()),
            link,
            broker: None,
            worker,
            phase: InstancePhase::Starting,
            process_id,
            started_at_ns,
            last_heartbeat_ns: None,
            requests: Some(TokenBucket::new(request_budget)),
            frame_budget,
            pacer,
            max_in_flight,
            handshake: Some(Handshake {
                identity: Arc::clone(&self.identity),
                host,
                session,
                package_hash: *registration.package_hash(),
                package_trust,
                launch_bindings,
                deadline: ready_deadline,
            }),
            stop_deadline: None,
            ended_before_ready: false,
            ready_deadline,
        })
    }
}

/// The channels a binding may write.
fn write_channels(bindings: &LaunchBindings) -> Vec<[u8; 16]> {
    bindings
        .channels()
        .iter()
        .filter(|channel| channel.access() == ChannelBindingAccess::Write)
        .map(|channel| channel.channel_id())
        .collect()
}

fn package_runtime_label(runtime: AgentPackageRuntime) -> &'static str {
    match runtime {
        AgentPackageRuntime::Deno => "deno",
        AgentPackageRuntime::Skill => "skill",
    }
}

impl ProcessHostSupervisor {
    /// Return the one authenticated request awaiting service for a host.
    ///
    /// The request remains pending until [`Self::respond_data_plane`] succeeds,
    /// so an adapter can retry its own service lookup without losing correlation.
    pub fn pending_data_plane_request(
        &mut self,
        host_name: &HostName,
    ) -> Result<Option<DataPlaneRequest>, ProcessSupervisorError> {
        let instance = self
            .instances
            .get_mut(host_name.as_str())
            .ok_or(ProcessSupervisorError::HostNotFound)?;
        instance.refresh()?;
        let link = lock(&instance.link)?;
        Ok(link.pending.clone().filter(|_| !link.delegated))
    }

    /// Whether a host has a request awaiting its answer, wherever it is being
    /// answered: for the audit record and for tests.
    pub fn data_plane_request_in_flight(
        &mut self,
        host_name: &HostName,
    ) -> Result<bool, ProcessSupervisorError> {
        let instance = self
            .instances
            .get_mut(host_name.as_str())
            .ok_or(ProcessSupervisorError::HostNotFound)?;
        instance.refresh()?;
        let in_flight = lock(&instance.link)?.pending.is_some();
        Ok(in_flight)
    }

    /// Send the exact correlated response for a host's pending request.
    pub fn respond_data_plane(
        &mut self,
        host_name: &HostName,
        response: DataPlaneResponse,
    ) -> Result<(), ProcessSupervisorError> {
        let instance = self
            .instances
            .get_mut(host_name.as_str())
            .ok_or(ProcessSupervisorError::HostNotFound)?;
        instance.refresh()?;
        // A request with the broker is the broker's to answer. Refused
        // without ending the host: the host did nothing wrong.
        if lock(&instance.link)?.delegated {
            return Err(ProcessSupervisorError::Control);
        }
        if let Err(error) = instance.send_data_plane_response(response) {
            let _ = instance.hard_kill_and_reap();
            return Err(error);
        }
        Ok(())
    }
}

impl HostSupervisor for ProcessHostSupervisor {
    type Error = ProcessSupervisorError;

    fn inspect(
        &mut self,
        registration: &HostRegistration,
    ) -> Result<SupervisorObservation, Self::Error> {
        // A host being prepared has no process yet. Never committed here: a
        // query must not launch anything.
        let name = registration.host_name().as_str();
        self.prune_launches();
        if let Some(pending) = self.launches.get(name).filter(|pending| pending.wanted) {
            return SupervisorObservation::preparing(*pending.registration.package_hash())
                .map_err(|_| ProcessSupervisorError::Control);
        }
        let Some(instance) = self.instances.get_mut(registration.host_name().as_str()) else {
            return Ok(SupervisorObservation::absent());
        };
        instance.refresh()?;
        instance.observation()
    }

    fn start(&mut self, registration: &HostRegistration) -> Result<(), Self::Error> {
        if let Some(instance) = self.instances.get_mut(registration.host_name().as_str()) {
            instance.refresh()?;
            if instance.is_active() {
                return if instance.package_hash != *registration.package_hash() {
                    Err(ProcessSupervisorError::ActivePackageMismatch)
                } else if instance.phase == InstancePhase::Stopping {
                    // "Started" would be false: this one is on its way out.
                    Err(ProcessSupervisorError::StillStopping)
                } else {
                    Ok(())
                };
            }
            // One worker per host at a time: a restart waits until the
            // previous incarnation's dispatch has finished (review round 1,
            // L3). The reconciler retries.
            if instance
                .worker
                .as_ref()
                .is_some_and(DispatchWorker::is_busy)
            {
                return Err(ProcessSupervisorError::DispatchBusy);
            }
        }
        self.advance_launch(registration)
    }

    /// Ask a host to stop and return at once. It is `Stopping` until a later
    /// `inspect` finds that it exited, or kills it once the graceful-stop
    /// timeout has passed.
    fn stop(&mut self, host_name: &HostName) -> Result<(), Self::Error> {
        // A host still being prepared has nothing to end. Its verdict, when
        // it comes, is for a request that has been withdrawn.
        if let Some(pending) = self.launches.get_mut(host_name.as_str()) {
            pending.wanted = false;
            pending.stale = true;
        }
        self.prune_launches();
        self.fill_verification_slots();
        let Some(instance) = self.instances.get_mut(host_name.as_str()) else {
            return Ok(());
        };
        instance.refresh()?;
        if matches!(
            instance.phase,
            InstancePhase::Stopping | InstancePhase::Exited { .. }
        ) {
            return Ok(());
        }
        instance.begin_stop(self.config.graceful_stop_timeout)
    }

    fn is_active(&mut self, host_name: &HostName) -> Result<bool, Self::Error> {
        if self
            .launches
            .get(host_name.as_str())
            .is_some_and(|pending| pending.wanted)
        {
            return Ok(true);
        }
        let Some(instance) = self.instances.get_mut(host_name.as_str()) else {
            return Ok(false);
        };
        // Refresh first: it reaps an exit and enforces the stop timeout.
        instance.refresh()?;
        Ok(instance.is_active())
    }

    fn launch_failed(&self, host_name: &HostName) -> bool {
        self.instances
            .get(host_name.as_str())
            .is_some_and(|instance| instance.ended_before_ready)
    }
}

/// Dropping the supervisor ends every host at once: killed and reaped, without
/// a graceful stop. This is the daemon's shutdown path, after it has given up
/// the control-plane lock.
impl Drop for ProcessHostSupervisor {
    fn drop(&mut self) {
        for instance in self.instances.values_mut() {
            if instance.is_active() {
                let _ = instance.hard_kill_and_reap();
            }
        }
    }
}

/// Child-side secure bootstrap and lifecycle protocol over caller-owned streams.
pub struct ChildProcessControl<R: Read, W: Write> {
    reader: R,
    writer: W,
    control: ChildControl,
}

impl<R: Read, W: Write> ChildProcessControl<R, W> {
    /// Read one offer, authenticate it, write one hello, and retain the live channel.
    pub fn bootstrap(mut reader: R, mut writer: W) -> Result<Self, ProcessSupervisorError> {
        let offer = read_record(&mut reader)?;
        let offer =
            BootstrapOffer::from_bytes(&offer).map_err(|_| ProcessSupervisorError::Bootstrap)?;
        let (channel, hello) =
            ChildBootstrap::open(&offer).map_err(|_| ProcessSupervisorError::Bootstrap)?;
        write_record(&mut writer, hello.as_bytes())?;
        let control = ChildControl::new(channel).map_err(|_| ProcessSupervisorError::Control)?;
        Ok(Self {
            reader,
            writer,
            control,
        })
    }

    /// Receive the exact authenticated public trust required for package verification.
    pub fn receive_package_trust(&mut self) -> Result<TrustedPackageKey, ProcessSupervisorError> {
        let frame = read_record(&mut self.reader)?;
        match self
            .control
            .receive_orchestrator(&frame)
            .map_err(|_| ProcessSupervisorError::Control)?
        {
            OrchestratorEvent::PackageTrust(trust) => trusted_package_key(trust),
            OrchestratorEvent::LaunchBindings(_)
            | OrchestratorEvent::Terminate
            | OrchestratorEvent::Response(_) => Err(ProcessSupervisorError::Control),
        }
    }

    /// Receive pipeline-authorized channel UUIDs and optional Level 1 model settings.
    pub fn receive_launch_bindings(&mut self) -> Result<LaunchBindings, ProcessSupervisorError> {
        let frame = read_record(&mut self.reader)?;
        match self
            .control
            .receive_orchestrator(&frame)
            .map_err(|_| ProcessSupervisorError::Control)?
        {
            OrchestratorEvent::LaunchBindings(bindings) => Ok(bindings),
            OrchestratorEvent::PackageTrust(_)
            | OrchestratorEvent::Terminate
            | OrchestratorEvent::Response(_) => Err(ProcessSupervisorError::Control),
        }
    }

    /// Send one authenticated readiness record with the independently verified hash.
    pub fn ready(&mut self, package_hash: [u8; 32]) -> Result<(), ProcessSupervisorError> {
        let frame = self
            .control
            .ready(package_hash)
            .map_err(|_| ProcessSupervisorError::Control)?;
        write_record(&mut self.writer, &frame)
    }

    /// Send one authenticated heartbeat after readiness.
    pub fn heartbeat(&mut self) -> Result<(), ProcessSupervisorError> {
        let frame = self
            .control
            .heartbeat()
            .map_err(|_| ProcessSupervisorError::Control)?;
        write_record(&mut self.writer, &frame)
    }

    /// Request one bounded page from an authorized channel.
    pub fn request_receive(
        &mut self,
        channel_id: [u8; 16],
        limit: u16,
    ) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        let (_, frame) = self
            .control
            .request_receive(channel_id, limit)
            .map_err(|_| ProcessSupervisorError::Control)?;
        self.exchange_data_plane(frame)
    }

    /// Request publication of one bounded plaintext channel payload.
    pub fn request_publish(
        &mut self,
        channel_id: [u8; 16],
        content_type: String,
        payload: Vec<u8>,
    ) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        let (_, frame) = self
            .control
            .request_publish(channel_id, content_type, payload)
            .map_err(|_| ProcessSupervisorError::Control)?;
        self.exchange_data_plane(frame)
    }

    /// Request acknowledgement of one previously delivered message.
    pub fn request_acknowledge(
        &mut self,
        channel_id: [u8; 16],
        message_id: [u8; 16],
    ) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        let (_, frame) = self
            .control
            .request_acknowledge(channel_id, message_id)
            .map_err(|_| ProcessSupervisorError::Control)?;
        self.exchange_data_plane(frame)
    }

    /// Request one provider-neutral completion.
    pub fn request_completion(
        &mut self,
        call: CompletionCall,
    ) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        let (_, frame) = self
            .control
            .request_completion(call)
            .map_err(|_| ProcessSupervisorError::Control)?;
        self.exchange_data_plane(frame)
    }

    /// Request the exact model tool catalog installed for this host binding.
    pub fn request_model_tools(&mut self) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        let (_, frame) = self
            .control
            .request_model_tools()
            .map_err(|_| ProcessSupervisorError::Control)?;
        self.exchange_data_plane(frame)
    }

    /// Request one provider-neutral tool-aware completion turn.
    pub fn request_tool_completion(
        &mut self,
        call: ToolCompletionCall,
    ) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        let (_, frame) = self
            .control
            .request_tool_completion(call)
            .map_err(|_| ProcessSupervisorError::Control)?;
        self.exchange_data_plane(frame)
    }

    /// Dispatch one model-returned call through the parent-owned D18D runtime.
    pub fn request_tool_execution(
        &mut self,
        call: ModelToolCall,
    ) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        let (_, frame) = self
            .control
            .request_tool_execution(call)
            .map_err(|_| ProcessSupervisorError::Control)?;
        self.exchange_data_plane(frame)
    }

    /// Block for and authenticate the orchestrator's graceful termination request.
    pub fn receive_terminate(&mut self) -> Result<(), ProcessSupervisorError> {
        let frame = read_record(&mut self.reader)?;
        match self
            .control
            .receive_orchestrator(&frame)
            .map_err(|_| ProcessSupervisorError::Control)?
        {
            OrchestratorEvent::Terminate => Ok(()),
            OrchestratorEvent::PackageTrust(_)
            | OrchestratorEvent::LaunchBindings(_)
            | OrchestratorEvent::Response(_) => Err(ProcessSupervisorError::Control),
        }
    }

    /// Return this launch's UUID-v7 secure-session identity.
    pub fn session_id(&self) -> SessionId {
        self.control.session_id()
    }

    fn exchange_data_plane(
        &mut self,
        frame: Vec<u8>,
    ) -> Result<DataPlaneResponse, ProcessSupervisorError> {
        write_record(&mut self.writer, &frame)?;
        let response = read_record(&mut self.reader)?;
        match self
            .control
            .receive_orchestrator(&response)
            .map_err(|_| ProcessSupervisorError::Control)?
        {
            OrchestratorEvent::Response(response) => Ok(response),
            OrchestratorEvent::Terminate => Err(ProcessSupervisorError::Terminated),
            OrchestratorEvent::PackageTrust(_) | OrchestratorEvent::LaunchBindings(_) => {
                Err(ProcessSupervisorError::Control)
            }
        }
    }
}

fn package_trust_record(key: &TrustedPackageKey) -> Result<PackageTrust, ProcessSupervisorError> {
    let key_type = match key.key_type {
        PackageKeyType::Production => PackageTrustType::Production,
        PackageKeyType::Developer => PackageTrustType::Developer,
        PackageKeyType::ThirdParty => PackageTrustType::ThirdParty,
    };
    PackageTrust::new(
        &key.key_id,
        key_type,
        key.public_key,
        privilege_tier_number(key.maximum_tier),
    )
    .map_err(|_| ProcessSupervisorError::PackageVerification)
}

fn trusted_package_key(trust: PackageTrust) -> Result<TrustedPackageKey, ProcessSupervisorError> {
    let key_type = match trust.key_type() {
        PackageTrustType::Production => PackageKeyType::Production,
        PackageTrustType::Developer => PackageKeyType::Developer,
        PackageTrustType::ThirdParty => PackageKeyType::ThirdParty,
    };
    let maximum_tier = match trust.maximum_tier() {
        0 => PrivilegeTier::Tier0,
        1 => PrivilegeTier::Tier1,
        2 => PrivilegeTier::Tier2,
        3 => PrivilegeTier::Tier3,
        _ => return Err(ProcessSupervisorError::Control),
    };
    TrustedPackageKey::new(trust.key_id(), key_type, trust.public_key(), maximum_tier)
        .map_err(|_| ProcessSupervisorError::Control)
}

fn privilege_tier_number(tier: PrivilegeTier) -> u8 {
    match tier {
        PrivilegeTier::Tier0 => 0,
        PrivilegeTier::Tier1 => 1,
        PrivilegeTier::Tier2 => 2,
        PrivilegeTier::Tier3 => 3,
    }
}

fn validate_runtime_bindings(
    runtime: AgentPackageRuntime,
    bindings: &LaunchBindings,
) -> Result<(), ProcessSupervisorError> {
    match (runtime, bindings.level_one_model()) {
        (AgentPackageRuntime::Skill, Some(_)) | (AgentPackageRuntime::Deno, None) => Ok(()),
        _ => Err(ProcessSupervisorError::LaunchBindings),
    }
}

/// How long the supervisor waits for a host's reader thread to finish once
/// the host is gone. The session kill normally ends it at once; if
/// something still holds the pipe, the thread is left to finish on its own
/// rather than hold the supervisor (review round 8, L1).
const READER_JOIN_DEADLINE: Duration = Duration::from_secs(2);

fn join_bounded(reader: JoinHandle<()>) {
    let deadline = Instant::now() + READER_JOIN_DEADLINE;
    while !reader.is_finished() {
        if Instant::now() >= deadline {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = reader.join();
}

/// How often a pump waiting on its queue looks at its stop flag.
const PUMP_POLL: Duration = Duration::from_millis(25);

/// Most response frames queued for a host that is not reading them.
const MAX_QUEUED_FRAMES: usize = 8;

/// A host's stdin, written by a thread of its own (D18S S-K5, review round
/// 7). A blocking write on the supervisor's thread would let a host that
/// stops reading its stdin stall every host. Here the supervisor only
/// queues: when a host lets `MAX_QUEUED_FRAMES` pile up, the queue is full,
/// `send` fails, and the caller ends the host. Ending it breaks the pipe,
/// which ends a write the thread is blocked in.
struct RecordWriter {
    queue: mpsc::SyncSender<Vec<u8>>,
}

impl RecordWriter {
    fn start(stdin: BufWriter<ChildStdin>) -> Result<Self, ProcessSupervisorError> {
        let (queue, frames) = mpsc::sync_channel::<Vec<u8>>(MAX_QUEUED_FRAMES);
        thread::Builder::new()
            .name("host-stdin".into())
            .spawn(move || {
                let mut stdin = stdin;
                for frame in frames {
                    if write_record(&mut stdin, &frame).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| ProcessSupervisorError::ProcessIo)?;
        Ok(Self { queue })
    }

    /// Queue one frame. The length is checked here, so a bad frame is the
    /// caller's error at once; a full or closed queue is `ProcessIo`.
    fn send(&self, frame: Vec<u8>) -> Result<(), ProcessSupervisorError> {
        if frame.is_empty() || frame.len() > MAX_RECORD_BYTES {
            return Err(ProcessSupervisorError::Framing);
        }
        self.queue
            .try_send(frame)
            .map_err(|_| ProcessSupervisorError::ProcessIo)
    }
}

fn write_record(writer: &mut impl Write, payload: &[u8]) -> Result<(), ProcessSupervisorError> {
    if payload.is_empty() || payload.len() > MAX_RECORD_BYTES {
        return Err(ProcessSupervisorError::Framing);
    }
    let length = u32::try_from(payload.len()).map_err(|_| ProcessSupervisorError::Framing)?;
    writer
        .write_all(&length.to_be_bytes())
        .and_then(|()| writer.write_all(payload))
        .and_then(|()| writer.flush())
        .map_err(|_| ProcessSupervisorError::ProcessIo)
}

fn read_record(reader: &mut impl Read) -> Result<Vec<u8>, ProcessSupervisorError> {
    let mut length = [0u8; 4];
    reader.read_exact(&mut length).map_err(map_read_error)?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > MAX_RECORD_BYTES {
        return Err(ProcessSupervisorError::Framing);
    }
    let mut payload = vec![0u8; length];
    reader.read_exact(&mut payload).map_err(map_read_error)?;
    Ok(payload)
}

fn map_read_error(error: io::Error) -> ProcessSupervisorError {
    match error.kind() {
        io::ErrorKind::UnexpectedEof => ProcessSupervisorError::Framing,
        _ => ProcessSupervisorError::ProcessIo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chief_of_staff_host_control_protocol::ControlState;

    /// Review round 7: a host that never reads its stdin must not block the
    /// supervisor. Queueing fails once the writer is stuck and the queue is
    /// full, within a bounded number of sends, and quickly.
    #[cfg(unix)]
    #[test]
    fn a_host_that_stops_reading_fills_its_queue_instead_of_blocking() {
        let mut child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::piped())
            .spawn()
            .expect("sleep runs");
        let writer = RecordWriter::start(BufWriter::new(child.stdin.take().unwrap())).unwrap();
        let started = Instant::now();
        let frame = vec![7u8; MAX_RECORD_BYTES];
        // The pipe holds well under one frame, so the thread blocks on the
        // first it takes, for good, and the queue then holds
        // MAX_QUEUED_FRAMES more: exactly MAX_QUEUED_FRAMES + 1 are ever
        // accepted.
        //
        // When the thread takes that first frame is up to the scheduler.
        // Asserting a refusal right after the queue first fills raced it
        // (macOS CI: the thread took its frame in between, freeing a slot).
        // So keep refilling until the count is reached, which can only
        // happen once the thread holds its one frame and is stuck on it.
        let mut accepted = 0;
        while accepted < MAX_QUEUED_FRAMES + 1 {
            assert!(started.elapsed() < Duration::from_secs(5), "never filled");
            accepted += (0..MAX_QUEUED_FRAMES + 8)
                .take_while(|_| writer.send(frame.clone()).is_ok())
                .count();
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(accepted, MAX_QUEUED_FRAMES + 1);
        assert_eq!(
            writer.send(frame.clone()),
            Err(ProcessSupervisorError::ProcessIo)
        );
        assert!(started.elapsed() < Duration::from_secs(5), "send blocked");
        // Ending the host breaks the pipe, which ends the blocked write.
        child.kill().unwrap();
        child.wait().unwrap();
        drop(writer);
    }

    /// A link with no channel and no writer: nothing can be answered on it.
    fn unconnected_link(clock: Arc<dyn MonotonicClock>) -> SharedLink {
        Arc::new(Mutex::new(HostLink {
            control: None,
            writer: None,
            pending: None,
            pending_since_ns: None,
            delegated: false,
            fault: None,
            clock,
            last_answered_ns: None,
        }))
    }

    /// A pump with no frame tokens at all, so it admits nothing on its own.
    /// Its link has no control state: handling a frame fails on it.
    fn starved_pump(
        link: &SharedLink,
        records: Receiver<ReaderEvent>,
        pacer: Arc<CountingPacer>,
        shared: Arc<PumpShared>,
    ) -> PumpTask {
        let nothing = FrameBudget {
            burst: 0,
            per_second: 0,
        };
        PumpTask {
            handshake: None,
            records,
            link: Arc::clone(link),
            requests: TokenBucket::new(RequestBudget::DEFAULT),
            frames: TokenBucket::new(nothing.into()),
            clock: Arc::new(SystemMonotonicClock::new()),
            pacer,
            worker: None,
            relay: None,
            shared,
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    /// An instance whose "host" is a `sleep`, for failure paths a real
    /// host cannot be driven into.
    #[cfg(unix)]
    fn sleeping_instance() -> OwnedInstance {
        let clock: Arc<dyn MonotonicClock> = Arc::new(SystemMonotonicClock::new());
        let child = Command::new("sleep").arg("30").spawn().expect("sleep runs");
        OwnedInstance {
            package_hash: [1; 32],
            process_id: child.id(),
            child: Some(child),
            reader: None,
            records: None,
            pump: None,
            link: unconnected_link(Arc::clone(&clock)),
            clock,
            broker: None,
            worker: None,
            phase: InstancePhase::Running,
            started_at_ns: 0,
            last_heartbeat_ns: None,
            channel_id: ChannelId([0; 16]),
            requests: None,
            frame_budget: FrameBudget::DEFAULT,
            pacer: Arc::new(ThreadPacer),
            max_in_flight: DEFAULT_MAX_IN_FLIGHT,
            handshake: None,
            stop_deadline: None,
            ended_before_ready: false,
            ready_deadline: Instant::now(),
        }
    }

    /// Panic while holding `mutex`, as a thread dying mid-update would.
    #[cfg(unix)]
    fn poison<T: Send>(mutex: &Mutex<T>) {
        thread::scope(|scope| {
            let died = scope
                .spawn(|| {
                    let _held = mutex.lock();
                    panic!("injected: poison the lock");
                })
                .join();
            assert!(died.is_err());
        });
        assert!(mutex.is_poisoned());
    }

    /// The host is gone: killed, reaped, and reported as exited.
    #[cfg(unix)]
    fn assert_ended(instance: &OwnedInstance) {
        assert!(instance.child.is_none(), "the host was left running");
        assert!(matches!(instance.phase, InstancePhase::Exited { .. }));
    }

    #[cfg(unix)]
    struct NoMetadata;

    #[cfg(unix)]
    impl MessageMetadataSource for NoMetadata {
        fn next_metadata(
            &self,
        ) -> Result<
            chief_of_staff_channel_endpoints::MessageMetadata,
            chief_of_staff_channel_endpoints::MessageMetadataError,
        > {
            unreachable!("no request is relayed")
        }
    }

    #[cfg(unix)]
    struct NoBinding;

    #[cfg(unix)]
    impl chief_of_staff_broker_callbacks::BindingResolver for NoBinding {
        fn current_binding(&self) -> Option<HostPipelineBinding> {
            None
        }
    }

    #[test]
    fn a_ledger_or_revoke_refusal_is_named_and_nothing_else_is() {
        let refused = |kind| {
            launch_failure(&LaunchError::Confinement(
                chief_of_staff_broker_launcher::ConfinementFailure {
                    kind,
                    container: None,
                    detail: String::new(),
                },
            ))
        };
        assert_eq!(
            refused(ConfinementKind::Ledger),
            ProcessSupervisorError::BrokerLedger
        );
        assert_eq!(
            refused(ConfinementKind::Revoke),
            ProcessSupervisorError::BrokerStaleAccess
        );
        assert_eq!(
            refused(ConfinementKind::Other),
            ProcessSupervisorError::BrokerLaunch
        );
        assert_eq!(
            launch_failure(&LaunchError::Spawn),
            ProcessSupervisorError::BrokerLaunch
        );
    }

    /// A broker that was never started, with a teardown failure latched, as
    /// [`OwnedBroker::end`] latches one.
    #[cfg(unix)]
    #[test]
    fn a_teardown_failure_is_reported_once_even_after_the_host_has_exited() {
        let mut instance = sleeping_instance();
        instance.hard_kill_and_reap().unwrap();
        let backend = Arc::new(storage_core::InMemoryStorageBackend::new());
        let relay = chief_of_staff_broker_launcher::start_relay_over(
            Box::new(std::io::sink()),
            mpsc::channel().1,
            backend,
            Arc::new(NoMetadata),
            Box::new(NoBinding),
            Box::new(LinkSink(Arc::clone(&instance.link))),
            RelayConfig::default(),
        )
        .unwrap();
        instance.broker = Some(OwnedBroker {
            process: BrokerSlot::default(),
            relay: Arc::new(Mutex::new(relay)),
            identity: (
                PipelineId::new([0x01, 0x8f, 0, 0, 0, 0, 0x70, 0, 0x80, 0, 0, 0, 0, 0, 0, 1])
                    .unwrap(),
                b"agent".to_vec(),
            ),
            write_channels: Vec::new(),
            ended: None,
            unreported: Some(ProcessSupervisorError::BrokerRevoke),
        });
        assert_eq!(
            instance.refresh(),
            Err(ProcessSupervisorError::BrokerRevoke)
        );
        assert_eq!(instance.refresh(), Ok(()));
    }

    #[cfg(unix)]
    #[test]
    fn a_poisoned_link_ends_its_host() {
        let mut instance = sleeping_instance();
        poison(&instance.link);
        assert_eq!(instance.refresh(), Err(ProcessSupervisorError::Control));
        assert_ended(&instance);
        assert_eq!(instance.refresh(), Ok(()));
    }

    #[cfg(unix)]
    #[test]
    fn a_poisoned_pump_state_ends_its_host() {
        let mut instance = sleeping_instance();
        let shared = Arc::new(PumpShared::default());
        instance.pump = Some(HostPump {
            shared: Arc::clone(&shared),
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        });
        poison(&shared.state);
        assert_eq!(instance.refresh(), Err(ProcessSupervisorError::Control));
        assert_ended(&instance);
    }

    #[cfg(unix)]
    #[test]
    fn an_exit_stops_the_pump_before_clearing_the_pending_request() {
        let mut instance = sleeping_instance();
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, link) = (Arc::clone(&stop), Arc::clone(&instance.link));
        // A stand-in pump caught mid-request: it hands one over just as it
        // is told to stop.
        let thread = thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(1));
            }
            link.lock().unwrap().pending = Some(DataPlaneRequest::ListModelTools {
                id: chief_of_staff_host_control_protocol::RequestId::new(1).unwrap(),
            });
        });
        instance.pump = Some(HostPump {
            shared: Arc::new(PumpShared::default()),
            stop,
            thread: Some(thread),
        });
        instance.hard_kill_and_reap().unwrap();
        assert!(instance.link.lock().unwrap().pending.is_none());
    }

    /// A pacer that only counts, so a pump waits for as long as the test
    /// leaves it waiting.
    #[derive(Default)]
    struct CountingPacer(AtomicU64);

    impl Pacer for CountingPacer {
        fn pause(&self, _duration: Duration) {
            self.0.fetch_add(1, Ordering::SeqCst);
            thread::yield_now();
        }
    }

    #[test]
    fn stop_ends_a_pump_that_is_waiting_for_its_frame_budget() {
        let clock: Arc<dyn MonotonicClock> = Arc::new(SystemMonotonicClock::new());
        let pacer = Arc::new(CountingPacer::default());
        let (sender, records) = mpsc::sync_channel(1);
        sender
            .send(ReaderEvent::Record {
                bytes: vec![0; 8],
                received_at_ns: 0,
            })
            .unwrap();
        let shared = Arc::new(PumpShared::default());
        let link = unconnected_link(clock);
        let task = starved_pump(&link, records, pacer.clone(), Arc::clone(&shared));
        let running = Arc::new(AtomicUsize::new(0));
        let mut pump = HostPump::start(task, &running).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while pacer.0.load(Ordering::SeqCst) < 3 {
            assert!(Instant::now() < deadline, "the pump never waited");
            thread::yield_now();
        }
        assert_eq!(shared.paced.load(Ordering::SeqCst), 1);
        pump.stop();
        assert_eq!(running.load(Ordering::SeqCst), 0, "the pump is still there");
        assert_eq!(shared.state.lock().unwrap().failure, None);
    }

    #[cfg(unix)]
    #[test]
    fn ending_a_host_releases_its_paced_pump_so_the_reader_can_finish() {
        let mut instance = sleeping_instance();
        let (sender, records) = mpsc::sync_channel(1);
        // A stand-in reader with more to deliver than the queue holds, as for
        // a host that exits while being paced.
        instance.reader = Some(thread::spawn(move || {
            for _ in 0..3 {
                let record = ReaderEvent::Record {
                    bytes: vec![0; 8],
                    received_at_ns: 0,
                };
                if sender.send(record).is_err() {
                    return;
                }
            }
        }));
        let shared = Arc::new(PumpShared::default());
        let pacer = Arc::new(CountingPacer::default());
        let task = starved_pump(&instance.link, records, pacer.clone(), Arc::clone(&shared));
        instance.pump = Some(HostPump::start(task, &Arc::new(AtomicUsize::new(0))).unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        while pacer.0.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < deadline, "the pump never waited");
            thread::yield_now();
        }
        instance.hard_kill_and_reap().unwrap();
        // The held frame was read after all (and refused, there being no
        // channel), rather than left until the pump was stopped.
        assert_eq!(
            shared.state.lock().unwrap().failure,
            Some(ProcessSupervisorError::Control)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_frame_out_of_bounds_is_refused_before_it_is_queued() {
        let mut child = Command::new("sleep")
            .arg("5")
            .stdin(Stdio::piped())
            .spawn()
            .expect("sleep runs");
        let writer = RecordWriter::start(BufWriter::new(child.stdin.take().unwrap())).unwrap();
        assert_eq!(
            writer.send(Vec::new()),
            Err(ProcessSupervisorError::Framing)
        );
        assert_eq!(
            writer.send(vec![0; MAX_RECORD_BYTES + 1]),
            Err(ProcessSupervisorError::Framing)
        );
        child.kill().unwrap();
        child.wait().unwrap();
    }
    use coding_adventures_x3dh::generate_identity_keypair;
    use std::sync::mpsc::{channel, Receiver, Sender};

    struct MemoryReader {
        receiver: Receiver<Vec<u8>>,
        pending: Vec<u8>,
        offset: usize,
    }

    impl MemoryReader {
        fn new(receiver: Receiver<Vec<u8>>) -> Self {
            Self {
                receiver,
                pending: Vec::new(),
                offset: 0,
            }
        }
    }

    impl Read for MemoryReader {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            if self.offset == self.pending.len() {
                self.pending = self
                    .receiver
                    .recv()
                    .map_err(|_| io::Error::new(io::ErrorKind::UnexpectedEof, "closed"))?;
                self.offset = 0;
            }
            let count = output.len().min(self.pending.len() - self.offset);
            output[..count].copy_from_slice(&self.pending[self.offset..self.offset + count]);
            self.offset += count;
            Ok(count)
        }
    }

    struct MemoryWriter(Sender<Vec<u8>>);

    impl Write for MemoryWriter {
        fn write(&mut self, input: &[u8]) -> io::Result<usize> {
            self.0
                .send(input.to_vec())
                .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "closed"))?;
            Ok(input.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct FailingIo;

    impl Read for FailingIo {
        fn read(&mut self, _output: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("secret read failure"))
        }
    }

    impl Write for FailingIo {
        fn write(&mut self, _input: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("secret write failure"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("secret flush failure"))
        }
    }

    #[test]
    fn framing_accepts_exact_bounded_record() {
        let mut wire = Vec::new();
        write_record(&mut wire, b"hello").unwrap();
        assert_eq!(read_record(&mut wire.as_slice()).unwrap(), b"hello");
    }

    #[test]
    fn framing_rejects_zero_oversized_and_truncated_records() {
        assert_eq!(
            read_record(&mut [0u8; 4].as_slice()),
            Err(ProcessSupervisorError::Framing)
        );
        assert_eq!(
            read_record(&mut ((MAX_RECORD_BYTES as u32 + 1).to_be_bytes()).as_slice()),
            Err(ProcessSupervisorError::Framing)
        );
        assert_eq!(
            read_record(&mut [0, 0, 0, 2, 1].as_slice()),
            Err(ProcessSupervisorError::Framing)
        );
        assert_eq!(
            write_record(&mut Vec::new(), &[]),
            Err(ProcessSupervisorError::Framing)
        );
        assert_eq!(
            write_record(&mut Vec::new(), &vec![0; MAX_RECORD_BYTES + 1]),
            Err(ProcessSupervisorError::Framing)
        );
        assert_eq!(
            write_record(&mut FailingIo, b"record"),
            Err(ProcessSupervisorError::ProcessIo)
        );
        assert_eq!(
            read_record(&mut FailingIo),
            Err(ProcessSupervisorError::ProcessIo)
        );
    }

    #[test]
    fn configuration_is_bounded_and_diagnostics_are_redacted() {
        assert_eq!(
            HostProgram::new("", std::iter::empty::<&str>()),
            Err(ProcessSupervisorError::InvalidConfiguration)
        );
        assert_eq!(
            HostProgram::new("relative-host", std::iter::empty::<&str>()),
            Err(ProcessSupervisorError::InvalidConfiguration)
        );
        let too_many = (0..=MAX_FIXED_ARGUMENTS).map(|_| "x");
        assert_eq!(
            HostProgram::new("host", too_many),
            Err(ProcessSupervisorError::InvalidConfiguration)
        );
        let executable = std::env::current_exe().unwrap();
        let program = HostProgram::new(&executable, ["secret-argument"]).unwrap();
        assert_eq!(
            ProcessSupervisorConfig::new(program.clone(), Duration::ZERO, Duration::from_secs(1)),
            Err(ProcessSupervisorError::InvalidConfiguration)
        );
        let config = ProcessSupervisorConfig::new(
            program.clone(),
            Duration::from_secs(2),
            Duration::from_secs(3),
        )
        .unwrap();
        assert_eq!(config.program(), &program);
        assert_eq!(config.bootstrap_timeout(), Duration::from_secs(2));
        assert_eq!(config.graceful_stop_timeout(), Duration::from_secs(3));
        assert_eq!(program.executable(), executable);
        assert_eq!(
            program.arguments(),
            &[std::ffi::OsStr::new("secret-argument")]
        );
        assert!(!ProcessSupervisorError::Spawn.to_string().contains("secret"));
    }

    #[test]
    fn production_sources_create_valid_values() {
        let clock = SystemMonotonicClock::new();
        let first = clock.now_ns();
        let second = clock.now_ns();
        assert!(second >= first);
        let session = UuidV7SessionIdSource.next_session().unwrap();
        assert_eq!(session.as_bytes()[6] >> 4, 7);
    }

    #[test]
    fn error_type_is_standard_error() {
        let cases = [
            (
                ProcessSupervisorError::InvalidConfiguration,
                "invalid configuration",
            ),
            (
                ProcessSupervisorError::PackageVerification,
                "package verification failed",
            ),
            (
                ProcessSupervisorError::PackageMismatch,
                "package identity mismatch",
            ),
            (
                ProcessSupervisorError::SessionGeneration,
                "session generation failed",
            ),
            (ProcessSupervisorError::Bootstrap, "secure bootstrap failed"),
            (ProcessSupervisorError::Spawn, "child spawn failed"),
            (ProcessSupervisorError::ProcessIo, "process I/O failed"),
            (
                ProcessSupervisorError::BootstrapTimeout,
                "bootstrap timed out",
            ),
            (ProcessSupervisorError::Framing, "invalid framed record"),
            (ProcessSupervisorError::Control, "host-control failure"),
            (
                ProcessSupervisorError::Terminated,
                "graceful termination requested",
            ),
            (
                ProcessSupervisorError::ActivePackageMismatch,
                "active package identity mismatch",
            ),
            (ProcessSupervisorError::HostNotFound, "host not found"),
            (ProcessSupervisorError::BrokerLaunch, "broker launch failed"),
            (
                ProcessSupervisorError::BrokerBusy,
                "previous broker still finishing",
            ),
            (
                ProcessSupervisorError::DispatchBusy,
                "previous dispatch still finishing",
            ),
            (ProcessSupervisorError::Broker, "broker ended"),
            (
                ProcessSupervisorError::ChannelsNeedBroker,
                "channels need a broker",
            ),
        ];
        for (error, suffix) in cases {
            let standard: &dyn std::error::Error = &error;
            assert_eq!(
                standard.to_string(),
                format!("process-supervisor: {suffix}")
            );
        }
    }

    #[test]
    fn child_stream_helper_completes_authenticated_lifecycle() {
        let (to_child, child_input) = channel();
        let (to_parent, parent_input) = channel();
        let mut parent_writer = MemoryWriter(to_child);
        let mut parent_reader = MemoryReader::new(parent_input);
        let child_reader = MemoryReader::new(child_input);
        let child_writer = MemoryWriter(to_parent);
        let mut session_bytes = [0u8; 16];
        session_bytes[6] = 0x70;
        session_bytes[8] = 0x80;
        session_bytes[15] = 9;
        let session = SessionId::new(session_bytes).unwrap();
        let identity = generate_identity_keypair();
        let bootstrap =
            OrchestratorBootstrap::new(&identity, HostId::new("memory-host").unwrap(), session)
                .unwrap();
        let offer = bootstrap.offer().unwrap();
        let package_hash = [23; 32];

        let child = thread::spawn(move || {
            let mut control = ChildProcessControl::bootstrap(child_reader, child_writer).unwrap();
            assert_eq!(control.session_id(), session);
            let trust = control.receive_package_trust().unwrap();
            assert_eq!(trust.key_id, "prod-memory");
            assert_eq!(trust.public_key, [19; 32]);
            assert_eq!(
                control.receive_launch_bindings().unwrap(),
                LaunchBindings::new(Vec::new(), None).unwrap()
            );
            control.ready(package_hash).unwrap();
            control.heartbeat().unwrap();
            control.receive_terminate().unwrap();
        });

        write_record(&mut parent_writer, offer.as_bytes()).unwrap();
        let hello = ClientHello::from_bytes(&read_record(&mut parent_reader).unwrap()).unwrap();
        let channel = bootstrap.accept(&hello).unwrap();
        let mut control = OrchestratorControl::new(channel, package_hash).unwrap();
        let trust = control
            .provide_package_trust(
                PackageTrust::new("prod-memory", PackageTrustType::Production, [19; 32], 3)
                    .unwrap(),
            )
            .unwrap();
        write_record(&mut parent_writer, &trust).unwrap();
        let bindings = control
            .provide_launch_bindings(LaunchBindings::new(Vec::new(), None).unwrap())
            .unwrap();
        write_record(&mut parent_writer, &bindings).unwrap();
        let ready = read_record(&mut parent_reader).unwrap();
        assert!(matches!(
            control.receive_child(&ready, 10).unwrap(),
            ChildEvent::Ready {
                received_at_ns: 10,
                ..
            }
        ));
        let heartbeat = read_record(&mut parent_reader).unwrap();
        assert_eq!(
            control.receive_child(&heartbeat, 11).unwrap(),
            ChildEvent::Heartbeat { received_at_ns: 11 }
        );
        let terminate = control.terminate().unwrap();
        write_record(&mut parent_writer, &terminate).unwrap();
        child.join().unwrap();
        assert_eq!(control.state(), ControlState::Terminating);
    }
}
