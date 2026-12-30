//! Concrete composition root for the D18 Chief daemon.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod agent_tools;
mod reconcile_log;
mod tool_execution;

pub use reconcile_log::LineReconcileObserver;

use crate::tool_execution::{deadline_at, run_until_deadline, BoundedToolWorkers, ToolWorkers};
use actor::{ActorError, ActorSystem};
#[cfg(windows)]
use chief_of_staff_broker_launcher::StorageGrantLedger;
use chief_of_staff_broker_launcher::{
    BrokerKeyFiles, BrokerProgram, KeyFileDeclaration, RelayConfig,
};
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
use chief_of_staff_broker_launcher::{VerifiedExecutable, VerifyError};
use chief_of_staff_broker_protocol::KeyKind;
use chief_of_staff_channel_crypto::ChannelId;
use chief_of_staff_channel_endpoints::{
    AgentId as ChannelAgentId, MessageId, MessageMetadata, MessageMetadataError,
    MessageMetadataSource,
};
use chief_of_staff_daemon_api::{BindAddress, DaemonApi, DaemonApiError};
use chief_of_staff_daemon_authority_provisioning::{
    provision_authorities, AuthorityProvisioningError,
};
use chief_of_staff_daemon_config::{
    parse_config, AxisPairingConfig, ChannelKeyAccess, ChiefConfig, ConfigError, HostBrokerConfig,
    OnvifPairingConfig, ReolinkPairingConfig, SmartHomeListenerConfig, SmartHomeToolGrantConfig,
    SmartHomeToolGrantStatus, SynologyPairingConfig, ZoneMinderPairingConfig,
};
use chief_of_staff_daemon_credential::{load_or_create_credential, CredentialFileError};
use chief_of_staff_daemon_keyring::{load_package_keyring, KeyringLoadError};
use chief_of_staff_daemon_policy::{
    production_wiring_authorizer, LocalAuthError, LocalBearerAuthorizer, ProductionPolicyError,
};
use chief_of_staff_daemon_runtime::{ChiefDaemonRuntime, DaemonRuntimeError, ReconcileSchedule};
#[cfg(unix)]
use chief_of_staff_daemon_secret_file::open_public_material;
use chief_of_staff_daemon_secret_file::{
    check_owner_only_directory, read_owner_only_secret, SecretFileError,
};
use chief_of_staff_host_control_protocol::{
    DataPlaneFailure, ModelToolCall, ModelToolDefinition, ModelToolResult,
};
use chief_of_staff_host_data_plane::{
    AuthorityBackedHostDataPlaneService, CompositeModelToolDispatcher,
    DurableHostDataPlaneDispatcher, HostDataPlaneDispatcher, HostDataPlaneService,
    ModelToolDispatcher, UnavailableHostDataPlaneService,
};
use chief_of_staff_host_runtime::PackageKeyring;
use chief_of_staff_net_fetch::{
    Fetcher, MonotonicClock as FetchMonotonicClock, NetFetch, Resolver, Transport,
};
use chief_of_staff_orchestrator_core::OrchestratorCore;
use chief_of_staff_pipeline_bindings::PipelineId;
use chief_of_staff_process_supervisor::{
    ChannelBrokers, DurableHostLaunchBindings, HostProgram, MonotonicClock,
    ProcessSupervisorConfig, ProcessSupervisorError, SystemMonotonicClock, ThreadPacer,
    UuidV7SessionIdSource,
};
use chief_of_staff_service_reconciler::{ConfigError as ReconcileConfigError, ReconcileConfig};
use chief_of_staff_smart_home_tools::{
    smart_home_tool_definition, DenyAllToolApprovals, SmartHomeToolBridge,
    SMART_HOME_COMMAND_TOOL_ID, SMART_HOME_COMPLETE_PAIRING_TOOL_ID,
    SMART_HOME_DESCRIBE_CAPABILITIES_TOOL_ID, SMART_HOME_DISCOVER_TOOL_ID,
    SMART_HOME_GET_HEALTH_TOOL_ID, SMART_HOME_GET_STATE_TOOL_ID, SMART_HOME_LIST_BRIDGES_TOOL_ID,
    SMART_HOME_LIST_DEVICES_TOOL_ID, SMART_HOME_OBSERVE_SUPERVISION_TOOL_ID,
    SMART_HOME_PAIR_BRIDGE_TOOL_ID,
};
use chief_of_staff_tool_api::{RequestedBy, ToolDefinition, ToolInvocationRequest};
use chief_of_staff_vault_runtime::ChiefVaultRuntime;
use chief_of_staff_vault_secret_store::{ChiefSecretStore, StoreError};
use coding_adventures_json_serializer::serialize as serialize_json;
use coding_adventures_json_value::{parse as parse_json, JsonValue};
use coding_adventures_storage_fs::FsStorageBackend;
use coding_adventures_vault_sealed_store::{
    AnchorError, FileFreshnessAnchor, SealedStore, SealedStoreError,
};
use coding_adventures_x3dh::generate_identity_keypair;
use embeddable_http_server::HttpServerOptions;
use hue_core::{
    hue_discovery_worker_run_from_mdns_scan_report, HueError, HUE_INTEGRATION_ID,
    HUE_MDNS_SERVICE_TYPE,
};
use process_shutdown::{ShutdownError, ShutdownListener};
use smart_home_automation_runtime::AutomationTriggerInput;
use smart_home_axis_pairing_service::{
    install_axis_pairing_service_actor, AxisPairingRequest, AxisPairingServiceActorState,
    AxisPairingServiceError, NativeAxisPairingVerifier, OwnerOnlyAxisCredentialInput,
};
use smart_home_controller_runtime::{ControllerRestoreError, SmartHomeControllerRuntime};
use smart_home_core::{
    AgentId as SmartHomeAgentId, CapabilityGrant, CapabilityGrantId, CapabilityGrantScope,
    CapabilityGrantStatus, PrivilegeTier, SmartHomeTool,
};
use smart_home_discovery::{
    DiscoverySource, DiscoveryWorkerId, DiscoveryWorkerKind, MdnsWorkerScanReport,
    UdpMdnsWorkerScanExecutor, MDNS_DISCOVERY_SERVICE_TYPE_METADATA_KEY,
};
use smart_home_discovery_service::{
    install_discovery_service_actor, DiscoveryServiceActorState, DiscoveryServiceError,
    DiscoveryServiceTick,
};
use smart_home_hue_pairing_service::{
    install_hue_pairing_service_actor, HueLanRegistrationTransport, HuePairingRequest,
    HuePairingServiceActorState, HuePairingServiceError,
};
use smart_home_onvif_pairing_service::{
    install_onvif_pairing_service_actor, NativeOnvifPairingVerifier, OnvifPairingRequest,
    OnvifPairingServiceActorState, OnvifPairingServiceError, OwnerOnlyOnvifCredentialInput,
};
use smart_home_platform_http::{
    home_assistant_runtime_web_app, SmartHomePlatformHttpConfig, SmartHomePlatformHttpRuntime,
};
use smart_home_reolink_pairing_service::{
    install_reolink_pairing_service_actor, NativeReolinkPairingVerifier,
    OwnerOnlyReolinkCredentialInput, ReolinkPairingConnectionTarget, ReolinkPairingRequest,
    ReolinkPairingServiceActorState, ReolinkPairingServiceError,
};
use smart_home_runtime::{
    MdnsDiscoveryRunAdapter, PairingSessionStatus, RuntimePairingSessionQuery,
    ScheduledDiscoveryWorker,
};
use smart_home_synology_pairing_service::{
    install_synology_pairing_service_actor, NativeSynologyPairingVerifier,
    OwnerOnlySynologyCredentialInput, SynologyPairingConnectionTarget, SynologyPairingRequest,
    SynologyPairingServiceActorState, SynologyPairingServiceError,
};
use smart_home_zoneminder_pairing_service::{
    install_zoneminder_pairing_service_actor, NativeZoneMinderPairingVerifier,
    OwnerOnlyZoneMinderCredentialInput, ZoneMinderPairingRequest,
    ZoneMinderPairingServiceActorState, ZoneMinderPairingServiceError,
};
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::env;
use std::ffi::OsString;
use std::fmt::{self, Display, Formatter};
#[cfg(not(unix))]
use std::fs::Metadata;
use std::fs::{self, File};
use std::io::Read;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::OnceLock;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use storage_core::{StorageBackend, StorageError};
use transport_platform::{PlatformError, TransportPlatform};
use web_core::{WebApp, WebServer};
use websocket_runtime::WebSocketServerOptions;

const MAX_CONFIG_BYTES: usize = 256 * 1024;
const DEFAULT_CONFIG_SUFFIX: &str = ".chief-of-staff/config.toml";
const HEARTBEAT_GRACE_INTERVALS: u64 = 3;
const SMART_HOME_HTTP_PRINCIPAL_ID: &str = "agent:home-assistant-local-api";
const SMART_HOME_HTTP_GRANT_ID: &str = "grant:agent:home-assistant-local-api:local-api-full-access";
const HUE_MDNS_ACTOR_ID: &str = "chief-hue-mdns-discovery";
const HUE_MDNS_TICK_SENDER_ID: &str = "chief-of-staff-daemon";
const HUE_MDNS_WORKER_ID: &str = "hue-mdns";
const HUE_MDNS_INTERVAL_MS: u64 = 30_000;
const HUE_MDNS_RUN_TIMEOUT_MS: u64 = 2_000;
const HUE_MDNS_RETRY_DELAY_MS: u64 = 5_000;
const HUE_MDNS_TTL_MS: u64 = 120_000;
const DISCOVERY_TICK_INTERVAL_MS: u64 = 500;
const AUTOMATION_TICK_INTERVAL_MS: u64 = 500;
const HUE_PAIRING_ACTOR_ID: &str = "chief-hue-pairing";
const HUE_PAIRING_SENDER_ID: &str = "chief-of-staff-daemon";
const HUE_PAIRING_APP_NAME: &str = "coding-adventures";
const HUE_PAIRING_TICK_INTERVAL_MS: u64 = 1_000;
const SMART_HOME_PAIRING_KEK_BYTES: usize = 32;
const ONVIF_PAIRING_ACTOR_ID: &str = "chief-onvif-pairing";
const ONVIF_PAIRING_SENDER_ID: &str = "chief-of-staff-daemon";
const ONVIF_PAIRING_TICK_INTERVAL_MS: u64 = 1_000;
const ONVIF_INTEGRATION_ID: &str = "onvif";
const AXIS_PAIRING_ACTOR_ID: &str = "chief-axis-pairing";
const AXIS_PAIRING_SENDER_ID: &str = "chief-of-staff-daemon";
const AXIS_PAIRING_TICK_INTERVAL_MS: u64 = 1_000;
const AXIS_INTEGRATION_ID: &str = "axis_vapix";
const ZONEMINDER_PAIRING_ACTOR_ID: &str = "chief-zoneminder-pairing";
const ZONEMINDER_PAIRING_SENDER_ID: &str = "chief-of-staff-daemon";
const ZONEMINDER_PAIRING_TICK_INTERVAL_MS: u64 = 1_000;
const ZONEMINDER_INTEGRATION_ID: &str = "zoneminder";
const REOLINK_PAIRING_ACTOR_ID: &str = "chief-reolink-pairing";
const REOLINK_PAIRING_SENDER_ID: &str = "chief-of-staff-daemon";
const REOLINK_PAIRING_TICK_INTERVAL_MS: u64 = 1_000;
const REOLINK_INTEGRATION_ID: &str = "reolink";
const SYNOLOGY_PAIRING_ACTOR_ID: &str = "chief-synology-pairing";
const SYNOLOGY_PAIRING_SENDER_ID: &str = "chief-of-staff-daemon";
const SYNOLOGY_PAIRING_TICK_INTERVAL_MS: u64 = 1_000;
const SYNOLOGY_INTEGRATION_ID: &str = "synology-surveillance";

/// Stable payload-blind startup, serving, and teardown failure.
#[derive(Debug)]
pub enum ChiefDaemonError {
    /// More than one config argument was supplied or a path was unsafe.
    InvalidInvocation,
    /// The platform-specific home environment variable was absent or unsafe.
    HomeUnavailable,
    /// The config path could not be inspected, opened, or read.
    ConfigFileUnavailable,
    /// The config path was a symlink or was not a regular file.
    ConfigFileNotRegular,
    /// The config path stopped naming the opened file during validation.
    ConfigFileChanged,
    /// The config file, or a directory on the way to it, could be changed by
    /// another user: a foreign owner, or group or other write access.
    ConfigFileInsecure,
    /// The config file exceeded the parser's documented bound.
    ConfigFileTooLarge,
    /// The config file was not valid UTF-8.
    ConfigFileEncoding,
    /// Strict typed TOML validation failed.
    Config(ConfigError),
    /// A configured trusted package key could not be loaded.
    Keyring(KeyringLoadError),
    /// Explicit channel-key or model-provider authority provisioning failed.
    Authority(AuthorityProvisioningError),
    /// The central smart-home controller could not restore its durable state.
    SmartHome(ControllerRestoreError),
    /// Declared Chief-host smart-home grants could not be validated or committed.
    SmartHomeGrantProvisioning,
    /// The Home Assistant-compatible listener could not bind or serve.
    SmartHomeHttp(PlatformError),
    /// The Home Assistant-compatible listener thread panicked.
    SmartHomeHttpPanicked,
    /// The configured Hue discovery service could not restore or persist state.
    SmartHomeDiscovery(DiscoveryServiceError),
    /// The Hue discovery actor could not be installed or driven.
    SmartHomeDiscoveryActor(ActorError),
    /// The production wall clock was unavailable to the Hue discovery worker.
    SmartHomeDiscoveryClock,
    /// The shared smart-home runtime lock was unavailable during discovery setup.
    SmartHomeDiscoveryRuntimeUnavailable,
    /// The operating system could not create the Hue discovery worker thread.
    SmartHomeDiscoveryWorkerUnavailable,
    /// The Hue discovery worker thread panicked.
    SmartHomeDiscoveryWorkerPanicked,
    /// The Chief-owned automation schedule evaluation failed closed.
    SmartHomeAutomation,
    /// The operating system could not create the automation schedule worker thread.
    SmartHomeAutomationWorkerUnavailable,
    /// The automation schedule worker thread panicked.
    SmartHomeAutomationWorkerPanicked,
    /// The operating system could not create the model-tool worker threads.
    ToolWorkersUnavailable,
    /// The configured Hue pairing KEK file could not be loaded safely.
    SmartHomePairingSecret(SecretFileError),
    /// The configured Hue pairing Vault could not initialize or unseal.
    SmartHomePairingVault(SealedStoreError),
    /// The Hue pairing service could not recover or execute its transaction state.
    SmartHomePairing(HuePairingServiceError),
    /// The Hue pairing actor could not be installed or driven.
    SmartHomePairingActor(ActorError),
    /// The production wall clock was unavailable to the Hue pairing worker.
    SmartHomePairingClock,
    /// The operating system could not create the Hue pairing worker thread.
    SmartHomePairingWorkerUnavailable,
    /// The Hue pairing worker thread panicked.
    SmartHomePairingWorkerPanicked,
    /// The configured ONVIF pairing KEK file could not be loaded safely.
    SmartHomeOnvifPairingSecret(SecretFileError),
    /// The configured ONVIF pairing Vault could not initialize or unseal.
    SmartHomeOnvifPairingVault(SealedStoreError),
    /// The ONVIF pairing service could not recover or execute its transaction state.
    SmartHomeOnvifPairing(OnvifPairingServiceError),
    /// The ONVIF pairing actor could not be installed or driven.
    SmartHomeOnvifPairingActor(ActorError),
    /// The production wall clock was unavailable to the ONVIF pairing worker.
    SmartHomeOnvifPairingClock,
    /// The operating system could not create the ONVIF pairing worker thread.
    SmartHomeOnvifPairingWorkerUnavailable,
    /// The ONVIF pairing worker thread panicked.
    SmartHomeOnvifPairingWorkerPanicked,
    /// The configured Axis pairing KEK file could not be loaded safely.
    SmartHomeAxisPairingSecret(SecretFileError),
    /// The configured Axis pairing Vault could not initialize or unseal.
    SmartHomeAxisPairingVault(SealedStoreError),
    /// The Axis pairing service could not recover or execute its transaction state.
    SmartHomeAxisPairing(AxisPairingServiceError),
    /// The Axis pairing actor could not be installed or driven.
    SmartHomeAxisPairingActor(ActorError),
    /// The production wall clock was unavailable to the Axis pairing worker.
    SmartHomeAxisPairingClock,
    /// The operating system could not create the Axis pairing worker thread.
    SmartHomeAxisPairingWorkerUnavailable,
    /// The Axis pairing worker thread panicked.
    SmartHomeAxisPairingWorkerPanicked,
    /// The configured ZoneMinder pairing KEK file could not be loaded safely.
    SmartHomeZoneMinderPairingSecret(SecretFileError),
    /// The configured ZoneMinder pairing Vault could not initialize or unseal.
    SmartHomeZoneMinderPairingVault(SealedStoreError),
    /// The ZoneMinder pairing service could not recover or execute its transaction state.
    SmartHomeZoneMinderPairing(ZoneMinderPairingServiceError),
    /// The ZoneMinder pairing actor could not be installed or driven.
    SmartHomeZoneMinderPairingActor(ActorError),
    /// The production wall clock was unavailable to the ZoneMinder pairing worker.
    SmartHomeZoneMinderPairingClock,
    /// The operating system could not create the ZoneMinder pairing worker thread.
    SmartHomeZoneMinderPairingWorkerUnavailable,
    /// The ZoneMinder pairing worker thread panicked.
    SmartHomeZoneMinderPairingWorkerPanicked,
    /// The configured Reolink pairing KEK file could not be loaded safely.
    SmartHomeReolinkPairingSecret(SecretFileError),
    /// The configured Reolink pairing Vault could not initialize or unseal.
    SmartHomeReolinkPairingVault(SealedStoreError),
    /// The Reolink pairing service could not recover or execute its transaction state.
    SmartHomeReolinkPairing(ReolinkPairingServiceError),
    /// The Reolink pairing actor could not be installed or driven.
    SmartHomeReolinkPairingActor(ActorError),
    /// The production wall clock was unavailable to the Reolink pairing worker.
    SmartHomeReolinkPairingClock,
    /// The operating system could not create the Reolink pairing worker thread.
    SmartHomeReolinkPairingWorkerUnavailable,
    /// The Reolink pairing worker thread panicked.
    SmartHomeReolinkPairingWorkerPanicked,
    /// The configured Synology pairing KEK file could not be loaded safely.
    SmartHomeSynologyPairingSecret(SecretFileError),
    /// The configured Synology pairing Vault could not initialize or unseal.
    SmartHomeSynologyPairingVault(SealedStoreError),
    /// The Synology pairing service could not recover or execute its transaction state.
    SmartHomeSynologyPairing(SynologyPairingServiceError),
    /// The Synology pairing actor could not be installed or driven.
    SmartHomeSynologyPairingActor(ActorError),
    /// The production wall clock was unavailable to the Synology pairing worker.
    SmartHomeSynologyPairingClock,
    /// The operating system could not create the Synology pairing worker thread.
    SmartHomeSynologyPairingWorkerUnavailable,
    /// The Synology pairing worker thread panicked.
    SmartHomeSynologyPairingWorkerPanicked,
    /// The configured Chief vault KEK file could not be loaded safely.
    ChiefVaultSecret(SecretFileError),
    /// The directory holding a vault KEK (the Chief vault's or a pairing
    /// vault's) is not private to this user, so someone else could replace
    /// the KEK or its freshness anchor.
    ChiefVaultKekDirectory(SecretFileError),
    /// The Chief vault could not initialize or unseal.
    ChiefVault(SealedStoreError),
    /// A sealed secret record could not be loaded into the vault runtime
    /// (D18V V-D1: one bad record stops startup).
    ChiefVaultLoad(StoreError),
    /// The vault's freshness anchor directory could not be opened safely
    /// (VLT01 F11).
    ChiefVaultAnchor(AnchorError),
    /// The vault's freshness anchor would sit inside the storage directory it
    /// protects, or the storage directory inside the anchor, or the two
    /// locations could not be resolved to tell (VLT01 F11).
    /// Whoever can roll the storage back could roll such an anchor back too.
    ChiefVaultAnchorInsideStorage,
    /// The local operator credential could not be loaded or created safely.
    Credential(CredentialFileError),
    /// Local bearer policy construction failed.
    Authentication(LocalAuthError),
    /// Interactive approval-provider composition failed.
    Policy(ProductionPolicyError),
    /// Durable registry storage initialization failed.
    Storage(StorageError),
    /// Host process supervision configuration was invalid.
    Process(ProcessSupervisorError),
    /// Reconciliation configuration was invalid.
    Reconciliation(ReconcileConfigError),
    /// `[hosts.broker]` names an executable that is not the pinned binary,
    /// or that could not be verified (D18S S-K1).
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    BrokerExecutable(VerifyError),
    /// `[hosts.broker]` is configured on macOS without `seatbelt_shim`
    /// and `seatbelt_shim_sha256` (D18S P2.7b): with no shim there is no
    /// confined launch, so the broker is refused rather than run bare.
    BrokerShimMissing,
    /// `[hosts.broker] seatbelt_shim` is not the pinned binary or could not
    /// be verified (`Some`), or is the broker itself (by inode or digest),
    /// or the two paths fail the macOS applier's path rules (`None`)
    /// (D18S P2.7b).
    #[cfg(target_os = "macos")]
    BrokerShim(Option<VerifyError>),
    /// `[hosts.broker]` is configured where no verified broker launch
    /// exists yet (S-P3): refused, rather than run unverified.
    BrokerUnsupported,
    /// `[data_plane] channel_keys` is configured without `[hosts.broker]`
    /// (D18S P2.6d-2c). Channel keys are held only by per-agent brokers;
    /// the daemon serves no channel operation itself. Off Linux, where
    /// `[hosts.broker]` is refused, `channel_keys` cannot be used yet.
    ChannelKeysNeedBroker,
    /// A directory holding secrets (a channel key file's, the vault's
    /// storage or its KEK's) is open to group or others, is not owned by
    /// the daemon's user, or is reached through a link (D18S P2.6d-3).
    BrokerSecretDirectory,
    /// `[data_plane] channel_keys` could not be turned into broker key
    /// slots: an identifier the channel layer refuses, or a channel declared
    /// in both directions for one agent.
    BrokerKeys,
    /// The host transport provider could not initialize.
    Platform(PlatformError),
    /// The authenticated WebSocket runtime failed.
    Runtime(DaemonRuntimeError),
    /// Native cooperative shutdown installation or restoration failed.
    Shutdown(ShutdownError),
    /// Runtime teardown did not release the sole control-plane reference.
    ControlPlaneRetained,
    /// The control-plane mutex could not be recovered during teardown.
    ControlPlaneRecovery(DaemonApiError),
    /// This target has no supported production transport provider.
    UnsupportedPlatform,
}

