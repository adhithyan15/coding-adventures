
#[test]
fn the_production_model_tool_surface_names_no_peer() {
    // D18S S-I7 (V1): the agent's view contains no agent identity and the
    // agent cannot supply one. `PRODUCTION_SMART_HOME_MODEL_TOOLS` is the
    // list that actually reaches a model on the shipping path, so this is
    // the one place the rule has to hold today.
    //
    // Fifteen tools in the wider smart-home catalog DO name a peer, via
    // `principal_id` or `requested_by` -- the audit, access-review and
    // capability-grant readers, plus the desired-state pair. None is in this list, and this test is what
    // keeps one from being added without the S-I7 question being asked.
    //
    // They are also refused by the agent-surface runtime itself now, so
    // adding one here would fail at registration rather than ship. This
    // test still earns its place: it fails at review time, naming the
    // list, instead of at runtime inside a dispatcher.
    let definitions = PRODUCTION_SMART_HOME_MODEL_TOOLS
        .iter()
        .filter_map(|tool_id| {
            chief_of_staff_smart_home_tools::smart_home_tool_definition(tool_id)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        definitions.len(),
        PRODUCTION_SMART_HOME_MODEL_TOOLS.len(),
        "every production tool id must resolve to a definition"
    );
    assert!(
        chief_of_staff_tool_api::tools_naming_another_agent(&definitions).is_empty(),
        "a production model tool names another agent"
    );
}

#[test]
fn the_production_model_tool_surface_has_two_unverifiable_inputs() {
    // S-I7's second clause -- *the agent cannot supply one* -- is
    // established only for positions a schema DESCRIBES. An `Any` input is
    // a position where the agent supplies arbitrary structure and only the
    // narrower value-level vocabulary looks at it, which deliberately
    // allows `agent`, `principal` and the `*_by` forms because in a
    // foreign document those are the blob's own annotation.
    //
    // So the honest statement about this surface's INPUTS is not "no
    // holes". It is "these two, and here is why each is allowed to stay".
    // Both are pairing metadata: a document the bridge authored, passed
    // through, exactly the case that leniency exists for.
    // `command.arguments` used to be a third and no longer is -- the tool
    // owns that bag's meaning, so it declares `AnyWithoutIdentity` and
    // gets the strict vocabulary.
    //
    // Inputs only, and deliberately. This surface also has undescribed
    // OUTPUT positions -- `command`'s `message`, and `vault_ref` plus
    // `metadata` on both pairing tools. Those belong to S-I7's FIRST
    // clause (what reaches the agent's view) rather than its second (what
    // the agent can supply), they are walked with the lenient vocabulary,
    // and the pairing tools already strip `requested_by` structurally.
    // Pinning them is a separate question from this one; naming them here
    // keeps the filter below from reading as "there are none".
    //
    // A new production tool with an undescribed input fails here, which is
    // the point: the question gets asked at review rather than after.
    let definitions = PRODUCTION_SMART_HOME_MODEL_TOOLS
        .iter()
        .filter_map(|tool_id| {
            chief_of_staff_smart_home_tools::smart_home_tool_definition(tool_id)
        })
        .collect::<Vec<_>>();
    // Independent of the sibling test: a `filter_map` that silently
    // dropped an unresolvable id would make the assertion below pass by
    // measuring fewer tools than the surface has.
    assert_eq!(
        definitions.len(),
        PRODUCTION_SMART_HOME_MODEL_TOOLS.len(),
        "every production tool id must resolve to a definition"
    );
    let input_holes = chief_of_staff_tool_api::tools_with_unverifiable_schema(&definitions)
        .into_iter()
        .map(|(tool_id, positions)| {
            (
                tool_id,
                positions
                    .into_iter()
                    .filter(|position| !position.starts_with("output:"))
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|(_, positions)| !positions.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(
        input_holes,
        vec![
            (
                "smart_home.complete_pairing".to_string(),
                vec!["metadata".to_string()]
            ),
            (
                "smart_home.pair_bridge".to_string(),
                vec!["metadata".to_string()]
            ),
        ],
        "the set of undescribed inputs on the production surface changed"
    );
}
use super::*;
use chief_of_staff_channel_endpoints::AgentId as ChannelAgentId;
use chief_of_staff_host_control_protocol::{
    ChannelBinding, ChannelBindingAccess, LaunchBindings, LevelOneModelBinding,
};
use chief_of_staff_host_runtime::{sign_agent_package, PackageKeyType, TrustedPackageKey};
use chief_of_staff_pipeline_bindings::{HostPipelineBinding, PipelineId};
use chief_of_staff_service_registry::{HostName, HostRegistration, PackagePath, RestartPolicy};
use chief_of_staff_tool_api::PrivilegeTier as ManifestTier;
use smart_home_automation_runtime::{
    AutomationAction, AutomationCondition, AutomationDefinition, AutomationTrigger,
};
use smart_home_axis_pairing_service::{
    AxisCredentialInput, AxisCredentialSecret, AxisPairingVerifier, VerifiedAxisCamera,
};
use smart_home_core::{
    AgentId, AuthorizationOutcome, Bridge, BridgeId, BridgeTransport, CapabilityGrant,
    CapabilityGrantId, CapabilityId, CommandType, Device, DeviceId, Entity, EntityId,
    EntityKind, Health, IntegrationId, Metadata as SmartHomeMetadata, ProtocolFamily,
    ProtocolIdentifier, SmartHomeTool, Value,
};
use smart_home_onvif_pairing_service::{
    OnvifCredentialInput, OnvifCredentialSecret, OnvifPairingVerifier, VerifiedOnvifCamera,
};
use smart_home_reolink_pairing_service::{
    InstalledReolinkIdentity, ReolinkCredentialInput, ReolinkCredentialSecret,
    ReolinkPairingVerifier, VerifiedReolinkCamera,
};
use smart_home_runtime::{RuntimePairingSession, RuntimePairingSessionId};
use smart_home_synology_pairing_service::{
    SynologyCredentialInput, SynologyCredentialSecret, SynologyPairingVerifier,
    VerifiedSynologyNvr,
};
use smart_home_zoneminder_pairing_service::{
    VerifiedZoneMinderNvr, ZoneMinderCredentialInput, ZoneMinderCredentialSecret,
    ZoneMinderPairingVerifier,
};
use std::convert::Infallible;
use std::io::Write as _;
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering};
use storage_core::InMemoryStorageBackend;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TestUnixTimeClock(AtomicU64);

impl TestUnixTimeClock {
    fn new(now_ms: u64) -> Self {
        Self(AtomicU64::new(now_ms))
    }

    fn set(&self, now_ms: u64) {
        self.0.store(now_ms, Ordering::Relaxed);
    }

    fn set_unavailable(&self) {
        self.0.store(u64::MAX, Ordering::Relaxed);
    }
}

impl UnixTimeClock for TestUnixTimeClock {
    fn now_ms(&self) -> Option<u64> {
        let now_ms = self.0.load(Ordering::Relaxed);
        (now_ms != u64::MAX).then_some(now_ms)
    }
}

struct UnavailableUnixTimeClock;

impl UnixTimeClock for UnavailableUnixTimeClock {
    fn now_ms(&self) -> Option<u64> {
        None
    }
}

fn test_model_binding() -> HostPipelineBinding {
    test_model_binding_for("home-host")
}

/// A registration whose package does not exist, so no manifest can be read.
fn test_model_binding_for(host_name: &str) -> HostPipelineBinding {
    binding_for_package(host_name, "/srv/home.agent", [7; 32])
}

fn binding_for_package(
    host_name: &str,
    package_path: &str,
    package_hash: [u8; 32],
) -> HostPipelineBinding {
    let mut pipeline_id = [0; 16];
    pipeline_id[6] = 0x70;
    pipeline_id[8] = 0x80;
    HostPipelineBinding::new(
        PipelineId::new(pipeline_id).unwrap(),
        HostRegistration::new(
            HostName::new(host_name).unwrap(),
            PackagePath::new(package_path).unwrap(),
            package_hash,
            RestartPolicy::Always,
        ),
        ChannelAgentId::new(b"home-agent".to_vec()).unwrap(),
        LaunchBindings::new(
            Vec::new(),
            Some(LevelOneModelBinding::new("test-model", 0.0, 128).unwrap()),
        )
        .unwrap(),
    )
}

/// The publisher key [`write_trusted_key`] installs, and that the signed
/// agent packages below are signed with.
const TRUSTED_SEED: [u8; 32] = [3; 32];

fn trusted_keyring() -> Arc<PackageKeyring> {
    let (public_key, _) = coding_adventures_ed25519::generate_keypair(&TRUSTED_SEED);
    let mut keyring = PackageKeyring::new();
    keyring
        .trust(
            TrustedPackageKey::new(
                "prod-001",
                PackageKeyType::Production,
                public_key,
                ManifestTier::Tier3,
            )
            .unwrap(),
        )
        .unwrap();
    Arc::new(keyring)
}

/// A signed agent package on disk whose manifest declares exactly this tier,
/// these tools and these tool capabilities. The smart-home source reads all
/// three before it offers or runs anything.
struct SignedAgent {
    directory: TestDir,
    digest: [u8; 32],
}

impl SignedAgent {
    fn new(tier: u8, tools: &[&str], tool_capabilities: &[&str]) -> Self {
        let list = |items: &[&str]| serde_json::to_string(items).unwrap();
        let manifest = format!(
            r#"{{
              "version": 4,
              "agent": "home-agent",
              "description": "Looks after the home.",
              "privilege_tier": {tier},
              "channels": {{"reads": {{"home-requests": 1}}, "writes": {{"home-reports": 1}}}},
              "capabilities": [],
              "allowed_tools": {},
              "tool_capabilities": {},
              "justification": "Manages the home."
            }}"#,
            list(tools),
            list(tool_capabilities)
        );
        let directory = TestDir::new();
        fs::write(directory.0.join("manifest.json"), manifest).unwrap();
        fs::write(directory.0.join("SKILL.md"), "# Fixture\n").unwrap();
        let (_, secret_key) = coding_adventures_ed25519::generate_keypair(&TRUSTED_SEED);
        let digest = sign_agent_package(&directory.0, "prod-001", &secret_key).unwrap();
        Self { directory, digest }
    }

    /// An agent that declares the whole production smart-home surface.
    fn with_every_smart_home_tool() -> Self {
        Self::new(
            2,
            PRODUCTION_SMART_HOME_MODEL_TOOLS,
            &["smart_home:command", "smart_home:pair", "smart_home:read"],
        )
    }

    /// An agent that declares only the read-only device listing.
    fn listing_devices() -> Self {
        Self::new(0, &[SMART_HOME_LIST_DEVICES_TOOL_ID], &["smart_home:read"])
    }

    fn binding(&self, host_name: &str) -> HostPipelineBinding {
        binding_for_package(host_name, self.directory.0.to_str().unwrap(), self.digest)
    }
}

const VALID_CONFIG: &str = r#"
[orchestrator]
bind = "127.0.0.1"
port = 7463
packages_dir = "~/.chief-of-staff/agents/"
state_dir = "~/.chief-of-staff/state/"
credential_path = "~/.chief-of-staff/run/operator.credential"

[keyring]
trusted_keys = [
  { id = "prod-001", path = "~/.chief-of-staff/keys/prod.pub", type = "production" },
]

[hosts.defaults]
restart_policy = "on-failure"
health_check_interval = 5000
executable = "~/.chief-of-staff/bin/chief-of-staff-host"
bootstrap_timeout = 10000
graceful_stop_timeout = 5000

[vault]
storage_path = "~/.chief-of-staff/vault/"
default_lease_ttl = 30
container = true

[privilege]
tier_1_auto_approve_timeout = 5
biometric_timeout = 30
hardware_key_timeout = 60
"#;

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let path = env::temp_dir().join(format!(
            "chief-daemon-app-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        // Tests keep KEKs here, and every vault opener requires the KEK's
        // directory to be its user's alone (VLT01 F11), whatever the umask.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        // On macOS the temporary directory is reached through the
        // `/var` symlink, and the Seatbelt applier refuses a
        // non-canonical executable path (D18S P2.7b).
        #[cfg(target_os = "macos")]
        let path = fs::canonicalize(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn a_restored_pairing_vault_snapshot_is_refused_after_a_restart() {
    // VLT01 F10/F11 for the pairing vaults (#13980 P1.20c). They share
    // the Chief vault's storage directory, and before this they opened
    // it unanchored: a snapshot of the directory, restored after a
    // credential rotation, loaded the old credential.
    let directory = TestDir::new();
    let vault_dir = directory.0.join("vault");
    let kek_path = directory.0.join("pairing.kek");
    let kek = [0x5A; SMART_HOME_PAIRING_KEK_BYTES];
    let open = |anchored: bool| {
        let vault = if anchored {
            open_anchored_vault(&vault_dir, &kek_path).unwrap()
        } else {
            let backend: Arc<dyn StorageBackend> =
                Arc::new(FsStorageBackend::new(vault_dir.clone()));
            backend.initialize().unwrap();
            SealedStore::new(backend)
        };
        if vault.status().unwrap().initialized {
            vault.unseal_with_kek(&kek).unwrap();
        } else {
            vault.init_with_kek(&kek).unwrap();
        }
        vault
    };
    let vault = open(true);
    vault.put("hue", "bridge", b"old-credential", None).unwrap();
    let snapshot = directory.0.join("snapshot");
    copy_tree(&vault_dir, &snapshot);
    vault.put("hue", "bridge", b"rotated", None).unwrap();
    drop(vault);
    fs::remove_dir_all(&vault_dir).unwrap();
    copy_tree(&snapshot, &vault_dir);

    // The anchor sits next to the KEK, outside the storage directory.
    assert!(directory.0.join("pairing.kek.freshness").is_dir());
    // Without the anchor, the restored snapshot loads...
    assert_eq!(
        open(false)
            .get("hue", "bridge")
            .unwrap()
            .unwrap()
            .plaintext
            .to_vec(),
        b"old-credential"
    );
    // ...and through the daemon's opener it is Tamper.
    assert!(matches!(
        open(true).get("hue", "bridge"),
        Err(SealedStoreError::Tamper { .. })
    ));
}

#[cfg(unix)]
#[test]
fn an_unsafe_credential_directory_is_explained_to_the_operator() {
    use chief_of_staff_daemon_credential::{CredentialFileError, UnsafeDirectoryReason};
    let cause = CredentialFileError::UnsafeParentDirectory(UnsafeDirectoryReason::ParentWritable);
    assert_eq!(
        ChiefDaemonError::Credential(cause).to_string(),
        format!("chief daemon: operator credential failed: {cause}")
    );
    // Every other credential failure keeps its short line.
    assert_eq!(
        ChiefDaemonError::Credential(CredentialFileError::AccessFailed).to_string(),
        "chief daemon: operator credential failed"
    );
}

#[cfg(unix)]
#[test]
fn a_vault_kek_in_a_directory_others_can_use_is_refused() {
    // The anchor is kept next to the KEK. Whoever can write that directory
    // can rename the anchor away and put their own there (VLT01 F11).
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDir::new();
    let keys = directory.0.join("secrets");
    fs::create_dir(&keys).unwrap();
    let kek_path = keys.join("vault.kek");
    fs::write(&kek_path, [0x5A; SMART_HOME_PAIRING_KEK_BYTES]).unwrap();
    fs::set_permissions(&kek_path, fs::Permissions::from_mode(0o600)).unwrap();
    let config = parse_config(&VALID_CONFIG.replace(
        "[vault]\nstorage_path = \"~/.chief-of-staff/vault/\"",
        "[vault]\nstorage_path = \"~/vault/\"\nkek_path = \"~/secrets/vault.kek\"",
    ))
    .unwrap();
    assert!(
        config.vault().kek_path().is_some(),
        "fixture substitution missed"
    );
    let chmod = |mode| fs::set_permissions(&keys, fs::Permissions::from_mode(mode)).unwrap();
    for mode in [0o777, 0o770, 0o702, 0o755] {
        chmod(mode);
        assert!(
            matches!(
                open_chief_vault(&config, &directory.0),
                Err(ChiefDaemonError::ChiefVaultKekDirectory(
                    SecretFileError::InsecurePermissions
                ))
            ),
            "{mode:o}"
        );
        // Refused before the KEK is used: nothing is left on disk.
        assert!(!keys.join("vault.kek.freshness").exists());
        assert!(!directory.0.join("vault").exists());
    }
    // Negative control: owner-only, the same layout opens.
    chmod(0o700);
    assert!(open_chief_vault(&config, &directory.0).unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn a_pairing_kek_in_a_directory_others_can_use_is_refused() {
    // The pairing vaults keep their anchors next to their KEKs too, so their
    // openers need the same rule as the Chief vault's.
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDir::new();
    let keys = directory.0.join("secrets");
    fs::create_dir(&keys).unwrap();
    let kek_path = keys.join("pairing.kek");
    fs::write(&kek_path, [0x5A; SMART_HOME_PAIRING_KEK_BYTES]).unwrap();
    fs::set_permissions(&kek_path, fs::Permissions::from_mode(0o600)).unwrap();
    let state_dir = directory.0.join("state");
    let vault_dir = directory.0.join("vault");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |_, _| Ok::<(), Infallible>(()))
        .unwrap();
    let configure = || {
        configure_hue_pairing_service(
            controller.clone(),
            &state_dir,
            &vault_dir,
            &kek_path,
            "Chief Test Home",
            Arc::new(TestUnixTimeClock::new(2_000)),
        )
    };
    let chmod = |mode| fs::set_permissions(&keys, fs::Permissions::from_mode(mode)).unwrap();
    for mode in [0o777, 0o770, 0o702, 0o755] {
        chmod(mode);
        assert!(
            matches!(
                configure(),
                Err(ChiefDaemonError::ChiefVaultKekDirectory(
                    SecretFileError::InsecurePermissions
                ))
            ),
            "{mode:o}"
        );
        assert!(!keys.join("pairing.kek.freshness").exists());
        assert!(!vault_dir.exists());
    }
    // Negative control: owner-only, the same layout opens.
    chmod(0o700);
    if let Err(error) = configure() {
        panic!("owner-only KEK directory refused: {error:?}");
    }
}

#[test]
fn a_vault_anchor_inside_the_storage_directory_is_refused() {
    let directory = TestDir::new();
    let vault_dir = directory.0.join("vault");
    assert!(matches!(
        open_anchored_vault(&vault_dir, &vault_dir.join("pairing.kek")),
        Err(ChiefDaemonError::ChiefVaultAnchorInsideStorage)
    ));
    assert!(!vault_dir.join("pairing.kek.freshness").exists());
}

#[cfg(unix)]
#[test]
fn a_symlinked_storage_path_cannot_hide_the_anchor_inside_it() {
    // The spellings differ (`link/` against `real/pairing.kek`), but the
    // anchor `real/pairing.kek.freshness` would be inside the storage.
    let directory = TestDir::new();
    let real = directory.0.join("real");
    fs::create_dir(&real).unwrap();
    // A KEK's directory, so owner-only.
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let link = directory.0.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(matches!(
        open_anchored_vault(&link, &real.join("pairing.kek")),
        Err(ChiefDaemonError::ChiefVaultAnchorInsideStorage)
    ));
    assert!(!real.join("pairing.kek.freshness").exists());
    // The other direction: storage inside the anchor directory.
    let kek_path = directory.0.join("outer.kek");
    let anchor_dir = directory.0.join("outer.kek.freshness");
    fs::create_dir(&anchor_dir).unwrap();
    let inner_link = directory.0.join("inner");
    std::os::unix::fs::symlink(&anchor_dir, &inner_link).unwrap();
    assert!(matches!(
        open_anchored_vault(&inner_link.join("vault"), &kek_path),
        Err(ChiefDaemonError::ChiefVaultAnchorInsideStorage)
    ));
}

#[test]
fn no_production_vault_opener_bypasses_the_anchor() {
    // Every vault the daemon opens shares one storage root, so one
    // unanchored opener reopens F10 for its namespaces (P1.20c). A test
    // that opens each of the six pairing services would need six live
    // device fixtures; the source is the cheaper, exact witness.
    let source = include_str!("lib.rs");
    let production = source.split("#[cfg(test)]\nmod tests;").next().unwrap();
    assert!(production.len() < source.len(), "tests module marker moved");
    let unanchored = ["SealedStore", "::new("].concat();
    assert!(
        !production.contains(&unanchored),
        "a production opener uses SealedStore::new; use open_anchored_vault"
    );
    let opener = ["open_anchored", "_vault("].concat();
    // The definition, open_chief_vault, and the six pairing services.
    assert_eq!(production.matches(&opener).count(), 8);
}

#[test]
fn resolves_default_and_explicit_absolute_config_paths() {
    let directory = TestDir::new();
    let default = resolve_startup_paths(
        Vec::<OsString>::new(),
        Some(directory.0.clone().into_os_string()),
    )
    .unwrap();
    assert_eq!(default.home(), directory.0);
    assert_eq!(default.config(), directory.0.join(DEFAULT_CONFIG_SUFFIX));

    let explicit_path = directory.0.join("custom.toml");
    let explicit = resolve_startup_paths(
        vec![explicit_path.clone().into_os_string()],
        Some(directory.0.clone().into_os_string()),
    )
    .unwrap();
    assert_eq!(explicit.config(), explicit_path);
}

#[test]
fn rejects_missing_home_relative_paths_and_extra_arguments() {
    assert_eq!(
        resolve_startup_paths(Vec::<OsString>::new(), None)
            .unwrap_err()
            .to_string(),
        "chief daemon: home directory unavailable"
    );
    let directory = TestDir::new();
    assert!(matches!(
        resolve_startup_paths(
            vec![OsString::from("relative.toml")],
            Some(directory.0.clone().into_os_string())
        ),
        Err(ChiefDaemonError::InvalidInvocation)
    ));
    assert!(matches!(
        resolve_startup_paths(
            vec![
                directory.0.join("one").into_os_string(),
                directory.0.join("two").into_os_string()
            ],
            Some(directory.0.clone().into_os_string())
        ),
        Err(ChiefDaemonError::InvalidInvocation)
    ));
}

#[test]
fn loads_a_bounded_regular_config() {
    let directory = TestDir::new();
    let path = directory.0.join("config.toml");
    fs::write(&path, VALID_CONFIG).unwrap();
    let config = load_config_file(&path).unwrap();
    assert_eq!(config.orchestrator().port(), 7463);
}

#[test]
fn the_daemon_reads_no_channel_key_itself() {
    // A channel key file that does not exist: the daemon's own data
    // plane never looks for it (P2.6d-2c), so composing it succeeds and
    // nothing mentions the path.
    let directory = TestDir::new();
    let config = parse_config(&format!(
        "{VALID_CONFIG}\n[data_plane]\nchannel_keys = [\n  {{ pipeline_id = \"018f0c10-7b4a-7cc0-8000-000000000001\", agent_id = \"weather\", channel_id = \"018f0c10-7b4a-7cc0-8000-000000000002\", access = \"read\", private_key_path = \"~/missing-private-key.bin\" }},\n]\nollama_models = []\n"
    ))
    .unwrap();
    assert!(compose_data_plane_service(&config, &directory.0).is_ok());
}

const BROKER_CHANNEL_KEYS: &str = "[data_plane]\nchannel_keys = [\n  { pipeline_id = \"018f0c10-7b4a-7cc0-8000-000000000001\", agent_id = \"weather\", channel_id = \"018f0c10-7b4a-7cc0-8000-000000000002\", access = \"read\", private_key_path = \"~/keys/inbox.x25519\" },\n  { pipeline_id = \"018f0c10-7b4a-7cc0-8000-000000000001\", agent_id = \"weather\", channel_id = \"018f0c10-7b4a-7cc0-8000-000000000003\", access = \"write\", signing_seed_path = \"~/keys/outbox.seed\", channel_key_path = \"~/keys/outbox.cmk\" },\n]\nollama_models = []\n";

/// A broker table for `executable`, pinned to `digest`.
fn broker_config(executable: &Path, digest: [u8; 32]) -> ChiefConfig {
    broker_config_with_shim(executable, digest, None)
}

fn hex(digest: [u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `path` inside a TOML basic string: a Windows path's backslashes
/// would otherwise be read as escapes.
fn toml_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "\\\\")
}

/// `[hosts.broker]`, with the Seatbelt shim pair when `shim` is given.
fn broker_config_with_shim(
    executable: &Path,
    digest: [u8; 32],
    shim: Option<(&Path, [u8; 32])>,
) -> ChiefConfig {
    let shim = shim
        .map(|(path, digest)| {
            format!(
                "seatbelt_shim = \"{}\"\nseatbelt_shim_sha256 = \"{}\"\n",
                toml_path(path),
                hex(digest)
            )
        })
        .unwrap_or_default();
    parse_config(&format!(
        "{VALID_CONFIG}\n{BROKER_CHANNEL_KEYS}\n[hosts.broker]\nexecutable = \"{}\"\nsha256 = \"{}\"\n{shim}",
        toml_path(executable),
        hex(digest)
    ))
    .unwrap()
}

/// A pinned shim for the macOS tests: any file, since startup checks
/// only its digest, its identity and its path, never runs it.
#[cfg(target_os = "macos")]
fn a_shim(directory: &TestDir) -> (PathBuf, [u8; 32]) {
    let shim = directory.0.join("shim");
    fs::write(&shim, b"#!/bin/true\n").unwrap();
    (shim, coding_adventures_sha256::sha256(b"#!/bin/true\n"))
}

fn broker_backend_and_clock() -> (Arc<dyn StorageBackend>, Arc<dyn MonotonicClock>) {
    (
        Arc::new(InMemoryStorageBackend::new()),
        Arc::new(SystemMonotonicClock::new()),
    )
}

#[test]
fn channel_keys_without_a_broker_table_stop_the_daemon() {
    // On every platform (the owner's decision for P2.6d-2c): there is
    // no in-daemon channel path to fall back to.
    let directory = TestDir::new();
    let config = parse_config(&format!("{VALID_CONFIG}\n{BROKER_CHANNEL_KEYS}")).unwrap();
    let (backend, clock) = broker_backend_and_clock();
    let error = compose_channel_brokers(&config, &directory.0, backend, clock)
        .err()
        .expect("refused");
    assert!(matches!(error, ChiefDaemonError::ChannelKeysNeedBroker));
    assert_eq!(
        error.to_string(),
        "chief daemon: [data_plane] channel_keys requires [hosts.broker]"
    );

    // With no channel keys there is nothing to broker, and nothing to
    // refuse.
    let (backend, clock) = broker_backend_and_clock();
    assert!(compose_channel_brokers(
        &parse_config(VALID_CONFIG).unwrap(),
        &directory.0,
        backend,
        clock
    )
    .unwrap()
    .is_none());
}

#[test]
fn channel_keys_become_the_broker_s_slots_with_home_resolved() {
    let directory = TestDir::new();
    // The broker is never opened here; only the key table is read. Its
    // path must still be absolute to parse, on Windows too, and is
    // spelled with `/` so it sits in a TOML string as is.
    let unused = if cfg!(windows) {
        "C:/unused"
    } else {
        "/unused"
    };
    let config = broker_config(Path::new(unused), [0; 32]);
    let keys = broker_key_files(&config, &directory.0).unwrap();
    let pipeline_id = config.data_plane().channel_keys()[0].pipeline_id();
    let channel = |key: usize| config.data_plane().channel_keys()[key].channel_id();
    let binding = HostPipelineBinding::new(
        PipelineId::new(pipeline_id).unwrap(),
        HostRegistration::new(
            HostName::new("weather").unwrap(),
            PackagePath::new("/srv/weather.agent").unwrap(),
            [7; 32],
            RestartPolicy::Always,
        ),
        ChannelAgentId::new(b"weather".to_vec()).unwrap(),
        LaunchBindings::new(
            vec![
                ChannelBinding::new("inbox", ChannelBindingAccess::Read, channel(0)).unwrap(),
                ChannelBinding::new("outbox", ChannelBindingAccess::Write, channel(1)).unwrap(),
            ],
            None,
        )
        .unwrap(),
    );
    // The vault's storage, whether or not it exists yet (the launcher
    // skips it while it does not), and the key files' own directory.
    assert_eq!(
        keys.secret_directories(),
        vec![
            directory.0.join(".chief-of-staff/vault"),
            directory.0.join("keys")
        ]
    );
    let slots = keys.slots_for(&binding).unwrap();
    let paths: Vec<_> = slots
        .iter()
        .map(|(slot, path)| (slot.kind, path.clone()))
        .collect();
    assert_eq!(
        paths,
        vec![
            (
                KeyKind::ReceiverPrivateKey,
                directory.0.join("keys/inbox.x25519")
            ),
            (
                KeyKind::OriginatorSigningSeed,
                directory.0.join("keys/outbox.seed")
            ),
            (
                KeyKind::ChannelMasterKey,
                directory.0.join("keys/outbox.cmk")
            ),
        ]
    );
}

#[test]
fn the_vault_s_directories_are_checked_with_the_key_directories() {
    let directory = TestDir::new();
    fs::create_dir_all(directory.0.join(".chief-of-staff/vault")).unwrap();
    let config = parse_config(
        &format!("{VALID_CONFIG}\n{BROKER_CHANNEL_KEYS}").replace(
            "[vault]\nstorage_path = \"~/.chief-of-staff/vault/\"",
            "[vault]\nstorage_path = \"~/.chief-of-staff/vault/\"\nkek_path = \"~/secrets/vault.kek\"",
        ),
    )
    .unwrap();
    assert!(
        config.vault().kek_path().is_some(),
        "fixture substitution missed"
    );
    let keys = broker_key_files(&config, &directory.0).unwrap();
    assert_eq!(
        keys.secret_directories(),
        vec![
            directory.0.join(".chief-of-staff/vault"),
            directory.0.join("keys"),
            directory.0.join("secrets"),
        ]
    );
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn the_broker_binary_is_verified_at_startup() {
    let directory = TestDir::new();
    let executable = directory.0.join("broker");
    fs::write(&executable, b"#!/bin/false\n").unwrap();
    let digest = coding_adventures_sha256::sha256(b"#!/bin/false\n");
    #[cfg(target_os = "macos")]
    let shim = a_shim(&directory);
    #[cfg(target_os = "macos")]
    let shim = Some((shim.0.as_path(), shim.1));
    #[cfg(not(target_os = "macos"))]
    let shim = None;
    let broker_config =
        |executable: &Path, digest| broker_config_with_shim(executable, digest, shim);
    let (backend, clock) = broker_backend_and_clock();
    assert!(compose_channel_brokers(
        &broker_config(&executable, digest),
        &directory.0,
        Arc::clone(&backend),
        Arc::clone(&clock),
    )
    .unwrap()
    .is_some());

    // Not the pinned bytes: startup stops, rather than every launch.
    let mut wrong = digest;
    wrong[0] ^= 1;
    assert!(matches!(
        compose_channel_brokers(
            &broker_config(&executable, wrong),
            &directory.0,
            Arc::clone(&backend),
            Arc::clone(&clock),
        ),
        Err(ChiefDaemonError::BrokerExecutable(
            VerifyError::DigestMismatch
        ))
    ));
    assert!(matches!(
        compose_channel_brokers(
            &broker_config(&directory.0.join("absent"), digest),
            &directory.0,
            backend,
            clock,
        ),
        Err(ChiefDaemonError::BrokerExecutable(VerifyError::Unreadable))
    ));
}

#[cfg(unix)]
#[test]
fn a_secret_directory_open_to_others_stops_the_daemon_at_startup() {
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDir::new();
    let keys = directory.0.join("keys");
    fs::create_dir(&keys).unwrap();
    fs::set_permissions(&keys, fs::Permissions::from_mode(0o755)).unwrap();
    let (backend, clock) = broker_backend_and_clock();
    assert!(matches!(
        compose_channel_brokers(
            &broker_config(&directory.0.join("broker"), [0; 32]),
            &directory.0,
            backend,
            clock,
        ),
        Err(ChiefDaemonError::BrokerSecretDirectory)
    ));
}

/// Linux confines the broker without a shim, so the pair is never
/// opened: here it names nothing at all.
#[cfg(target_os = "linux")]
#[test]
fn linux_does_not_open_the_seatbelt_shim() {
    let directory = TestDir::new();
    let executable = directory.0.join("broker");
    fs::write(&executable, b"#!/bin/false\n").unwrap();
    let digest = coding_adventures_sha256::sha256(b"#!/bin/false\n");
    let absent = directory.0.join("absent-shim");
    let (backend, clock) = broker_backend_and_clock();
    assert!(compose_channel_brokers(
        &broker_config_with_shim(&executable, digest, Some((&absent, [0; 32]))),
        &directory.0,
        backend,
        clock,
    )
    .unwrap()
    .is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn macos_requires_a_verified_shim_that_is_not_the_broker() {
    let directory = TestDir::new();
    let executable = directory.0.join("broker");
    fs::write(&executable, b"#!/bin/false\n").unwrap();
    let digest = coding_adventures_sha256::sha256(b"#!/bin/false\n");
    let (shim, shim_digest) = a_shim(&directory);
    let (backend, clock) = broker_backend_and_clock();
    let compose = |config: ChiefConfig| {
        compose_channel_brokers(
            &config,
            &directory.0,
            Arc::clone(&backend),
            Arc::clone(&clock),
        )
    };
    // No shim: no confined launch, so no broker.
    assert!(matches!(
        compose(broker_config(&executable, digest)),
        Err(ChiefDaemonError::BrokerShimMissing)
    ));
    let mut wrong = shim_digest;
    wrong[0] ^= 1;
    assert!(matches!(
        compose(broker_config_with_shim(
            &executable,
            digest,
            Some((&shim, wrong))
        )),
        Err(ChiefDaemonError::BrokerShim(Some(
            VerifyError::DigestMismatch
        )))
    ));
    assert!(matches!(
        compose(broker_config_with_shim(
            &executable,
            digest,
            Some((&directory.0.join("absent"), shim_digest))
        )),
        Err(ChiefDaemonError::BrokerShim(Some(VerifyError::Unreadable)))
    ));
    // The broker as its own shim would confine nothing: the same file,
    // or a copy of it, which the digest gives away.
    assert!(matches!(
        compose(broker_config_with_shim(
            &executable,
            digest,
            Some((&executable, digest))
        )),
        Err(ChiefDaemonError::BrokerShim(None))
    ));
    let copy = directory.0.join("broker-copy");
    fs::copy(&executable, &copy).unwrap();
    assert!(matches!(
        compose(broker_config_with_shim(
            &executable,
            digest,
            Some((&copy, digest))
        )),
        Err(ChiefDaemonError::BrokerShim(None))
    ));
    assert!(compose(broker_config_with_shim(
        &executable,
        digest,
        Some((&shim, shim_digest))
    ))
    .unwrap()
    .is_some());
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
#[test]
fn a_broker_table_is_refused_where_no_verified_launch_exists() {
    let directory = TestDir::new();
    let (backend, clock) = broker_backend_and_clock();
    assert!(matches!(
        compose_channel_brokers(
            &broker_config(&directory.0.join("broker"), [0; 32]),
            &directory.0,
            backend,
            clock,
        ),
        Err(ChiefDaemonError::BrokerUnsupported)
    ));
}

#[test]
fn production_publish_metadata_is_uuid_v7_and_monotonic() {
    let clock: Arc<dyn MonotonicClock> = Arc::new(SystemMonotonicClock::new());
    let source = SystemMessageMetadataSource::new(clock);
    let first = source.next_metadata().unwrap();
    let second = source.next_metadata().unwrap();
    assert_eq!(first.message_id.as_bytes()[6] >> 4, 7);
    assert_eq!(first.message_id.as_bytes()[8] & 0xc0, 0x80);
    assert!(second.timestamp_ns >= first.timestamp_ns);
}

#[test]
fn production_model_catalog_uses_host_identity_and_current_request_time() {
    let backend = InMemoryStorageBackend::new();
    let controller = SmartHomeControllerRuntime::restore(backend).unwrap();
    let controller_probe = controller.clone();
    controller
        .transaction(1_000, |runtime, _| {
            runtime.registry_mut().upsert_capability_grant(
                CapabilityGrant::for_tool(
                    CapabilityGrantId::trusted("grant-list-devices"),
                    AgentId::trusted("home-host"),
                    SmartHomeTool::ListDevices,
                    "user:test",
                    1_000,
                )
                .with_expiry(2_000),
            );
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let clock = Arc::new(TestUnixTimeClock::new(1_500));
    let tools = D18dSmartHomeModelTools::new(
        SmartHomeToolBridge::new(
            controller,
            SmartHomeAgentId::trusted("chief-daemon-model-tools"),
        ),
        clock.clone(),
        trusted_keyring(),
        crate::tool_execution::tests::workers(),
    );
    let agent = SignedAgent::with_every_smart_home_tool();
    let binding = agent.binding("home-host");
    let definitions = tools.definitions(&binding).unwrap();
    assert_eq!(definitions.len(), PRODUCTION_SMART_HOME_MODEL_TOOLS.len());
    assert!(definitions
        .iter()
        .any(|definition| definition.name == SMART_HOME_GET_HEALTH_TOOL_ID));

    let call = ModelToolCall {
        call_id: "call-1".to_string(),
        name: SMART_HOME_LIST_DEVICES_TOOL_ID.to_string(),
        arguments: serde_json::json!({}),
    };
    let result = tools.execute(&binding, &call).unwrap();
    assert_eq!(result.call, call);
    assert!(result.output.is_object());
    assert!(!result.is_error);

    clock.set(2_000);
    let expired_call = ModelToolCall {
        call_id: "call-2".to_string(),
        ..call.clone()
    };
    let expired = tools.execute(&binding, &expired_call).unwrap();
    assert!(expired.is_error);
    assert_eq!(controller_probe.last_saved_at_ms().unwrap(), Some(2_000));

    let runtime = controller_probe.runtime_handle();
    let runtime = runtime.lock().unwrap();
    let decisions = runtime
        .registry()
        .authorization_decisions_for_principal(&AgentId::trusted("home-host"));
    assert_eq!(decisions.len(), 2);
    assert_eq!(decisions[0].outcome, AuthorizationOutcome::Allowed);
    assert_eq!(decisions[0].decided_at_ms, 1_500);
    assert_eq!(decisions[1].outcome, AuthorizationOutcome::Denied);
    assert_eq!(decisions[1].decided_at_ms, 2_000);

    let mut unknown = call;
    unknown.name = "smart_home.uninstalled".to_string();
    assert_eq!(
        tools.execute(&binding, &unknown),
        Err(DataPlaneFailure::Unauthorized)
    );
}

#[test]
fn production_model_tools_hold_tier2_pairing_tools_for_approval() {
    let controller = SmartHomeControllerRuntime::restore(InMemoryStorageBackend::new()).unwrap();
    controller
        .transaction(1_000, |runtime, _| {
            for tool in [SmartHomeTool::PairBridge, SmartHomeTool::CompletePairing] {
                runtime.registry_mut().upsert_capability_grant(
                    CapabilityGrant::for_tool(
                        CapabilityGrantId::trusted(format!("grant-{tool:?}")),
                        AgentId::trusted("home-host"),
                        tool,
                        "user:test",
                        1_000,
                    )
                    .with_expiry(5_000),
                );
            }
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let tools = D18dSmartHomeModelTools::new(
        production_smart_home_bridge(controller),
        Arc::new(TestUnixTimeClock::new(1_500)),
        trusted_keyring(),
        crate::tool_execution::tests::workers(),
    );
    let agent = SignedAgent::with_every_smart_home_tool();
    let binding = agent.binding("home-host");

    for (name, arguments) in [
        (
            SMART_HOME_PAIR_BRIDGE_TOOL_ID,
            serde_json::json!({
                "session_id": "pairing-1",
                "bridge_id": "bridge-1",
                "ttl_ms": 2_500,
            }),
        ),
        (
            SMART_HOME_COMPLETE_PAIRING_TOOL_ID,
            serde_json::json!({ "session_id": "pairing-1" }),
        ),
    ] {
        let result = tools
            .execute(
                &binding,
                &ModelToolCall {
                    call_id: format!("call-{name}"),
                    name: name.to_string(),
                    arguments,
                },
            )
            .unwrap();
        assert!(result.is_error, "{name} ran without an approval");
        assert_eq!(
            result.output["kind"], "ToolApprovalRequired",
            "{name} was not held for approval"
        );
    }
}

/// D18S P2.6d-4: smart-home calls run on the bounded pool too, so a full pool
/// refuses them before the controller is touched.
#[test]
fn production_model_tools_run_on_the_bounded_tool_workers() {
    let controller = controller_granting_everything();
    let tools = D18dSmartHomeModelTools::new(
        production_smart_home_bridge(controller.clone()),
        Arc::new(TestUnixTimeClock::new(1_500)),
        trusted_keyring(),
        Arc::new(crate::tool_execution::tests::NoWorkers),
    );
    let agent = SignedAgent::listing_devices();
    let result = tools
        .execute(
            &agent.binding("home-host"),
            &ModelToolCall {
                call_id: "call-1".to_string(),
                name: SMART_HOME_LIST_DEVICES_TOOL_ID.to_string(),
                arguments: serde_json::json!({}),
            },
        )
        .unwrap();
    assert!(result.is_error);
    assert_eq!(result.output["kind"], "ToolConflict");
    assert_eq!(result.output["details"]["reason"], "tool_workers_busy");
    assert_eq!(
        controller
            .runtime_handle()
            .lock()
            .unwrap()
            .registry()
            .counts()
            .authorization_decisions,
        0
    );
}

#[test]
fn production_model_tools_fail_closed_when_unix_time_is_unavailable() {
    let controller =
        SmartHomeControllerRuntime::restore(InMemoryStorageBackend::new()).unwrap();
    let controller_probe = controller.clone();
    let tools = D18dSmartHomeModelTools::new(
        SmartHomeToolBridge::new(
            controller,
            SmartHomeAgentId::trusted("chief-daemon-model-tools"),
        ),
        Arc::new(UnavailableUnixTimeClock),
        trusted_keyring(),
        crate::tool_execution::tests::workers(),
    );
    let agent = SignedAgent::listing_devices();
    let binding = agent.binding("home-host");
    let call = ModelToolCall {
        call_id: "call-1".to_string(),
        name: SMART_HOME_LIST_DEVICES_TOOL_ID.to_string(),
        arguments: serde_json::json!({}),
    };

    assert_eq!(
        tools.execute(&binding, &call),
        Err(DataPlaneFailure::Internal)
    );
    assert_eq!(
        controller_probe
            .runtime_handle()
            .lock()
            .unwrap()
            .registry()
            .counts()
            .authorization_decisions,
        0
    );
}

/// A controller holding an operator grant for *every* smart-home tool under
/// `home-host`: the broadest owner authority, so that only the manifest is
/// left to say no.
fn controller_granting_everything() -> SmartHomeControllerRuntime<InMemoryStorageBackend> {
    let controller = SmartHomeControllerRuntime::restore(InMemoryStorageBackend::new()).unwrap();
    controller
        .transaction(1_000, |runtime, _| {
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_all_smart_home(
                    CapabilityGrantId::trusted("grant-everything"),
                    AgentId::trusted("home-host"),
                    PrivilegeTier::HighRisk,
                    "user:test",
                    1_000,
                ));
            Ok::<(), Infallible>(())
        })
        .unwrap();
    controller
}

fn smart_home_tools_over(
    controller: SmartHomeControllerRuntime<InMemoryStorageBackend>,
) -> D18dSmartHomeModelTools<InMemoryStorageBackend> {
    D18dSmartHomeModelTools::new(
        production_smart_home_bridge(controller),
        Arc::new(TestUnixTimeClock::new(1_500)),
        trusted_keyring(),
        crate::tool_execution::tests::workers(),
    )
}

fn offered_names(
    tools: &D18dSmartHomeModelTools<InMemoryStorageBackend>,
    binding: &HostPipelineBinding,
) -> Vec<String> {
    tools
        .definitions(binding)
        .unwrap()
        .into_iter()
        .map(|definition| definition.name)
        .collect()
}

/// Every production tool not in `admitted` is refused outright, and refusing
/// it reaches neither the grants (no decision is recorded) nor the store.
fn assert_refused_before_any_effect(
    tools: &D18dSmartHomeModelTools<InMemoryStorageBackend>,
    controller: &SmartHomeControllerRuntime<InMemoryStorageBackend>,
    binding: &HostPipelineBinding,
    admitted: &[&str],
) {
    let revision = controller.revision().unwrap();
    let decisions = |controller: &SmartHomeControllerRuntime<InMemoryStorageBackend>| {
        let runtime = controller.runtime_handle();
        let runtime = runtime.lock().unwrap();
        runtime.registry().counts().authorization_decisions
    };
    let before = decisions(controller);
    for name in PRODUCTION_SMART_HOME_MODEL_TOOLS
        .iter()
        .filter(|name| !admitted.contains(name))
    {
        let call = ModelToolCall {
            call_id: format!("call-{name}"),
            name: name.to_string(),
            arguments: serde_json::json!({}),
        };
        assert_eq!(
            tools.execute(binding, &call),
            Err(DataPlaneFailure::Unauthorized),
            "{name} ran without the manifest declaring it"
        );
    }
    assert_eq!(decisions(controller), before);
    assert_eq!(controller.revision().unwrap(), revision);
}

#[test]
fn a_manifest_without_smart_home_tools_gets_none_whatever_the_grants_say() {
    let controller = controller_granting_everything();
    let tools = smart_home_tools_over(controller.clone());
    // Another tool, or no tools at all.
    for agent in [
        SignedAgent::new(2, &["artifact.write"], &["smart_home:read"]),
        SignedAgent::new(2, &[], &["smart_home:read"]),
    ] {
        let binding = agent.binding("home-host");
        assert!(offered_names(&tools, &binding).is_empty());
        assert_refused_before_any_effect(&tools, &controller, &binding, &[]);
    }
}

#[test]
fn a_manifest_naming_one_smart_home_tool_gets_exactly_that_one() {
    let controller = controller_granting_everything();
    let tools = smart_home_tools_over(controller.clone());
    let agent = SignedAgent::listing_devices();
    let binding = agent.binding("home-host");

    assert_eq!(
        offered_names(&tools, &binding),
        [SMART_HOME_LIST_DEVICES_TOOL_ID]
    );
    let result = tools
        .execute(
            &binding,
            &ModelToolCall {
                call_id: "call-1".to_string(),
                name: SMART_HOME_LIST_DEVICES_TOOL_ID.to_string(),
                arguments: serde_json::json!({}),
            },
        )
        .unwrap();
    assert!(!result.is_error, "{:?}", result.output);
    assert_refused_before_any_effect(
        &tools,
        &controller,
        &binding,
        &[SMART_HOME_LIST_DEVICES_TOOL_ID],
    );
}

#[test]
fn a_declared_smart_home_tool_still_needs_an_operator_grant() {
    let controller = controller_granting_everything();
    let tools = smart_home_tools_over(controller);
    let agent = SignedAgent::listing_devices();
    // The same signed package under a host name nobody granted anything to.
    let binding = agent.binding("ungranted-host");

    assert_eq!(
        offered_names(&tools, &binding),
        [SMART_HOME_LIST_DEVICES_TOOL_ID]
    );
    let result = tools
        .execute(
            &binding,
            &ModelToolCall {
                call_id: "call-1".to_string(),
                name: SMART_HOME_LIST_DEVICES_TOOL_ID.to_string(),
                arguments: serde_json::json!({}),
            },
        )
        .unwrap();
    assert!(result.is_error, "{:?}", result.output);
}

#[test]
fn a_named_tool_also_needs_its_tool_capability_and_tier() {
    let controller = controller_granting_everything();
    let tools = smart_home_tools_over(controller.clone());
    let named = [
        SMART_HOME_LIST_DEVICES_TOOL_ID,
        SMART_HOME_COMMAND_TOOL_ID,
        SMART_HOME_PAIR_BRIDGE_TOOL_ID,
    ];
    let every_capability = ["smart_home:command", "smart_home:pair", "smart_home:read"];
    let cases: [(SignedAgent, &[&str]); 3] = [
        // `command` is Tier 1 and `pair_bridge` Tier 2: above a Tier 0 agent.
        (SignedAgent::new(0, &named, &every_capability), &named[..1]),
        (SignedAgent::new(1, &named, &every_capability), &named[..2]),
        // Named, at a high enough tier, but without the capabilities.
        (
            SignedAgent::new(2, &named, &["smart_home:read"]),
            &named[..1],
        ),
    ];
    for (agent, admitted) in cases {
        let binding = agent.binding("home-host");
        assert_eq!(offered_names(&tools, &binding), admitted);
        assert_refused_before_any_effect(&tools, &controller, &binding, admitted);
    }
}

#[test]
fn a_host_whose_manifest_cannot_be_verified_gets_no_smart_home_tool() {
    let controller = controller_granting_everything();
    let tools = smart_home_tools_over(controller.clone());
    let agent = SignedAgent::with_every_smart_home_tool();
    let pinned_elsewhere =
        binding_for_package("home-host", agent.directory.0.to_str().unwrap(), [9; 32]);
    let altered = SignedAgent::with_every_smart_home_tool();
    fs::write(altered.directory.0.join("SKILL.md"), "# Edited\n").unwrap();
    for binding in [
        test_model_binding(),
        pinned_elsewhere,
        altered.binding("home-host"),
    ] {
        assert!(offered_names(&tools, &binding).is_empty());
        assert_refused_before_any_effect(&tools, &controller, &binding, &[]);
    }
}

#[test]
fn smart_home_http_composition_shares_one_durable_controller() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-http-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    let config = smart_home_listener_config();
    let clock: Arc<dyn UnixTimeClock> = Arc::new(TestUnixTimeClock::new(1_500));
    let http = compose_smart_home_http_runtime(
        config.smart_home().unwrap(),
        controller.clone(),
        Arc::clone(&clock),
    )
    .unwrap();
    let grant_revision = controller.revision().unwrap().unwrap();

    let bridge_id = BridgeId::trusted("bridge:shared-controller");
    let device_id = DeviceId::trusted("device:shared-controller");
    let entity_id = EntityId::trusted("light.shared_controller");
    controller
        .transaction(1_600, |runtime, _| {
            runtime
                .upsert_bridge(Bridge::new(
                    bridge_id.clone(),
                    IntegrationId::trusted("chief-test"),
                    BridgeTransport::LanHttp,
                ))
                .unwrap();
            runtime
                .upsert_device(Device {
                    device_id: device_id.clone(),
                    bridge_id,
                    manufacturer: "Coding Adventures".to_string(),
                    model: "Shared Controller".to_string(),
                    name: "Shared Controller Device".to_string(),
                    serial: None,
                    firmware_version: None,
                    room_id: None,
                    entity_ids: vec![entity_id.clone()],
                    identifiers: Vec::new(),
                    health: Health::Online,
                    metadata: Vec::new(),
                })
                .unwrap();
            runtime
                .upsert_entity(Entity {
                    entity_id: entity_id.clone(),
                    device_id,
                    kind: EntityKind::Light,
                    name: "Shared Controller Light".to_string(),
                    capabilities: Vec::new(),
                    state: None,
                    metadata: Vec::new(),
                })
                .unwrap();
            Ok::<(), Infallible>(())
        })
        .unwrap();

    let state = http.snapshot();
    assert_eq!(state.entities.len(), 1);
    assert_eq!(state.entities[0].entity_id, entity_id);
    assert_eq!(state.generated_at_ms, 1_500);

    let shared_revision = controller.revision().unwrap().unwrap();
    assert_ne!(shared_revision, grant_revision);
    let second = compose_smart_home_http_runtime(
        config.smart_home().unwrap(),
        controller.clone(),
        clock,
    )
    .unwrap();
    assert_eq!(
        controller.revision().unwrap(),
        Some(shared_revision.clone())
    );
    assert_eq!(second.snapshot().entities[0].entity_id, entity_id);
    drop(second);
    drop(http);
    drop(controller);

    let restored =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    assert_eq!(restored.revision().unwrap(), Some(shared_revision));
    let runtime = restored.runtime_handle();
    let runtime = runtime.lock().unwrap();
    assert!(runtime.registry().entity(&entity_id).is_some());
    assert!(runtime
        .registry()
        .capability_grant(&CapabilityGrantId::trusted(SMART_HOME_HTTP_GRANT_ID))
        .is_some());
}

#[test]
fn smart_home_http_composition_preserves_runtime_clock_unavailability() {
    let controller =
        SmartHomeControllerRuntime::restore(InMemoryStorageBackend::new()).unwrap();
    let config = smart_home_listener_config();
    let clock = Arc::new(TestUnixTimeClock::new(1_500));
    let http = compose_smart_home_http_runtime(
        config.smart_home().unwrap(),
        controller.clone(),
        clock.clone(),
    )
    .unwrap();
    let provisioned_revision = controller.revision().unwrap();

    clock.set_unavailable();

    assert_eq!(
        http.try_snapshot().unwrap_err(),
        "request clock is unavailable"
    );
    assert_eq!(controller.revision().unwrap(), provisioned_revision);
}

#[test]
fn chief_hue_discovery_configuration_is_shared_durable_and_idempotent() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-discovery-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    let config = smart_home_listener_config_with_hue("en0");
    let clock: Arc<dyn UnixTimeClock> = Arc::new(TestUnixTimeClock::new(1_500));

    let first = compose_smart_home_http_service(
        config.smart_home().unwrap(),
        controller.clone(),
        &state_dir,
        Arc::clone(&clock),
    )
    .unwrap();
    assert!(first.hue_discovery.is_some());
    let first_revision = controller.revision().unwrap().unwrap();
    {
        let runtime = controller.runtime_handle();
        let runtime = runtime.lock().unwrap();
        let worker = runtime
            .discovery_worker_schedule(&DiscoveryWorkerId::trusted(HUE_MDNS_WORKER_ID))
            .unwrap();
        assert_eq!(worker.network_interfaces, vec!["en0".to_string()]);
        assert_eq!(worker.integration_id.as_str(), HUE_INTEGRATION_ID);
    }

    let second = compose_smart_home_http_service(
        config.smart_home().unwrap(),
        controller.clone(),
        &state_dir,
        Arc::clone(&clock),
    )
    .unwrap();
    assert_eq!(controller.revision().unwrap(), Some(first_revision.clone()));
    drop(second);

    let changed = smart_home_listener_config_with_hue("eth0");
    let third = compose_smart_home_http_service(
        changed.smart_home().unwrap(),
        controller.clone(),
        &state_dir,
        clock,
    )
    .unwrap();
    assert_ne!(controller.revision().unwrap(), Some(first_revision));
    let runtime = controller.runtime_handle();
    let runtime = runtime.lock().unwrap();
    assert_eq!(
        runtime
            .discovery_worker_schedule(&DiscoveryWorkerId::trusted(HUE_MDNS_WORKER_ID))
            .unwrap()
            .network_interfaces,
        vec!["eth0".to_string()]
    );
    drop(runtime);
    drop(third);
    drop(first);
}

#[test]
fn chief_hue_discovery_worker_stops_cooperatively_and_propagates_failure() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-worker-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    let service =
        configure_hue_mdns_discovery(controller.clone(), &state_dir, "en0", 1_500).unwrap();
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedDiscoveryWorker::start_with_interval(
        service,
        Arc::new(UnavailableUnixTimeClock),
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomeDiscoveryClock)
    ));
    assert!(failure_seen.load(Ordering::Acquire));

    let service = configure_hue_mdns_discovery(controller, &state_dir, "en0", 1_500).unwrap();
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let mut worker = OwnedDiscoveryWorker::start_with_interval(
        service,
        Arc::new(TestUnixTimeClock::new(1_500)),
        on_failure,
        Duration::from_secs(60),
    )
    .unwrap();
    worker.stop_and_join().unwrap();
}

#[test]
fn chief_automation_schedule_tick_is_shared_durable_and_restart_safe() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-automation-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    let config = smart_home_listener_config();
    let clock: Arc<dyn UnixTimeClock> = Arc::new(TestUnixTimeClock::new(1_500));
    let service = compose_smart_home_http_service(
        config.smart_home().unwrap(),
        controller.clone(),
        &state_dir,
        Arc::clone(&clock),
    )
    .unwrap();
    service
        .automation
        .upsert_automation_definition(AutomationDefinition {
            automation_id: "chief-schedule".to_string(),
            enabled: true,
            trigger: AutomationTrigger::Schedule {
                every_ms: 1_000,
                offset_ms: 0,
            },
            conditions: vec![AutomationCondition::StateEquals {
                entity_id: EntityId::trusted("missing-condition-entity"),
                expected: Value::Bool(true),
            }],
            actions: vec![AutomationAction::Command {
                entity_id: EntityId::trusted("missing-action-entity"),
                command_type: CommandType::TurnOff,
                arguments: Value::Null,
                timeout_ms: None,
            }],
        })
        .unwrap();

    drive_automation_tick(&service.automation).unwrap();
    let first_revision = controller.revision().unwrap().unwrap();
    {
        let automations = controller.automation_runtime_handle();
        let automations = automations.lock().unwrap();
        assert_eq!(automations.audit_records().len(), 1);
        assert_eq!(
            automations.audit_records()[0].automation_id,
            "chief-schedule"
        );
    }

    drive_automation_tick(&service.automation).unwrap();
    assert_eq!(controller.revision().unwrap(), Some(first_revision.clone()));
    drop(service);
    drop(controller);

    let restored =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    let restarted = compose_smart_home_http_service(
        config.smart_home().unwrap(),
        restored.clone(),
        &state_dir,
        clock,
    )
    .unwrap();
    assert_eq!(restored.revision().unwrap(), Some(first_revision.clone()));
    drive_automation_tick(&restarted.automation).unwrap();
    assert_eq!(restored.revision().unwrap(), Some(first_revision));
    let automations = restored.automation_runtime_handle();
    assert_eq!(automations.lock().unwrap().audit_records().len(), 1);
}

#[test]
fn chief_automation_worker_stops_cooperatively_and_propagates_failure() {
    let controller =
        SmartHomeControllerRuntime::restore(InMemoryStorageBackend::new()).unwrap();
    let config = smart_home_listener_config();
    let clock = Arc::new(TestUnixTimeClock::new(1_500));
    let runtime = compose_smart_home_http_runtime(
        config.smart_home().unwrap(),
        controller.clone(),
        clock.clone(),
    )
    .unwrap();
    clock.set_unavailable();
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedAutomationWorker::start_with_interval(
        runtime,
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomeAutomation)
    ));
    assert!(failure_seen.load(Ordering::Acquire));

    clock.set(2_000);
    let runtime =
        compose_smart_home_http_runtime(config.smart_home().unwrap(), controller, clock)
            .unwrap();
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let mut worker = OwnedAutomationWorker::start_with_interval(
        runtime,
        on_failure,
        Duration::from_secs(60),
    )
    .unwrap();
    worker.stop_and_join().unwrap();
}

#[test]
fn chief_hue_pairing_tick_commits_through_the_shared_controller() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-pairing-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 4096];
        let _ = stream.read(&mut request).unwrap();
        let body = br#"[{"success":{"username":"chief-hue-app-key","clientkey":"chief-hue-client-key"}}]"#;
        write!(
            stream,
            "HTTP/1.0 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
    });
    controller
        .transaction(1_500, |runtime, _| {
            let mut bridge = Bridge::new(
                BridgeId::trusted("001788fffeabcdef"),
                IntegrationId::trusted(HUE_INTEGRATION_ID),
                BridgeTransport::LanHttp,
            );
            bridge.address = Some(address);
            bridge.health = Health::Unpaired;
            runtime.upsert_bridge(bridge.clone()).unwrap();
            let principal = AgentId::trusted("operator:hue-pairing");
            runtime
                .start_pairing_session(RuntimePairingSession::pending(
                    RuntimePairingSessionId::trusted("pairing-chief-hue"),
                    &bridge,
                    principal.clone(),
                    1_500,
                    30_000,
                    vec![SmartHomeMetadata::new("pairing.mode", "physical_presence")],
                ))
                .unwrap();
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_capability(
                    CapabilityGrantId::trusted("grant-chief-hue-pairing"),
                    principal,
                    CapabilityId::trusted("smart_home.pair"),
                    PrivilegeTier::HumanApproval,
                    "operator:test",
                    1_500,
                ));
            Ok::<(), Infallible>(())
        })
        .unwrap();

    let vault_backend: Arc<dyn StorageBackend> =
        Arc::new(FsStorageBackend::new(directory.0.join("smart-home-vault")));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x42; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let state = HuePairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        Arc::clone(&vault),
        controller.clone(),
        HueLanRegistrationTransport::default(),
    )
    .unwrap();
    let mut system = ActorSystem::new();
    install_hue_pairing_service_actor(&mut system, HUE_PAIRING_ACTOR_ID, state).unwrap();

    drive_hue_pairing_tick(
        &mut system,
        &controller,
        &TestUnixTimeClock::new(2_000),
        "Chief Test Home",
    )
    .unwrap();
    server.join().unwrap();

    let restored = controller.durable_snapshot().unwrap().unwrap();
    let session = restored
        .runtime
        .pairing_session(&RuntimePairingSessionId::trusted("pairing-chief-hue"))
        .unwrap();
    assert_eq!(session.status, PairingSessionStatus::Completed);
    let vault_ref = session.vault_ref.as_ref().unwrap();
    assert!(vault_ref.as_str().starts_with("vault://smart-home/hue/"));
    assert_eq!(
        restored
            .runtime
            .registry()
            .bridge(&BridgeId::trusted("001788fffeabcdef"))
            .unwrap()
            .auth_ref
            .as_ref(),
        Some(vault_ref)
    );
    assert_eq!(
        vault
            .list(
                smart_home_hue_pairing_service::HUE_VAULT_NAMESPACE,
                Default::default()
            )
            .unwrap()
            .len(),
        1
    );
    let durable_text = format!("{restored:?}");
    assert!(!durable_text.contains("chief-hue-app-key"));
    assert!(!durable_text.contains("chief-hue-client-key"));
}

