//! Deterministic D18 service-registry reconciliation.
//!
//! Cached registry observations are durable recovery hints, not process
//! authority. This crate accepts fresh evidence from an injected supervisor,
//! converges one bounded tick, and performs no I/O of its own.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use chief_of_staff_channel_crypto::ChannelId;
use chief_of_staff_service_registry::{
    DesiredState, HostEntry, HostName, HostObservation, HostRegistration, HostStatus, LoadedHost,
    QuarantineDeadline, RegistryError, RegistryListEntry, RestartLedger, RestartPolicy,
    RestartWindow, ServiceRegistry, MAX_DIAGNOSTIC_BYTES,
};
use core::fmt::{self, Display, Formatter};
use std::collections::{BTreeMap, BTreeSet};

const RESTART_COUNTER_EXHAUSTED: &str = "restart counter exhausted";
const RESTART_INTENSITY_EXCEEDED: &str = "restart intensity exceeded";

/// Validated lifecycle phase reported by the process authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupervisorPhase {
    /// The process exists but has not completed its secure bootstrap.
    Starting,
    /// The process has a live authenticated control channel and heartbeat.
    Running,
    /// The supervisor is draining or terminating the process.
    Stopping,
    /// The process exited and no longer has a live PID or channel.
    Exited {
        /// Process exit code, or `None` for a signal or unavailable status.
        exit_code: Option<i32>,
    },
}

/// A current, structurally validated observation from process authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupervisorObservation {
    /// No owned process instance exists for the registered host name.
    Absent,
    /// An owned instance exists and is bound to the supplied package hash.
    Instance(SupervisorInstance),
}

impl SupervisorObservation {
    /// Construct an absent observation.
    pub fn absent() -> Self {
        Self::Absent
    }

    /// Construct a launch that is being prepared: no process exists yet.
    ///
    /// The reconciler answers this by calling [`HostSupervisor::start`] again,
    /// for as long as the host is still wanted, which is how the launch is
    /// eventually made. A host no longer wanted is stopped instead, and
    /// nothing is ever spawned for it.
    pub fn preparing(package_hash: [u8; 32]) -> Result<Self, ObservationError> {
        SupervisorInstance::new(
            package_hash,
            SupervisorPhase::Starting,
            None,
            None,
            None,
            None,
        )
        .map(Self::Instance)
    }

    /// Construct a starting instance.
    pub fn starting(
        package_hash: [u8; 32],
        process_id: u32,
        started_at_ns: u64,
        last_heartbeat_ns: Option<u64>,
        control_channel_id: Option<ChannelId>,
    ) -> Result<Self, ObservationError> {
        SupervisorInstance::new(
            package_hash,
            SupervisorPhase::Starting,
            Some(process_id),
            Some(started_at_ns),
            last_heartbeat_ns,
            control_channel_id,
        )
        .map(Self::Instance)
    }

    /// Construct a running instance.
    pub fn running(
        package_hash: [u8; 32],
        process_id: u32,
        started_at_ns: u64,
        last_heartbeat_ns: u64,
        control_channel_id: ChannelId,
    ) -> Result<Self, ObservationError> {
        SupervisorInstance::new(
            package_hash,
            SupervisorPhase::Running,
            Some(process_id),
            Some(started_at_ns),
            Some(last_heartbeat_ns),
            Some(control_channel_id),
        )
        .map(Self::Instance)
    }

    /// Construct a stopping instance.
    pub fn stopping(
        package_hash: [u8; 32],
        process_id: u32,
        started_at_ns: u64,
        last_heartbeat_ns: Option<u64>,
        control_channel_id: Option<ChannelId>,
    ) -> Result<Self, ObservationError> {
        SupervisorInstance::new(
            package_hash,
            SupervisorPhase::Stopping,
            Some(process_id),
            Some(started_at_ns),
            last_heartbeat_ns,
            control_channel_id,
        )
        .map(Self::Instance)
    }

    /// Construct an exited instance without retaining live authority fields.
    pub fn exited(
        package_hash: [u8; 32],
        exit_code: Option<i32>,
        started_at_ns: Option<u64>,
        last_heartbeat_ns: Option<u64>,
    ) -> Result<Self, ObservationError> {
        SupervisorInstance::new(
            package_hash,
            SupervisorPhase::Exited { exit_code },
            None,
            started_at_ns,
            last_heartbeat_ns,
            None,
        )
        .map(Self::Instance)
    }
}

/// One owned process instance and its package identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupervisorInstance {
    package_hash: [u8; 32],
    phase: SupervisorPhase,
    process_id: Option<u32>,
    started_at_ns: Option<u64>,
    last_heartbeat_ns: Option<u64>,
    control_channel_id: Option<ChannelId>,
}

impl SupervisorInstance {
    fn new(
        package_hash: [u8; 32],
        phase: SupervisorPhase,
        process_id: Option<u32>,
        started_at_ns: Option<u64>,
        last_heartbeat_ns: Option<u64>,
        control_channel_id: Option<ChannelId>,
    ) -> Result<Self, ObservationError> {
        let status = match phase {
            SupervisorPhase::Starting => HostStatus::Starting,
            SupervisorPhase::Running => HostStatus::Running,
            SupervisorPhase::Stopping => HostStatus::Stopping,
            SupervisorPhase::Exited { exit_code } => HostStatus::Crashed { exit_code },
        };
        HostObservation::new(
            status,
            process_id,
            started_at_ns,
            last_heartbeat_ns,
            control_channel_id,
            // A supervisor observation is validated for shape only; the ledger
            // belongs to the durable record, not to a live process reading.
            RestartLedger::NEVER,
        )
        .map_err(ObservationError::RegistryValidation)?;
        Ok(Self {
            package_hash,
            phase,
            process_id,
            started_at_ns,
            last_heartbeat_ns,
            control_channel_id,
        })
    }

    /// Return the exact package hash used to launch this process.
    pub fn package_hash(&self) -> &[u8; 32] {
        &self.package_hash
    }

    /// Return the current authoritative lifecycle phase.
    pub fn phase(&self) -> SupervisorPhase {
        self.phase
    }

    /// Return the live process ID, when active.
    pub fn process_id(&self) -> Option<u32> {
        self.process_id
    }

    /// Return the supervisor-observed monotonic start time.
    pub fn started_at_ns(&self) -> Option<u64> {
        self.started_at_ns
    }

    /// Return the last authenticated heartbeat time.
    pub fn last_heartbeat_ns(&self) -> Option<u64> {
        self.last_heartbeat_ns
    }

    /// Return the current authenticated control-channel identifier.
    pub fn control_channel_id(&self) -> Option<ChannelId> {
        self.control_channel_id
    }
}

/// Structural failure while constructing supervisor evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObservationError {
    /// The shape violates the durable registry observation contract.
    RegistryValidation(RegistryError),
}

impl Display for ObservationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::RegistryValidation(error) => write!(formatter, "invalid observation: {error}"),
        }
    }
}

impl std::error::Error for ObservationError {}

/// Process authority injected by the runnable orchestrator.
pub trait HostSupervisor {
    /// Concrete supervisor failure type.
    ///
    /// `Display` is required because a failed host is reported as an outcome
    /// rather than raised as an error, and an outcome nobody can read says
    /// only that something went wrong.
    type Error: Display;

    /// Inspect current authority for this exact registration.
    fn inspect(
        &mut self,
        registration: &HostRegistration,
    ) -> Result<SupervisorObservation, Self::Error>;

    /// Idempotently begin one verified host launch.
    ///
    /// A supervisor need not finish the launch in one call. While `inspect`
    /// reports [`SupervisorObservation::preparing`], the reconciler calls this
    /// again each tick, and the call that completes the launch reports any
    /// failure to do so.
    fn start(&mut self, registration: &HostRegistration) -> Result<(), Self::Error>;

    /// Idempotently begin stopping the named host.
    fn stop(&mut self, host_name: &HostName) -> Result<(), Self::Error>;

    /// Whether a process is still supervised under this name and has not been
    /// reaped.
    ///
    /// By name alone, unlike `inspect`: repairing a corrupt registry record
    /// (D18R R2d) has no registration to inspect with, and must not remove the
    /// record while something is still running under it. There is no default,
    /// because a guessed `false` would orphan a process.
    fn is_active(&mut self, host_name: &HostName) -> Result<bool, Self::Error>;

    /// Whether the error `inspect` just returned for this host is its launch
    /// failing: the host was ended before it was ever ready.
    ///
    /// A supervisor whose `start` does not wait for the host learns of a
    /// failed launch only later, from `inspect`. It is still a start failure,
    /// and is reported and treated as one. The default suits a supervisor
    /// whose `start` reports every launch failure itself.
    fn launch_failed(&self, _host_name: &HostName) -> bool {
        false
    }
}

/// Validated health configuration for one reconciliation tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReconcileConfig {
    boot_id: u64,
    max_heartbeat_age_ns: u64,
    restart_window_ns: u64,
    max_restarts_per_window: u32,
}

impl ReconcileConfig {
    /// Require a non-zero maximum heartbeat age, and identify the daemon run.
    ///
    /// `boot_id` distinguishes this run of the daemon from every previous one.
    /// It is required rather than defaulted because the durable restart window
    /// records a *monotonic* timestamp, which is meaningless outside the run
    /// that took it; a shared default would make two runs' readings look
    /// comparable when they are not. Any value unique per run will do -- the
    /// daemon uses random bytes mixed with its wall-clock start time.
    ///
    /// Zero is refused. It is not a meaningful identity, it is where a caller
    /// ends up when every source of a unique value has failed -- and two runs
    /// sharing an id is precisely the condition the id exists to detect, one
    /// that produces no error and no log line, only a host wedged behind a
    /// deadline from a run that ended.
    ///
    /// The restart-intensity bound defaults to five restarts in sixty seconds.
    /// Override it with [`Self::with_restart_intensity`].
    pub fn new(boot_id: u64, max_heartbeat_age_ns: u64) -> Result<Self, ConfigError> {
        if boot_id == 0 {
            return Err(ConfigError::ZeroBootId);
        }
        if max_heartbeat_age_ns == 0 {
            return Err(ConfigError::ZeroHeartbeatAge);
        }
        Ok(Self {
            boot_id,
            max_heartbeat_age_ns,
            restart_window_ns: DEFAULT_RESTART_WINDOW_NS,
            max_restarts_per_window: DEFAULT_MAX_RESTARTS_PER_WINDOW,
        })
    }

    /// Bound how often one host may be restarted (D18R R2).
    ///
    /// A zero window or a zero count is refused rather than silently meaning
    /// "never restart". `RestartPolicy::Never` says that explicitly, and a
    /// bound that quietly overrides a host's declared policy would be a
    /// surprising way to discover it.
    pub fn with_restart_intensity(
        mut self,
        window_ns: u64,
        max_restarts: u32,
    ) -> Result<Self, ConfigError> {
        if window_ns == 0 || max_restarts == 0 {
            return Err(ConfigError::ZeroRestartIntensity);
        }
        self.restart_window_ns = window_ns;
        self.max_restarts_per_window = max_restarts;
        Ok(self)
    }

    /// Return the identifier of the daemon run this config belongs to.
    pub fn boot_id(self) -> u64 {
        self.boot_id
    }

    /// Return the maximum accepted heartbeat age.
    pub fn max_heartbeat_age_ns(self) -> u64 {
        self.max_heartbeat_age_ns
    }

    /// Return the restart-intensity window.
    pub fn restart_window_ns(self) -> u64 {
        self.restart_window_ns
    }

    /// Return the restarts permitted inside one window.
    pub fn max_restarts_per_window(self) -> u32 {
        self.max_restarts_per_window
    }
}

/// Five restarts in sixty seconds.
///
/// Enough to ride out a transient dependency coming up slowly, few enough that
/// a crash-on-startup loop is caught in a minute rather than whenever someone
/// next looks at the machine.
const DEFAULT_RESTART_WINDOW_NS: u64 = 60_000_000_000;
const DEFAULT_MAX_RESTARTS_PER_WINDOW: u32 = 5;

/// Decide the window a restart happens in, or refuse the restart.
///
/// Returns `None` when the host has already spent its whole budget inside the
/// current window; the caller quarantines rather than restarting.
///
/// A window is only usable if it belongs to *this* daemon run. `start_ns` is a
/// monotonic reading counted from daemon start, so a value written by a
/// previous run is not on the same scale as `now_ns` -- a record saved after an
/// hour of uptime looks like an hour in the future to a daemon that has just
/// started, and comparing them would either wedge the host in a window that
/// never elapses or quarantine a healthy one. A boot-id mismatch means "no
/// usable window", which starts a fresh one. That does hand a crash-looping
/// host a fresh budget whenever the daemon restarts; daemon restarts are not
/// something a supervised host gets to trigger -- see `reconcile_all`, which is
/// what makes that true -- so the trade is worth it.
///
/// The window is a fixed span that resets once it elapses, not a sliding window
/// over individual restart timestamps. A sliding window needs every restart's
/// timestamp, which is unbounded state to persist per host, and the difference
/// only shows up in how generous the boundary is.
fn next_restart_window(
    previous: Option<RestartWindow>,
    now_ns: u64,
    boot_id: u64,
    window_ns: u64,
    max_restarts: u32,
) -> Option<RestartWindow> {
    match open_window(previous, now_ns, boot_id, window_ns) {
        // An open window from this run: spend from it, or refuse.
        Some(window) => (window.restarts() < max_restarts).then(|| window.spending()),
        // No window, one from a previous daemon run, or one that has elapsed.
        // A host that crashed twice a day for a year arrives here every time,
        // which is the whole point of measuring a rate rather than a total.
        None => Some(RestartWindow::opened(boot_id, now_ns)),
    }
}

/// Return the window in force right now, if there is one.
///
/// Three things disqualify a stored window: it belongs to another daemon run,
/// it opened after `now_ns` (a clock that went backwards within one run), or it
/// has elapsed. All three mean the same thing to a caller -- start over.
fn open_window(
    previous: Option<RestartWindow>,
    now_ns: u64,
    boot_id: u64,
    window_ns: u64,
) -> Option<RestartWindow> {
    previous.filter(|window| {
        window.boot_id() == boot_id
            && window.start_ns() <= now_ns
            && now_ns - window.start_ns() < window_ns
    })
}

/// Invalid reconciliation configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// A zero heartbeat age would make every non-future heartbeat ambiguous.
    ZeroHeartbeatAge,
    /// A zero boot id is what a caller lands on when every source of a unique
    /// value failed, so it is refused rather than shared between runs.
    ZeroBootId,
    /// A zero restart window or count would silently mean "never restart",
    /// overriding every host's declared policy.
    ZeroRestartIntensity,
}

impl Display for ConfigError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ZeroHeartbeatAge => "maximum heartbeat age must be non-zero",
            Self::ZeroBootId => "boot id must be non-zero",
            Self::ZeroRestartIntensity => "restart window and count must both be non-zero",
        })
    }
}

impl std::error::Error for ConfigError {}

/// Stable action performed for one registry entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconcileAction {
    /// Only the durable observation was refreshed or already matched.
    Observed,
    /// One start mutation was claimed and issued.
    Started,
    /// One stop mutation was claimed and issued.
    Stopped,
    /// Restart policy or quarantine intentionally suppressed a mutation.
    Deferred,
    /// This host could not be reconciled. The rest of the tick continued.
    ///
    /// A host is a thing that can fail. Reporting that as an outcome rather
    /// than as an error is what keeps one host's failure from being every
    /// host's -- see `reconcile_all`.
    Failed,
}

