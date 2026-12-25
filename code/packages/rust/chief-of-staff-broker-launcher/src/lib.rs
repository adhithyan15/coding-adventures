//! # Launching and relaying to one agent's broker (D18S S-K1, S-K7; P2.6d-2a)
//!
//! The supervisor-side half of a broker's life, holding no key itself:
//!
//! ```text
//!   BrokerKeyFiles::slots_for(binding)   which key file goes on which descriptor
//!   abandon_pending_on_write_channels    give back what a dead broker reserved
//!   launch(program, binding, keys, ..)   open the key files, exec the verified
//!                                        binary with them on 3..3+n (on Windows,
//!                                        on its handle list), Bootstrap, and
//!                                        check Ready's public keys against the
//!                                        channel definitions
//!   spawn(program, binding, keys)        the same up to the exec, and no wait:
//!                                        a PendingBroker
//!   start_relay_launching(launch, ..)    the relay thread runs `spawn`, sends
//!                                        Bootstrap and checks Ready, then
//!                                        relays; its caller waits for none of
//!                                        it, neither the disk work (issue
//!                                        22659) nor the broker (issue 22645);
//!                                        the process arrives in a BrokerSlot
//!   BrokerChild                          the running broker, on any OS: its id,
//!                                        whether it has exited, and its end,
//!                                        which reports a failed revoke
//!   start_relay(broker, ..)              one thread: relay each channel request,
//!                                        answer each callback with the daemon's
//!                                        CallbackServer, deliver the response
//! ```
//!
//! Nothing here decides *when* a broker runs; the supervisor does (2b).
//! This crate makes each step correct on its own, and testable.
//!
//! ## The deadline counts only the broker's time
//!
//! A broker gets [`RelayConfig::deadline`] to answer a request. The clock
//! runs only while the relay waits on the broker. Time spent serving the
//! broker's callbacks, which is storage work in the daemon, is not charged
//! to it, so a slow disk never ends an honest broker.
//!
//! ## The binding is pinned
//!
//! Callbacks re-resolve the binding every time (S-K2). The resolver here
//! also requires the result to name the same pipeline and agent the broker
//! was launched for. A host rewired to another identity must not have its
//! old broker's callbacks authorized as the new agent.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chief_of_staff_broker_callbacks::{
    BindingResolver, CallbackServer, InFlight, LeftOpen, Violation,
};
use chief_of_staff_broker_protocol::{
    encode_to_broker, write_frame, FromBroker, KeyKind, KeySlot, ProtocolError, PublicKey, ToBroker,
};
use chief_of_staff_channel_crypto::ChannelId;
use chief_of_staff_channel_endpoints::{
    AgentId, ChannelDefinitionStore, ChannelLifecycle, MessageMetadataSource,
};
use chief_of_staff_channel_store::{ChannelStore, ChannelStoreError};
use chief_of_staff_host_control_protocol::{
    validate_data_plane_response, ChannelBindingAccess, DataPlaneRequest, DataPlaneResponse,
};
use chief_of_staff_pipeline_bindings::{HostPipelineBinding, PipelineId};
use storage_core::StorageBackend;

mod confinement;
mod grants;

pub use chief_of_staff_windows_sandbox::{GrantLedgerStore, SaveError, StoredRecord};
pub use confinement::{BrokerReleaseError, ConfinementFailure, ConfinementKind};
pub use grants::{StorageGrantLedger, GRANT_LEDGER_NAMESPACE};

/// A binary verified against its pinned digest (Linux, macOS and Windows).
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use chief_of_staff_spawn_isolation::{ReadGate, VerifiedExecutable, VerifyError};

// ---------------------------------------------------------------------------
// The program
// ---------------------------------------------------------------------------

/// What [`launch`] runs: the verified broker, and on macOS the verified
/// Seatbelt shim that installs its profile (D18S P2.7b).
///
/// ```text
///   Linux     broker                 the applier confines it between fork
///                                    and execveat
///   macOS     broker + shim          the shim, a fresh image, installs the
///                                    profile and then execs the broker
///   Windows   broker                 the applier creates it suspended in
///                                    its own AppContainer (P2.8b-2)
///   other     (no value can exist)   no verified launch yet (S-P3)
/// ```
///
/// Both binaries are re-verified through their descriptors at every launch.
#[derive(Debug)]
pub struct BrokerProgram {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    broker: VerifiedExecutable,
    /// Where the applier records the access entries it adds (issue 22162).
    #[cfg(windows)]
    grants: Ledger,
    #[cfg(target_os = "macos")]
    shim: VerifiedExecutable,
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    never: std::convert::Infallible,
}

/// The injected ledger, which a `Debug` program names and does not show.
#[cfg(windows)]
struct Ledger(Arc<dyn GrantLedgerStore>);

#[cfg(windows)]
impl std::fmt::Debug for Ledger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GrantLedgerStore")
    }
}

impl BrokerProgram {
    /// The broker alone: the Linux applier needs no shim.
    #[cfg(target_os = "linux")]
    pub fn new(broker: VerifiedExecutable) -> Self {
        Self { broker }
    }

    /// The broker, and the ledger its access grants are recorded in: no
    /// shim. The applier refuses a path that is not the file's final path at
    /// each launch, as it re-verifies the digest there.
    ///
    /// `grants` must be durable and the same from one daemon run to the
    /// next, or an entry a crash leaves behind is never found again. In
    /// production it is a [`StorageGrantLedger`], built by the daemon.
    #[cfg(windows)]
    pub fn new(broker: VerifiedExecutable, grants: Arc<dyn GrantLedgerStore>) -> Self {
        let grants = Ledger(grants);
        Self { broker, grants }
    }

