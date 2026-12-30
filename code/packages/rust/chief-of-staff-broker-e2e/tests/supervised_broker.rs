//! The supervisor with per-agent brokers (D18S P2.6d-2b), end to end: a real
//! broker binary, verified by digest and holding only its agent's keys, a
//! scripted host, and the daemon's callback server over shared storage.
//!
//! On Linux the broker is confined by the Linux applier (P2.6d-3); on macOS
//! by the Seatbelt shim, pinned by digest like the broker (P2.7b); on
//! Windows by the AppContainer applier, its keys passed as handles
//! (P2.8b-2).
//!
//! Each test has an agent of its own. On Windows a broker's container is
//! named for its agent and runs one instance at a time, so tests running
//! in parallel must not share one.

#![cfg(any(target_os = "linux", target_os = "macos", windows))]

use std::collections::{BTreeMap, VecDeque};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use chief_of_staff_broker_launcher::StorageGrantLedger;
use chief_of_staff_broker_launcher::{
    spawn, start_relay_launching, BrokerKeyFiles, BrokerProgram, HostGone, KeyFileDeclaration,
    PinnedBindingResolver, ReadGate, RelayConfig, ResponseSink, VerifiedExecutable,
};
use chief_of_staff_broker_protocol::KeyKind;
use chief_of_staff_channel_crypto::{
    ChannelId, KeyEpoch, OriginatorSigningKey, ReceiverKeyPair, Sequence,
};
use chief_of_staff_channel_endpoints::{
    AgentId, ChannelDefinition, ChannelDefinitionStore, MessageId, MessageMetadata,
    MessageMetadataError, MessageMetadataSource, OriginatorIdentity, ReceiverIdentity,
};
use chief_of_staff_channel_store::{AppendRequest, ChannelStore};
use chief_of_staff_host_control_protocol::{
    ChannelBinding, ChannelBindingAccess, DataPlaneResponse, LaunchBindings,
};
use chief_of_staff_host_runtime::{
    sign_agent_package, AgentPackageRuntime, DenoLaunchPlan, PackageKeyType, PackageKeyring,
    TrustedPackageKey,
};
use chief_of_staff_pipeline_bindings::{HostPipelineBinding, PipelineId};
use chief_of_staff_process_supervisor::{
    ChannelBrokers, HostLaunchBindingProvider, HostProgram, LaunchBindingProviderError, LaunchGate,
    MonotonicClock, ProcessHostSupervisor, ProcessSupervisorConfig, ProcessSupervisorError,
    SessionIdSource, ThreadPacer,
};
use chief_of_staff_secure_host_channel::SessionId;
use chief_of_staff_service_reconciler::{HostSupervisor, SupervisorObservation, SupervisorPhase};
use chief_of_staff_service_registry::{HostName, HostRegistration, PackagePath, RestartPolicy};
use chief_of_staff_tool_api::PrivilegeTier;
use storage_core::{
    InMemoryStorageBackend, Revision, StorageBackend, StorageError, StorageLease,
    StorageListOptions, StoragePage, StoragePutInput, StorageRecord, StorageStat,
};

const HOST: &str = env!("CARGO_BIN_EXE_broker-e2e-host");
const BROKER: &str = env!("CARGO_BIN_EXE_broker-e2e-broker");
/// Brokers that never become ready: one stays silent, one exits.
const SILENT_BROKER: &str = env!("CARGO_BIN_EXE_broker-e2e-silent-broker");
const EXITING_BROKER: &str = env!("CARGO_BIN_EXE_broker-e2e-exiting-broker");
#[cfg(target_os = "macos")]
const SHIM: &str = env!("CARGO_BIN_EXE_broker-e2e-seatbelt-shim");
const PACKAGE_SEED: [u8; 32] = [42; 32];
const KEY_ID: &str = "e2e-test";
const SEED: [u8; 32] = [0x31; 32];
const CMK: [u8; 32] = [0xa5; 32];

fn uuid_v7(tag: u8) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[0] = tag;
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    bytes
}

fn channel() -> ChannelId {
    ChannelId(uuid_v7(12))
}

fn agent(name: &str) -> AgentId {
    AgentId::new(name.as_bytes().to_vec()).unwrap()
}