/// Which part of reconciling a host failed.
///
/// A small closed vocabulary: an observer uses it to tell "the same failure
/// again" from "something new went wrong" without comparing message text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureClass {
    /// The supervisor could not report on the host.
    Inspect,
    /// The supervisor could not launch the host. Charged to the R2 ledger.
    Start,
    /// The supervisor could not stop the host.
    Stop,
    /// The supervisor's evidence was from the future.
    FutureObservation,
    /// The durable registry refused a read or a write.
    Registry,
    /// The host's registry record could not be decoded.
    CorruptRecord,
}

impl Display for FailureClass {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Inspect => "inspect",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::FutureObservation => "future-observation",
            Self::Registry => "registry",
            Self::CorruptRecord => "corrupt-record",
        })
    }
}

/// Outcome for one host in a full reconciliation tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostReconcileOutcome {
    host_name: HostName,
    action: ReconcileAction,
    status: Option<HostStatus>,
    failure: Option<String>,
    cause: Option<(FailureClass, String)>,
}

impl HostReconcileOutcome {
    fn new(host_name: HostName, action: ReconcileAction, status: HostStatus) -> Self {
        Self {
            host_name,
            action,
            status: Some(status),
            failure: None,
            cause: None,
        }
    }

    fn failed(
        host_name: HostName,
        status: HostStatus,
        failure: String,
        class: FailureClass,
        cause: &str,
    ) -> Self {
        Self {
            host_name,
            action: ReconcileAction::Failed,
            status: Some(status),
            failure: Some(failure),
            cause: Some((class, bounded_cause(cause))),
        }
    }

    /// Outcome for a record that could not be decoded.
    ///
    /// No status: the stored status is precisely what could not be read, and
    /// reporting a guess would assert something about a host we know nothing
    /// about.
    fn corrupt(host_name: HostName, diagnostic: &str) -> Self {
        let failure = format!("registry record for {host_name} is unreadable: {diagnostic}");
        Self {
            host_name,
            action: ReconcileAction::Failed,
            status: None,
            failure: Some(failure),
            cause: Some((FailureClass::CorruptRecord, bounded_cause(diagnostic))),
        }
    }

    /// Return the reconciled host name.
    pub fn host_name(&self) -> &HostName {
        &self.host_name
    }

    /// Return the bounded action performed during this tick.
    pub fn action(&self) -> ReconcileAction {
        self.action
    }

    /// Return the durable status after the tick.
    ///
    /// For a [`ReconcileAction::Failed`] outcome this is still the stored
    /// status, not the status from before the tick. A failure does not mean
    /// nothing was written: a start that fails has already claimed its
    /// transition and then recorded the crash, so two writes happened before
    /// the error surfaced, and reporting the earlier status would contradict
    /// the record for exactly the hosts an operator is looking at.
    ///
    /// One exception, and it is the fallback rather than the rule: if the
    /// re-read needed to establish that status itself fails, this is the
    /// pre-tick status, because there is nothing better to say.
    ///
    /// `None` when the host's registry record could not be decoded: there is
    /// no stored status to report (D18R R2a).
    pub fn status(&self) -> Option<&HostStatus> {
        self.status.as_ref()
    }

    /// Return why this host could not be reconciled, if it could not be.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Return the class of the failure, if there was one.
    pub fn failure_class(&self) -> Option<FailureClass> {
        self.cause.as_ref().map(|(class, _)| *class)
    }

    /// Return the underlying reason without the host name, safe to log.
    ///
    /// At most [`MAX_DIAGNOSTIC_BYTES`] long and free of control characters.
    /// The host and class are separate accessors, so none of the bound is
    /// spent repeating them.
    pub fn diagnostic(&self) -> Option<&str> {
        self.cause.as_ref().map(|(_, cause)| cause.as_str())
    }
}

/// Stable host-name-ordered outcomes for one full registry pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconcileReport {
    outcomes: Vec<HostReconcileOutcome>,
    unreadable: Vec<UnreadableRecord>,
    backed_off: Vec<HostName>,
}

/// A registry record whose key is itself unusable, so it cannot be attributed
/// to any host and has no [`HostReconcileOutcome`].
///
/// It is reported rather than dropped: a record that vanished from the report
/// would look exactly like a record that was never there. The diagnostic is a
/// bounded fixed phrase; neither the key nor the body is echoed, because both
/// are whatever the corruption left behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableRecord {
    diagnostic: String,
}

impl UnreadableRecord {
    /// Why the record could not be attributed to a host.
    pub fn diagnostic(&self) -> &str {
        &self.diagnostic
    }
}

impl ReconcileReport {
    /// Construct the report produced by reconciling an empty registry.
    pub fn empty() -> Self {
        Self {
            outcomes: Vec::new(),
            unreadable: Vec::new(),
            backed_off: Vec::new(),
        }
    }

    /// Borrow every per-host outcome in registry order.
    pub fn outcomes(&self) -> &[HostReconcileOutcome] {
        &self.outcomes
    }

    /// Borrow the records whose key was unusable, so they have no host.
    ///
    /// Always check this beside [`Self::outcomes`]: an empty outcomes list with
    /// a non-empty one here means the registry is damaged, not empty.
    pub fn unreadable_records(&self) -> &[UnreadableRecord] {
        &self.unreadable
    }

    /// Borrow the hosts this tick skipped because they keep failing.
    ///
    /// They have no outcome: nothing was inspected or changed. Listing them
    /// keeps a skipped host from reading as recovered or deregistered.
    pub fn backed_off(&self) -> &[HostName] {
        &self.backed_off
    }
}

/// Operation name attached to a supervisor failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupervisorOperation {
    /// Inspect live process authority.
    Inspect,
    /// Begin a host launch.
    Start,
    /// Begin host termination.
    Stop,
}

impl Display for SupervisorOperation {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inspect => formatter.write_str("inspect"),
            Self::Start => formatter.write_str("start"),
            Self::Stop => formatter.write_str("stop"),
        }
    }
}

/// Explicit reconciliation failure.
#[derive(Debug)]
pub enum ReconcileError<E> {
    /// Durable registry read or CAS failure.
    Registry(RegistryError),
    /// Current supervisor evidence contains a future timestamp.
    FutureObservation {
        /// Host whose observation is later than the caller-provided clock.
        host_name: HostName,
    },
    /// An injected supervisor operation failed.
    Supervisor {
        /// Host whose operation failed.
        host_name: HostName,
        /// Failed operation.
        operation: SupervisorOperation,
        /// Original supervisor error.
        source: E,
    },
}

impl<E: Display> Display for ReconcileError<E> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Registry(error) => write!(formatter, "registry reconciliation failed: {error}"),
            Self::FutureObservation { host_name } => {
                write!(
                    formatter,
                    "supervisor observation is in the future: {host_name}"
                )
            }
            Self::Supervisor {
                host_name,
                operation,
                source,
            } => write!(
                formatter,
                "supervisor {operation} failed for {host_name}: {source}"
            ),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for ReconcileError<E> {}

impl<E> From<RegistryError> for ReconcileError<E> {
    fn from(error: RegistryError) -> Self {
        Self::Registry(error)
    }
}

/// Consecutive failures a host is allowed at the full tick rate.
///
/// A host that trips once or twice is usually a transient: a broker still
/// finishing, a CAS race with an operator.
const BACKOFF_THRESHOLD: u32 = 3;

/// The longest a failing host is skipped: five minutes at a five-second tick.
///
/// It is also how long an exit or fault in a backed-off host can go unnoticed,
/// which is why it is not longer.
const MAX_BACKOFF_TICKS: u32 = 60;

/// One host's run of consecutive failures.
#[derive(Debug)]
struct HostBackoff {
    /// The registration that failed. A different one deserves a fresh try.
    registration: HostRegistration,
    failures: u32,
    skip: u32,
}

/// Per-host memory of repeated failures (D18R R2c).
///
/// The reconciler is stateless and built afresh for every tick, so the caller
/// owns this and passes it in. It counts scheduled ticks rather than reading a
/// clock: "double from one tick up to a maximum" then scales with whatever
/// interval the daemon was configured with, and there is no time to get wrong.
///
/// Backoff lives here, not in the scheduler, because only the walk can skip one
/// host and only the walk knows the two things that exempt a host: its desired
/// state and its durable status.
///
/// ```text
/// failures: 1  2  3  4  5  6   7   8+
/// skips:    0  0  1  2  4  8  16  32, then 60
/// ```
#[derive(Debug, Default)]
pub struct FailureBackoff {
    hosts: BTreeMap<HostName, HostBackoff>,
}

impl FailureBackoff {
    /// Forget one host, so the next tick attempts it.
    pub fn forget(&mut self, host_name: &HostName) {
        self.hosts.remove(host_name);
    }

    /// Forget every host.
    pub fn clear(&mut self) {
        self.hosts.clear();
    }

    /// Spend one skipped tick for this host, or say it is due.
    fn should_skip(&mut self, entry: &HostEntry) -> bool {
        let registration = entry.registration();
        let host_name = registration.host_name();
        // Two hosts are never delayed. One the operator wants stopped: that
        // request must not wait out a backoff earned while it was running.
        // One in quarantine: stopping it is containment.
        if entry.desired_state() == DesiredState::Stopped
            || matches!(entry.observation().status(), HostStatus::Quarantined { .. })
            || self
                .hosts
                .get(host_name)
                .is_some_and(|host| &host.registration != registration)
        {
            self.hosts.remove(host_name);
            return false;
        }
        match self.hosts.get_mut(host_name) {
            Some(host) if host.skip > 0 => {
                host.skip -= 1;
                true
            }
            _ => false,
        }
    }

    fn record_failure(&mut self, registration: HostRegistration, class: FailureClass) {
        // A failed start is already charged to the R2 restart ledger. Spacing
        // starts out here would slide them past the intensity window, so a
        // crash-on-launch host would never be quarantined. A failed stop is
        // containment (a stale or wrong-package host still running), and
        // skipping it would also skip the inspect that reaps and kills.
        if matches!(class, FailureClass::Start | FailureClass::Stop) {
            self.forget(registration.host_name());
            return;
        }
        let host = self
            .hosts
            .entry(registration.host_name().clone())
            .or_insert(HostBackoff {
                registration,
                failures: 0,
                skip: 0,
            });
        host.failures = host.failures.saturating_add(1);
        if let Some(doublings) = host.failures.checked_sub(BACKOFF_THRESHOLD) {
            host.skip = 1_u32
                .checked_shl(doublings)
                .map_or(MAX_BACKOFF_TICKS, |ticks| ticks.min(MAX_BACKOFF_TICKS));
        }
    }

    /// Drop hosts the registry no longer lists, so the map stays bounded.
    fn retain(&mut self, listed: &BTreeSet<HostName>) {
        self.hosts.retain(|host_name, _| listed.contains(host_name));
    }
}

/// Stateless registry-to-supervisor reconciliation kernel.
pub struct ServiceReconciler<'a> {
    registry: ServiceRegistry<'a>,
    config: ReconcileConfig,
}

impl<'a> ServiceReconciler<'a> {
    /// Bind a registry handle and validated health configuration.
    pub fn new(registry: ServiceRegistry<'a>, config: ReconcileConfig) -> Self {
        Self { registry, config }
    }

