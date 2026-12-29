use chief_of_staff_host_control_protocol::{
    ChannelBinding, ChannelBindingAccess, CompletionFinishReason, CompletionProvider,
    CompletionUsage, DataPlaneFailure, DataPlaneRequest, DataPlaneResponse, LaunchBindings,
    LevelOneModelBinding, ModelToolCall, ModelToolDefinition, ModelToolResult, RequestId,
    ToolCompletionOutput, ToolCompletionResult,
};
use chief_of_staff_host_data_plane::HostDataPlaneDispatcher;
use chief_of_staff_host_runtime::{
    AgentPackageRuntime, DenoLaunchPlan, PackageKeyType, PackageKeyring, TrustedPackageKey,
};
use chief_of_staff_process_supervisor::{
    DenyHostLaunchBindings, FrameBudget, HostLaunchBindingProvider, HostProgram,
    LaunchBindingProviderError, LaunchGate, MonotonicClock, Pacer, ProcessHostSupervisor,
    ProcessSupervisorConfig, ProcessSupervisorError, RequestBudget, SessionIdSource,
    SystemMonotonicClock, ThreadPacer,
};
use chief_of_staff_secure_host_channel::SessionId;
use chief_of_staff_service_reconciler::{HostSupervisor, SupervisorObservation, SupervisorPhase};
use chief_of_staff_service_registry::{HostName, HostRegistration, PackagePath, RestartPolicy};
use chief_of_staff_tool_api::PrivilegeTier;
use coding_adventures_ed25519::{generate_keypair, sign};
use coding_adventures_sha256::Sha256Hasher;
use coding_adventures_x3dh::generate_identity_keypair;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TEST_SEED: [u8; 32] = [42; 32];
const TEST_KEY_ID: &str = "prod-test";
/// A developer key: its ceiling is Tier 1 (`TrustedPackageKey::new` will not
/// build a higher one).
const DEVELOPER_KEY_ID: &str = "dev-test";
const DEVELOPER_SEED: [u8; 32] = [43; 32];
const HASH_DOMAIN: &[u8] = b"chief-agent-package-v1\0";

/// A per-process counter for temporary names. Tests run in parallel, and
/// the clock is coarse (microseconds on macOS, 100 ns on Windows), so two
/// of them can read the same time: process id and clock alone can name one
/// path twice. The counter makes every name in this process distinct; the
/// time keeps names distinct across runs that reuse a pid.
fn unique_suffix() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct TestPackage {
    path: PathBuf,
    digest: [u8; 32],
}

impl TestPackage {
    fn new(label: &str, marker: Option<&str>) -> Self {
        Self::with_marker(label, marker.map(|marker| (marker, b"1".as_slice())))
    }

    fn with_marker(label: &str, marker: Option<(&str, &[u8])>) -> Self {
        let path = std::env::temp_dir().join(format!(
            "chief-process-supervisor-{label}-{}-{}-{}",
            std::process::id(),
            unique_suffix(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("code")).unwrap();
        fs::write(path.join("manifest.json"), manifest_json(0)).unwrap();
        DenoLaunchPlan::write_launch_script(&path).unwrap();
        fs::write(
            path.join("code/agent_runtime.ts"),
            b"console.log('fixture');\n",
        )
        .unwrap();
        if let Some((marker, content)) = marker {
            fs::write(path.join(marker), content).unwrap();
        }
        fs::write(path.join("PUBKEY_ID"), TEST_KEY_ID).unwrap();
        let digest = package_digest(&path);
        let (_, secret_key) = generate_keypair(&TEST_SEED);
        fs::write(path.join("SIGNATURE"), sign(&digest, &secret_key)).unwrap();
        Self { path, digest }
    }

    fn skill(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "chief-process-supervisor-{label}-{}-{}-{}",
            std::process::id(),
            unique_suffix(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("manifest.json"), manifest_json(0)).unwrap();
        fs::write(
            path.join("SKILL.md"),
            b"# Weather\n\nDescribe the weather.\n",
        )
        .unwrap();
        fs::write(path.join("PUBKEY_ID"), TEST_KEY_ID).unwrap();
        let digest = package_digest(&path);
        let (_, secret_key) = generate_keypair(&TEST_SEED);
        fs::write(path.join("SIGNATURE"), sign(&digest, &secret_key)).unwrap();
        Self { path, digest }
    }

    /// A correctly developer-signed Deno package whose signed `manifest.json`
    /// holds exactly `manifest`. Only the manifest's content is at issue.
    fn developer(label: &str, manifest: &[u8]) -> Self {
        let mut package = Self::new(label, None);
        fs::write(package.path.join("manifest.json"), manifest).unwrap();
        fs::write(package.path.join("PUBKEY_ID"), DEVELOPER_KEY_ID).unwrap();
        package.digest = package_digest(&package.path);
        let (_, secret_key) = generate_keypair(&DEVELOPER_SEED);
        fs::write(
            package.path.join("SIGNATURE"),
            sign(&package.digest, &secret_key),
        )
        .unwrap();
        package
    }

    fn registration(&self, host: &str) -> HostRegistration {
        HostRegistration::new(
            HostName::new(host).unwrap(),
            PackagePath::new(self.path.to_str().unwrap()).unwrap(),
            self.digest,
            RestartPolicy::Always,
        )
    }
}

impl Drop for TestPackage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// A valid signed-manifest body claiming privilege tier `tier`.
fn manifest_json(tier: u8) -> Vec<u8> {
    format!(
        r#"{{"version":1,"agent":"supervised-agent","description":"Process supervisor test agent.","privilege_tier":{tier},"channels":{{"reads":["weather-requests"],"writes":["weather-reports"]}},"capabilities":[],"restart_policy":"always","justification":"Uses only declared encrypted channels."}}"#
    )
    .into_bytes()
}

fn package_digest(path: &Path) -> [u8; 32] {
    let mut files = if path.join("SKILL.md").is_file() {
        vec![
            (
                "SKILL.md".to_owned(),
                fs::read(path.join("SKILL.md")).unwrap(),
            ),
            (
                "manifest.json".to_owned(),
                fs::read(path.join("manifest.json")).unwrap(),
            ),
        ]
    } else {
        vec![
            (
                "code/agent_runtime.ts".to_owned(),
                fs::read(path.join("code/agent_runtime.ts")).unwrap(),
            ),
            (
                "launch.sh".to_owned(),
                fs::read(path.join("launch.sh")).unwrap(),
            ),
            (
                "manifest.json".to_owned(),
                fs::read(path.join("manifest.json")).unwrap(),
            ),
        ]
    };
    for marker in [
        "DATA_PLANE",
        "EXIT_BEFORE_READY",
        "FLOOD",
        "HEARTBEAT_FLOOD",
        "IGNORE_TERMINATE",
        "NEVER_READY",
        "ORPHAN",
        "NO_HEARTBEAT",
        "ONE_REQUEST",
        "OVERSIZED_BOOTSTRAP",
        "REPORT_DESCRIPTORS",
        "SILENT_BOOTSTRAP",
        "WRONG_READY",
    ] {
        let marker_path = path.join(marker);
        if marker_path.is_file() {
            files.push((marker.to_owned(), fs::read(marker_path).unwrap()));
        }
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = Sha256Hasher::new();
    hasher.update(HASH_DOMAIN);
    for (name, bytes) in files {
        hasher.update(&(name.len() as u64).to_be_bytes());
        hasher.update(name.as_bytes());
        hasher.update(&(bytes.len() as u64).to_be_bytes());
        hasher.update(&bytes);
    }
    hasher.digest()
}

fn uuid_v7(last: u8) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    bytes[15] = last;
    bytes
}

fn tool_completion_result() -> ToolCompletionResult {
    ToolCompletionResult {
        output: ToolCompletionOutput::ToolCall(ModelToolCall {
            call_id: "call-1".to_string(),
            name: "smart_home.list_entities".to_string(),
            arguments: serde_json::json!({}),
        }),
        model: "test-model".to_string(),
        provider: CompletionProvider {
            vendor: "fixture".to_string(),
            model_family: "weather".to_string(),
            model_version: "v1".to_string(),
            endpoint: None,
        },
        usage: CompletionUsage {
            input_tokens: 1,
            output_tokens: 1,
            cached_tokens: 0,
        },
        finish_reason: CompletionFinishReason::Stop,
        latency_ms: 1,
        polyfill_used: false,
    }
}

fn model_tools() -> Vec<ModelToolDefinition> {
    vec![ModelToolDefinition {
        name: "smart_home.list_entities".to_string(),
        description: "List normalized entities".to_string(),
        input_schema: serde_json::json!({"type": "object"}),
    }]
}

fn keyring() -> PackageKeyring {
    let (public_key, _) = generate_keypair(&TEST_SEED);
    let mut keyring = PackageKeyring::new();
    keyring
        .trust(
            TrustedPackageKey::new(
                TEST_KEY_ID,
                PackageKeyType::Production,
                public_key,
                PrivilegeTier::Tier3,
            )
            .unwrap(),
        )
        .unwrap();
    let (developer_public_key, _) = generate_keypair(&DEVELOPER_SEED);
    keyring
        .trust(
            TrustedPackageKey::new(
                DEVELOPER_KEY_ID,
                PackageKeyType::Developer,
                developer_public_key,
                PrivilegeTier::Tier1,
            )
            .unwrap(),
        )
        .unwrap();
    keyring
}

/// Counts what the supervisor asked for on its way to launching a host. Both
/// are asked before `Command::spawn`, so zero calls means nothing launched.
#[derive(Default)]
struct LaunchProbe {
    bindings: AtomicU64,
    sessions: Arc<AtomicU64>,
}

impl HostLaunchBindingProvider for LaunchProbe {
    fn launch_bindings(
        &self,
        registration: &HostRegistration,
        runtime: AgentPackageRuntime,
    ) -> Result<LaunchBindings, LaunchBindingProviderError> {
        self.bindings.fetch_add(1, Ordering::SeqCst);
        TestLaunchBindings.launch_bindings(registration, runtime)
    }
}

struct CountingSessions(Arc<AtomicU64>, TestSessions);

impl SessionIdSource for CountingSessions {
    fn next_session(&mut self) -> Result<SessionId, ProcessSupervisorError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        self.1.next_session()
    }
}

/// Start `package` and require the typed refusal with nothing launched.
fn assert_refused_before_launch(package: &TestPackage, expected: ProcessSupervisorError) {
    let registration = package.registration("refused-host");
    let probe = Arc::new(LaunchProbe::default());
    let config = ProcessSupervisorConfig::new(
        HostProgram::new(
            env!("CARGO_BIN_EXE_process-supervisor-test-child"),
            std::iter::empty::<&str>(),
        )
        .unwrap(),
        Duration::from_secs(3),
        Duration::from_secs(1),
    )
    .unwrap();
    let mut supervisor = ProcessHostSupervisor::new(
        config,
        Arc::new(keyring()),
        probe.clone(),
        Arc::new(generate_identity_keypair()),
        Arc::new(TestClock::default()),
        Arc::new(ThreadPacer),
        Box::new(CountingSessions(probe.sessions.clone(), TestSessions(0))),
    );

    assert_eq!(launch(&mut supervisor, &registration), Err(expected));
    assert_eq!(probe.bindings.load(Ordering::SeqCst), 0);
    assert_eq!(probe.sessions.load(Ordering::SeqCst), 0);
    assert_eq!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Absent
    );
}