/// A writing agent of this test's own (see the module documentation).
fn fresh_agent() -> AgentId {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    agent(&format!(
        "weather-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn pipeline() -> PipelineId {
    PipelineId::new(uuid_v7(1)).unwrap()
}

/// A binary, pinned to the digest of what is there now.
fn pinned(path: &str) -> VerifiedExecutable {
    let digest = coding_adventures_sha256::sha256(&fs::read(path).unwrap());
    VerifiedExecutable::open(Path::new(path), digest).unwrap()
}

#[cfg(target_os = "linux")]
fn broker_program(_scratch: &Scratch, broker: &str) -> BrokerProgram {
    BrokerProgram::new(pinned(broker))
}

#[cfg(target_os = "macos")]
fn broker_program(_scratch: &Scratch, broker: &str) -> BrokerProgram {
    BrokerProgram::new(pinned(broker), pinned(SHIM)).unwrap()
}

/// On Windows, a copy in the scratch directory: the applier runs only a
/// binary at its final path, whose file no one else may change, and the
/// build directory may be writable by others.
#[cfg(windows)]
fn broker_program(scratch: &Scratch, broker: &str) -> BrokerProgram {
    let copy = scratch.0.join("broker-e2e-broker.exe");
    fs::copy(broker, &copy).unwrap();
    BrokerProgram::new(pinned(copy.to_str().unwrap()), grant_ledger())
}

/// Where a Windows broker's access grants are recorded: per program, as no
/// test here carries them across runs.
#[cfg(windows)]
fn grant_ledger() -> Arc<StorageGrantLedger> {
    Arc::new(StorageGrantLedger::new(Arc::new(
        InMemoryStorageBackend::new(),
    )))
}

// ---- a scratch area: the package, the key files, results -----------------

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "broker-e2e-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        // Under Cargo's per-target scratch directory, not a shared /tmp,
        // and created 0700 by this call alone (review round 1): the key
        // files live here.
        #[cfg(unix)]
        {
            let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
            let _ = fs::remove_dir_all(&path);
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }
        // On Windows, under the user's own temporary directory, whose
        // list names only the user, SYSTEM and Administrators, as the
        // key files' directory must; the build directory's may name
        // others. The path is the canonical one, without the `\\?\`
        // prefix, which is the spelling the applier compares.
        #[cfg(windows)]
        {
            let path = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            let canonical = fs::canonicalize(path).unwrap();
            let text = canonical.to_str().unwrap();
            Self(PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text)))
        }
    }

    /// A signed Deno package whose markers script the host.
    fn package(&self, markers: &[(&str, &str)]) -> HostRegistration {
        let path = self.0.join("package");
        fs::create_dir_all(path.join("code")).unwrap();
        // The supervisor refuses a manifest it cannot parse (D18V V-D2a).
        fs::write(
            path.join("manifest.json"),
            br#"{"version":1,"agent":"broker-e2e-agent","description":"Supervised broker test agent.","privilege_tier":0,"channels":{"reads":["agent-input"],"writes":["agent-output"]},"capabilities":[],"restart_policy":"always","justification":"Uses only declared encrypted channels."}"#,
        )
        .unwrap();
        DenoLaunchPlan::write_launch_script(&path).unwrap();
        fs::write(path.join("code/agent_runtime.ts"), b"console.log('e2e');\n").unwrap();
        for (name, content) in markers {
            fs::write(path.join(name), content).unwrap();
        }
        let (_, secret_key) = coding_adventures_ed25519::generate_keypair(&PACKAGE_SEED);
        let digest = sign_agent_package(&path, KEY_ID, &secret_key).unwrap();
        HostRegistration::new(
            HostName::new("weather").unwrap(),
            PackagePath::new(path.to_str().unwrap()).unwrap(),
            digest,
            RestartPolicy::Always,
        )
    }

    /// A key file the owner-only policy accepts: mode 0600 on Unix; on
    /// Windows owned by the user, with a protected list that names only
    /// the user.
    fn key(&self, name: &str, bytes: &[u8; 32]) -> PathBuf {
        let path = self.0.join(name);
        #[cfg(unix)]
        {
            fs::write(&path, bytes).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        #[cfg(windows)]
        chief_of_staff_daemon_secret_file::write_test_secret(&path, bytes);
        path
    }

    fn result(&self) -> PathBuf {
        self.0.join("RESULT")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ---- the supervisor's collaborators ---------------------------------------

fn launch_bindings() -> LaunchBindings {
    LaunchBindings::new(
        vec![ChannelBinding::new("reports", ChannelBindingAccess::Write, uuid_v7(12)).unwrap()],
        None,
    )
    .unwrap()
}

/// Resolves the one binding, for the world's agent, until unwired. A host
/// may be wired differently: to another agent, or to no channel at all.
struct Bindings {
    wired: Mutex<bool>,
    agent: AgentId,
    rewired: Mutex<BTreeMap<String, (AgentId, LaunchBindings)>>,
}

impl Bindings {
    fn rewire(&self, host: &str, agent: AgentId, bindings: LaunchBindings) {
        self.rewired
            .lock()
            .unwrap()
            .insert(host.to_string(), (agent, bindings));
    }

    fn wiring(&self, registration: &HostRegistration) -> (AgentId, LaunchBindings) {
        self.rewired
            .lock()
            .unwrap()
            .get(registration.host_name().as_str())
            .cloned()
            .unwrap_or_else(|| (self.agent.clone(), launch_bindings()))
    }
}

impl HostLaunchBindingProvider for Bindings {
    fn launch_bindings(
        &self,
        registration: &HostRegistration,
        _runtime: AgentPackageRuntime,
    ) -> Result<LaunchBindings, LaunchBindingProviderError> {
        Ok(self.wiring(registration).1)
    }

    fn pipeline_binding(
        &self,
        registration: &HostRegistration,
    ) -> Result<HostPipelineBinding, LaunchBindingProviderError> {
        if !*self.wired.lock().unwrap() {
            return Err(LaunchBindingProviderError);
        }
        let (agent, bindings) = self.wiring(registration);
        Ok(HostPipelineBinding::new(
            pipeline(),
            registration.clone(),
            agent,
            bindings,
        ))
    }
}

#[derive(Default)]
struct Clock(AtomicU64);

impl MonotonicClock for Clock {
    fn now_ns(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }
}

struct Sessions(u8);

impl SessionIdSource for Sessions {
    fn next_session(&mut self) -> Result<SessionId, ProcessSupervisorError> {
        self.0 = self.0.wrapping_add(1);
        let mut bytes = uuid_v7(200);
        bytes[15] = self.0;
        SessionId::new(bytes).map_err(|_| ProcessSupervisorError::SessionGeneration)
    }
}

struct Metadata(Mutex<VecDeque<MessageMetadata>>);

impl MessageMetadataSource for Metadata {
    fn next_metadata(&self) -> Result<MessageMetadata, MessageMetadataError> {
        self.0
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| MessageMetadataError::new("exhausted"))
    }
}

fn keyring() -> PackageKeyring {
    let (public_key, _) = coding_adventures_ed25519::generate_keypair(&PACKAGE_SEED);
    let mut keyring = PackageKeyring::new();
    keyring
        .trust(
            TrustedPackageKey::new(
                KEY_ID,
                PackageKeyType::Production,
                public_key,
                PrivilegeTier::Tier3,
            )
            .unwrap(),
        )
        .unwrap();
    keyring
}

struct World {
    scratch: Scratch,
    backend: Arc<dyn StorageBackend>,
    bindings: Arc<Bindings>,
    agent: AgentId,
}

impl World {
    fn new() -> Self {
        let originator = fresh_agent();
        let backend: Arc<dyn StorageBackend> = Arc::new(InMemoryStorageBackend::new());
        ChannelDefinitionStore::new(&*backend)
            .create(
                &ChannelDefinition::new(
                    channel(),
                    OriginatorIdentity {
                        agent_id: originator.clone(),
                        public_key: OriginatorSigningKey::from_seed(SEED).public_key(),
                    },
                    vec![ReceiverIdentity {
                        agent_id: agent("sink"),
                        public_key: ReceiverKeyPair::from_private_key([0x42; 32])
                            .unwrap()
                            .public_key(),
                    }],
                    1,
                    KeyEpoch(0),
                )
                .unwrap(),
            )
            .unwrap();
        Self {
            scratch: Scratch::new(),
            backend,
            bindings: Arc::new(Bindings {
                wired: Mutex::new(true),
                agent: originator.clone(),
                rewired: Mutex::default(),
            }),
            agent: originator,
        }
    }

    fn supervisor(&self, seed: &[u8; 32]) -> ProcessHostSupervisor {
        let timeout = Duration::from_secs(10);
        self.supervisor_with(BROKER, seed, timeout, timeout)
    }

    fn supervisor_with(
        &self,
        broker: &str,
        seed: &[u8; 32],
        bootstrap_timeout: Duration,
        ready_timeout: Duration,
    ) -> ProcessHostSupervisor {
        let program = broker_program(&self.scratch, broker);
        self.supervisor_running(program, seed, bootstrap_timeout, ready_timeout)
    }

    fn keys(&self, seed: &[u8; 32]) -> BrokerKeyFiles {
        let declare = |kind, path| KeyFileDeclaration {
            pipeline_id: pipeline(),
            agent_id: self.agent.clone(),
            channel_id: channel(),
            kind,
            path,
        };
        BrokerKeyFiles::new(vec![
            declare(
                KeyKind::OriginatorSigningSeed,
                self.scratch.key("seed", seed),
            ),
            declare(KeyKind::ChannelMasterKey, self.scratch.key("cmk", &CMK)),
        ])
        .unwrap()
    }

    fn metadata(&self) -> Arc<Metadata> {
        Arc::new(Metadata(Mutex::new(
            (1..=10)
                .map(|n| MessageMetadata {
                    message_id: MessageId::from_uuid_v7(uuid_v7(100 + n)).unwrap(),
                    timestamp_ns: u64::from(n),
                })
                .collect(),
        )))
    }

    /// A supervisor whose brokers are launched from `program`.
    fn supervisor_running(
        &self,
        program: BrokerProgram,
        seed: &[u8; 32],
        bootstrap_timeout: Duration,
        ready_timeout: Duration,
    ) -> ProcessHostSupervisor {
        let keys = self.keys(seed);
        let program = Arc::new(program);
        let metadata = self.metadata();
        let config = ProcessSupervisorConfig::new(
            HostProgram::new(HOST, std::iter::empty::<&str>()).unwrap(),
            bootstrap_timeout,
            Duration::from_secs(2),
        )
        .unwrap();
        let bindings: Arc<dyn HostLaunchBindingProvider> = self.bindings.clone();
        ProcessHostSupervisor::new(
            config,
            Arc::new(keyring()),
            bindings,
            Arc::new(coding_adventures_x3dh::generate_identity_keypair()),
            Arc::new(Clock::default()),
            Arc::new(ThreadPacer),
            Box::new(Sessions(0)),
        )
        .with_channel_brokers(ChannelBrokers::new(
            program,
            keys,
            Arc::clone(&self.backend),
            metadata,
            RelayConfig::default(),
            ready_timeout,
        ))
    }
}

/// Start a host and keep asking until it is launched or refused. `start` only
/// hands the package to a preparation thread; the reconciler makes the launch
/// with later calls, and this stands in for it (issue 22681).
fn launch(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
) -> Result<(), ProcessSupervisorError> {
    let deadline = Instant::now() + Duration::from_secs(30);
    supervisor.start(registration)?;
    while supervisor.is_preparing(registration.host_name()) {
        assert!(Instant::now() < deadline, "the package was never prepared");
        thread::sleep(Duration::from_millis(2));
        supervisor.start(registration)?;
    }
    Ok(())
}

fn await_phase(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
    expected: impl Fn(SupervisorPhase) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(SupervisorObservation::Instance(instance)) = supervisor.inspect(registration) {
            if expected(instance.phase()) {
                return;
            }
        }
        assert!(Instant::now() < deadline, "timed out waiting for the phase");
        thread::sleep(Duration::from_millis(10));
    }
}