#[test]
fn chief_hue_pairing_worker_stops_cooperatively_and_propagates_clock_failure() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-pairing-worker-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |_, _| Ok::<(), Infallible>(()))
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-worker-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x24; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let state = HuePairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        HueLanRegistrationTransport::default(),
    )
    .unwrap();
    let service = ChiefHuePairingService {
        state,
        controller,
        clock: Arc::new(UnavailableUnixTimeClock),
        instance_name: "Chief Test Home".to_string(),
    };
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedHuePairingWorker::start_with_interval(
        service,
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomePairingClock)
    ));
    assert!(failure_seen.load(Ordering::Acquire));
}

struct TestOnvifCredentialInput;

impl OnvifCredentialInput for TestOnvifCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<OnvifCredentialSecret, OnvifPairingServiceError> {
        assert_eq!(bridge.bridge_id.as_str(), "onvif-camera-front");
        OnvifCredentialSecret::new("chief-onvif-user", "chief-onvif-password")
    }
}

struct TestOnvifVerifier;

impl OnvifPairingVerifier for TestOnvifVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        _credentials: &OnvifCredentialSecret,
    ) -> Result<VerifiedOnvifCamera, OnvifPairingServiceError> {
        assert_eq!(
            bridge.address.as_deref(),
            Some("https://camera.local/onvif/device_service")
        );
        Ok(VerifiedOnvifCamera { profile_count: 2 })
    }
}