impl Display for ChiefDaemonError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        // The entry point prints only this line, so a refusal the operator has
        // to fix carries its reason here. That reason is fixed text, no path.
        if let Self::Credential(error @ CredentialFileError::UnsafeParentDirectory(_)) = self {
            return write!(
                formatter,
                "chief daemon: operator credential failed: {error}"
            );
        }
        formatter.write_str(match self {
            Self::InvalidInvocation => "chief daemon: invalid invocation",
            Self::HomeUnavailable => "chief daemon: home directory unavailable",
            Self::ConfigFileUnavailable => "chief daemon: config file unavailable",
            Self::ConfigFileNotRegular => "chief daemon: config path is not a regular file",
            Self::ConfigFileChanged => "chief daemon: config path changed during validation",
            Self::ConfigFileInsecure => {
                "chief daemon: config file or its directory is not protected from other users"
            }
            Self::ConfigFileTooLarge => "chief daemon: config file exceeds size limit",
            Self::ConfigFileEncoding => "chief daemon: config file is not UTF-8",
            Self::Config(_) => "chief daemon: config validation failed",
            Self::Keyring(_) => "chief daemon: package keyring failed",
            Self::Authority(_) => "chief daemon: data-plane authority provisioning failed",
            Self::SmartHome(_) => "chief daemon: smart-home controller restore failed",
            Self::SmartHomeGrantProvisioning => {
                "chief daemon: smart-home grant provisioning failed"
            }
            Self::SmartHomeHttp(_) => "chief daemon: smart-home HTTP listener failed",
            Self::SmartHomeHttpPanicked => "chief daemon: smart-home HTTP listener panicked",
            Self::SmartHomeDiscovery(_) => "chief daemon: smart-home discovery failed",
            Self::SmartHomeDiscoveryActor(_) => "chief daemon: smart-home discovery actor failed",
            Self::SmartHomeDiscoveryClock => "chief daemon: smart-home discovery clock unavailable",
            Self::SmartHomeDiscoveryRuntimeUnavailable => {
                "chief daemon: smart-home discovery runtime unavailable"
            }
            Self::SmartHomeDiscoveryWorkerUnavailable => {
                "chief daemon: smart-home discovery worker unavailable"
            }
            Self::SmartHomeDiscoveryWorkerPanicked => {
                "chief daemon: smart-home discovery worker panicked"
            }
            Self::SmartHomeAutomation => "chief daemon: smart-home automation failed",
            Self::SmartHomeAutomationWorkerUnavailable => {
                "chief daemon: smart-home automation worker unavailable"
            }
            Self::ToolWorkersUnavailable => "chief daemon: tool workers unavailable",
            Self::SmartHomeAutomationWorkerPanicked => {
                "chief daemon: smart-home automation worker panicked"
            }
            Self::SmartHomePairingSecret(_) => {
                "chief daemon: smart-home pairing secret file failed"
            }
            Self::SmartHomePairingVault(_) => "chief daemon: smart-home pairing vault failed",
            Self::SmartHomePairing(_) => "chief daemon: smart-home pairing failed",
            Self::SmartHomePairingActor(_) => "chief daemon: smart-home pairing actor failed",
            Self::SmartHomePairingClock => "chief daemon: smart-home pairing clock unavailable",
            Self::SmartHomePairingWorkerUnavailable => {
                "chief daemon: smart-home pairing worker unavailable"
            }
            Self::SmartHomePairingWorkerPanicked => {
                "chief daemon: smart-home pairing worker panicked"
            }
            Self::SmartHomeOnvifPairingSecret(_) => {
                "chief daemon: ONVIF pairing secret file failed"
            }
            Self::SmartHomeOnvifPairingVault(_) => "chief daemon: ONVIF pairing vault failed",
            Self::SmartHomeOnvifPairing(_) => "chief daemon: ONVIF pairing failed",
            Self::SmartHomeOnvifPairingActor(_) => "chief daemon: ONVIF pairing actor failed",
            Self::SmartHomeOnvifPairingClock => "chief daemon: ONVIF pairing clock unavailable",
            Self::SmartHomeOnvifPairingWorkerUnavailable => {
                "chief daemon: ONVIF pairing worker unavailable"
            }
            Self::SmartHomeOnvifPairingWorkerPanicked => {
                "chief daemon: ONVIF pairing worker panicked"
            }
            Self::SmartHomeAxisPairingSecret(_) => "chief daemon: Axis pairing secret file failed",
            Self::SmartHomeAxisPairingVault(_) => "chief daemon: Axis pairing vault failed",
            Self::SmartHomeAxisPairing(_) => "chief daemon: Axis pairing failed",
            Self::SmartHomeAxisPairingActor(_) => "chief daemon: Axis pairing actor failed",
            Self::SmartHomeAxisPairingClock => "chief daemon: Axis pairing clock unavailable",
            Self::SmartHomeAxisPairingWorkerUnavailable => {
                "chief daemon: Axis pairing worker unavailable"
            }
            Self::SmartHomeAxisPairingWorkerPanicked => {
                "chief daemon: Axis pairing worker panicked"
            }
            Self::SmartHomeZoneMinderPairingSecret(_) => {
                "chief daemon: ZoneMinder pairing secret file failed"
            }
            Self::SmartHomeZoneMinderPairingVault(_) => {
                "chief daemon: ZoneMinder pairing vault failed"
            }
            Self::SmartHomeZoneMinderPairing(_) => "chief daemon: ZoneMinder pairing failed",
            Self::SmartHomeZoneMinderPairingActor(_) => {
                "chief daemon: ZoneMinder pairing actor failed"
            }
            Self::SmartHomeZoneMinderPairingClock => {
                "chief daemon: ZoneMinder pairing clock unavailable"
            }
            Self::SmartHomeZoneMinderPairingWorkerUnavailable => {
                "chief daemon: ZoneMinder pairing worker unavailable"
            }
            Self::SmartHomeZoneMinderPairingWorkerPanicked => {
                "chief daemon: ZoneMinder pairing worker panicked"
            }
            Self::SmartHomeReolinkPairingSecret(_) => {
                "chief daemon: Reolink pairing secret file failed"
            }
            Self::SmartHomeReolinkPairingVault(_) => "chief daemon: Reolink pairing vault failed",
            Self::SmartHomeReolinkPairing(_) => "chief daemon: Reolink pairing failed",
            Self::SmartHomeReolinkPairingActor(_) => "chief daemon: Reolink pairing actor failed",
            Self::SmartHomeReolinkPairingClock => "chief daemon: Reolink pairing clock unavailable",
            Self::SmartHomeReolinkPairingWorkerUnavailable => {
                "chief daemon: Reolink pairing worker unavailable"
            }
            Self::SmartHomeReolinkPairingWorkerPanicked => {
                "chief daemon: Reolink pairing worker panicked"
            }
            Self::SmartHomeSynologyPairingSecret(_) => {
                "chief daemon: Synology pairing secret file failed"
            }
            Self::SmartHomeSynologyPairingVault(_) => "chief daemon: Synology pairing vault failed",
            Self::SmartHomeSynologyPairing(_) => "chief daemon: Synology pairing failed",
            Self::SmartHomeSynologyPairingActor(_) => "chief daemon: Synology pairing actor failed",
            Self::SmartHomeSynologyPairingClock => {
                "chief daemon: Synology pairing clock unavailable"
            }
            Self::SmartHomeSynologyPairingWorkerUnavailable => {
                "chief daemon: Synology pairing worker unavailable"
            }
            Self::SmartHomeSynologyPairingWorkerPanicked => {
                "chief daemon: Synology pairing worker panicked"
            }
            Self::ChiefVaultSecret(_) => "chief daemon: vault KEK file failed",
            Self::ChiefVaultKekDirectory(_) => {
                "chief daemon: the directory holding the vault KEK must be mode 0700, owned by the daemon's user, with no symlinks on its path"
            }
            Self::ChiefVault(_) => "chief daemon: vault failed to open",
            Self::ChiefVaultLoad(_) => "chief daemon: vault secrets failed to load",
            Self::ChiefVaultAnchor(_) => "chief daemon: vault freshness anchor failed",
            Self::ChiefVaultAnchorInsideStorage => {
                "chief daemon: vault freshness anchor is inside the vault storage directory"
            }
            Self::Credential(_) => "chief daemon: operator credential failed",
            Self::Authentication(_) => "chief daemon: local authentication policy failed",
            Self::Policy(_) => "chief daemon: approval policy composition failed",
            Self::Storage(_) => "chief daemon: durable storage failed",
            Self::Process(_) => "chief daemon: process supervision failed",
            Self::Reconciliation(_) => "chief daemon: reconciliation configuration failed",
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            Self::BrokerExecutable(_) => "chief daemon: broker executable failed verification",
            Self::BrokerShimMissing => {
                "chief daemon: [hosts.broker] needs seatbelt_shim and seatbelt_shim_sha256 on macOS"
            }
            #[cfg(target_os = "macos")]
            Self::BrokerShim(_) => {
                "chief daemon: the Seatbelt shim failed verification, is the broker, or a broker or shim path is unsafe"
            }
            Self::BrokerUnsupported => {
                "chief daemon: [hosts.broker] is not supported on this platform"
            }
            Self::ChannelKeysNeedBroker => {
                "chief daemon: [data_plane] channel_keys requires [hosts.broker]"
            }
            Self::BrokerKeys => "chief daemon: channel keys cannot be given to brokers",
            Self::BrokerSecretDirectory => {
                "chief daemon: a directory holding secrets must be mode 0700, owned by the daemon's user, with no symlinks on its path"
            }
            Self::Platform(_) => "chief daemon: transport provider failed",
            Self::Runtime(_) => "chief daemon: runtime failed",
            Self::Shutdown(_) => "chief daemon: shutdown listener failed",
            Self::ControlPlaneRetained => "chief daemon: control plane remained retained",
            Self::ControlPlaneRecovery(_) => "chief daemon: control plane recovery failed",
            Self::UnsupportedPlatform => "chief daemon: unsupported platform",
        })
    }
}

impl std::error::Error for ChiefDaemonError {
    /// Expose the cause for the configuration and vault failures an operator
    /// has to act on: which config field is wrong, why the KEK file was
    /// refused, why the vault would not unseal. Every one of these inner
    /// errors is payload-blind, so the chain carries no secret material.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::ChiefVaultSecret(error) => Some(error),
            Self::ChiefVaultKekDirectory(error) => Some(error),
            Self::ChiefVault(error) => Some(error),
            Self::ChiefVaultLoad(error) => Some(error),
            Self::ChiefVaultAnchor(error) => Some(error),
            _ => None,
        }
    }
}

/// Open the Chief vault's sealed store, if the vault is configured.
///
/// Returns `Ok(None)` when `[vault] kek_path` is absent. That is the
/// deliberate default: with no KEK there is no vault, and the daemon offers no
/// vault tool rather than one over an empty vault (see `VaultConfig`).
///
/// Otherwise this reads the 32-byte owner-only KEK file, opens
/// `[vault] storage_path`, and unseals the store, initializing it on first use.
/// The store is anchored (VLT01 F11) in `<kek_path>.freshness/`, created
/// owner-only next to the KEK, so a rolled-back storage directory is caught
/// across restarts.
/// It is the same sequence the six smart-home pairing vaults use, written once
/// here so the CLI's `vault put` and the daemon's startup load cannot open the
/// vault two different ways.
///
/// The pairing vaults share `storage_path`, and a store root has one KEK
/// manifest. So when a pairing KEK and `[vault] kek_path` are both
/// configured they must name the same key, or this fails with
/// `SealedStoreError::InvalidKek` (D18U, "Shared storage root").
///
/// The directory holding the KEK must be owned by this user and closed to
/// group and others (mode 0700), or this fails with
/// [`ChiefDaemonError::ChiefVaultKekDirectory`].
pub fn open_chief_vault(
    config: &ChiefConfig,
    home: &Path,
) -> Result<Option<SealedStore>, ChiefDaemonError> {
    let Some(kek_path) = config.vault().kek_path() else {
        return Ok(None);
    };
    let kek_path = kek_path.resolve(home).map_err(ChiefDaemonError::Config)?;
    let vault_dir = config
        .vault()
        .storage_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    // Checked before the KEK is read. `open_anchored_vault` checks again for
    // every opener; this one is early so nothing is done before refusing.
    check_kek_directory(&kek_path)?;
    // Read the key before touching the store, so a bad KEK file leaves no
    // trace on disk.
    let kek = read_owner_only_secret(&kek_path, SMART_HOME_PAIRING_KEK_BYTES)
        .map_err(ChiefDaemonError::ChiefVaultSecret)?;
    let kek: &[u8; SMART_HOME_PAIRING_KEK_BYTES] = kek
        .as_slice()
        .try_into()
        .map_err(|_| ChiefDaemonError::ChiefVaultSecret(SecretFileError::InvalidLength))?;
    let vault = open_anchored_vault(&vault_dir, &kek_path)?;
    if vault
        .status()
        .map_err(ChiefDaemonError::ChiefVault)?
        .initialized
    {
        vault
            .unseal_with_kek(kek)
            .map_err(ChiefDaemonError::ChiefVault)?;
    } else {
        vault
            .init_with_kek(kek)
            .map_err(ChiefDaemonError::ChiefVault)?;
    }
    Ok(Some(vault))
}