fn running(phase: SupervisorPhase) -> bool {
    phase == SupervisorPhase::Running
}

fn exited(phase: SupervisorPhase) -> bool {
    matches!(phase, SupervisorPhase::Exited { .. })
}

/// Keep the supervisor refreshing until `done`, as the reconciler would.
fn drive_until(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
    mut done: impl FnMut() -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        let _ = supervisor.inspect(registration);
        assert!(Instant::now() < deadline, "timed out");
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// Killed from outside, as a crash would end it.
#[cfg(unix)]
fn kill(pid: u32) {
    // SAFETY: killing the broker this test started.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
}

/// Whether `pid` names a process that has not exited. A process that
/// cannot be opened for some reason other than not existing counts as
/// alive, so a refusal never passes for an end.
#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: the handle is checked, used for one query and closed; the
    // exit code is written to a u32.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process == 0 {
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        let mut code = 0u32;
        let queried = GetExitCodeProcess(process, &mut code) != 0;
        CloseHandle(process);
        !queried || code == STILL_ACTIVE as u32
    }
}

#[cfg(windows)]
fn kill(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    // SAFETY: the handle is checked, used once and closed.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        assert_ne!(process, 0, "the broker could not be opened to end it");
        TerminateProcess(process, 1);
        CloseHandle(process);
    }
}