#[derive(Default)]
struct TestClock(AtomicU64);

impl MonotonicClock for TestClock {
    fn now_ns(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }
}

struct TestSessions(u8);

impl SessionIdSource for TestSessions {
    fn next_session(&mut self) -> Result<SessionId, ProcessSupervisorError> {
        self.0 = self.0.wrapping_add(1);
        let mut bytes = [0u8; 16];
        bytes[6] = 0x70;
        bytes[8] = 0x80;
        bytes[15] = self.0;
        SessionId::new(bytes).map_err(|_| ProcessSupervisorError::SessionGeneration)
    }
}

struct TestLaunchBindings;

impl HostLaunchBindingProvider for TestLaunchBindings {
    fn launch_bindings(
        &self,
        _registration: &HostRegistration,
        runtime: AgentPackageRuntime,
    ) -> Result<LaunchBindings, LaunchBindingProviderError> {
        let channels = vec![
            ChannelBinding::new("weather-requests", ChannelBindingAccess::Read, uuid_v7(1))
                .unwrap(),
            ChannelBinding::new("weather-reports", ChannelBindingAccess::Write, uuid_v7(2))
                .unwrap(),
        ];
        let model = match runtime {
            AgentPackageRuntime::Skill => {
                Some(LevelOneModelBinding::new("test-model", 0.0, 128).unwrap())
            }
            AgentPackageRuntime::Deno => None,
        };
        LaunchBindings::new(channels, model).map_err(|_| LaunchBindingProviderError)
    }
}

fn new_supervisor(
    keyring: Arc<PackageKeyring>,
    identity: Arc<coding_adventures_x3dh::IdentityKeyPair>,
    bootstrap_timeout: Duration,
    graceful_timeout: Duration,
) -> ProcessHostSupervisor {
    new_supervisor_with_bindings(
        keyring,
        Arc::new(TestLaunchBindings),
        identity,
        bootstrap_timeout,
        graceful_timeout,
    )
}

fn new_supervisor_with_bindings(
    keyring: Arc<PackageKeyring>,
    launch_bindings: Arc<dyn HostLaunchBindingProvider>,
    identity: Arc<coding_adventures_x3dh::IdentityKeyPair>,
    bootstrap_timeout: Duration,
    graceful_timeout: Duration,
) -> ProcessHostSupervisor {
    new_supervisor_full(
        keyring,
        launch_bindings,
        identity,
        bootstrap_timeout,
        graceful_timeout,
        Arc::new(TestClock::default()),
        Arc::new(ThreadPacer),
    )
}

fn new_supervisor_with_clock(
    keyring: Arc<PackageKeyring>,
    identity: Arc<coding_adventures_x3dh::IdentityKeyPair>,
    bootstrap_timeout: Duration,
    graceful_timeout: Duration,
    clock: Arc<dyn MonotonicClock>,
) -> ProcessHostSupervisor {
    new_supervisor_full(
        keyring,
        Arc::new(TestLaunchBindings),
        identity,
        bootstrap_timeout,
        graceful_timeout,
        clock,
        Arc::new(ThreadPacer),
    )
}