/// Require the directory holding `kek_path` to be this user's alone.
///
/// It also holds the freshness anchor (VLT01 F11), which is trusted only
/// because of where it is: whoever can write this directory can swap the KEK,
/// or rename the anchor away so an empty one is created. The KEK reader
/// checks the file, not the directory around it. Directories further up are
/// not checked; they must not be writable by others either.
fn check_kek_directory(kek_path: &Path) -> Result<(), ChiefDaemonError> {
    let directory = kek_path
        .parent()
        .ok_or(ChiefDaemonError::ChiefVaultKekDirectory(
            SecretFileError::InvalidPath,
        ))?;
    check_owner_only_directory(directory).map_err(ChiefDaemonError::ChiefVaultKekDirectory)
}

/// Open the sealed store in `vault_dir` under its freshness anchor (VLT01 F11).
///
/// Every vault the daemon opens comes through here: the Chief vault and the
/// six smart-home pairing vaults. They all live in the one configured
/// storage directory, so an unanchored opener would leave that directory's
/// pairing namespaces open to F10 (an old index restored together with the
/// old record it pins) even though the Chief namespaces were anchored.
///
/// The anchor lives next to the KEK, in `<kek_path>.freshness/`. The KEK's
/// directory must be owner-only, which is checked here so that no opener can
/// skip it, and it is outside the storage directory it protects. An index older than the
/// anchor, or a missing index the anchor remembers, is then `Tamper` even
/// across restarts.
///
/// ```text
///   <kek_path>             the KEK (owner-only)
///   <kek_path>.freshness/  one epoch file per namespace (0700 / 0600)
///   <vault_dir>/           sealed records and per-namespace indexes
/// ```
///
/// Openers that share a KEK file share its anchor; the anchor is per
/// namespace and only ever rises, under an OS lock, so that is safe.
fn open_anchored_vault(vault_dir: &Path, kek_path: &Path) -> Result<SealedStore, ChiefDaemonError> {
    let mut anchor_dir = kek_path.as_os_str().to_os_string();
    anchor_dir.push(".freshness");
    let anchor_dir = PathBuf::from(anchor_dir);
    // An anchor inside the directory it protects protects nothing: whoever
    // can roll the storage back could roll the anchor back with it. This
    // first check is on the spellings, before anything is created.
    if anchor_dir.starts_with(vault_dir) || vault_dir.starts_with(&anchor_dir) {
        return Err(ChiefDaemonError::ChiefVaultAnchorInsideStorage);
    }
    // Before the store or the anchor is created.
    check_kek_directory(kek_path)?;
    let backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(vault_dir));
    backend.initialize().map_err(ChiefDaemonError::Storage)?;
    // The spellings can differ while the places are the same: a symlinked
    // `storage_path`, or a case-insensitive filesystem. Now that the storage
    // directory exists, compare where things really are.
    if anchor_shares_storage(&anchor_dir, vault_dir)? {
        return Err(ChiefDaemonError::ChiefVaultAnchorInsideStorage);
    }
    let anchor =
        FileFreshnessAnchor::open(anchor_dir).map_err(ChiefDaemonError::ChiefVaultAnchor)?;
    Ok(SealedStore::with_anchor(backend, Arc::new(anchor)))
}

/// Whether `anchor_dir` really lies inside `vault_dir`, or `vault_dir` inside
/// `anchor_dir`, once symlinks are resolved.
///
/// `anchor_dir` may not exist yet; its parent (the KEK's directory) does,
/// because the KEK was read from it. On Unix the walk also compares device
/// and inode numbers, which catches what path comparison cannot: two
/// spellings of one directory on a case-insensitive filesystem.
fn anchor_shares_storage(anchor_dir: &Path, vault_dir: &Path) -> Result<bool, ChiefDaemonError> {
    let unresolvable = |_| ChiefDaemonError::ChiefVaultAnchorInsideStorage;
    let real_vault = fs::canonicalize(vault_dir).map_err(unresolvable)?;
    let (Some(parent), Some(name)) = (anchor_dir.parent(), anchor_dir.file_name()) else {
        return Err(ChiefDaemonError::ChiefVaultAnchorInsideStorage);
    };
    let real_anchor = fs::canonicalize(parent).map_err(unresolvable)?.join(name);
    if real_anchor.starts_with(&real_vault) || real_vault.starts_with(&real_anchor) {
        return Ok(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let identity = |path: &Path| fs::metadata(path).map(|m| (m.dev(), m.ino())).ok();
        let vault_identity = identity(&real_vault);
        // Is the storage directory one of the anchor's ancestors?
        if real_anchor
            .ancestors()
            .skip(1)
            .any(|ancestor| vault_identity.is_some() && identity(ancestor) == vault_identity)
        {
            return Ok(true);
        }
        // Is the anchor directory (if it exists) one of the storage's?
        if let Some(anchor_identity) = identity(&real_anchor) {
            if real_vault
                .ancestors()
                .any(|ancestor| identity(ancestor) == Some(anchor_identity))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Open the Chief vault and load every sealed secret into a runtime (D18V V-D1).
///
/// `Ok(None)` when no vault is configured. Otherwise this is all or nothing:
/// a bad KEK, an unreadable store, or one corrupt record is an error, and the
/// caller stops. A daemon that started with *some* of its secrets would fail
/// later, per request, in a way that looks like a policy refusal.
///
/// Rotation is `vault put` followed by a restart: the runtime is loaded once,
/// here, and nothing reloads it.
pub fn load_chief_vault_runtime(
    config: &ChiefConfig,
    home: &Path,
) -> Result<Option<Arc<ChiefVaultRuntime>>, ChiefDaemonError> {
    let Some(sealed) = open_chief_vault(config, home)? else {
        return Ok(None);
    };
    let runtime = ChiefVaultRuntime::new();
    ChiefSecretStore::new(sealed)
        .register_all(&runtime)
        .map_err(ChiefDaemonError::ChiefVaultLoad)?;
    Ok(Some(Arc::new(runtime)))
}

/// What the agent tool source needs: the package keyring that verifies each
/// host's manifest, the loaded vault (if any), and the network edge.
#[derive(Clone)]
struct AgentToolInputs {
    keyring: Arc<PackageKeyring>,
    vault: Option<Arc<ChiefVaultRuntime>>,
    fetcher: Arc<dyn Fetcher>,
}

/// The daemon's monotonic process clock, as `net.fetch` reads it (D18V V-R5).
///
/// `net.fetch` ships no clock of its own. Reading time is this binary's
/// authority (`time:read`), and this adapter is how it is lent to the fetch.
struct FetchClock(Arc<dyn MonotonicClock>);

impl FetchMonotonicClock for FetchClock {
    fn now(&self) -> std::time::Duration {
        std::time::Duration::from_nanos(self.0.now_ns())
    }
}

fn fetch_clock(clock: Arc<dyn MonotonicClock>) -> Arc<dyn FetchMonotonicClock> {
    Arc::new(FetchClock(clock))
}

/// Where the composition gets its [`AgentToolInputs`].
enum AgentToolSource {
    /// [`run`] already loaded them at startup (D18V V-D1).
    Loaded(AgentToolInputs),
    /// Load the keyring and vault from config the way [`run`] does, but only at
    /// the point a model-tool surface is actually composed. A data plane with no
    /// models then touches neither. The network edge is given.
    FromConfig(Arc<dyn Fetcher>),
}

impl AgentToolSource {
    fn resolve(
        self,
        config: &ChiefConfig,
        home: &Path,
    ) -> Result<AgentToolInputs, ChiefDaemonError> {
        match self {
            Self::Loaded(inputs) => Ok(inputs),
            Self::FromConfig(fetcher) => Ok(AgentToolInputs {
                keyring: Arc::new(
                    load_package_keyring(config.keyring(), home)
                        .map_err(ChiefDaemonError::Keyring)?,
                ),
                vault: load_chief_vault_runtime(config, home)?,
                fetcher,
            }),
        }
    }
}

/// Resolved absolute startup paths independent of process-global environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupPaths {
    home: PathBuf,
    config: PathBuf,
}

impl StartupPaths {
    /// Return the validated absolute home directory.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Return the validated absolute config-file path.
    pub fn config(&self) -> &Path {
        &self.config
    }
}

/// Resolve zero or one config argument against an explicit home value.
pub fn resolve_startup_paths<I>(
    args: I,
    home: Option<OsString>,
) -> Result<StartupPaths, ChiefDaemonError>
where
    I: IntoIterator<Item = OsString>,
{
    let home = home
        .map(PathBuf::from)
        .ok_or(ChiefDaemonError::HomeUnavailable)?;
    if !is_safe_absolute(&home) {
        return Err(ChiefDaemonError::HomeUnavailable);
    }
    let mut args = args.into_iter();
    let config = match args.next() {
        Some(path) => PathBuf::from(path),
        None => home.join(DEFAULT_CONFIG_SUFFIX),
    };
    if args.next().is_some() || !is_safe_absolute(&config) {
        return Err(ChiefDaemonError::InvalidInvocation);
    }
    Ok(StartupPaths { home, config })
}

/// Load one bounded, stable, regular config file and apply the strict schema.
///
/// The config names the trusted package keys and the executables the daemon
/// runs, so on Unix only this user or root may be able to change it, or any
/// directory above it. It may be world-readable. This is the
/// `open_public_material` policy of `chief-of-staff-daemon-secret-file`. On
/// Windows the ACL is not yet inspected.
pub fn load_config_file(path: &Path) -> Result<ChiefConfig, ChiefDaemonError> {
    if !is_safe_absolute(path) {
        return Err(ChiefDaemonError::InvalidInvocation);
    }
    let file = open_config_file(path)?;
    let mut bytes = Vec::with_capacity(MAX_CONFIG_BYTES + 1);
    file.take((MAX_CONFIG_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| ChiefDaemonError::ConfigFileUnavailable)?;
    if bytes.len() > MAX_CONFIG_BYTES {
        return Err(ChiefDaemonError::ConfigFileTooLarge);
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| ChiefDaemonError::ConfigFileEncoding)?;
    parse_config(source).map_err(ChiefDaemonError::Config)
}

/// Owner, mode and every ancestor are checked on the descriptor returned, so
/// what was judged is what gets read.
#[cfg(unix)]
fn open_config_file(path: &Path) -> Result<File, ChiefDaemonError> {
    open_public_material(path).map_err(|error| match error {
        SecretFileError::InsecureOwner | SecretFileError::InsecurePermissions => {
            ChiefDaemonError::ConfigFileInsecure
        }
        SecretFileError::UnsafeFileType => ChiefDaemonError::ConfigFileNotRegular,
        _ => ChiefDaemonError::ConfigFileUnavailable,
    })
}

/// Without the Unix policy: refuse links and non-files, and check that the
/// path still names the file that was opened.
#[cfg(not(unix))]
fn open_config_file(path: &Path) -> Result<File, ChiefDaemonError> {
    let before = fs::symlink_metadata(path).map_err(|_| ChiefDaemonError::ConfigFileUnavailable)?;
    if !before.file_type().is_file() {
        return Err(ChiefDaemonError::ConfigFileNotRegular);
    }
    let file = open_readonly(path)?;
    let opened = file
        .metadata()
        .map_err(|_| ChiefDaemonError::ConfigFileUnavailable)?;
    let after = fs::symlink_metadata(path).map_err(|_| ChiefDaemonError::ConfigFileUnavailable)?;
    if !opened.file_type().is_file() || !after.file_type().is_file() {
        return Err(ChiefDaemonError::ConfigFileNotRegular);
    }
    if !same_file(&before, &opened) || !same_file(&after, &opened) {
        return Err(ChiefDaemonError::ConfigFileChanged);
    }
    Ok(file)
}

#[cfg(not(any(unix, windows)))]
fn open_readonly(path: &Path) -> Result<File, ChiefDaemonError> {
    File::open(path).map_err(|_| ChiefDaemonError::ConfigFileUnavailable)
}

#[cfg(windows)]
fn open_readonly(path: &Path) -> Result<File, ChiefDaemonError> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
        .open(path)
        .map_err(|_| ChiefDaemonError::ConfigFileUnavailable)
}

/// Resolve process environment and run the daemon until shutdown or failure.
pub fn run_from_env() -> Result<(), ChiefDaemonError> {
    let home = platform_home();
    let paths = resolve_startup_paths(env::args_os().skip(1), home)?;
    let config = load_config_file(paths.config())?;
    run(config, paths.home())
}

/// Compose all production adapters from a validated config and explicit home.
pub fn run(config: ChiefConfig, home: &Path) -> Result<(), ChiefDaemonError> {
    if !is_safe_absolute(home) {
        return Err(ChiefDaemonError::HomeUnavailable);
    }
    let state_dir = config
        .orchestrator()
        .state_dir()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let credential_path = config
        .orchestrator()
        .credential_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let host_executable = config
        .host_defaults()
        .executable()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;

    let keyring =
        Arc::new(load_package_keyring(config.keyring(), home).map_err(ChiefDaemonError::Keyring)?);
    // One process clock: restart windows and `net.fetch` deadlines read it.
    let clock: Arc<dyn MonotonicClock> = Arc::new(SystemMonotonicClock::new());
    // How a host's pump waits when its host is over the frame budget.
    let pacer = Arc::new(ThreadPacer);
    // V-D1: before anything serves. A vault that fails to load stops startup.
    let agent_tools = AgentToolInputs {
        keyring: Arc::clone(&keyring),
        vault: load_chief_vault_runtime(&config, home)?,
        fetcher: Arc::new(NetFetch::production(fetch_clock(Arc::clone(&clock)))),
    };
    let credential =
        load_or_create_credential(&credential_path).map_err(ChiefDaemonError::Credential)?;
    let bearer =
        LocalBearerAuthorizer::new(&credential).map_err(ChiefDaemonError::Authentication)?;
    drop(credential);

    let backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(state_dir.clone()));
    backend.initialize().map_err(ChiefDaemonError::Storage)?;
    let program = HostProgram::new(host_executable, std::iter::empty::<OsString>())
        .map_err(ChiefDaemonError::Process)?;
    let process_config = ProcessSupervisorConfig::new(
        program,
        config.host_defaults().bootstrap_timeout(),
        config.host_defaults().graceful_stop_timeout(),
    )
    .map_err(ChiefDaemonError::Process)?;
    let interval = config.host_defaults().health_check_interval();
    let interval_ns = u64::try_from(interval.as_nanos()).unwrap_or(u64::MAX);
    // Durable restart windows and quarantine deadlines both hold monotonic
    // readings, which count from daemon start and so mean nothing to the next
    // run. The boot id is what lets a later daemon tell "this run's reading"
    // apart from "some previous run's reading", and the only thing asked of it
    // is that two runs never share one.
    //
    // Random, not the wall clock. A clock reading collides whenever two runs
    // start in the same millisecond, and it collides *constantly* if the clock
    // cannot be read at all and every run falls back to the same constant. A
    // collision does not fail loudly: it silently makes a previous run's
    // readings look like this run's, which is the exact condition the boot id
    // exists to detect. Mixing the clock in keeps the ids time-separated even
    // if the entropy source is poor.
    let boot_id = coding_adventures_uuid::v4()
        .map(|id| id.to_u128() as u64)
        .unwrap_or_else(|_| SystemUnixTimeClock.now_ms().unwrap_or_default())
        ^ SystemUnixTimeClock
            .now_ms()
            .unwrap_or_default()
            .rotate_left(32);
    let reconcile_config = ReconcileConfig::new(
        boot_id,
        interval_ns.saturating_mul(HEARTBEAT_GRACE_INTERVALS),
    )
    .and_then(|config_value| {
        config_value.with_restart_intensity(
            config.host_defaults().restart_window_ns(),
            config.host_defaults().max_restarts_per_window(),
        )
    })
    .map_err(ChiefDaemonError::Reconciliation)?;
    let schedule = ReconcileSchedule::new(interval).map_err(ChiefDaemonError::Runtime)?;
    let launch_bindings = Arc::new(DurableHostLaunchBindings::new(Arc::clone(&backend)));
    let needs_smart_home_controller = config.smart_home().is_some()
        || !config.data_plane().ollama_models().is_empty()
        || !config.data_plane().smart_home_tool_grants().is_empty();
    let smart_home_controller = needs_smart_home_controller
        .then(|| SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)))
        .transpose()
        .map_err(ChiefDaemonError::SmartHome)?;
    let unix_clock: Arc<dyn UnixTimeClock> = Arc::new(SystemUnixTimeClock);
    let channel_brokers =
        compose_channel_brokers(&config, home, Arc::clone(&backend), Arc::clone(&clock))?;
    let data_plane = compose_host_data_plane_with_controller(
        &config,
        home,
        Arc::clone(&backend),
        smart_home_controller.clone(),
        Arc::clone(&unix_clock),
        AgentToolSource::Loaded(agent_tools),
    )?;
    let smart_home_http = config
        .smart_home()
        .map(|listener| {
            let controller = smart_home_controller
                .clone()
                .ok_or(ChiefDaemonError::SmartHomeGrantProvisioning)?;
            let mut service = compose_smart_home_http_service(
                listener,
                controller.clone(),
                &state_dir,
                Arc::clone(&unix_clock),
            )?;
            if let Some(kek_path) = listener.hue_pairing_kek_path() {
                let vault_dir = config
                    .vault()
                    .storage_path()
                    .resolve(home)
                    .map_err(ChiefDaemonError::Config)?;
                let kek_path = kek_path.resolve(home).map_err(ChiefDaemonError::Config)?;
                service.hue_pairing = Some(configure_hue_pairing_service(
                    controller.clone(),
                    &state_dir,
                    &vault_dir,
                    &kek_path,
                    listener.instance_name(),
                    Arc::clone(&unix_clock),
                )?);
            }
            if let Some(pairing) = listener.onvif_pairing() {
                let vault_dir = config
                    .vault()
                    .storage_path()
                    .resolve(home)
                    .map_err(ChiefDaemonError::Config)?;
                service.onvif_pairing = Some(configure_onvif_pairing_service(
                    controller.clone(),
                    &state_dir,
                    &vault_dir,
                    pairing,
                    home,
                    Arc::clone(&unix_clock),
                )?);
            }
            if let Some(pairing) = listener.axis_pairing() {
                let vault_dir = config
                    .vault()
                    .storage_path()
                    .resolve(home)
                    .map_err(ChiefDaemonError::Config)?;
                service.axis_pairing = Some(configure_axis_pairing_service(
                    controller.clone(),
                    &state_dir,
                    &vault_dir,
                    pairing,
                    home,
                    Arc::clone(&unix_clock),
                )?);
            }
            if let Some(pairing) = listener.zoneminder_pairing() {
                let vault_dir = config
                    .vault()
                    .storage_path()
                    .resolve(home)
                    .map_err(ChiefDaemonError::Config)?;
                service.zoneminder_pairing = Some(configure_zoneminder_pairing_service(
                    controller.clone(),
                    &state_dir,
                    &vault_dir,
                    pairing,
                    home,
                    Arc::clone(&unix_clock),
                )?);
            }
            if let Some(pairing) = listener.reolink_pairing() {
                let vault_dir = config
                    .vault()
                    .storage_path()
                    .resolve(home)
                    .map_err(ChiefDaemonError::Config)?;
                service.reolink_pairing = Some(configure_reolink_pairing_service(
                    controller.clone(),
                    &state_dir,
                    &vault_dir,
                    pairing,
                    home,
                    Arc::clone(&unix_clock),
                )?);
            }
            if let Some(pairing) = listener.synology_pairing() {
                let vault_dir = config
                    .vault()
                    .storage_path()
                    .resolve(home)
                    .map_err(ChiefDaemonError::Config)?;
                service.synology_pairing = Some(configure_synology_pairing_service(
                    controller,
                    &state_dir,
                    &vault_dir,
                    pairing,
                    home,
                    Arc::clone(&unix_clock),
                )?);
            }
            Ok(service)
        })
        .transpose()?;
    let core = OrchestratorCore::with_process_supervisor(
        backend,
        process_config,
        keyring,
        launch_bindings,
        data_plane,
        channel_brokers,
        Arc::new(generate_identity_keypair()),
        clock,
        pacer,
        Box::new(UuidV7SessionIdSource),
        reconcile_config,
        production_wiring_authorizer(config.privilege(), home).map_err(ChiefDaemonError::Policy)?,
    );
    let api = Arc::new(DaemonApi::new(core, bearer));
    let address = BindAddress::Ip(SocketAddr::new(
        config.orchestrator().bind(),
        config.orchestrator().port(),
    ));
    run_platform(address, api, schedule, smart_home_http)
}