// ---- the tests ------------------------------------------------------------

#[test]
fn a_host_s_publish_goes_through_its_own_broker() {
    let world = World::new();
    let result = world.scratch.result();
    let registration = world
        .scratch
        .package(&[("PUBLISH", result.to_str().unwrap())]);
    let mut supervisor = world.supervisor(&SEED);
    launch(&mut supervisor, &registration).unwrap();
    let broker = await_broker_id(&supervisor, &registration);
    assert!(alive(broker));

    drive_until(&mut supervisor, &registration, || result.is_file());
    let answered = fs::read_to_string(&result).unwrap();
    assert!(answered.starts_with("Published"), "{answered}");
    // In storage: ciphertext the broker sealed, at sequence 0.
    let page = ChannelStore::new(&*world.backend, channel())
        .read_messages(Sequence(0), 10)
        .unwrap();
    assert_eq!(page.messages.len(), 1);

    // Stopping the host ends its broker.
    supervisor.stop(registration.host_name()).unwrap();
    await_phase(&mut supervisor, &registration, exited);
    assert_eq!(supervisor.broker_process_id(registration.host_name()), None);
    assert!(!alive(broker), "the broker outlived its host");
}

#[test]
fn a_dead_broker_ends_its_host() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let mut supervisor = world.supervisor(&SEED);
    launch(&mut supervisor, &registration).unwrap();
    await_phase(&mut supervisor, &registration, running);
    let broker = supervisor
        .broker_process_id(registration.host_name())
        .unwrap();
    kill(broker);
    let deadline = Instant::now() + Duration::from_secs(30);
    let ended = loop {
        match supervisor.inspect(&registration) {
            Err(ProcessSupervisorError::Broker) => break true,
            Ok(SupervisorObservation::Instance(instance)) if exited(instance.phase()) => {
                break true
            }
            _ => {}
        }
        if Instant::now() > deadline {
            break false;
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert!(ended, "the host outlived its broker");
    await_phase(&mut supervisor, &registration, exited);
}

#[test]
fn a_host_that_exits_takes_its_broker_with_it() {
    let world = World::new();
    let registration = world.scratch.package(&[("EXIT_AT_ONCE", "1")]);
    let mut supervisor = world.supervisor(&SEED);
    launch(&mut supervisor, &registration).unwrap();
    let broker = await_broker_id(&supervisor, &registration);
    await_phase(&mut supervisor, &registration, exited);
    assert!(!alive(broker), "the broker outlived its host");
}

/// The broker's process id, once its relay has verified and started it
/// (issue 22659). No refresh, so a launch that goes on to fail is not ended
/// here.
fn await_broker_id(supervisor: &ProcessHostSupervisor, registration: &HostRegistration) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(broker) = supervisor.broker_process_id(registration.host_name()) {
            return broker;
        }
        assert!(Instant::now() < deadline, "no broker was started");
        thread::sleep(Duration::from_millis(5));
    }
}

/// The host's and the broker's process ids, just after `start`.
fn processes(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
) -> (u32, u32) {
    let broker = await_broker_id(supervisor, registration);
    let SupervisorObservation::Instance(instance) = supervisor.inspect(registration).unwrap()
    else {
        panic!("the host is gone");
    };
    assert_eq!(instance.phase(), SupervisorPhase::Starting);
    (instance.process_id().expect("a host process"), broker)
}