fn new_supervisor_full(
    keyring: Arc<PackageKeyring>,
    launch_bindings: Arc<dyn HostLaunchBindingProvider>,
    identity: Arc<coding_adventures_x3dh::IdentityKeyPair>,
    bootstrap_timeout: Duration,
    graceful_timeout: Duration,
    clock: Arc<dyn MonotonicClock>,
    pacer: Arc<dyn Pacer>,
) -> ProcessHostSupervisor {
    let program = HostProgram::new(
        env!("CARGO_BIN_EXE_process-supervisor-test-child"),
        std::iter::empty::<&str>(),
    )
    .unwrap();
    let config =
        ProcessSupervisorConfig::new(program, bootstrap_timeout, graceful_timeout).unwrap();
    ProcessHostSupervisor::new(
        config,
        keyring,
        launch_bindings,
        identity,
        clock,
        pacer,
        Box::new(TestSessions(0)),
    )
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
    expected: SupervisorPhase,
) -> chief_of_staff_service_reconciler::SupervisorInstance {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match supervisor.inspect(registration) {
            Ok(SupervisorObservation::Instance(instance)) if instance.phase() == expected => {
                return instance
            }
            Ok(_) => {}
            Err(error) => panic!("unexpected supervisor error: {error}"),
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {expected:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn real_child_reaches_running_and_stops_gracefully() {
    let package = TestPackage::new("graceful", None);
    let registration = package.registration("fixture-host");
    let keyring = Arc::new(keyring());
    let identity = Arc::new(generate_identity_keypair());
    let mut supervisor = new_supervisor(
        Arc::clone(&keyring),
        Arc::clone(&identity),
        Duration::from_secs(3),
        Duration::from_secs(1),
    );

    launch(&mut supervisor, &registration).unwrap();
    let starting = supervisor.inspect(&registration).unwrap();
    let first_pid = match starting {
        SupervisorObservation::Instance(instance) => instance.process_id().unwrap(),
        SupervisorObservation::Absent => panic!("spawned child was absent"),
    };
    launch(&mut supervisor, &registration).unwrap();
    let running = await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    assert_eq!(running.process_id(), Some(first_pid));
    assert_eq!(running.package_hash(), &package.digest);
    assert!(running.last_heartbeat_ns().is_some());
    assert!(running.control_channel_id().is_some());

    supervisor.stop(registration.host_name()).unwrap();
    let exited = await_phase(
        &mut supervisor,
        &registration,
        SupervisorPhase::Exited { exit_code: Some(0) },
    );
    assert_eq!(exited.process_id(), None);
    supervisor.stop(registration.host_name()).unwrap();
}

#[test]
fn real_child_exchanges_all_authenticated_data_plane_operations() {
    let package = TestPackage::new("data-plane", Some("DATA_PLANE"));
    let registration = package.registration("data-plane-host");
    let host_name = HostName::new("data-plane-host").unwrap();
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    );
    assert_eq!(
        supervisor.pending_data_plane_request(&host_name),
        Err(ProcessSupervisorError::HostNotFound)
    );
    assert_eq!(
        supervisor.respond_data_plane(
            &host_name,
            DataPlaneResponse::Failed {
                id: RequestId::new(1).unwrap(),
                failure: DataPlaneFailure::Unavailable,
            },
        ),
        Err(ProcessSupervisorError::HostNotFound)
    );
    launch(&mut supervisor, &registration).unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut operations = Vec::new();
    while operations.len() < 7 {
        if let Some(request) = supervisor.pending_data_plane_request(&host_name).unwrap() {
            let response = match request {
                DataPlaneRequest::Receive { id, .. } => {
                    operations.push("receive");
                    DataPlaneResponse::Received {
                        id,
                        messages: Vec::new(),
                    }
                }
                DataPlaneRequest::Publish { id, .. } => {
                    operations.push("publish");
                    DataPlaneResponse::Published {
                        id,
                        message_id: uuid_v7(4),
                        sequence: 1,
                        timestamp_ns: 10,
                    }
                }
                DataPlaneRequest::Acknowledge { id, .. } => {
                    operations.push("acknowledge");
                    DataPlaneResponse::Acknowledged { id, sequence: 2 }
                }
                DataPlaneRequest::Complete { id, .. } => {
                    operations.push("complete");
                    DataPlaneResponse::Failed {
                        id,
                        failure: DataPlaneFailure::Unavailable,
                    }
                }
                DataPlaneRequest::ListModelTools { id } => {
                    operations.push("list_model_tools");
                    DataPlaneResponse::ModelToolsListed {
                        id,
                        tools: model_tools(),
                    }
                }
                DataPlaneRequest::CompleteWithTools { id, .. } => {
                    operations.push("complete_with_tools");
                    DataPlaneResponse::ToolCompleted {
                        id,
                        result: Box::new(tool_completion_result()),
                    }
                }
                DataPlaneRequest::ExecuteTool { id, call } => {
                    operations.push("execute_tool");
                    DataPlaneResponse::ToolExecuted {
                        id,
                        result: Box::new(ModelToolResult {
                            call: *call,
                            output: serde_json::json!({"entities": []}),
                            is_error: false,
                        }),
                    }
                }
            };
            supervisor.respond_data_plane(&host_name, response).unwrap();
        } else {
            assert!(Instant::now() < deadline, "timed out waiting for request");
            thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(
        operations,
        [
            "receive",
            "publish",
            "acknowledge",
            "complete",
            "list_model_tools",
            "complete_with_tools",
            "execute_tool"
        ]
    );
    supervisor.stop(&host_name).unwrap();
    assert_eq!(supervisor.pending_data_plane_request(&host_name), Ok(None));
}

#[derive(Default)]
struct TestDataPlaneDispatcher {
    operations: Mutex<Vec<&'static str>>,
}

impl HostDataPlaneDispatcher for TestDataPlaneDispatcher {
    fn dispatch(
        &self,
        _registration: &HostRegistration,
        request: &DataPlaneRequest,
    ) -> DataPlaneResponse {
        match request {
            DataPlaneRequest::Receive { id, .. } => {
                self.operations.lock().unwrap().push("receive");
                DataPlaneResponse::Received {
                    id: *id,
                    messages: Vec::new(),
                }
            }
            DataPlaneRequest::Publish { id, .. } => {
                self.operations.lock().unwrap().push("publish");
                DataPlaneResponse::Published {
                    id: *id,
                    message_id: uuid_v7(4),
                    sequence: 1,
                    timestamp_ns: 10,
                }
            }
            DataPlaneRequest::Acknowledge { id, .. } => {
                self.operations.lock().unwrap().push("acknowledge");
                DataPlaneResponse::Acknowledged {
                    id: *id,
                    sequence: 2,
                }
            }
            DataPlaneRequest::Complete { id, .. } => {
                self.operations.lock().unwrap().push("complete");
                DataPlaneResponse::Failed {
                    id: *id,
                    failure: DataPlaneFailure::Unavailable,
                }
            }
            DataPlaneRequest::ListModelTools { id } => {
                self.operations.lock().unwrap().push("list_model_tools");
                DataPlaneResponse::ModelToolsListed {
                    id: *id,
                    tools: model_tools(),
                }
            }
            DataPlaneRequest::CompleteWithTools { id, .. } => {
                self.operations.lock().unwrap().push("complete_with_tools");
                DataPlaneResponse::ToolCompleted {
                    id: *id,
                    result: Box::new(tool_completion_result()),
                }
            }
            DataPlaneRequest::ExecuteTool { id, call } => {
                self.operations.lock().unwrap().push("execute_tool");
                DataPlaneResponse::ToolExecuted {
                    id: *id,
                    result: Box::new(ModelToolResult {
                        call: (**call).clone(),
                        output: serde_json::json!({"entities": []}),
                        is_error: false,
                    }),
                }
            }
        }
    }
}

#[test]
fn injected_dispatcher_answers_authenticated_requests_automatically() {
    let package = TestPackage::new("automatic-data-plane", Some("DATA_PLANE"));
    let registration = package.registration("automatic-data-plane-host");
    let dispatcher = Arc::new(TestDataPlaneDispatcher::default());
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .with_data_plane_dispatcher(dispatcher.clone());
    launch(&mut supervisor, &registration).unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        supervisor.inspect(&registration).unwrap();
        // The seventh operation is recorded inside `dispatch`, before its
        // answer is sent: wait for the answer too, or stopping now would
        // race it (P2.6d-4 review round 1).
        if dispatcher.operations.lock().unwrap().len() == 7
            && !supervisor
                .data_plane_request_in_flight(registration.host_name())
                .unwrap()
        {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for dispatch");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        *dispatcher.operations.lock().unwrap(),
        [
            "receive",
            "publish",
            "acknowledge",
            "complete",
            "list_model_tools",
            "complete_with_tools",
            "execute_tool"
        ]
    );
    assert_eq!(
        supervisor
            .pending_data_plane_request(registration.host_name())
            .unwrap(),
        None
    );
    supervisor.stop(registration.host_name()).unwrap();
    let exited = await_phase(
        &mut supervisor,
        &registration,
        SupervisorPhase::Exited { exit_code: Some(0) },
    );
    assert_eq!(exited.process_id(), None);
}

/// Answers like [`TestDataPlaneDispatcher`] after a fixed delay, as a slow
/// model completion would.
struct SlowDispatcher {
    delay: Duration,
    inner: TestDataPlaneDispatcher,
}

impl HostDataPlaneDispatcher for SlowDispatcher {
    fn dispatch(
        &self,
        registration: &HostRegistration,
        request: &DataPlaneRequest,
    ) -> DataPlaneResponse {
        thread::sleep(self.delay);
        self.inner.dispatch(registration, request)
    }
}

#[test]
fn host_requests_are_dispatched_without_anyone_inspecting() {
    // Issue 22136: requests were read only inside `refresh`, which only the
    // reconcile tick calls. Here nothing calls `inspect`, `start` on the
    // running host or `stop` after the spawn: the host's seven requests must
    // still be served, by the instance's own pump.
    let package = TestPackage::new("no-inspect", Some("DATA_PLANE"));
    let registration = package.registration("no-inspect-host");
    let dispatcher = Arc::new(TestDataPlaneDispatcher::default());
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .with_data_plane_dispatcher(dispatcher.clone());
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while dispatcher.operations.lock().unwrap().len() < 7 {
        assert!(
            Instant::now() < deadline,
            "requests were not served without a reconcile tick"
        );
        thread::sleep(Duration::from_millis(10));
    }
    supervisor.stop(registration.host_name()).unwrap();
}

#[test]
fn a_host_busy_on_a_slow_request_is_not_stale_at_a_coarse_tick() {
    // Issue 22136, scaled: the host's step is seven round trips of 200 ms
    // each (about 1.4 s) and the tick runs every 200 ms with the
    // reconciler's bound of three ticks (600 ms). Before the fix every round
    // trip also waited for a tick, and the host sent no heartbeat for the
    // whole step, so its reported heartbeat aged past the bound and the
    // reconciler stopped it.
    let interval = Duration::from_millis(200);
    let max_age_ns = (interval * 3).as_nanos() as u64;
    let package = TestPackage::new("not-stale", Some("DATA_PLANE"));
    let registration = package.registration("not-stale-host");
    let dispatcher = Arc::new(SlowDispatcher {
        delay: Duration::from_millis(200),
        inner: TestDataPlaneDispatcher::default(),
    });
    let clock = Arc::new(SystemMonotonicClock::new());
    let mut supervisor = new_supervisor_with_clock(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
        clock.clone(),
    )
    .with_data_plane_dispatcher(dispatcher.clone());
    launch(&mut supervisor, &registration).unwrap();
    let started = Instant::now();
    let deadline = started + Duration::from_secs(15);
    let mut observed_running = 0;
    while dispatcher.inner.operations.lock().unwrap().len() < 7 {
        assert!(Instant::now() < deadline, "the step never finished");
        thread::sleep(interval);
        // One tick: the reconciler samples `now`, then inspects.
        let now = clock.now_ns();
        if let SupervisorObservation::Instance(instance) =
            supervisor.inspect(&registration).unwrap()
        {
            if instance.phase() == SupervisorPhase::Running {
                observed_running += 1;
                let heartbeat = instance.last_heartbeat_ns().unwrap();
                assert!(
                    now.saturating_sub(heartbeat) <= max_age_ns,
                    "a host busy on a request would be stopped as stale"
                );
            }
        }
    }
    assert!(observed_running >= 3, "the step was never observed running");
    assert!(
        started.elapsed() >= Duration::from_millis(1400),
        "the step must outlast the staleness bound"
    );
    supervisor.stop(registration.host_name()).unwrap();
}

/// Holds one host's requests until released, and answers every other
/// host's at once (D18S P2.6d-4).
struct GatedDispatcher {
    gated_host: &'static str,
    released: Mutex<bool>,
    release: std::sync::Condvar,
    inner: TestDataPlaneDispatcher,
}

impl GatedDispatcher {
    fn open(&self) {
        *self.released.lock().unwrap() = true;
        self.release.notify_all();
    }
}

impl HostDataPlaneDispatcher for GatedDispatcher {
    fn dispatch(
        &self,
        registration: &HostRegistration,
        request: &DataPlaneRequest,
    ) -> DataPlaneResponse {
        if registration.host_name().as_str() == self.gated_host {
            let mut released = self.released.lock().unwrap();
            while !*released {
                released = self.release.wait(released).unwrap();
            }
        }
        self.inner.dispatch(registration, request)
    }
}

#[test]
fn a_slow_dispatch_holds_only_its_own_host() {
    // D18S P2.6d-4: completions and tool calls are served on each host's
    // own worker. Before, one slow request held the supervisor's thread,
    // and with it every other host's requests and heartbeats.
    let slow = TestPackage::new("gated-slow", Some("DATA_PLANE"));
    let fast = TestPackage::new("gated-fast", Some("DATA_PLANE"));
    let slow_host = slow.registration("gated-slow-host");
    let fast_host = fast.registration("gated-fast-host");
    let dispatcher = Arc::new(GatedDispatcher {
        gated_host: "gated-slow-host",
        released: Mutex::new(false),
        release: std::sync::Condvar::new(),
        inner: TestDataPlaneDispatcher::default(),
    });
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .with_data_plane_dispatcher(dispatcher.clone());
    launch(&mut supervisor, &slow_host).unwrap();
    launch(&mut supervisor, &fast_host).unwrap();

    // The fast host gets all seven of its answers while the slow host's
    // first request is still held.
    let deadline = Instant::now() + Duration::from_secs(10);
    while dispatcher.inner.operations.lock().unwrap().len() < 7 {
        supervisor.inspect(&slow_host).unwrap();
        supervisor.inspect(&fast_host).unwrap();
        assert!(Instant::now() < deadline, "the fast host was held");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(dispatcher.inner.operations.lock().unwrap().len(), 7);
    assert!(matches!(
        supervisor.inspect(&fast_host).unwrap(),
        SupervisorObservation::Instance(instance) if instance.phase() == SupervisorPhase::Running
    ));

    // Released, the slow host finishes too.
    dispatcher.open();
    while dispatcher.inner.operations.lock().unwrap().len() < 14 {
        supervisor.inspect(&slow_host).unwrap();
        supervisor.inspect(&fast_host).unwrap();
        assert!(Instant::now() < deadline, "the slow host never finished");
        thread::sleep(Duration::from_millis(10));
    }
    supervisor.stop(slow_host.host_name()).unwrap();
    supervisor.stop(fast_host.host_name()).unwrap();
}

/// Answers every request with a response for another request id.
struct MisdirectedDispatcher;

impl HostDataPlaneDispatcher for MisdirectedDispatcher {
    fn dispatch(
        &self,
        _registration: &HostRegistration,
        request: &DataPlaneRequest,
    ) -> DataPlaneResponse {
        let other = RequestId::new(request.id().get().wrapping_add(1).max(1)).unwrap();
        DataPlaneResponse::Failed {
            id: other,
            failure: DataPlaneFailure::Unavailable,
        }
    }
}

#[test]
fn a_response_the_worker_cannot_deliver_ends_its_host() {
    // D18S P2.6d-4: the worker cannot end the host itself; it records why,
    // and the next refresh ends the host with that error, as the
    // synchronous dispatch did.
    let package = TestPackage::new("misdirected", Some("DATA_PLANE"));
    let registration = package.registration("misdirected-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .with_data_plane_dispatcher(Arc::new(MisdirectedDispatcher));
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let error = loop {
        if let Err(error) = supervisor.inspect(&registration) {
            break error;
        }
        assert!(Instant::now() < deadline, "the host was never ended");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(error, ProcessSupervisorError::Control);
    // The host was ready before it sent a request: not a launch failure.
    assert!(!supervisor.launch_failed(registration.host_name()));
    assert!(matches!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Instance(instance)
            if matches!(instance.phase(), SupervisorPhase::Exited { .. })
    ));
}

/// A dispatcher with a bug a host can reach.
struct PanickingDispatcher;

impl HostDataPlaneDispatcher for PanickingDispatcher {
    fn dispatch(
        &self,
        _registration: &HostRegistration,
        _request: &DataPlaneRequest,
    ) -> DataPlaneResponse {
        panic!("a dispatcher bug");
    }
}

#[test]
fn a_panicking_dispatcher_ends_its_host_instead_of_wedging_it() {
    // P2.6d-4 review round 1, M1: the worker used to die silently, and the
    // host waited forever for an answer while still reporting Running.
    let package = TestPackage::new("panicking", Some("DATA_PLANE"));
    let registration = package.registration("panicking-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .with_data_plane_dispatcher(Arc::new(PanickingDispatcher));
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let error = loop {
        if let Err(error) = supervisor.inspect(&registration) {
            break error;
        }
        assert!(Instant::now() < deadline, "the host was left waiting");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(error, ProcessSupervisorError::Control);
}

#[test]
fn a_restart_waits_for_the_previous_dispatch_to_finish() {
    // P2.6d-4 review round 1, L3: one worker per host at a time.
    let package = TestPackage::new("restart-gated", Some("DATA_PLANE"));
    let registration = package.registration("restart-gated-host");
    let dispatcher = Arc::new(GatedDispatcher {
        gated_host: "restart-gated-host",
        released: Mutex::new(false),
        release: std::sync::Condvar::new(),
        inner: TestDataPlaneDispatcher::default(),
    });
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_millis(200),
    )
    .with_data_plane_dispatcher(dispatcher.clone());
    launch(&mut supervisor, &registration).unwrap();
    // Its first request is now held in the dispatcher.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !supervisor
        .data_plane_request_in_flight(registration.host_name())
        .unwrap()
    {
        assert!(Instant::now() < deadline, "no request arrived");
        thread::sleep(Duration::from_millis(10));
    }
    supervisor.stop(registration.host_name()).unwrap();
    await_exited(&mut supervisor, &registration);
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::DispatchBusy)
    );
    // Released, the old dispatch finishes, and the host starts again.
    dispatcher.open();
    loop {
        match launch(&mut supervisor, &registration) {
            Ok(()) => break,
            Err(ProcessSupervisorError::DispatchBusy) => {}
            Err(error) => panic!("{error}"),
        }
        assert!(Instant::now() < deadline, "the restart never happened");
        thread::sleep(Duration::from_millis(10));
    }
    supervisor.stop(registration.host_name()).unwrap();
}

fn await_exited(supervisor: &mut ProcessHostSupervisor, registration: &HostRegistration) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(SupervisorObservation::Instance(instance)) = supervisor.inspect(registration) {
            if matches!(instance.phase(), SupervisorPhase::Exited { .. }) {
                return;
            }
        }
        assert!(Instant::now() < deadline, "timed out waiting for the exit");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_host_over_its_request_budget_is_refused_not_dispatched() {
    // D18S S-K5: a per-host token bucket in front of the dispatcher. With a
    // burst of 5 and no refill, the first 5 of 20 back-to-back requests are
    // dispatched and the other 15 are answered Unavailable at once.
    let package = TestPackage::new("flood", Some("FLOOD"));
    let registration = package.registration("flood-host");
    let dispatcher = Arc::new(TestDataPlaneDispatcher::default());
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .with_data_plane_dispatcher(dispatcher.clone())
    .with_request_budget(RequestBudget {
        burst: 5,
        per_second: 0,
    });
    launch(&mut supervisor, &registration).unwrap();
    let result = package.path.join("FLOOD_RESULT");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !result.exists() {
        supervisor.inspect(&registration).unwrap();
        assert!(Instant::now() < deadline, "timed out waiting for the flood");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read_to_string(&result).unwrap(), "served=5 refused=15");
    assert_eq!(dispatcher.operations.lock().unwrap().len(), 5);
    assert_eq!(
        supervisor
            .rate_limited_requests(registration.host_name())
            .unwrap(),
        15
    );
    supervisor.stop(registration.host_name()).unwrap();
}

#[test]
fn a_host_that_never_becomes_ready_is_ended() {
    // Review round 9: a host that finished the bootstrap but never sent
    // Ready used to stay Starting forever. It now has the bootstrap timeout.
    let package = TestPackage::new("never-ready", Some("NEVER_READY"));
    let registration = package.registration("never-ready-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_millis(500),
        Duration::from_secs(2),
    );
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let error = loop {
        match supervisor.inspect(&registration) {
            Err(error) => break error,
            Ok(_) => {
                assert!(Instant::now() < deadline, "the host was never ended");
                thread::sleep(Duration::from_millis(20));
            }
        }
    };
    assert_eq!(error, ProcessSupervisorError::BootstrapTimeout);
    assert!(supervisor.launch_failed(registration.host_name()));
    // Killed. On Unix a killed process has a signal, not an exit code; on
    // Windows `Child::kill` is `TerminateProcess(handle, 1)`, so the code is
    // the 1 it was ended with. A host cannot exit 1 by itself here: it never
    // returns from waiting for a Ready it never sends.
    let killed = if cfg!(windows) { Some(1) } else { None };
    let exited = await_phase(
        &mut supervisor,
        &registration,
        SupervisorPhase::Exited { exit_code: killed },
    );
    assert_eq!(exited.process_id(), None);
}

#[cfg(target_os = "linux")]
#[test]
fn what_a_host_leaves_behind_dies_with_it() {
    // Review round 8, L1: a descendant holding the host's stdout used to
    // keep the reader from end-of-file, and with it the supervisor's thread,
    // until the descendant exited. The host's whole session is now killed.
    let package = TestPackage::new("orphan", Some("ORPHAN"));
    let registration = package.registration("orphan-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    );
    launch(&mut supervisor, &registration).unwrap();
    let pid_file = package.path.join("ORPHAN_PID");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !pid_file.exists() {
        supervisor.inspect(&registration).unwrap();
        assert!(
            Instant::now() < deadline,
            "the host never started its orphan"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let started = Instant::now();
    supervisor.stop(registration.host_name()).unwrap();
    let exited = await_phase(
        &mut supervisor,
        &registration,
        SupervisorPhase::Exited { exit_code: Some(0) },
    );
    assert_eq!(exited.process_id(), None);
    assert!(started.elapsed() < Duration::from_secs(10), "the stop hung");
    let pid = fs::read_to_string(&pid_file).unwrap();
    // A killed but unreaped orphan is a zombie; either way it is not running.
    let state = fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
        .ok()
        .and_then(|stat| {
            stat.rsplit(')')
                .next()
                .map(|rest| rest.trim().chars().next())
        })
        .flatten();
    assert!(
        matches!(state, None | Some('Z') | Some('X')),
        "the orphan {pid} is still running: {state:?}"
    );
}

#[test]
fn signed_skill_package_receives_authenticated_runtime_dispatch() {
    let package = TestPackage::skill("skill-runtime");
    let registration = package.registration("skill-host");
    let keyring = Arc::new(keyring());
    let identity = Arc::new(generate_identity_keypair());
    let mut supervisor = new_supervisor(
        Arc::clone(&keyring),
        Arc::clone(&identity),
        Duration::from_secs(3),
        Duration::from_secs(1),
    );

    launch(&mut supervisor, &registration).unwrap();
    let running = await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    assert_eq!(running.package_hash(), &package.digest);
    supervisor.stop(registration.host_name()).unwrap();
    let exited = await_phase(
        &mut supervisor,
        &registration,
        SupervisorPhase::Exited { exit_code: Some(0) },
    );
    assert_eq!(exited.process_id(), None);
}

#[test]
fn exact_hash_is_checked_before_spawn_and_active_hash_cannot_change() {
    let package = TestPackage::new("identity", None);
    let mut registration = package.registration("identity-host");
    let keyring = Arc::new(keyring());
    let identity = Arc::new(generate_identity_keypair());
    let mut supervisor = new_supervisor(
        Arc::clone(&keyring),
        Arc::clone(&identity),
        Duration::from_secs(3),
        Duration::from_millis(200),
    );

    let mut wrong_hash = package.digest;
    wrong_hash[0] ^= 0xff;
    registration = HostRegistration::new(
        registration.host_name().clone(),
        registration.package_path().clone(),
        wrong_hash,
        RestartPolicy::Always,
    );
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::PackageMismatch)
    );

    let registration = package.registration("identity-host");
    launch(&mut supervisor, &registration).unwrap();
    let different = HostRegistration::new(
        registration.host_name().clone(),
        registration.package_path().clone(),
        wrong_hash,
        RestartPolicy::Always,
    );
    assert_eq!(
        launch(&mut supervisor, &different),
        Err(ProcessSupervisorError::ActivePackageMismatch)
    );
    supervisor.stop(registration.host_name()).unwrap();
}

#[test]
fn bootstrap_timeout_and_oversized_record_are_cleaned_up() {
    for (label, marker, timeout, expected) in [
        (
            "timeout",
            "SILENT_BOOTSTRAP",
            Duration::from_millis(250),
            ProcessSupervisorError::BootstrapTimeout,
        ),
        (
            "oversized",
            "OVERSIZED_BOOTSTRAP",
            Duration::from_secs(3),
            ProcessSupervisorError::Framing,
        ),
    ] {
        let package = TestPackage::new(label, Some(marker));
        let registration = package.registration(&format!("{label}-host"));
        let keyring = Arc::new(keyring());
        let identity = Arc::new(generate_identity_keypair());
        let mut supervisor = new_supervisor(keyring, identity, timeout, Duration::from_millis(100));
        // `start` does not wait for the hello (issue 22138): the failure is
        // found by a later `inspect`, and the host is then Exited, with no
        // exit code, as a failed launch.
        launch(&mut supervisor, &registration).unwrap();
        assert_eq!(await_error(&mut supervisor, &registration), expected);
        assert!(supervisor.launch_failed(registration.host_name()));
        let exited = await_phase(
            &mut supervisor,
            &registration,
            SupervisorPhase::Exited { exit_code: None },
        );
        assert_eq!(exited.process_id(), None);
        assert_no_pumps_soon(&supervisor);
    }
}

/// Refresh until the supervisor reports why it ended the host.
fn await_error(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
) -> ProcessSupervisorError {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Err(error) = supervisor.inspect(registration) {
            return error;
        }
        assert!(Instant::now() < deadline, "the host was never ended");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn wrong_ready_and_exit_before_ready_fail_closed() {
    for (label, marker, expected) in [
        (
            "wrong-ready",
            "WRONG_READY",
            ProcessSupervisorError::Control,
        ),
        (
            "early-exit",
            "EXIT_BEFORE_READY",
            ProcessSupervisorError::Framing,
        ),
    ] {
        let package = TestPackage::new(label, Some(marker));
        let registration = package.registration(&format!("{label}-host"));
        let keyring = Arc::new(keyring());
        let identity = Arc::new(generate_identity_keypair());
        let mut supervisor = new_supervisor(
            keyring,
            identity,
            Duration::from_secs(3),
            Duration::from_millis(100),
        );
        launch(&mut supervisor, &registration).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Err(error) = supervisor.inspect(&registration) {
                assert_eq!(error, expected);
                assert!(supervisor.launch_failed(registration.host_name()));
                break;
            }
            assert!(Instant::now() < deadline, "failure was not observed");
            thread::sleep(Duration::from_millis(10));
        }
        let exited = supervisor.inspect(&registration).unwrap();
        assert!(matches!(
            exited,
            SupervisorObservation::Instance(ref instance)
                if matches!(instance.phase(), SupervisorPhase::Exited { .. })
        ));
    }
}

#[test]
fn graceful_timeout_hard_kills_and_drop_reaps() {
    let package = TestPackage::new("hard-kill", Some("IGNORE_TERMINATE"));
    let registration = package.registration("hard-kill-host");
    let keyring = Arc::new(keyring());
    let identity = Arc::new(generate_identity_keypair());
    let mut supervisor = new_supervisor(
        Arc::clone(&keyring),
        Arc::clone(&identity),
        Duration::from_secs(3),
        Duration::from_millis(100),
    );
    launch(&mut supervisor, &registration).unwrap();
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    let started = Instant::now();
    supervisor.stop(registration.host_name()).unwrap();
    await_exited(&mut supervisor, &registration);
    assert!(started.elapsed() >= Duration::from_millis(90));

    let second = TestPackage::new("drop", None);
    let second_registration = second.registration("drop-host");
    let mut dropped = new_supervisor(
        keyring,
        identity,
        Duration::from_secs(3),
        Duration::from_millis(100),
    );
    launch(&mut dropped, &second_registration).unwrap();
    await_phase(&mut dropped, &second_registration, SupervisorPhase::Running);
    drop(dropped);
}

#[test]
fn invalid_package_fails_before_process_creation() {
    let path = std::env::temp_dir().join(format!("chief-process-invalid-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    let registration = HostRegistration::new(
        HostName::new("invalid-host").unwrap(),
        PackagePath::new(path.to_str().unwrap()).unwrap(),
        [0; 32],
        RestartPolicy::Never,
    );
    let keyring = Arc::new(keyring());
    let identity = Arc::new(generate_identity_keypair());
    let mut supervisor = new_supervisor(
        keyring,
        identity,
        Duration::from_secs(1),
        Duration::from_secs(1),
    );
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::PackageVerification)
    );
}

#[test]
fn unavailable_launch_bindings_fail_before_process_creation() {
    let package = TestPackage::new("missing-bindings", None);
    let registration = package.registration("unbound-host");
    let mut supervisor = new_supervisor_with_bindings(
        Arc::new(keyring()),
        Arc::new(DenyHostLaunchBindings),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(1),
        Duration::from_secs(1),
    );
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::LaunchBindings)
    );
    assert_eq!(
        supervisor.inspect(&registration),
        Ok(SupervisorObservation::Absent)
    );
}

#[test]
fn a_host_bound_to_channels_is_not_launched_without_a_broker() {
    // D18S P2.6d-2c: with no broker to hold its keys, a channel-bound host
    // could only fail each channel request. It is refused before any
    // process exists.
    let package = TestPackage::new("unbrokered", None);
    let registration = package.registration("unbrokered-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(1),
        Duration::from_secs(1),
    )
    .refusing_unbrokered_channels();
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::ChannelsNeedBroker)
    );
    assert_eq!(
        supervisor.inspect(&registration),
        Ok(SupervisorObservation::Absent)
    );

    // The refusal is the setting's: the same host launches without it
    // (and its channel requests then reach the manual adapter API).
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(3),
        Duration::from_secs(1),
    );
    launch(&mut supervisor, &registration).unwrap();
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    supervisor.stop(registration.host_name()).unwrap();
}