/// Give each agent its own channel broker, when `[hosts.broker]` is set
/// (D18S P2.6d-2b).
///
/// The broker's key table is `[data_plane] channel_keys`, slot for slot: a
/// read declaration becomes the receiver private key, a write declaration
/// the signing seed and the channel master key. Nothing here opens a key
/// file. The launcher opens each agent's files as it launches that agent's
/// broker, owner-only or refused, and hands them over by descriptor.
///
/// The binary is verified against its pinned digest here, once, so that a
/// wrong binary stops startup rather than every launch. The launcher checks
/// it again, through the same descriptor it executes, before each launch.
///
/// Without `[hosts.broker]` this returns `None` when no channel key is
/// configured, and refuses (`ChannelKeysNeedBroker`) when one is: since
/// P2.6d-2c the daemon serves no channel operation itself, so a key with no
/// broker to hold it could only fail later, per request. On macOS the
/// broker runs under the Seatbelt shim, which `[hosts.broker]` must pin as
/// well (P2.7b). Elsewhere, off Linux and macOS, a configured broker is
/// refused: there is no verified launch there yet, and running the broker
/// unverified would be the one thing worse than not running it. Together
/// these mean that there `channel_keys` cannot be configured at all yet
/// (the owner's decision for 2c).
///
/// Public so that an end-to-end test composes the brokers exactly as the
/// daemon does.
pub fn compose_channel_brokers(
    config: &ChiefConfig,
    home: &Path,
    backend: Arc<dyn StorageBackend>,
    clock: Arc<dyn MonotonicClock>,
) -> Result<Option<ChannelBrokers>, ChiefDaemonError> {
    let Some(broker) = config.host_broker() else {
        if config.data_plane().channel_keys().is_empty() {
            return Ok(None);
        }
        return Err(ChiefDaemonError::ChannelKeysNeedBroker);
    };
    let executable = broker
        .executable()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let keys = broker_key_files(config, home)?;
    // Checked now as well as before every launch: a layout that would
    // refuse every broker stops the daemon here, with one clear error.
    keys.check_secret_directories()
        .map_err(|_| ChiefDaemonError::BrokerSecretDirectory)?;
    let program = verify_broker_program(broker, &executable, home, &backend)?;
    let metadata: Arc<dyn MessageMetadataSource> =
        Arc::new(SystemMessageMetadataSource::new(clock));
    Ok(Some(ChannelBrokers::new(
        program,
        keys,
        backend,
        metadata,
        RelayConfig::default(),
        config.host_defaults().bootstrap_timeout(),
    )))
}

/// Verify the broker, and on macOS the shim that confines it, against
/// their pinned digests.
///
/// ```text
///   Linux     broker                        the shim pair is not opened
///   macOS     broker + seatbelt_shim        no pair: BrokerShimMissing
///   Windows   broker                        the shim pair is not opened
///                                           (P2.8b-2)
///   other     refused (BrokerUnsupported)
/// ```
#[cfg(target_os = "linux")]
fn verify_broker_program(
    broker: &HostBrokerConfig,
    executable: &Path,
    _home: &Path,
    _storage: &Arc<dyn StorageBackend>,
) -> Result<Arc<BrokerProgram>, ChiefDaemonError> {
    VerifiedExecutable::open(executable, broker.sha256())
        .map(|broker| Arc::new(BrokerProgram::new(broker)))
        .map_err(ChiefDaemonError::BrokerExecutable)
}

/// The daemon's state storage also records the broker's access grants, so
/// what a crash leaves behind is removed by the next run (issue 22162). The
/// launcher is given a ledger over one namespace of it, not the storage.
#[cfg(windows)]
fn verify_broker_program(
    broker: &HostBrokerConfig,
    executable: &Path,
    _home: &Path,
    storage: &Arc<dyn StorageBackend>,
) -> Result<Arc<BrokerProgram>, ChiefDaemonError> {
    VerifiedExecutable::open(executable, broker.sha256())
        .map(|broker| {
            let grants = Arc::new(StorageGrantLedger::new(Arc::clone(storage)));
            Arc::new(BrokerProgram::new(broker, grants))
        })
        .map_err(ChiefDaemonError::BrokerExecutable)
}