#[test]
fn chief_onvif_pairing_tick_commits_only_the_bound_bridge_through_shared_controller() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-onvif-pairing-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |runtime, _| {
            let principal = AgentId::trusted("operator:onvif-pairing");
            for (bridge_id, session_id) in [
                ("onvif-camera-other", "pairing-chief-onvif-other"),
                ("onvif-camera-front", "pairing-chief-onvif-front"),
            ] {
                let mut bridge = Bridge::new(
                    BridgeId::trusted(bridge_id),
                    IntegrationId::trusted(ONVIF_INTEGRATION_ID),
                    BridgeTransport::LanHttp,
                );
                bridge.address = Some("https://camera.local/onvif/device_service".to_string());
                bridge.health = Health::Unpaired;
                bridge.identifiers.push(
                    ProtocolIdentifier::new(
                        ProtocolFamily::Onvif,
                        "endpoint_reference",
                        format!("urn:uuid:{bridge_id}"),
                    )
                    .unwrap(),
                );
                runtime.upsert_bridge(bridge.clone()).unwrap();
                runtime
                    .start_pairing_session(RuntimePairingSession::pending(
                        RuntimePairingSessionId::trusted(session_id),
                        &bridge,
                        principal.clone(),
                        1_500,
                        30_000,
                        vec![SmartHomeMetadata::new(
                            "pairing.mode",
                            "explicit_credentials",
                        )],
                    ))
                    .unwrap();
            }
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_capability(
                    CapabilityGrantId::trusted("grant-chief-onvif-pairing"),
                    principal,
                    CapabilityId::trusted("smart_home.pair"),
                    PrivilegeTier::HumanApproval,
                    "operator:test",
                    1_500,
                ));
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-onvif-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x36; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let state = OnvifPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        Arc::clone(&vault),
        controller.clone(),
        TestOnvifCredentialInput,
        TestOnvifVerifier,
    )
    .unwrap();
    let mut system = ActorSystem::new();
    install_onvif_pairing_service_actor(&mut system, ONVIF_PAIRING_ACTOR_ID, state).unwrap();

    drive_onvif_pairing_tick(
        &mut system,
        &controller,
        &TestUnixTimeClock::new(2_000),
        &BridgeId::trusted("onvif-camera-front"),
    )
    .unwrap();

    let restored = controller.durable_snapshot().unwrap().unwrap();
    let completed = restored
        .runtime
        .pairing_session(&RuntimePairingSessionId::trusted(
            "pairing-chief-onvif-front",
        ))
        .unwrap();
    assert_eq!(completed.status, PairingSessionStatus::Completed);
    assert!(completed
        .vault_ref
        .as_ref()
        .unwrap()
        .as_str()
        .starts_with("vault://smart-home/onvif/"));
    assert_eq!(
        restored
            .runtime
            .pairing_session(&RuntimePairingSessionId::trusted(
                "pairing-chief-onvif-other",
            ))
            .unwrap()
            .status,
        PairingSessionStatus::PendingUserPresence
    );
    let durable_text = format!("{restored:?}");
    assert!(!durable_text.contains("chief-onvif-user"));
    assert!(!durable_text.contains("chief-onvif-password"));
}

