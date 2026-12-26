//! Durable host intent and observation registry for the D18 Chief orchestrator.
//!
//! The registry is deliberately a cache, not the live process authority. It
//! persists enough immutable package identity and restart intent to reconcile
//! after a crash, plus the orchestrator's last bounded observation. The process
//! supervisor must still verify whether a cached PID is alive, and channel
//! membership remains authoritative in `chief-of-staff-channel-endpoints`.

#![forbid(unsafe_code)]

use core::fmt::{self, Display, Formatter};

use chief_of_staff_channel_crypto::ChannelId;
use coding_adventures_json_value::JsonValue;
/// The compare-and-swap token callers name when they repair a corrupt record,
/// re-exported so they need no direct storage dependency.
pub use storage_core::Revision;
use storage_core::{
    StorageBackend, StorageError, StorageListOptions, StoragePutInput, StorageRecord,
};

const REGISTRY_NAMESPACE: &str = "chief-service-registry";
const HOST_PREFIX: &str = "hosts/";
const HOST_CONTENT_TYPE: &str = "application/vnd.coding-adventures.chief-host-v1";
const MAGIC: &[u8; 4] = b"D18R";
/// The version this build writes.
const VERSION: u8 = 2;
/// The oldest version this build can still read.
///
/// Version 1 records carry no restart-intensity window. They decode with the
/// window closed, which is exactly right: a host that has never been counted
/// against a window has not used any of it. Refusing to read them instead would
/// be worse than a wiped registry -- `ServiceRegistry::list` fails on a single
/// undecodable record, which fails the reconcile the daemon runs before it
/// starts serving, so the daemon would not come up and there would be no
/// control plane left to repair it with.
///
/// Version 2 also changed the *quarantine* body, from a bare deadline to one
/// that names the run that set it. Gating only the appended window and leaving
/// the changed body unversioned is a mistake this decoder made once.
const MIN_READABLE_VERSION: u8 = 1;
const MAX_HOST_NAME_BYTES: usize = 64;
const MAX_PACKAGE_PATH_BYTES: usize = 4096;
const MAX_REASON_BYTES: usize = 512;
const MAX_RECORD_BYTES: usize = 8192;
const MAX_HOSTS: usize = 4096;

/// Stable lowercase host name used as the registry key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HostName(String);