    /// Reconcile every registered host in stable host-name order.
    pub fn reconcile_all<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        now_ns: u64,
    ) -> Result<ReconcileReport, ReconcileError<S::Error>> {
        self.walk(supervisor, now_ns, None)
    }

    /// The scheduled form of [`Self::reconcile_all`]: skip hosts that keep
    /// failing, as D18R R2c describes.
    pub fn reconcile_due<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        now_ns: u64,
        backoff: &mut FailureBackoff,
    ) -> Result<ReconcileReport, ReconcileError<S::Error>> {
        self.walk(supervisor, now_ns, Some(backoff))
    }

    fn walk<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        now_ns: u64,
        mut backoff: Option<&mut FailureBackoff>,
    ) -> Result<ReconcileReport, ReconcileError<S::Error>> {
        // Per-record listing, not the strict `list`: one undecodable record must
        // not stop the daemon from coming up (D18R R2a, #12137). Only a
        // store-wide failure ends the tick.
        let entries = self.registry.list_entries()?;
        let mut outcomes = Vec::with_capacity(entries.len());
        let mut unreadable = Vec::new();
        let mut backed_off = Vec::new();
        let mut listed = BTreeSet::new();
        for entry in entries {
            let host = match entry {
                RegistryListEntry::Loaded(host) => *host,
                // Desired state is unknown, and unknown means hands off: we
                // never start or stop on a record we could not read, and do
                // not even ask the supervisor. A process already running is
                // left running.
                RegistryListEntry::Corrupt(corrupt) => {
                    match corrupt.host_name() {
                        Some(name) => outcomes.push(HostReconcileOutcome::corrupt(
                            name.clone(),
                            corrupt.diagnostic(),
                        )),
                        None => unreadable.push(UnreadableRecord {
                            diagnostic: corrupt.diagnostic().to_string(),
                        }),
                    }
                    continue;
                }
            };
            // Capture the identity before the host is moved, so a failure can
            // still be attributed.
            let host_name = host.entry().registration().host_name().clone();
            let status = host.entry().observation().status().clone();
            listed.insert(host_name.clone());
            if let Some(backoff) = backoff.as_deref_mut() {
                if backoff.should_skip(host.entry()) {
                    backed_off.push(host_name);
                    continue;
                }
            }
            let registration = host.entry().registration().clone();
            match self.reconcile_one(supervisor, host, now_ns) {
                Ok(outcome) => {
                    if let Some(backoff) = backoff.as_deref_mut() {
                        backoff.forget(&host_name);
                    }
                    outcomes.push(outcome);
                }
                Err(error) => {
                    // Re-read only when a write could have landed. A failed
                    // start has already written its claim and then its crash
                    // record, so the status this host had when the walk reached
                    // it is not the status it has now.
                    //
                    // Not on every failure, though. `load` re-initialises the
                    // backend, which for the filesystem backend the daemon
                    // actually uses means reading every record under the state
                    // directory -- around half a second on an 8 MB one. A
                    // failing `inspect` writes nothing and costs an attacker
                    // nothing, so re-reading there would let one host buy a
                    // full state-directory scan every tick, and this walk is
                    // serial across all hosts. For the paths that write
                    // nothing, the status we came in with is already exact.
                    let status = if wrote_before_failing(&error) {
                        self.registry
                            .load(&host_name)
                            .ok()
                            .flatten()
                            .map_or(status, |reloaded| {
                                reloaded.entry().observation().status().clone()
                            })
                    } else {
                        status
                    };
                    let (class, cause) = classify(&error);
                    if let Some(backoff) = backoff.as_deref_mut() {
                        backoff.record_failure(registration, class);
                    }
                    outcomes.push(HostReconcileOutcome::failed(
                        host_name,
                        status,
                        error.to_string(),
                        class,
                        &cause,
                    ));
                }
            }
        }
        if let Some(backoff) = backoff {
            backoff.retain(&listed);
        }
        Ok(ReconcileReport {
            outcomes,
            unreadable,
            backed_off,
        })
    }

    fn reconcile_one<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        loaded: LoadedHost,
        now_ns: u64,
    ) -> Result<HostReconcileOutcome, ReconcileError<S::Error>> {
        let registration = loaded.entry().registration();
        let host_name = registration.host_name().clone();
        let observed = match supervisor.inspect(registration) {
            Ok(observed) => observed,
            Err(source) => {
                let operation = if supervisor.launch_failed(&host_name) {
                    SupervisorOperation::Start
                } else {
                    SupervisorOperation::Inspect
                };
                return Err(ReconcileError::Supervisor {
                    host_name,
                    operation,
                    source,
                });
            }
        };
        validate_time(
            &host_name,
            &observed,
            now_ns,
            self.config.max_heartbeat_age_ns,
        )?;
        match loaded.entry().desired_state() {
            DesiredState::Stopped => self.reconcile_stopped(supervisor, loaded, observed, now_ns),
            DesiredState::Running => self.reconcile_running(supervisor, loaded, observed, now_ns),
        }
    }

    fn reconcile_stopped<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        loaded: LoadedHost,
        observed: SupervisorObservation,
        _now_ns: u64,
    ) -> Result<HostReconcileOutcome, ReconcileError<S::Error>> {
        match observed {
            SupervisorObservation::Absent => self.persist_status(
                &loaded,
                inactive_observation(loaded.entry().observation(), HostStatus::Stopped, None)?,
                ReconcileAction::Observed,
            ),
            SupervisorObservation::Instance(instance)
                if matches!(instance.phase(), SupervisorPhase::Exited { .. }) =>
            {
                self.persist_status(
                    &loaded,
                    inactive_observation(
                        loaded.entry().observation(),
                        HostStatus::Stopped,
                        Some(&instance),
                    )?,
                    ReconcileAction::Observed,
                )
            }
            SupervisorObservation::Instance(instance) => {
                self.stop_instance(supervisor, loaded, &instance, HostStatus::Stopping)
            }
        }
    }

    fn reconcile_running<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        loaded: LoadedHost,
        observed: SupervisorObservation,
        now_ns: u64,
    ) -> Result<HostReconcileOutcome, ReconcileError<S::Error>> {
        if let HostStatus::Quarantined { until, reason } = loaded.entry().observation().status() {
            if !until.has_elapsed(self.config.boot_id(), now_ns) {
                let status = HostStatus::Quarantined {
                    until: *until,
                    reason: reason.clone(),
                };
                return match observed {
                    SupervisorObservation::Instance(instance)
                        if !matches!(instance.phase(), SupervisorPhase::Exited { .. }) =>
                    {
                        self.stop_instance(supervisor, loaded, &instance, status)
                    }
                    _ => self.persist_status(
                        &loaded,
                        inactive_observation(loaded.entry().observation(), status, None)?,
                        ReconcileAction::Deferred,
                    ),
                };
            }
        }
        match observed {
            SupervisorObservation::Absent => {
                if should_start_absent(loaded.entry(), self.config.boot_id(), now_ns) {
                    self.start_instance(supervisor, loaded, now_ns, false)
                } else {
                    let status = deferred_status(
                        loaded.entry().observation(),
                        self.config.boot_id(),
                        now_ns,
                    );
                    self.persist_status(
                        &loaded,
                        inactive_observation(loaded.entry().observation(), status, None)?,
                        ReconcileAction::Deferred,
                    )
                }
            }
            SupervisorObservation::Instance(instance)
                if instance.package_hash() != loaded.entry().registration().package_hash() =>
            {
                if matches!(instance.phase(), SupervisorPhase::Exited { .. }) {
                    self.start_instance(supervisor, loaded, now_ns, true)
                } else {
                    self.stop_instance(supervisor, loaded, &instance, HostStatus::Restarting)
                }
            }
            SupervisorObservation::Instance(instance) => match instance.phase() {
                // No process yet: ask the supervisor to carry on. Reached
                // only for a host that is wanted and not in quarantine.
                SupervisorPhase::Starting if instance.process_id().is_none() => {
                    self.continue_launch(supervisor, loaded)
                }
                SupervisorPhase::Starting => self.persist_instance(
                    &loaded,
                    &instance,
                    HostStatus::Starting,
                    ReconcileAction::Observed,
                ),
                SupervisorPhase::Stopping => {
                    // A supervisor may take more than one tick to stop a
                    // host. A stop issued so that the host would be
                    // relaunched must keep saying so until it has exited,
                    // or a clean exit would leave it down (see below).
                    let status = if stopped_for_relaunch(loaded.entry()) {
                        HostStatus::Restarting
                    } else {
                        HostStatus::Stopping
                    };
                    self.persist_instance(&loaded, &instance, status, ReconcileAction::Deferred)
                }
                SupervisorPhase::Running => {
                    let heartbeat = instance
                        .last_heartbeat_ns()
                        .expect("running observation validation requires a heartbeat");
                    if now_ns.saturating_sub(heartbeat) > self.config.max_heartbeat_age_ns {
                        if restart_after_failure(loaded.entry().registration().restart_policy()) {
                            self.stop_instance(
                                supervisor,
                                loaded,
                                &instance,
                                HostStatus::Restarting,
                            )
                        } else {
                            self.stop_instance(supervisor, loaded, &instance, HostStatus::Stopping)
                        }
                    } else {
                        self.persist_instance(
                            &loaded,
                            &instance,
                            HostStatus::Running,
                            ReconcileAction::Observed,
                        )
                    }
                }
                SupervisorPhase::Exited { exit_code } => {
                    // `Restarting` with a process still recorded is the marker
                    // `stop_instance` wrote when it stopped this host *so that
                    // it would be relaunched* (a stale heartbeat, D18R R2b).
                    // A host that honours Terminate exits with code 0, which
                    // `restart_after_exit` reads as a deliberate exit under
                    // `on-failure`, stranding a host whose desired state is
                    // still Running. The exit was our own doing, so relaunch
                    // whatever the code. `start_instance` still charges the
                    // restart budget, once, here. `start_instance` also writes
                    // `Restarting`, but with no process, so it is not mistaken
                    // for this.
                    if stopped_for_relaunch(loaded.entry())
                        || restart_after_exit(
                            loaded.entry().registration().restart_policy(),
                            exit_code,
                        )
                    {
                        self.start_instance(supervisor, loaded, now_ns, true)
                    } else {
                        let status = if exit_code == Some(0) {
                            HostStatus::Stopped
                        } else {
                            HostStatus::Crashed { exit_code }
                        };
                        self.persist_status(
                            &loaded,
                            inactive_observation(
                                loaded.entry().observation(),
                                status,
                                Some(&instance),
                            )?,
                            ReconcileAction::Deferred,
                        )
                    }
                }
            },
        }
    }

    /// Quarantine a host that has spent its restart budget.
    ///
    /// The deadline is stamped with this daemon run, because it is a monotonic
    /// reading and means nothing to the next run. Without the stamp, a
    /// sixty-second quarantine written by a daemon that had been up for a month
    /// decodes as a deadline a month away, and the host stays down for the
    /// previous run's entire uptime -- a rate limit silently promoted to a
    /// death sentence, on a schedule the crash-looping host chose.
    fn quarantine_for_intensity<E>(
        &self,
        loaded: &LoadedHost,
        now_ns: u64,
    ) -> Result<HostReconcileOutcome, ReconcileError<E>> {
        let previous = loaded.entry().observation();
        let quarantined = HostObservation::new(
            HostStatus::Quarantined {
                until: QuarantineDeadline::Until {
                    boot_id: self.config.boot_id(),
                    ns: now_ns.saturating_add(self.config.restart_window_ns()),
                },
                reason: RESTART_INTENSITY_EXCEEDED.to_string(),
            },
            None,
            previous.started_at_ns(),
            previous.last_heartbeat_ns(),
            None,
            previous.restarts(),
        )?;
        self.persist_status(loaded, quarantined, ReconcileAction::Deferred)
    }

    /// Quarantine a host whose lifetime restart counter has run out.
    ///
    /// Permanent, and deliberately so: unlike the intensity window this does
    /// not resolve by waiting, and an operator has to look at it.
    fn quarantine_for_exhaustion<E>(
        &self,
        loaded: &LoadedHost,
    ) -> Result<HostReconcileOutcome, ReconcileError<E>> {
        let previous = loaded.entry().observation();
        let quarantined = HostObservation::new(
            HostStatus::Quarantined {
                until: QuarantineDeadline::Permanent,
                reason: RESTART_COUNTER_EXHAUSTED.to_string(),
            },
            None,
            previous.started_at_ns(),
            previous.last_heartbeat_ns(),
            None,
            previous.restarts(),
        )?;
        self.persist_status(loaded, quarantined, ReconcileAction::Deferred)
    }

    fn start_instance<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        loaded: LoadedHost,
        now_ns: u64,
        observed_previous_attempt: bool,
    ) -> Result<HostReconcileOutcome, ReconcileError<S::Error>> {
        let previous = loaded.entry().observation();
        // Both arms require the claim to be unfulfilled -- no process recorded
        // against it. `Starting` *with* a pid is not an unclaimed launch, it is
        // a live process seen in bootstrap; treating it as a first launch let a
        // host that had already run take free, uncounted starts every time it
        // vanished mid-bootstrap. The `Restarting` arm always had this guard.
        let retrying_claim = !observed_previous_attempt
            && previous.process_id().is_none()
            && matches!(
                previous.status(),
                HostStatus::Starting | HostStatus::Restarting
            );
        // Note what is *not* here: a separate, cheaper path for retrying a
        // restart claim. There was one, and it charged nothing to the window,
        // so a host that could keep inspecting as absent restarted without
        // limit while `restarts_in_window` sat at 1. A retried restart is a
        // restart. Charging one twice costs a crash-looping host a little of
        // its budget; charging it zero times costs the bound.
        let restarting = if retrying_claim {
            matches!(previous.status(), HostStatus::Restarting)
        } else {
            observed_previous_attempt || has_previous_attempt(previous)
        };
        // Every branch below produces the whole restart ledger, never a piece
        // of it. That is the shape of the bug this replaced: the window used to
        // be a separate builder call, so the restart path set it and every
        // other write silently dropped it, and a host that stayed up for one
        // tick between crashes was never counted at all.
        // A retried claim is charged whether it was a launch or a restart. The
        // earlier version exempted launch retries on the reasoning that a host
        // which has never run has not restarted -- true, and beside the point:
        // `Starting` with no process id rewrites itself to `Starting` with no
        // process id, so the exemption was a fixed point. A host whose first
        // launch never materialised took a start every tick, forever, counted
        // against nothing. That is the exact failure this rule exists to stop,
        // and the README's own opening sentence describes it.
        //
        // The genuine first launch is still free: it arrives from `Stopped` or
        // from no record at all, not from a claim.
        let restarts = if restarting || retrying_claim {
            // The bound goes here, beside the lifetime counter and before it is
            // spent, because this is the single point every restart passes
            // through -- exited hosts, stale-heartbeat hosts, claim retries,
            // and the absent-host backoff path all reach `start_instance`.
            //
            // Quarantine rather than an error: `reconcile_all` walks every host
            // per tick, so a per-host failure raised out of that walk would
            // take every other host down with it, and an agent that can crash
            // itself on demand could disable supervision for the whole
            // deployment. Quarantine is per host, durable, and already
            // understood by the rest of this file.
            let Some(window) = next_restart_window(
                previous.restarts().window(),
                now_ns,
                self.config.boot_id(),
                self.config.restart_window_ns(),
                self.config.max_restarts_per_window(),
            ) else {
                return self.quarantine_for_intensity(&loaded, now_ns);
            };
            match previous.restart_count().checked_add(1) {
                Some(count) => RestartLedger::new(count, Some(now_ns), Some(window))?,
                None => return self.quarantine_for_exhaustion(&loaded),
            }
        } else {
            previous.restarts()
        };
        let transition = HostObservation::new(
            if restarting {
                HostStatus::Restarting
            } else {
                HostStatus::Starting
            },
            None,
            None,
            None,
            None,
            restarts,
        )?;
        let claimed = self.replace_observation(&loaded, transition)?;
        self.launch(supervisor, &claimed, ReconcileAction::Started)
    }

    /// Carry on with a launch already claimed and charged. The record is left
    /// as the claim wrote it, so nothing is charged twice.
    fn continue_launch<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        claimed: LoadedHost,
    ) -> Result<HostReconcileOutcome, ReconcileError<S::Error>> {
        self.launch(supervisor, &claimed, ReconcileAction::Observed)
    }

    /// Call `start` for a claimed launch, recording a failure against it.
    fn launch<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        claimed: &LoadedHost,
        action: ReconcileAction,
    ) -> Result<HostReconcileOutcome, ReconcileError<S::Error>> {
        let registration = claimed.entry().registration();
        let host_name = registration.host_name().clone();
        if let Err(source) = supervisor.start(registration) {
            // Carries the ledger: a start attempt that failed is a restart
            // attempt spent, and dropping the window here would hand a host
            // that reliably breaks its own bootstrap an unbounded supply of
            // them.
            let failed = HostObservation::new(
                HostStatus::Crashed { exit_code: None },
                None,
                None,
                None,
                None,
                claimed.entry().observation().restarts(),
            )
            .expect("reconciler constructs a valid inactive failure");
            let _ = self.replace_observation::<S::Error>(claimed, failed);
            return Err(ReconcileError::Supervisor {
                host_name,
                operation: SupervisorOperation::Start,
                source,
            });
        }
        Ok(HostReconcileOutcome::new(
            host_name,
            action,
            claimed.entry().observation().status().clone(),
        ))
    }

    fn stop_instance<S: HostSupervisor>(
        &self,
        supervisor: &mut S,
        loaded: LoadedHost,
        instance: &SupervisorInstance,
        transition_status: HostStatus,
    ) -> Result<HostReconcileOutcome, ReconcileError<S::Error>> {
        let preserve_transition_on_failure =
            matches!(transition_status, HostStatus::Quarantined { .. });
        let transition = if preserve_transition_on_failure {
            inactive_observation(loaded.entry().observation(), transition_status, None)?
        } else {
            instance_observation(loaded.entry().observation(), instance, transition_status)?
        };
        let claimed = self.replace_observation(&loaded, transition)?;
        let host_name = claimed.entry().registration().host_name().clone();
        if let Err(source) = supervisor.stop(&host_name) {
            if !preserve_transition_on_failure {
                let restored = phase_observation(loaded.entry().observation(), instance)
                    .expect("validated supervisor evidence maps to a registry observation");
                let _ = self.replace_observation::<S::Error>(&claimed, restored);
            }
            return Err(ReconcileError::Supervisor {
                host_name,
                operation: SupervisorOperation::Stop,
                source,
            });
        }
        Ok(HostReconcileOutcome::new(
            host_name,
            ReconcileAction::Stopped,
            claimed.entry().observation().status().clone(),
        ))
    }

    fn persist_instance<E>(
        &self,
        loaded: &LoadedHost,
        instance: &SupervisorInstance,
        status: HostStatus,
        action: ReconcileAction,
    ) -> Result<HostReconcileOutcome, ReconcileError<E>> {
        self.persist_status(
            loaded,
            instance_observation(loaded.entry().observation(), instance, status)?,
            action,
        )
    }

    fn persist_status<E>(
        &self,
        loaded: &LoadedHost,
        observation: HostObservation,
        action: ReconcileAction,
    ) -> Result<HostReconcileOutcome, ReconcileError<E>> {
        let host_name = loaded.entry().registration().host_name().clone();
        let status = observation.status().clone();
        if loaded.entry().observation() != &observation {
            self.replace_observation(loaded, observation)?;
        }
        Ok(HostReconcileOutcome::new(host_name, action, status))
    }

    fn replace_observation<E>(
        &self,
        loaded: &LoadedHost,
        observation: HostObservation,
    ) -> Result<LoadedHost, ReconcileError<E>> {
        let replacement = loaded.entry().clone().with_observation(observation);
        self.registry
            .update(loaded, &replacement)
            .map_err(ReconcileError::Registry)
    }
}