    /// The broker and the shim that confines it, checked now as every
    /// launch will check them, so a layout that would refuse every launch
    /// is refused once, here.
    ///
    /// Refused ([`LaunchError::Confinement`]) when the shim is the broker:
    /// the same file, or the same bytes. A copy of the broker pinned as the
    /// shim would ignore the shim's instructions and run unconfined,
    /// holding the keys, so a matching digest is refused as well as a
    /// matching inode. Also refused when either path fails the macOS
    /// applier's path rules (canonical, owner-only ancestors, local volume).
    #[cfg(target_os = "macos")]
    pub fn new(broker: VerifiedExecutable, shim: VerifiedExecutable) -> Result<Self, LaunchError> {
        use std::os::unix::fs::MetadataExt;
        let identity = |program: &VerifiedExecutable| {
            program
                .descriptor()
                .and_then(|file| file.metadata())
                .map(|metadata| (metadata.dev(), metadata.ino()))
                .map_err(confinement::refused)
        };
        if broker.digest() == shim.digest() || identity(&broker)? == identity(&shim)? {
            return Err(confinement::refused("the shim is the broker"));
        }
        let program = Self { broker, shim };
        prepare_confinement(&program)?;
        Ok(program)
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Why a broker did not launch. No key or file content appears; only a
/// [`ConfinementFailure`] names paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchError {
    /// Two declarations for one key, or a channel declared in both
    /// directions.
    DuplicateKey,
    /// A bound channel has no key file declared for it.
    MissingKey,
    /// A key file could not be opened under the owner-only policy.
    KeyFile,
    /// The binary failed re-verification, or could not be spawned.
    Spawn,
    /// The broker did not send `Ready` in time, or exited first.
    NotReady,
    /// `Ready`'s public keys do not match the slots or the definitions.
    WrongKeys,
    /// Storage failed while checking or abandoning.
    Storage,
    /// No verified launch on this platform yet (S-P3).
    Unsupported,
    /// A directory holding secrets is open to someone else, or is not a
    /// directory reached without links (P2.6d-3).
    SecretDirectory,
    /// The broker's confinement could not be prepared or applied (P2.6d-3).
    Confinement(ConfinementFailure),
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Self::Confinement(failure) = self {
            return write!(f, "the broker's sandbox could not be set up: {failure}");
        }
        f.write_str(match self {
            Self::DuplicateKey => "broker key declared twice",
            Self::MissingKey => "a bound channel has no broker key",
            Self::KeyFile => "a broker key file was refused",
            Self::Spawn => "the broker could not be started",
            Self::NotReady => "the broker did not become ready",
            Self::WrongKeys => "the broker's keys do not match the channel definitions",
            Self::Storage => "storage failed during broker launch",
            Self::Unsupported => "verified broker launch is not supported on this platform",
            Self::SecretDirectory => "a directory holding secrets is not owner-only",
            Self::Confinement(_) => unreachable!("written above"),
        })
    }
}

impl std::error::Error for LaunchError {}

// ---------------------------------------------------------------------------
// Key files
// ---------------------------------------------------------------------------

/// One configured key file: whose, for which channel, which key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFileDeclaration {
    pub pipeline_id: PipelineId,
    pub agent_id: AgentId,
    pub channel_id: ChannelId,
    pub kind: KeyKind,
    pub path: PathBuf,
}

type AgentKey = (PipelineId, Vec<u8>);

/// Every configured key file, indexed by agent. It holds paths only.
#[derive(Clone, Debug, Default)]
pub struct BrokerKeyFiles {
    by_agent: BTreeMap<AgentKey, BTreeMap<(ChannelId, KeyKind), PathBuf>>,
    /// Directories holding other secrets (the vault's), checked owner-only
    /// with the key files' own directories before every launch (P2.6d-3).
    secret_directories: Vec<PathBuf>,
}

impl BrokerKeyFiles {
    /// Index `declarations`, refusing a key declared twice, or a channel
    /// with keys for both directions.
    pub fn new(declarations: Vec<KeyFileDeclaration>) -> Result<Self, LaunchError> {
        let mut by_agent: BTreeMap<AgentKey, BTreeMap<(ChannelId, KeyKind), PathBuf>> =
            BTreeMap::new();
        for declaration in declarations {
            let keys = by_agent
                .entry((
                    declaration.pipeline_id,
                    declaration.agent_id.as_bytes().to_vec(),
                ))
                .or_default();
            let reading = declaration.kind == KeyKind::ReceiverPrivateKey;
            let crosses = keys.keys().any(|(channel, kind)| {
                *channel == declaration.channel_id
                    && (*kind == KeyKind::ReceiverPrivateKey) != reading
            });
            if crosses
                || keys
                    .insert((declaration.channel_id, declaration.kind), declaration.path)
                    .is_some()
            {
                return Err(LaunchError::DuplicateKey);
            }
        }
        Ok(Self {
            by_agent,
            secret_directories: Vec::new(),
        })
    }

    /// Also check `directories` owner-only before every launch: the other
    /// places secrets live, such as the vault's storage (P2.6d-3).
    pub fn with_secret_directories(mut self, directories: Vec<PathBuf>) -> Self {
        self.secret_directories = directories;
        self
    }

    /// Check every directory in [`Self::secret_directories`] is owner-only,
    /// as each launch does (P2.6d-3). One that does not exist yet holds no
    /// secret yet, and is skipped; it is checked at the next launch after
    /// it appears (review round 1, L2). A daemon calls this at startup too,
    /// so a bad layout stops it there, not at every launch.
    pub fn check_secret_directories(&self) -> Result<(), LaunchError> {
        for directory in self.secret_directories() {
            match std::fs::symlink_metadata(&directory) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                _ => {}
            }
            chief_of_staff_daemon_secret_file::check_owner_only_directory(&directory)
                .map_err(|_| LaunchError::SecretDirectory)?;
        }
        Ok(())
    }

    /// Every directory that must be owner-only before a broker launches:
    /// those given to [`Self::with_secret_directories`], and the directory
    /// of every configured key file, each once.
    pub fn secret_directories(&self) -> Vec<PathBuf> {
        let mut directories: std::collections::BTreeSet<PathBuf> =
            self.secret_directories.iter().cloned().collect();
        for keys in self.by_agent.values() {
            for path in keys.values() {
                if let Some(parent) = path.parent() {
                    directories.insert(parent.to_path_buf());
                }
            }
        }
        directories.into_iter().collect()
    }

    /// The slots for `binding`'s channels, in channel order, each with its
    /// key file. A bound channel without its keys is refused here, before
    /// anything is spawned. Keys for channels the binding does not bind are
    /// not passed.
    pub fn slots_for(
        &self,
        binding: &HostPipelineBinding,
    ) -> Result<Vec<(KeySlot, PathBuf)>, LaunchError> {
        let keys = self.by_agent.get(&(
            binding.pipeline_id(),
            binding.agent_id().as_bytes().to_vec(),
        ));
        let mut channels: Vec<_> = binding
            .launch_bindings()
            .channels()
            .iter()
            .map(|channel| (ChannelId(channel.channel_id()), channel.access()))
            .collect();
        channels.sort();
        let mut slots = Vec::new();
        for (channel, access) in channels {
            let kinds: &[KeyKind] = match access {
                ChannelBindingAccess::Read => &[KeyKind::ReceiverPrivateKey],
                ChannelBindingAccess::Write => {
                    &[KeyKind::OriginatorSigningSeed, KeyKind::ChannelMasterKey]
                }
            };
            for kind in kinds {
                let path = keys
                    .and_then(|keys| keys.get(&(channel, *kind)))
                    .ok_or(LaunchError::MissingKey)?;
                slots.push((
                    KeySlot {
                        channel_id: channel,
                        kind: *kind,
                    },
                    path.clone(),
                ));
            }
        }
        Ok(slots)
    }
}

// ---------------------------------------------------------------------------
// Abandoning what a previous broker reserved
// ---------------------------------------------------------------------------