impl HostName {
    /// Validate the agent-manifest host-name grammar.
    pub fn new(value: impl Into<String>) -> Result<Self, RegistryError> {
        let value = value.into();
        let bytes = value.as_bytes();
        if bytes.len() < 2 || bytes.len() > MAX_HOST_NAME_BYTES {
            return Err(RegistryError::invalid(
                "host_name",
                "must contain between 2 and 64 bytes",
            ));
        }
        if !bytes[0].is_ascii_lowercase()
            || !bytes
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        {
            return Err(RegistryError::invalid(
                "host_name",
                "must start with a lowercase letter and contain only lowercase letters, digits, or hyphens",
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Display for HostName {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Portable UTF-8 package path persisted independently of the local OS path ABI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackagePath(String);

impl PackagePath {
    pub fn new(value: impl Into<String>) -> Result<Self, RegistryError> {
        let value = value.into();
        if value.is_empty() || value.len() > MAX_PACKAGE_PATH_BYTES {
            return Err(RegistryError::invalid(
                "package_path",
                "must contain between 1 and 4096 UTF-8 bytes",
            ));
        }
        if value.chars().any(char::is_control) {
            return Err(RegistryError::invalid(
                "package_path",
                "must not contain control characters",
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Durable relaunch policy copied from the signed package manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartPolicy {
    Always,
    OnFailure,
    Never,
}

/// Durable operator intent. Observed state may temporarily disagree during reconciliation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesiredState {
    Running,
    Stopped,
}

/// Last lifecycle observation recorded by the orchestrator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostStatus {
    Starting,
    Running,
    Restarting,
    Stopping,
    Stopped,
    Crashed {
        exit_code: Option<i32>,
    },
    Quarantined {
        until: QuarantineDeadline,
        reason: String,
    },
}

/// Immutable package identity supplied at registration time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRegistration {
    host_name: HostName,
    package_path: PackagePath,
    package_hash: [u8; 32],
    restart_policy: RestartPolicy,
}

impl HostRegistration {
    pub fn new(
        host_name: HostName,
        package_path: PackagePath,
        package_hash: [u8; 32],
        restart_policy: RestartPolicy,
    ) -> Self {
        Self {
            host_name,
            package_path,
            package_hash,
            restart_policy,
        }
    }

    pub fn host_name(&self) -> &HostName {
        &self.host_name
    }

    pub fn package_path(&self) -> &PackagePath {
        &self.package_path
    }

    pub fn package_hash(&self) -> &[u8; 32] {
        &self.package_hash
    }

    pub fn restart_policy(&self) -> RestartPolicy {
        self.restart_policy
    }
}

/// One open restart-intensity window.
///
/// A window is a three-part fact -- which daemon run opened it, when, and how
/// many restarts have happened inside it -- and the three are only meaningful
/// together. Holding them in one type makes the half-open states unwritable
/// rather than merely rejected: there is no way to spell "a window that started
/// at time T with zero restarts in it", so nothing downstream has to interpret
/// one.
///
/// `boot_id` is what keeps `start_ns` honest. It is a reading of a *monotonic*
/// clock, which in this tree counts from daemon start, so a value persisted by
/// one daemon run means nothing to the next -- a record written after an hour
/// of uptime looks like an hour in the future to a daemon that has just
/// started. Stamping the run that produced it lets a reader notice that and
/// start over, instead of comparing two unrelated numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestartWindow {
    boot_id: u64,
    start_ns: u64,
    restarts: u32,
}

impl RestartWindow {
    /// Open a window, or refuse one that records no restarts.
    ///
    /// A window exists *because* a restart happened inside it; one holding zero
    /// restarts is a window that should simply have been closed.
    pub fn new(boot_id: u64, start_ns: u64, restarts: u32) -> Result<Self, RegistryError> {
        if restarts == 0 {
            return Err(RegistryError::invalid(
                "restarts",
                "an open window must record at least one restart",
            ));
        }
        Ok(Self {
            boot_id,
            start_ns,
            restarts,
        })
    }

    /// Open a window at `start_ns`, holding the one restart that opened it.
    ///
    /// Total, unlike [`Self::new`], because "one restart" cannot be the invalid
    /// count. The reconciler opens windows on a hot path and should not have to
    /// handle an error that cannot happen; `new` exists for the decoder, which
    /// is reading a number it did not choose.
    pub fn opened(boot_id: u64, start_ns: u64) -> Self {
        Self {
            boot_id,
            start_ns,
            restarts: 1,
        }
    }

    /// Record one more restart inside this same window.
    ///
    /// Saturating, and safe to saturate: the caller refuses the restart long
    /// before `u32::MAX` is in reach, so this only pins the count if a record
    /// arrives already at the ceiling.
    pub fn spending(self) -> Self {
        Self {
            restarts: self.restarts.saturating_add(1),
            ..self
        }
    }

    /// Return the daemon run that opened this window.
    pub fn boot_id(self) -> u64 {
        self.boot_id
    }

    /// Return the monotonic reading at which this window opened.
    pub fn start_ns(self) -> u64 {
        self.start_ns
    }

    /// Return the restarts recorded inside this window.
    pub fn restarts(self) -> u32 {
        self.restarts
    }
}

/// Everything an observation remembers about restarts.
///
/// One value rather than three loose fields, because the three must travel
/// together. The reconciler rewrites a host's observation on many paths -- a
/// phase change, a stop, a failed start, a quarantine -- and every one of them
/// has to carry this bookkeeping forward untouched. While the window was a
/// separate opt-in builder call, forgetting it was a one-line omission that no
/// type checked, and that is exactly what happened: the window was preserved on
/// the restart path and wiped on every other, so the bound could be evaded by
/// any host that stayed up for a single tick between crashes.
///
/// Passing the ledger as a unit does not make dropping the window impossible --
/// `NEVER` is still there for the callers that genuinely mean it. It makes it
/// impossible to drop *by omission*, which is how it was dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestartLedger {
    count: u32,
    last_restart_ns: Option<u64>,
    window: Option<RestartWindow>,
}

impl RestartLedger {
    /// The ledger of a host that has never been restarted.
    pub const NEVER: Self = Self {
        count: 0,
        last_restart_ns: None,
        window: None,
    };

    /// Build a ledger, rejecting a lifetime count that disagrees with its
    /// timestamp.
    ///
    /// `count` is a lifetime tally and `window` is a rate; both are kept
    /// because they answer different questions. The tally alone cannot
    /// distinguish a host crash-looping four times a second from one crashing
    /// twice a day -- they reach any fixed limit identically, one in minutes
    /// and one in centuries.
    pub fn new(
        count: u32,
        last_restart_ns: Option<u64>,
        window: Option<RestartWindow>,
    ) -> Result<Self, RegistryError> {
        if count == 0 && last_restart_ns.is_some() || count > 0 && last_restart_ns.is_none() {
            return Err(RegistryError::invalid(
                "last_restart_ns",
                "must be present exactly when restart_count is non-zero",
            ));
        }
        // Every restart inside the window is also a restart in the lifetime
        // tally, so the window can never hold more. The decoder reads both from
        // bytes it did not write, and a record claiming otherwise would present
        // a host already past its intensity limit with a clean lifetime count.
        if window.is_some_and(|window| window.restarts() > count) {
            return Err(RegistryError::invalid(
                "restarts_in_window",
                "must not exceed the lifetime restart count",
            ));
        }
        Ok(Self {
            count,
            last_restart_ns,
            window,
        })
    }

    /// Return the lifetime restart tally.
    pub fn count(self) -> u32 {
        self.count
    }

    /// Return when the most recent restart happened.
    pub fn last_restart_ns(self) -> Option<u64> {
        self.last_restart_ns
    }

    /// Return the open intensity window, if any.
    pub fn window(self) -> Option<RestartWindow> {
        self.window
    }
}

/// When a quarantine lifts, if it lifts.
///
/// A deadline is not just a number, for the same reason a restart window is not
/// just a number: `Until` holds a *monotonic* reading, which counts from daemon
/// start, so a deadline written by one run is not comparable to the next run's
/// clock. A 60-second quarantine written by a daemon that had been up for a
/// month decodes as a deadline a month away, and the host stays down for the
/// previous run's entire uptime.
///
/// Recording which run set the deadline lets a reader tell "not yet" from "not
/// mine". A deadline from another run counts as elapsed -- the safe direction,
/// since the alternative is a host held down by an interval nobody chose.
///
/// `Permanent` is a variant rather than a sentinel value. It used to be
/// `u64::MAX`, which meant every arithmetic path had to be careful not to
/// saturate into "never lifts" by accident, and one of them was not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuarantineDeadline {
    /// Never lifts, whatever the clock says. Reserved for conditions that
    /// cannot resolve on their own, such as the lifetime restart counter
    /// running out.
    Permanent,
    /// Lifts at `ns`, as read by the daemon run identified by `boot_id`.
    Until { boot_id: u64, ns: u64 },
    /// Already over.
    ///
    /// Version-1 records stored a deadline as a bare monotonic reading with no
    /// run attached, which is exactly the unusable state the `boot_id` exists
    /// to detect -- there is no honest way to place such a number on this run's
    /// clock. Rather than invent a run for it, or a sentinel `boot_id` that
    /// would reintroduce the collision problem, those deadlines decode as
    /// expired. A host that comes back too eagerly is corrected by the next
    /// tick; one wedged behind an uninterpretable deadline is not.
    Lapsed,
}

impl QuarantineDeadline {
    /// Whether this quarantine has expired as of `now_ns` in run `boot_id`.
    pub fn has_elapsed(self, boot_id: u64, now_ns: u64) -> bool {
        match self {
            Self::Permanent => false,
            Self::Lapsed => true,
            Self::Until {
                boot_id: written_by,
                ns,
            } => written_by != boot_id || now_ns >= ns,
        }
    }
}

/// Cached process observation. Every field is evidence to be reverified after restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostObservation {
    status: HostStatus,
    process_id: Option<u32>,
    started_at_ns: Option<u64>,
    last_heartbeat_ns: Option<u64>,
    control_channel_id: Option<ChannelId>,
    restarts: RestartLedger,
}

impl HostObservation {
    pub fn new(
        status: HostStatus,
        process_id: Option<u32>,
        started_at_ns: Option<u64>,
        last_heartbeat_ns: Option<u64>,
        control_channel_id: Option<ChannelId>,
        restarts: RestartLedger,
    ) -> Result<Self, RegistryError> {
        if process_id == Some(0) {
            return Err(RegistryError::invalid("process_id", "must be non-zero"));
        }
        if last_heartbeat_ns.is_some() && started_at_ns.is_none() {
            return Err(RegistryError::invalid(
                "last_heartbeat_ns",
                "requires started_at_ns",
            ));
        }
        if let (Some(started), Some(heartbeat)) = (started_at_ns, last_heartbeat_ns) {
            if heartbeat < started {
                return Err(RegistryError::invalid(
                    "last_heartbeat_ns",
                    "must not precede started_at_ns",
                ));
            }
        }
        if let Some(channel_id) = control_channel_id {
            validate_uuid_v7(channel_id)?;
        }
        match &status {
            HostStatus::Running => {
                if process_id.is_none()
                    || started_at_ns.is_none()
                    || last_heartbeat_ns.is_none()
                    || control_channel_id.is_none()
                {
                    return Err(RegistryError::invalid(
                        "status",
                        "running requires process_id, start, heartbeat, and control channel",
                    ));
                }
            }
            HostStatus::Stopped | HostStatus::Crashed { .. } | HostStatus::Quarantined { .. } => {
                if process_id.is_some() || control_channel_id.is_some() {
                    return Err(RegistryError::invalid(
                        "status",
                        "inactive status must not retain a process ID or control channel",
                    ));
                }
            }
            HostStatus::Starting | HostStatus::Restarting | HostStatus::Stopping => {}
        }
        if let HostStatus::Quarantined { reason, .. } = &status {
            validate_reason(reason)?;
        }
        Ok(Self {
            status,
            process_id,
            started_at_ns,
            last_heartbeat_ns,
            control_channel_id,
            restarts,
        })
    }

    /// Return the whole restart ledger, for carrying forward unchanged.
    ///
    /// Every observation the reconciler writes for an already-known host should
    /// pass this straight through. Only the restart path itself has cause to
    /// build a different one.
    pub fn restarts(&self) -> RestartLedger {
        self.restarts
    }

    /// Start of the open restart-intensity window, if any.
    pub fn restart_window_start_ns(&self) -> Option<u64> {
        self.restarts.window().map(RestartWindow::start_ns)
    }

    /// Restarts recorded inside the open window.
    pub fn restarts_in_window(&self) -> u32 {
        self.restarts.window().map_or(0, RestartWindow::restarts)
    }

    pub fn stopped() -> Self {
        Self {
            status: HostStatus::Stopped,
            process_id: None,
            started_at_ns: None,
            last_heartbeat_ns: None,
            control_channel_id: None,
            restarts: RestartLedger::NEVER,
        }
    }

    pub fn status(&self) -> &HostStatus {
        &self.status
    }

    pub fn process_id(&self) -> Option<u32> {
        self.process_id
    }

    pub fn started_at_ns(&self) -> Option<u64> {
        self.started_at_ns
    }

    pub fn last_heartbeat_ns(&self) -> Option<u64> {
        self.last_heartbeat_ns
    }

    pub fn control_channel_id(&self) -> Option<ChannelId> {
        self.control_channel_id
    }

    pub fn restart_count(&self) -> u32 {
        self.restarts.count()
    }

    pub fn last_restart_ns(&self) -> Option<u64> {
        self.restarts.last_restart_ns()
    }
}

/// One durable registry entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostEntry {
    registration: HostRegistration,
    desired_state: DesiredState,
    observation: HostObservation,
}

impl HostEntry {
    pub fn registered(registration: HostRegistration, desired_state: DesiredState) -> Self {
        Self {
            registration,
            desired_state,
            observation: HostObservation::stopped(),
        }
    }

    pub fn new(
        registration: HostRegistration,
        desired_state: DesiredState,
        observation: HostObservation,
    ) -> Self {
        Self {
            registration,
            desired_state,
            observation,
        }
    }

    pub fn registration(&self) -> &HostRegistration {
        &self.registration
    }

    pub fn desired_state(&self) -> DesiredState {
        self.desired_state
    }

    pub fn observation(&self) -> &HostObservation {
        &self.observation
    }

    pub fn with_desired_state(mut self, desired_state: DesiredState) -> Self {
        self.desired_state = desired_state;
        self
    }

    pub fn with_observation(mut self, observation: HostObservation) -> Self {
        self.observation = observation;
        self
    }
}

/// One loaded entry plus the revision required for a safe update or delete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedHost {
    entry: HostEntry,
    revision: Revision,
}

impl LoadedHost {
    pub fn entry(&self) -> &HostEntry {
        &self.entry
    }

    pub fn revision(&self) -> &Revision {
        &self.revision
    }
}

/// Registry failures. Diagnostics never contain record bodies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryError {
    Storage(StorageError),
    InvalidField {
        field: &'static str,
        message: String,
    },
    HostNotFound(HostName),
    ConflictingRegistration(HostName),
    ConcurrentUpdate(HostName),
    CorruptRecord(String),
    /// A corrupt-record repair named a record that decodes.
    NotCorrupt(HostName),
    TooManyHosts,
}

impl RegistryError {
    fn invalid(field: &'static str, message: impl Into<String>) -> Self {
        Self::InvalidField {
            field,
            message: message.into(),
        }
    }
}

impl Display for RegistryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(formatter, "{error}"),
            Self::InvalidField { field, message } => {
                write!(formatter, "invalid {field}: {message}")
            }
            Self::HostNotFound(name) => write!(formatter, "host not found: {name}"),
            Self::ConflictingRegistration(name) => {
                write!(formatter, "different package already registered as {name}")
            }
            Self::ConcurrentUpdate(name) => {
                write!(formatter, "host changed concurrently: {name}")
            }
            Self::CorruptRecord(message) => write!(formatter, "corrupt host record: {message}"),
            Self::NotCorrupt(name) => write!(formatter, "host record is not corrupt: {name}"),
            Self::TooManyHosts => formatter.write_str("registry exceeds the 4096-host bound"),
        }
    }
}

impl std::error::Error for RegistryError {}

impl From<StorageError> for RegistryError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

/// Upper bound on a corrupt-record diagnostic, so a report stays small
/// whatever the record contained.
pub const MAX_DIAGNOSTIC_BYTES: usize = 120;

/// One record from [`ServiceRegistry::list_entries`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryListEntry {
    /// The record decoded.
    Loaded(Box<LoadedHost>),
    /// The record could not be decoded.
    Corrupt(CorruptHostRecord),
}

/// A stored record that could not be decoded.
///
/// Carries only the host name (when the key is a valid one), a bounded,
/// fixed-vocabulary diagnostic and the storage revision. Never the record body,
/// never the raw key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorruptHostRecord {
    host_name: Option<HostName>,
    diagnostic: String,
    revision: Revision,
}

impl CorruptHostRecord {
    /// The host the record belongs to, when its key names a valid host.
    pub fn host_name(&self) -> Option<&HostName> {
        self.host_name.as_ref()
    }