#[test]
fn chief_onvif_pairing_worker_stops_and_propagates_clock_failure() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-onvif-worker-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |_, _| Ok::<(), Infallible>(()))
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-onvif-worker-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x17; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let bridge_id = BridgeId::trusted("onvif-camera-front");
    let state = OnvifPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        OwnerOnlyOnvifCredentialInput::new(
            bridge_id.clone(),
            directory.0.join("unused-user"),
            1,
            directory.0.join("unused-password"),
            1,
        ),
        NativeOnvifPairingVerifier,
    )
    .unwrap();
    let service = ChiefOnvifPairingService {
        state,
        controller,
        clock: Arc::new(UnavailableUnixTimeClock),
        bridge_id,
    };
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedOnvifPairingWorker::start_with_interval(
        service,
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomeOnvifPairingClock)
    ));
    assert!(failure_seen.load(Ordering::Acquire));
}

struct TestAxisCredentialInput;

impl AxisCredentialInput for TestAxisCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<AxisCredentialSecret, AxisPairingServiceError> {
        assert_eq!(bridge.bridge_id.as_str(), "axis-camera-front");
        AxisCredentialSecret::new("chief-axis-user", "chief-axis-password")
    }
}

struct TestAxisVerifier;

impl AxisPairingVerifier for TestAxisVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        _credentials: &AxisCredentialSecret,
        expected_serial_number: Option<&str>,
    ) -> Result<VerifiedAxisCamera, AxisPairingServiceError> {
        assert_eq!(
            bridge.address.as_deref(),
            Some("https://axis-camera-front.local")
        );
        assert_eq!(expected_serial_number, None);
        Ok(VerifiedAxisCamera {
            serial_number: "ACCC8EAF8C30".to_string(),
        })
    }
}