#[cfg(target_os = "macos")]
fn verify_broker_program(
    broker: &HostBrokerConfig,
    executable: &Path,
    home: &Path,
    _storage: &Arc<dyn StorageBackend>,
) -> Result<Arc<BrokerProgram>, ChiefDaemonError> {
    let shim = broker
        .seatbelt_shim()
        .ok_or(ChiefDaemonError::BrokerShimMissing)?;
    let shim_path = shim
        .path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let program = VerifiedExecutable::open(executable, broker.sha256())
        .map_err(ChiefDaemonError::BrokerExecutable)?;
    let shim = VerifiedExecutable::open(&shim_path, shim.sha256())
        .map_err(|error| ChiefDaemonError::BrokerShim(Some(error)))?;
    BrokerProgram::new(program, shim)
        .map(Arc::new)
        .map_err(|_| ChiefDaemonError::BrokerShim(None))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn verify_broker_program(
    _broker: &HostBrokerConfig,
    _executable: &Path,
    _home: &Path,
    _storage: &Arc<dyn StorageBackend>,
) -> Result<Arc<BrokerProgram>, ChiefDaemonError> {
    Err(ChiefDaemonError::BrokerUnsupported)
}

/// `[data_plane] channel_keys` as the launcher's key table, paths resolved.
fn broker_key_files(config: &ChiefConfig, home: &Path) -> Result<BrokerKeyFiles, ChiefDaemonError> {
    let mut declarations = Vec::new();
    for key in config.data_plane().channel_keys() {
        let pipeline_id =
            PipelineId::new(key.pipeline_id()).map_err(|_| ChiefDaemonError::BrokerKeys)?;
        let agent_id = ChannelAgentId::new(key.agent_id().as_bytes().to_vec())
            .map_err(|_| ChiefDaemonError::BrokerKeys)?;
        let channel_id = ChannelId(key.channel_id());
        let paths = match key.access() {
            ChannelKeyAccess::Read => {
                vec![(KeyKind::ReceiverPrivateKey, key.receiver_private_key_path())]
            }
            ChannelKeyAccess::Write => vec![
                (
                    KeyKind::OriginatorSigningSeed,
                    key.originator_signing_seed_path(),
                ),
                (KeyKind::ChannelMasterKey, key.channel_master_key_path()),
            ],
        };
        for (kind, path) in paths {
            // The parser fills exactly the paths its access needs.
            let path = path
                .ok_or(ChiefDaemonError::BrokerKeys)?
                .resolve(home)
                .map_err(ChiefDaemonError::Config)?;
            declarations.push(KeyFileDeclaration {
                pipeline_id,
                agent_id: agent_id.clone(),
                channel_id,
                kind,
                path,
            });
        }
    }
    // The vault's secrets too must sit in owner-only directories, which
    // the launcher checks before every broker launch (D18S P2.6d-3): its
    // storage, from the moment it exists, and the directory of its KEK.
    let mut secret_directories = vec![config
        .vault()
        .storage_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?];
    if let Some(kek) = config.vault().kek_path() {
        let kek = kek.resolve(home).map_err(ChiefDaemonError::Config)?;
        if let Some(parent) = kek.parent() {
            secret_directories.push(parent.to_path_buf());
        }
    }
    BrokerKeyFiles::new(declarations)
        .map(|keys| keys.with_secret_directories(secret_directories))
        .map_err(|_| ChiefDaemonError::BrokerKeys)
}

/// Compose the exact production host data plane from validated daemon authority.
///
/// The returned dispatcher reloads durable pipeline authorization for every
/// request. Configured Ollama models and smart-home tool grants provision the
/// model operations used by [`run`]; without them the redacted unavailable
/// service answers. Channel keys play no part: they are the brokers'
/// ([`compose_channel_brokers`], D18S P2.6d-2c).
pub fn compose_host_data_plane(
    config: &ChiefConfig,
    home: &Path,
    backend: Arc<dyn StorageBackend>,
) -> Result<Arc<dyn HostDataPlaneDispatcher>, ChiefDaemonError> {
    let clock = fetch_clock(Arc::new(SystemMonotonicClock::new()));
    compose_host_data_plane_with_fetcher(config, home, backend, NetFetch::production(clock))
}

/// [`compose_host_data_plane`] with the `net.fetch` resolver and transport
/// supplied.
///
/// Everything else is the production composition, and that includes the
/// `net.fetch` pipeline itself. The argument is a `NetFetch`, not an arbitrary
/// fetcher, so authorization against the signed manifest, the public-address
/// check, lease redemption and echo masking all still run. Only DNS and the TLS
/// transport are replaced. That is how an end-to-end test drives a reference
/// agent without reaching the internet.
pub fn compose_host_data_plane_with_fetcher<R, T>(
    config: &ChiefConfig,
    home: &Path,
    backend: Arc<dyn StorageBackend>,
    fetch: NetFetch<R, T>,
) -> Result<Arc<dyn HostDataPlaneDispatcher>, ChiefDaemonError>
where
    R: Resolver + 'static,
    T: Transport + 'static,
{
    let fetcher: Arc<dyn Fetcher> = Arc::new(fetch);
    let needs_controller = !config.data_plane().ollama_models().is_empty()
        || !config.data_plane().smart_home_tool_grants().is_empty();
    let controller = if needs_controller {
        let state_dir = config
            .orchestrator()
            .state_dir()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?;
        Some(
            SmartHomeControllerRuntime::restore(FsStorageBackend::new(state_dir))
                .map_err(ChiefDaemonError::SmartHome)?,
        )
    } else {
        None
    };
    compose_host_data_plane_with_controller(
        config,
        home,
        backend,
        controller,
        Arc::new(SystemUnixTimeClock),
        AgentToolSource::FromConfig(fetcher),
    )
}

fn compose_host_data_plane_with_controller(
    config: &ChiefConfig,
    home: &Path,
    backend: Arc<dyn StorageBackend>,
    controller: Option<SmartHomeControllerRuntime<FsStorageBackend>>,
    unix_clock: Arc<dyn UnixTimeClock>,
    agent_tools: AgentToolSource,
) -> Result<Arc<dyn HostDataPlaneDispatcher>, ChiefDaemonError> {
    let service = compose_data_plane_service_with_controller(
        config,
        home,
        controller,
        unix_clock,
        agent_tools,
    )?;
    Ok(Arc::new(DurableHostDataPlaneDispatcher::new(
        backend, service,
    )))
}

#[cfg(test)]
fn compose_data_plane_service(
    config: &ChiefConfig,
    home: &Path,
) -> Result<Arc<dyn HostDataPlaneService>, ChiefDaemonError> {
    let needs_controller = !config.data_plane().ollama_models().is_empty()
        || !config.data_plane().smart_home_tool_grants().is_empty();
    let controller = if needs_controller {
        let state_dir = config
            .orchestrator()
            .state_dir()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?;
        Some(
            SmartHomeControllerRuntime::restore(FsStorageBackend::new(state_dir))
                .map_err(ChiefDaemonError::SmartHome)?,
        )
    } else {
        None
    };
    compose_data_plane_service_with_controller(
        config,
        home,
        controller,
        Arc::new(SystemUnixTimeClock),
        AgentToolSource::FromConfig(Arc::new(NetFetch::production(fetch_clock(Arc::new(
            SystemMonotonicClock::new(),
        ))))),
    )
}

fn compose_data_plane_service_with_controller(
    config: &ChiefConfig,
    home: &Path,
    controller: Option<SmartHomeControllerRuntime<FsStorageBackend>>,
    unix_clock: Arc<dyn UnixTimeClock>,
    agent_tools: AgentToolSource,
) -> Result<Arc<dyn HostDataPlaneService>, ChiefDaemonError> {
    // Channel keys are not the daemon's (P2.6d-2c): they go to the brokers
    // (`compose_channel_brokers`), and play no part here.
    if config.data_plane().ollama_models().is_empty()
        && config.data_plane().smart_home_tool_grants().is_empty()
    {
        return Ok(Arc::new(UnavailableHostDataPlaneService));
    }
    let models = provision_authorities(config.data_plane())
        .map_err(ChiefDaemonError::Authority)?
        .into_models();
    let controller = controller.ok_or(ChiefDaemonError::SmartHomeGrantProvisioning)?;
    provision_smart_home_tool_grants(
        &controller,
        config.data_plane().smart_home_tool_grants(),
        unix_clock.as_ref(),
    )?;
    if config.data_plane().ollama_models().is_empty() {
        return Ok(Arc::new(AuthorityBackedHostDataPlaneService::new(
            Arc::new(models),
        )));
    }
    let agent_tools = agent_tools.resolve(config, home)?;
    let bridge = production_smart_home_bridge(controller);
    // One bounded pool for every model tool (D18S P2.6d-4). This is the
    // application boundary, so this is where its threads are made.
    let workers: Arc<dyn ToolWorkers> = Arc::new(
        BoundedToolWorkers::spawn(config.data_plane().tool_workers())
            .map_err(|_| ChiefDaemonError::ToolWorkersUnavailable)?,
    );
    // Smart home is now ONE source behind a composite, not the tool surface.
    // The service takes a single `ModelToolDispatcher`, which is what made it
    // the whole surface: there was no way to add a second source without
    // replacing the first. Composing it as a list of one changes no behaviour
    // today and makes adding the second an addition rather than a rewrite.
    //
    // The second source is `net.fetch` and `vault.request_lease` (D18V
    // V-D2). Both sources offer each host only what that host's own signed
    // manifest admits, read through the same keyring.
    let model_tools: Vec<Arc<dyn ModelToolDispatcher>> = vec![
        Arc::new(D18dSmartHomeModelTools::new(
            bridge,
            Arc::clone(&unix_clock),
            Arc::clone(&agent_tools.keyring),
            Arc::clone(&workers),
        )),
        Arc::new(agent_tools::AgentModelTools::new(
            agent_tools.keyring,
            agent_tools.vault,
            agent_tools.fetcher,
            unix_clock,
            workers,
        )),
    ];
    Ok(Arc::new(
        AuthorityBackedHostDataPlaneService::with_model_tools(
            Arc::new(models),
            Arc::new(CompositeModelToolDispatcher::new(model_tools)),
        ),
    ))
}

const PRODUCTION_SMART_HOME_MODEL_TOOLS: &[&str] = &[
    SMART_HOME_LIST_BRIDGES_TOOL_ID,
    SMART_HOME_DISCOVER_TOOL_ID,
    SMART_HOME_LIST_DEVICES_TOOL_ID,
    SMART_HOME_GET_STATE_TOOL_ID,
    SMART_HOME_DESCRIBE_CAPABILITIES_TOOL_ID,
    SMART_HOME_GET_HEALTH_TOOL_ID,
    SMART_HOME_COMMAND_TOOL_ID,
    SMART_HOME_PAIR_BRIDGE_TOOL_ID,
    SMART_HOME_COMPLETE_PAIRING_TOOL_ID,
    SMART_HOME_OBSERVE_SUPERVISION_TOOL_ID,
];

struct SmartHomeHttpService {
    address: SocketAddr,
    app: Arc<WebApp>,
    automation: SmartHomePlatformHttpRuntime,
    hue_discovery: Option<ChiefHueDiscoveryService>,
    hue_pairing: Option<ChiefHuePairingService>,
    onvif_pairing: Option<ChiefOnvifPairingService>,
    axis_pairing: Option<ChiefAxisPairingService>,
    zoneminder_pairing: Option<ChiefZoneMinderPairingService>,
    reolink_pairing: Option<ChiefReolinkPairingService>,
    synology_pairing: Option<ChiefSynologyPairingService>,
}

type ChiefHueDiscoveryState = DiscoveryServiceActorState<
    FsStorageBackend,
    FsStorageBackend,
    UdpMdnsWorkerScanExecutor,
    ChiefHueMdnsRunAdapter,
>;

struct ChiefHueDiscoveryService {
    state: ChiefHueDiscoveryState,
    clock: Arc<dyn UnixTimeClock>,
}

type ChiefHuePairingState =
    HuePairingServiceActorState<HueLanRegistrationTransport, FsStorageBackend, FsStorageBackend>;

struct ChiefHuePairingService {
    state: ChiefHuePairingState,
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    clock: Arc<dyn UnixTimeClock>,
    instance_name: String,
}

type ChiefOnvifPairingState = OnvifPairingServiceActorState<
    OwnerOnlyOnvifCredentialInput,
    NativeOnvifPairingVerifier,
    FsStorageBackend,
    FsStorageBackend,
>;

struct ChiefOnvifPairingService {
    state: ChiefOnvifPairingState,
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    clock: Arc<dyn UnixTimeClock>,
    bridge_id: smart_home_core::BridgeId,
}

type ChiefAxisPairingState = AxisPairingServiceActorState<
    OwnerOnlyAxisCredentialInput,
    NativeAxisPairingVerifier,
    FsStorageBackend,
    FsStorageBackend,
>;

struct ChiefAxisPairingService {
    state: ChiefAxisPairingState,
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    clock: Arc<dyn UnixTimeClock>,
    bridge_id: smart_home_core::BridgeId,
}

type ChiefZoneMinderPairingState = ZoneMinderPairingServiceActorState<
    OwnerOnlyZoneMinderCredentialInput,
    NativeZoneMinderPairingVerifier,
    FsStorageBackend,
    FsStorageBackend,
>;

struct ChiefZoneMinderPairingService {
    state: ChiefZoneMinderPairingState,
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    clock: Arc<dyn UnixTimeClock>,
    bridge_id: smart_home_core::BridgeId,
}

type ChiefReolinkPairingState = ReolinkPairingServiceActorState<
    OwnerOnlyReolinkCredentialInput,
    NativeReolinkPairingVerifier,
    FsStorageBackend,
    FsStorageBackend,
>;

struct ChiefReolinkPairingService {
    state: ChiefReolinkPairingState,
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    clock: Arc<dyn UnixTimeClock>,
    bridge_id: smart_home_core::BridgeId,
}

type ChiefSynologyPairingState = SynologyPairingServiceActorState<
    OwnerOnlySynologyCredentialInput,
    NativeSynologyPairingVerifier,
    FsStorageBackend,
    FsStorageBackend,
>;

struct ChiefSynologyPairingService {
    state: ChiefSynologyPairingState,
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    clock: Arc<dyn UnixTimeClock>,
    bridge_id: smart_home_core::BridgeId,
}

#[derive(Debug, Default)]
struct ChiefHueMdnsRunAdapter;

impl MdnsDiscoveryRunAdapter for ChiefHueMdnsRunAdapter {
    type Error = HueError;

    fn worker_run_from_mdns_scan_report(
        &mut self,
        report: &MdnsWorkerScanReport,
    ) -> Result<smart_home_discovery::DiscoveryWorkerRun, Self::Error> {
        hue_discovery_worker_run_from_mdns_scan_report(report)
    }
}

fn compose_smart_home_http_service(
    config: &SmartHomeListenerConfig,
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<SmartHomeHttpService, ChiefDaemonError> {
    let runtime = compose_smart_home_http_runtime(config, controller.clone(), Arc::clone(&clock))?;
    let hue_discovery = config
        .hue_mdns_interface()
        .map(|interface| {
            let now_ms = clock
                .now_ms()
                .ok_or(ChiefDaemonError::SmartHomeDiscoveryClock)?;
            configure_hue_mdns_discovery(controller, state_dir, interface, now_ms).map(|state| {
                ChiefHueDiscoveryService {
                    state,
                    clock: Arc::clone(&clock),
                }
            })
        })
        .transpose()?;
    Ok(SmartHomeHttpService {
        address: SocketAddr::new(config.bind(), config.port()),
        app: Arc::new(home_assistant_runtime_web_app(runtime.clone())),
        automation: runtime,
        hue_discovery,
        hue_pairing: None,
        onvif_pairing: None,
        axis_pairing: None,
        zoneminder_pairing: None,
        reolink_pairing: None,
        synology_pairing: None,
    })
}

fn configure_hue_pairing_service(
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    vault_dir: &Path,
    kek_path: &Path,
    instance_name: &str,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<ChiefHuePairingService, ChiefDaemonError> {
    let kek = read_owner_only_secret(kek_path, SMART_HOME_PAIRING_KEK_BYTES)
        .map_err(ChiefDaemonError::SmartHomePairingSecret)?;
    let kek: &[u8; SMART_HOME_PAIRING_KEK_BYTES] = kek
        .as_slice()
        .try_into()
        .map_err(|_| ChiefDaemonError::SmartHomePairingSecret(SecretFileError::InvalidLength))?;
    // Read the key before touching the store or the anchor, so a bad
    // KEK file leaves no trace on disk.
    let vault = Arc::new(open_anchored_vault(vault_dir, kek_path)?);
    if vault
        .status()
        .map_err(ChiefDaemonError::SmartHomePairingVault)?
        .initialized
    {
        vault
            .unseal_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomePairingVault)?;
    } else {
        vault
            .init_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomePairingVault)?;
    }
    let state = HuePairingServiceActorState::restore(
        FsStorageBackend::new(state_dir),
        vault,
        controller.clone(),
        HueLanRegistrationTransport::default(),
    )
    .map_err(ChiefDaemonError::SmartHomePairing)?;
    Ok(ChiefHuePairingService {
        state,
        controller,
        clock,
        instance_name: instance_name.to_string(),
    })
}

fn configure_onvif_pairing_service(
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    vault_dir: &Path,
    config: &OnvifPairingConfig,
    home: &Path,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<ChiefOnvifPairingService, ChiefDaemonError> {
    let kek_path = config
        .kek_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let kek = read_owner_only_secret(&kek_path, SMART_HOME_PAIRING_KEK_BYTES)
        .map_err(ChiefDaemonError::SmartHomeOnvifPairingSecret)?;
    let kek: &[u8; SMART_HOME_PAIRING_KEK_BYTES] = kek.as_slice().try_into().map_err(|_| {
        ChiefDaemonError::SmartHomeOnvifPairingSecret(SecretFileError::InvalidLength)
    })?;
    // Read the key before touching the store or the anchor, so a bad
    // KEK file leaves no trace on disk.
    let vault = Arc::new(open_anchored_vault(vault_dir, &kek_path)?);
    if vault
        .status()
        .map_err(ChiefDaemonError::SmartHomeOnvifPairingVault)?
        .initialized
    {
        vault
            .unseal_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeOnvifPairingVault)?;
    } else {
        vault
            .init_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeOnvifPairingVault)?;
    }
    let bridge_id = smart_home_core::BridgeId::new(config.bridge_id()).map_err(|error| {
        ChiefDaemonError::SmartHomeOnvifPairing(OnvifPairingServiceError::InvalidRequest(
            error.to_string(),
        ))
    })?;
    let credential_input = OwnerOnlyOnvifCredentialInput::new(
        bridge_id.clone(),
        config
            .username_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.username_length(),
        config
            .password_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.password_length(),
    );
    let state = OnvifPairingServiceActorState::restore(
        FsStorageBackend::new(state_dir),
        vault,
        controller.clone(),
        credential_input,
        NativeOnvifPairingVerifier,
    )
    .map_err(ChiefDaemonError::SmartHomeOnvifPairing)?;
    Ok(ChiefOnvifPairingService {
        state,
        controller,
        clock,
        bridge_id,
    })
}

fn configure_axis_pairing_service(
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    vault_dir: &Path,
    config: &AxisPairingConfig,
    home: &Path,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<ChiefAxisPairingService, ChiefDaemonError> {
    let kek_path = config
        .kek_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let kek = read_owner_only_secret(&kek_path, SMART_HOME_PAIRING_KEK_BYTES)
        .map_err(ChiefDaemonError::SmartHomeAxisPairingSecret)?;
    let kek: &[u8; SMART_HOME_PAIRING_KEK_BYTES] = kek.as_slice().try_into().map_err(|_| {
        ChiefDaemonError::SmartHomeAxisPairingSecret(SecretFileError::InvalidLength)
    })?;
    // Read the key before touching the store or the anchor, so a bad
    // KEK file leaves no trace on disk.
    let vault = Arc::new(open_anchored_vault(vault_dir, &kek_path)?);
    if vault
        .status()
        .map_err(ChiefDaemonError::SmartHomeAxisPairingVault)?
        .initialized
    {
        vault
            .unseal_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeAxisPairingVault)?;
    } else {
        vault
            .init_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeAxisPairingVault)?;
    }
    let bridge_id = smart_home_core::BridgeId::new(config.bridge_id()).map_err(|error| {
        ChiefDaemonError::SmartHomeAxisPairing(AxisPairingServiceError::InvalidRequest(
            error.to_string(),
        ))
    })?;
    let credential_input = OwnerOnlyAxisCredentialInput::new(
        bridge_id.clone(),
        config
            .username_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.username_length(),
        config
            .password_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.password_length(),
    );
    let state = AxisPairingServiceActorState::restore(
        FsStorageBackend::new(state_dir),
        vault,
        controller.clone(),
        credential_input,
        NativeAxisPairingVerifier,
    )
    .map_err(ChiefDaemonError::SmartHomeAxisPairing)?;
    Ok(ChiefAxisPairingService {
        state,
        controller,
        clock,
        bridge_id,
    })
}

fn configure_zoneminder_pairing_service(
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    vault_dir: &Path,
    config: &ZoneMinderPairingConfig,
    home: &Path,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<ChiefZoneMinderPairingService, ChiefDaemonError> {
    let kek_path = config
        .kek_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let kek = read_owner_only_secret(&kek_path, SMART_HOME_PAIRING_KEK_BYTES)
        .map_err(ChiefDaemonError::SmartHomeZoneMinderPairingSecret)?;
    let kek: &[u8; SMART_HOME_PAIRING_KEK_BYTES] = kek.as_slice().try_into().map_err(|_| {
        ChiefDaemonError::SmartHomeZoneMinderPairingSecret(SecretFileError::InvalidLength)
    })?;
    // Read the key before touching the store or the anchor, so a bad
    // KEK file leaves no trace on disk.
    let vault = Arc::new(open_anchored_vault(vault_dir, &kek_path)?);
    if vault
        .status()
        .map_err(ChiefDaemonError::SmartHomeZoneMinderPairingVault)?
        .initialized
    {
        vault
            .unseal_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeZoneMinderPairingVault)?;
    } else {
        vault
            .init_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeZoneMinderPairingVault)?;
    }
    let bridge_id = smart_home_core::BridgeId::new(config.bridge_id()).map_err(|error| {
        ChiefDaemonError::SmartHomeZoneMinderPairing(ZoneMinderPairingServiceError::InvalidRequest(
            error.to_string(),
        ))
    })?;
    let credential_input = OwnerOnlyZoneMinderCredentialInput::new(
        bridge_id.clone(),
        config
            .username_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.username_length(),
        config
            .password_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.password_length(),
    );
    let state = ZoneMinderPairingServiceActorState::restore(
        FsStorageBackend::new(state_dir),
        vault,
        controller.clone(),
        credential_input,
        NativeZoneMinderPairingVerifier,
    )
    .map_err(ChiefDaemonError::SmartHomeZoneMinderPairing)?;
    Ok(ChiefZoneMinderPairingService {
        state,
        controller,
        clock,
        bridge_id,
    })
}

fn configure_reolink_pairing_service(
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    vault_dir: &Path,
    config: &ReolinkPairingConfig,
    home: &Path,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<ChiefReolinkPairingService, ChiefDaemonError> {
    let kek_path = config
        .kek_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let kek = read_owner_only_secret(&kek_path, SMART_HOME_PAIRING_KEK_BYTES)
        .map_err(ChiefDaemonError::SmartHomeReolinkPairingSecret)?;
    let kek: &[u8; SMART_HOME_PAIRING_KEK_BYTES] = kek.as_slice().try_into().map_err(|_| {
        ChiefDaemonError::SmartHomeReolinkPairingSecret(SecretFileError::InvalidLength)
    })?;
    // Read the key before touching the store or the anchor, so a bad
    // KEK file leaves no trace on disk.
    let vault = Arc::new(open_anchored_vault(vault_dir, &kek_path)?);
    if vault
        .status()
        .map_err(ChiefDaemonError::SmartHomeReolinkPairingVault)?
        .initialized
    {
        vault
            .unseal_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeReolinkPairingVault)?;
    } else {
        vault
            .init_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeReolinkPairingVault)?;
    }
    let bridge_id = smart_home_core::BridgeId::new(config.bridge_id()).map_err(|error| {
        ChiefDaemonError::SmartHomeReolinkPairing(ReolinkPairingServiceError::InvalidRequest(
            error.to_string(),
        ))
    })?;
    let credential_input = OwnerOnlyReolinkCredentialInput::new(
        bridge_id.clone(),
        config
            .username_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.username_length(),
        config
            .password_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.password_length(),
    );
    let target = ReolinkPairingConnectionTarget::new(
        bridge_id.clone(),
        config.canonical_host(),
        config.pinned_address(),
    )
    .map_err(ChiefDaemonError::SmartHomeReolinkPairing)?;
    let state = ReolinkPairingServiceActorState::restore(
        FsStorageBackend::new(state_dir),
        vault,
        controller.clone(),
        credential_input,
        NativeReolinkPairingVerifier::new(target),
    )
    .map_err(ChiefDaemonError::SmartHomeReolinkPairing)?;
    Ok(ChiefReolinkPairingService {
        state,
        controller,
        clock,
        bridge_id,
    })
}

fn configure_synology_pairing_service(
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    vault_dir: &Path,
    config: &SynologyPairingConfig,
    home: &Path,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<ChiefSynologyPairingService, ChiefDaemonError> {
    let kek_path = config
        .kek_path()
        .resolve(home)
        .map_err(ChiefDaemonError::Config)?;
    let kek = read_owner_only_secret(&kek_path, SMART_HOME_PAIRING_KEK_BYTES)
        .map_err(ChiefDaemonError::SmartHomeSynologyPairingSecret)?;
    let kek: &[u8; SMART_HOME_PAIRING_KEK_BYTES] = kek.as_slice().try_into().map_err(|_| {
        ChiefDaemonError::SmartHomeSynologyPairingSecret(SecretFileError::InvalidLength)
    })?;
    // Read the key before touching the store or the anchor, so a bad
    // KEK file leaves no trace on disk.
    let vault = Arc::new(open_anchored_vault(vault_dir, &kek_path)?);
    if vault
        .status()
        .map_err(ChiefDaemonError::SmartHomeSynologyPairingVault)?
        .initialized
    {
        vault
            .unseal_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeSynologyPairingVault)?;
    } else {
        vault
            .init_with_kek(kek)
            .map_err(ChiefDaemonError::SmartHomeSynologyPairingVault)?;
    }
    let bridge_id = smart_home_core::BridgeId::new(config.bridge_id()).map_err(|error| {
        ChiefDaemonError::SmartHomeSynologyPairing(SynologyPairingServiceError::InvalidRequest(
            error.to_string(),
        ))
    })?;
    let credential_input = OwnerOnlySynologyCredentialInput::new(
        bridge_id.clone(),
        config
            .username_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.username_length(),
        config
            .password_path()
            .resolve(home)
            .map_err(ChiefDaemonError::Config)?,
        config.password_length(),
    );
    let target = SynologyPairingConnectionTarget::new(
        bridge_id.clone(),
        config.canonical_host(),
        config.pinned_address(),
    )
    .map_err(ChiefDaemonError::SmartHomeSynologyPairing)?;
    let state = SynologyPairingServiceActorState::restore(
        FsStorageBackend::new(state_dir),
        vault,
        controller.clone(),
        credential_input,
        NativeSynologyPairingVerifier::new(target),
    )
    .map_err(ChiefDaemonError::SmartHomeSynologyPairing)?;
    Ok(ChiefSynologyPairingService {
        state,
        controller,
        clock,
        bridge_id,
    })
}