#[cfg(unix)]
#[test]
fn the_production_spawn_isolates_the_agents_descriptors() {
    // D18S S-I2, S-I3, end to end through `spawn_verified`: a descriptor the
    // supervisor holds without FD_CLOEXEC never reaches the agent, and the
    // agent's fd 2 is /dev/null rather than the daemon's own stderr.
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let scratch = std::env::temp_dir().join(format!(
        "chief-process-supervisor-descriptors-{}-{}-{}",
        std::process::id(),
        unique_suffix(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&scratch).unwrap();
    let held = fs::File::create(scratch.join("held")).unwrap();
    // SAFETY: `dup` returns a new descriptor, never FD_CLOEXEC, or -1.
    let leak = unsafe { libc::dup(held.as_raw_fd()) };
    assert!(leak > 2);
    // SAFETY: `leak` was just returned by `dup` and nothing else owns it.
    let leak = unsafe { OwnedFd::from_raw_fd(leak) };
    let report = scratch.join("report");
    let marker = format!("{}\n{}", leak.as_raw_fd(), report.display());
    let package = TestPackage::with_marker(
        "descriptors",
        Some(("REPORT_DESCRIPTORS", marker.as_bytes())),
    );
    let registration = package.registration("fixture-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(3),
        Duration::from_secs(1),
    );
    launch(&mut supervisor, &registration).unwrap();
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    supervisor.stop(registration.host_name()).unwrap();

    let report = fs::read_to_string(&report).unwrap();
    assert!(report.contains("visible=true"), "{report}");
    assert!(report.contains("leaked=false"), "{report}");
    assert!(report.contains("stderr_null=true"), "{report}");
    drop(leak);
    let _ = fs::remove_dir_all(&scratch);
}

/// A clock that moves only when the test moves it, so "longer than the
/// maximum heartbeat age" needs no real waiting.
struct ManualClock(AtomicU64);

impl MonotonicClock for ManualClock {
    fn now_ns(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[test]
fn a_host_just_answered_after_a_long_request_is_not_stale() {
    // While a request is pending, liveness is "now". Once it is answered the
    // host has not sent anything yet, and its last frame is as old as the
    // request: the answer itself must count, or a tick landing here stops a
    // healthy host.
    let max_age_ns = Duration::from_secs(15).as_nanos() as u64;
    let package = TestPackage::new("answered", Some("ONE_REQUEST"));
    let registration = package.registration("answered-host");
    let dispatcher = Arc::new(GatedDispatcher {
        gated_host: "answered-host",
        released: Mutex::new(false),
        release: std::sync::Condvar::new(),
        inner: TestDataPlaneDispatcher::default(),
    });
    let clock = Arc::new(ManualClock(AtomicU64::new(1)));
    let mut supervisor = new_supervisor_with_clock(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
        clock.clone(),
    )
    .with_data_plane_dispatcher(dispatcher.clone());
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !supervisor
        .data_plane_request_in_flight(registration.host_name())
        .unwrap()
    {
        assert!(Instant::now() < deadline, "no request arrived");
        thread::sleep(Duration::from_millis(10));
    }
    // The request is held for twice the bound, then answered.
    clock.0.fetch_add(2 * max_age_ns, Ordering::SeqCst);
    dispatcher.open();
    while supervisor
        .data_plane_request_in_flight(registration.host_name())
        .unwrap()
    {
        assert!(Instant::now() < deadline, "the request was never answered");
        thread::sleep(Duration::from_millis(10));
    }
    let SupervisorObservation::Instance(instance) = supervisor.inspect(&registration).unwrap()
    else {
        panic!("the host is gone");
    };
    assert_eq!(instance.phase(), SupervisorPhase::Running);
    let age = clock.now_ns() - instance.last_heartbeat_ns().unwrap();
    assert!(
        age <= max_age_ns,
        "a host just answered would be stopped as stale (age {age} ns)"
    );
    supervisor.stop(registration.host_name()).unwrap();
}

/// A clock that panics, but only on a host's pump thread. The pump reads it
/// to charge each frame to the frame budget (and to stamp an answer it sends
/// itself), so this injects a pump panic through a collaborator the
/// supervisor already takes.
#[derive(Default)]
struct PumpPanickingClock(TestClock);

impl MonotonicClock for PumpPanickingClock {
    fn now_ns(&self) -> u64 {
        assert_ne!(
            thread::current().name(),
            Some("host-pump"),
            "injected pump panic"
        );
        self.0.now_ns()
    }
}

#[test]
fn a_panicking_pump_ends_its_host_instead_of_reporting_it_alive() {
    // A dead pump serves nothing, but the host's request stays unread and
    // nothing else would ever say so: the panic must be recorded and end
    // the host, as a fault does.
    let package = TestPackage::new("pump-panic", Some("ONE_REQUEST"));
    let registration = package.registration("pump-panic-host");
    let mut supervisor = new_supervisor_with_clock(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
        Arc::new(PumpPanickingClock::default()),
    )
    .with_request_budget(RequestBudget {
        burst: 0,
        per_second: 0,
    });
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let error = loop {
        if let Err(error) = supervisor.inspect(&registration) {
            break error;
        }
        assert!(
            Instant::now() < deadline,
            "a host with a dead pump was reported alive"
        );
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(error, ProcessSupervisorError::Control);
    assert!(matches!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Instance(instance)
            if matches!(instance.phase(), SupervisorPhase::Exited { .. })
    ));
    assert_no_pumps_soon(&supervisor);
}

/// Wait until `supervisor` has no pump thread running.
fn assert_no_pumps_soon(supervisor: &ProcessHostSupervisor) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while supervisor.running_host_pumps() != 0 {
        assert!(Instant::now() < deadline, "a host pump thread leaked");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn each_host_has_one_pump_that_ends_with_it_across_restarts() {
    // D18R host-request pump: a thread per owned instance, joined when the
    // instance ends, never one per restart left behind.
    let package = TestPackage::new("pump-restarts", None);
    let registration = package.registration("pump-restarts-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    );
    assert_eq!(supervisor.running_host_pumps(), 0);
    for _ in 0..5 {
        launch(&mut supervisor, &registration).unwrap();
        assert_eq!(supervisor.running_host_pumps(), 1);
        await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
        supervisor.stop(registration.host_name()).unwrap();
        await_phase(
            &mut supervisor,
            &registration,
            SupervisorPhase::Exited { exit_code: Some(0) },
        );
        assert_no_pumps_soon(&supervisor);
    }
}

#[test]
fn a_hard_killed_host_leaves_no_pump() {
    let package = TestPackage::new("pump-hard-kill", Some("IGNORE_TERMINATE"));
    let registration = package.registration("pump-hard-kill-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(3),
        Duration::from_millis(100),
    );
    launch(&mut supervisor, &registration).unwrap();
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    assert_eq!(supervisor.running_host_pumps(), 1);
    supervisor.stop(registration.host_name()).unwrap();
    await_exited(&mut supervisor, &registration);
    assert_no_pumps_soon(&supervisor);
}

#[test]
fn a_host_that_faults_or_exits_early_leaves_no_pump() {
    for (label, marker) in [
        ("pump-wrong-ready", "WRONG_READY"),
        ("pump-early-exit", "EXIT_BEFORE_READY"),
    ] {
        let package = TestPackage::new(label, Some(marker));
        let registration = package.registration(&format!("{label}-host"));
        let mut supervisor = new_supervisor(
            Arc::new(keyring()),
            Arc::new(generate_identity_keypair()),
            Duration::from_secs(3),
            Duration::from_millis(100),
        );
        launch(&mut supervisor, &registration).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while supervisor.inspect(&registration).is_ok() {
            assert!(Instant::now() < deadline, "failure was not observed");
            thread::sleep(Duration::from_millis(10));
        }
        assert_no_pumps_soon(&supervisor);
    }
}

#[test]
fn a_host_that_served_requests_then_stopped_leaves_no_pump() {
    // A pump that has served requests ends with its host all the same.
    let package = TestPackage::new("pump-self-exit", Some("DATA_PLANE"));
    let registration = package.registration("pump-self-exit-host");
    let dispatcher = Arc::new(TestDataPlaneDispatcher::default());
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .with_data_plane_dispatcher(dispatcher.clone());
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while dispatcher.operations.lock().unwrap().len() < 7 {
        assert!(Instant::now() < deadline, "requests were not served");
        thread::sleep(Duration::from_millis(10));
    }
    supervisor.stop(registration.host_name()).unwrap();
    await_phase(
        &mut supervisor,
        &registration,
        SupervisorPhase::Exited { exit_code: Some(0) },
    );
    assert_no_pumps_soon(&supervisor);
}

/// D18V V-D2a (#22147): a good signature is not permission to claim any tier.
#[test]
fn a_manifest_tier_above_the_signing_keys_ceiling_is_refused_before_launch() {
    let package = TestPackage::developer("over-ceiling", &manifest_json(3));
    assert_refused_before_launch(&package, ProcessSupervisorError::PackageTierExceeded);
}

#[test]
fn a_signed_manifest_that_does_not_parse_is_refused_before_launch() {
    let package = TestPackage::developer("bad-manifest", b"{\"runtime\":\"typescript\"}");
    assert_refused_before_launch(&package, ProcessSupervisorError::PackageManifest);
}

/// The positive control for the two refusals: a developer package exactly at
/// its ceiling still spawns.
#[test]
fn a_manifest_tier_at_the_signing_keys_ceiling_still_spawns() {
    let package = TestPackage::developer("at-ceiling", &manifest_json(1));
    let registration = package.registration("ceiling-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(3),
        Duration::from_secs(1),
    );
    launch(&mut supervisor, &registration).unwrap();
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    supervisor.stop(registration.host_name()).unwrap();
}

/// Issue 22138: the daemon calls the supervisor under one lock that every API
/// request and tick also needs. Starting a host that never says hello must not
/// keep that lock: here the lock is taken for a query while such a host is
/// still within its bootstrap timeout.
#[test]
fn a_silent_host_does_not_hold_the_supervisors_lock() {
    let bootstrap_timeout = Duration::from_secs(60);
    let package = TestPackage::new("silent-lock", Some("SILENT_BOOTSTRAP"));
    let registration = package.registration("silent-lock-host");
    let supervisor = Arc::new(Mutex::new(new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        bootstrap_timeout,
        Duration::from_secs(1),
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
    // Far under the bootstrap timeout, and under the ten seconds the silent
    // child lives, with room for a loaded CI machine to verify and spawn.
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "the lock was held"
    );
    assert!(matches!(
        observed,
        SupervisorObservation::Instance(instance)
            if instance.phase() == SupervisorPhase::Starting
    ));
    starter.join().unwrap();
    // Stopping it needs no handshake either: it is killed at once.
    let mut supervisor = supervisor.lock().unwrap();
    supervisor.stop(registration.host_name()).unwrap();
    assert!(matches!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Instance(instance)
            if instance.phase() == (SupervisorPhase::Exited { exit_code: None })
    ));
}

/// A stop the operator asked for is not a failed launch, even when it lands
/// before the handshake, where the host is killed at once.
#[test]
fn a_stop_before_the_handshake_is_not_a_launch_failure() {
    let package = TestPackage::new("stop-early", Some("SILENT_BOOTSTRAP"));
    let registration = package.registration("stop-early-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(60),
        Duration::from_secs(1),
    );
    launch(&mut supervisor, &registration).unwrap();
    let SupervisorObservation::Instance(instance) = supervisor.inspect(&registration).unwrap()
    else {
        panic!("the host is gone");
    };
    let pid = instance.process_id().unwrap();

    supervisor.stop(registration.host_name()).unwrap();
    assert!(!supervisor.launch_failed(registration.host_name()));
    assert!(matches!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Instance(instance)
            if matches!(instance.phase(), SupervisorPhase::Exited { .. })
    ));
    assert!(!supervisor.launch_failed(registration.host_name()));
    assert_reaped(pid);
    assert_no_pumps_soon(&supervisor);
}

#[test]
fn stop_returns_at_once_and_a_later_inspect_kills_a_host_that_ignores_it() {
    let graceful = Duration::from_secs(2);
    let package = TestPackage::new("stop-later", Some("IGNORE_TERMINATE"));
    let registration = package.registration("stop-later-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(3),
        graceful,
    );
    launch(&mut supervisor, &registration).unwrap();
    let running = await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    let pid = running.process_id().unwrap();

    let asked = Instant::now();
    supervisor.stop(registration.host_name()).unwrap();
    supervisor.stop(registration.host_name()).unwrap();
    assert!(asked.elapsed() < graceful / 2, "stop waited for the host");
    assert!(matches!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Instance(instance)
            if instance.phase() == SupervisorPhase::Stopping
    ));
    // Asked to stop is not gone: a corrupt-record repair must wait (D18R R2d).
    assert!(supervisor.is_active(registration.host_name()).unwrap());
    // A stopping host is not a started one.
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::StillStopping)
    );

    let exited = await_phase(
        &mut supervisor,
        &registration,
        SupervisorPhase::Exited {
            exit_code: if cfg!(windows) { Some(1) } else { None },
        },
    );
    assert!(asked.elapsed() >= graceful, "killed before its time");
    assert_eq!(exited.process_id(), None);
    assert!(!supervisor.is_active(registration.host_name()).unwrap());
    assert_reaped(pid);
    assert_no_pumps_soon(&supervisor);
}

/// The process is gone, not merely dead: a zombie would still be signalable.
#[cfg(unix)]
fn assert_reaped(pid: u32) {
    // SAFETY: signal 0 only checks that the process exists.
    let found = unsafe { libc::kill(pid as libc::pid_t, 0) };
    assert_eq!(found, -1, "process {pid} was left behind");
}

#[cfg(not(unix))]
fn assert_reaped(_pid: u32) {}

#[test]
fn dropping_the_supervisor_ends_starting_and_stopping_hosts() {
    // The daemon's shutdown drops the supervisor. A host still bootstrapping,
    // or asked to stop and not yet reaped, must not survive it.
    let silent = TestPackage::new("drop-silent", Some("SILENT_BOOTSTRAP"));
    let silent_host = silent.registration("drop-silent-host");
    let stubborn = TestPackage::new("drop-stubborn", Some("IGNORE_TERMINATE"));
    let stubborn_host = stubborn.registration("drop-stubborn-host");
    let mut supervisor = new_supervisor(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(60),
        Duration::from_secs(60),
    );
    launch(&mut supervisor, &silent_host).unwrap();
    launch(&mut supervisor, &stubborn_host).unwrap();
    let stubborn_pid = await_phase(&mut supervisor, &stubborn_host, SupervisorPhase::Running)
        .process_id()
        .unwrap();
    let SupervisorObservation::Instance(instance) = supervisor.inspect(&silent_host).unwrap()
    else {
        panic!("the silent host is gone");
    };
    let silent_pid = instance.process_id().unwrap();
    supervisor.stop(stubborn_host.host_name()).unwrap();

    let began = Instant::now();
    drop(supervisor);
    assert!(began.elapsed() < Duration::from_secs(5), "shutdown waited");
    assert_reaped(silent_pid);
    assert_reaped(stubborn_pid);
}

/// Hold one request in flight on a fake clock, move the clock by `elapsed`,
/// and return the clock's reading with the liveness the host is reported with.
/// The clock reads 1 when the request arrives.
fn liveness_of_a_held_request(
    label: &str,
    max_in_flight: Duration,
    elapsed: Duration,
) -> (u64, u64) {
    let package = TestPackage::new(label, Some("ONE_REQUEST"));
    let registration = package.registration("held-host");
    let dispatcher = Arc::new(GatedDispatcher {
        gated_host: "held-host",
        released: Mutex::new(false),
        release: std::sync::Condvar::new(),
        inner: TestDataPlaneDispatcher::default(),
    });
    let clock = Arc::new(ManualClock(AtomicU64::new(1)));
    let mut supervisor = new_supervisor_with_clock(
        Arc::new(keyring()),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
        clock.clone(),
    )
    .with_data_plane_dispatcher(dispatcher.clone())
    .with_max_in_flight(max_in_flight);
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !supervisor
        .data_plane_request_in_flight(registration.host_name())
        .unwrap()
    {
        assert!(Instant::now() < deadline, "no request arrived");
        thread::sleep(Duration::from_millis(10));
    }
    clock
        .0
        .fetch_add(elapsed.as_nanos() as u64, Ordering::SeqCst);
    let SupervisorObservation::Instance(instance) = supervisor.inspect(&registration).unwrap()
    else {
        panic!("the host is gone");
    };
    assert_eq!(instance.phase(), SupervisorPhase::Running);
    let reading = (clock.now_ns(), instance.last_heartbeat_ns().unwrap());
    dispatcher.open();
    supervisor.stop(registration.host_name()).unwrap();
    reading
}

#[test]
fn a_request_pending_past_the_bound_stops_counting_as_liveness() {
    // Issue 22506: a dispatch that never returns kept its host "Running" for
    // good. Past the bound, liveness stays where the bound ran out, so it
    // ages like any silent host's and the reconciler sees it go stale.
    let bound = Duration::from_secs(60);
    let max_age_ns = Duration::from_secs(15).as_nanos() as u64;
    let (now, heartbeat) = liveness_of_a_held_request("wedged", bound, Duration::from_secs(3600));
    assert_eq!(heartbeat, 1 + bound.as_nanos() as u64);
    assert!(now - heartbeat > max_age_ns, "a wedged host is not stale");
}

#[test]
fn a_request_within_the_bound_keeps_counting_as_liveness() {
    // Exactly at the bound is still within it.
    let bound = Duration::from_secs(60);
    let (now, heartbeat) = liveness_of_a_held_request("slow", bound, bound);
    assert_eq!(heartbeat, now);
}

/// A pacer that sleeps for no time: it moves the fake clock by what it was
/// asked to wait.
struct ClockPacer {
    clock: Arc<ManualClock>,
    pauses: AtomicU64,
}

impl Pacer for ClockPacer {
    fn pause(&self, duration: Duration) {
        self.pauses.fetch_add(1, Ordering::SeqCst);
        self.clock
            .0
            .fetch_add(duration.as_nanos() as u64, Ordering::SeqCst);
    }
}

fn paced_supervisor(budget: FrameBudget) -> (ProcessHostSupervisor, Arc<ClockPacer>) {
    let clock = Arc::new(ManualClock(AtomicU64::new(1)));
    let pacer = Arc::new(ClockPacer {
        clock: clock.clone(),
        pauses: AtomicU64::new(0),
    });
    let supervisor = new_supervisor_full(
        Arc::new(keyring()),
        Arc::new(TestLaunchBindings),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(2),
        Duration::from_secs(2),
        clock,
        pacer.clone(),
    )
    .with_frame_budget(budget);
    (supervisor, pacer)
}

#[test]
fn a_host_sending_heartbeats_over_its_frame_budget_is_paced() {
    // Issue 22506: heartbeats were never charged, so a host could have them
    // decrypted as fast as it could write them. Ready, one heartbeat and then
    // forty more are 42 frames; four come out of the full bucket and each of
    // the other 38 waits for its token.
    let package = TestPackage::new("beats", Some("HEARTBEAT_FLOOD"));
    let registration = package.registration("beats-host");
    let (mut supervisor, pacer) = paced_supervisor(FrameBudget {
        burst: 4,
        per_second: 1000,
    });
    launch(&mut supervisor, &registration).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while supervisor.paced_frames(registration.host_name()).unwrap() < 38 {
        supervisor.inspect(&registration).unwrap();
        assert!(Instant::now() < deadline, "the flood was never paced");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        supervisor.paced_frames(registration.host_name()).unwrap(),
        38
    );
    assert!(pacer.pauses.load(Ordering::SeqCst) >= 38);
    // Paced, not punished: the host is still there.
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    supervisor.stop(registration.host_name()).unwrap();
}

#[test]
fn a_host_within_its_frame_budget_is_never_paced() {
    let package = TestPackage::new("polite", Some("FLOOD"));
    let registration = package.registration("polite-host");
    let (supervisor, pacer) = paced_supervisor(FrameBudget::DEFAULT);
    let mut supervisor =
        supervisor.with_data_plane_dispatcher(Arc::new(TestDataPlaneDispatcher::default()));
    launch(&mut supervisor, &registration).unwrap();
    let result = package.path.join("FLOOD_RESULT");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !result.exists() {
        supervisor.inspect(&registration).unwrap();
        assert!(Instant::now() < deadline, "timed out waiting for the host");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        supervisor.paced_frames(registration.host_name()).unwrap(),
        0
    );
    assert_eq!(pacer.pauses.load(Ordering::SeqCst), 0);
    supervisor.stop(registration.host_name()).unwrap();
}

#[test]
fn stopping_a_paced_host_ends_it_and_its_pump() {
    // One token and no refill: Ready is read, the heartbeat waits for good.
    let package = TestPackage::new("held-back", None);
    let registration = package.registration("held-back-host");
    let (mut supervisor, _pacer) = paced_supervisor(FrameBudget {
        burst: 1,
        per_second: 0,
    });
    launch(&mut supervisor, &registration).unwrap();
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
    let deadline = Instant::now() + Duration::from_secs(5);
    while supervisor.paced_frames(registration.host_name()).unwrap() == 0 {
        assert!(Instant::now() < deadline, "the pump never waited");
        thread::sleep(Duration::from_millis(10));
    }
    supervisor.stop(registration.host_name()).unwrap();
    await_exited(&mut supervisor, &registration);
    assert_no_pumps_soon(&supervisor);
}

// ---- package verification, off the lock (issue 22681) ----------------------

/// A verification held open. Each admission is announced, then waits for one
/// `release`. It gives up on its own, so that a supervisor that verifies under
/// its lock fails the assertions instead of hanging the test.
struct HeldVerification {
    entered: Mutex<mpsc::Sender<String>>,
    released: Mutex<mpsc::Receiver<()>>,
    admitted: AtomicU64,
    allow: bool,
}

struct Held {
    gate: Arc<HeldVerification>,
    entered: mpsc::Receiver<String>,
    release: mpsc::Sender<()>,
}

impl Held {
    fn new(allow: bool) -> Self {
        let (entered_tx, entered) = mpsc::channel();
        let (release, released) = mpsc::channel();
        Self {
            gate: Arc::new(HeldVerification {
                entered: Mutex::new(entered_tx),
                released: Mutex::new(released),
                admitted: AtomicU64::new(0),
                allow,
            }),
            entered,
            release,
        }
    }

    /// Wait for the next admission and return the host it was for.
    fn await_entry(&self) -> String {
        self.entered
            .recv_timeout(Duration::from_secs(30))
            .expect("nothing was verified")
    }

    fn admitted(&self) -> u64 {
        self.gate.admitted.load(Ordering::SeqCst)
    }
}

impl LaunchGate for HeldVerification {
    fn admit_verification(&self, registration: &HostRegistration) -> bool {
        self.admitted.fetch_add(1, Ordering::SeqCst);
        let name = registration.host_name().as_str().to_owned();
        let _ = self.entered.lock().unwrap().send(name);
        let _ = self
            .released
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(20));
        self.allow
    }
}

/// A supervisor whose verifications wait on `held`, and a probe counting what
/// a commit reaches for: bindings and a session, which is one per spawn.
fn held_supervisor(held: &Held) -> (ProcessHostSupervisor, Arc<LaunchProbe>) {
    let probe = Arc::new(LaunchProbe::default());
    let config = ProcessSupervisorConfig::new(
        HostProgram::new(
            env!("CARGO_BIN_EXE_process-supervisor-test-child"),
            std::iter::empty::<&str>(),
        )
        .unwrap(),
        Duration::from_secs(5),
        Duration::from_secs(1),
    )
    .unwrap();
    let supervisor = ProcessHostSupervisor::new(
        config,
        Arc::new(keyring()),
        probe.clone(),
        Arc::new(generate_identity_keypair()),
        Arc::new(SystemMonotonicClock::new()),
        Arc::new(ThreadPacer),
        Box::new(CountingSessions(probe.sessions.clone(), TestSessions(0))),
    )
    .with_launch_gate(held.gate.clone());
    (supervisor, probe)
}

fn committed(probe: &LaunchProbe) -> (u64, u64) {
    (
        probe.bindings.load(Ordering::SeqCst),
        probe.sessions.load(Ordering::SeqCst),
    )
}

#[test]
fn a_query_is_answered_while_a_package_is_being_verified() {
    let package = TestPackage::new("held", None);
    let registration = package.registration("held-host");
    let held = Held::new(true);
    let (supervisor, probe) = held_supervisor(&held);
    // The daemon's control-plane lock, around the supervisor.
    let supervisor = Arc::new(Mutex::new(supervisor));
    let began = Instant::now();
    let starter = {
        let supervisor = Arc::clone(&supervisor);
        let registration = registration.clone();
        thread::spawn(move || supervisor.lock().unwrap().start(&registration))
    };
    held.await_entry();
    {
        let mut supervisor = supervisor.lock().unwrap();
        let observed = supervisor.inspect(&registration).unwrap();
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "the lock was held while the package was verified"
        );
        let SupervisorObservation::Instance(instance) = observed else {
            panic!("a host being prepared is not absent");
        };
        assert_eq!(instance.phase(), SupervisorPhase::Starting);
        assert_eq!(instance.process_id(), None);
        assert_eq!(instance.package_hash(), &package.digest);
        assert!(supervisor.is_active(registration.host_name()).unwrap());
    }
    starter.join().unwrap().unwrap();
    assert_eq!(committed(&probe), (0, 0));

    held.release.send(()).unwrap();
    let mut supervisor = supervisor.lock().unwrap();
    // A query never commits, however long the verdict has been waiting.
    thread::sleep(Duration::from_millis(300));
    supervisor.inspect(&registration).unwrap();
    assert_eq!(committed(&probe), (0, 0));
    launch(&mut supervisor, &registration).unwrap();
    assert_eq!(committed(&probe), (1, 1));
    await_phase(&mut supervisor, &registration, SupervisorPhase::Running);
}