    /// Why the record is unusable, at most [`MAX_DIAGNOSTIC_BYTES`] long.
    pub fn diagnostic(&self) -> &str {
        &self.diagnostic
    }

    /// The storage revision of these bytes. A repair must name it, so that it
    /// can only ever act on the record the operator was shown.
    pub fn revision(&self) -> &Revision {
        &self.revision
    }
}

/// CAS-backed service registry over an injected repository storage backend.
pub struct ServiceRegistry<'a> {
    backend: &'a dyn StorageBackend,
}

impl<'a> ServiceRegistry<'a> {
    pub fn new(backend: &'a dyn StorageBackend) -> Self {
        Self { backend }
    }

    /// Atomically register a host. Repeating the same package identity is idempotent.
    pub fn register(&self, entry: &HostEntry) -> Result<LoadedHost, RegistryError> {
        self.backend.initialize()?;
        let name = entry.registration.host_name.clone();
        let key = host_record_key(&name);
        let input = host_put(&key, encode_host_entry(entry))?.with_if_absent();
        match self.backend.put(input) {
            Ok(record) => decode_storage_record(record, &name),
            Err(StorageError::Conflict { .. }) => {
                let existing = self
                    .load(&name)?
                    .ok_or_else(|| RegistryError::HostNotFound(name.clone()))?;
                if existing.entry.registration == entry.registration {
                    Ok(existing)
                } else {
                    Err(RegistryError::ConflictingRegistration(name))
                }
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn load(&self, name: &HostName) -> Result<Option<LoadedHost>, RegistryError> {
        self.backend.initialize()?;
        self.backend
            .get(REGISTRY_NAMESPACE, &host_record_key(name))?
            .map(|record| decode_storage_record(record, name))
            .transpose()
    }

    /// List every entry in stable host-name order.
    ///
    /// Strict: one undecodable record fails the whole call. That is the right
    /// contract for callers that need a complete, trustworthy picture. The
    /// reconciler is not one of them -- it uses [`Self::list_entries`].
    pub fn list(&self) -> Result<Vec<LoadedHost>, RegistryError> {
        self.fetch_listing()?
            .into_iter()
            .map(|record| {
                let suffix = record.key.strip_prefix(HOST_PREFIX).ok_or_else(|| {
                    RegistryError::CorruptRecord("host key has the wrong prefix".to_string())
                })?;
                let name = HostName::new(suffix.to_string()).map_err(as_corrupt)?;
                decode_storage_record(record, &name)
            })
            .collect()
    }

    /// List every record in stable key order, one outcome per record.
    ///
    /// The daemon reconciles once before it serves, so if a single rotten
    /// record failed the listing the daemon would never start and nothing would
    /// be left to repair the record with (D18R R2a). Here a record that does not
    /// decode is data, not an error: it becomes [`RegistryListEntry::Corrupt`]
    /// and the other records still load.
    ///
    /// Store-wide failures (backend error, more than the host bound) have no
    /// per-record attribution and still fail the call.
    pub fn list_entries(&self) -> Result<Vec<RegistryListEntry>, RegistryError> {
        Ok(self
            .fetch_listing()?
            .into_iter()
            .map(|record| {
                let name = record
                    .key
                    .strip_prefix(HOST_PREFIX)
                    .and_then(|suffix| HostName::new(suffix.to_string()).ok());
                match name {
                    // The key is unusable, so the record cannot be attributed
                    // to a host. The key itself is deliberately not echoed.
                    None => RegistryListEntry::Corrupt(CorruptHostRecord {
                        host_name: None,
                        diagnostic: "host key is not a valid host record key".to_string(),
                        revision: record.revision,
                    }),
                    Some(name) => {
                        let revision = record.revision.clone();
                        match decode_storage_record(record, &name) {
                            Ok(loaded) => RegistryListEntry::Loaded(Box::new(loaded)),
                            Err(error) => RegistryListEntry::Corrupt(CorruptHostRecord {
                                diagnostic: bounded_diagnostic(&error),
                                host_name: Some(name),
                                revision,
                            }),
                        }
                    }
                }
            })
            .collect())
    }

    /// Fetch the bounded host listing shared by [`Self::list`] and
    /// [`Self::list_entries`].
    fn fetch_listing(&self) -> Result<Vec<StorageRecord>, RegistryError> {
        self.backend.initialize()?;
        let page = self.backend.list(
            REGISTRY_NAMESPACE,
            StorageListOptions {
                prefix: Some(HOST_PREFIX.to_string()),
                recursive: true,
                page_size: Some(MAX_HOSTS),
                cursor: None,
            },
        )?;
        if page.next_cursor.is_some() || page.records.len() > MAX_HOSTS {
            return Err(RegistryError::TooManyHosts);
        }
        Ok(page.records)
    }

    /// Replace one entry if it still has the caller's loaded revision.
    pub fn update(
        &self,
        loaded: &LoadedHost,
        replacement: &HostEntry,
    ) -> Result<LoadedHost, RegistryError> {
        let old_name = &loaded.entry.registration.host_name;
        if replacement.registration.host_name != *old_name {
            return Err(RegistryError::invalid(
                "host_name",
                "cannot change during an update",
            ));
        }
        if replacement.registration != loaded.entry.registration {
            return Err(RegistryError::invalid(
                "registration",
                "immutable package identity cannot change during an update",
            ));
        }
        let key = host_record_key(old_name);
        let input = host_put(&key, encode_host_entry(replacement))?
            .with_if_revision(Some(loaded.revision.clone()));
        match self.backend.put(input) {
            Ok(record) => decode_storage_record(record, old_name),
            Err(StorageError::Conflict { .. }) => {
                Err(RegistryError::ConcurrentUpdate(old_name.clone()))
            }
            Err(error) => Err(error.into()),
        }
    }

    /// CAS-replace package identity for a host whose durable intent is stopped.
    ///
    /// The replacement resets cached process observation because evidence for
    /// the previous package cannot describe the new one. Callers remain
    /// responsible for proving through fresh supervisor authority that the old
    /// process is absent or exited before invoking this storage transaction.
    pub fn replace_stopped_registration(
        &self,
        loaded: &LoadedHost,
        registration: HostRegistration,
        desired_state: DesiredState,
    ) -> Result<LoadedHost, RegistryError> {
        let old_name = &loaded.entry.registration.host_name;
        if registration.host_name != *old_name {
            return Err(RegistryError::invalid(
                "host_name",
                "cannot change during package replacement",
            ));
        }
        if loaded.entry.registration == registration && loaded.entry.desired_state == desired_state
        {
            return Ok(loaded.clone());
        }
        if loaded.entry.desired_state != DesiredState::Stopped {
            return Err(RegistryError::invalid(
                "desired_state",
                "must be stopped before package replacement",
            ));
        }
        let replacement = HostEntry::registered(registration, desired_state);
        let key = host_record_key(old_name);
        let input = host_put(&key, encode_host_entry(&replacement))?
            .with_if_revision(Some(loaded.revision.clone()));
        match self.backend.put(input) {
            Ok(record) => decode_storage_record(record, old_name),
            Err(StorageError::Conflict { .. }) => {
                Err(RegistryError::ConcurrentUpdate(old_name.clone()))
            }
            Err(error) => Err(error.into()),
        }
    }

    // ----- Repairing a corrupt record (D18R R2d) -----------------------------
    //
    // `load`, `register`, `update` and `deregister` all need a record that
    // decodes, so none of them can touch one that does not. The three methods
    // below are the only way to, and each one demands the revision the operator
    // was shown:
    //
    //   stored record              named revision     result
    //   -------------------------  -----------------  ----------------
    //   none                       any                HostNotFound
    //   any                        not the stored one ConcurrentUpdate
    //   decodes                    the stored one     NotCorrupt
    //   does not decode            the stored one     repaired (by CAS)
    //
    // So a valid record can never be removed or overwritten through them, not
    // even by an operator who names its revision exactly.

    /// The corrupt record stored under `name`, provided it is still the one at
    /// `expected`.
    pub fn load_corrupt(
        &self,
        name: &HostName,
        expected: &Revision,
    ) -> Result<CorruptHostRecord, RegistryError> {
        self.backend.initialize()?;
        let record = self
            .backend
            .get(REGISTRY_NAMESPACE, &host_record_key(name))?
            .ok_or_else(|| RegistryError::HostNotFound(name.clone()))?;
        if record.revision != *expected {
            return Err(RegistryError::ConcurrentUpdate(name.clone()));
        }
        match decode_storage_record(record, name) {
            Ok(_) => Err(RegistryError::NotCorrupt(name.clone())),
            Err(error) => Ok(CorruptHostRecord {
                diagnostic: bounded_diagnostic(&error),
                host_name: Some(name.clone()),
                revision: expected.clone(),
            }),
        }
    }

    /// Delete the corrupt record at `expected`. The delete carries the
    /// revision, so a write between the check and the delete wins.
    pub fn deregister_corrupt(
        &self,
        name: &HostName,
        expected: &Revision,
    ) -> Result<(), RegistryError> {
        self.load_corrupt(name, expected)?;
        match self
            .backend
            .delete(REGISTRY_NAMESPACE, &host_record_key(name), Some(expected))
        {
            Ok(()) => Ok(()),
            Err(StorageError::Conflict { .. }) => {
                Err(RegistryError::ConcurrentUpdate(name.clone()))
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Overwrite the corrupt record at `expected` with a fresh registration.
    ///
    /// Nothing of the old record survives, because nothing in it could be read:
    /// the observation, restart ledger and any quarantine start over.
    pub fn replace_corrupt(
        &self,
        entry: &HostEntry,
        expected: &Revision,
    ) -> Result<LoadedHost, RegistryError> {
        let name = &entry.registration.host_name;
        self.load_corrupt(name, expected)?;
        let key = host_record_key(name);
        let input =
            host_put(&key, encode_host_entry(entry))?.with_if_revision(Some(expected.clone()));
        match self.backend.put(input) {
            Ok(record) => decode_storage_record(record, name),
            Err(StorageError::Conflict { .. }) => {
                Err(RegistryError::ConcurrentUpdate(name.clone()))
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Deregister exactly the revision the caller inspected.
    pub fn deregister(&self, loaded: &LoadedHost) -> Result<(), RegistryError> {
        let name = &loaded.entry.registration.host_name;
        match self.backend.delete(
            REGISTRY_NAMESPACE,
            &host_record_key(name),
            Some(&loaded.revision),
        ) {
            Ok(()) => Ok(()),
            Err(StorageError::Conflict { .. }) => {
                Err(RegistryError::ConcurrentUpdate(name.clone()))
            }
            Err(error) => Err(error.into()),
        }
    }
}

/// Stable storage key for one host.
pub fn host_record_key(name: &HostName) -> String {
    format!("{HOST_PREFIX}{}", name.as_str())
}

/// Encode one bounded version-2 host record.
pub fn encode_host_entry(entry: &HostEntry) -> Vec<u8> {
    let mut output = Vec::with_capacity(192);
    output.extend_from_slice(MAGIC);
    output.push(VERSION);
    push_string_u16(&mut output, entry.registration.host_name.as_str());
    push_string_u16(&mut output, entry.registration.package_path.as_str());
    output.extend_from_slice(&entry.registration.package_hash);
    output.push(restart_policy_tag(entry.registration.restart_policy));
    output.push(match entry.desired_state {
        DesiredState::Running => 1,
        DesiredState::Stopped => 2,
    });
    encode_status(&mut output, &entry.observation.status);
    push_option_u32(&mut output, entry.observation.process_id);
    push_option_u64(&mut output, entry.observation.started_at_ns);
    push_option_u64(&mut output, entry.observation.last_heartbeat_ns);
    match entry.observation.control_channel_id {
        Some(channel_id) => {
            output.push(1);
            output.extend_from_slice(&channel_id.0);
        }
        None => output.push(0),
    }
    let restarts = entry.observation.restarts;
    output.extend_from_slice(&restarts.count().to_be_bytes());
    push_option_u64(&mut output, restarts.last_restart_ns());
    // Version 2 appends the restart-intensity window. Appending rather than
    // interleaving is what lets *this* decoder stop early on a version-1
    // record. It does nothing for a version-1 binary, which rejects a version-2
    // record on the version byte before reaching any field at all.
    //
    // The window is written as one presence byte followed by all three of its
    // parts, mirroring the type: a reader can no more reconstruct two thirds of
    // a window than a caller can construct one.
    match restarts.window() {
        Some(window) => {
            output.push(1);
            output.extend_from_slice(&window.boot_id().to_be_bytes());
            output.extend_from_slice(&window.start_ns().to_be_bytes());
            output.extend_from_slice(&window.restarts().to_be_bytes());
        }
        None => output.push(0),
    }
    output
}

/// Decode one strict host record, version 1 or 2.
pub fn decode_host_entry(bytes: &[u8]) -> Result<HostEntry, RegistryError> {
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(RegistryError::CorruptRecord(
            "record exceeds the 8192-byte bound".to_string(),
        ));
    }
    let mut reader = Reader::new(bytes);
    if reader.take(4)? != MAGIC {
        return Err(RegistryError::CorruptRecord("invalid magic".to_string()));
    }
    let version = reader.u8()?;
    if !(MIN_READABLE_VERSION..=VERSION).contains(&version) {
        return Err(RegistryError::CorruptRecord(
            "unsupported version".to_string(),
        ));
    }
    let host_name = HostName::new(reader.string_u16(MAX_HOST_NAME_BYTES)?).map_err(as_corrupt)?;
    let package_path =
        PackagePath::new(reader.string_u16(MAX_PACKAGE_PATH_BYTES)?).map_err(as_corrupt)?;
    let mut package_hash = [0u8; 32];
    package_hash.copy_from_slice(reader.take(32)?);
    let restart_policy = match reader.u8()? {
        1 => RestartPolicy::Always,
        2 => RestartPolicy::OnFailure,
        3 => RestartPolicy::Never,
        _ => {
            return Err(RegistryError::CorruptRecord(
                "invalid restart policy".to_string(),
            ))
        }
    };
    let desired_state = match reader.u8()? {
        1 => DesiredState::Running,
        2 => DesiredState::Stopped,
        _ => {
            return Err(RegistryError::CorruptRecord(
                "invalid desired state".to_string(),
            ))
        }
    };
    let status = decode_status(&mut reader, version)?;
    let process_id = reader.option_u32()?;
    let started_at_ns = reader.option_u64()?;
    let last_heartbeat_ns = reader.option_u64()?;
    let control_channel_id = match reader.u8()? {
        0 => None,
        1 => {
            let mut bytes = [0u8; 16];
            bytes.copy_from_slice(reader.take(16)?);
            Some(ChannelId(bytes))
        }
        _ => {
            return Err(RegistryError::CorruptRecord(
                "invalid channel option".to_string(),
            ))
        }
    };
    let restart_count = reader.u32()?;
    let last_restart_ns = reader.option_u64()?;
    // Version 1 ends here. Its records predate the restart-intensity window, so
    // they decode with it closed -- a host never counted against a window has
    // used none of it.
    let window = if version >= 2 {
        match reader.u8()? {
            0 => None,
            1 => {
                // Bound in order rather than passed inline: two of the three
                // parts are `u64` and swapping them would still typecheck.
                let boot_id = reader.u64()?;
                let start_ns = reader.u64()?;
                let restarts = reader.u32()?;
                Some(RestartWindow::new(boot_id, start_ns, restarts).map_err(as_corrupt)?)
            }
            _ => {
                return Err(RegistryError::CorruptRecord(
                    "invalid restart window option".to_string(),
                ))
            }
        }
    } else {
        None
    };
    reader.finish()?;
    let restarts =
        RestartLedger::new(restart_count, last_restart_ns, window).map_err(as_corrupt)?;
    let observation = HostObservation::new(
        status,
        process_id,
        started_at_ns,
        last_heartbeat_ns,
        control_channel_id,
        restarts,
    )
    .map_err(as_corrupt)?;
    Ok(HostEntry::new(
        HostRegistration::new(host_name, package_path, package_hash, restart_policy),
        desired_state,
        observation,
    ))
}

fn host_put(key: &str, body: Vec<u8>) -> Result<StoragePutInput, StorageError> {
    StoragePutInput::new(
        REGISTRY_NAMESPACE,
        key,
        HOST_CONTENT_TYPE,
        JsonValue::Object(Vec::new()),
        body,
    )
}

fn decode_storage_record(
    record: StorageRecord,
    expected: &HostName,
) -> Result<LoadedHost, RegistryError> {
    if record.namespace != REGISTRY_NAMESPACE {
        return Err(RegistryError::CorruptRecord("wrong namespace".to_string()));
    }
    if record.key != host_record_key(expected) {
        return Err(RegistryError::CorruptRecord(
            "host key mismatch".to_string(),
        ));
    }
    if record.content_type != HOST_CONTENT_TYPE {
        return Err(RegistryError::CorruptRecord(
            "wrong content type".to_string(),
        ));
    }
    let entry = decode_host_entry(&record.body)?;
    if entry.registration.host_name != *expected {
        return Err(RegistryError::CorruptRecord(
            "body host name disagrees with storage key".to_string(),
        ));
    }
    Ok(LoadedHost {
        entry,
        revision: record.revision,
    })
}

fn validate_uuid_v7(channel_id: ChannelId) -> Result<(), RegistryError> {
    if channel_id.0[6] >> 4 != 7 || channel_id.0[8] & 0xc0 != 0x80 {
        return Err(RegistryError::invalid(
            "control_channel_id",
            "must be a canonical UUID v7",
        ));
    }
    Ok(())
}

fn validate_reason(reason: &str) -> Result<(), RegistryError> {
    if reason.is_empty() || reason.len() > MAX_REASON_BYTES {
        return Err(RegistryError::invalid(
            "quarantine_reason",
            "must contain between 1 and 512 UTF-8 bytes",
        ));
    }
    if reason.chars().any(char::is_control) {
        return Err(RegistryError::invalid(
            "quarantine_reason",
            "must not contain control characters",
        ));
    }
    Ok(())
}

/// Render a decode failure for a report: truncated on a character boundary.
fn bounded_diagnostic(error: &RegistryError) -> String {
    let mut text = error.to_string();
    if text.len() > MAX_DIAGNOSTIC_BYTES {
        let mut end = MAX_DIAGNOSTIC_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

fn as_corrupt(error: RegistryError) -> RegistryError {
    RegistryError::CorruptRecord(error.to_string())
}

fn restart_policy_tag(policy: RestartPolicy) -> u8 {
    match policy {
        RestartPolicy::Always => 1,
        RestartPolicy::OnFailure => 2,
        RestartPolicy::Never => 3,
    }
}

fn encode_status(output: &mut Vec<u8>, status: &HostStatus) {
    match status {
        HostStatus::Starting => output.push(1),
        HostStatus::Running => output.push(2),
        HostStatus::Restarting => output.push(3),
        HostStatus::Stopping => output.push(4),
        HostStatus::Stopped => output.push(5),
        HostStatus::Crashed { exit_code } => {
            output.push(6);
            match exit_code {
                Some(code) => {
                    output.push(1);
                    output.extend_from_slice(&code.to_be_bytes());
                }
                None => output.push(0),
            }
        }
        HostStatus::Quarantined { until, reason } => {
            output.push(7);
            match until {
                QuarantineDeadline::Permanent => output.push(0),
                QuarantineDeadline::Until { boot_id, ns } => {
                    output.push(1);
                    output.extend_from_slice(&boot_id.to_be_bytes());
                    output.extend_from_slice(&ns.to_be_bytes());
                }
                QuarantineDeadline::Lapsed => output.push(2),
            }
            push_string_u16(output, reason);
        }
    }
}

fn decode_status(reader: &mut Reader<'_>, version: u8) -> Result<HostStatus, RegistryError> {
    match reader.u8()? {
        1 => Ok(HostStatus::Starting),
        2 => Ok(HostStatus::Running),
        3 => Ok(HostStatus::Restarting),
        4 => Ok(HostStatus::Stopping),
        5 => Ok(HostStatus::Stopped),
        6 => {
            let exit_code = match reader.u8()? {
                0 => None,
                1 => Some(reader.i32()?),
                _ => {
                    return Err(RegistryError::CorruptRecord(
                        "invalid exit-code option".to_string(),
                    ))
                }
            };
            Ok(HostStatus::Crashed { exit_code })
        }
        7 if version < 2 => {
            // Version 1: a bare `u64`, with `u64::MAX` meaning "never lifts".
            let until_ns = reader.u64()?;
            Ok(HostStatus::Quarantined {
                until: if until_ns == u64::MAX {
                    QuarantineDeadline::Permanent
                } else {
                    QuarantineDeadline::Lapsed
                },
                reason: reader.string_u16(MAX_REASON_BYTES)?,
            })
        }
        7 => {
            let until = match reader.u8()? {
                0 => QuarantineDeadline::Permanent,
                1 => {
                    let boot_id = reader.u64()?;
                    let ns = reader.u64()?;
                    QuarantineDeadline::Until { boot_id, ns }
                }
                2 => QuarantineDeadline::Lapsed,
                _ => {
                    return Err(RegistryError::CorruptRecord(
                        "invalid quarantine deadline".to_string(),
                    ))
                }
            };
            Ok(HostStatus::Quarantined {
                until,
                reason: reader.string_u16(MAX_REASON_BYTES)?,
            })
        }
        _ => Err(RegistryError::CorruptRecord(
            "invalid host status".to_string(),
        )),
    }
}

fn push_string_u16(output: &mut Vec<u8>, value: &str) {
    output.extend_from_slice(&(value.len() as u16).to_be_bytes());
    output.extend_from_slice(value.as_bytes());
}

fn push_option_u32(output: &mut Vec<u8>, value: Option<u32>) {
    match value {
        Some(value) => {
            output.push(1);
            output.extend_from_slice(&value.to_be_bytes());
        }
        None => output.push(0),
    }
}

fn push_option_u64(output: &mut Vec<u8>, value: Option<u64>) {
    match value {
        Some(value) => {
            output.push(1);
            output.extend_from_slice(&value.to_be_bytes());
        }
        None => output.push(0),
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8], RegistryError> {
        let end = self
            .position
            .checked_add(length)
            .ok_or_else(|| RegistryError::CorruptRecord("record length overflow".to_string()))?;
        if end > self.bytes.len() {
            return Err(RegistryError::CorruptRecord("truncated record".to_string()));
        }
        let slice = &self.bytes[self.position..end];
        self.position = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, RegistryError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, RegistryError> {
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(self.take(4)?);
        Ok(u32::from_be_bytes(bytes))
    }

    fn i32(&mut self) -> Result<i32, RegistryError> {
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(self.take(4)?);
        Ok(i32::from_be_bytes(bytes))
    }

    fn u64(&mut self) -> Result<u64, RegistryError> {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(self.take(8)?);
        Ok(u64::from_be_bytes(bytes))
    }

    fn option_u32(&mut self) -> Result<Option<u32>, RegistryError> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.u32()?)),
            _ => Err(RegistryError::CorruptRecord(
                "invalid u32 option".to_string(),
            )),
        }
    }

    fn option_u64(&mut self) -> Result<Option<u64>, RegistryError> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.u64()?)),
            _ => Err(RegistryError::CorruptRecord(
                "invalid u64 option".to_string(),
            )),
        }
    }

    fn string_u16(&mut self, maximum: usize) -> Result<String, RegistryError> {
        let mut length = [0u8; 2];
        length.copy_from_slice(self.take(2)?);
        let length = usize::from(u16::from_be_bytes(length));
        if length > maximum {
            return Err(RegistryError::CorruptRecord(
                "string exceeds its field bound".to_string(),
            ));
        }
        let value = core::str::from_utf8(self.take(length)?)
            .map_err(|_| RegistryError::CorruptRecord("invalid UTF-8".to_string()))?;
        Ok(value.to_string())
    }

    fn finish(self) -> Result<(), RegistryError> {
        if self.position != self.bytes.len() {
            return Err(RegistryError::CorruptRecord(
                "unexpected trailing bytes".to_string(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use storage_core::InMemoryStorageBackend;
    use storage_local_folder::LocalFolderStorageBackend;

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn name(value: &str) -> HostName {
        HostName::new(value).unwrap()
    }

    fn channel_id() -> ChannelId {
        let mut bytes = [0u8; 16];
        bytes[0..6].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
        bytes[6] = 0x70;
        bytes[8] = 0x80;
        ChannelId(bytes)
    }

    fn registration(host: &str, hash_byte: u8) -> HostRegistration {
        HostRegistration::new(
            name(host),
            PackagePath::new(format!("agents/{host}.agent")).unwrap(),
            [hash_byte; 32],
            RestartPolicy::OnFailure,
        )
    }

    /// A fixed daemon-run identity for tests that never model a restart.
    const BOOT_ID: u64 = 0xD18;

    /// Build a ledger for a test observation, panicking on a half-open pair.
    fn ledger(count: u32, last_restart_ns: Option<u64>) -> RestartLedger {
        RestartLedger::new(count, last_restart_ns, None).expect("a valid restart pair")
    }

    fn running_entry(host: &str) -> HostEntry {
        let observation = HostObservation::new(
            HostStatus::Running,
            Some(42),
            Some(100),
            Some(110),
            Some(channel_id()),
            ledger(1, Some(90)),
        )
        .unwrap();
        HostEntry::new(registration(host, 7), DesiredState::Running, observation)
    }

    fn temporary_directory(label: &str) -> std::path::PathBuf {
        let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "chief-service-registry-{label}-{}-{now}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn names_paths_and_observations_fail_closed() {
        for invalid in ["", "a", "Upper", "-host", "host_name"] {
            assert!(HostName::new(invalid).is_err(), "accepted {invalid:?}");
        }
        assert!(PackagePath::new("").is_err());
        assert!(PackagePath::new("agent\npath").is_err());
        assert!(HostObservation::new(
            HostStatus::Running,
            Some(0),
            Some(1),
            Some(1),
            Some(channel_id()),
            ledger(0, None)
        )
        .is_err());
        assert!(HostObservation::new(
            HostStatus::Running,
            Some(1),
            Some(2),
            Some(1),
            Some(channel_id()),
            ledger(0, None)
        )
        .is_err());
        assert!(HostObservation::new(
            HostStatus::Stopped,
            Some(1),
            None,
            None,
            None,
            ledger(0, None)
        )
        .is_err());
    }

    #[test]
    fn codec_round_trips_every_status_shape() {
        let statuses = vec![
            HostStatus::Starting,
            HostStatus::Running,
            HostStatus::Restarting,
            HostStatus::Stopping,
            HostStatus::Stopped,
            HostStatus::Crashed { exit_code: None },
            HostStatus::Crashed {
                exit_code: Some(-9),
            },
            // Every deadline variant, not just one. An earlier version of this
            // test covered `Until` alone while claiming "every status shape" in
            // its name, and missed that `Lapsed` encoded to a tag the decoder
            // rejected -- an asymmetry that destroys the record it is asked to
            // save, and then stops the daemon that reads it back.
            HostStatus::Quarantined {
                until: QuarantineDeadline::Permanent,
                reason: "panic threshold".to_string(),
            },
            HostStatus::Quarantined {
                until: QuarantineDeadline::Until {
                    boot_id: 0xD18,
                    ns: 999,
                },
                reason: "panic threshold".to_string(),
            },
            HostStatus::Quarantined {
                until: QuarantineDeadline::Lapsed,
                reason: "panic threshold".to_string(),
            },
        ];
        for status in statuses {
            let active = matches!(status, HostStatus::Running);
            let observation = HostObservation::new(
                status.clone(),
                active.then_some(42),
                active.then_some(100),
                active.then_some(110),
                active.then_some(channel_id()),
                ledger(0, None),
            )
            .unwrap();
            let entry = HostEntry::new(
                registration("mail-host", 3),
                DesiredState::Running,
                observation,
            );
            let decoded = decode_host_entry(&encode_host_entry(&entry))
                .unwrap_or_else(|error| panic!("{status:?} must round trip: {error}"));
            assert_eq!(decoded.observation().status(), &status);
        }
    }

    #[test]
    fn codec_rejects_every_truncated_prefix_and_trailing_bytes() {
        let encoded = encode_host_entry(&running_entry("mail-host"));
        for length in 0..encoded.len() {
            assert!(
                decode_host_entry(&encoded[..length]).is_err(),
                "accepted {length}"
            );
        }
        let mut padded = encoded;
        padded.push(0);
        assert!(decode_host_entry(&padded).is_err());
    }

    #[test]
    fn codec_rejects_magic_version_uuid_and_size_corruption() {
        let entry = running_entry("mail-host");
        let mut encoded = encode_host_entry(&entry);
        encoded[0] ^= 1;
        assert!(decode_host_entry(&encoded).is_err());
        // 2 is the current version, so the unsupported cases are either side of
        // the readable range rather than a fixed neighbour of version 1.
        let mut encoded = encode_host_entry(&entry);
        encoded[4] = VERSION + 1;
        assert!(decode_host_entry(&encoded).is_err());
        let mut encoded = encode_host_entry(&entry);
        encoded[4] = MIN_READABLE_VERSION - 1;
        assert!(decode_host_entry(&encoded).is_err());
        let mut encoded = encode_host_entry(&entry);
        let channel_offset = encoded
            .windows(16)
            .position(|window| window == channel_id().0)
            .unwrap();
        encoded[channel_offset + 6] = 0x40;
        assert!(decode_host_entry(&encoded).is_err());
        assert!(decode_host_entry(&vec![0; MAX_RECORD_BYTES + 1]).is_err());
    }

    #[test]
    fn registration_lookup_and_listing_are_stable() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        registry
            .register(&HostEntry::registered(
                registration("zeta-host", 1),
                DesiredState::Running,
            ))
            .unwrap();
        registry
            .register(&HostEntry::registered(
                registration("alpha-host", 2),
                DesiredState::Stopped,
            ))
            .unwrap();
        let listed = registry.list().unwrap();
        let names: Vec<_> = listed
            .iter()
            .map(|loaded| loaded.entry().registration().host_name().as_str())
            .collect();
        assert_eq!(names, vec!["alpha-host", "zeta-host"]);
        assert!(registry.load(&name("missing-host")).unwrap().is_none());
    }

    /// Write raw bytes under a host key, bypassing the codec, the way bit rot
    /// or a restored backup would leave them.
    fn put_raw(backend: &InMemoryStorageBackend, key: &str, body: &[u8]) {
        backend.initialize().unwrap();
        backend
            .put(host_put(key, body.to_vec()).unwrap())
            .expect("raw record is storable");
    }

    #[test]
    fn list_entries_reports_a_corrupt_record_beside_good_ones() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        for host in ["alpha-host", "zeta-host"] {
            registry
                .register(&HostEntry::registered(
                    registration(host, 1),
                    DesiredState::Running,
                ))
                .unwrap();
        }
        put_raw(&backend, "hosts/middle-host", b"SECRET-not-a-record");

        // The strict listing keeps its all-or-nothing meaning.
        assert!(matches!(
            registry.list(),
            Err(RegistryError::CorruptRecord(_))
        ));

        let entries = registry.list_entries().unwrap();
        assert_eq!(entries.len(), 3);
        assert!(matches!(&entries[0], RegistryListEntry::Loaded(host)
            if host.entry().registration().host_name().as_str() == "alpha-host"));
        let RegistryListEntry::Corrupt(corrupt) = &entries[1] else {
            panic!("middle record must be corrupt");
        };
        assert_eq!(corrupt.host_name().unwrap().as_str(), "middle-host");
        assert!(!corrupt.diagnostic().is_empty());
        assert!(corrupt.diagnostic().len() <= MAX_DIAGNOSTIC_BYTES);
        assert!(!corrupt.diagnostic().contains("SECRET"));
        assert!(matches!(&entries[2], RegistryListEntry::Loaded(host)
            if host.entry().registration().host_name().as_str() == "zeta-host"));
    }

    #[test]
    fn list_entries_reports_an_unusable_key_without_echoing_it() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        registry
            .register(&HostEntry::registered(
                registration("alpha-host", 1),
                DesiredState::Running,
            ))
            .unwrap();
        put_raw(&backend, "hosts/Bad_KEY-leak", b"x");
        let entries = registry.list_entries().unwrap();
        assert_eq!(entries.len(), 2);
        let corrupt = entries
            .iter()
            .find_map(|entry| match entry {
                RegistryListEntry::Corrupt(corrupt) => Some(corrupt),
                RegistryListEntry::Loaded(_) => None,
            })
            .expect("the unusable key is reported");
        assert!(corrupt.host_name().is_none());
        assert!(!corrupt.diagnostic().contains("leak"));
        assert!(!corrupt.diagnostic().is_empty());
    }

    #[test]
    fn list_entries_matches_list_when_every_record_decodes() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        for host in ["zeta-host", "alpha-host"] {
            registry
                .register(&HostEntry::registered(
                    registration(host, 2),
                    DesiredState::Stopped,
                ))
                .unwrap();
        }
        let strict = registry.list().unwrap();
        let entries = registry.list_entries().unwrap();
        assert_eq!(strict.len(), entries.len());
        for (strict, entry) in strict.iter().zip(&entries) {
            match entry {
                RegistryListEntry::Loaded(loaded) => assert_eq!(&**loaded, strict),
                RegistryListEntry::Corrupt(_) => panic!("nothing is corrupt"),
            }
        }
        assert!(ServiceRegistry::new(&InMemoryStorageBackend::new())
            .list_entries()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn registration_is_idempotent_after_observation_changes() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let initial = HostEntry::registered(registration("mail-host", 7), DesiredState::Running);
        let loaded = registry.register(&initial).unwrap();
        let updated = registry
            .update(&loaded, &running_entry("mail-host"))
            .unwrap();
        let retried = registry.register(&initial).unwrap();
        assert_eq!(retried, updated);
    }

    #[test]
    fn conflicting_package_identity_is_rejected() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        registry
            .register(&HostEntry::registered(
                registration("mail-host", 1),
                DesiredState::Running,
            ))
            .unwrap();
        let error = registry
            .register(&HostEntry::registered(
                registration("mail-host", 2),
                DesiredState::Running,
            ))
            .unwrap_err();
        assert!(matches!(error, RegistryError::ConflictingRegistration(_)));
    }

    #[test]
    fn stale_updates_and_deletes_fail_cas() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let loaded = registry.register(&running_entry("mail-host")).unwrap();
        let stopped = loaded
            .entry()
            .clone()
            .with_desired_state(DesiredState::Stopped)
            .with_observation(HostObservation::stopped());
        registry.update(&loaded, &stopped).unwrap();
        assert!(matches!(
            registry.update(&loaded, &stopped),
            Err(RegistryError::ConcurrentUpdate(_))
        ));
        assert!(matches!(
            registry.deregister(&loaded),
            Err(RegistryError::ConcurrentUpdate(_))
        ));
    }

    #[test]
    fn deregistration_removes_the_loaded_revision() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let loaded = registry.register(&running_entry("mail-host")).unwrap();
        registry.deregister(&loaded).unwrap();
        assert!(registry.load(&name("mail-host")).unwrap().is_none());
    }

    #[test]
    fn immutable_registration_cannot_change_during_update() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let loaded = registry.register(&running_entry("mail-host")).unwrap();
        let replacement =
            HostEntry::registered(registration("mail-host", 99), DesiredState::Running);
        assert!(matches!(
            registry.update(&loaded, &replacement),
            Err(RegistryError::InvalidField { .. })
        ));
    }

    #[test]
    fn stopped_registration_replacement_is_cas_guarded_and_resets_observation() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let old = running_entry("mail-host").with_desired_state(DesiredState::Stopped);
        let loaded = registry.register(&old).unwrap();
        let replacement = registration("mail-host", 99);
        let replaced = registry
            .replace_stopped_registration(&loaded, replacement.clone(), DesiredState::Running)
            .unwrap();
        assert_eq!(replaced.entry().registration(), &replacement);
        assert_eq!(replaced.entry().desired_state(), DesiredState::Running);
        assert_eq!(replaced.entry().observation(), &HostObservation::stopped());
        assert_eq!(
            registry
                .replace_stopped_registration(&replaced, replacement, DesiredState::Running,)
                .unwrap(),
            replaced
        );
        assert!(matches!(
            registry.replace_stopped_registration(
                &loaded,
                registration("mail-host", 100),
                DesiredState::Stopped,
            ),
            Err(RegistryError::ConcurrentUpdate(_))
        ));
    }