#[test]
fn chief_axis_pairing_tick_commits_only_the_bound_bridge_through_shared_controller() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-axis-pairing-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |runtime, _| {
            let principal = AgentId::trusted("operator:axis-pairing");
            for (bridge_id, session_id) in [
                ("axis-camera-other", "pairing-chief-axis-other"),
                ("axis-camera-front", "pairing-chief-axis-front"),
            ] {
                let mut bridge = Bridge::new(
                    BridgeId::trusted(bridge_id),
                    IntegrationId::trusted(AXIS_INTEGRATION_ID),
                    BridgeTransport::LanHttp,
                );
                let endpoint = format!("https://{bridge_id}.local");
                bridge.address = Some(endpoint.clone());
                bridge.health = Health::Unpaired;
                bridge.identifiers.push(
                    ProtocolIdentifier::new(
                        ProtocolFamily::Vendor("axis_vapix".to_string()),
                        "https_endpoint",
                        endpoint,
                    )
                    .unwrap(),
                );
                runtime.upsert_bridge(bridge.clone()).unwrap();
                runtime
                    .start_pairing_session(RuntimePairingSession::pending(
                        RuntimePairingSessionId::trusted(session_id),
                        &bridge,
                        principal.clone(),
                        1_500,
                        30_000,
                        vec![SmartHomeMetadata::new(
                            "pairing.mode",
                            "explicit_credentials",
                        )],
                    ))
                    .unwrap();
            }
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_capability(
                    CapabilityGrantId::trusted("grant-chief-axis-pairing"),
                    principal,
                    CapabilityId::trusted("smart_home.pair"),
                    PrivilegeTier::HumanApproval,
                    "operator:test",
                    1_500,
                ));
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-axis-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x48; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let state = AxisPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        TestAxisCredentialInput,
        TestAxisVerifier,
    )
    .unwrap();
    let mut system = ActorSystem::new();
    install_axis_pairing_service_actor(&mut system, AXIS_PAIRING_ACTOR_ID, state).unwrap();

    drive_axis_pairing_tick(
        &mut system,
        &controller,
        &TestUnixTimeClock::new(2_000),
        &BridgeId::trusted("axis-camera-front"),
    )
    .unwrap();

    let restored = controller.durable_snapshot().unwrap().unwrap();
    let completed = restored
        .runtime
        .pairing_session(&RuntimePairingSessionId::trusted(
            "pairing-chief-axis-front",
        ))
        .unwrap();
    assert_eq!(completed.status, PairingSessionStatus::Completed);
    assert!(completed
        .vault_ref
        .as_ref()
        .unwrap()
        .as_str()
        .starts_with("vault://smart-home/axis-vapix/"));
    assert_eq!(
        restored
            .runtime
            .pairing_session(&RuntimePairingSessionId::trusted(
                "pairing-chief-axis-other",
            ))
            .unwrap()
            .status,
        PairingSessionStatus::PendingUserPresence
    );
    let durable_text = format!("{restored:?}");
    assert!(!durable_text.contains("chief-axis-user"));
    assert!(!durable_text.contains("chief-axis-password"));
}