/// Abandon any pending append on `binding`'s write channels.
///
/// Call this only once the previous broker for the agent is killed and
/// reaped, and its relay thread joined. Commits run on that thread, so after
/// the join nothing can commit late against a reservation abandoned here.
/// Returns the channels where something was abandoned.
pub fn abandon_pending_on_write_channels(
    backend: &dyn StorageBackend,
    binding: &HostPipelineBinding,
) -> Result<Vec<ChannelId>, LaunchError> {
    let mut abandoned = Vec::new();
    for channel in binding.launch_bindings().channels() {
        if channel.access() != ChannelBindingAccess::Write {
            continue;
        }
        let id = ChannelId(channel.channel_id());
        match ChannelStore::new(backend, id).abandon_pending() {
            Ok(Some(_)) => abandoned.push(id),
            Ok(None) | Err(ChannelStoreError::NotInitialized) => {}
            Err(_) => return Err(LaunchError::Storage),
        }
    }
    Ok(abandoned)
}

// ---------------------------------------------------------------------------
// The Ready check
// ---------------------------------------------------------------------------

/// `Ready`'s public keys must be exactly the slots' public halves, in slot
/// order, and each must be the key the channel definition names for this
/// agent: a receiver's for a read channel, the originator's for a write
/// channel.
pub fn check_ready(
    backend: &dyn StorageBackend,
    binding: &HostPipelineBinding,
    slots: &[KeySlot],
    public_keys: &[PublicKey],
) -> Result<(), LaunchError> {
    let expected: Vec<(ChannelId, KeyKind)> = slots
        .iter()
        .filter(|slot| slot.kind != KeyKind::ChannelMasterKey)
        .map(|slot| (slot.channel_id, slot.kind))
        .collect();
    let reported: Vec<(ChannelId, KeyKind)> = public_keys
        .iter()
        .map(|key| (key.channel_id, key.kind))
        .collect();
    if expected != reported {
        return Err(LaunchError::WrongKeys);
    }
    let definitions = ChannelDefinitionStore::new(backend);
    let agent = binding.agent_id();
    for key in public_keys {
        let definition = definitions
            .load(key.channel_id)
            .map_err(|_| LaunchError::Storage)?
            .ok_or(LaunchError::WrongKeys)?;
        if definition.lifecycle() != ChannelLifecycle::Active {
            return Err(LaunchError::WrongKeys);
        }
        let matches = match key.kind {
            KeyKind::ReceiverPrivateKey => definition
                .receiver(agent)
                .is_some_and(|receiver| receiver.public_key == key.public_key),
            KeyKind::OriginatorSigningSeed => {
                definition.originator().agent_id == *agent
                    && definition.originator().public_key == key.public_key
            }
            KeyKind::ChannelMasterKey => false,
        };
        if !matches {
            return Err(LaunchError::WrongKeys);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Launch
// ---------------------------------------------------------------------------

/// A running broker process, on any platform (D18S P2.8b-2).
///
/// ```text
///   Unix      std's Child, in a session of its own: ending it kills the
///             session's group, then reaps
///   Windows   the applier's ConfinedChild, alone in a job: ending it
///             ends the job, then waits (bounded) for the exit
/// ```
///
/// The launcher, the relay and the supervisor hold this one type, so what
/// they do with a broker is the same code on every OS. It is created only
/// by [`spawn`] (and so by [`launch`]).
#[derive(Debug)]
pub struct BrokerChild {
    #[cfg(unix)]
    process: std::process::Child,
    #[cfg(windows)]
    process: chief_of_staff_windows_sandbox::ConfinedChild,
    #[cfg(not(any(unix, windows)))]
    never: std::convert::Infallible,
}

impl BrokerChild {
    /// The broker's process id: for the audit record and for tests.
    pub fn id(&self) -> u32 {
        #[cfg(any(unix, windows))]
        return self.process.id();
        #[cfg(not(any(unix, windows)))]
        match self.never {}
    }

    /// Whether the broker has exited, seen without reaping it. On Unix its
    /// pid, and so its group id, stays reserved for the kill in
    /// [`Self::end`]; on Windows the process handle is held until then.
    /// An error counts as not exited: [`Self::end`] still runs.
    pub fn has_exited(&mut self) -> bool {
        #[cfg(unix)]
        return matches!(
            chief_of_staff_spawn_isolation::has_exited(&self.process),
            Ok(true)
        );
        #[cfg(windows)]
        return matches!(self.process.try_wait(), Ok(Some(_)));
        #[cfg(not(any(unix, windows)))]
        match self.never {}
    }

    /// Kill the broker and anything it left behind, then reap it.
    ///
    /// On Unix: kill its session's group, then the child itself, then
    /// wait. On Windows, releasing the `ConfinedChild` ends its job, waits
    /// up to ten seconds for the exit and takes back its access entries; a
    /// broker that has not exited by then keeps its container's
    /// one-instance claim for good, so its agent's next broker is refused
    /// rather than run beside it.
    ///
    /// An error says an access entry could not be taken back (only Windows
    /// adds any). The broker is ended all the same, and the ledger still
    /// names the file, so the next launch tries again.
    pub fn end(self) -> Result<(), BrokerReleaseError> {
        #[cfg(unix)]
        {
            let mut child = self.process;
            let _ = chief_of_staff_spawn_isolation::kill_session(&child);
            let _ = child.kill();
            let _ = child.wait();
            Ok(())
        }
        #[cfg(windows)]
        return confinement::release(self.process);
        #[cfg(not(any(unix, windows)))]
        match self.never {}
    }
}

/// A broker that has been started and not yet asked to prove anything (issue
/// 22645): no Bootstrap has been sent to it, so no `Ready` has been checked.
///
/// ```text
///   spawn ──▶ PendingBroker ──┬─ launch waits here ──▶ LaunchedBroker
///                             └─ start_relay_launching: the relay thread waits
/// ```
///
/// It holds its agent's keys already, so whoever holds this value must end
/// it ([`Self::discard`]) or hand it to the relay.
pub struct PendingBroker {
    broker: LaunchedBroker,
    /// What the broker's `Ready` will be checked against.
    binding: HostPipelineBinding,
    slots: Vec<KeySlot>,
    /// The encoded Bootstrap message, still to be sent.
    bootstrap: Vec<u8>,
}

impl PendingBroker {
    /// The broker process, for the supervisor to watch, kill and reap.
    pub fn child(&mut self) -> &mut BrokerChild {
        self.broker.child()
    }

    /// Kill and reap a broker that will not be used after all, and close
    /// its pipes.
    pub fn discard(self) -> Result<(), BrokerReleaseError> {
        self.broker.discard()
    }

    /// Send Bootstrap and wait, on this thread, up to `ready_timeout` for a
    /// `Ready` that passes [`check_ready`]. On any failure the broker is
    /// ended and its pipes closed.
    fn await_ready(
        self,
        backend: &dyn StorageBackend,
        ready_timeout: Duration,
    ) -> Result<LaunchedBroker, LaunchError> {
        let Self {
            mut broker,
            binding,
            slots,
            bootstrap,
        } = self;
        let ready = write_frame(&mut broker.stdin, &bootstrap)
            .map_err(|_| LaunchError::NotReady)
            .and_then(|()| {
                let frame = broker.frames.recv_timeout(ready_timeout);
                accept_ready(frame, backend, &binding, &slots)
            });
        if let Err(error) = ready {
            // Why the launch failed is the error to report. A revoke that
            // fails here stays in the ledger, and the next launch says so.
            let _ = broker.discard();
            return Err(error);
        }
        Ok(broker)
    }
}

/// Judge the first thing a bootstrapped broker said (or did not say): only a
/// `Ready` that passes [`check_ready`] will do. Shared by the blocking
/// launch and the relay thread, so neither checks less than the other.
fn accept_ready(
    frame: Result<Result<FromBroker, ProtocolError>, RecvTimeoutError>,
    backend: &dyn StorageBackend,
    binding: &HostPipelineBinding,
    slots: &[KeySlot],
) -> Result<(), LaunchError> {
    match frame {
        Ok(Ok(FromBroker::Ready { public_keys })) => {
            check_ready(backend, binding, slots, &public_keys)
        }
        _ => Err(LaunchError::NotReady),
    }
}

/// A broker that has started and passed the `Ready` check.
pub struct LaunchedBroker {
    child: BrokerChild,
    stdin: Box<dyn std::io::Write + Send>,
    frames: Frames,
    reader: Option<JoinHandle<()>>,
}

impl LaunchedBroker {
    /// The broker process, for the supervisor to watch, kill and reap.
    pub fn child(&mut self) -> &mut BrokerChild {
        &mut self.child
    }

    /// Kill and reap a broker that will not be used after all, and close
    /// its pipes.
    pub fn discard(self) -> Result<(), BrokerReleaseError> {
        let (child, io) = self.into_parts();
        let ended = child.end();
        io.close();
        ended
    }

    /// Split into the process and the relay's I/O.
    fn into_parts(self) -> (BrokerChild, BrokerIo) {
        (
            self.child,
            BrokerIo {
                stdin: self.stdin,
                frames: self.frames,
                reader: self.reader,
            },
        )
    }
}

/// The broker's decoded output frames, as its reader delivers them. The
/// channel closes when the broker's output does.
pub type Frames = Receiver<Result<FromBroker, ProtocolError>>;

struct BrokerIo {
    stdin: Box<dyn std::io::Write + Send>,
    frames: Frames,
    reader: Option<JoinHandle<()>>,
}

impl BrokerIo {
    /// Close the broker's stdin and wait, bounded, for its reader. Call
    /// after the broker is killed: its stdout then closes, and the reader
    /// ends.
    fn close(mut self) {
        drop(self.stdin);
        drop(self.frames);
        if let Some(reader) = self.reader.take() {
            let _ = join_bounded(reader);
        }
    }
}

/// Frames to the broker, written by a thread of their own.
///
/// The relay never writes to the broker directly: a broker that stops
/// reading its stdin would otherwise block the relay in that write, where
/// no deadline runs. Through this writer, the relay only queues. A broker
/// that stops reading fills the queue and stops answering, which the
/// deadline catches. A failed write closes the queue, which the relay sees.
struct FrameWriter {
    frames: Option<SyncSender<Vec<u8>>>,
    thread: Option<JoinHandle<()>>,
}

impl FrameWriter {
    fn start(mut sink: Box<dyn std::io::Write + Send>) -> std::io::Result<Self> {
        // Two: an honest broker reads each frame before it answers, so at
        // most one is ever waiting.
        let (frames, queued) = mpsc::sync_channel::<Vec<u8>>(2);
        let thread = std::thread::Builder::new()
            .name("broker-stdin".into())
            .spawn(move || {
                while let Ok(body) = queued.recv() {
                    if write_frame(&mut sink, &body).is_err() {
                        return;
                    }
                }
            })?;
        Ok(Self {
            frames: Some(frames),
            thread: Some(thread),
        })
    }

    /// Queue `body`, without waiting. `false` if the queue is full or the
    /// writer has stopped.
    fn send(&self, body: Vec<u8>) -> bool {
        self.frames
            .as_ref()
            .is_some_and(|frames| frames.try_send(body).is_ok())
    }

    /// Stop the writer. A write still blocked ends when the broker is
    /// killed and its stdin breaks; the join is bounded.
    fn close(mut self) {
        self.frames = None;
        if let Some(thread) = self.thread.take() {
            let _ = join_bounded(thread);
        }
    }
}

/// Join `thread`, giving up after two seconds. A thread still blocked then
/// is left to finish on its own; it holds nothing that outlives it.
/// Returns whether it joined.
fn join_bounded(thread: JoinHandle<()>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !thread.is_finished() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = thread.join();
    true
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
/// Read the broker's frames on a thread of their own, so the relay can wait
/// on them with a deadline. The channel closes when the broker's stdout
/// does.
fn spawn_reader(
    mut stdout: impl std::io::Read + Send + 'static,
) -> std::io::Result<(Frames, JoinHandle<()>)> {
    use chief_of_staff_broker_protocol::{decode_from_broker, read_frame};
    let (frames, receiver) = mpsc::sync_channel(4);
    let reader = std::thread::Builder::new()
        .name("broker-out".into())
        .spawn(move || loop {
            let frame = read_frame(&mut stdout).and_then(|body| decode_from_broker(&body));
            let failed = frame.is_err();
            if frames.send(frame).is_err() || failed {
                return;
            }
        })?;
    Ok((receiver, reader))
}

/// [`spawn`] the broker, send Bootstrap, and wait up to `ready_timeout` for a
/// `Ready` that passes [`check_ready`]. On any failure the broker is killed
/// and reaped.
///
/// This blocks its caller. One who must not wait (the supervisor, under the
/// daemon's control-plane lock) uses [`start_relay_launching`].
pub fn launch(
    program: &BrokerProgram,
    binding: &HostPipelineBinding,
    keys: &BrokerKeyFiles,
    backend: &dyn StorageBackend,
    ready_timeout: Duration,
) -> Result<LaunchedBroker, LaunchError> {
    spawn(program, binding, keys)?.await_ready(backend, ready_timeout)
}

/// Check the secret directories, open `binding`'s key files, and start
/// `program` confined and holding them at 3..3+n. Nothing is sent to it and
/// nothing is waited for. On any failure the broker is killed and reaped.
///
/// The broker runs under [`broker_plan`], a plan with no capabilities.
///
/// ```text
///   Linux (P2.6d-3)  chief-of-staff-linux-sandbox: it can open no file by
///                    path, has no network, and can never exec
///   macOS (P2.7b)    chief-of-staff-macos-sandbox, through the shim, with
///                    the base profile only: it can read its own image,
///                    the system libraries and the few base entries (the
///                    random devices, /dev/null, metadata, the sysctl
///                    allow-list), has no network, cannot fork, and can
///                    exec only its own image
/// ```
///
/// What it holds is its keys, on those descriptors, and its pipes.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn spawn(
    program: &BrokerProgram,
    binding: &HostPipelineBinding,
    keys: &BrokerKeyFiles,
) -> Result<PendingBroker, LaunchError> {
    use std::os::fd::OwnedFd;
    use std::process::{Command, Stdio};

    // Before anything is opened: every directory holding secrets is
    // owner-only, as P2.6c's hard-link check assumes.
    keys.check_secret_directories()?;
    let slotted = keys.slots_for(binding)?;
    // Prepared from the verified descriptors, which it re-verifies.
    let confinement = prepare_confinement(program)?;
    let descriptors = slotted
        .iter()
        .map(|(_, path)| {
            chief_of_staff_daemon_secret_file::open_owner_only_secret(path)
                .map(OwnedFd::from)
                .map_err(|_| LaunchError::KeyFile)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let slots: Vec<KeySlot> = slotted.into_iter().map(|(slot, _)| slot).collect();

    let mut command = Command::new("chief-of-staff-agent-broker");
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .env_clear();
    confinement
        .apply_inheriting(&mut command, descriptors)
        .map_err(confinement::refused)?;
    // Under the spawn lock, as every supervisor spawn is (D18S P2.8b-1).
    let spawned = chief_of_staff_spawn_isolation::spawn(&mut command);
    // The command holds the parked key descriptors; dropping it closes
    // this process's last copies.
    drop(command);
    let mut process = spawned.map_err(|_| LaunchError::Spawn)?;
    let pipes = (process.stdin.take(), process.stdout.take());
    pending(BrokerChild { process }, pipes, binding, slots)
}

/// The same on Windows (D18S P2.8b-2): the applier creates the broker
/// suspended in its own AppContainer (`chief-of-staff-broker.<hex>`, never
/// its agent's), alone in a job, holding exactly the key handles on its
/// handle list, their values named in `CHIEF_OF_STAFF_HANDLES` in slot
/// order. Its token and image are checked before its first instruction.
///
/// ```text
///   Windows (P2.8b-2)  chief-of-staff-windows-sandbox: an LPAC container
///                      with no capabilities: no network, no file outside
///                      what every LPAC may read, no child process, its
///                      own one-process job
/// ```
#[cfg(windows)]
pub fn spawn(
    program: &BrokerProgram,
    binding: &HostPipelineBinding,
    keys: &BrokerKeyFiles,
) -> Result<PendingBroker, LaunchError> {
    use chief_of_staff_windows_sandbox::{SpawnRequest, WindowsConfinement};
    use std::os::windows::io::OwnedHandle;

    keys.check_secret_directories()?;
    let slotted = keys.slots_for(binding)?;
    // Prepared from the verified handle, which it re-verifies; the
    // container is the broker's, over the agent's id.
    let agent = binding.agent_id().as_bytes();
    let confinement = WindowsConfinement::prepare_verified_broker(
        &broker_plan()?,
        &program.broker,
        agent,
        Arc::clone(&program.grants.0),
    )
    .map_err(|error| {
        let container = chief_of_staff_windows_sandbox::broker_container_name(agent);
        confinement::windows_refused(container, &error)
    })?;
    // Each opened under the owner-only policy, sharing read only; the
    // broker checks that policy again on the handle it inherits.
    let handles = slotted
        .iter()
        .map(|(_, path)| {
            chief_of_staff_daemon_secret_file::open_owner_only_secret(path)
                .map(OwnedHandle::from)
                .map_err(|_| LaunchError::KeyFile)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let slots: Vec<KeySlot> = slotted.into_iter().map(|(slot, _)| slot).collect();
    // The applier takes the spawn lock itself, over its whole inheritable
    // span, and closes this process's copies of the handles before
    // releasing it (P2.8b-1).
    let mut process = confinement
        .spawn(SpawnRequest {
            inherited: handles,
            ..SpawnRequest::default()
        })
        .map_err(|_| LaunchError::Spawn)?;
    let pipes = (process.stdin.take(), process.stdout.take());
    pending(BrokerChild { process }, pipes, binding, slots)
}

/// Wrap a just-started broker's pipes, and encode the Bootstrap it is still
/// to be sent: the part of [`spawn`] every platform shares. On any failure
/// the broker is ended and its pipes closed.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn pending(
    child: BrokerChild,
    pipes: (
        Option<impl std::io::Write + Send + 'static>,
        Option<impl std::io::Read + Send + 'static>,
    ),
    binding: &HostPipelineBinding,
    slots: Vec<KeySlot>,
) -> Result<PendingBroker, LaunchError> {
    // In each failure here, why the launch failed is the error to report; a
    // revoke that fails too is found again by the next launch.
    let (Some(stdin), Some(stdout)) = pipes else {
        let _ = child.end();
        return Err(LaunchError::Spawn);
    };
    let Ok((frames, reader)) = spawn_reader(stdout) else {
        let _ = child.end();
        return Err(LaunchError::Spawn);
    };
    let broker = LaunchedBroker {
        child,
        stdin: Box::new(stdin),
        frames,
        reader: Some(reader),
    };
    let Ok(bootstrap) = encode_to_broker(&ToBroker::Bootstrap {
        binding: binding.clone(),
        slots: slots.clone(),
    }) else {
        let _ = broker.discard();
        return Err(LaunchError::Spawn);
    };
    Ok(PendingBroker {
        broker,
        binding: binding.clone(),
        slots,
        bootstrap,
    })
}

/// The broker's sandbox plan: a manifest with no capabilities, for this
/// platform (P2.6d-3 on Linux, P2.7b on macOS, P2.8b-2 on Windows).
/// Everything the broker needs it already holds when it starts.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub fn broker_plan() -> Result<capability_os_sandbox::SandboxPlan, LaunchError> {
    #[cfg(target_os = "linux")]
    let os = capability_os_sandbox::OsFamily::Linux;
    #[cfg(target_os = "macos")]
    let os = capability_os_sandbox::OsFamily::Macos;
    #[cfg(windows)]
    let os = capability_os_sandbox::OsFamily::Windows;
    capability_os_sandbox::plan_from_json(
        r#"{"version":1,"package":"rust/chief-of-staff-agent-broker","capabilities":[],"justification":"A per-agent channel broker holds its keys on inherited descriptors and talks to its supervisor over its pipes. It needs nothing else."}"#,
        os,
    )
    .map_err(confinement::refused)
}

/// The confinement each launch applies. The two platforms differ only in
/// who installs it: the Linux applier between fork and `execveat`, and on
/// macOS the shim, in a fresh image, before it execs the broker. Either
/// way it is prepared afresh for each launch, re-verifying the binaries.
#[cfg(target_os = "linux")]
fn prepare_confinement(
    program: &BrokerProgram,
) -> Result<chief_of_staff_linux_sandbox::LinuxConfinement, LaunchError> {
    chief_of_staff_linux_sandbox::LinuxConfinement::prepare_verified(
        &broker_plan()?,
        &program.broker,
    )
    .map_err(confinement::refused)
}

#[cfg(target_os = "macos")]
fn prepare_confinement(
    program: &BrokerProgram,
) -> Result<chief_of_staff_macos_sandbox::MacosConfinement, LaunchError> {
    chief_of_staff_macos_sandbox::MacosConfinement::prepare_verified(
        &broker_plan()?,
        &program.broker,
        &program.shim,
    )
    .map_err(confinement::refused)
}

/// Elsewhere there is no verified launch yet, and no [`BrokerProgram`] can
/// exist to call this with.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn spawn(
    program: &BrokerProgram,
    _binding: &HostPipelineBinding,
    _keys: &BrokerKeyFiles,
) -> Result<PendingBroker, LaunchError> {
    match program.never {}
}

// ---------------------------------------------------------------------------
// The relay
// ---------------------------------------------------------------------------

/// The host could not be given a response: it is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostGone;

/// Where a broker's response goes: the host's secure channel, in the
/// supervisor.
pub trait ResponseSink: Send {
    /// Deliver `response` to the host.
    fn deliver(&mut self, response: DataPlaneResponse) -> Result<(), HostGone>;
}

/// A [`BindingResolver`] that answers only with the binding the broker was
/// launched for: the same pipeline and the same agent, freshly resolved.
pub struct PinnedBindingResolver<F> {
    resolve: F,
    pipeline_id: PipelineId,
    agent_id: AgentId,
}

impl<F: Fn() -> Option<HostPipelineBinding>> PinnedBindingResolver<F> {
    /// Pin `resolve` to `launched`'s identity.
    pub fn new(resolve: F, launched: &HostPipelineBinding) -> Self {
        Self {
            resolve,
            pipeline_id: launched.pipeline_id(),
            agent_id: launched.agent_id().clone(),
        }
    }
}

impl<F: Fn() -> Option<HostPipelineBinding>> BindingResolver for PinnedBindingResolver<F> {
    fn current_binding(&self) -> Option<HostPipelineBinding> {
        (self.resolve)().filter(|binding| {
            binding.pipeline_id() == self.pipeline_id && binding.agent_id() == &self.agent_id
        })
    }
}

/// Why a relay ended. Every one ends the broker, and with it the agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayEnd {
    /// The broker made a callback an honest broker never makes.
    Violation(Violation),
    /// It took longer than the deadline, counting only its own time.
    Deadline,
    /// Its response did not answer the request, or failed validation.
    BadResponse,
    /// It sent a frame out of order, or one that did not decode.
    Protocol,
    /// Its output closed: it exited.
    Exited,
    /// Writing to it failed.
    Write,
    /// The host could not be given the response.
    HostGone,
    /// It never became ready, or its `Ready` was refused. Only a relay
    /// started by [`start_relay_launching`] reports this.
    Launch(LaunchError),
}

/// The relay's settings.
#[derive(Clone, Copy, Debug)]
pub struct RelayConfig {
    /// How long a broker may take over one request, not counting time spent
    /// serving its callbacks.
    pub deadline: Duration,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            deadline: Duration::from_secs(10),
        }
    }
}

/// Why a request could not be handed to the relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayRefused {
    /// A request is already in flight. A host has one at a time, so an
    /// honest host never causes this.
    Busy,
    /// The relay has ended.
    Gone,
}