fn configure_hue_mdns_discovery(
    controller: SmartHomeControllerRuntime<FsStorageBackend>,
    state_dir: &Path,
    interface: &str,
    now_ms: u64,
) -> Result<ChiefHueDiscoveryState, ChiefDaemonError> {
    let mut service = DiscoveryServiceActorState::open(
        controller,
        FsStorageBackend::new(state_dir),
        UdpMdnsWorkerScanExecutor,
        ChiefHueMdnsRunAdapter,
        HUE_MDNS_TTL_MS,
        now_ms,
    )
    .map_err(ChiefDaemonError::SmartHomeDiscovery)?;
    let worker_id = DiscoveryWorkerId::trusted(HUE_MDNS_WORKER_ID);
    let desired = ScheduledDiscoveryWorker::new(
        worker_id.clone(),
        smart_home_core::IntegrationId::trusted(HUE_INTEGRATION_ID),
        DiscoveryWorkerKind::MdnsScan,
        HUE_MDNS_INTERVAL_MS,
        HUE_MDNS_RUN_TIMEOUT_MS,
        now_ms,
    )
    .with_source(DiscoverySource::Mdns)
    .with_network_interface(interface)
    .with_retry_backoff(HUE_MDNS_RETRY_DELAY_MS, HUE_MDNS_INTERVAL_MS, 2)
    .with_metadata(
        MDNS_DISCOVERY_SERVICE_TYPE_METADATA_KEY,
        HUE_MDNS_SERVICE_TYPE,
    );
    let configuration_matches = {
        let runtime = service.runtime_handle();
        let runtime = runtime
            .lock()
            .map_err(|_| ChiefDaemonError::SmartHomeDiscoveryRuntimeUnavailable)?;
        runtime
            .discovery_worker_schedule(&worker_id)
            .is_some_and(|existing| hue_worker_configuration_matches(existing, &desired))
    };
    if !configuration_matches {
        service
            .register_worker(desired, now_ms)
            .map_err(ChiefDaemonError::SmartHomeDiscovery)?;
    }
    Ok(service)
}

fn hue_worker_configuration_matches(
    existing: &ScheduledDiscoveryWorker,
    desired: &ScheduledDiscoveryWorker,
) -> bool {
    existing.integration_id == desired.integration_id
        && existing.kind == desired.kind
        && existing.sources == desired.sources
        && existing.network_interfaces == desired.network_interfaces
        && existing.interval_ms == desired.interval_ms
        && existing.run_timeout_ms == desired.run_timeout_ms
        && existing.retry_delay_ms == desired.retry_delay_ms
        && existing.max_retry_delay_ms == desired.max_retry_delay_ms
        && existing.retry_backoff_multiplier == desired.retry_backoff_multiplier
        && existing.metadata == desired.metadata
}