/// Reject an observation from the future: a clock that went backwards, or a
/// reading from another run.
///
/// The start time must not be after `now_ns`. A liveness reading may be a
/// little later: `now_ns` is sampled once for the whole tick, but a host's
/// request pump runs concurrently with it and stamps each frame as it
/// arrives (and reports "now" while a request is in flight). So a heartbeat
/// is accepted up to `heartbeat_slack_ns` ahead of `now_ns` (one maximum
/// heartbeat age); more than that is still a `FutureObservation`.
fn validate_time<E>(
    host_name: &HostName,
    observed: &SupervisorObservation,
    now_ns: u64,
    heartbeat_slack_ns: u64,
) -> Result<(), ReconcileError<E>> {
    let SupervisorObservation::Instance(instance) = observed else {
        return Ok(());
    };
    if instance.started_at_ns().is_some_and(|time| time > now_ns)
        || instance
            .last_heartbeat_ns()
            .is_some_and(|time| time > now_ns.saturating_add(heartbeat_slack_ns))
    {
        return Err(ReconcileError::FutureObservation {
            host_name: host_name.clone(),
        });
    }
    Ok(())
}

/// Whether this record says the reconciler stopped the host in order to
/// launch it again: `Restarting` with the stopped process still recorded.
fn stopped_for_relaunch(entry: &HostEntry) -> bool {
    matches!(entry.observation().status(), HostStatus::Restarting)
        && entry.observation().process_id().is_some()
}

fn should_start_absent(entry: &HostEntry, boot_id: u64, now_ns: u64) -> bool {
    let observation = entry.observation();
    match observation.status() {
        HostStatus::Starting | HostStatus::Restarting => true,
        HostStatus::Running | HostStatus::Crashed { .. } => {
            restart_after_failure(entry.registration().restart_policy())
        }
        HostStatus::Stopping => entry.registration().restart_policy() != RestartPolicy::Never,
        HostStatus::Stopped => {
            observation.started_at_ns().is_none()
                || entry.registration().restart_policy() == RestartPolicy::Always
        }
        HostStatus::Quarantined { until, .. } => {
            until.has_elapsed(boot_id, now_ns)
                && entry.registration().restart_policy() != RestartPolicy::Never
        }
    }
}

fn deferred_status(observation: &HostObservation, boot_id: u64, now_ns: u64) -> HostStatus {
    match observation.status() {
        HostStatus::Quarantined { until, reason } if !until.has_elapsed(boot_id, now_ns) => {
            HostStatus::Quarantined {
                until: *until,
                reason: reason.clone(),
            }
        }
        HostStatus::Crashed { exit_code } => HostStatus::Crashed {
            exit_code: *exit_code,
        },
        HostStatus::Running => HostStatus::Crashed { exit_code: None },
        _ => HostStatus::Stopped,
    }
}

/// Split a per-host failure into its class and its bare reason.
fn classify<E: Display>(error: &ReconcileError<E>) -> (FailureClass, String) {
    match error {
        ReconcileError::Registry(error) => (FailureClass::Registry, error.to_string()),
        ReconcileError::FutureObservation { .. } => (
            FailureClass::FutureObservation,
            "supervisor observation is in the future".to_string(),
        ),
        ReconcileError::Supervisor {
            operation, source, ..
        } => (
            match operation {
                SupervisorOperation::Inspect => FailureClass::Inspect,
                SupervisorOperation::Start => FailureClass::Start,
                SupervisorOperation::Stop => FailureClass::Stop,
            },
            source.to_string(),
        ),
    }
}

/// Make a reason safe to hand to a log or an operator's terminal: no control characters (a newline would
/// let it forge a second line), and at most [`MAX_DIAGNOSTIC_BYTES`], cut on a
/// character boundary.
pub fn bounded_cause(cause: &str) -> String {
    let mut bounded = String::new();
    for character in cause.chars() {
        // Besides the controls: the two Unicode line separators, and the
        // bidirectional overrides that make a line read as something else.
        let character = if character.is_control()
            || matches!(
                character,
                '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            ) {
            ' '
        } else {
            character
        };
        if bounded.len() + character.len_utf8() > MAX_DIAGNOSTIC_BYTES {
            break;
        }
        bounded.push(character);
    }
    bounded
}

/// Whether this failure could have left a durable write behind it.
///
/// A start or stop claims its transition before it calls the supervisor, so a
/// supervisor failure on either means the record has already moved (a launch
/// failure reported by `inspect` counts as a start, and re-reading is merely
/// redundant there, bounded by the restart budget). Everything
/// else fails before writing: an `inspect` failure never reaches a write, a
/// future observation is rejected at validation, and a registry error *is* the
/// write failing.
fn wrote_before_failing<E>(error: &ReconcileError<E>) -> bool {
    matches!(
        error,
        ReconcileError::Supervisor {
            operation: SupervisorOperation::Start | SupervisorOperation::Stop,
            ..
        }
    )
}

fn restart_after_exit(policy: RestartPolicy, exit_code: Option<i32>) -> bool {
    match policy {
        RestartPolicy::Always => true,
        RestartPolicy::OnFailure => exit_code != Some(0),
        RestartPolicy::Never => false,
    }
}

fn restart_after_failure(policy: RestartPolicy) -> bool {
    matches!(policy, RestartPolicy::Always | RestartPolicy::OnFailure)
}

fn has_previous_attempt(observation: &HostObservation) -> bool {
    observation.started_at_ns().is_some()
        || matches!(
            observation.status(),
            HostStatus::Running
                | HostStatus::Restarting
                | HostStatus::Stopping
                | HostStatus::Crashed { .. }
                | HostStatus::Quarantined { .. }
        )
}

fn phase_observation(
    previous: &HostObservation,
    instance: &SupervisorInstance,
) -> Result<HostObservation, RegistryError> {
    let status = match instance.phase() {
        SupervisorPhase::Starting => HostStatus::Starting,
        SupervisorPhase::Running => HostStatus::Running,
        SupervisorPhase::Stopping => HostStatus::Stopping,
        SupervisorPhase::Exited { exit_code } => {
            if exit_code == Some(0) {
                HostStatus::Stopped
            } else {
                HostStatus::Crashed { exit_code }
            }
        }
    };
    if matches!(instance.phase(), SupervisorPhase::Exited { .. }) {
        inactive_observation(previous, status, Some(instance))
    } else {
        instance_observation(previous, instance, status)
    }
}

fn instance_observation(
    previous: &HostObservation,
    instance: &SupervisorInstance,
    status: HostStatus,
) -> Result<HostObservation, RegistryError> {
    HostObservation::new(
        status,
        instance.process_id(),
        instance.started_at_ns(),
        instance.last_heartbeat_ns(),
        instance.control_channel_id(),
        previous.restarts(),
    )
}