/// The running relay for one broker.
pub struct BrokerRelay {
    commands: Option<SyncSender<DataPlaneRequest>>,
    ended: Receiver<RelayEnd>,
    /// Set once, by whoever checked the broker's `Ready`.
    readiness: Arc<OnceLock<Result<(), LaunchError>>>,
    thread: Option<JoinHandle<()>>,
}

impl BrokerRelay {
    /// Hand a channel request to the relay, without waiting.
    pub fn relay(&self, request: DataPlaneRequest) -> Result<(), RelayRefused> {
        let commands = self.commands.as_ref().ok_or(RelayRefused::Gone)?;
        commands.try_send(request).map_err(|error| match error {
            TrySendError::Full(_) => RelayRefused::Busy,
            TrySendError::Disconnected(_) => RelayRefused::Gone,
        })
    }

    /// Whether the broker passed its `Ready` check: `None` while it is still
    /// awaited. A relay over an already launched broker answers `Ok` at
    /// once. Never blocks.
    pub fn readiness(&self) -> Option<Result<(), LaunchError>> {
        self.readiness.get().cloned()
    }

    /// Why the relay ended, once it has.
    pub fn ended(&self) -> Option<RelayEnd> {
        self.ended.try_recv().ok()
    }

    /// Whether the relay thread has finished.
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Refuse further requests, without waiting for the thread. For a relay
    /// whose broker was never started: it has nothing to commit, and it may
    /// be busy in a slow disk read ([`start_relay_launching`]).
    /// [`Self::is_finished`] still says when it is gone.
    pub fn close(&mut self) {
        self.commands = None;
    }