struct OwnedDiscoveryWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedDiscoveryWorker {
    fn start<S, C, E, A>(
        state: DiscoveryServiceActorState<S, C, E, A>,
        clock: Arc<dyn UnixTimeClock>,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError>
    where
        S: StorageBackend + Send + 'static,
        C: StorageBackend + Send + 'static,
        E: smart_home_discovery::MdnsWorkerScanExecutor + Send + 'static,
        A: MdnsDiscoveryRunAdapter + Send + 'static,
    {
        Self::start_with_interval(
            state,
            clock,
            on_failure,
            Duration::from_millis(DISCOVERY_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval<S, C, E, A>(
        state: DiscoveryServiceActorState<S, C, E, A>,
        clock: Arc<dyn UnixTimeClock>,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError>
    where
        S: StorageBackend + Send + 'static,
        C: StorageBackend + Send + 'static,
        E: smart_home_discovery::MdnsWorkerScanExecutor + Send + 'static,
        A: MdnsDiscoveryRunAdapter + Send + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (startup_sender, startup_receiver) = std::sync::mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("chief-hue-mdns-discovery".to_string())
            .spawn(move || {
                let mut system = ActorSystem::new();
                if let Err(error) =
                    install_discovery_service_actor(&mut system, HUE_MDNS_ACTOR_ID, state)
                {
                    let _ = startup_sender.send(Err(error));
                    return Ok(());
                }
                if startup_sender.send(Ok(())).is_err() {
                    return Ok(());
                }
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let result = drive_discovery_tick(&mut system, clock.as_ref());
                    if let Err(error) = result {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomeDiscoveryWorkerUnavailable)?;
        match startup_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeDiscoveryActor(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeDiscoveryWorkerUnavailable);
            }
        }
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomeDiscoveryWorkerPanicked)?
    }
}

impl Drop for OwnedDiscoveryWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_discovery_tick(
    system: &mut ActorSystem,
    clock: &dyn UnixTimeClock,
) -> Result<(), ChiefDaemonError> {
    let now_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeDiscoveryClock)?;
    let message = DiscoveryServiceTick::new(now_ms, now_ms)
        .and_then(|tick| tick.into_message(HUE_MDNS_TICK_SENDER_ID))
        .map_err(ChiefDaemonError::SmartHomeDiscovery)?;
    system
        .send(HUE_MDNS_ACTOR_ID, message)
        .map_err(ChiefDaemonError::SmartHomeDiscoveryActor)?;
    system
        .process_next(HUE_MDNS_ACTOR_ID)
        .map_err(ChiefDaemonError::SmartHomeDiscoveryActor)?;
    Ok(())
}

struct OwnedAutomationWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedAutomationWorker {
    fn start(
        runtime: SmartHomePlatformHttpRuntime,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError> {
        Self::start_with_interval(
            runtime,
            on_failure,
            Duration::from_millis(AUTOMATION_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval(
        runtime: SmartHomePlatformHttpRuntime,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("chief-smart-home-automation".to_string())
            .spawn(move || {
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(error) = drive_automation_tick(&runtime) {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomeAutomationWorkerUnavailable)?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomeAutomationWorkerPanicked)?
    }
}

impl Drop for OwnedAutomationWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_automation_tick(runtime: &SmartHomePlatformHttpRuntime) -> Result<(), ChiefDaemonError> {
    runtime
        .evaluate_automations(AutomationTriggerInput::Schedule, false)
        .map(|_| ())
        .map_err(|_| ChiefDaemonError::SmartHomeAutomation)
}

struct OwnedHuePairingWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedHuePairingWorker {
    fn start(
        service: ChiefHuePairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError> {
        Self::start_with_interval(
            service,
            on_failure,
            Duration::from_millis(HUE_PAIRING_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval(
        service: ChiefHuePairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (startup_sender, startup_receiver) = std::sync::mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("chief-hue-pairing".to_string())
            .spawn(move || {
                let ChiefHuePairingService {
                    state,
                    controller,
                    clock,
                    instance_name,
                } = service;
                let mut system = ActorSystem::new();
                if let Err(error) =
                    install_hue_pairing_service_actor(&mut system, HUE_PAIRING_ACTOR_ID, state)
                {
                    let _ = startup_sender.send(Err(error));
                    return Ok(());
                }
                if startup_sender.send(Ok(())).is_err() {
                    return Ok(());
                }
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(error) = drive_hue_pairing_tick(
                        &mut system,
                        &controller,
                        clock.as_ref(),
                        &instance_name,
                    ) {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomePairingWorkerUnavailable)?;
        match startup_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomePairingActor(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomePairingWorkerUnavailable);
            }
        }
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomePairingWorkerPanicked)?
    }
}

impl Drop for OwnedHuePairingWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_hue_pairing_tick(
    system: &mut ActorSystem,
    controller: &SmartHomeControllerRuntime<FsStorageBackend>,
    clock: &dyn UnixTimeClock,
    instance_name: &str,
) -> Result<(), ChiefDaemonError> {
    let now_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomePairingClock)?;
    let restored = controller
        .durable_snapshot()
        .map_err(HuePairingServiceError::from)
        .map_err(ChiefDaemonError::SmartHomePairing)?
        .ok_or(ChiefDaemonError::SmartHomePairing(
            HuePairingServiceError::MissingDurableRuntime,
        ))?;
    let query = RuntimePairingSessionQuery::new()
        .for_integration(smart_home_core::IntegrationId::trusted(HUE_INTEGRATION_ID))
        .with_status(PairingSessionStatus::PendingUserPresence);
    let Some(session) = restored
        .runtime
        .query_pairing_sessions(&query)
        .into_iter()
        .find(|session| !session.is_expired_at(now_ms))
    else {
        return Ok(());
    };
    let request = HuePairingRequest::new(
        session.session_id.clone(),
        session.requested_by.clone(),
        restored.revision,
        HUE_PAIRING_APP_NAME,
        instance_name,
        now_ms,
    )
    .map_err(ChiefDaemonError::SmartHomePairing)?;
    let message = request
        .into_message(HUE_PAIRING_SENDER_ID)
        .map_err(ChiefDaemonError::SmartHomePairing)?;
    system
        .send(HUE_PAIRING_ACTOR_ID, message)
        .map_err(ChiefDaemonError::SmartHomePairingActor)?;
    system
        .process_next(HUE_PAIRING_ACTOR_ID)
        .map_err(ChiefDaemonError::SmartHomePairingActor)?;
    Ok(())
}

struct OwnedOnvifPairingWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedOnvifPairingWorker {
    fn start(
        service: ChiefOnvifPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError> {
        Self::start_with_interval(
            service,
            on_failure,
            Duration::from_millis(ONVIF_PAIRING_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval(
        service: ChiefOnvifPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (startup_sender, startup_receiver) = std::sync::mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("chief-onvif-pairing".to_string())
            .spawn(move || {
                let ChiefOnvifPairingService {
                    state,
                    controller,
                    clock,
                    bridge_id,
                } = service;
                let mut system = ActorSystem::new();
                if let Err(error) =
                    install_onvif_pairing_service_actor(&mut system, ONVIF_PAIRING_ACTOR_ID, state)
                {
                    let _ = startup_sender.send(Err(error));
                    return Ok(());
                }
                if startup_sender.send(Ok(())).is_err() {
                    return Ok(());
                }
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(error) = drive_onvif_pairing_tick(
                        &mut system,
                        &controller,
                        clock.as_ref(),
                        &bridge_id,
                    ) {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomeOnvifPairingWorkerUnavailable)?;
        match startup_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeOnvifPairingActor(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeOnvifPairingWorkerUnavailable);
            }
        }
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomeOnvifPairingWorkerPanicked)?
    }
}

impl Drop for OwnedOnvifPairingWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_onvif_pairing_tick(
    system: &mut ActorSystem,
    controller: &SmartHomeControllerRuntime<FsStorageBackend>,
    clock: &dyn UnixTimeClock,
    bridge_id: &smart_home_core::BridgeId,
) -> Result<(), ChiefDaemonError> {
    let now_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeOnvifPairingClock)?;
    let restored = controller
        .durable_snapshot()
        .map_err(OnvifPairingServiceError::from)
        .map_err(ChiefDaemonError::SmartHomeOnvifPairing)?
        .ok_or(ChiefDaemonError::SmartHomeOnvifPairing(
            OnvifPairingServiceError::MissingDurableRuntime,
        ))?;
    let query = RuntimePairingSessionQuery::new()
        .for_integration(smart_home_core::IntegrationId::trusted(
            ONVIF_INTEGRATION_ID,
        ))
        .with_status(PairingSessionStatus::PendingUserPresence);
    let Some(session) = restored
        .runtime
        .query_pairing_sessions(&query)
        .into_iter()
        .find(|session| session.bridge_id == *bridge_id && !session.is_expired_at(now_ms))
    else {
        return Ok(());
    };
    let request = OnvifPairingRequest::new(
        session.session_id.clone(),
        session.requested_by.clone(),
        restored.revision,
        now_ms,
    );
    let message = request
        .into_message(ONVIF_PAIRING_SENDER_ID)
        .map_err(ChiefDaemonError::SmartHomeOnvifPairing)?;
    system
        .send(ONVIF_PAIRING_ACTOR_ID, message)
        .map_err(ChiefDaemonError::SmartHomeOnvifPairingActor)?;
    system
        .process_next(ONVIF_PAIRING_ACTOR_ID)
        .map_err(ChiefDaemonError::SmartHomeOnvifPairingActor)?;
    Ok(())
}

struct OwnedAxisPairingWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedAxisPairingWorker {
    fn start(
        service: ChiefAxisPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError> {
        Self::start_with_interval(
            service,
            on_failure,
            Duration::from_millis(AXIS_PAIRING_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval(
        service: ChiefAxisPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (startup_sender, startup_receiver) = std::sync::mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("chief-axis-pairing".to_string())
            .spawn(move || {
                let ChiefAxisPairingService {
                    state,
                    controller,
                    clock,
                    bridge_id,
                } = service;
                let mut system = ActorSystem::new();
                if let Err(error) =
                    install_axis_pairing_service_actor(&mut system, AXIS_PAIRING_ACTOR_ID, state)
                {
                    let _ = startup_sender.send(Err(error));
                    return Ok(());
                }
                if startup_sender.send(Ok(())).is_err() {
                    return Ok(());
                }
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(error) = drive_axis_pairing_tick(
                        &mut system,
                        &controller,
                        clock.as_ref(),
                        &bridge_id,
                    ) {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomeAxisPairingWorkerUnavailable)?;
        match startup_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeAxisPairingActor(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeAxisPairingWorkerUnavailable);
            }
        }
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomeAxisPairingWorkerPanicked)?
    }
}

impl Drop for OwnedAxisPairingWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_axis_pairing_tick(
    system: &mut ActorSystem,
    controller: &SmartHomeControllerRuntime<FsStorageBackend>,
    clock: &dyn UnixTimeClock,
    bridge_id: &smart_home_core::BridgeId,
) -> Result<(), ChiefDaemonError> {
    let now_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeAxisPairingClock)?;
    let restored = controller
        .durable_snapshot()
        .map_err(AxisPairingServiceError::from)
        .map_err(ChiefDaemonError::SmartHomeAxisPairing)?
        .ok_or(ChiefDaemonError::SmartHomeAxisPairing(
            AxisPairingServiceError::MissingDurableRuntime,
        ))?;
    let query = RuntimePairingSessionQuery::new()
        .for_integration(smart_home_core::IntegrationId::trusted(AXIS_INTEGRATION_ID))
        .with_status(PairingSessionStatus::PendingUserPresence);
    let Some(session) = restored
        .runtime
        .query_pairing_sessions(&query)
        .into_iter()
        .find(|session| session.bridge_id == *bridge_id && !session.is_expired_at(now_ms))
    else {
        return Ok(());
    };
    let request = AxisPairingRequest::new(
        session.session_id.clone(),
        session.requested_by.clone(),
        restored.revision,
        now_ms,
    );
    let message = request
        .into_message(AXIS_PAIRING_SENDER_ID)
        .map_err(ChiefDaemonError::SmartHomeAxisPairing)?;
    system
        .send(AXIS_PAIRING_ACTOR_ID, message)
        .map_err(ChiefDaemonError::SmartHomeAxisPairingActor)?;
    system
        .process_next(AXIS_PAIRING_ACTOR_ID)
        .map_err(ChiefDaemonError::SmartHomeAxisPairingActor)?;
    Ok(())
}

struct OwnedZoneMinderPairingWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedZoneMinderPairingWorker {
    fn start(
        service: ChiefZoneMinderPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError> {
        Self::start_with_interval(
            service,
            on_failure,
            Duration::from_millis(ZONEMINDER_PAIRING_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval(
        service: ChiefZoneMinderPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (startup_sender, startup_receiver) = std::sync::mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("chief-zoneminder-pairing".to_string())
            .spawn(move || {
                let ChiefZoneMinderPairingService {
                    state,
                    controller,
                    clock,
                    bridge_id,
                } = service;
                let mut system = ActorSystem::new();
                if let Err(error) = install_zoneminder_pairing_service_actor(
                    &mut system,
                    ZONEMINDER_PAIRING_ACTOR_ID,
                    state,
                ) {
                    let _ = startup_sender.send(Err(error));
                    return Ok(());
                }
                if startup_sender.send(Ok(())).is_err() {
                    return Ok(());
                }
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(error) = drive_zoneminder_pairing_tick(
                        &mut system,
                        &controller,
                        clock.as_ref(),
                        &bridge_id,
                    ) {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomeZoneMinderPairingWorkerUnavailable)?;
        match startup_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeZoneMinderPairingActor(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeZoneMinderPairingWorkerUnavailable);
            }
        }
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomeZoneMinderPairingWorkerPanicked)?
    }
}

impl Drop for OwnedZoneMinderPairingWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_zoneminder_pairing_tick(
    system: &mut ActorSystem,
    controller: &SmartHomeControllerRuntime<FsStorageBackend>,
    clock: &dyn UnixTimeClock,
    bridge_id: &smart_home_core::BridgeId,
) -> Result<(), ChiefDaemonError> {
    let now_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeZoneMinderPairingClock)?;
    let restored = controller
        .durable_snapshot()
        .map_err(ZoneMinderPairingServiceError::from)
        .map_err(ChiefDaemonError::SmartHomeZoneMinderPairing)?
        .ok_or(ChiefDaemonError::SmartHomeZoneMinderPairing(
            ZoneMinderPairingServiceError::MissingDurableRuntime,
        ))?;
    let query = RuntimePairingSessionQuery::new()
        .for_integration(smart_home_core::IntegrationId::trusted(
            ZONEMINDER_INTEGRATION_ID,
        ))
        .with_status(PairingSessionStatus::PendingUserPresence);
    let Some(session) = restored
        .runtime
        .query_pairing_sessions(&query)
        .into_iter()
        .find(|session| session.bridge_id == *bridge_id && !session.is_expired_at(now_ms))
    else {
        return Ok(());
    };
    let request = ZoneMinderPairingRequest::new(
        session.session_id.clone(),
        session.requested_by.clone(),
        restored.revision,
        now_ms,
    );
    let message = request
        .into_message(ZONEMINDER_PAIRING_SENDER_ID)
        .map_err(ChiefDaemonError::SmartHomeZoneMinderPairing)?;
    system
        .send(ZONEMINDER_PAIRING_ACTOR_ID, message)
        .map_err(ChiefDaemonError::SmartHomeZoneMinderPairingActor)?;
    system
        .process_next(ZONEMINDER_PAIRING_ACTOR_ID)
        .map_err(ChiefDaemonError::SmartHomeZoneMinderPairingActor)?;
    Ok(())
}

struct OwnedReolinkPairingWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedReolinkPairingWorker {
    fn start(
        service: ChiefReolinkPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError> {
        Self::start_with_interval(
            service,
            on_failure,
            Duration::from_millis(REOLINK_PAIRING_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval(
        service: ChiefReolinkPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (startup_sender, startup_receiver) = std::sync::mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("chief-reolink-pairing".to_string())
            .spawn(move || {
                let ChiefReolinkPairingService {
                    state,
                    controller,
                    clock,
                    bridge_id,
                } = service;
                let mut system = ActorSystem::new();
                if let Err(error) = install_reolink_pairing_service_actor(
                    &mut system,
                    REOLINK_PAIRING_ACTOR_ID,
                    state,
                ) {
                    let _ = startup_sender.send(Err(error));
                    return Ok(());
                }
                if startup_sender.send(Ok(())).is_err() {
                    return Ok(());
                }
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(error) = drive_reolink_pairing_tick(
                        &mut system,
                        &controller,
                        clock.as_ref(),
                        &bridge_id,
                    ) {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomeReolinkPairingWorkerUnavailable)?;
        match startup_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeReolinkPairingActor(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeReolinkPairingWorkerUnavailable);
            }
        }
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomeReolinkPairingWorkerPanicked)?
    }
}

impl Drop for OwnedReolinkPairingWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_reolink_pairing_tick(
    system: &mut ActorSystem,
    controller: &SmartHomeControllerRuntime<FsStorageBackend>,
    clock: &dyn UnixTimeClock,
    bridge_id: &smart_home_core::BridgeId,
) -> Result<(), ChiefDaemonError> {
    let now_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeReolinkPairingClock)?;
    let restored = controller
        .durable_snapshot()
        .map_err(ReolinkPairingServiceError::from)
        .map_err(ChiefDaemonError::SmartHomeReolinkPairing)?
        .ok_or(ChiefDaemonError::SmartHomeReolinkPairing(
            ReolinkPairingServiceError::MissingDurableRuntime,
        ))?;
    let query = RuntimePairingSessionQuery::new()
        .for_integration(smart_home_core::IntegrationId::trusted(
            REOLINK_INTEGRATION_ID,
        ))
        .with_status(PairingSessionStatus::PendingUserPresence);
    let Some(session) = restored
        .runtime
        .query_pairing_sessions(&query)
        .into_iter()
        .find(|session| session.bridge_id == *bridge_id && !session.is_expired_at(now_ms))
    else {
        return Ok(());
    };
    let message = ReolinkPairingRequest::new(
        session.session_id.clone(),
        session.requested_by.clone(),
        restored.revision,
        now_ms,
    )
    .into_message(REOLINK_PAIRING_SENDER_ID)
    .map_err(ChiefDaemonError::SmartHomeReolinkPairing)?;
    system
        .send(REOLINK_PAIRING_ACTOR_ID, message)
        .map_err(ChiefDaemonError::SmartHomeReolinkPairingActor)?;
    system
        .process_next(REOLINK_PAIRING_ACTOR_ID)
        .map_err(ChiefDaemonError::SmartHomeReolinkPairingActor)?;
    Ok(())
}

struct OwnedSynologyPairingWorker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), ChiefDaemonError>>>,
}

impl OwnedSynologyPairingWorker {
    fn start(
        service: ChiefSynologyPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ChiefDaemonError> {
        Self::start_with_interval(
            service,
            on_failure,
            Duration::from_millis(SYNOLOGY_PAIRING_TICK_INTERVAL_MS),
        )
    }

    fn start_with_interval(
        service: ChiefSynologyPairingService,
        on_failure: Arc<dyn Fn() + Send + Sync>,
        tick_interval: Duration,
    ) -> Result<Self, ChiefDaemonError> {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (startup_sender, startup_receiver) = std::sync::mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("chief-synology-pairing".to_string())
            .spawn(move || {
                let ChiefSynologyPairingService {
                    state,
                    controller,
                    clock,
                    bridge_id,
                } = service;
                let mut system = ActorSystem::new();
                if let Err(error) = install_synology_pairing_service_actor(
                    &mut system,
                    SYNOLOGY_PAIRING_ACTOR_ID,
                    state,
                ) {
                    let _ = startup_sender.send(Err(error));
                    return Ok(());
                }
                if startup_sender.send(Ok(())).is_err() {
                    return Ok(());
                }
                while !worker_stop.load(Ordering::Acquire) {
                    thread::park_timeout(tick_interval);
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Err(error) = drive_synology_pairing_tick(
                        &mut system,
                        &controller,
                        clock.as_ref(),
                        &bridge_id,
                    ) {
                        on_failure();
                        return Err(error);
                    }
                }
                Ok(())
            })
            .map_err(|_| ChiefDaemonError::SmartHomeSynologyPairingWorkerUnavailable)?;
        match startup_receiver.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeSynologyPairingActor(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(ChiefDaemonError::SmartHomeSynologyPairingWorkerUnavailable);
            }
        }
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    fn stop_and_join(&mut self) -> Result<(), ChiefDaemonError> {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        thread.thread().unpark();
        thread
            .join()
            .map_err(|_| ChiefDaemonError::SmartHomeSynologyPairingWorkerPanicked)?
    }
}

impl Drop for OwnedSynologyPairingWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join();
    }
}

fn drive_synology_pairing_tick(
    system: &mut ActorSystem,
    controller: &SmartHomeControllerRuntime<FsStorageBackend>,
    clock: &dyn UnixTimeClock,
    bridge_id: &smart_home_core::BridgeId,
) -> Result<(), ChiefDaemonError> {
    let now_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeSynologyPairingClock)?;
    let restored = controller
        .durable_snapshot()
        .map_err(SynologyPairingServiceError::from)
        .map_err(ChiefDaemonError::SmartHomeSynologyPairing)?
        .ok_or(ChiefDaemonError::SmartHomeSynologyPairing(
            SynologyPairingServiceError::MissingDurableRuntime,
        ))?;
    let query = RuntimePairingSessionQuery::new()
        .for_integration(smart_home_core::IntegrationId::trusted(
            SYNOLOGY_INTEGRATION_ID,
        ))
        .with_status(PairingSessionStatus::PendingUserPresence);
    let Some(session) = restored
        .runtime
        .query_pairing_sessions(&query)
        .into_iter()
        .find(|session| session.bridge_id == *bridge_id && !session.is_expired_at(now_ms))
    else {
        return Ok(());
    };
    let message = SynologyPairingRequest::new(
        session.session_id.clone(),
        session.requested_by.clone(),
        restored.revision,
        now_ms,
    )
    .into_message(SYNOLOGY_PAIRING_SENDER_ID)
    .map_err(ChiefDaemonError::SmartHomeSynologyPairing)?;
    system
        .send(SYNOLOGY_PAIRING_ACTOR_ID, message)
        .map_err(ChiefDaemonError::SmartHomeSynologyPairingActor)?;
    system
        .process_next(SYNOLOGY_PAIRING_ACTOR_ID)
        .map_err(ChiefDaemonError::SmartHomeSynologyPairingActor)?;
    Ok(())
}

fn compose_smart_home_http_runtime<B: StorageBackend + 'static>(
    config: &SmartHomeListenerConfig,
    controller: SmartHomeControllerRuntime<B>,
    clock: Arc<dyn UnixTimeClock>,
) -> Result<SmartHomePlatformHttpRuntime, ChiefDaemonError> {
    provision_smart_home_http_grant(&controller, clock.as_ref())?;
    let request_clock = Arc::clone(&clock);
    let runtime = SmartHomePlatformHttpRuntime::from_shared_runtime(
        controller.runtime_handle(),
        SmartHomePlatformHttpConfig::new(config.instance_name()),
    )
    .with_principal_id(SmartHomeAgentId::trusted(SMART_HOME_HTTP_PRINCIPAL_ID))
    .with_fallible_clock(move || request_clock.now_ms())
    .with_automation_runtime(controller.automation_runtime_handle())
    .with_mutation_persistence(controller.runtime_persistence_adapter())
    .with_automation_persistence(controller.automation_persistence_adapter());
    Ok(runtime)
}

fn provision_smart_home_http_grant<B: StorageBackend>(
    controller: &SmartHomeControllerRuntime<B>,
    clock: &dyn UnixTimeClock,
) -> Result<(), ChiefDaemonError> {
    let saved_at_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeGrantProvisioning)?;
    let grant_id = CapabilityGrantId::trusted(SMART_HOME_HTTP_GRANT_ID);
    let runtime = controller.runtime_handle();
    let existing = runtime
        .lock()
        .map_err(|_| ChiefDaemonError::SmartHomeGrantProvisioning)?
        .registry()
        .capability_grant(&grant_id)
        .cloned();
    if let Some(grant) = existing {
        let compatible = grant.principal_id
            == SmartHomeAgentId::trusted(SMART_HOME_HTTP_PRINCIPAL_ID)
            && grant.scope == CapabilityGrantScope::AllSmartHome
            && grant.max_tier == PrivilegeTier::HighRisk
            && grant.expires_at_ms.is_none()
            && grant.status == CapabilityGrantStatus::Active
            && grant.metadata.is_empty()
            && grant.granted_at_ms <= saved_at_ms;
        return compatible
            .then_some(())
            .ok_or(ChiefDaemonError::SmartHomeGrantProvisioning);
    }
    let grant = CapabilityGrant::for_all_smart_home(
        grant_id,
        SmartHomeAgentId::trusted(SMART_HOME_HTTP_PRINCIPAL_ID),
        PrivilegeTier::HighRisk,
        "chief-daemon",
        saved_at_ms,
    );
    controller
        .transaction(saved_at_ms, move |runtime, _| {
            runtime.registry_mut().upsert_capability_grant(grant);
            Ok::<(), Infallible>(())
        })
        .map_err(|_| ChiefDaemonError::SmartHomeGrantProvisioning)?;
    Ok(())
}

/// The model-facing smart-home bridge as the daemon assembles it.
///
/// Tools declared `Tier2` or above (`pair_bridge`, `complete_pairing`) need a
/// human approval grant. The daemon has no synchronous approval surface to
/// hand the bridge: the notification, biometric and hardware-key approval
/// crates verify an out-of-band answer to a challenge, and nothing here can
/// wait on one inside a model-tool call. So the provider wired is explicit
/// deny-all, and those tools fail with `ToolApprovalRequired` until a real
/// provider replaces it at this boundary.
fn production_smart_home_bridge<B: StorageBackend + 'static>(
    controller: SmartHomeControllerRuntime<B>,
) -> SmartHomeToolBridge<B> {
    SmartHomeToolBridge::new(
        controller,
        SmartHomeAgentId::trusted("chief-daemon-model-tools"),
    )
    .with_approval_provider(Arc::new(DenyAllToolApprovals))
}

/// The smart-home model-tool source.
///
/// Running a tool here needs **both** of two independent authorities:
///
/// ```text
///   signed manifest (the agent asked)  ──┐
///                                        ├─ AND ─▶ tier approval ─▶ run
///   operator grant (the owner allowed) ──┘
/// ```
///
/// A grant alone used to be enough, and grants are keyed by host *name*, so a
/// grant meant for one agent reached any package later registered under that
/// name (#22148). The manifest is checked first, both when tools are listed
/// and when one is executed: listing keeps an undeclared tool out of the
/// model's view, and the execute check holds even for a caller that never
/// listed, or that invents a tool name.
struct D18dSmartHomeModelTools<B> {
    bridge: SmartHomeToolBridge<B>,
    clock: Arc<dyn UnixTimeClock>,
    manifests: agent_tools::ManifestAdmission,
    /// Where a call runs, so that its deadline holds.
    workers: Arc<dyn ToolWorkers>,
    /// The production definitions, built once.
    ///
    /// `smart_home_tool_definition` builds the whole 322-entry catalog and
    /// linear-scans it, so doing that per tool per call cost about 17ms on
    /// `ListModelTools`, and on `ExecuteTool`, a path whose rate a child
    /// controls. Which of these a host sees is decided per host, from the
    /// manifest; only the constants are memoized here.
    catalog: OnceLock<Vec<(ToolDefinition, ModelToolDefinition)>>,
}

impl<B> D18dSmartHomeModelTools<B> {
    fn new(
        bridge: SmartHomeToolBridge<B>,
        clock: Arc<dyn UnixTimeClock>,
        keyring: Arc<PackageKeyring>,
        workers: Arc<dyn ToolWorkers>,
    ) -> Self {
        Self {
            bridge,
            clock,
            workers,
            manifests: agent_tools::ManifestAdmission::new(keyring),
            catalog: OnceLock::new(),
        }
    }

    fn catalog(&self) -> Result<&[(ToolDefinition, ModelToolDefinition)], DataPlaneFailure> {
        if let Some(catalog) = self.catalog.get() {
            return Ok(catalog);
        }
        let catalog = PRODUCTION_SMART_HOME_MODEL_TOOLS
            .iter()
            .map(|tool_id| {
                let definition =
                    smart_home_tool_definition(tool_id).ok_or(DataPlaneFailure::Internal)?;
                let input_schema_json = serialize_json(&definition.input_json_schema())
                    .map_err(|_| DataPlaneFailure::Internal)?;
                let offered = ModelToolDefinition {
                    name: definition.tool_id.clone(),
                    description: definition.description.clone(),
                    input_schema: serde_json::from_str(&input_schema_json)
                        .map_err(|_| DataPlaneFailure::Internal)?,
                };
                Ok((definition, offered))
            })
            .collect::<Result<Vec<_>, DataPlaneFailure>>()?;
        // A racing thread may win the init; both computed the same set from
        // constants, so either is correct.
        Ok(self.catalog.get_or_init(|| catalog))
    }

    /// The tools this host's signed manifest admits.
    fn admitted(
        &self,
        binding: &chief_of_staff_pipeline_bindings::HostPipelineBinding,
    ) -> Result<Arc<BTreeSet<String>>, DataPlaneFailure> {
        let candidates = self.catalog()?.iter().map(|(definition, _)| definition);
        self.manifests.admitted(binding, candidates)
    }
}

trait UnixTimeClock: Send + Sync {
    fn now_ms(&self) -> Option<u64>;
}

struct SystemUnixTimeClock;

impl UnixTimeClock for SystemUnixTimeClock {
    fn now_ms(&self) -> Option<u64> {
        let milliseconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis();
        u64::try_from(milliseconds).ok()
    }
}

fn provision_smart_home_tool_grants<B: StorageBackend>(
    controller: &SmartHomeControllerRuntime<B>,
    declarations: &[SmartHomeToolGrantConfig],
    clock: &dyn UnixTimeClock,
) -> Result<(), ChiefDaemonError> {
    if declarations.is_empty() {
        return Ok(());
    }
    let grants = declarations
        .iter()
        .map(configured_smart_home_tool_grant)
        .collect::<Result<Vec<_>, _>>()?;
    let saved_at_ms = clock
        .now_ms()
        .ok_or(ChiefDaemonError::SmartHomeGrantProvisioning)?;
    if grants.iter().any(|grant| grant.granted_at_ms > saved_at_ms) {
        return Err(ChiefDaemonError::SmartHomeGrantProvisioning);
    }
    let runtime = controller.runtime_handle();
    let already_current = {
        let runtime = runtime
            .lock()
            .map_err(|_| ChiefDaemonError::SmartHomeGrantProvisioning)?;
        grants
            .iter()
            .all(|grant| runtime.registry().capability_grant(&grant.grant_id) == Some(grant))
    };
    if already_current {
        return Ok(());
    }
    controller
        .transaction(saved_at_ms, move |runtime, _| {
            for grant in grants {
                runtime.registry_mut().upsert_capability_grant(grant);
            }
            Ok::<(), Infallible>(())
        })
        .map_err(|_| ChiefDaemonError::SmartHomeGrantProvisioning)?;
    Ok(())
}

fn configured_smart_home_tool_grant(
    declaration: &SmartHomeToolGrantConfig,
) -> Result<CapabilityGrant, ChiefDaemonError> {
    let tool = production_smart_home_tool(declaration.tool_id())
        .ok_or(ChiefDaemonError::SmartHomeGrantProvisioning)?;
    let mut grant = CapabilityGrant::for_tool(
        CapabilityGrantId::trusted(declaration.grant_id()),
        SmartHomeAgentId::trusted(declaration.principal_id()),
        tool,
        declaration.granted_by(),
        declaration.granted_at_ms(),
    );
    if let Some(expires_at_ms) = declaration.expires_at_ms() {
        grant = grant.with_expiry(expires_at_ms);
    }
    grant = grant.with_status(match declaration.status() {
        SmartHomeToolGrantStatus::Pending => CapabilityGrantStatus::Pending,
        SmartHomeToolGrantStatus::Active => CapabilityGrantStatus::Active,
        SmartHomeToolGrantStatus::Revoked => CapabilityGrantStatus::Revoked,
    });
    Ok(grant)
}

fn production_smart_home_tool(tool_id: &str) -> Option<SmartHomeTool> {
    match tool_id {
        SMART_HOME_LIST_BRIDGES_TOOL_ID => Some(SmartHomeTool::ListBridges),
        SMART_HOME_DISCOVER_TOOL_ID => Some(SmartHomeTool::Discover),
        SMART_HOME_LIST_DEVICES_TOOL_ID => Some(SmartHomeTool::ListDevices),
        SMART_HOME_GET_STATE_TOOL_ID => Some(SmartHomeTool::GetState),
        SMART_HOME_DESCRIBE_CAPABILITIES_TOOL_ID => Some(SmartHomeTool::DescribeCapabilities),
        SMART_HOME_GET_HEALTH_TOOL_ID => Some(SmartHomeTool::GetHealth),
        SMART_HOME_COMMAND_TOOL_ID => Some(SmartHomeTool::Command),
        SMART_HOME_PAIR_BRIDGE_TOOL_ID => Some(SmartHomeTool::PairBridge),
        SMART_HOME_COMPLETE_PAIRING_TOOL_ID => Some(SmartHomeTool::CompletePairing),
        SMART_HOME_OBSERVE_SUPERVISION_TOOL_ID => Some(SmartHomeTool::ObserveSupervision),
        _ => None,
    }
}

impl<B: StorageBackend + 'static> ModelToolDispatcher for D18dSmartHomeModelTools<B> {
    fn definitions(
        &self,
        binding: &chief_of_staff_pipeline_bindings::HostPipelineBinding,
    ) -> Result<Vec<ModelToolDefinition>, DataPlaneFailure> {
        let admitted = self.admitted(binding)?;
        Ok(self
            .catalog()?
            .iter()
            .filter(|(definition, _)| admitted.contains(&definition.tool_id))
            .map(|(_, offered)| offered.clone())
            .collect())
    }

    fn execute(
        &self,
        binding: &chief_of_staff_pipeline_bindings::HostPipelineBinding,
        call: &ModelToolCall,
    ) -> Result<ModelToolResult, DataPlaneFailure> {
        // Checked again here, not inferred from what was listed, and before
        // the clock, the grant lookup, the approval and the tool itself. The
        // admitted set holds production tool ids only, so this one test also
        // refuses every other name.
        if !self.admitted(binding)?.contains(&call.name) {
            return Err(DataPlaneFailure::Unauthorized);
        }
        let arguments_json =
            serde_json::to_string(&call.arguments).map_err(|_| DataPlaneFailure::InvalidRequest)?;
        let arguments =
            parse_json(&arguments_json).map_err(|_| DataPlaneFailure::InvalidRequest)?;
        let definition = self
            .catalog()?
            .iter()
            .map(|(definition, _)| definition)
            .find(|definition| definition.tool_id == call.name)
            .ok_or(DataPlaneFailure::Unauthorized)?;
        let requested_at = self.clock.now_ms().ok_or(DataPlaneFailure::Internal)?;
        let request = ToolInvocationRequest {
            call_id: call.call_id.clone(),
            tool_id: call.name.clone(),
            arguments,
            requested_by: RequestedBy::Agent,
            session_id: None,
            job_id: None,
            agent_id: Some(binding.registration().host_name().as_str().to_string()),
            user_id: None,
            requested_at,
            deadline_at: Some(deadline_at(requested_at, definition)),
            idempotency_key: None,
        };
        let bridge = self.bridge.clone();
        let result = run_until_deadline(self.workers.as_ref(), &request, move |request| {
            bridge
                .invoke_for_agent(request)
                .map_err(|_| DataPlaneFailure::Internal)
        })?;
        let (output, is_error) = if result.ok {
            (result.output.unwrap_or(JsonValue::Null), false)
        } else {
            let error = result.error.ok_or(DataPlaneFailure::Internal)?;
            (
                JsonValue::Object(vec![
                    (
                        "kind".to_string(),
                        JsonValue::String(error.kind.to_string()),
                    ),
                    ("message".to_string(), JsonValue::String(error.message)),
                    ("details".to_string(), error.details),
                ]),
                true,
            )
        };
        let output_json = serialize_json(&output).map_err(|_| DataPlaneFailure::Internal)?;
        Ok(ModelToolResult {
            call: call.clone(),
            output: serde_json::from_str(&output_json).map_err(|_| DataPlaneFailure::Internal)?,
            is_error,
        })
    }
}

struct SystemMessageMetadataSource {
    clock: Arc<dyn MonotonicClock>,
}

impl SystemMessageMetadataSource {
    fn new(clock: Arc<dyn MonotonicClock>) -> Self {
        Self { clock }
    }
}

impl MessageMetadataSource for SystemMessageMetadataSource {
    fn next_metadata(&self) -> Result<MessageMetadata, MessageMetadataError> {
        let uuid = coding_adventures_uuid::v7()
            .map_err(|_| MessageMetadataError::new("message identity unavailable"))?;
        let message_id = MessageId::from_uuid_v7(uuid.bytes())
            .map_err(|_| MessageMetadataError::new("message identity invalid"))?;
        Ok(MessageMetadata {
            message_id,
            timestamp_ns: self.clock.now_ns(),
        })
    }
}

fn serve<P, C, A>(
    platform: P,
    address: BindAddress,
    api: Arc<DaemonApi<C, A>>,
    schedule: ReconcileSchedule,
    smart_home: Option<(P, SmartHomeHttpService)>,
) -> Result<(), ChiefDaemonError>
where
    P: TransportPlatform + Send + 'static,
    C: chief_of_staff_daemon_api::ChiefControlPlane + Send + 'static,
    A: chief_of_staff_daemon_api::SessionAuthorizer + Send + Sync + 'static,
    A::Session: Send + 'static,
{
    let mut runtime = ChiefDaemonRuntime::bind(
        platform,
        address,
        WebSocketServerOptions::default(),
        Arc::clone(&api),
        schedule,
        // The one place the reconcile sink is chosen.
        Arc::new(LineReconcileObserver::new(std::io::stderr())),
    )
    .map_err(ChiefDaemonError::Runtime)?;
    let (
        mut smart_home_server,
        automation,
        hue_discovery,
        hue_pairing,
        onvif_pairing,
        axis_pairing,
        zoneminder_pairing,
        reolink_pairing,
        synology_pairing,
    ) = match smart_home {
        Some((platform, service)) => {
            let SmartHomeHttpService {
                address,
                app,
                automation,
                hue_discovery,
                hue_pairing,
                onvif_pairing,
                axis_pairing,
                zoneminder_pairing,
                reolink_pairing,
                synology_pairing,
            } = service;
            let server = WebServer::bind(
                platform,
                BindAddress::Ip(address),
                HttpServerOptions::default(),
                app,
            )
            .map_err(ChiefDaemonError::SmartHomeHttp)?;
            (
                Some(server),
                Some(automation),
                hue_discovery,
                hue_pairing,
                onvif_pairing,
                axis_pairing,
                zoneminder_pairing,
                reolink_pairing,
                synology_pairing,
            )
        }
        None => (None, None, None, None, None, None, None, None, None),
    };
    let daemon_stop = runtime.stop_handle();
    let smart_home_stop = smart_home_server.as_ref().map(WebServer::stop_handle);
    let mut discovery_worker = hue_discovery
        .map(|service| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedDiscoveryWorker::start(service.state, service.clock, on_failure)
        })
        .transpose()?;
    let mut pairing_worker = hue_pairing
        .map(|service| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedHuePairingWorker::start(service, on_failure)
        })
        .transpose()?;
    let mut onvif_pairing_worker = onvif_pairing
        .map(|service| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedOnvifPairingWorker::start(service, on_failure)
        })
        .transpose()?;
    let mut axis_pairing_worker = axis_pairing
        .map(|service| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedAxisPairingWorker::start(service, on_failure)
        })
        .transpose()?;
    let mut zoneminder_pairing_worker = zoneminder_pairing
        .map(|service| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedZoneMinderPairingWorker::start(service, on_failure)
        })
        .transpose()?;
    let mut reolink_pairing_worker = reolink_pairing
        .map(|service| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedReolinkPairingWorker::start(service, on_failure)
        })
        .transpose()?;
    let mut synology_pairing_worker = synology_pairing
        .map(|service| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedSynologyPairingWorker::start(service, on_failure)
        })
        .transpose()?;
    let mut automation_worker = automation
        .map(|runtime| {
            let failure_daemon_stop = daemon_stop.clone();
            let failure_smart_home_stop = smart_home_stop.clone();
            let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                failure_daemon_stop.stop();
                if let Some(stop) = failure_smart_home_stop.as_ref() {
                    stop.stop();
                }
            });
            OwnedAutomationWorker::start(runtime, on_failure)
        })
        .transpose()?;
    let listener_daemon_stop = daemon_stop.clone();
    let listener_smart_home_stop = smart_home_stop.clone();
    let listener = match ShutdownListener::install(move |_| {
        listener_daemon_stop.stop();
        if let Some(stop) = listener_smart_home_stop {
            stop.stop();
        }
    }) {
        Ok(listener) => listener,
        Err(error) => {
            daemon_stop.stop();
            if let Some(stop) = smart_home_stop.as_ref() {
                stop.stop();
            }
            if let Some(worker) = discovery_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            if let Some(worker) = pairing_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            if let Some(worker) = onvif_pairing_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            if let Some(worker) = axis_pairing_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            if let Some(worker) = zoneminder_pairing_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            if let Some(worker) = reolink_pairing_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            if let Some(worker) = synology_pairing_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            if let Some(worker) = automation_worker.as_mut() {
                let _ = worker.stop_and_join();
            }
            return Err(ChiefDaemonError::Shutdown(error));
        }
    };
    let smart_home_thread = smart_home_server.take().map(|mut server| {
        let address = server.local_addr();
        let daemon_stop = daemon_stop.clone();
        eprintln!("chief smart-home HTTP listening on {address}");
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| server.serve()));
            daemon_stop.stop();
            result
                .map_err(|_| ChiefDaemonError::SmartHomeHttpPanicked)?
                .map_err(ChiefDaemonError::SmartHomeHttp)
        })
    });
    eprintln!("chief daemon listening on {}", runtime.local_addr());
    let runtime_result = runtime.serve();
    if let Some(stop) = smart_home_stop {
        stop.stop();
    }
    let discovery_result = discovery_worker
        .as_mut()
        .map(OwnedDiscoveryWorker::stop_and_join)
        .transpose();
    let pairing_result = pairing_worker
        .as_mut()
        .map(OwnedHuePairingWorker::stop_and_join)
        .transpose();
    let onvif_pairing_result = onvif_pairing_worker
        .as_mut()
        .map(OwnedOnvifPairingWorker::stop_and_join)
        .transpose();
    let axis_pairing_result = axis_pairing_worker
        .as_mut()
        .map(OwnedAxisPairingWorker::stop_and_join)
        .transpose();
    let zoneminder_pairing_result = zoneminder_pairing_worker
        .as_mut()
        .map(OwnedZoneMinderPairingWorker::stop_and_join)
        .transpose();
    let reolink_pairing_result = reolink_pairing_worker
        .as_mut()
        .map(OwnedReolinkPairingWorker::stop_and_join)
        .transpose();
    let synology_pairing_result = synology_pairing_worker
        .as_mut()
        .map(OwnedSynologyPairingWorker::stop_and_join)
        .transpose();
    let automation_result = automation_worker
        .as_mut()
        .map(OwnedAutomationWorker::stop_and_join)
        .transpose();
    let smart_home_result = smart_home_thread
        .map(|thread| {
            thread
                .join()
                .map_err(|_| ChiefDaemonError::SmartHomeHttpPanicked)?
        })
        .transpose();
    let shutdown_result = listener.uninstall();
    drop(runtime);
    let recovery_result = Arc::try_unwrap(api)
        .map_err(|_| ChiefDaemonError::ControlPlaneRetained)
        .and_then(|api| {
            api.into_parts()
                .map(|_| ())
                .map_err(ChiefDaemonError::ControlPlaneRecovery)
        });
    runtime_result.map_err(ChiefDaemonError::Runtime)?;
    discovery_result?;
    pairing_result?;
    onvif_pairing_result?;
    axis_pairing_result?;
    zoneminder_pairing_result?;
    reolink_pairing_result?;
    synology_pairing_result?;
    automation_result?;
    smart_home_result?;
    shutdown_result.map_err(ChiefDaemonError::Shutdown)?;
    recovery_result
}