/// Refresh until the supervisor reports the failed launch, then check that it
/// is classed as one and that neither process was left, not even unreaped.
fn assert_launch_fails(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
    (host, broker): (u32, u32),
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let error = loop {
        match supervisor.inspect(registration) {
            Err(error) => break error,
            Ok(SupervisorObservation::Instance(instance)) => {
                assert_eq!(instance.phase(), SupervisorPhase::Starting)
            }
            Ok(other) => panic!("unexpected observation {other:?}"),
        }
        assert!(Instant::now() < deadline, "the launch never failed");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(error, ProcessSupervisorError::BrokerLaunch);
    assert!(supervisor.launch_failed(registration.host_name()));
    let Ok(SupervisorObservation::Instance(instance)) = supervisor.inspect(registration) else {
        panic!("the ended host is not reported");
    };
    assert_eq!(
        instance.phase(),
        SupervisorPhase::Exited { exit_code: None }
    );
    assert_eq!(supervisor.broker_process_id(registration.host_name()), None);
    assert!(!alive(broker), "the broker was left behind");
    assert!(!alive(host), "the host was left behind");
}

#[test]
fn a_wrong_key_file_ends_the_host_before_it_is_offered_anything() {
    let world = World::new();
    let result = world.scratch.result();
    let registration = world
        .scratch
        .package(&[("PUBLISH", result.to_str().unwrap())]);
    let mut supervisor = world.supervisor(&[0x32; 32]);
    // `start` does not wait for the broker's `Ready` (issue 22645).
    launch(&mut supervisor, &registration).unwrap();
    let started = processes(&mut supervisor, &registration);
    assert_launch_fails(&mut supervisor, &registration, started);
    assert!(!result.exists(), "the host ran without a verified broker");
}

/// The daemon calls the supervisor under its control-plane lock, so starting
/// a host whose broker says nothing must not keep it (issue 22645).
#[test]
fn a_silent_broker_does_not_hold_the_supervisors_lock() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let timeout = Duration::from_secs(60);
    let supervisor = Arc::new(Mutex::new(world.supervisor_with(
        SILENT_BROKER,
        &SEED,
        timeout,
        timeout,
    )));
    let (locked, started_locking) = std::sync::mpsc::channel();
    let began = Instant::now();
    let starter = {
        let supervisor = Arc::clone(&supervisor);
        let registration = registration.clone();
        thread::spawn(move || {
            let mut supervisor = supervisor.lock().unwrap();
            locked.send(()).unwrap();
            launch(&mut supervisor, &registration).unwrap();
        })
    };
    started_locking.recv().unwrap();
    let observed = supervisor.lock().unwrap().inspect(&registration).unwrap();
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "the lock was held"
    );
    assert!(matches!(
        observed,
        SupervisorObservation::Instance(instance)
            if instance.phase() == SupervisorPhase::Starting
    ));
    starter.join().unwrap();

    // Stopping it during the broker's bootstrap ends both at once.
    let mut supervisor = supervisor.lock().unwrap();
    let (host, broker) = processes(&mut supervisor, &registration);
    assert!(alive(host) && alive(broker));
    let asked = Instant::now();
    supervisor.stop(registration.host_name()).unwrap();
    assert!(asked.elapsed() < Duration::from_secs(10), "stop waited");
    assert!(!alive(broker), "the broker was left behind");
    assert!(!alive(host), "the host was left behind");
    assert_eq!(supervisor.running_host_pumps(), 0);
    // Asked for, so not a failed launch.
    assert!(!supervisor.launch_failed(registration.host_name()));
    assert!(matches!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Instance(instance) if exited(instance.phase())
    ));
}

#[test]
fn a_broker_that_misses_its_deadline_is_a_launch_failure() {
    let long = Duration::from_secs(60);
    let short = Duration::from_secs(2);
    // Its own deadline, and the host's, which caps it.
    for (bootstrap_timeout, ready_timeout) in [(long, short), (short, long)] {
        let world = World::new();
        let registration = world.scratch.package(&[]);
        let mut supervisor =
            world.supervisor_with(SILENT_BROKER, &SEED, bootstrap_timeout, ready_timeout);
        let began = Instant::now();
        launch(&mut supervisor, &registration).unwrap();
        let started = processes(&mut supervisor, &registration);
        assert_launch_fails(&mut supervisor, &registration, started);
        assert!(began.elapsed() >= short, "failed before the deadline");
    }
}

#[test]
fn a_broker_that_exits_before_ready_is_a_launch_failure() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let timeout = Duration::from_secs(60);
    let mut supervisor = world.supervisor_with(EXITING_BROKER, &SEED, timeout, timeout);
    launch(&mut supervisor, &registration).unwrap();
    // It may have exited already, so the ids are read without a refresh
    // having to succeed first.
    let broker = await_broker_id(&supervisor, &registration);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Err(error) = supervisor.inspect(&registration) {
            assert_eq!(error, ProcessSupervisorError::BrokerLaunch);
            break;
        }
        assert!(Instant::now() < deadline, "the launch never failed");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(supervisor.launch_failed(registration.host_name()));
    assert_eq!(supervisor.broker_process_id(registration.host_name()), None);
    assert!(!alive(broker), "the broker was left behind");
}

#[test]
fn dropping_the_supervisor_during_broker_bootstrap_leaves_no_process() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let timeout = Duration::from_secs(60);
    let mut supervisor = world.supervisor_with(SILENT_BROKER, &SEED, timeout, timeout);
    launch(&mut supervisor, &registration).unwrap();
    let (host, broker) = processes(&mut supervisor, &registration);
    let began = Instant::now();
    drop(supervisor);
    assert!(began.elapsed() < Duration::from_secs(10), "shutdown waited");
    assert!(!alive(broker), "the broker was left behind");
    assert!(!alive(host), "the host was left behind");
}

#[test]
fn a_reservation_left_by_a_dead_broker_is_abandoned_at_launch() {
    let world = World::new();
    // What a broker killed mid-publish leaves behind.
    let store = ChannelStore::new(&*world.backend, channel());
    store.initialize().unwrap();
    store
        .reserve_append(
            AppendRequest {
                message_id: uuid_v7(99),
                timestamp_ns: 1,
                originator_id: b"weather".to_vec(),
                key_epoch: KeyEpoch(0),
                content_type: "text/plain".to_owned(),
            },
            b"lost",
        )
        .unwrap();
    let result = world.scratch.result();
    let registration = world
        .scratch
        .package(&[("PUBLISH", result.to_str().unwrap())]);
    let mut supervisor = world.supervisor(&SEED);
    launch(&mut supervisor, &registration).unwrap();
    drive_until(&mut supervisor, &registration, || result.is_file());
    let answered = fs::read_to_string(&result).unwrap();
    // Not stuck behind the old reservation: published, at the next sequence.
    assert!(answered.contains("sequence: 1"), "{answered}");
}

#[test]
fn a_host_with_no_binding_resolution_is_refused() {
    let world = World::new();
    *world.bindings.wired.lock().unwrap() = false;
    let registration = world.scratch.package(&[]);
    let mut supervisor = world.supervisor(&SEED);
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::LaunchBindings)
    );
}

// ---- the broker's disk work, off the lock (issue 22659) --------------------

/// A disk that stalls: once armed, every read of the broker binary waits
/// until released. It gives up on its own, so that a supervisor that does
/// wait for the hash fails its assertions instead of hanging the test.
#[derive(Debug, Default)]
struct StalledReads {
    state: Mutex<Stall>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct Stall {
    armed: bool,
    waiting: bool,
}

impl StalledReads {
    fn arm(&self) {
        self.state.lock().unwrap().armed = true;
    }