    /// Stop the relay and join it, bounded. Kill the broker first: a relay
    /// waiting on a live broker's output only ends when that output closes.
    /// Returns whether the thread joined.
    ///
    /// The relay commits on the broker's behalf, so until it has joined, a
    /// commit may still be in progress. Do not abandon the agent's pending
    /// reservations, or launch its next broker, unless this returned
    /// `true`. (If that is missed, nothing is corrupted: the store's
    /// compare-and-swap lets exactly one of the commit and the abandon win.
    /// But the rule keeps "at most one live broker per agent" exact.)
    pub fn stop(&mut self) -> bool {
        self.commands = None;
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.is_finished() {
            if Instant::now() >= deadline {
                // Still running: keep the handle, so `is_finished` can be
                // asked again later.
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        true
    }
}

/// Start relaying for `broker`. Returns its process, which the supervisor
/// keeps to watch, kill and reap, and the relay.
pub fn start_relay(
    broker: LaunchedBroker,
    backend: Arc<dyn StorageBackend>,
    metadata: Arc<dyn MessageMetadataSource>,
    resolver: Box<dyn BindingResolver + Send>,
    sink: Box<dyn ResponseSink>,
    config: RelayConfig,
) -> std::io::Result<(BrokerChild, BrokerRelay)> {
    let (child, io) = broker.into_parts();
    // The relay thread owns the I/O; if it cannot start, the broker is
    // killed and reaped here rather than left running unrelayed.
    let source = move || Ok((io, None));
    match spawn_relay(source, true, backend, metadata, resolver, sink, config) {
        Ok(relay) => Ok((child, relay)),
        Err(error) => {
            // The thread's failure is what is returned; the ledger keeps a
            // revoke that failed.
            let _ = child.end();
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------
// Starting the process on the relay thread
// ---------------------------------------------------------------------------

/// Where a broker started by [`start_relay_launching`] appears, shared by its
/// relay thread, which puts it there, and its supervisor, which watches,
/// kills and reaps it.
///
/// ```text
///                  the thread stores it        end()
///   empty ───────────────────────▶ running ─────────▶ ended
///     │                                                 ▲
///     └── end(): cancelled ─────────────────────────────┘
///           the thread then starts nothing, or ends what it had
///           already started, and never sends it Bootstrap
/// ```
///
/// Both moves happen under one lock, so whichever side comes second ends the
/// process: a broker cannot slip in behind an [`Self::end`]. The lock is held
/// only for those moves, never while anything is read, spawned or reaped.
#[derive(Clone, Debug, Default)]
pub struct BrokerSlot(Arc<Mutex<SlotState>>);

#[derive(Debug, Default)]
struct SlotState {
    child: Option<BrokerChild>,
    cancelled: bool,
    started: bool,
}

impl BrokerSlot {
    fn state(&self) -> MutexGuard<'_, SlotState> {
        // Every update is a single assignment, so a poisoned lock still
        // holds a whole state, and a broker in it must still be ended.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Store a just-started broker, or give it back if it is no longer
    /// wanted.
    fn fill(&self, child: BrokerChild) -> Option<BrokerChild> {
        let mut state = self.state();
        if state.cancelled {
            return Some(child);
        }
        state.child = Some(child);
        state.started = true;
        None
    }

    fn is_cancelled(&self) -> bool {
        self.state().cancelled
    }

    /// The broker's process id, while there is one.
    pub fn id(&self) -> Option<u32> {
        self.state().child.as_ref().map(BrokerChild::id)
    }

    /// Whether a process is held: started and not yet ended.
    pub fn is_occupied(&self) -> bool {
        self.state().child.is_some()
    }

    /// Whether the broker has exited ([`BrokerChild::has_exited`]). `false`
    /// while there is none.
    pub fn has_exited(&self) -> bool {
        self.state()
            .child
            .as_mut()
            .is_some_and(BrokerChild::has_exited)
    }

    /// Kill and reap the broker, if it has started, and refuse it if it has
    /// not. Returns whether one was ever started here: if not, its relay has
    /// nothing to commit and need not be waited for.
    ///
    /// An error means one was started, is now ended, and left an access
    /// entry behind ([`BrokerChild::end`]).
    pub fn end(&self) -> Result<bool, BrokerReleaseError> {
        let (child, started) = {
            let mut state = self.state();
            state.cancelled = true;
            (state.child.take(), state.started)
        };
        if let Some(child) = child {
            child.end()?;
        }
        Ok(started)
    }
}

/// What starts a broker, on the relay thread: in production, [`spawn`].
pub type Launch = Box<dyn FnOnce() -> Result<PendingBroker, LaunchError> + Send>;

/// Start a broker and relay for it, without waiting for either (issue 22659).
///
/// The relay thread runs `launch`, puts the process in the returned
/// [`BrokerSlot`], sends Bootstrap, waits for a `Ready` that passes
/// [`check_ready`], records the verdict ([`BrokerRelay::readiness`]) and only
/// then relays. The caller therefore waits neither for the disk work a launch
/// does, which includes hashing the whole binary, nor for the broker's answer
/// (issue 22645).
///
/// `launch` verifies and executes on the one thread, one step after the
/// other, exactly as when the caller ran it itself: nothing comes between
/// the hash and the exec that did not before.
///
/// The broker has `ready_timeout` from its start to send `Ready`, and never
/// longer than `ready_cap`. A broker that cannot be started, misses that,
/// sends anything else, fails the check or exits ends the relay with
/// [`RelayEnd::Launch`]. One that started is not ended here: as for every
/// other end, the caller kills and reaps it ([`BrokerSlot::end`]).
#[allow(clippy::too_many_arguments)]
pub fn start_relay_launching(
    launch: Launch,
    backend: Arc<dyn StorageBackend>,
    metadata: Arc<dyn MessageMetadataSource>,
    resolver: Box<dyn BindingResolver + Send>,
    sink: Box<dyn ResponseSink>,
    config: RelayConfig,
    ready_timeout: Duration,
    ready_cap: Instant,
) -> std::io::Result<(BrokerSlot, BrokerRelay)> {
    let slot = BrokerSlot::default();
    let filled = slot.clone();
    let source = move || {
        // Ended before the thread ran: start nothing.
        if filled.is_cancelled() {
            return Err(LaunchError::Spawn);
        }
        let PendingBroker {
            broker,
            binding,
            slots,
            bootstrap,
        } = launch()?;
        let (child, io) = broker.into_parts();
        // Ended while it was starting: kill it before it is told anything.
        if let Some(child) = filled.fill(child) {
            // The slot was ended, so no one waits for this verdict. The
            // ledger keeps a revoke that failed.
            let _ = child.end();
            io.close();
            return Err(LaunchError::Spawn);
        }
        let deadline = Instant::now()
            .checked_add(ready_timeout)
            .map_or(ready_cap, |deadline| deadline.min(ready_cap));
        let opening = Opening {
            binding,
            slots,
            bootstrap,
            deadline,
        };
        Ok((io, Some(opening)))
    };
    let relay = spawn_relay(source, false, backend, metadata, resolver, sink, config)?;
    Ok((slot, relay))
}

/// What a relay thread still has to do before it may relay.
struct Opening {
    binding: HostPipelineBinding,
    slots: Vec<KeySlot>,
    bootstrap: Vec<u8>,
    deadline: Instant,
}

/// Send Bootstrap and judge the answer. The write is only queued, so the
/// deadline runs even against a broker that never reads its stdin.
fn open(
    opening: Opening,
    backend: &dyn StorageBackend,
    writer: &FrameWriter,
    frames: &Frames,
) -> Result<(), LaunchError> {
    if !writer.send(opening.bootstrap) {
        return Err(LaunchError::NotReady);
    }
    let remaining = opening.deadline.saturating_duration_since(Instant::now());
    let frame = frames.recv_timeout(remaining);
    accept_ready(frame, backend, &opening.binding, &opening.slots)
}

/// Relay over any byte sink to the broker and any source of its frames:
/// what [`start_relay`] does for a launched broker, without the process.
/// It exists so the relay's handling of a misbehaving broker can be tested
/// in process.
pub fn start_relay_over(
    to_broker: Box<dyn std::io::Write + Send>,
    from_broker: Frames,
    backend: Arc<dyn StorageBackend>,
    metadata: Arc<dyn MessageMetadataSource>,
    resolver: Box<dyn BindingResolver + Send>,
    sink: Box<dyn ResponseSink>,
    config: RelayConfig,
) -> std::io::Result<BrokerRelay> {
    let io = BrokerIo {
        stdin: to_broker,
        frames: from_broker,
        reader: None,
    };
    let source = move || Ok((io, None));
    spawn_relay(source, true, backend, metadata, resolver, sink, config)
}

/// `source` yields, on the relay thread, the broker's I/O and what is still
/// to be done with it. `ready` says the broker's `Ready` has already been
/// accepted, so there is no [`Opening`].
fn spawn_relay(
    source: impl FnOnce() -> Result<(BrokerIo, Option<Opening>), LaunchError> + Send + 'static,
    ready: bool,
    backend: Arc<dyn StorageBackend>,
    metadata: Arc<dyn MessageMetadataSource>,
    resolver: Box<dyn BindingResolver + Send>,
    sink: Box<dyn ResponseSink>,
    config: RelayConfig,
) -> std::io::Result<BrokerRelay> {
    let (commands, requests) = mpsc::sync_channel(1);
    let (report, ended) = mpsc::sync_channel(1);
    let readiness = Arc::new(OnceLock::new());
    if ready {
        let _ = readiness.set(Ok(()));
    }
    let verdict = Arc::clone(&readiness);
    let thread = std::thread::Builder::new()
        .name("broker-relay".into())
        .spawn(move || {
            let (io, opening) = match source() {
                Ok(started) => started,
                Err(error) => {
                    // As below: the verdict, then refuse requests, then
                    // report.
                    let _ = verdict.set(Err(error.clone()));
                    drop(requests);
                    let _ = report.send(RelayEnd::Launch(error));
                    return;
                }
            };
            let server = CallbackServer::new(&*backend, &*metadata, &*resolver);
            let BrokerIo {
                stdin,
                frames,
                reader,
            } = io;
            // Reservations that requests left open and storage has not yet
            // let go of.
            let mut left_open = LeftOpen::default();
            let (end, writer) = match FrameWriter::start(stdin) {
                Ok(writer) => {
                    let mut sink = sink;
                    let opened = opening
                        .map_or(Ok(()), |opening| open(opening, &*backend, &writer, &frames));
                    let _ = verdict.set(opened.clone());
                    let end = match opened {
                        Ok(()) => relay_loop(
                            &server,
                            &writer,
                            &frames,
                            &requests,
                            sink.as_mut(),
                            config,
                            &mut left_open,
                        ),
                        Err(error) => Some(RelayEnd::Launch(error)),
                    };
                    (end, Some(writer))
                }
                Err(_) => {
                    let _ = verdict.set(Err(LaunchError::Spawn));
                    (Some(RelayEnd::Write), None)
                }
            };
            // Refuse further requests before reporting, so that once the
            // end is visible, relay() says Gone. Then report, before any
            // slow cleanup: the supervisor kills the broker on the report,
            // and that is what unblocks a writer stuck on a broker that
            // stopped reading.
            drop(requests);
            if let Some(end) = end {
                let _ = report.send(end);
            }
            // The one tail every way out reaches: a stop, an exit, a missed
            // deadline, a violation. No more callbacks are served, so the
            // broker cannot commit what is given back here, even if it is
            // still running. After the report, so a slow store does not
            // delay the kill; before the join, so it is done before any
            // next broker is launched. One pass: what storage still refuses
            // is left to the abandon at that launch.
            server.give_back(&mut left_open);
            if let Some(writer) = writer {
                writer.close();
            }
            drop(frames);
            if let Some(reader) = reader {
                let _ = join_bounded(reader);
            }
        })?;
    Ok(BrokerRelay {
        commands: Some(commands),
        ended,
        readiness,
        thread: Some(thread),
    })
}

/// Serve requests until told to stop (`None`) or until something ends the
/// broker (`Some`).
///
/// Whatever any request may have left pending is in `left_open` on return,
/// however the loop ended. The caller gives it back once more.
fn relay_loop(
    server: &CallbackServer<'_>,
    writer: &FrameWriter,
    frames: &Frames,
    requests: &Receiver<DataPlaneRequest>,
    sink: &mut dyn ResponseSink,
    config: RelayConfig,
    left_open: &mut LeftOpen,
) -> Option<RelayEnd> {
    while let Ok(request) = requests.recv() {
        // Try again for anything still stuck, so this request is not
        // refused behind a fault that has passed. Daemon time: the broker's
        // deadline has not started.
        server.give_back(left_open);
        let Some(mut in_flight) = InFlight::for_request(&request) else {
            // Not a channel operation: the supervisor never sends one here.
            return Some(RelayEnd::Protocol);
        };
        let conversation = converse(server, writer, frames, config, &request, &mut in_flight);
        // The request is over, answered or not: note it before looking at
        // how it went, so that no way out of the conversation skips it.
        left_open.note(&in_flight);
        let response = match conversation {
            Ok(response) => response,
            Err(end) => return Some(end),
        };
        // Give back before the host hears the answer and publishes again,
        // whatever the broker says happened.
        server.give_back(left_open);
        let answers = response.id() == request.id()
            && response
                .operation()
                .is_none_or(|operation| operation == request.operation())
            && validate_data_plane_response(&response).is_ok();
        if !answers {
            return Some(RelayEnd::BadResponse);
        }
        if sink.deliver(response).is_err() {
            return Some(RelayEnd::HostGone);
        }
    }
    None
}

/// Send `request` to the broker and serve its callbacks until it answers.
/// `Err` is what ends the broker.
fn converse(
    server: &CallbackServer<'_>,
    writer: &FrameWriter,
    frames: &Frames,
    config: RelayConfig,
    request: &DataPlaneRequest,
    in_flight: &mut InFlight,
) -> Result<DataPlaneResponse, RelayEnd> {
    let body =
        encode_to_broker(&ToBroker::Request(request.clone())).map_err(|_| RelayEnd::Protocol)?;
    if !writer.send(body) {
        return Err(RelayEnd::Write);
    }
    let mut remaining = config.deadline;
    loop {
        let waited = Instant::now();
        let frame = match frames.recv_timeout(remaining) {
            Ok(Ok(frame)) => frame,
            Ok(Err(_)) => return Err(RelayEnd::Protocol),
            Err(RecvTimeoutError::Timeout) => return Err(RelayEnd::Deadline),
            Err(RecvTimeoutError::Disconnected) => return Err(RelayEnd::Exited),
        };
        // Charged: only the time spent waiting on the broker.
        remaining = remaining.saturating_sub(waited.elapsed());
        match frame {
            FromBroker::Callback {
                callback_id,
                request_id,
                call,
            } => {
                let outcome = server
                    .serve(in_flight, request_id, call)
                    .map_err(RelayEnd::Violation)?;
                let body = encode_to_broker(&ToBroker::CallbackResult {
                    callback_id,
                    outcome,
                })
                .map_err(|_| RelayEnd::Protocol)?;
                if !writer.send(body) {
                    return Err(RelayEnd::Write);
                }
            }
            FromBroker::Response(response) => return Ok(response),
            FromBroker::Ready { .. } => return Err(RelayEnd::Protocol),
        }
    }
}