#[test]
fn chief_axis_pairing_worker_stops_and_propagates_clock_failure() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-axis-worker-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |_, _| Ok::<(), Infallible>(()))
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-axis-worker-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x58; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let bridge_id = BridgeId::trusted("axis-camera-front");
    let state = AxisPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        OwnerOnlyAxisCredentialInput::new(
            bridge_id.clone(),
            directory.0.join("unused-user"),
            1,
            directory.0.join("unused-password"),
            1,
        ),
        NativeAxisPairingVerifier,
    )
    .unwrap();
    let service = ChiefAxisPairingService {
        state,
        controller,
        clock: Arc::new(UnavailableUnixTimeClock),
        bridge_id,
    };
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedAxisPairingWorker::start_with_interval(
        service,
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomeAxisPairingClock)
    ));
    assert!(failure_seen.load(Ordering::Acquire));
}

struct TestZoneMinderCredentialInput;

impl ZoneMinderCredentialInput for TestZoneMinderCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<ZoneMinderCredentialSecret, ZoneMinderPairingServiceError> {
        assert_eq!(bridge.bridge_id.as_str(), "zoneminder-nvr");
        ZoneMinderCredentialSecret::new("chief-zoneminder-user", "chief-zoneminder-password")
    }
}

struct TestZoneMinderVerifier;

impl ZoneMinderPairingVerifier for TestZoneMinderVerifier {
    fn verify(
        &mut self,
        bridge: &Bridge,
        _credentials: &ZoneMinderCredentialSecret,
        expected_monitor_ids: &std::collections::BTreeSet<u64>,
    ) -> Result<VerifiedZoneMinderNvr, ZoneMinderPairingServiceError> {
        assert_eq!(
            bridge.address.as_deref(),
            Some("https://zoneminder-nvr.local")
        );
        assert!(expected_monitor_ids.is_empty());
        Ok(VerifiedZoneMinderNvr { monitor_count: 1 })
    }
}

#[test]
fn chief_zoneminder_pairing_tick_commits_only_the_bound_bridge_through_shared_controller() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-zoneminder-pairing-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |runtime, _| {
            let principal = AgentId::trusted("operator:zoneminder-pairing");
            for (bridge_id, session_id) in [
                ("zoneminder-other", "pairing-chief-zoneminder-other"),
                ("zoneminder-nvr", "pairing-chief-zoneminder-nvr"),
            ] {
                let mut bridge = Bridge::new(
                    BridgeId::trusted(bridge_id),
                    IntegrationId::trusted(ZONEMINDER_INTEGRATION_ID),
                    BridgeTransport::LanHttp,
                );
                let endpoint = format!("https://{bridge_id}.local");
                bridge.address = Some(endpoint.clone());
                bridge.health = Health::Unpaired;
                bridge.identifiers.push(
                    ProtocolIdentifier::new(
                        ProtocolFamily::Vendor("zoneminder_http_api".to_string()),
                        "https_endpoint",
                        endpoint,
                    )
                    .unwrap(),
                );
                runtime.upsert_bridge(bridge.clone()).unwrap();
                runtime
                    .start_pairing_session(RuntimePairingSession::pending(
                        RuntimePairingSessionId::trusted(session_id),
                        &bridge,
                        principal.clone(),
                        1_500,
                        30_000,
                        vec![SmartHomeMetadata::new(
                            "pairing.mode",
                            "explicit_credentials",
                        )],
                    ))
                    .unwrap();
            }
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_capability(
                    CapabilityGrantId::trusted("grant-chief-zoneminder-pairing"),
                    principal,
                    CapabilityId::trusted("smart_home.pair"),
                    PrivilegeTier::HumanApproval,
                    "operator:test",
                    1_500,
                ));
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-zoneminder-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x68; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let state = ZoneMinderPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        TestZoneMinderCredentialInput,
        TestZoneMinderVerifier,
    )
    .unwrap();
    let mut system = ActorSystem::new();
    install_zoneminder_pairing_service_actor(&mut system, ZONEMINDER_PAIRING_ACTOR_ID, state)
        .unwrap();

    drive_zoneminder_pairing_tick(
        &mut system,
        &controller,
        &TestUnixTimeClock::new(2_000),
        &BridgeId::trusted("zoneminder-nvr"),
    )
    .unwrap();

    let restored = controller.durable_snapshot().unwrap().unwrap();
    let completed = restored
        .runtime
        .pairing_session(&RuntimePairingSessionId::trusted(
            "pairing-chief-zoneminder-nvr",
        ))
        .unwrap();
    assert_eq!(completed.status, PairingSessionStatus::Completed);
    assert!(completed
        .vault_ref
        .as_ref()
        .unwrap()
        .as_str()
        .starts_with("vault://smart-home/zoneminder/"));
    assert_eq!(
        restored
            .runtime
            .pairing_session(&RuntimePairingSessionId::trusted(
                "pairing-chief-zoneminder-other",
            ))
            .unwrap()
            .status,
        PairingSessionStatus::PendingUserPresence
    );
    let durable_text = format!("{restored:?}");
    assert!(!durable_text.contains("chief-zoneminder-user"));
    assert!(!durable_text.contains("chief-zoneminder-password"));
}