    fn release(&self) {
        self.state.lock().unwrap().armed = false;
        self.changed.notify_all();
    }

    /// Wait until a read is being held.
    fn await_read(&self) {
        let state = self.state.lock().unwrap();
        let (_state, timeout) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(30), |state| !state.waiting)
            .unwrap();
        assert!(!timeout.timed_out(), "the broker was never read");
    }
}

impl ReadGate for StalledReads {
    fn before_read(&self, _offset: u64) -> std::io::Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.armed {
            state.waiting = true;
            self.changed.notify_all();
            let (mut state, timeout) = self
                .changed
                .wait_timeout_while(state, Duration::from_secs(20), |state| state.armed)
                .unwrap();
            // Given up once, not once per read.
            if timeout.timed_out() {
                state.armed = false;
            }
        }
        Ok(())
    }
}

/// The broker, verified through `reads`, as [`broker_program`] builds it.
fn gated_program(scratch: &Scratch, reads: Arc<StalledReads>) -> BrokerProgram {
    #[cfg(windows)]
    let path = {
        let copy = scratch.0.join("gated-broker.exe");
        fs::copy(BROKER, &copy).unwrap();
        copy
    };
    #[cfg(not(windows))]
    let path = {
        let _ = scratch;
        PathBuf::from(BROKER)
    };
    let digest = coding_adventures_sha256::sha256(&fs::read(&path).unwrap());
    let broker = VerifiedExecutable::open_gated(&path, digest, reads).unwrap();
    #[cfg(target_os = "macos")]
    return BrokerProgram::new(broker, pinned(SHIM)).unwrap();
    #[cfg(target_os = "linux")]
    return BrokerProgram::new(broker);
    #[cfg(windows)]
    BrokerProgram::new(broker, grant_ledger())
}

/// The daemon calls the supervisor under its control-plane lock, so hashing
/// the broker binary, however slow the disk, must not happen under it.
#[test]
fn a_slow_broker_hash_does_not_hold_the_supervisors_lock() {
    let world = World::new();
    let result = world.scratch.result();
    let registration = world
        .scratch
        .package(&[("PUBLISH", result.to_str().unwrap())]);
    let reads = Arc::new(StalledReads::default());
    let timeout = Duration::from_secs(60);
    let supervisor = Arc::new(Mutex::new(world.supervisor_running(
        gated_program(&world.scratch, Arc::clone(&reads)),
        &SEED,
        timeout,
        timeout,
    )));
    reads.arm();
    let began = Instant::now();
    let starter = {
        let supervisor = Arc::clone(&supervisor);
        let registration = registration.clone();
        thread::spawn(move || launch(&mut supervisor.lock().unwrap(), &registration))
    };
    reads.await_read();
    // The hash is stalled now. The daemon's other calls must still get in.
    {
        let mut supervisor = supervisor.lock().unwrap();
        let observed = supervisor.inspect(&registration).unwrap();
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "the lock was held while the broker was hashed"
        );
        assert!(matches!(
            observed,
            SupervisorObservation::Instance(instance)
                if instance.phase() == SupervisorPhase::Starting
        ));
        // Nothing has been run from a binary not yet verified.
        assert_eq!(supervisor.broker_process_id(registration.host_name()), None);
    }
    starter.join().unwrap().unwrap();

    reads.release();
    let mut supervisor = supervisor.lock().unwrap();
    drive_until(&mut supervisor, &registration, || result.is_file());
    let answered = fs::read_to_string(&result).unwrap();
    assert!(answered.starts_with("Published"), "{answered}");
}

/// A host ended while its broker is still being verified: `stop` does not
/// wait for the disk, the agent gets no second broker meanwhile, and the
/// cancelled launch leaves nothing behind.
#[test]
fn stopping_during_the_broker_hash_does_not_wait_for_it() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let reads = Arc::new(StalledReads::default());
    let timeout = Duration::from_secs(60);
    let mut supervisor = world.supervisor_running(
        gated_program(&world.scratch, Arc::clone(&reads)),
        &SEED,
        timeout,
        timeout,
    );
    reads.arm();
    launch(&mut supervisor, &registration).unwrap();
    reads.await_read();
    let asked = Instant::now();
    supervisor.stop(registration.host_name()).unwrap();
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "stop waited for the hash"
    );
    assert!(!supervisor.launch_failed(registration.host_name()));
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::BrokerBusy)
    );

    reads.release();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match launch(&mut supervisor, &registration) {
            Ok(()) => break,
            Err(error) => assert_eq!(error, ProcessSupervisorError::BrokerBusy),
        }
        assert!(Instant::now() < deadline, "the old launch never finished");
        thread::sleep(Duration::from_millis(10));
    }
    await_phase(&mut supervisor, &registration, running);
}

struct Unheard;

impl ResponseSink for Unheard {
    fn deliver(&mut self, _response: DataPlaneResponse) -> Result<(), HostGone> {
        Err(HostGone)
    }
}