#[test]
fn a_double_start_verifies_once_and_spawns_once() {
    let package = TestPackage::new("twice", None);
    let registration = package.registration("twice-host");
    let held = Held::new(true);
    let (mut supervisor, probe) = held_supervisor(&held);
    supervisor.start(&registration).unwrap();
    held.await_entry();
    supervisor.start(&registration).unwrap();
    supervisor.start(&registration).unwrap();
    assert_eq!(held.admitted(), 1);
    held.release.send(()).unwrap();
    launch(&mut supervisor, &registration).unwrap();
    supervisor.start(&registration).unwrap();
    assert_eq!((held.admitted(), committed(&probe)), (1, (1, 1)));
}

#[test]
fn a_stop_during_verification_launches_nothing() {
    let package = TestPackage::new("revoked", None);
    let registration = package.registration("revoked-host");
    let held = Held::new(true);
    let (mut supervisor, probe) = held_supervisor(&held);
    supervisor.start(&registration).unwrap();
    held.await_entry();
    supervisor.stop(registration.host_name()).unwrap();
    assert!(!supervisor.is_preparing(registration.host_name()));
    assert!(!supervisor.is_active(registration.host_name()).unwrap());
    held.release.send(()).unwrap();
    thread::sleep(Duration::from_millis(300));
    assert_eq!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Absent
    );
    assert_eq!(committed(&probe), (0, 0));

    // Asked again, it is verified afresh: the withdrawn verdict is not used.
    supervisor.start(&registration).unwrap();
    held.await_entry();
    assert_eq!((held.admitted(), committed(&probe)), (2, (0, 0)));
    held.release.send(()).unwrap();
    launch(&mut supervisor, &registration).unwrap();
    assert_eq!(committed(&probe), (1, 1));
}