    #[test]
    fn package_replacement_requires_stopped_intent_and_stable_name() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let running = registry.register(&running_entry("mail-host")).unwrap();
        assert!(matches!(
            registry.replace_stopped_registration(
                &running,
                registration("mail-host", 99),
                DesiredState::Running,
            ),
            Err(RegistryError::InvalidField {
                field: "desired_state",
                ..
            })
        ));
        let stopped = running
            .entry()
            .clone()
            .with_desired_state(DesiredState::Stopped);
        let stopped = registry.update(&running, &stopped).unwrap();
        assert!(matches!(
            registry.replace_stopped_registration(
                &stopped,
                registration("other-host", 99),
                DesiredState::Running,
            ),
            Err(RegistryError::InvalidField {
                field: "host_name",
                ..
            })
        ));
    }

    #[test]
    fn local_folder_restart_recovers_intent_and_observation() {
        let root = temporary_directory("restart");
        let expected = running_entry("mail-host");
        {
            let backend = LocalFolderStorageBackend::new(&root);
            let registry = ServiceRegistry::new(&backend);
            registry.register(&expected).unwrap();
        }
        {
            let backend = LocalFolderStorageBackend::new(&root);
            let registry = ServiceRegistry::new(&backend);
            let recovered = registry.load(&name("mail-host")).unwrap().unwrap();
            assert_eq!(recovered.entry(), &expected);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn storage_content_type_and_body_name_are_verified() {
        let backend = InMemoryStorageBackend::new();
        backend.initialize().unwrap();
        let entry = running_entry("mail-host");
        let key = host_record_key(&name("mail-host"));
        backend
            .put(
                StoragePutInput::new(
                    REGISTRY_NAMESPACE,
                    &key,
                    "application/octet-stream",
                    JsonValue::Object(Vec::new()),
                    encode_host_entry(&entry),
                )
                .unwrap(),
            )
            .unwrap();
        let registry = ServiceRegistry::new(&backend);
        assert!(matches!(
            registry.load(&name("mail-host")),
            Err(RegistryError::CorruptRecord(_))
        ));

        let backend = InMemoryStorageBackend::new();
        backend.initialize().unwrap();
        backend
            .put(host_put(&key, encode_host_entry(&running_entry("other-host"))).unwrap())
            .unwrap();
        let registry = ServiceRegistry::new(&backend);
        assert!(matches!(
            registry.load(&name("mail-host")),
            Err(RegistryError::CorruptRecord(_))
        ));
    }

    #[test]
    fn host_key_is_stable_and_namespaced() {
        assert_eq!(host_record_key(&name("mail-host")), "hosts/mail-host");
    }

    #[test]
    fn public_views_expose_the_persisted_contract() {
        let entry = running_entry("mail-host");
        let registration = entry.registration();
        assert_eq!(registration.host_name().to_string(), "mail-host");
        assert_eq!(
            registration.package_path().as_str(),
            "agents/mail-host.agent"
        );
        assert_eq!(registration.package_hash(), &[7; 32]);
        assert_eq!(registration.restart_policy(), RestartPolicy::OnFailure);
        assert_eq!(entry.desired_state(), DesiredState::Running);

        let observation = entry.observation();
        assert_eq!(observation.status(), &HostStatus::Running);
        assert_eq!(observation.process_id(), Some(42));
        assert_eq!(observation.started_at_ns(), Some(100));
        assert_eq!(observation.last_heartbeat_ns(), Some(110));
        assert_eq!(observation.control_channel_id(), Some(channel_id()));
        assert_eq!(observation.restart_count(), 1);
        assert_eq!(observation.last_restart_ns(), Some(90));

        let backend = InMemoryStorageBackend::new();
        let loaded = ServiceRegistry::new(&backend).register(&entry).unwrap();
        assert!(!loaded.revision().as_str().is_empty());
    }

    #[test]
    fn observation_validation_covers_restart_uuid_running_and_quarantine_rules() {
        assert!(HostObservation::new(
            HostStatus::Starting,
            None,
            None,
            Some(1),
            None,
            ledger(0, None)
        )
        .is_err());
        // The half-open restart pair is refused by the ledger, which is now
        // the only way to spell one.
        assert!(RestartLedger::new(1, None, None).is_err());
        assert!(RestartLedger::new(0, Some(1), None).is_err());
        assert!(HostObservation::new(
            HostStatus::Starting,
            None,
            None,
            None,
            Some(ChannelId([0; 16])),
            ledger(0, None)
        )
        .is_err());
        assert!(
            HostObservation::new(HostStatus::Running, None, None, None, None, ledger(0, None))
                .is_err()
        );
        assert!(HostObservation::new(
            HostStatus::Quarantined {
                until: QuarantineDeadline::Until {
                    boot_id: BOOT_ID,
                    ns: 5
                },
                reason: String::new(),
            },
            None,
            None,
            None,
            None,
            ledger(0, None)
        )
        .is_err());
        assert!(HostObservation::new(
            HostStatus::Quarantined {
                until: QuarantineDeadline::Until {
                    boot_id: BOOT_ID,
                    ns: 5
                },
                reason: "bad\nreason".to_string(),
            },
            None,
            None,
            None,
            None,
            ledger(0, None)
        )
        .is_err());
    }

    #[test]
    fn codec_rejects_invalid_tags_options_utf8_and_lengths() {
        let entry = running_entry("mail-host");
        let encoded = encode_host_entry(&entry);
        let host_length_offset = 5;
        let host_offset = host_length_offset + 2;
        let path_length_offset = host_offset + "mail-host".len();
        let path_offset = path_length_offset + 2;
        let restart_offset = path_offset + "agents/mail-host.agent".len() + 32;
        let desired_offset = restart_offset + 1;
        let status_offset = desired_offset + 1;
        let process_option_offset = status_offset + 1;
        let started_option_offset = process_option_offset + 1 + 4;
        let heartbeat_option_offset = started_option_offset + 1 + 8;
        let channel_option_offset = heartbeat_option_offset + 1 + 8;
        let last_restart_option_offset = channel_option_offset + 1 + 16 + 4;

        for (offset, invalid) in [
            (restart_offset, 9),
            (desired_offset, 9),
            (status_offset, 9),
            (process_option_offset, 2),
            (started_option_offset, 2),
            (heartbeat_option_offset, 2),
            (channel_option_offset, 2),
            (last_restart_option_offset, 2),
        ] {
            let mut malformed = encoded.clone();
            malformed[offset] = invalid;
            assert!(
                decode_host_entry(&malformed).is_err(),
                "accepted offset {offset}"
            );
        }

        let mut invalid_utf8 = encoded.clone();
        invalid_utf8[host_offset] = 0xff;
        assert!(decode_host_entry(&invalid_utf8).is_err());

        let mut oversized_path = encoded;
        oversized_path[path_length_offset..path_length_offset + 2]
            .copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(decode_host_entry(&oversized_path).is_err());

        let crashed = HostEntry::new(
            registration("mail-host", 7),
            DesiredState::Running,
            HostObservation::new(
                HostStatus::Crashed { exit_code: Some(9) },
                None,
                None,
                None,
                None,
                ledger(0, None),
            )
            .unwrap(),
        );
        let mut malformed_exit = encode_host_entry(&crashed);
        malformed_exit[status_offset + 1] = 2;
        assert!(decode_host_entry(&malformed_exit).is_err());
    }

    #[test]
    fn codec_round_trips_all_restart_and_desired_state_tags() {
        for policy in [
            RestartPolicy::Always,
            RestartPolicy::OnFailure,
            RestartPolicy::Never,
        ] {
            for desired in [DesiredState::Running, DesiredState::Stopped] {
                let registration = HostRegistration::new(
                    name("mail-host"),
                    PackagePath::new("agents/mail-host.agent").unwrap(),
                    [1; 32],
                    policy,
                );
                let entry = HostEntry::registered(registration, desired);
                assert_eq!(
                    decode_host_entry(&encode_host_entry(&entry)).unwrap(),
                    entry
                );
            }
        }
    }

    #[test]
    fn registry_errors_have_bounded_actionable_diagnostics() {
        let errors = vec![
            RegistryError::from(StorageError::Unavailable {
                message: "offline".to_string(),
            }),
            RegistryError::invalid("field", "bad"),
            RegistryError::HostNotFound(name("mail-host")),
            RegistryError::ConflictingRegistration(name("mail-host")),
            RegistryError::ConcurrentUpdate(name("mail-host")),
            RegistryError::CorruptRecord("bad bytes".to_string()),
            RegistryError::TooManyHosts,
        ];
        for error in errors {
            assert!(!error.to_string().is_empty());
        }
    }

    #[test]
    fn update_rejects_a_different_host_name() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let loaded = registry.register(&running_entry("mail-host")).unwrap();
        assert!(matches!(
            registry.update(&loaded, &running_entry("other-host")),
            Err(RegistryError::InvalidField {
                field: "host_name",
                ..
            })
        ));
    }

    #[test]
    fn reader_detects_position_overflow() {
        let mut reader = Reader {
            bytes: &[],
            position: usize::MAX,
        };
        assert!(reader.take(1).is_err());
    }

    /// A version-1 record still decodes, with the window closed.
    ///
    /// This is the property that keeps an upgrade from wiping a live registry,
    /// and it cannot be checked by round-tripping the current encoder: that
    /// only ever produces version-2 bytes. The v1 layout is therefore rebuilt
    /// by hand — truncating a v2 record at the point v1 ended, and relabelling
    /// the version byte.
    #[test]
    fn a_version_one_record_still_decodes_with_the_window_closed() {
        let entry = running_entry("legacy-host");
        let v2 = encode_host_entry(&entry);

        // v1 is v2 minus the appended window, which for a closed window is a
        // single absent tag byte.
        let trailing = 1;
        let mut v1 = v2[..v2.len() - trailing].to_vec();
        v1[4] = 1;

        let decoded = decode_host_entry(&v1).expect("a version-1 record must still decode");
        assert_eq!(decoded.observation().restart_window_start_ns(), None);
        assert_eq!(decoded.observation().restarts_in_window(), 0);
        assert_eq!(
            decoded.observation().restart_count(),
            entry.observation().restart_count(),
            "the fields version 1 did carry must survive unchanged"
        );
    }

    /// The window survives a round trip with all three of its parts.
    ///
    /// The boot id matters as much as the timestamp: without it a reader cannot
    /// tell a window opened four microseconds into *this* daemon run from one
    /// opened four microseconds into the last.
    #[test]
    fn the_restart_window_round_trips() {
        let entry = running_entry("windowed-host");
        let window = RestartWindow::new(0xFEED_BEEF, 4_000, 3).expect("a window with restarts");
        // Three restarts in the window means at least three in the lifetime
        // tally; the ledger refuses any other pairing.
        let restarts =
            RestartLedger::new(3, Some(90), Some(window)).expect("a valid restart ledger");
        let observation = HostObservation::new(
            HostStatus::Running,
            Some(42),
            Some(100),
            Some(110),
            Some(channel_id()),
            restarts,
        )
        .unwrap();
        let entry = HostEntry::new(
            entry.registration().clone(),
            entry.desired_state(),
            observation,
        );

        let decoded = decode_host_entry(&encode_host_entry(&entry)).expect("round trip");
        let decoded_window = decoded
            .observation()
            .restarts()
            .window()
            .expect("the window must survive");
        assert_eq!(decoded_window.boot_id(), 0xFEED_BEEF);
        assert_eq!(decoded_window.start_ns(), 4_000);
        assert_eq!(decoded_window.restarts(), 3);
    }

    /// A window recording no restarts is a window that should have been closed,
    /// so it cannot be built -- and a record claiming one is corrupt.
    #[test]
    fn an_empty_restart_window_is_rejected() {
        assert!(RestartWindow::new(1, 4_000, 0).is_err());

        // The same rule holds on the way in from disk. Hand-build a record
        // whose window tag says "present" but whose count is zero.
        let entry = running_entry("windowed-host");
        let window = RestartWindow::new(7, 4_000, 1).expect("a window with restarts");
        let restarts =
            RestartLedger::new(1, Some(90), Some(window)).expect("a valid restart ledger");
        let observation = HostObservation::new(
            HostStatus::Running,
            Some(42),
            Some(100),
            Some(110),
            Some(channel_id()),
            restarts,
        )
        .unwrap();
        let entry = HostEntry::new(
            entry.registration().clone(),
            entry.desired_state(),
            observation,
        );
        let mut bytes = encode_host_entry(&entry);
        let count_at = bytes.len() - 4;
        bytes[count_at..].copy_from_slice(&0u32.to_be_bytes());
        assert!(decode_host_entry(&bytes).is_err());
    }

    /// Every version-1 status shape still decodes, including the quarantine.
    ///
    /// The existing version-1 test used a `Running` entry, so it could not see
    /// that version 2 changed the *status body* as well as appending the
    /// window. Only the appended part was version-gated, and every version-1
    /// quarantine record became undecodable -- which fails the whole of
    /// `ServiceRegistry::list`, which fails the reconcile the daemon runs
    /// before it starts serving. One old record, and the daemon will not come
    /// up, with no control plane left to repair it.
    #[test]
    fn every_version_one_status_still_decodes() {
        // Version 1's quarantine body: a bare deadline, `u64::MAX` for "never".
        for (until_ns, expected) in [
            (u64::MAX, QuarantineDeadline::Permanent),
            (5_000, QuarantineDeadline::Lapsed),
            (0, QuarantineDeadline::Lapsed),
        ] {
            let entry = HostEntry::new(
                registration("mail-host", 3),
                DesiredState::Running,
                HostObservation::new(
                    HostStatus::Quarantined {
                        until: QuarantineDeadline::Permanent,
                        reason: "panic threshold".to_string(),
                    },
                    None,
                    None,
                    None,
                    None,
                    ledger(0, None),
                )
                .unwrap(),
            );
            let v2 = encode_host_entry(&entry);

            // Rebuild the record as version 1 would have written it: the
            // permanent tag byte becomes a bare u64, and the appended window
            // (one absent-tag byte) is dropped.
            // Walk the fixed prefix to the status tag rather than searching
            // for a byte value: a hash or a length can be 7 too.
            let u16_at = |bytes: &[u8], at: usize| {
                usize::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]))
            };
            let mut tag_at = 4 + 1;
            tag_at += 2 + u16_at(&v2, tag_at);
            tag_at += 2 + u16_at(&v2, tag_at);
            tag_at += 32 + 1 + 1;
            assert_eq!(v2[tag_at], 7, "the status tag must be the quarantine one");
            let mut v1 = v2[..=tag_at].to_vec();
            v1.extend_from_slice(&until_ns.to_be_bytes());
            // Everything after the version-2 deadline: the reason, minus the
            // trailing window tag.
            // The fixture encodes `Permanent`, whose version-2 body is a lone
            // tag byte.
            let deadline_bytes = 1;
            v1.extend_from_slice(&v2[tag_at + 1 + deadline_bytes..v2.len() - 1]);
            v1[4] = 1;

            let decoded = decode_host_entry(&v1).expect("a version-1 quarantine must decode");
            assert_eq!(
                decoded.observation().status(),
                &HostStatus::Quarantined {
                    until: expected,
                    reason: "panic threshold".to_string(),
                }
            );
        }
    }

    /// A deadline this daemon cannot place on its own clock counts as expired.
    #[test]
    fn a_lapsed_deadline_has_always_elapsed() {
        assert!(QuarantineDeadline::Lapsed.has_elapsed(BOOT_ID, 0));
        assert!(QuarantineDeadline::Lapsed.has_elapsed(0, u64::MAX));
    }

    // ----- Repairing a corrupt record (D18R R2d) ------------------------------

    /// A backend that lets another writer in just before a guarded write or
    /// delete: the window that only the backend's own CAS can close.
    struct RacingBackend {
        inner: InMemoryStorageBackend,
        rival: std::sync::Mutex<Option<Vec<u8>>>,
    }

    impl RacingBackend {
        fn let_the_rival_write(&self, key: &str) {
            if let Some(body) = self.rival.lock().unwrap().take() {
                put_raw(&self.inner, key, &body);
            }
        }
    }

    impl StorageBackend for RacingBackend {
        fn initialize(&self) -> Result<(), StorageError> {
            self.inner.initialize()
        }
        fn get(&self, namespace: &str, key: &str) -> Result<Option<StorageRecord>, StorageError> {
            self.inner.get(namespace, key)
        }
        fn put(&self, input: StoragePutInput) -> Result<StorageRecord, StorageError> {
            self.let_the_rival_write(&input.key);
            self.inner.put(input)
        }
        fn delete(
            &self,
            namespace: &str,
            key: &str,
            if_revision: Option<&Revision>,
        ) -> Result<(), StorageError> {
            self.let_the_rival_write(key);
            self.inner.delete(namespace, key, if_revision)
        }
        fn list(
            &self,
            namespace: &str,
            options: StorageListOptions,
        ) -> Result<storage_core::StoragePage, StorageError> {
            self.inner.list(namespace, options)
        }
        fn stat(
            &self,
            namespace: &str,
            key: &str,
        ) -> Result<Option<storage_core::StorageStat>, StorageError> {
            self.inner.stat(namespace, key)
        }
        fn acquire_lease(
            &self,
            name: &str,
            ttl_ms: u64,
        ) -> Result<Option<storage_core::StorageLease>, StorageError> {
            self.inner.acquire_lease(name, ttl_ms)
        }
    }

    const ROTTEN_KEY: &str = "hosts/rotten-host";

    fn rotten_name() -> HostName {
        HostName::new("rotten-host".to_string()).unwrap()
    }

    /// The revision an operator would be shown for the one corrupt record.
    fn listed_revision(registry: &ServiceRegistry<'_>) -> Revision {
        match registry.list_entries().unwrap().as_slice() {
            [RegistryListEntry::Corrupt(corrupt)] => corrupt.revision().clone(),
            other => panic!("expected one corrupt record, got {other:?}"),
        }
    }

    fn fresh_entry() -> HostEntry {
        HostEntry::registered(registration("rotten-host", 7), DesiredState::Stopped)
    }

    #[test]
    fn a_corrupt_record_can_be_deregistered_or_replaced_at_its_revision() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        put_raw(&backend, ROTTEN_KEY, b"SECRET-not-a-record");
        let revision = listed_revision(&registry);
        registry
            .deregister_corrupt(&rotten_name(), &revision)
            .unwrap();
        assert!(registry.list_entries().unwrap().is_empty());

        put_raw(&backend, ROTTEN_KEY, b"SECRET-not-a-record");
        let revision = listed_revision(&registry);
        let replaced = registry.replace_corrupt(&fresh_entry(), &revision).unwrap();
        assert_eq!(replaced.entry(), &fresh_entry());
        assert_eq!(registry.load(&rotten_name()).unwrap(), Some(replaced));
    }

    #[test]
    fn a_corrupt_repair_refuses_a_record_that_changed_since_it_was_listed() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        put_raw(&backend, ROTTEN_KEY, b"first damage");
        let stale = listed_revision(&registry);
        put_raw(&backend, ROTTEN_KEY, b"second damage");

        let changed = Err(RegistryError::ConcurrentUpdate(rotten_name()));
        assert_eq!(
            registry.deregister_corrupt(&rotten_name(), &stale),
            changed.clone()
        );
        assert_eq!(
            registry.replace_corrupt(&fresh_entry(), &stale).map(|_| ()),
            changed
        );
        assert_eq!(registry.list_entries().unwrap().len(), 1);
    }

    #[test]
    fn a_write_between_the_check_and_the_repair_wins() {
        for replace in [false, true] {
            let backend = RacingBackend {
                inner: InMemoryStorageBackend::new(),
                rival: std::sync::Mutex::new(None),
            };
            let registry = ServiceRegistry::new(&backend);
            put_raw(&backend.inner, ROTTEN_KEY, b"damage");
            let revision = listed_revision(&registry);
            let rewritten = encode_host_entry(&HostEntry::registered(
                registration("rotten-host", 9),
                DesiredState::Running,
            ));
            *backend.rival.lock().unwrap() = Some(rewritten.clone());

            let result = if replace {
                registry
                    .replace_corrupt(&fresh_entry(), &revision)
                    .map(|_| ())
            } else {
                registry.deregister_corrupt(&rotten_name(), &revision)
            };
            assert_eq!(result, Err(RegistryError::ConcurrentUpdate(rotten_name())));
            let survivor = registry.load(&rotten_name()).unwrap().unwrap();
            assert_eq!(encode_host_entry(survivor.entry()), rewritten);
        }
    }

    #[test]
    fn a_valid_record_is_never_removed_or_overwritten_by_a_corrupt_repair() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let valid = registry
            .register(&HostEntry::registered(
                registration("rotten-host", 1),
                DesiredState::Running,
            ))
            .unwrap();
        let refused = Err(RegistryError::NotCorrupt(rotten_name()));
        assert_eq!(
            registry.deregister_corrupt(&rotten_name(), valid.revision()),
            refused.clone()
        );
        assert_eq!(
            registry
                .replace_corrupt(&fresh_entry(), valid.revision())
                .map(|_| ()),
            refused
        );
        assert_eq!(registry.load(&rotten_name()).unwrap(), Some(valid));
    }

    #[test]
    fn a_corrupt_repair_of_a_missing_record_is_not_found() {
        let backend = InMemoryStorageBackend::new();
        let registry = ServiceRegistry::new(&backend);
        let revision = Revision::new("rev-1").unwrap();
        assert_eq!(
            registry.deregister_corrupt(&rotten_name(), &revision),
            Err(RegistryError::HostNotFound(rotten_name()))
        );
        assert_eq!(
            registry
                .replace_corrupt(&fresh_entry(), &revision)
                .map(|_| ()),
            Err(RegistryError::HostNotFound(rotten_name()))
        );
    }
}