/// A broker that arrives after its slot was ended is killed, not kept.
#[test]
fn a_broker_that_starts_after_its_slot_was_ended_is_killed() {
    let world = World::new();
    let program = broker_program(&world.scratch, SILENT_BROKER);
    let keys = world.keys(&SEED);
    let binding = world
        .bindings
        .pipeline_binding(&world.scratch.package(&[]))
        .unwrap();
    let (started, spawned) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let launched = binding.clone();
    let resolve = binding.clone();
    let (slot, relay) = start_relay_launching(
        Box::new(move || {
            let mut pending = spawn(&program, &launched, &keys)?;
            started.send(pending.child().id()).unwrap();
            let _ = released.recv_timeout(Duration::from_secs(20));
            Ok(pending)
        }),
        Arc::clone(&world.backend),
        world.metadata(),
        Box::new(PinnedBindingResolver::new(
            move || Some(resolve.clone()),
            &binding,
        )),
        Box::new(Unheard),
        RelayConfig::default(),
        Duration::from_secs(60),
        Instant::now() + Duration::from_secs(60),
    )
    .unwrap();
    let broker = spawned.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(alive(broker));
    assert_eq!(slot.end(), Ok(false), "nothing was in the slot yet");
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !relay.is_finished() {
        assert!(Instant::now() < deadline, "the relay never ended");
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(slot.id(), None);
    assert!(!alive(broker), "the late broker was left behind");
}

/// Refresh until a launch is reported failed, checking that no broker process
/// was ever held for it.
#[cfg(unix)]
fn assert_no_broker_starts(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        assert_eq!(supervisor.broker_process_id(registration.host_name()), None);
        match supervisor.inspect(registration) {
            Err(error) => {
                assert_eq!(error, ProcessSupervisorError::BrokerLaunch);
                break;
            }
            Ok(_) => assert!(Instant::now() < deadline, "the launch never failed"),
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(supervisor.launch_failed(registration.host_name()));
}

/// A copy of `source` at `name` in the scratch directory. Made by `cp`, so
/// that no descriptor open for writing is ever in this process, where another
/// test's fork could carry it into the exec (`ETXTBSY`).
#[cfg(unix)]
fn copied(scratch: &Scratch, source: &str, name: &str) -> PathBuf {
    let copy = scratch.0.join(name);
    let status = std::process::Command::new("cp")
        .arg(source)
        .arg(&copy)
        .status()
        .unwrap();
    assert!(status.success());
    copy
}

/// Linux executes the descriptor that was hashed, so a different file put at
/// the path afterwards is not what runs.
#[cfg(target_os = "linux")]
#[test]
fn a_binary_swapped_in_after_verification_is_not_what_runs() {
    let world = World::new();
    let result = world.scratch.result();
    let registration = world
        .scratch
        .package(&[("PUBLISH", result.to_str().unwrap())]);
    let path = copied(&world.scratch, BROKER, "swapped-broker");
    let program = BrokerProgram::new(pinned(path.to_str().unwrap()));
    // A broker that exits at once, under the verified one's name.
    let other = copied(&world.scratch, EXITING_BROKER, "other-broker");
    fs::rename(&other, &path).unwrap();
    let timeout = Duration::from_secs(10);
    let mut supervisor = world.supervisor_running(program, &SEED, timeout, timeout);
    launch(&mut supervisor, &registration).unwrap();
    drive_until(&mut supervisor, &registration, || result.is_file());
    let answered = fs::read_to_string(&result).unwrap();
    assert!(answered.starts_with("Published"), "{answered}");
}

/// The same file rewritten in place keeps the descriptor but not the bytes,
/// so the hash before each launch must refuse it.
#[cfg(unix)]
#[test]
fn a_binary_modified_in_place_after_verification_is_refused() {
    let world = World::new();
    let result = world.scratch.result();
    let registration = world
        .scratch
        .package(&[("PUBLISH", result.to_str().unwrap())]);
    let path = copied(&world.scratch, BROKER, "modified-broker");
    #[cfg(target_os = "linux")]
    let program = BrokerProgram::new(pinned(path.to_str().unwrap()));
    #[cfg(target_os = "macos")]
    let program = BrokerProgram::new(pinned(path.to_str().unwrap()), pinned(SHIM)).unwrap();
    let mut bytes = fs::read(&path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&path, bytes).unwrap();
    let timeout = Duration::from_secs(10);
    let mut supervisor = world.supervisor_running(program, &SEED, timeout, timeout);
    launch(&mut supervisor, &registration).unwrap();
    assert_no_broker_starts(&mut supervisor, &registration);
    assert!(!result.exists(), "the host ran without a verified broker");
}

/// The secret-directory check now runs on the relay thread; it still keeps
/// any broker from starting.
#[cfg(unix)]
#[test]
fn a_key_directory_open_to_others_starts_no_broker() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let mut supervisor = world.supervisor(&SEED);
    fs::set_permissions(&world.scratch.0, fs::Permissions::from_mode(0o755)).unwrap();
    launch(&mut supervisor, &registration).unwrap();
    assert_no_broker_starts(&mut supervisor, &registration);
    fs::set_permissions(&world.scratch.0, fs::Permissions::from_mode(0o700)).unwrap();
}

// ---- reservation abandonment, off the lock (issue 22681) -------------------

/// Storage whose writes stall while armed. Like [`StalledReads`] it gives up
/// on its own, so a supervisor that writes under its lock fails the assertions
/// instead of hanging.
struct StalledWrites {
    inner: Arc<dyn StorageBackend>,
    stall: Arc<StalledReads>,
}

impl StorageBackend for StalledWrites {
    fn initialize(&self) -> Result<(), StorageError> {
        self.inner.initialize()
    }

    fn get(&self, namespace: &str, key: &str) -> Result<Option<StorageRecord>, StorageError> {
        self.inner.get(namespace, key)
    }

    fn put(&self, input: StoragePutInput) -> Result<StorageRecord, StorageError> {
        self.stall.before_read(0).expect("the stall never fails");
        self.inner.put(input)
    }

    fn delete(
        &self,
        namespace: &str,
        key: &str,
        if_revision: Option<&Revision>,
    ) -> Result<(), StorageError> {
        self.inner.delete(namespace, key, if_revision)
    }

    fn list(
        &self,
        namespace: &str,
        options: StorageListOptions,
    ) -> Result<StoragePage, StorageError> {
        self.inner.list(namespace, options)
    }

    fn stat(&self, namespace: &str, key: &str) -> Result<Option<StorageStat>, StorageError> {
        self.inner.stat(namespace, key)
    }

    fn acquire_lease(&self, name: &str, ttl_ms: u64) -> Result<Option<StorageLease>, StorageError> {
        self.inner.acquire_lease(name, ttl_ms)
    }
}

/// Abandoning the previous broker's reservations writes storage. However slow
/// the write, it must not happen under the daemon's control-plane lock, and no
/// broker may be started before it is done.
#[test]
fn a_slow_reservation_abandon_does_not_hold_the_supervisors_lock() {
    let mut world = World::new();
    let store_backend = Arc::clone(&world.backend);
    let store = ChannelStore::new(&*store_backend, channel());
    store.initialize().unwrap();
    store
        .reserve_append(
            AppendRequest {
                message_id: uuid_v7(99),
                timestamp_ns: 1,
                originator_id: b"weather".to_vec(),
                key_epoch: KeyEpoch(0),
                content_type: "text/plain".to_owned(),
            },
            b"lost",
        )
        .unwrap();
    let stall = Arc::new(StalledReads::default());
    world.backend = Arc::new(StalledWrites {
        inner: Arc::clone(&store_backend),
        stall: Arc::clone(&stall),
    });
    let result = world.scratch.result();
    let registration = world
        .scratch
        .package(&[("PUBLISH", result.to_str().unwrap())]);
    let timeout = Duration::from_secs(60);
    let mut supervisor = world.supervisor_with(BROKER, &SEED, timeout, timeout);
    stall.arm();
    let began = Instant::now();
    launch(&mut supervisor, &registration).unwrap();
    stall.await_read();
    let observed = supervisor.inspect(&registration).unwrap();
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "the reservation was abandoned under the lock"
    );
    assert!(matches!(
        observed,
        SupervisorObservation::Instance(instance)
            if instance.phase() == SupervisorPhase::Starting
    ));
    assert_eq!(supervisor.broker_process_id(registration.host_name()), None);

    stall.release();
    drive_until(&mut supervisor, &registration, || result.is_file());
    let answered = fs::read_to_string(&result).unwrap();
    assert!(answered.contains("sequence: 1"), "{answered}");
}