#[test]
fn chief_zoneminder_pairing_worker_stops_and_propagates_clock_failure() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-zoneminder-worker-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |_, _| Ok::<(), Infallible>(()))
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-zoneminder-worker-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x78; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let bridge_id = BridgeId::trusted("zoneminder-nvr");
    let state = ZoneMinderPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        OwnerOnlyZoneMinderCredentialInput::new(
            bridge_id.clone(),
            directory.0.join("unused-user"),
            1,
            directory.0.join("unused-password"),
            1,
        ),
        NativeZoneMinderPairingVerifier,
    )
    .unwrap();
    let service = ChiefZoneMinderPairingService {
        state,
        controller,
        clock: Arc::new(UnavailableUnixTimeClock),
        bridge_id,
    };
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedZoneMinderPairingWorker::start_with_interval(
        service,
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomeZoneMinderPairingClock)
    ));
    assert!(failure_seen.load(Ordering::Acquire));
}

struct TestReolinkCredentialInput;

impl ReolinkCredentialInput for TestReolinkCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<ReolinkCredentialSecret, ReolinkPairingServiceError> {
        assert_eq!(bridge.bridge_id.as_str(), "reolink-camera-front");
        ReolinkCredentialSecret::new("chief-reolink-user", "chief-reolink-password")
    }
}

struct TestReolinkVerifier;

impl ReolinkPairingVerifier for TestReolinkVerifier {
    fn preflight(&self, bridge: &Bridge) -> Result<String, ReolinkPairingServiceError> {
        bridge.address.clone().ok_or_else(|| {
            ReolinkPairingServiceError::MissingBridgeAddress(bridge.bridge_id.clone())
        })
    }

    fn verify(
        &mut self,
        bridge: &Bridge,
        _credentials: &ReolinkCredentialSecret,
        expected: &InstalledReolinkIdentity,
    ) -> Result<VerifiedReolinkCamera, ReolinkPairingServiceError> {
        assert_eq!(
            bridge.address.as_deref(),
            Some("https://reolink-camera-front.local")
        );
        assert_eq!(expected, &InstalledReolinkIdentity::default());
        Ok(VerifiedReolinkCamera {
            serial_number: "ACCC8EAF8C30".to_string(),
            channel_count: 1,
            snapshot_channel_count: 1,
        })
    }
}

#[test]
fn chief_reolink_pairing_tick_commits_only_the_bound_bridge_through_shared_controller() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-reolink-pairing-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |runtime, _| {
            let principal = AgentId::trusted("operator:reolink-pairing");
            for (bridge_id, session_id) in [
                ("reolink-camera-other", "pairing-chief-reolink-other"),
                ("reolink-camera-front", "pairing-chief-reolink-front"),
            ] {
                let mut bridge = Bridge::new(
                    BridgeId::trusted(bridge_id),
                    IntegrationId::trusted(REOLINK_INTEGRATION_ID),
                    BridgeTransport::LanHttp,
                );
                bridge.address = Some(format!("https://{bridge_id}.local"));
                bridge.health = Health::Unpaired;
                runtime.upsert_bridge(bridge.clone()).unwrap();
                runtime
                    .start_pairing_session(RuntimePairingSession::pending(
                        RuntimePairingSessionId::trusted(session_id),
                        &bridge,
                        principal.clone(),
                        1_500,
                        30_000,
                        vec![SmartHomeMetadata::new(
                            "pairing.mode",
                            "explicit_credentials",
                        )],
                    ))
                    .unwrap();
            }
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_capability(
                    CapabilityGrantId::trusted("grant-chief-reolink-pairing"),
                    principal,
                    CapabilityId::trusted("smart_home.pair"),
                    PrivilegeTier::HumanApproval,
                    "operator:test",
                    1_500,
                ));
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-reolink-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x88; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let state = ReolinkPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        TestReolinkCredentialInput,
        TestReolinkVerifier,
    )
    .unwrap();
    let mut system = ActorSystem::new();
    install_reolink_pairing_service_actor(&mut system, REOLINK_PAIRING_ACTOR_ID, state)
        .unwrap();

    drive_reolink_pairing_tick(
        &mut system,
        &controller,
        &TestUnixTimeClock::new(2_000),
        &BridgeId::trusted("reolink-camera-front"),
    )
    .unwrap();

    let restored = controller.durable_snapshot().unwrap().unwrap();
    let completed = restored
        .runtime
        .pairing_session(&RuntimePairingSessionId::trusted(
            "pairing-chief-reolink-front",
        ))
        .unwrap();
    assert_eq!(completed.status, PairingSessionStatus::Completed);
    assert!(completed
        .vault_ref
        .as_ref()
        .unwrap()
        .as_str()
        .starts_with("vault://smart-home/reolink/"));
    assert_eq!(
        restored
            .runtime
            .pairing_session(&RuntimePairingSessionId::trusted(
                "pairing-chief-reolink-other",
            ))
            .unwrap()
            .status,
        PairingSessionStatus::PendingUserPresence
    );
    let durable_text = format!("{restored:?}");
    assert!(!durable_text.contains("chief-reolink-user"));
    assert!(!durable_text.contains("chief-reolink-password"));
}

#[test]
fn chief_reolink_pairing_worker_stops_and_propagates_clock_failure() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-reolink-worker-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |_, _| Ok::<(), Infallible>(()))
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-reolink-worker-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0x98; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let bridge_id = BridgeId::trusted("reolink-camera-front");
    let state = ReolinkPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        OwnerOnlyReolinkCredentialInput::new(
            bridge_id.clone(),
            directory.0.join("unused-user"),
            1,
            directory.0.join("unused-password"),
            1,
        ),
        NativeReolinkPairingVerifier::new(
            ReolinkPairingConnectionTarget::new(
                bridge_id.clone(),
                "127.0.0.1",
                "127.0.0.1:443".parse().unwrap(),
            )
            .unwrap(),
        ),
    )
    .unwrap();
    let service = ChiefReolinkPairingService {
        state,
        controller,
        clock: Arc::new(UnavailableUnixTimeClock),
        bridge_id,
    };
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedReolinkPairingWorker::start_with_interval(
        service,
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomeReolinkPairingClock)
    ));
    assert!(failure_seen.load(Ordering::Acquire));
}

struct TestSynologyCredentialInput;

impl SynologyCredentialInput for TestSynologyCredentialInput {
    fn take_for_bridge(
        &mut self,
        bridge: &Bridge,
    ) -> Result<SynologyCredentialSecret, SynologyPairingServiceError> {
        assert_eq!(bridge.bridge_id.as_str(), "synology-nvr-front");
        SynologyCredentialSecret::new("chief-synology-user", "chief-synology-password")
    }
}

struct TestSynologyVerifier;

impl SynologyPairingVerifier for TestSynologyVerifier {
    fn preflight(&self, bridge: &Bridge) -> Result<String, SynologyPairingServiceError> {
        bridge.address.clone().ok_or_else(|| {
            SynologyPairingServiceError::MissingBridgeAddress(bridge.bridge_id.clone())
        })
    }

    fn verify(
        &mut self,
        bridge: &Bridge,
        _credentials: &SynologyCredentialSecret,
        expected_camera_ids: &std::collections::BTreeSet<u64>,
    ) -> Result<VerifiedSynologyNvr, SynologyPairingServiceError> {
        assert_eq!(
            bridge.address.as_deref(),
            Some("https://synology-nvr-front.local")
        );
        assert!(expected_camera_ids.is_empty());
        Ok(VerifiedSynologyNvr {
            camera_count: 1,
            version: "9.2.0".to_string(),
        })
    }
}

#[test]
fn chief_synology_pairing_tick_commits_only_the_bound_bridge_through_shared_controller() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-synology-pairing-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |runtime, _| {
            let principal = AgentId::trusted("operator:synology-pairing");
            for (bridge_id, session_id) in [
                ("synology-nvr-other", "pairing-chief-synology-other"),
                ("synology-nvr-front", "pairing-chief-synology-front"),
            ] {
                let mut bridge = Bridge::new(
                    BridgeId::trusted(bridge_id),
                    IntegrationId::trusted(SYNOLOGY_INTEGRATION_ID),
                    BridgeTransport::LanHttp,
                );
                bridge.address = Some(format!("https://{bridge_id}.local"));
                bridge.health = Health::Unpaired;
                runtime.upsert_bridge(bridge.clone()).unwrap();
                runtime
                    .start_pairing_session(RuntimePairingSession::pending(
                        RuntimePairingSessionId::trusted(session_id),
                        &bridge,
                        principal.clone(),
                        1_500,
                        30_000,
                        vec![SmartHomeMetadata::new(
                            "pairing.mode",
                            "explicit_credentials",
                        )],
                    ))
                    .unwrap();
            }
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_capability(
                    CapabilityGrantId::trusted("grant-chief-synology-pairing"),
                    principal,
                    CapabilityId::trusted("smart_home.pair"),
                    PrivilegeTier::HumanApproval,
                    "operator:test",
                    1_500,
                ));
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-synology-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0xA8; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let state = SynologyPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        TestSynologyCredentialInput,
        TestSynologyVerifier,
    )
    .unwrap();
    let mut system = ActorSystem::new();
    install_synology_pairing_service_actor(&mut system, SYNOLOGY_PAIRING_ACTOR_ID, state)
        .unwrap();

    drive_synology_pairing_tick(
        &mut system,
        &controller,
        &TestUnixTimeClock::new(2_000),
        &BridgeId::trusted("synology-nvr-front"),
    )
    .unwrap();

    let restored = controller.durable_snapshot().unwrap().unwrap();
    let completed = restored
        .runtime
        .pairing_session(&RuntimePairingSessionId::trusted(
            "pairing-chief-synology-front",
        ))
        .unwrap();
    assert_eq!(completed.status, PairingSessionStatus::Completed);
    assert!(completed
        .vault_ref
        .as_ref()
        .unwrap()
        .as_str()
        .starts_with("vault://smart-home/synology-surveillance/"));
    assert_eq!(
        restored
            .runtime
            .pairing_session(&RuntimePairingSessionId::trusted(
                "pairing-chief-synology-other",
            ))
            .unwrap()
            .status,
        PairingSessionStatus::PendingUserPresence
    );
    let durable_text = format!("{restored:?}");
    assert!(!durable_text.contains("chief-synology-user"));
    assert!(!durable_text.contains("chief-synology-password"));
}

#[test]
fn chief_synology_pairing_worker_stops_and_propagates_clock_failure() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-synology-worker-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    controller
        .transaction(1_500, |_, _| Ok::<(), Infallible>(()))
        .unwrap();
    let vault_backend: Arc<dyn StorageBackend> = Arc::new(FsStorageBackend::new(
        directory.0.join("smart-home-synology-worker-vault"),
    ));
    vault_backend.initialize().unwrap();
    let vault = Arc::new(SealedStore::new(vault_backend));
    vault
        .init_with_kek(&[0xB8; SMART_HOME_PAIRING_KEK_BYTES])
        .unwrap();
    let bridge_id = BridgeId::trusted("synology-nvr-front");
    let state = SynologyPairingServiceActorState::restore(
        FsStorageBackend::new(&state_dir),
        vault,
        controller.clone(),
        OwnerOnlySynologyCredentialInput::new(
            bridge_id.clone(),
            directory.0.join("unused-user"),
            1,
            directory.0.join("unused-password"),
            1,
        ),
        NativeSynologyPairingVerifier::new(
            SynologyPairingConnectionTarget::new(
                bridge_id.clone(),
                "127.0.0.1",
                "127.0.0.1:443".parse().unwrap(),
            )
            .unwrap(),
        ),
    )
    .unwrap();
    let service = ChiefSynologyPairingService {
        state,
        controller,
        clock: Arc::new(UnavailableUnixTimeClock),
        bridge_id,
    };
    let failure_seen = Arc::new(AtomicBool::new(false));
    let failure_probe = Arc::clone(&failure_seen);
    let on_failure: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        failure_probe.store(true, Ordering::Release);
    });
    let mut worker = OwnedSynologyPairingWorker::start_with_interval(
        service,
        on_failure,
        Duration::from_millis(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(20));
    assert!(matches!(
        worker.stop_and_join(),
        Err(ChiefDaemonError::SmartHomeSynologyPairingClock)
    ));
    assert!(failure_seen.load(Ordering::Acquire));
}