#[test]
fn stopping_and_starting_again_never_runs_two_verifications_at_once() {
    let package = TestPackage::new("flapping", None);
    let registration = package.registration("flapping-host");
    let held = Held::new(true);
    let (mut supervisor, probe) = held_supervisor(&held);
    supervisor.start(&registration).unwrap();
    held.await_entry();
    for _ in 0..3 {
        supervisor.stop(registration.host_name()).unwrap();
        supervisor.start(&registration).unwrap();
    }
    assert_eq!(held.admitted(), 1);
    assert!(supervisor.is_preparing(registration.host_name()));
    held.release.send(()).unwrap();
    // The first thread's verdict is stale: a second verification follows.
    let deadline = Instant::now() + Duration::from_secs(30);
    while held.admitted() < 2 {
        assert!(Instant::now() < deadline, "never verified again");
        supervisor.start(&registration).unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(committed(&probe), (0, 0));
    held.release.send(()).unwrap();
    launch(&mut supervisor, &registration).unwrap();
    assert_eq!(committed(&probe), (1, 1));
}

#[test]
fn a_registration_changed_during_verification_is_verified_again() {
    let package = TestPackage::new("changed", None);
    let registration = package.registration("changed-host");
    let held = Held::new(true);
    let (mut supervisor, probe) = held_supervisor(&held);
    supervisor.start(&registration).unwrap();
    held.await_entry();

    // Another package hash under the same name is refused, as it is for a
    // running host.
    let mut other_hash = package.digest;
    other_hash[0] ^= 0xff;
    let with = |hash, policy| {
        HostRegistration::new(
            registration.host_name().clone(),
            registration.package_path().clone(),
            hash,
            policy,
        )
    };
    assert_eq!(
        supervisor.start(&with(other_hash, RestartPolicy::Always)),
        Err(ProcessSupervisorError::ActivePackageMismatch)
    );

    // The same hash, registered differently: the verdict under way is for the
    // old registration, so it is dropped and the new one verified.
    let changed = with(package.digest, RestartPolicy::Never);
    supervisor.start(&changed).unwrap();
    held.release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while held.admitted() < 2 {
        assert!(Instant::now() < deadline, "never verified again");
        supervisor.start(&changed).unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(committed(&probe), (0, 0));
    held.release.send(()).unwrap();
    launch(&mut supervisor, &changed).unwrap();
    assert_eq!(committed(&probe), (1, 1));
}

#[test]
fn a_refused_or_panicking_verification_is_a_start_failure() {
    struct Panics;
    impl LaunchGate for Panics {
        fn admit_verification(&self, _registration: &HostRegistration) -> bool {
            panic!("verification panicked");
        }
    }
    let package = TestPackage::new("refused", None);
    let registration = package.registration("refused-host");
    // With its release sender gone, the refusing gate does not wait.
    let Held { gate: refuses, .. } = Held::new(false);
    for gate in [Arc::new(Panics) as Arc<dyn LaunchGate>, refuses] {
        let (supervisor, probe) = held_supervisor(&Held::new(true));
        let mut supervisor = supervisor.with_launch_gate(gate);
        assert_eq!(
            launch(&mut supervisor, &registration),
            Err(ProcessSupervisorError::PackageVerification)
        );
        assert!(!supervisor.is_preparing(registration.host_name()));
        assert_eq!(committed(&probe), (0, 0));
    }
}

/// Bindings are read when the launch is committed, not when it is asked for:
/// wiring withdrawn while the package is being hashed is not launched.
#[test]
fn bindings_withdrawn_during_verification_launch_nothing() {
    #[derive(Default)]
    struct Withdrawable(AtomicBool);
    impl HostLaunchBindingProvider for Withdrawable {
        fn launch_bindings(
            &self,
            registration: &HostRegistration,
            runtime: AgentPackageRuntime,
        ) -> Result<LaunchBindings, LaunchBindingProviderError> {
            if self.0.load(Ordering::SeqCst) {
                return Err(LaunchBindingProviderError);
            }
            TestLaunchBindings.launch_bindings(registration, runtime)
        }
    }
    let package = TestPackage::new("withdrawn", None);
    let registration = package.registration("withdrawn-host");
    let held = Held::new(true);
    let bindings = Arc::new(Withdrawable::default());
    let mut supervisor = new_supervisor_with_bindings(
        Arc::new(keyring()),
        bindings.clone(),
        Arc::new(generate_identity_keypair()),
        Duration::from_secs(5),
        Duration::from_secs(1),
    )
    .with_launch_gate(held.gate.clone());
    supervisor.start(&registration).unwrap();
    held.await_entry();
    bindings.0.store(true, Ordering::SeqCst);
    held.release.send(()).unwrap();
    assert_eq!(
        launch(&mut supervisor, &registration),
        Err(ProcessSupervisorError::LaunchBindings)
    );
    assert_eq!(
        supervisor.inspect(&registration).unwrap(),
        SupervisorObservation::Absent
    );
}

/// Keep asking for `registration` until `done` says so.
fn start_until(
    supervisor: &mut ProcessHostSupervisor,
    registration: &HostRegistration,
    done: impl Fn(&ProcessHostSupervisor) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(supervisor) {
        assert!(Instant::now() < deadline, "never got there");
        supervisor.start(registration).unwrap();
        thread::sleep(Duration::from_millis(2));
    }
}

/// Only so many packages are read at once. The rest wait, still preparing,
/// and take a free slot oldest first, whoever asks.
#[test]
fn verifications_are_limited_and_served_in_the_order_asked() {
    let package = TestPackage::new("queued", None);
    let [first, second, third] =
        ["first-host", "second-host", "third-host"].map(|host| package.registration(host));
    let held = Held::new(true);
    let (supervisor, _probe) = held_supervisor(&held);
    let mut supervisor = supervisor.with_max_concurrent_verifications(NonZeroUsize::MIN);
    for registration in [&first, &second, &third] {
        supervisor.start(registration).unwrap();
        assert!(supervisor.is_preparing(registration.host_name()));
    }
    assert_eq!(held.await_entry(), "first-host");
    for _ in 0..3 {
        supervisor.start(&third).unwrap();
        supervisor.start(&second).unwrap();
    }
    assert_eq!(supervisor.running_verifications(), 1);
    assert_eq!((held.admitted(), supervisor.pending_launches()), (1, 3));

    // The slot is free. The third host asks, and the second gets it.
    held.release.send(()).unwrap();
    start_until(&mut supervisor, &third, |_| held.admitted() == 2);
    assert_eq!(held.await_entry(), "second-host");
    assert_eq!(supervisor.running_verifications(), 1);
    held.release.send(()).unwrap();
    start_until(&mut supervisor, &third, |_| held.admitted() == 3);
    assert_eq!(held.await_entry(), "third-host");
    held.release.send(()).unwrap();
    for registration in [&first, &second, &third] {
        launch(&mut supervisor, registration).unwrap();
    }
    assert_eq!((held.admitted(), supervisor.pending_launches()), (3, 0));
}

/// A stopped host leaves no entry behind: at once if it was still waiting,
/// and as soon as its thread has finished otherwise.
#[test]
fn a_withdrawn_launch_is_removed() {
    let package = TestPackage::new("pruned", None);
    let running = package.registration("running-host");
    let waiting = package.registration("waiting-host");
    let held = Held::new(true);
    let (supervisor, probe) = held_supervisor(&held);
    let mut supervisor = supervisor.with_max_concurrent_verifications(NonZeroUsize::MIN);
    supervisor.start(&running).unwrap();
    held.await_entry();
    supervisor.start(&waiting).unwrap();
    supervisor.stop(waiting.host_name()).unwrap();
    assert_eq!(supervisor.pending_launches(), 1);
    supervisor.stop(running.host_name()).unwrap();
    // Still reading, so still remembered.
    assert_eq!(supervisor.pending_launches(), 1);
    held.release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while supervisor.pending_launches() != 0 {
        assert!(Instant::now() < deadline, "the entry was never removed");
        // As the reconcile tick does for any registered host.
        supervisor.inspect(&waiting).unwrap();
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!((held.admitted(), committed(&probe)), (1, (0, 0)));
}