fn inactive_observation(
    previous: &HostObservation,
    status: HostStatus,
    instance: Option<&SupervisorInstance>,
) -> Result<HostObservation, RegistryError> {
    let started_at_ns = instance
        .and_then(SupervisorInstance::started_at_ns)
        .or(previous.started_at_ns());
    // Carry the previous heartbeat only while it still belongs to the start it
    // is being paired with. A live instance can supply a newer `started_at_ns`
    // than the heartbeat this record remembers, and `HostObservation::new`
    // rejects a heartbeat that precedes its start -- which would fail this
    // host's tick, and every later one, with no durable progress to break the
    // loop. `ProcessHostSupervisor` never produces that pairing, because
    // `start_instance` clears both fields before it spawns, but that is a
    // convention across two crates and this trait is injected.
    let last_heartbeat_ns = instance
        .and_then(SupervisorInstance::last_heartbeat_ns)
        .or_else(|| {
            previous
                .last_heartbeat_ns()
                .filter(|heartbeat| started_at_ns.is_none_or(|started| *heartbeat >= started))
        });
    HostObservation::new(
        status,
        None,
        started_at_ns,
        last_heartbeat_ns,
        None,
        previous.restarts(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chief_of_staff_service_registry::{PackagePath, ServiceRegistry};
    use std::collections::BTreeMap;
    use storage_core::InMemoryStorageBackend;

    const NOW: u64 = 1_000;
    /// Reconcile once and return the single host's outcome.
    ///
    /// A per-host failure is reported, not raised, so these tests read the
    /// outcome rather than an error.
    fn only_outcome(report: &ReconcileReport) -> &HostReconcileOutcome {
        assert_eq!(report.outcomes().len(), 1);
        &report.outcomes()[0]
    }

    /// A fixed daemon-run identity for tests that never model a restart.
    const BOOT_ID: u64 = 0xD18;

    /// Build a ledger with no open window, for the many observations whose
    /// restart history is beside the point.
    fn ledger(count: u32, last_restart_ns: Option<u64>) -> RestartLedger {
        RestartLedger::new(count, last_restart_ns, None).expect("a valid restart pair")
    }

    #[test]
    fn empty_report_has_no_outcomes() {
        assert!(ReconcileReport::empty().outcomes().is_empty());
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct FakeError(&'static str);

    impl Display for FakeError {
        fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
            formatter.write_str(self.0)
        }
    }

    impl std::error::Error for FakeError {}

    #[derive(Default)]
    struct FakeSupervisor {
        observations: BTreeMap<String, SupervisorObservation>,
        starts: Vec<String>,
        stops: Vec<String>,
        fail_inspect: bool,
        fail_inspect_for: Option<String>,
        fail_start: bool,
        fail_stop: bool,
        /// Each `start` returns at once, and the next `inspect` reports that
        /// the launch failed, leaving the host exited.
        fail_launch_later: bool,
        launch_failed: bool,
    }

    impl FakeSupervisor {
        fn with(host: &str, observation: SupervisorObservation) -> Self {
            let mut observations = BTreeMap::new();
            observations.insert(host.to_string(), observation);
            Self {
                observations,
                ..Self::default()
            }
        }
    }

    impl HostSupervisor for FakeSupervisor {
        type Error = FakeError;

        fn inspect(
            &mut self,
            registration: &HostRegistration,
        ) -> Result<SupervisorObservation, Self::Error> {
            if self.fail_inspect
                || self.fail_inspect_for.as_deref() == Some(registration.host_name().as_str())
            {
                return Err(FakeError("inspect failed"));
            }
            let host = registration.host_name().as_str();
            self.launch_failed = false;
            if self.fail_launch_later
                && matches!(
                    self.observations.get(host),
                    Some(SupervisorObservation::Instance(instance))
                        if instance.phase() == SupervisorPhase::Starting
                )
            {
                self.launch_failed = true;
                self.observations.insert(
                    host.to_string(),
                    SupervisorObservation::exited([7; 32], None, Some(700), None).unwrap(),
                );
                return Err(FakeError("bootstrap timed out"));
            }
            Ok(self
                .observations
                .get(registration.host_name().as_str())
                .cloned()
                .unwrap_or(SupervisorObservation::Absent))
        }

        fn start(&mut self, registration: &HostRegistration) -> Result<(), Self::Error> {
            if self.fail_start {
                return Err(FakeError("start failed"));
            }
            self.starts
                .push(registration.host_name().as_str().to_string());
            if self.fail_launch_later {
                self.observations.insert(
                    registration.host_name().as_str().to_string(),
                    SupervisorObservation::starting([7; 32], 42, 700, None, None).unwrap(),
                );
            }
            Ok(())
        }

        fn is_active(&mut self, _host_name: &HostName) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn stop(&mut self, host_name: &HostName) -> Result<(), Self::Error> {
            if self.fail_stop {
                return Err(FakeError("stop failed"));
            }
            self.stops.push(host_name.as_str().to_string());
            Ok(())
        }

        fn launch_failed(&self, _host_name: &HostName) -> bool {
            self.launch_failed
        }
    }

    fn channel(byte: u8) -> ChannelId {
        let mut value = [byte; 16];
        value[6] = 0x70;
        value[8] = 0x80;
        ChannelId(value)
    }

    fn name(value: &str) -> HostName {
        HostName::new(value).unwrap()
    }

    fn registration(host: &str, policy: RestartPolicy, hash: u8) -> HostRegistration {
        HostRegistration::new(
            name(host),
            PackagePath::new(format!("agents/{host}.agent")).unwrap(),
            [hash; 32],
            policy,
        )
    }

    fn register(
        backend: &InMemoryStorageBackend,
        host: &str,
        policy: RestartPolicy,
        desired: DesiredState,
        observation: HostObservation,
    ) {
        ServiceRegistry::new(backend)
            .register(&HostEntry::new(
                registration(host, policy, 7),
                desired,
                observation,
            ))
            .unwrap();
    }

    fn reconciler(backend: &InMemoryStorageBackend) -> ServiceReconciler<'_> {
        ServiceReconciler::new(
            ServiceRegistry::new(backend),
            ReconcileConfig::new(BOOT_ID, 100).unwrap(),
        )
    }

    fn load(backend: &InMemoryStorageBackend, host: &str) -> HostEntry {
        ServiceRegistry::new(backend)
            .load(&name(host))
            .unwrap()
            .unwrap()
            .entry()
            .clone()
    }

    fn running_observation(restarts: u32) -> HostObservation {
        HostObservation::new(
            HostStatus::Running,
            Some(42),
            Some(800),
            Some(950),
            Some(channel(1)),
            ledger(restarts, (restarts > 0).then_some(700)),
        )
        .unwrap()
    }

    #[test]
    fn configuration_and_observation_constructors_validate_and_expose_fields() {
        assert_eq!(
            ReconcileConfig::new(BOOT_ID, 0),
            Err(ConfigError::ZeroHeartbeatAge)
        );
        assert_eq!(
            ConfigError::ZeroHeartbeatAge.to_string(),
            "maximum heartbeat age must be non-zero"
        );
        let config = ReconcileConfig::new(BOOT_ID, 12).unwrap();
        assert_eq!(config.max_heartbeat_age_ns(), 12);

        let absent = SupervisorObservation::absent();
        assert_eq!(absent, SupervisorObservation::Absent);
        let starting = SupervisorObservation::starting([7; 32], 41, 10, None, None).unwrap();
        let SupervisorObservation::Instance(instance) = starting else {
            panic!("expected instance");
        };
        assert_eq!(instance.package_hash(), &[7; 32]);
        assert_eq!(instance.phase(), SupervisorPhase::Starting);
        assert_eq!(instance.process_id(), Some(41));
        assert_eq!(instance.started_at_ns(), Some(10));
        assert_eq!(instance.last_heartbeat_ns(), None);
        assert_eq!(instance.control_channel_id(), None);

        assert!(SupervisorObservation::starting([7; 32], 0, 10, None, None).is_err());
        let invalid =
            SupervisorObservation::running([7; 32], 1, 10, 11, ChannelId([0; 16])).unwrap_err();
        assert!(invalid.to_string().starts_with("invalid observation:"));
        assert!(SupervisorObservation::exited([7; 32], Some(0), None, Some(1)).is_err());
    }

    #[test]
    fn first_launch_runs_once_for_every_policy_in_stable_order() {
        let backend = InMemoryStorageBackend::new();
        for (host, policy) in [
            ("zeta-host", RestartPolicy::Never),
            ("alpha-host", RestartPolicy::Always),
            ("middle-host", RestartPolicy::OnFailure),
        ] {
            register(
                &backend,
                host,
                policy,
                DesiredState::Running,
                HostObservation::stopped(),
            );
        }
        let mut supervisor = FakeSupervisor::default();
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_eq!(
            supervisor.starts,
            vec!["alpha-host", "middle-host", "zeta-host"]
        );
        assert_eq!(report.outcomes().len(), 3);
        assert_eq!(report.outcomes()[0].host_name().as_str(), "alpha-host");
        assert_eq!(report.outcomes()[0].action(), ReconcileAction::Started);
        assert_eq!(report.outcomes()[0].status(), Some(&HostStatus::Starting));
    }

    #[test]
    fn clean_exit_restarts_only_always_and_failed_exit_obeys_policy() {
        for (policy, exit_code, should_restart) in [
            (RestartPolicy::Always, Some(0), true),
            (RestartPolicy::OnFailure, Some(0), false),
            (RestartPolicy::Never, Some(0), false),
            (RestartPolicy::Always, Some(9), true),
            (RestartPolicy::OnFailure, Some(9), true),
            (RestartPolicy::Never, Some(9), false),
            (RestartPolicy::OnFailure, None, true),
        ] {
            let backend = InMemoryStorageBackend::new();
            register(
                &backend,
                "mail-host",
                policy,
                DesiredState::Running,
                HostObservation::stopped(),
            );
            let exited =
                SupervisorObservation::exited([7; 32], exit_code, Some(800), Some(900)).unwrap();
            let mut supervisor = FakeSupervisor::with("mail-host", exited);
            let outcome = reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap()
                .outcomes()[0]
                .clone();
            assert_eq!(outcome.action() == ReconcileAction::Started, should_restart);
            assert_eq!(!supervisor.starts.is_empty(), should_restart);
            let persisted = load(&backend, "mail-host");
            if should_restart {
                assert_eq!(persisted.observation().status(), &HostStatus::Restarting);
                assert_eq!(persisted.observation().restart_count(), 1);
                assert_eq!(persisted.observation().last_restart_ns(), Some(NOW));
            } else if exit_code == Some(0) {
                assert_eq!(persisted.observation().status(), &HostStatus::Stopped);
            } else {
                assert_eq!(
                    persisted.observation().status(),
                    &HostStatus::Crashed { exit_code }
                );
            }
        }
    }

    #[test]
    fn current_running_evidence_replaces_stale_cache_and_honors_age_boundary() {
        for heartbeat in [900, 901] {
            let backend = InMemoryStorageBackend::new();
            register(
                &backend,
                "mail-host",
                RestartPolicy::OnFailure,
                DesiredState::Running,
                HostObservation::new(
                    HostStatus::Running,
                    Some(999),
                    Some(1),
                    Some(2),
                    Some(channel(2)),
                    ledger(2, Some(1)),
                )
                .unwrap(),
            );
            let observed =
                SupervisorObservation::running([7; 32], 42, 800, heartbeat, channel(3)).unwrap();
            let mut supervisor = FakeSupervisor::with("mail-host", observed);
            let report = reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            assert_eq!(report.outcomes()[0].action(), ReconcileAction::Observed);
            let persisted = load(&backend, "mail-host");
            assert_eq!(persisted.observation().process_id(), Some(42));
            assert_eq!(persisted.observation().last_heartbeat_ns(), Some(heartbeat));
            assert_eq!(persisted.observation().restart_count(), 2);
            assert!(supervisor.stops.is_empty());
        }
    }

    #[test]
    fn stale_heartbeat_is_drained_and_policy_controls_relaunch_marker() {
        for (policy, status) in [
            (RestartPolicy::Always, HostStatus::Restarting),
            (RestartPolicy::OnFailure, HostStatus::Restarting),
            (RestartPolicy::Never, HostStatus::Stopping),
        ] {
            let backend = InMemoryStorageBackend::new();
            register(
                &backend,
                "mail-host",
                policy,
                DesiredState::Running,
                HostObservation::stopped(),
            );
            let observed =
                SupervisorObservation::running([7; 32], 42, 700, 899, channel(1)).unwrap();
            let mut supervisor = FakeSupervisor::with("mail-host", observed);
            let report = reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            assert_eq!(report.outcomes()[0].action(), ReconcileAction::Stopped);
            assert_eq!(supervisor.stops, vec!["mail-host"]);
            assert_eq!(load(&backend, "mail-host").observation().status(), &status);
        }
    }

    /// One stale-heartbeat tick: the supervisor reports a running host whose
    /// last heartbeat is older than the 100ns allowance.
    fn stale_tick(
        backend: &InMemoryStorageBackend,
        config: ReconcileConfig,
        now_ns: u64,
    ) -> (FakeSupervisor, ReconcileAction) {
        let observed =
            SupervisorObservation::running([7; 32], 42, 700, now_ns - 101, channel(1)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let report = ServiceReconciler::new(ServiceRegistry::new(backend), config)
            .reconcile_all(&mut supervisor, now_ns)
            .unwrap();
        (supervisor, only_outcome(&report).action())
    }

    /// The tick after a stop: the host has exited with `exit_code`.
    fn exit_tick(
        backend: &InMemoryStorageBackend,
        config: ReconcileConfig,
        now_ns: u64,
        exit_code: Option<i32>,
    ) -> (FakeSupervisor, ReconcileAction) {
        let observed =
            SupervisorObservation::exited([7; 32], exit_code, Some(700), Some(now_ns - 101))
                .unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let report = ServiceReconciler::new(ServiceRegistry::new(backend), config)
            .reconcile_all(&mut supervisor, now_ns)
            .unwrap();
        (supervisor, only_outcome(&report).action())
    }

    fn default_config() -> ReconcileConfig {
        ReconcileConfig::new(BOOT_ID, 100).unwrap()
    }

    /// The stop issued for a stale heartbeat is the reconciler's own request to
    /// relaunch, so the clean exit it provokes must be relaunched under every
    /// policy that asked for one -- including `on-failure`, whose exit-code test
    /// alone would call a code-0 exit deliberate and leave a host that is still
    /// meant to be running stopped for good.
    #[test]
    fn a_host_stopped_for_a_stale_heartbeat_is_relaunched_after_it_exits() {
        for policy in [RestartPolicy::OnFailure, RestartPolicy::Always] {
            for exit_code in [Some(0), Some(9), None] {
                let backend = InMemoryStorageBackend::new();
                register(
                    &backend,
                    "mail-host",
                    policy,
                    DesiredState::Running,
                    HostObservation::stopped(),
                );
                let (supervisor, action) = stale_tick(&backend, default_config(), NOW);
                assert_eq!(action, ReconcileAction::Stopped);
                assert_eq!(supervisor.stops, vec!["mail-host"]);
                assert_eq!(
                    load(&backend, "mail-host").observation().status(),
                    &HostStatus::Restarting
                );
                // The stale stop charges nothing.
                assert_eq!(load(&backend, "mail-host").observation().restart_count(), 0);

                let (supervisor, action) =
                    exit_tick(&backend, default_config(), NOW + 1, exit_code);
                assert_eq!(action, ReconcileAction::Started, "{policy:?} {exit_code:?}");
                assert_eq!(supervisor.starts, vec!["mail-host"]);
                // Charged exactly once, at the relaunch.
                let persisted = load(&backend, "mail-host");
                assert_eq!(persisted.observation().restart_count(), 1);
                assert_eq!(persisted.observation().last_restart_ns(), Some(NOW + 1));
            }
        }
    }

    /// A host that goes stale on every launch is relaunched until its restart
    /// budget is spent and then quarantined -- not relaunched forever.
    #[test]
    fn a_host_that_keeps_going_stale_is_quarantined_by_the_restart_budget() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let config = default_config()
            .with_restart_intensity(1_000_000, 2)
            .unwrap();
        let mut starts = 0;
        for cycle in 0..6u64 {
            let now = NOW + cycle * 10;
            stale_tick(&backend, config, now);
            let (supervisor, _) = exit_tick(&backend, config, now + 1, Some(0));
            starts += supervisor.starts.len();
        }
        assert_eq!(starts, 2, "the budget bounds stale-driven relaunches");
        assert!(matches!(
            load(&backend, "mail-host").observation().status(),
            HostStatus::Quarantined { reason, .. } if reason.as_str() == RESTART_INTENSITY_EXCEEDED
        ));
    }

    /// An operator who stopped a host must not have it relaunched because the
    /// record still said `Restarting` when it exited.
    #[test]
    fn an_operator_stop_that_exits_cleanly_is_not_relaunched() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        stale_tick(&backend, default_config(), NOW);
        // The operator now asks for the host to stay down.
        let registry = ServiceRegistry::new(&backend);
        let loaded = registry.load(&name("mail-host")).unwrap().unwrap();
        let mut entry = loaded.entry().clone();
        entry = HostEntry::new(
            entry.registration().clone(),
            DesiredState::Stopped,
            entry.observation().clone(),
        );
        registry.update(&loaded, &entry).unwrap();

        let (supervisor, _) = exit_tick(&backend, default_config(), NOW + 1, Some(0));
        assert!(supervisor.starts.is_empty());
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Stopped
        );
    }

    /// A stop does not finish within the tick that asked for it. The ticks
    /// that see the host still stopping must keep the relaunch request, or the
    /// clean exit that follows would leave an `on-failure` host down.
    #[test]
    fn a_stale_host_still_stopping_is_relaunched_once_it_exits() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        stale_tick(&backend, default_config(), NOW);
        for tick in 1..3 {
            let observed =
                SupervisorObservation::stopping([7; 32], 42, 700, Some(NOW), Some(channel(1)))
                    .unwrap();
            let mut supervisor = FakeSupervisor::with("mail-host", observed);
            let report = reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW + tick)
                .unwrap();
            assert_eq!(only_outcome(&report).action(), ReconcileAction::Deferred);
            assert!(supervisor.starts.is_empty() && supervisor.stops.is_empty());
            assert_eq!(
                load(&backend, "mail-host").observation().status(),
                &HostStatus::Restarting
            );
        }
        let (supervisor, action) = exit_tick(&backend, default_config(), NOW + 3, Some(0));
        assert_eq!(action, ReconcileAction::Started);
        assert_eq!(supervisor.starts, vec!["mail-host"]);
        assert_eq!(load(&backend, "mail-host").observation().restart_count(), 1);
    }

    /// `never` drains a stale host to `Stopping`, not `Restarting`, so its clean
    /// exit is not a relaunch request and it stays down, as it always has.
    #[test]
    fn a_stale_host_under_never_stays_stopped_after_it_exits() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Never,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        stale_tick(&backend, default_config(), NOW);
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Stopping
        );
        let (supervisor, _) = exit_tick(&backend, default_config(), NOW + 1, Some(0));
        assert!(supervisor.starts.is_empty());
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Stopped
        );
    }

    /// `Restarting` with no process is the *other* writer of that status: a
    /// relaunch is in flight. An exit seen then is an ordinary exit and obeys
    /// the policy; only a stop the reconciler issued (process still recorded)
    /// is a relaunch request.
    #[test]
    fn restarting_without_a_recorded_process_is_not_a_relaunch_request() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Restarting,
                None,
                None,
                None,
                None,
                ledger(1, Some(600)),
            )
            .unwrap(),
        );
        let (supervisor, _) = exit_tick(&backend, default_config(), NOW, Some(0));
        assert!(supervisor.starts.is_empty());
    }

    #[test]
    fn future_observation_and_inspect_failure_are_explicit() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        // Beyond one maximum heartbeat age (100) ahead of the tick.
        let observed =
            SupervisorObservation::running([7; 32], 42, NOW, NOW + 101, channel(1)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a future observation is one host's problem");
        let outcome = only_outcome(&report);
        assert_eq!(outcome.action(), ReconcileAction::Failed);
        assert!(outcome.failure().unwrap().contains("in the future"));
        assert!(outcome.failure().unwrap().contains("mail-host"));

        let mut supervisor = FakeSupervisor {
            fail_inspect: true,
            ..FakeSupervisor::default()
        };
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a failed inspect is one host's problem");
        let outcome = only_outcome(&report);
        assert_eq!(outcome.action(), ReconcileAction::Failed);
        let failure = outcome.failure().unwrap();
        assert!(failure.contains("supervisor inspect failed"));
        assert!(failure.contains("mail-host"));
    }

    /// Store raw bytes under a registry key, bypassing the codec, as bit rot or
    /// a restored backup would leave them.
    fn put_raw(backend: &InMemoryStorageBackend, key: &str, body: &[u8]) {
        use storage_core::{StorageBackend, StoragePutInput};
        backend
            .put(
                StoragePutInput::new(
                    "chief-service-registry",
                    key,
                    "application/vnd.coding-adventures.chief-host-v1",
                    storage_core::StorageMetadata::Object(Vec::new()),
                    body.to_vec(),
                )
                .unwrap(),
            )
            .unwrap();
    }

    #[test]
    fn a_corrupt_record_is_one_hosts_failure_and_the_others_still_reconcile() {
        let backend = InMemoryStorageBackend::new();
        for host in ["alpha-host", "zeta-host"] {
            register(
                &backend,
                host,
                RestartPolicy::Always,
                DesiredState::Running,
                HostObservation::stopped(),
            );
        }
        // Sorts between the two good hosts, so the walk must continue past it.
        put_raw(&backend, "hosts/middle-host", b"SECRET-body");
        let mut supervisor = FakeSupervisor::default();
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("one undecodable record must not fail the tick");

        assert_eq!(supervisor.starts, vec!["alpha-host", "zeta-host"]);
        assert!(supervisor.stops.is_empty());
        let outcomes = report.outcomes();
        assert_eq!(outcomes.len(), 3);
        assert_eq!(outcomes[0].action(), ReconcileAction::Started);
        assert_eq!(outcomes[2].action(), ReconcileAction::Started);
        let corrupt = &outcomes[1];
        assert_eq!(corrupt.host_name().as_str(), "middle-host");
        assert_eq!(corrupt.action(), ReconcileAction::Failed);
        assert_eq!(corrupt.status(), None, "the stored status is unreadable");
        let failure = corrupt.failure().unwrap();
        assert!(failure.contains("middle-host"));
        assert!(!failure.contains("SECRET"));
        assert!(report.unreadable_records().is_empty());
    }

    #[test]
    fn a_corrupt_record_never_stops_a_running_process() {
        let backend = InMemoryStorageBackend::new();
        put_raw(&backend, "hosts/mail-host", b"garbage");
        let observed = SupervisorObservation::running([7; 32], 42, 800, 950, channel(1)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_eq!(only_outcome(&report).action(), ReconcileAction::Failed);
        assert!(supervisor.starts.is_empty());
        assert!(
            supervisor.stops.is_empty(),
            "unknown desired state means hands off"
        );
    }

    #[test]
    fn a_record_with_an_unusable_key_is_reported_not_dropped() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "alpha-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        put_raw(&backend, "hosts/Bad_KEY-leak", b"x");
        let mut supervisor = FakeSupervisor::default();
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("an unattributable record must not fail the tick");
        assert_eq!(supervisor.starts, vec!["alpha-host"]);
        assert_eq!(report.outcomes().len(), 1);
        let unreadable = report.unreadable_records();
        assert_eq!(unreadable.len(), 1);
        assert!(!unreadable[0].diagnostic().is_empty());
        assert!(!unreadable[0].diagnostic().contains("leak"));
    }

    #[test]
    fn a_liveness_reading_just_after_the_tick_started_is_not_an_error() {
        // A host's request pump stamps frames while the tick runs, and
        // reports "now" while a request is in flight, so a reading can be a
        // little ahead of the tick's own sample (issue 22136).
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let observed =
            SupervisorObservation::running([7; 32], 42, NOW, NOW + 100, channel(1)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_ne!(only_outcome(&report).action(), ReconcileAction::Failed);
        assert!(supervisor.stops.is_empty(), "a live host was stopped");
    }

    #[test]
    fn mismatched_package_is_stopped_before_registered_package_starts() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Never,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let observed = SupervisorObservation::running([8; 32], 42, 800, 950, channel(1)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let first = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_eq!(first.outcomes()[0].action(), ReconcileAction::Stopped);
        assert_eq!(supervisor.stops, vec!["mail-host"]);
        assert!(supervisor.starts.is_empty());
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Restarting
        );

        supervisor.observations.clear();
        let second = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW + 1)
            .unwrap();
        assert_eq!(second.outcomes()[0].action(), ReconcileAction::Started);
        assert_eq!(supervisor.starts, vec!["mail-host"]);
        assert_eq!(load(&backend, "mail-host").observation().restart_count(), 1);
    }

    #[test]
    fn stopped_intent_drains_active_and_normalizes_inactive_state() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Stopped,
            running_observation(1),
        );
        let observed = SupervisorObservation::starting([8; 32], 42, 800, None, None).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_eq!(report.outcomes()[0].action(), ReconcileAction::Stopped);
        assert_eq!(supervisor.stops, vec!["mail-host"]);
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Stopping
        );

        supervisor.observations.clear();
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW + 1)
            .unwrap();
        assert_eq!(report.outcomes()[0].action(), ReconcileAction::Observed);
        let persisted = load(&backend, "mail-host");
        assert_eq!(persisted.observation().status(), &HostStatus::Stopped);
        assert_eq!(persisted.observation().process_id(), None);
        assert_eq!(persisted.observation().restart_count(), 1);
    }

    #[test]
    fn exited_or_absent_stopped_intent_preserves_lifecycle_history() {
        for (observation, expected_start) in [
            (SupervisorObservation::Absent, 800),
            (
                SupervisorObservation::exited([7; 32], Some(9), Some(810), Some(820)).unwrap(),
                810,
            ),
        ] {
            let backend = InMemoryStorageBackend::new();
            register(
                &backend,
                "mail-host",
                RestartPolicy::OnFailure,
                DesiredState::Stopped,
                running_observation(2),
            );
            let mut supervisor = FakeSupervisor::with("mail-host", observation);
            reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            let persisted = load(&backend, "mail-host");
            assert_eq!(persisted.observation().status(), &HostStatus::Stopped);
            assert_eq!(persisted.observation().restart_count(), 2);
            assert_eq!(
                persisted.observation().started_at_ns(),
                Some(expected_start)
            );
        }
    }

    #[test]
    fn quarantine_defers_then_expires_and_overflow_fails_closed() {
        let backend = InMemoryStorageBackend::new();
        let quarantined = HostObservation::new(
            HostStatus::Quarantined {
                until: QuarantineDeadline::Until {
                    boot_id: BOOT_ID,
                    ns: NOW + 1,
                },
                reason: "cooldown".to_string(),
            },
            None,
            Some(700),
            Some(800),
            None,
            ledger(2, Some(600)),
        )
        .unwrap();
        register(
            &backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            quarantined,
        );
        let mut supervisor = FakeSupervisor::default();
        let deferred = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_eq!(deferred.outcomes()[0].action(), ReconcileAction::Deferred);
        assert!(supervisor.starts.is_empty());
        supervisor.observations.insert(
            "mail-host".to_string(),
            SupervisorObservation::running([7; 32], 42, 700, 950, channel(1)).unwrap(),
        );
        supervisor.fail_stop = true;
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a failed stop is one host's problem");
        let outcome = only_outcome(&report);
        assert_eq!(outcome.action(), ReconcileAction::Failed);
        assert!(outcome.failure().unwrap().contains("stop failed"));
        assert!(matches!(
            load(&backend, "mail-host").observation().status(),
            HostStatus::Quarantined { .. }
        ));
        supervisor.fail_stop = false;
        let drained = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_eq!(drained.outcomes()[0].action(), ReconcileAction::Stopped);
        assert_eq!(supervisor.stops, vec!["mail-host"]);
        assert!(matches!(
            load(&backend, "mail-host").observation().status(),
            HostStatus::Quarantined { .. }
        ));
        supervisor.observations.clear();
        let started = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW + 1)
            .unwrap();
        assert_eq!(started.outcomes()[0].action(), ReconcileAction::Started);
        assert_eq!(load(&backend, "mail-host").observation().restart_count(), 3);

        let backend = InMemoryStorageBackend::new();
        let exhausted = HostObservation::new(
            HostStatus::Crashed { exit_code: None },
            None,
            Some(700),
            Some(800),
            None,
            ledger(u32::MAX, Some(600)),
        )
        .unwrap();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            exhausted,
        );
        let mut supervisor = FakeSupervisor::default();
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        assert_eq!(report.outcomes()[0].action(), ReconcileAction::Deferred);
        assert!(supervisor.starts.is_empty());
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Quarantined {
                until: QuarantineDeadline::Permanent,
                reason: RESTART_COUNTER_EXHAUSTED.to_string()
            }
        );
    }

    #[test]
    fn absent_cached_states_apply_recovery_policy() {
        let cases = [
            // Both are claim retries, and both are charged. Neither used to
            // be: the starts were counted against neither the window nor the
            // lifetime tally, and `Starting` with no process id is a fixed
            // point, so the host could take them without limit.
            (HostStatus::Starting, RestartPolicy::Never, true, 2),
            (HostStatus::Restarting, RestartPolicy::Never, true, 2),
            (HostStatus::Running, RestartPolicy::OnFailure, true, 2),
            (HostStatus::Running, RestartPolicy::Never, false, 1),
            (HostStatus::Stopping, RestartPolicy::OnFailure, true, 2),
            (HostStatus::Stopping, RestartPolicy::Never, false, 1),
            (HostStatus::Stopped, RestartPolicy::Always, true, 2),
            (HostStatus::Stopped, RestartPolicy::OnFailure, false, 1),
        ];
        for (status, policy, starts, expected_restarts) in cases {
            let backend = InMemoryStorageBackend::new();
            let observation = if status == HostStatus::Running {
                running_observation(1)
            } else {
                HostObservation::new(
                    status,
                    None,
                    Some(700),
                    Some(800),
                    None,
                    ledger(1, Some(600)),
                )
                .unwrap()
            };
            register(
                &backend,
                "mail-host",
                policy,
                DesiredState::Running,
                observation,
            );
            let mut supervisor = FakeSupervisor::default();
            let report = reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            assert_eq!(
                report.outcomes()[0].action() == ReconcileAction::Started,
                starts
            );
            assert_eq!(
                load(&backend, "mail-host").observation().restart_count(),
                expected_restarts
            );
        }
    }

    #[test]
    fn starting_stopping_and_exited_supervisor_phases_are_persisted() {
        let observations = [
            (
                SupervisorObservation::starting([7; 32], 42, 800, None, None).unwrap(),
                HostStatus::Starting,
                ReconcileAction::Observed,
            ),
            (
                SupervisorObservation::stopping([7; 32], 42, 800, Some(900), Some(channel(1)))
                    .unwrap(),
                HostStatus::Stopping,
                ReconcileAction::Deferred,
            ),
        ];
        for (observed, status, action) in observations {
            let backend = InMemoryStorageBackend::new();
            register(
                &backend,
                "mail-host",
                RestartPolicy::OnFailure,
                DesiredState::Running,
                HostObservation::stopped(),
            );
            let mut supervisor = FakeSupervisor::with("mail-host", observed);
            let report = reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            assert_eq!(report.outcomes()[0].action(), action);
            assert_eq!(load(&backend, "mail-host").observation().status(), &status);
        }
    }

    #[test]
    fn start_and_stop_failures_leave_recoverable_observations() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let mut supervisor = FakeSupervisor {
            fail_start: true,
            ..FakeSupervisor::default()
        };
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a failed start is one host's problem");
        let outcome = only_outcome(&report);
        assert_eq!(outcome.action(), ReconcileAction::Failed);
        assert!(outcome.failure().unwrap().contains("start failed"));
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Crashed { exit_code: None }
        );

        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Stopped,
            HostObservation::stopped(),
        );
        let observed = SupervisorObservation::running([7; 32], 42, 800, 950, channel(1)).unwrap();
        let mut supervisor = FakeSupervisor {
            fail_stop: true,
            ..FakeSupervisor::with("mail-host", observed)
        };
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a failed stop is one host's problem");
        let outcome = only_outcome(&report);
        assert_eq!(outcome.action(), ReconcileAction::Failed);
        assert!(outcome.failure().unwrap().contains("stop failed"));
        assert_eq!(
            load(&backend, "mail-host").observation().status(),
            &HostStatus::Running
        );
    }

    struct ConflictingSupervisor<'a> {
        backend: &'a InMemoryStorageBackend,
        starts: usize,
    }

    impl HostSupervisor for ConflictingSupervisor<'_> {
        type Error = FakeError;

        fn inspect(
            &mut self,
            registration: &HostRegistration,
        ) -> Result<SupervisorObservation, Self::Error> {
            let registry = ServiceRegistry::new(self.backend);
            let loaded = registry.load(registration.host_name()).unwrap().unwrap();
            let changed = loaded
                .entry()
                .clone()
                .with_desired_state(DesiredState::Stopped);
            registry.update(&loaded, &changed).unwrap();
            Ok(SupervisorObservation::Absent)
        }

        fn start(&mut self, _registration: &HostRegistration) -> Result<(), Self::Error> {
            self.starts += 1;
            Ok(())
        }

        fn is_active(&mut self, _host_name: &HostName) -> Result<bool, Self::Error> {
            Ok(false)
        }

        fn stop(&mut self, _host_name: &HostName) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn claim_cas_conflict_prevents_external_mutation() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let mut supervisor = ConflictingSupervisor {
            backend: &backend,
            starts: 0,
        };
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a CAS conflict is one host's problem");
        let outcome = only_outcome(&report);
        assert_eq!(outcome.action(), ReconcileAction::Failed);
        assert!(outcome.failure().unwrap().contains("changed concurrently"));
        assert_eq!(supervisor.starts, 0);
    }

    #[test]
    fn public_error_and_operation_diagnostics_are_bounded() {
        assert_eq!(SupervisorOperation::Inspect.to_string(), "inspect");
        assert_eq!(SupervisorOperation::Start.to_string(), "start");
        assert_eq!(SupervisorOperation::Stop.to_string(), "stop");
        let error: ReconcileError<FakeError> =
            ReconcileError::Registry(RegistryError::TooManyHosts);
        assert!(error.to_string().contains("4096-host"));
        let error = ReconcileError::Supervisor {
            host_name: name("mail-host"),
            operation: SupervisorOperation::Start,
            source: FakeError("offline"),
        };
        assert_eq!(
            error.to_string(),
            "supervisor start failed for mail-host: offline"
        );
    }

    // =======================================================================
    // Restart intensity (D18R R2)
    // =======================================================================
    //
    // These drive `ServiceReconciler`, not a supervisor. An earlier attempt at
    // this rule was built inside `ProcessHostSupervisor` and every one of its
    // tests drove the supervisor directly -- which is exactly why none of them
    // caught that it bypassed quarantine, aborted the per-host walk, and failed
    // its own tick on a clock comparison. The bound belongs where restarts are
    // counted, and so do its tests.

    /// The window function is the whole decision, so it is tested directly.
    #[test]
    fn the_restart_window_opens_spends_and_resets() {
        let window_ns = 1_000;
        let max = 3;
        let spent = |restarts| Some(RestartWindow::new(BOOT_ID, 500, restarts).unwrap());
        let decide = |previous, now| next_restart_window(previous, now, BOOT_ID, window_ns, max);

        // No window yet: open one holding the restart that opened it.
        assert_eq!(decide(None, 500), Some(RestartWindow::opened(BOOT_ID, 500)));

        // Inside the window: spend from it, keeping the original start.
        let spending = decide(spent(1), 900).expect("budget remains");
        assert_eq!(spending.start_ns(), 500);
        assert_eq!(spending.restarts(), 2);

        // Budget exhausted inside the window: refuse.
        assert_eq!(decide(spent(3), 900), None);

        // One tick before the boundary the window is still open, so an
        // exhausted budget is still refused.
        assert_eq!(decide(spent(3), 1_499), None);

        // The window elapsed, so the budget is fresh even though the count was
        // exhausted. A host that crashes twice a day arrives here every time --
        // the difference between a rate and a lifetime tally. The boundary
        // itself counts as elapsed: `now - start` is not *less* than the window.
        assert_eq!(
            decide(spent(3), 1_500),
            Some(RestartWindow::opened(BOOT_ID, 1_500))
        );
    }

    /// A window from a previous daemon run is not comparable to this run's
    /// clock, so it is discarded rather than measured against.
    ///
    /// `start_ns` is monotonic-since-daemon-start. Without the boot id, a
    /// record written after an hour of uptime looks an hour in the future to
    /// the next daemon, and the two failure modes are both bad: `now - start`
    /// saturating to zero pins the window permanently open, wedging the host in
    /// a quarantine that re-arms every time it lifts; and a window that never
    /// elapses also accumulates restarts spread over days into one budget,
    /// quarantining a perfectly healthy host.
    #[test]
    fn a_window_from_another_daemon_run_is_discarded() {
        let window_ns = 1_000;
        let stale = Some(RestartWindow::new(BOOT_ID + 1, 3_600_000_000_000, 3).unwrap());

        // Exhausted, and stamped far in this run's future. Both would refuse if
        // the boot id were ignored.
        assert_eq!(
            next_restart_window(stale, 500, BOOT_ID, window_ns, 3),
            Some(RestartWindow::opened(BOOT_ID, 500))
        );
        assert!(open_window(stale, 500, BOOT_ID, window_ns).is_none());
    }

    /// A window stamped ahead of `now_ns` within one run means the clock went
    /// backwards. Treating it as elapsed converts a permanent wedge into a
    /// reset, which is the safe direction to fail.
    #[test]
    fn a_window_starting_in_the_future_is_treated_as_elapsed() {
        let future = Some(RestartWindow::new(BOOT_ID, 9_000, 3).unwrap());
        assert_eq!(
            next_restart_window(future, 500, BOOT_ID, 1_000, 3),
            Some(RestartWindow::opened(BOOT_ID, 500))
        );
    }

    /// A host stuck retrying a restart claim is still bounded.
    ///
    /// This used to be the hole. Retrying a claim took a separate path that
    /// returned the stored window untouched -- it never spent it -- so
    /// `restarts_in_window` could not rise above 1 and the refusal it checked
    /// for was unreachable. A supervisor that reported the host absent every
    /// tick got a start every tick, forever, against a budget of two.
    #[test]
    fn a_host_retrying_a_restart_claim_is_still_bounded() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Restarting,
                None,
                Some(700),
                Some(800),
                None,
                ledger(1, Some(600)),
            )
            .unwrap(),
        );
        let config = ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(1_000_000, 2)
            .unwrap();

        // The supervisor never sees the host, so every tick is a claim retry.
        let mut starts = 0;
        for _ in 0..20 {
            let mut supervisor = FakeSupervisor::default();
            ServiceReconciler::new(ServiceRegistry::new(&backend), config)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            starts += supervisor.starts.len();
        }

        assert_eq!(starts, 2, "a claim retry is a restart and must be charged");
        assert!(
            matches!(
                load(&backend, "mail-host").observation().status(),
                HostStatus::Quarantined { reason, .. }
                    if reason.as_str() == RESTART_INTENSITY_EXCEEDED
            ),
            "the retry loop must end in a quarantine"
        );
    }

    /// A `Starting` record that already names a process is not a first launch.
    ///
    /// The free first-launch retry is selected by status, and `Starting` is
    /// also written for a live process observed mid-bootstrap. Without the
    /// process-id guard, a host that had already run and then vanished during
    /// bootstrap took an uncounted start every time.
    #[test]
    fn a_starting_record_with_a_process_is_not_a_free_first_launch() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Starting,
                Some(42),
                Some(700),
                Some(800),
                None,
                ledger(1, Some(600)),
            )
            .unwrap(),
        );
        let config = ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(1_000_000, 2)
            .unwrap();

        let mut starts = 0;
        for _ in 0..20 {
            let mut supervisor = FakeSupervisor::default();
            ServiceReconciler::new(ServiceRegistry::new(&backend), config)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            starts += supervisor.starts.len();
        }

        assert_eq!(starts, 2, "a bootstrap that vanishes must still be charged");
    }

    /// A host restarted up to the bound is quarantined rather than restarted
    /// again — and the reconcile walk keeps going.
    #[test]
    fn exceeding_the_restart_intensity_quarantines_the_host() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );

        let config = ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(1_000_000, 2)
            .unwrap();

        // Two restarts are inside the budget.
        for expected in 1..=2 {
            let exited =
                SupervisorObservation::exited([7; 32], Some(9), Some(800), Some(900)).unwrap();
            let mut supervisor = FakeSupervisor::with("mail-host", exited);
            ServiceReconciler::new(ServiceRegistry::new(&backend), config)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            let persisted = load(&backend, "mail-host");
            assert_eq!(persisted.observation().restarts_in_window(), expected);
            assert_eq!(persisted.observation().status(), &HostStatus::Restarting);
        }

        // The third is refused.
        let exited = SupervisorObservation::exited([7; 32], Some(9), Some(800), Some(900)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", exited);
        let report = ServiceReconciler::new(ServiceRegistry::new(&backend), config)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a per-host bound must not abort the walk");

        assert!(
            supervisor.starts.is_empty(),
            "the refused restart must not have started anything"
        );
        let persisted = load(&backend, "mail-host");
        assert!(
            matches!(
                persisted.observation().status(),
                HostStatus::Quarantined { reason, .. } if reason.as_str() == RESTART_INTENSITY_EXCEEDED
            ),
            "expected an intensity quarantine, got {:?}",
            persisted.observation().status()
        );
        assert_eq!(report.outcomes().len(), 1);
    }

    /// The window is written to the durable record, not held in memory.
    ///
    /// This proves the window is *encoded*, and nothing more. It deliberately
    /// does not claim the bound survives a daemon restart -- it does not, by
    /// design: a window belongs to the run that opened it (see
    /// `a_window_from_another_daemon_run_is_discarded`), so a daemon restart
    /// hands every host a fresh budget. An earlier version of this test claimed
    /// the opposite in its name and its doc, which is worth remembering: the
    /// test passed either way, because encoding is all it ever checked.
    #[test]
    fn the_restart_window_is_durably_encoded() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let config = ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(1_000_000, 2)
            .unwrap();

        let exited = SupervisorObservation::exited([7; 32], Some(9), Some(800), Some(900)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", exited);
        ServiceReconciler::new(ServiceRegistry::new(&backend), config)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();

        // Re-read through a fresh registry handle, as a restarted daemon would.
        let reloaded = load(&backend, "mail-host");
        assert_eq!(reloaded.observation().restarts_in_window(), 1);
        assert_eq!(reloaded.observation().restart_window_start_ns(), Some(NOW));
    }

    /// A zero boot id means every source of a unique value failed.
    #[test]
    fn a_zero_boot_id_is_refused() {
        assert_eq!(ReconcileConfig::new(0, 100), Err(ConfigError::ZeroBootId));
    }

    /// A zero window or count is refused rather than silently meaning "never".
    #[test]
    fn a_zero_restart_intensity_is_refused() {
        let config = ReconcileConfig::new(BOOT_ID, 100).unwrap();
        assert!(config.with_restart_intensity(0, 5).is_err());
        assert!(ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(1_000, 0)
            .is_err());
    }

    /// The quarantine lifts one window later, and the host gets a fresh budget.
    ///
    /// This is the half of the rule that keeps it a *bound* rather than a
    /// death sentence: a host that crash-loops through a bad dependency is
    /// paused, not permanently disabled, and recovers without an operator.
    #[test]
    fn the_intensity_quarantine_lifts_and_the_budget_resets() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let window_ns = 1_000;
        let config = ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(window_ns, 2)
            .unwrap();

        let tick = |now: u64| {
            let exited =
                SupervisorObservation::exited([7; 32], Some(9), Some(800), Some(900)).unwrap();
            let mut supervisor = FakeSupervisor::with("mail-host", exited);
            ServiceReconciler::new(ServiceRegistry::new(&backend), config)
                .reconcile_all(&mut supervisor, now)
                .unwrap();
            !supervisor.starts.is_empty()
        };

        // Spend the budget, then trip the bound. The window opened at NOW.
        assert!(tick(NOW));
        assert!(tick(NOW));
        assert!(!tick(NOW), "the third restart is refused");

        // Still inside the quarantine: no restart.
        assert!(!tick(NOW + window_ns - 1), "the quarantine has not lifted");

        // Past it: restarted, on a window that opened fresh at the new tick.
        let resumed_at = NOW + window_ns;
        assert!(tick(resumed_at), "the quarantine must lift");
        let persisted = load(&backend, "mail-host");
        assert_eq!(
            persisted.observation().restart_window_start_ns(),
            Some(resumed_at)
        );
        assert_eq!(persisted.observation().restarts_in_window(), 1);
    }

    /// The bound survives a host that comes back up between crashes.
    ///
    /// This is the test the first version of this rule did not have, and the
    /// reason it did not hold. Every other test here drives the host from
    /// `exited` straight back to `exited`, so the observation written between
    /// the two restarts is always the restart transition itself -- the one
    /// write that carried the window. A real crash loop does not look like
    /// that. The host starts, reports `Running` for at least one tick, and then
    /// dies, and that intervening `Running` observation used to reset the
    /// window to closed, so `restarts_in_window` never got past 1 and the bound
    /// never fired no matter how fast the host was crashing.
    ///
    /// The fix is that the restart ledger travels as one value, so an
    /// observation cannot carry the lifetime count and drop the window.
    #[test]
    fn a_host_that_comes_back_up_between_crashes_still_hits_the_bound() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let config = ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(1_000_000, 2)
            .unwrap();

        let tick = |observation: SupervisorObservation| {
            let mut supervisor = FakeSupervisor::with("mail-host", observation);
            ServiceReconciler::new(ServiceRegistry::new(&backend), config)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            !supervisor.starts.is_empty()
        };
        let crashed =
            || SupervisorObservation::exited([7; 32], Some(9), Some(800), Some(900)).unwrap();
        let alive = || SupervisorObservation::running([7; 32], 42, 800, 900, channel(1)).unwrap();

        let mut starts = 0;
        for _ in 0..6 {
            if tick(crashed()) {
                starts += 1;
            }
            // The host comes back up and is observed alive before dying again.
            tick(alive());
        }

        assert_eq!(
            starts, 2,
            "a budget of two must survive the host being observed alive in between"
        );
        let persisted = load(&backend, "mail-host");
        assert!(
            matches!(
                persisted.observation().status(),
                HostStatus::Quarantined { reason, .. }
                    if reason.as_str() == RESTART_INTENSITY_EXCEEDED
            ),
            "expected an intensity quarantine, got {:?}",
            persisted.observation().status()
        );
    }

    /// A quarantine written by a previous daemon run does not hold this one.
    ///
    /// The deadline is a monotonic reading, so a sixty-second quarantine
    /// written by a daemon that had been up for a month decodes as a deadline a
    /// month away. Before deadlines carried a boot id, that host stayed down
    /// for the previous run's entire uptime and re-armed on every restart after
    /// that -- a rate limit quietly promoted to a death sentence, on a schedule
    /// the crash-looping host got to pick.
    #[test]
    fn a_quarantine_from_another_daemon_run_does_not_hold() {
        let month_ns = 30 * 24 * 60 * 60 * 1_000_000_000u64;
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Quarantined {
                    // Written by the previous run, a month into its uptime.
                    until: QuarantineDeadline::Until {
                        boot_id: BOOT_ID + 1,
                        ns: month_ns,
                    },
                    reason: RESTART_INTENSITY_EXCEEDED.to_string(),
                },
                None,
                Some(700),
                Some(800),
                None,
                ledger(2, Some(600)),
            )
            .unwrap(),
        );

        // This run's clock is near zero, as a freshly started daemon's is.
        let exited = SupervisorObservation::exited([7; 32], Some(9), Some(800), Some(900)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", exited);
        reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();

        assert!(
            !supervisor.starts.is_empty(),
            "a deadline from another run must not hold this one"
        );
    }

    /// A permanent quarantine is permanent in every run.
    ///
    /// The lifetime restart counter running out does not resolve by waiting, so
    /// unlike an intensity quarantine it must survive a daemon restart. This is
    /// the one case where "the deadline is from another run" must not mean
    /// "start the host".
    #[test]
    fn a_permanent_quarantine_survives_a_daemon_restart() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Quarantined {
                    until: QuarantineDeadline::Permanent,
                    reason: RESTART_COUNTER_EXHAUSTED.to_string(),
                },
                None,
                Some(700),
                Some(800),
                None,
                ledger(2, Some(600)),
            )
            .unwrap(),
        );

        let exited = SupervisorObservation::exited([7; 32], Some(9), Some(800), Some(900)).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", exited);
        reconciler(&backend)
            .reconcile_all(&mut supervisor, u64::MAX - 1)
            .unwrap();

        assert!(
            supervisor.starts.is_empty(),
            "a permanent quarantine must not lift, whatever the clock says"
        );
    }

    /// A deadline is not comparable across runs, and `has_elapsed` is the only
    /// thing that decides it.
    #[test]
    fn a_deadline_elapses_for_its_own_run_and_for_no_other() {
        let deadline = QuarantineDeadline::Until {
            boot_id: BOOT_ID,
            ns: 1_000,
        };
        assert!(!deadline.has_elapsed(BOOT_ID, 999));
        assert!(deadline.has_elapsed(BOOT_ID, 1_000));
        // Another run's reading is not "not yet", it is "not mine".
        assert!(deadline.has_elapsed(BOOT_ID + 1, 0));

        assert!(!QuarantineDeadline::Permanent.has_elapsed(BOOT_ID, u64::MAX));
        assert!(!QuarantineDeadline::Permanent.has_elapsed(BOOT_ID + 1, u64::MAX));
    }

    /// A first launch that never materialises is bounded like anything else.
    ///
    /// `Starting` with no process id rewrites itself to `Starting` with no
    /// process id. While launch retries were exempt from the bound, that made
    /// it a fixed point: a supervisor reporting the host absent handed out a
    /// start every tick, forever, against a budget of three, with the lifetime
    /// tally stuck at 0 and the window never opening at all.
    #[test]
    fn a_first_launch_that_never_materialises_is_still_bounded() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Starting,
                None,
                None,
                None,
                None,
                RestartLedger::NEVER,
            )
            .unwrap(),
        );
        let config = ReconcileConfig::new(BOOT_ID, 100)
            .unwrap()
            .with_restart_intensity(1_000_000, 3)
            .unwrap();

        let mut starts = 0;
        for _ in 0..200 {
            let mut supervisor = FakeSupervisor::default();
            ServiceReconciler::new(ServiceRegistry::new(&backend), config)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            starts += supervisor.starts.len();
        }

        assert_eq!(starts, 3, "a launch retry is a claim retry and is charged");
        assert!(
            matches!(
                load(&backend, "mail-host").observation().status(),
                HostStatus::Quarantined { reason, .. }
                    if reason.as_str() == RESTART_INTENSITY_EXCEEDED
            ),
            "the launch-retry loop must end in a quarantine"
        );
    }

    /// A genuine first launch is still free.
    ///
    /// The bound is on retries of a claim, not on starting a host that has
    /// never run. A host arriving from `Stopped` must start without spending
    /// anything, or a fleet coming up after a reboot would quarantine itself.
    #[test]
    fn a_genuine_first_launch_spends_nothing() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );

        let mut supervisor = FakeSupervisor::default();
        reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();

        assert_eq!(supervisor.starts.len(), 1);
        let persisted = load(&backend, "mail-host");
        assert_eq!(persisted.observation().restart_count(), 0);
        assert_eq!(persisted.observation().restarts_in_window(), 0);
        assert_eq!(persisted.observation().status(), &HostStatus::Starting);
    }

    /// One host's failure does not become every host's.
    ///
    /// This is the property the whole per-host-outcome contract exists for, and
    /// it is worth being concrete about what it was worth. A host that breaks
    /// its own bootstrap makes `supervisor.start` fail. That used to leave the
    /// walk as an error, which the daemon's scheduler treats as terminal -- it
    /// stops the server and returns. So one semi-trusted agent, crashing on
    /// purpose, took down supervision for every host on the machine; and since
    /// the shipped service definitions restart the daemon on failure, it came
    /// back with a fresh `boot_id`, which discards every stored restart window
    /// and lifts every intensity quarantine.
    ///
    /// That made the restart bound bypassable by exactly the actor it exists to
    /// bound: crash the daemon, get a fresh budget, repeat. The bound's
    /// per-run scoping is only defensible because a supervised host cannot
    /// force a daemon restart, and until this changed, it could.
    ///
    /// The host is named to sort first, so a walk that stops at the failure
    /// never reaches the healthy one.
    #[test]
    fn a_failing_host_does_not_stop_the_walk() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "aaa-broken",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        // Already where it should be, so its tick needs no supervisor mutation
        // and cannot fail for reasons of its own.
        register(
            &backend,
            "zzz-healthy",
            RestartPolicy::Always,
            DesiredState::Stopped,
            HostObservation::stopped(),
        );

        let mut supervisor = FakeSupervisor {
            fail_start: true,
            ..FakeSupervisor::default()
        };
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a per-host failure must not end the tick");

        assert_eq!(report.outcomes().len(), 2, "every host must be reported");
        assert_eq!(report.outcomes()[0].action(), ReconcileAction::Failed);
        assert_eq!(report.outcomes()[0].host_name().as_str(), "aaa-broken");
        assert!(report.outcomes()[0]
            .failure()
            .unwrap()
            .contains("start failed"));
        assert_eq!(
            report.outcomes()[1].host_name().as_str(),
            "zzz-healthy",
            "the host after the failure must still be reconciled"
        );
        assert!(
            report.outcomes()[1].failure().is_none(),
            "a healthy host must not inherit its neighbour's failure"
        );
    }

    /// The persisted status is chosen independently of the charging decision.
    ///
    /// `restarting` decides whether the record says `Starting` or `Restarting`;
    /// `restarting || retrying_claim` decides whether the restart is charged.
    /// Those are two different questions about the same tick, and nothing else
    /// in the suite fails if they are collapsed into one.
    #[test]
    fn a_charged_launch_retry_is_still_recorded_as_starting() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Starting,
                None,
                None,
                None,
                None,
                RestartLedger::NEVER,
            )
            .unwrap(),
        );

        let mut supervisor = FakeSupervisor::default();
        reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();

        let persisted = load(&backend, "mail-host");
        assert_eq!(
            persisted.observation().status(),
            &HostStatus::Starting,
            "a launch retry is charged, but it is still a launch"
        );
        assert_eq!(persisted.observation().restart_count(), 1);
    }

    /// A failed outcome reports the status the record actually holds.
    ///
    /// "Failed" does not mean "nothing was written". A start that fails has
    /// already claimed its transition and then recorded the crash, so two
    /// writes landed before the error surfaced. The outcome used to carry the
    /// status the host had when the walk reached it, which contradicted the
    /// record for exactly the hosts an operator is looking at -- and the suite
    /// asserted both values, two lines apart, without noticing.
    #[test]
    fn a_failed_outcome_reports_the_stored_status() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            HostObservation::stopped(),
        );

        let mut supervisor = FakeSupervisor {
            fail_start: true,
            ..FakeSupervisor::default()
        };
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("a failed start is one host's problem");

        let outcome = only_outcome(&report);
        assert_eq!(outcome.action(), ReconcileAction::Failed);
        assert_eq!(
            outcome.status(),
            Some(load(&backend, "mail-host").observation().status()),
            "the reported status must be the stored one"
        );
        assert_eq!(
            outcome.status(),
            Some(&HostStatus::Crashed { exit_code: None }),
            "and the failed start did write a crash record"
        );
    }

    /// A stale carried heartbeat does not wedge a host forever.
    ///
    /// `inactive_observation` used to keep the previous record's heartbeat
    /// beside a `started_at_ns` taken from the live instance. When the live
    /// start post-dates the remembered heartbeat, `HostObservation::new`
    /// rejects the pair -- and since nothing durable changes, every later tick
    /// fails the same way. Under the old error contract that stopped the
    /// daemon; under the new one it is a host that is silently never
    /// supervised again, which is worse to diagnose.
    #[test]
    fn a_stale_carried_heartbeat_does_not_wedge_the_host() {
        let backend = InMemoryStorageBackend::new();
        // `Never` so the exited host is recorded rather than restarted, which
        // is what puts the carried heartbeat beside the live start.
        register(
            &backend,
            "mail-host",
            RestartPolicy::Never,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Stopping,
                Some(42),
                Some(700),
                Some(800),
                None,
                ledger(1, Some(600)),
            )
            .unwrap(),
        );

        // The live instance reports a start *after* the remembered heartbeat.
        let observed = SupervisorObservation::exited([7; 32], Some(9), Some(900), None).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", observed);
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .expect("the tick must complete");

        assert_ne!(
            only_outcome(&report).action(),
            ReconcileAction::Failed,
            "a heartbeat older than the start must be dropped, not rejected"
        );
        let persisted = load(&backend, "mail-host");
        assert_eq!(persisted.observation().started_at_ns(), Some(900));
        assert_eq!(
            persisted.observation().last_heartbeat_ns(),
            None,
            "the stale heartbeat belonged to a start that is over"
        );
    }

    /// Only a failed start or stop can have left a write behind it.
    ///
    /// This classification is a cost decision as much as a correctness one.
    /// Re-reading calls `load`, which re-initialises the backend, which for the
    /// filesystem backend means reading every record under the state directory.
    /// A failing `inspect` costs an attacker nothing to trigger, so if it
    /// re-read, one host could buy a full state-directory scan every tick --
    /// and the walk is serial, so every other host waits for it.
    ///
    /// The cases that skip the re-read must genuinely write nothing, or the
    /// outcome reports a status the record does not have.
    #[test]
    fn only_a_failed_start_or_stop_can_have_written() {
        let host_name = HostName::new("mail-host").unwrap();
        let supervisor = |operation| ReconcileError::<&str>::Supervisor {
            host_name: host_name.clone(),
            operation,
            source: "boom",
        };

        // A start and a stop both claim their transition before calling the
        // supervisor, so the record has already moved.
        assert!(wrote_before_failing(&supervisor(
            SupervisorOperation::Start
        )));
        assert!(wrote_before_failing(&supervisor(SupervisorOperation::Stop)));

        // An inspect failure never reaches a write.
        assert!(!wrote_before_failing(&supervisor(
            SupervisorOperation::Inspect
        )));
        // A future observation is rejected at validation, before any write.
        assert!(!wrote_before_failing(
            &ReconcileError::<&str>::FutureObservation {
                host_name: host_name.clone(),
            }
        ));
        // A registry error *is* the write failing.
        assert!(!wrote_before_failing(&ReconcileError::<&str>::Registry(
            RegistryError::CorruptRecord("boom".to_string())
        )));
    }

    // ---- D18R R2c: failure classes and per-host backoff ----

    /// One scheduled tick over `backend`, sharing `backoff` with earlier ticks.
    fn due(
        backend: &InMemoryStorageBackend,
        supervisor: &mut FakeSupervisor,
        backoff: &mut FailureBackoff,
    ) -> ReconcileReport {
        reconciler(backend)
            .reconcile_due(supervisor, NOW, backoff)
            .unwrap()
    }

    /// Which of the next `ticks` scheduled ticks actually attempted the one
    /// registered host, numbering from 1.
    fn attempted_ticks(
        backend: &InMemoryStorageBackend,
        supervisor: &mut FakeSupervisor,
        backoff: &mut FailureBackoff,
        ticks: usize,
    ) -> Vec<usize> {
        (1..=ticks)
            .filter(|_| {
                let report = due(backend, supervisor, backoff);
                assert_eq!(report.outcomes().len() + report.backed_off().len(), 1);
                report.backed_off().is_empty()
            })
            .collect()
    }

    fn register_running(backend: &InMemoryStorageBackend) {
        register(
            backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::stopped(),
        );
    }

    /// Change one host's desired state the way an external writer would.
    fn write_desired(backend: &InMemoryStorageBackend, desired: DesiredState) {
        let registry = ServiceRegistry::new(backend);
        let loaded = registry.load(&name("mail-host")).unwrap().unwrap();
        let replacement = loaded.entry().clone().with_desired_state(desired);
        registry.update(&loaded, &replacement).unwrap();
    }

    fn failing_inspect() -> FakeSupervisor {
        FakeSupervisor {
            fail_inspect: true,
            ..FakeSupervisor::default()
        }
    }

    #[test]
    fn a_failed_outcome_carries_its_class_and_a_bounded_diagnostic() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        let report = reconciler(&backend)
            .reconcile_all(&mut failing_inspect(), NOW)
            .unwrap();
        let outcome = only_outcome(&report);
        assert_eq!(outcome.failure_class(), Some(FailureClass::Inspect));
        assert_eq!(outcome.diagnostic(), Some("inspect failed"));
        let long = bounded_cause(&format!("a\nb{}", "x".repeat(500)));
        assert_eq!(long.len(), MAX_DIAGNOSTIC_BYTES);
        assert!(long.starts_with("a b"));
    }

    #[test]
    fn a_repeatedly_failing_host_is_backed_off_exponentially_up_to_a_cap() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        let mut backoff = FailureBackoff::default();
        let attempted = attempted_ticks(&backend, &mut failing_inspect(), &mut backoff, 260);
        // Three at full rate, then 1, 2, 4, 8, 16, 32 and 60 skipped ticks.
        assert_eq!(attempted, [1, 2, 3, 5, 8, 13, 22, 39, 72, 133, 194, 255]);
    }

    #[test]
    fn a_success_resets_the_backoff() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        let mut backoff = FailureBackoff::default();
        let mut supervisor = failing_inspect();
        attempted_ticks(&backend, &mut supervisor, &mut backoff, 4);
        supervisor.fail_inspect = false;
        // Tick 5 is the next attempt, and it succeeds.
        assert!(due(&backend, &mut supervisor, &mut backoff)
            .backed_off()
            .is_empty());
        supervisor.fail_inspect = true;
        assert_eq!(
            attempted_ticks(&backend, &mut supervisor, &mut backoff, 5),
            [1, 2, 3, 5]
        );
    }

    #[test]
    fn a_stop_the_operator_asked_for_is_never_backed_off() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        let mut backoff = FailureBackoff::default();
        let mut supervisor = failing_inspect();
        attempted_ticks(&backend, &mut supervisor, &mut backoff, 40);
        assert_eq!(
            due(&backend, &mut supervisor, &mut backoff)
                .backed_off()
                .len(),
            1
        );

        write_desired(&backend, DesiredState::Stopped);
        // Attempted on the very next tick, and on every tick while it fails.
        for _ in 0..10 {
            let report = due(&backend, &mut supervisor, &mut backoff);
            assert_eq!(
                only_outcome(&report).failure_class(),
                Some(FailureClass::Inspect)
            );
        }
    }

    #[test]
    fn a_changed_desired_state_or_a_forgotten_host_is_attempted_at_once() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        let mut backoff = FailureBackoff::default();
        let mut supervisor = failing_inspect();
        attempted_ticks(&backend, &mut supervisor, &mut backoff, 40);

        backoff.forget(&name("mail-host"));
        assert!(due(&backend, &mut supervisor, &mut backoff)
            .backed_off()
            .is_empty());

        attempted_ticks(&backend, &mut supervisor, &mut backoff, 40);
        backoff.clear();
        assert!(due(&backend, &mut supervisor, &mut backoff)
            .backed_off()
            .is_empty());
    }

    #[test]
    fn a_quarantined_hosts_containment_stop_is_never_backed_off() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Quarantined {
                    until: QuarantineDeadline::Permanent,
                    reason: "test".to_string(),
                },
                None,
                None,
                None,
                None,
                ledger(0, None),
            )
            .unwrap(),
        );
        let mut backoff = FailureBackoff::default();
        let mut supervisor = FakeSupervisor::with(
            "mail-host",
            SupervisorObservation::running([7; 32], 42, 800, 950, channel(1)).unwrap(),
        );
        supervisor.fail_inspect = true;
        for _ in 0..10 {
            let report = due(&backend, &mut supervisor, &mut backoff);
            assert_eq!(
                only_outcome(&report).failure_class(),
                Some(FailureClass::Inspect)
            );
        }
    }

    #[test]
    fn a_failed_stop_of_a_running_host_is_never_backed_off() {
        // A stale heartbeat (R2b) and a wrong package: both stops contain a
        // host that should not keep running.
        for observed in [
            SupervisorObservation::running([7; 32], 42, 700, 899, channel(1)).unwrap(),
            SupervisorObservation::running([8; 32], 42, 800, 950, channel(1)).unwrap(),
        ] {
            let backend = InMemoryStorageBackend::new();
            register_running(&backend);
            let mut backoff = FailureBackoff::default();
            let mut supervisor = FakeSupervisor::with("mail-host", observed);
            supervisor.fail_stop = true;
            for _ in 0..10 {
                let report = due(&backend, &mut supervisor, &mut backoff);
                assert_eq!(
                    only_outcome(&report).failure_class(),
                    Some(FailureClass::Stop)
                );
            }
        }
    }

    #[test]
    fn a_diagnostic_cannot_break_or_reorder_a_log_line() {
        let hostile = "a\u{2028}b\u{2029}c\u{202a}d\u{202e}e\u{2066}f\u{2069}g";
        assert_eq!(bounded_cause(hostile), "a b c d e f g");
    }

    #[test]
    fn start_failures_are_left_to_the_restart_bound() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        let mut backoff = FailureBackoff::default();
        let mut supervisor = FakeSupervisor {
            fail_start: true,
            ..FakeSupervisor::default()
        };
        for _ in 0..20 {
            assert!(due(&backend, &mut supervisor, &mut backoff)
                .backed_off()
                .is_empty());
        }
        // R2 still trips, which spaced-out starts would have prevented.
        assert!(matches!(
            load(&backend, "mail-host").observation().status(),
            HostStatus::Quarantined { .. }
        ));
    }

    /// A launch that fails after `start` returned (a host that never says
    /// hello, issue 22138) is a start failure like any other: left to the
    /// restart budget, never spaced out past it.
    #[test]
    fn a_launch_failing_after_start_returns_is_a_start_failure() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        let mut backoff = FailureBackoff::default();
        let mut supervisor = FakeSupervisor {
            fail_launch_later: true,
            ..FakeSupervisor::default()
        };
        let mut failures = 0;
        for _ in 0..20 {
            let report = due(&backend, &mut supervisor, &mut backoff);
            assert!(report.backed_off().is_empty());
            let outcome = only_outcome(&report);
            if outcome.action() == ReconcileAction::Failed {
                assert_eq!(outcome.failure_class(), Some(FailureClass::Start));
                assert_eq!(outcome.diagnostic(), Some("bootstrap timed out"));
                failures += 1;
            }
        }
        // The first launch and the five restarts the budget allows.
        assert_eq!((supervisor.starts.len(), failures), (6, 6));
        assert!(matches!(
            load(&backend, "mail-host").observation().status(),
            HostStatus::Quarantined { reason, .. } if reason.as_str() == RESTART_INTENSITY_EXCEEDED
        ));
    }

    #[test]
    fn a_healthy_host_is_never_skipped_beside_a_failing_one() {
        let backend = InMemoryStorageBackend::new();
        register_running(&backend);
        register(
            &backend,
            "web-host",
            RestartPolicy::OnFailure,
            DesiredState::Running,
            HostObservation::stopped(),
        );
        let mut backoff = FailureBackoff::default();
        let mut supervisor = FakeSupervisor::with(
            "web-host",
            SupervisorObservation::running([7; 32], 42, 800, 950, channel(1)).unwrap(),
        );
        supervisor.fail_inspect_for = Some("mail-host".to_string());
        for _ in 0..30 {
            let report = due(&backend, &mut supervisor, &mut backoff);
            assert!(report
                .outcomes()
                .iter()
                .any(|outcome| outcome.host_name().as_str() == "web-host"
                    && outcome.action() == ReconcileAction::Observed));
            assert!(!report.backed_off().contains(&name("web-host")));
        }
    }

    /// The record as `start_instance` leaves it: a claim with no process.
    fn claim() -> HostObservation {
        HostObservation::new(
            HostStatus::Starting,
            None,
            None,
            None,
            None,
            ledger(0, None),
        )
        .unwrap()
    }

    /// A supervisor that is preparing a launch has no process to show. The
    /// reconciler asks it to carry on, charging nothing more, and stops it
    /// instead once the host is no longer wanted (issue 22681).
    #[test]
    fn a_launch_being_prepared_is_continued_only_while_wanted() {
        for (desired, starts, stops) in
            [(DesiredState::Running, 1, 0), (DesiredState::Stopped, 0, 1)]
        {
            let backend = InMemoryStorageBackend::new();
            register(
                &backend,
                "mail-host",
                RestartPolicy::Always,
                desired,
                claim(),
            );
            let preparing = SupervisorObservation::preparing([7; 32]).unwrap();
            let mut supervisor = FakeSupervisor::with("mail-host", preparing);
            reconciler(&backend)
                .reconcile_all(&mut supervisor, NOW)
                .unwrap();
            assert_eq!(supervisor.starts.len(), starts, "{desired:?}");
            assert_eq!(supervisor.stops.len(), stops, "{desired:?}");
            assert_eq!(load(&backend, "mail-host").observation().restart_count(), 0);
        }
    }

    #[test]
    fn a_continued_launch_that_fails_is_recorded_as_a_failed_start() {
        let backend = InMemoryStorageBackend::new();
        register(
            &backend,
            "mail-host",
            RestartPolicy::Always,
            DesiredState::Running,
            claim(),
        );
        let preparing = SupervisorObservation::preparing([7; 32]).unwrap();
        let mut supervisor = FakeSupervisor::with("mail-host", preparing);
        supervisor.fail_start = true;
        let report = reconciler(&backend)
            .reconcile_all(&mut supervisor, NOW)
            .unwrap();
        let failure = only_outcome(&report).failure().unwrap().to_string();
        assert!(failure.contains("supervisor start failed"), "{failure}");
        assert!(matches!(
            load(&backend, "mail-host").observation().status(),
            HostStatus::Crashed { exit_code: None }
        ));
    }
}