#[test]
fn smart_home_http_grant_provisioning_fails_closed() {
    let controller =
        SmartHomeControllerRuntime::restore(InMemoryStorageBackend::new()).unwrap();
    assert!(matches!(
        provision_smart_home_http_grant(&controller, &UnavailableUnixTimeClock),
        Err(ChiefDaemonError::SmartHomeGrantProvisioning)
    ));
    assert_eq!(controller.revision().unwrap(), None);

    controller
        .transaction(2_000, |runtime, _| {
            runtime.registry_mut().upsert_capability_grant(
                CapabilityGrant::for_all_smart_home(
                    CapabilityGrantId::trusted(SMART_HOME_HTTP_GRANT_ID),
                    AgentId::trusted(SMART_HOME_HTTP_PRINCIPAL_ID),
                    PrivilegeTier::HighRisk,
                    "chief-daemon",
                    2_000,
                ),
            );
            Ok::<(), Infallible>(())
        })
        .unwrap();
    let revision = controller.revision().unwrap();
    assert!(matches!(
        provision_smart_home_http_grant(&controller, &TestUnixTimeClock::new(1_500)),
        Err(ChiefDaemonError::SmartHomeGrantProvisioning)
    ));
    assert_eq!(controller.revision().unwrap(), revision);
}

#[test]
fn configured_host_tool_grants_commit_durably_and_support_revocation() {
    let directory = TestDir::new();
    let state_dir = directory.0.join("smart-home-state");
    let controller =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    let active = configured_tool_grant_config("active", SMART_HOME_LIST_DEVICES_TOOL_ID);
    let clock = Arc::new(TestUnixTimeClock::new(1_500));

    provision_smart_home_tool_grants(
        &controller,
        active.data_plane().smart_home_tool_grants(),
        clock.as_ref(),
    )
    .unwrap();
    let first_revision = controller.revision().unwrap().unwrap();
    assert_eq!(controller.last_saved_at_ms().unwrap(), Some(1_500));
    assert!(matches!(
        provision_smart_home_tool_grants(
            &controller,
            active.data_plane().smart_home_tool_grants(),
            &UnavailableUnixTimeClock
        ),
        Err(ChiefDaemonError::SmartHomeGrantProvisioning)
    ));
    clock.set(999);
    assert!(matches!(
        provision_smart_home_tool_grants(
            &controller,
            active.data_plane().smart_home_tool_grants(),
            clock.as_ref()
        ),
        Err(ChiefDaemonError::SmartHomeGrantProvisioning)
    ));
    assert_eq!(controller.revision().unwrap(), Some(first_revision.clone()));
    clock.set(1_500);
    let grant_id = CapabilityGrantId::trusted("grant-weather-list-devices");
    {
        let runtime = controller.runtime_handle();
        let runtime = runtime.lock().unwrap();
        let grant = runtime.registry().capability_grant(&grant_id).unwrap();
        assert_eq!(grant.principal_id, AgentId::trusted("weather-level-one"));
        assert_eq!(
            grant.scope,
            smart_home_core::CapabilityGrantScope::Tool(SmartHomeTool::ListDevices)
        );
        assert_eq!(grant.expires_at_ms, Some(2_000));
        assert_eq!(grant.status, CapabilityGrantStatus::Active);
    }
    let tools = D18dSmartHomeModelTools::new(
        SmartHomeToolBridge::new(
            controller.clone(),
            SmartHomeAgentId::trusted("chief-daemon-model-tools"),
        ),
        clock.clone(),
        trusted_keyring(),
        crate::tool_execution::tests::workers(),
    );
    let agent = SignedAgent::listing_devices();
    let call = ModelToolCall {
        call_id: "configured-grant-call".to_string(),
        name: SMART_HOME_LIST_DEVICES_TOOL_ID.to_string(),
        arguments: serde_json::json!({}),
    };
    assert!(
        !tools
            .execute(&agent.binding("weather-level-one"), &call)
            .unwrap()
            .is_error
    );
    let revision_after_execution = controller.revision().unwrap().unwrap();
    assert_ne!(revision_after_execution, first_revision);

    provision_smart_home_tool_grants(
        &controller,
        active.data_plane().smart_home_tool_grants(),
        clock.as_ref(),
    )
    .unwrap();
    assert_eq!(
        controller.revision().unwrap(),
        Some(revision_after_execution)
    );
    drop(tools);
    drop(controller);

    let restored =
        SmartHomeControllerRuntime::restore(FsStorageBackend::new(&state_dir)).unwrap();
    assert!(restored
        .runtime_handle()
        .lock()
        .unwrap()
        .registry()
        .capability_grant(&grant_id)
        .is_some());

    clock.set(1_600);
    let revoked = configured_tool_grant_config("revoked", SMART_HOME_LIST_DEVICES_TOOL_ID);
    provision_smart_home_tool_grants(
        &restored,
        revoked.data_plane().smart_home_tool_grants(),
        clock.as_ref(),
    )
    .unwrap();
    assert_eq!(restored.last_saved_at_ms().unwrap(), Some(1_600));
    assert_eq!(
        restored
            .runtime_handle()
            .lock()
            .unwrap()
            .registry()
            .capability_grant(&grant_id)
            .unwrap()
            .status,
        CapabilityGrantStatus::Revoked
    );
    let revoked_tools = D18dSmartHomeModelTools::new(
        SmartHomeToolBridge::new(
            restored,
            SmartHomeAgentId::trusted("chief-daemon-model-tools"),
        ),
        clock,
        trusted_keyring(),
        crate::tool_execution::tests::workers(),
    );
    assert!(
        revoked_tools
            .execute(&agent.binding("weather-level-one"), &call)
            .unwrap()
            .is_error
    );
}

#[test]
fn configured_host_tool_grants_reject_uninstalled_tools_and_missing_time() {
    let controller =
        SmartHomeControllerRuntime::restore(InMemoryStorageBackend::new()).unwrap();
    let unknown = configured_tool_grant_config("active", "smart_home.list_scenes");
    assert!(matches!(
        provision_smart_home_tool_grants(
            &controller,
            unknown.data_plane().smart_home_tool_grants(),
            &TestUnixTimeClock::new(1_500)
        ),
        Err(ChiefDaemonError::SmartHomeGrantProvisioning)
    ));

    let active = configured_tool_grant_config("active", SMART_HOME_LIST_DEVICES_TOOL_ID);
    assert!(matches!(
        provision_smart_home_tool_grants(
            &controller,
            active.data_plane().smart_home_tool_grants(),
            &UnavailableUnixTimeClock
        ),
        Err(ChiefDaemonError::SmartHomeGrantProvisioning)
    ));
    assert_eq!(controller.revision().unwrap(), None);
    assert_eq!(
        controller
            .runtime_handle()
            .lock()
            .unwrap()
            .registry()
            .counts()
            .capability_grants,
        0
    );

    let future = configured_tool_grant_config_at(
        "active",
        SMART_HOME_LIST_DEVICES_TOOL_ID,
        2_000,
        3_000,
    );
    assert!(matches!(
        provision_smart_home_tool_grants(
            &controller,
            future.data_plane().smart_home_tool_grants(),
            &TestUnixTimeClock::new(1_500)
        ),
        Err(ChiefDaemonError::SmartHomeGrantProvisioning)
    ));
    assert_eq!(controller.revision().unwrap(), None);
}

/// The keyring file `VALID_CONFIG` names. Composing a model-tool surface
/// loads the keyring (the agent tool source verifies each host's package
/// against it), so a production composition needs one, as `run` does.
fn write_trusted_key(directory: &TestDir) {
    let keys = directory.0.join(".chief-of-staff/keys");
    fs::create_dir_all(&keys).unwrap();
    let (public_key, _) = coding_adventures_ed25519::generate_keypair(&TRUSTED_SEED);
    fs::write(keys.join("prod.pub"), public_key).unwrap();
}

#[test]
fn production_composition_provisions_grants_before_models_are_enabled() {
    let directory = TestDir::new();
    write_trusted_key(&directory);
    let config = configured_tool_grant_config("active", SMART_HOME_LIST_DEVICES_TOOL_ID);
    compose_data_plane_service(&config, &directory.0).unwrap();

    let restored = SmartHomeControllerRuntime::restore(FsStorageBackend::new(
        directory.0.join(".chief-of-staff/state/"),
    ))
    .unwrap();
    let grant_id = CapabilityGrantId::trusted("grant-weather-list-devices");
    assert!(restored
        .runtime_handle()
        .lock()
        .unwrap()
        .registry()
        .capability_grant(&grant_id)
        .is_some());
}

fn configured_tool_grant_config(status: &str, tool_id: &str) -> ChiefConfig {
    configured_tool_grant_config_at(status, tool_id, 1_000, 2_000)
}

fn smart_home_listener_config() -> ChiefConfig {
    parse_config(&format!(
        "{VALID_CONFIG}\n[smart_home]\nbind = \"127.0.0.1\"\nport = 8123\ninstance_name = \"Chief Smart Home\"\n"
    ))
    .unwrap()
}

fn smart_home_listener_config_with_hue(interface: &str) -> ChiefConfig {
    parse_config(&format!(
        "{VALID_CONFIG}\n[smart_home]\nbind = \"127.0.0.1\"\nport = 8123\ninstance_name = \"Chief Smart Home\"\nhue_mdns_interface = \"{interface}\"\n"
    ))
    .unwrap()
}

fn configured_tool_grant_config_at(
    status: &str,
    tool_id: &str,
    granted_at_ms: u64,
    expires_at_ms: u64,
) -> ChiefConfig {
    parse_config(&format!(
        "{VALID_CONFIG}\n[data_plane]\nchannel_keys = []\nollama_models = []\nsmart_home_tool_grants = [\n  {{ grant_id = \"grant-weather-list-devices\", principal_id = \"weather-level-one\", tool_id = \"{tool_id}\", granted_by = \"operator:test\", granted_at_ms = {granted_at_ms}, expires_at_ms = {expires_at_ms}, status = \"{status}\" }},\n]\n"
    ))
    .unwrap()
}

#[test]
fn rejects_oversized_and_non_utf8_configs() {
    let directory = TestDir::new();
    let oversized = directory.0.join("oversized.toml");
    fs::write(&oversized, vec![b'x'; MAX_CONFIG_BYTES + 1]).unwrap();
    assert!(matches!(
        load_config_file(&oversized),
        Err(ChiefDaemonError::ConfigFileTooLarge)
    ));
    let encoded = directory.0.join("encoded.toml");
    fs::write(&encoded, [0xff]).unwrap();
    assert!(matches!(
        load_config_file(&encoded),
        Err(ChiefDaemonError::ConfigFileEncoding)
    ));
}

#[cfg(unix)]
#[test]
fn rejects_a_final_config_symlink() {
    use std::os::unix::fs::symlink;
    let directory = TestDir::new();
    let target = directory.0.join("target.toml");
    let link = directory.0.join("config.toml");
    fs::write(&target, VALID_CONFIG).unwrap();
    symlink(&target, &link).unwrap();
    assert!(matches!(
        load_config_file(&link),
        Err(ChiefDaemonError::ConfigFileNotRegular)
    ));
}

/// The two crates each carry their own restart-intensity defaults, and a
/// config that omits both keys must land on the same bound the reconciler
/// would have chosen for itself. Nothing in the type system ties the two
/// constants together, so this test does.
#[test]
fn restart_intensity_defaults_match_the_reconciler() {
    let defaults = ReconcileConfig::new(1, 100).expect("valid heartbeat age");
    assert_eq!(
        defaults.restart_window_ns(),
        chief_of_staff_daemon_config::default_restart_window_ns()
    );
    assert_eq!(
        defaults.max_restarts_per_window(),
        chief_of_staff_daemon_config::default_max_restarts_per_window()
    );
}

/// The config names the trusted keys, so whoever can rewrite it chooses what
/// the daemon trusts. It may be read by others, never written by them.
#[cfg(unix)]
#[test]
fn only_a_config_that_other_users_cannot_change_is_loaded() {
    use std::os::unix::fs::PermissionsExt;
    let chmod = |path: &Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let directory = TestDir::new();
    // The loader follows no links, and macOS reaches `/var` through one.
    let root = fs::canonicalize(&directory.0).unwrap();
    let inner = root.join("chief");
    fs::create_dir(&inner).unwrap();
    let config = inner.join("config.toml");
    fs::write(&config, VALID_CONFIG).unwrap();
    chmod(&root, 0o755);
    chmod(&inner, 0o755);
    chmod(&config, 0o644);
    assert!(load_config_file(&config).is_ok());

    for mode in [0o666, 0o664, 0o646] {
        chmod(&config, mode);
        assert!(
            matches!(
                load_config_file(&config),
                Err(ChiefDaemonError::ConfigFileInsecure)
            ),
            "file {mode:o}"
        );
    }
    chmod(&config, 0o644);
    for mode in [0o777, 0o775, 0o1777] {
        chmod(&inner, mode);
        assert!(
            matches!(
                load_config_file(&config),
                Err(ChiefDaemonError::ConfigFileInsecure)
            ),
            "directory {mode:o}"
        );
    }
}