/// The same registration under another host name.
fn renamed(registration: &HostRegistration, name: &str) -> HostRegistration {
    HostRegistration::new(
        HostName::new(name).unwrap(),
        registration.package_path().clone(),
        *registration.package_hash(),
        registration.restart_policy(),
    )
}

/// A thread still launching one agent's broker may yet abandon reservations on
/// its channels. A rewire that hands such a channel to another agent must wait
/// for it, or the old thread could give back the new broker's reservation.
/// The claim also outlives the old host's entry being replaced.
#[test]
fn a_channel_is_not_handed_on_while_an_old_launch_can_still_abandon_on_it() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let reads = Arc::new(StalledReads::default());
    let timeout = Duration::from_secs(60);
    let mut supervisor = world.supervisor_running(
        gated_program(&world.scratch, Arc::clone(&reads)),
        &SEED,
        timeout,
        timeout,
    );
    reads.arm();
    launch(&mut supervisor, &registration).unwrap();
    reads.await_read();
    supervisor.stop(registration.host_name()).unwrap();

    let other = renamed(&registration, "other");
    world
        .bindings
        .rewire("other", fresh_agent(), launch_bindings());
    assert_eq!(
        launch(&mut supervisor, &other),
        Err(ProcessSupervisorError::BrokerBusy)
    );

    // The first host, rewired to no channel, is relaunched without a broker:
    // the old broker's thread is still remembered.
    let none = LaunchBindings::new(vec![], None).unwrap();
    world.bindings.rewire("weather", world.agent.clone(), none);
    launch(&mut supervisor, &registration).unwrap();
    assert_eq!(
        launch(&mut supervisor, &other),
        Err(ProcessSupervisorError::BrokerBusy)
    );
    reads.release();
}

/// Refuses the pump of one host, as a thread that cannot be created would.
/// It first waits until that host's broker thread is inside the stalled read:
/// torn down any earlier, the thread would see it was cancelled and finish
/// without doing anything.
struct NoPumpFor(&'static str, Arc<StalledReads>);

impl LaunchGate for NoPumpFor {
    fn admit_verification(&self, _registration: &HostRegistration) -> bool {
        true
    }

    fn admit_pump(&self, registration: &HostRegistration) -> bool {
        if registration.host_name().as_str() != self.0 {
            return true;
        }
        self.1.await_read();
        false
    }
}

/// A launch that fails after its broker's thread was started is torn down,
/// but that thread may still be abandoning reservations: its claim on the
/// channel outlives the failed launch.
#[test]
fn a_launch_that_fails_late_keeps_its_brokers_claim() {
    let world = World::new();
    let registration = world.scratch.package(&[]);
    let reads = Arc::new(StalledReads::default());
    let timeout = Duration::from_secs(60);
    let mut supervisor = world
        .supervisor_running(
            gated_program(&world.scratch, Arc::clone(&reads)),
            &SEED,
            timeout,
            timeout,
        )
        .with_launch_gate(Arc::new(NoPumpFor("weather", Arc::clone(&reads))));
    reads.arm();
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::ProcessIo)
    );

    let other = renamed(&registration, "other");
    world
        .bindings
        .rewire("other", fresh_agent(), launch_bindings());
    assert_eq!(
        launch(&mut supervisor, &other),
        Err(ProcessSupervisorError::BrokerBusy)
    );
    reads.release();
}