#[cfg(target_os = "linux")]
fn run_platform<C, A>(
    address: BindAddress,
    api: Arc<DaemonApi<C, A>>,
    schedule: ReconcileSchedule,
    smart_home: Option<SmartHomeHttpService>,
) -> Result<(), ChiefDaemonError>
where
    C: chief_of_staff_daemon_api::ChiefControlPlane + Send + 'static,
    A: chief_of_staff_daemon_api::SessionAuthorizer + Send + Sync + 'static,
    A::Session: Send + 'static,
{
    let platform = transport_platform::linux::EpollTransportPlatform::new()
        .map_err(ChiefDaemonError::Platform)?;
    let smart_home = smart_home
        .map(|service| {
            transport_platform::linux::EpollTransportPlatform::new()
                .map(|platform| (platform, service))
                .map_err(ChiefDaemonError::Platform)
        })
        .transpose()?;
    serve(platform, address, api, schedule, smart_home)
}

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
fn run_platform<C, A>(
    address: BindAddress,
    api: Arc<DaemonApi<C, A>>,
    schedule: ReconcileSchedule,
    smart_home: Option<SmartHomeHttpService>,
) -> Result<(), ChiefDaemonError>
where
    C: chief_of_staff_daemon_api::ChiefControlPlane + Send + 'static,
    A: chief_of_staff_daemon_api::SessionAuthorizer + Send + Sync + 'static,
    A::Session: Send + 'static,
{
    let platform = transport_platform::bsd::KqueueTransportPlatform::new()
        .map_err(ChiefDaemonError::Platform)?;
    let smart_home = smart_home
        .map(|service| {
            transport_platform::bsd::KqueueTransportPlatform::new()
                .map(|platform| (platform, service))
                .map_err(ChiefDaemonError::Platform)
        })
        .transpose()?;
    serve(platform, address, api, schedule, smart_home)
}

#[cfg(target_os = "windows")]
fn run_platform<C, A>(
    address: BindAddress,
    api: Arc<DaemonApi<C, A>>,
    schedule: ReconcileSchedule,
    smart_home: Option<SmartHomeHttpService>,
) -> Result<(), ChiefDaemonError>
where
    C: chief_of_staff_daemon_api::ChiefControlPlane + Send + 'static,
    A: chief_of_staff_daemon_api::SessionAuthorizer + Send + Sync + 'static,
    A::Session: Send + 'static,
{
    let platform = transport_platform::windows::WindowsTransportPlatform::new()
        .map_err(ChiefDaemonError::Platform)?;
    let smart_home = smart_home
        .map(|service| {
            transport_platform::windows::WindowsTransportPlatform::new()
                .map(|platform| (platform, service))
                .map_err(ChiefDaemonError::Platform)
        })
        .transpose()?;
    serve(platform, address, api, schedule, smart_home)
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    target_os = "windows"
)))]
fn run_platform<C, A>(
    _address: BindAddress,
    _api: Arc<DaemonApi<C, A>>,
    _schedule: ReconcileSchedule,
    _smart_home: Option<SmartHomeHttpService>,
) -> Result<(), ChiefDaemonError> {
    Err(ChiefDaemonError::UnsupportedPlatform)
}

#[cfg(unix)]
fn platform_home() -> Option<OsString> {
    env::var_os("HOME")
}

#[cfg(windows)]
fn platform_home() -> Option<OsString> {
    env::var_os("USERPROFILE")
}

#[cfg(not(any(unix, windows)))]
fn platform_home() -> Option<OsString> {
    None
}

fn is_safe_absolute(path: &Path) -> bool {
    path.is_absolute()
        && !path
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
}

#[cfg(windows)]
fn same_file(left: &Metadata, right: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    left.file_attributes() == right.file_attributes()
        && left.creation_time() == right.creation_time()
        && left.last_write_time() == right.last_write_time()
        && left.file_size() == right.file_size()
}

#[cfg(not(any(unix, windows)))]
fn same_file(left: &Metadata, right: &Metadata) -> bool {
    left.len() == right.len()
        && left.modified().ok() == right.modified().ok()
        && left.created().ok() == right.created().ok()
}

#[cfg(test)]
mod tests;
