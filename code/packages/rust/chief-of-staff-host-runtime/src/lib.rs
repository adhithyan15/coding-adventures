//! Profile-gated D18D tool runtime for Chief of Staff hosts.

#![forbid(unsafe_code)]

mod package;

pub use package::{
    hash_package_contents, sign_agent_package, verify_agent_package, AgentPackageRuntime,
    DenoLaunchPlan, PackageKeyType, PackageKeyring, PackageVerificationError, TrustedPackageKey,
    VerifiedAgentPackage,
};

use chief_of_staff_agent_manifest::AgentManifest;
use chief_of_staff_tool_api::{
    builtin_tool_definition, tools_naming_another_agent, validate_tool_id, InMemoryToolRuntime,
    PrivilegeTier, RequestedBy, ToolApiError, ToolApprovalGrant, ToolDefinition,
    ToolExecutionTrace, ToolHandler, ToolInvocationRequest, ToolPolicyEngine,
};
use coding_adventures_json_serializer::serialize as serialize_json;
use coding_adventures_json_value::{parse as parse_json, JsonValue};
use generic_job_protocol::{
    decode_request_json_line, encode_response_json_line, JobError, JobErrorOrigin, JobRequest,
    JobResponse,
};
use generic_job_runtime::{
    ExecutorLimits, ExecutorSnapshot, JobExecutor, StdioProcessPool, StdioProcessPoolOptions,
    StdioWorkerCommand, StdioWorkerRestartPolicy,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Decide whether a signature-verified package may run at all (D18V V-D2a).
///
/// A good signature says who sealed the bytes. It does not say that the signer
/// may ask for whatever those bytes ask for: each key in the keyring carries a
/// `maximum_tier`, and a developer key stops at Tier 1. So a correctly signed
/// package can still be one that must not start:
///
/// | signed manifest                        | result                      |
/// |----------------------------------------|-----------------------------|
/// | not UTF-8, or does not parse           | `PackageVerification`       |
/// | no host profile can be derived from it | the derivation's error      |
/// | tier above the key's `maximum_tier`    | `PackageTierExceeded`       |
/// | anything else                          | admitted                    |
///
/// The supervisor calls this before launching anything, and the Level 1 host
/// calls it again for itself, so that a host started some other way still
/// refuses. For the same reason every public function in this crate that
/// admits or launches a [`VerifiedAgentPackage`] calls it first: a library
/// entry point cannot know whether its caller looked. It reads only the bytes the verified digest covers, and touches no
/// host service.
///
/// One derivation error is not a refusal. [`HostProfile`] requires at least one
/// tool, because a tool runtime without tools is meaningless. An *agent*
/// without tools is ordinary (every v1 and v2 manifest, for a start), so an
/// empty catalogue is let through to the ceiling check like any other.
pub fn check_package_manifest(package: &VerifiedAgentPackage) -> Result<(), HostRuntimeError> {
    let manifest = signed_manifest(package)?;
    match HostProfile::from_manifest("package-admission", &manifest) {
        Ok(_) | Err(HostRuntimeError::EmptyToolCatalog) => {}
        Err(error) => return Err(error),
    }
    check_tier_ceiling(package, tier_from_declared(manifest.privilege_tier)?)
}

/// Parse the manifest from inside the package's integrity boundary.
fn signed_manifest(package: &VerifiedAgentPackage) -> Result<AgentManifest, HostRuntimeError> {
    let source = std::str::from_utf8(package.manifest_bytes()).map_err(|_| {
        HostRuntimeError::PackageVerification("manifest bytes are not UTF-8".to_string())
    })?;
    chief_of_staff_agent_manifest::parse_manifest(source).map_err(|error| {
        HostRuntimeError::PackageVerification(format!("signed manifest is invalid: {error}"))
    })
}

/// The one comparison between a required tier and a signing key's ceiling.
fn check_tier_ceiling(
    package: &VerifiedAgentPackage,
    required: PrivilegeTier,
) -> Result<(), HostRuntimeError> {
    if required > package.maximum_tier() {
        return Err(HostRuntimeError::PackageTierExceeded {
            key_id: package.key_id().to_string(),
            required,
            maximum: package.maximum_tier(),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostProfile {
    pub profile_id: String,
    pub host_id: String,
    pub max_tier: PrivilegeTier,
    pub allowed_tools: Vec<String>,
    pub capabilities: Vec<String>,
}

impl HostProfile {
    /// Derive a host profile from a verified agent manifest.
    ///
    /// This is the point of the signed manifest: the surface a supervisor
    /// enforces comes from bytes inside the integrity boundary, not from
    /// operator config that can disagree with the code it governs.
    ///
    /// Three of the five fields map straight across, and the mapping that is
    /// *not* made is the one worth stating. `HostProfile::capabilities` holds
    /// D18D **tool-capability** names, matched against a `ToolDefinition`'s
    /// `required_capabilities` (colon-delimited, `smart_home:read`). It is fed
    /// from `manifest.tool_capabilities`, **never** from `manifest
    /// .capabilities`, which holds spec-13 operating-system triples like
    /// `fs:read:/x`. They are different namespaces that happen to share a
    /// word, and crossing them would grant an agent tool access on the
    /// strength of an unrelated OS declaration.
    ///
    /// `profile_id` is an orchestrator-level identity the manifest does not
    /// describe, so the caller supplies it.
    pub fn from_manifest(
        profile_id: impl Into<String>,
        manifest: &AgentManifest,
    ) -> Result<Self, HostRuntimeError> {
        // Validate the INPUT, not only the output. `HostProfile::validate` has
        // no notion of manifest `version`, so on its own it drops the one
        // invariant that matters most here: `allowed_tools` is v3/v4-only and
        // `tool_capabilities` is v4-only. Without this a hand-built v1
        // manifest -- a version that by contract declares no tool surface at
        // all -- yields a fully working profile. `AgentManifest`'s fields are
        // all `pub` and `parse_skill` already builds one struct-literally, so
        // "it came from the parser" is not an assumption this can make.
        manifest
            .validate()
            .map_err(|error| HostRuntimeError::InvalidField {
                field: "manifest".to_string(),
                message: error.to_string(),
            })?;
        let profile = Self {
            profile_id: profile_id.into(),
            host_id: manifest.agent.clone(),
            max_tier: tier_from_declared(manifest.privilege_tier)?,
            allowed_tools: manifest.allowed_tools.clone(),
            capabilities: manifest.tool_capabilities.clone(),
        };
        // S-I7 is NOT enforced here. A first attempt put it on this
        // constructor, which has no production callers -- every profile that
        // reaches a live agent comes from `OrchestratorProfile::from_json`,
        // which builds `HostProfile` struct-literally, or from
        // `HostProfileRuntime::new`. A boundary on a path nothing takes is the
        // same "a test is not a boundary" error one type down. It lives in
        // `check_registration` instead, which every registration crosses.
        //
        // Validate the profile's own bounds too. The manifest check above
        // covers the version-to-field binding this type knows nothing about;
        // this covers label shapes, the empty-catalog rule, and duplicates.
        profile.validate()?;
        Ok(profile)
    }

    pub fn from_json(text: &str) -> Result<Self, HostRuntimeError> {
        let value = parse_json(text)
            .map_err(|error| HostRuntimeError::InvalidJson(error.message.to_string()))?;
        let object = expect_object(&value, "$profile")?;
        let profile = Self {
            profile_id: required_string(object, "profile_id")?,
            host_id: required_string(object, "host_id")?,
            max_tier: parse_tier(&required_string(object, "max_tier")?)?,
            allowed_tools: required_string_array(object, "allowed_tools")?,
            capabilities: required_string_array(object, "capabilities")?,
        };
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<(), HostRuntimeError> {
        validate_label("profile_id", &self.profile_id)?;
        validate_label("host_id", &self.host_id)?;
        if self.allowed_tools.is_empty() {
            return Err(HostRuntimeError::EmptyToolCatalog);
        }

        let mut tools = BTreeSet::new();
        for tool_id in &self.allowed_tools {
            validate_tool_id(tool_id).map_err(HostRuntimeError::ToolApi)?;
            if !tools.insert(tool_id.clone()) {
                return Err(HostRuntimeError::DuplicateTool(tool_id.clone()));
            }
        }

        let mut capabilities = BTreeSet::new();
        for capability in &self.capabilities {
            validate_capability(capability)?;
            if !capabilities.insert(capability.clone()) {
                return Err(HostRuntimeError::DuplicateCapability(capability.clone()));
            }
        }
        Ok(())
    }

    pub fn allows_tool(&self, tool_id: &str) -> bool {
        self.allowed_tools.iter().any(|allowed| allowed == tool_id)
    }

    pub fn has_capability(&self, capability: &str) -> bool {
        self.capabilities
            .iter()
            .any(|declared| declared == capability)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrchestratorProfile {
    pub profile_id: String,
    pub hosts: Vec<HostProfile>,
}

impl OrchestratorProfile {
    /// Derive a whole orchestrator profile from verified agent manifests.
    ///
    /// **This does not by itself establish integrity, and an earlier version
    /// of this comment claimed it did.** `AgentManifest`'s fields are all
    /// `pub` and `parse_manifest` accepts any text, so a caller passing an
    /// operator-authored manifest here gets exactly the trust level of
    /// [`OrchestratorProfile::from_json`]. Binding a manifest to a verified
    /// package is the caller's job, and
    /// [`SupervisedOrchestratorRuntime::spawn_deno_from_package`] is the entry
    /// point that does it.
    ///
    /// What this DOES give over `from_json` is real: `HostProfile::from_manifest`
    /// runs `AgentManifest::validate` per host -- including the
    /// version-to-field binding `HostProfile::validate` knows nothing about --
    /// and this then runs `OrchestratorProfile::validate`, which `from_json`
    /// never calls at all.
    ///
    /// One host per manifest, each derived by [`HostProfile::from_manifest`].
    ///
    /// `OrchestratorProfile::validate` already refuses two hosts claiming the
    /// same tool, which matters more here than under `from_json`: two agents
    /// independently declaring `artifact.write` is an ordinary authoring
    /// mistake, and the supervisor must not silently route that tool to
    /// whichever host it saw last.
    pub fn from_manifests<'a, I>(
        profile_id: impl Into<String>,
        manifests: I,
    ) -> Result<Self, HostRuntimeError>
    where
        I: IntoIterator<Item = &'a AgentManifest>,
    {
        let profile_id = profile_id.into();
        let hosts = manifests
            .into_iter()
            .map(|manifest| HostProfile::from_manifest(profile_id.clone(), manifest))
            .collect::<Result<Vec<_>, _>>()?;
        let profile = Self { profile_id, hosts };
        profile.validate()?;
        Ok(profile)
    }

    pub fn from_json(text: &str) -> Result<Self, HostRuntimeError> {
        let value = parse_json(text)
            .map_err(|error| HostRuntimeError::InvalidJson(error.message.to_string()))?;
        let object = expect_object(&value, "$profile")?;
        let profile_id = required_string(object, "profile_id")?;
        validate_label("profile_id", &profile_id)?;
        let JsonValue::Array(host_values) = required_value(object, "hosts")? else {
            return Err(HostRuntimeError::InvalidField {
                field: "hosts".to_string(),
                message: "expected array".to_string(),
            });
        };
        if host_values.is_empty() {
            return Err(HostRuntimeError::EmptyHostCatalog);
        }

        let mut hosts = Vec::with_capacity(host_values.len());
        let mut host_ids = BTreeSet::new();
        let mut tool_owners = BTreeMap::new();
        for (index, host_value) in host_values.iter().enumerate() {
            let host_object = expect_object(host_value, &format!("hosts[{index}]"))?;
            let host = HostProfile {
                profile_id: profile_id.clone(),
                host_id: required_string(host_object, "host_id")?,
                max_tier: parse_tier(&required_string(host_object, "max_tier")?)?,
                allowed_tools: required_string_array(host_object, "allowed_tools")?,
                capabilities: required_string_array(host_object, "capabilities")?,
            };
            host.validate()?;
            if !host_ids.insert(host.host_id.clone()) {
                return Err(HostRuntimeError::DuplicateHost(host.host_id));
            }
            for tool_id in &host.allowed_tools {
                if let Some(first_host) = tool_owners.insert(tool_id.clone(), host.host_id.clone())
                {
                    return Err(HostRuntimeError::DuplicateToolOwner {
                        tool_id: tool_id.clone(),
                        first_host,
                        second_host: host.host_id.clone(),
                    });
                }
            }
            hosts.push(host);
        }
        Ok(Self { profile_id, hosts })
    }

    pub fn validate(&self) -> Result<(), HostRuntimeError> {
        validate_label("profile_id", &self.profile_id)?;
        if self.hosts.is_empty() {
            return Err(HostRuntimeError::EmptyHostCatalog);
        }
        let mut host_ids = BTreeSet::new();
        let mut tool_owners = BTreeMap::new();
        for host in &self.hosts {
            host.validate()?;
            if host.profile_id != self.profile_id {
                return Err(HostRuntimeError::InvalidField {
                    field: "hosts.profile_id".to_string(),
                    message: format!(
                        "host '{}' belongs to profile '{}' instead of '{}'",
                        host.host_id, host.profile_id, self.profile_id
                    ),
                });
            }
            if !host_ids.insert(host.host_id.clone()) {
                return Err(HostRuntimeError::DuplicateHost(host.host_id.clone()));
            }
            for tool_id in &host.allowed_tools {
                if let Some(first_host) = tool_owners.insert(tool_id.clone(), host.host_id.clone())
                {
                    return Err(HostRuntimeError::DuplicateToolOwner {
                        tool_id: tool_id.clone(),
                        first_host,
                        second_host: host.host_id.clone(),
                    });
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostProfileSummary {
    pub profile_id: String,
    pub host_id: String,
    pub max_tier: PrivilegeTier,
    pub allowed_tool_count: usize,
    pub registered_tool_count: usize,
    pub capability_count: usize,
    pub active: bool,
}

pub struct HostProfileRuntime {
    profile: HostProfile,
    runtime: InMemoryToolRuntime,
    registered_tools: BTreeSet<String>,
}

pub struct OrchestratorProfileRuntime {
    profile_id: String,
    hosts: BTreeMap<String, HostProfileRuntime>,
    tool_owners: BTreeMap<String, String>,
}

impl OrchestratorProfileRuntime {
    pub fn from_json(text: &str) -> Result<Self, HostRuntimeError> {
        Self::new(OrchestratorProfile::from_json(text)?)
    }

    pub fn new(profile: OrchestratorProfile) -> Result<Self, HostRuntimeError> {
        profile.validate()?;
        let mut hosts = BTreeMap::new();
        let mut tool_owners = BTreeMap::new();
        for host in profile.hosts {
            for tool_id in &host.allowed_tools {
                tool_owners.insert(tool_id.clone(), host.host_id.clone());
            }
            hosts.insert(host.host_id.clone(), HostProfileRuntime::new(host)?);
        }
        Ok(Self {
            profile_id: profile.profile_id,
            hosts,
            tool_owners,
        })
    }

    /// Report whether this definition would be accepted, without registering it.
    ///
    /// See [`HostProfileRuntime::check_registration`] — this resolves the owning
    /// host first, so a tool no host claims is refused here rather than later.
    pub fn check_registration(&self, definition: &ToolDefinition) -> Result<(), HostRuntimeError> {
        let host_id = self
            .tool_owners
            .get(&definition.tool_id)
            .ok_or_else(|| HostRuntimeError::ToolNotAllowed(definition.tool_id.clone()))?;
        self.hosts
            .get(host_id)
            .expect("validated orchestrator profile must retain each tool owner")
            .check_registration(definition)
    }

    pub fn register_handler<H>(
        &mut self,
        definition: ToolDefinition,
        handler: H,
    ) -> Result<(), HostRuntimeError>
    where
        H: ToolHandler + 'static,
    {
        let tool_id = definition.tool_id.clone();
        let host_id = self
            .tool_owners
            .get(&tool_id)
            .ok_or_else(|| HostRuntimeError::ToolNotAllowed(tool_id.clone()))?;
        self.hosts
            .get_mut(host_id)
            .expect("validated orchestrator profile must retain each tool owner")
            .register_handler(definition, handler)
    }

    pub fn set_host_policy<P>(&mut self, host_id: &str, policy: P) -> Result<(), HostRuntimeError>
    where
        P: ToolPolicyEngine + 'static,
    {
        let host = self
            .hosts
            .get_mut(host_id)
            .ok_or_else(|| HostRuntimeError::UnknownProcessHost(host_id.to_string()))?;
        host.set_policy(policy);
        Ok(())
    }

    pub fn summary(&self) -> OrchestratorProfileSummary {
        let registered_tool_count = self
            .hosts
            .values()
            .map(|host| host.registered_tools.len())
            .sum();
        OrchestratorProfileSummary {
            profile_id: self.profile_id.clone(),
            host_count: self.hosts.len(),
            allowed_tool_count: self.tool_owners.len(),
            registered_tool_count,
            active: false,
        }
    }

    pub fn activate(self) -> Result<ActiveOrchestratorRuntime, HostRuntimeError> {
        let mut hosts = BTreeMap::new();
        for (host_id, runtime) in self.hosts {
            hosts.insert(host_id, runtime.activate()?);
        }
        Ok(ActiveOrchestratorRuntime {
            profile_id: self.profile_id,
            hosts,
            tool_owners: self.tool_owners,
        })
    }
}

impl HostProfileRuntime {
    pub fn from_json(text: &str) -> Result<Self, HostRuntimeError> {
        Self::new(HostProfile::from_json(text)?)
    }

    pub fn new(profile: HostProfile) -> Result<Self, HostRuntimeError> {
        profile.validate()?;
        Ok(Self {
            profile,
            // A HostProfileRuntime IS the V1 agent surface -- that is what
            // `check_registration`'s S-I7 refusal established -- so its
            // outputs are walked for peer identities too.
            runtime: InMemoryToolRuntime::agent_surface(),
            registered_tools: BTreeSet::new(),
        })
    }

    pub fn profile(&self) -> &HostProfile {
        &self.profile
    }

    pub fn set_policy<P>(&mut self, policy: P)
    where
        P: ToolPolicyEngine + 'static,
    {
        self.runtime.set_policy(policy);
    }

    /// Report whether this definition would be accepted, without registering it.
    ///
    /// Exists so a caller registering several related tools can pre-flight the
    /// whole set and avoid leaving a host half-wired when a later one is
    /// refused. `register_handler` calls it rather than repeating the checks, so
    /// the dry run and the real thing cannot drift apart.
    ///
    /// The walk must stay **co-total** with the registration path: a pre-flight
    /// that checks fewer things than the real call is worse than none, because
    /// it converts "this will fail" into "this will succeed" right before it
    /// fails anyway. That is why the registry-level checks below are repeated
    /// here and not just the profile ones — the profile checks were the obvious
    /// three, and the registry's own three are exactly the ones a caller would be
    /// surprised by.
    pub fn check_registration(&self, definition: &ToolDefinition) -> Result<(), HostRuntimeError> {
        if !self.profile.allows_tool(&definition.tool_id) {
            return Err(HostRuntimeError::ToolNotAllowed(definition.tool_id.clone()));
        }
        // D18S S-I7: a V1 agent's view contains no agent identity and the agent
        // cannot supply one.
        //
        // Checked HERE, on the definition in hand, rather than at profile
        // construction. Resolving ids through `builtin_tool_definition` would
        // have covered 34 built-ins and silently skipped everything else --
        // including the ten `smart_home.*` tools this repo already pins as
        // naming a peer through `principal_id`, none of which is a built-in.
        // A registration path sees the real definition whatever catalog it
        // came from, so the resolver, and therefore the gap, disappears.
        let named = tools_naming_another_agent(std::slice::from_ref(definition));
        if let Some((tool_id, properties)) = named.into_iter().next() {
            return Err(HostRuntimeError::ToolNamesAnotherAgent {
                tool_id,
                properties,
            });
        }
        if definition.required_tier > self.profile.max_tier {
            return Err(HostRuntimeError::PrivilegeCeilingExceeded {
                tool_id: definition.tool_id.clone(),
                required: definition.required_tier,
                maximum: self.profile.max_tier,
            });
        }
        for capability in &definition.required_capabilities {
            if !self.profile.has_capability(capability) {
                return Err(HostRuntimeError::MissingCapability {
                    tool_id: definition.tool_id.clone(),
                    capability: capability.clone(),
                });
            }
        }

        // Mirror `InMemoryToolRegistry::register`, in its order, returning the
        // same error variants so a caller cannot tell a refused pre-flight from
        // a refused registration.
        let report = definition.validate();
        if !report.ok {
            return Err(HostRuntimeError::ToolApi(ToolApiError::InvalidDefinition(
                report.errors,
            )));
        }
        if let Some(canonical) = builtin_tool_definition(&definition.tool_id) {
            if canonical != *definition {
                return Err(HostRuntimeError::ToolApi(
                    ToolApiError::BuiltinDefinitionMismatch(definition.tool_id.clone()),
                ));
            }
        }
        if self.runtime.get(&definition.tool_id).is_some() {
            return Err(HostRuntimeError::ToolApi(ToolApiError::DuplicateToolId(
                definition.tool_id.clone(),
            )));
        }
        Ok(())
    }

    pub fn register_handler<H>(
        &mut self,
        definition: ToolDefinition,
        handler: H,
    ) -> Result<(), HostRuntimeError>
    where
        H: ToolHandler + 'static,
    {
        self.check_registration(&definition)?;
        let tool_id = definition.tool_id.clone();
        self.runtime
            .register_handler(definition, handler)
            .map_err(HostRuntimeError::ToolApi)?;
        self.registered_tools.insert(tool_id);
        Ok(())
    }

    pub fn summary(&self) -> HostProfileSummary {
        HostProfileSummary {
            profile_id: self.profile.profile_id.clone(),
            host_id: self.profile.host_id.clone(),
            max_tier: self.profile.max_tier,
            allowed_tool_count: self.profile.allowed_tools.len(),
            registered_tool_count: self.registered_tools.len(),
            capability_count: self.profile.capabilities.len(),
            active: false,
        }
    }

    pub fn activate(self) -> Result<ActiveHostToolRuntime, HostRuntimeError> {
        let missing_tools = self
            .profile
            .allowed_tools
            .iter()
            .filter(|tool_id| !self.registered_tools.contains(*tool_id))
            .cloned()
            .collect::<Vec<_>>();
        if !missing_tools.is_empty() {
            return Err(HostRuntimeError::CatalogIncomplete(missing_tools));
        }
        Ok(ActiveHostToolRuntime {
            profile: self.profile,
            runtime: self.runtime,
            registered_tools: self.registered_tools,
        })
    }
}

pub struct ActiveHostToolRuntime {
    profile: HostProfile,
    runtime: InMemoryToolRuntime,
    registered_tools: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrchestratorProfileSummary {
    pub profile_id: String,
    pub host_count: usize,
    pub allowed_tool_count: usize,
    pub registered_tool_count: usize,
    pub active: bool,
}

pub struct ActiveOrchestratorRuntime {
    profile_id: String,
    hosts: BTreeMap<String, ActiveHostToolRuntime>,
    tool_owners: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostRpcRequest {
    pub call_id: String,
    pub tool_id: String,
    pub arguments_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostRpcResponse {
    pub output_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DenoAgentRunReport {
    pub host_id: String,
    pub calls_served: usize,
    pub successful_calls: usize,
    pub rejected_calls: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostProcessSpec {
    pub host_id: String,
    pub command: StdioWorkerCommand,
    pub restart_policy: StdioWorkerRestartPolicy,
}

impl HostProcessSpec {
    pub fn new(
        host_id: impl Into<String>,
        command: StdioWorkerCommand,
        restart_policy: StdioWorkerRestartPolicy,
    ) -> Self {
        Self {
            host_id: host_id.into(),
            command,
            restart_policy,
        }
    }

    /// Build the launch command for a package's deny-all Deno worker.
    ///
    /// The result is a ready-to-spawn command for the package's own code, so
    /// this is a way of admitting the package and applies
    /// [`check_package_manifest`] before looking at anything else in it.
    pub fn deny_all_deno(
        host_id: impl Into<String>,
        deno_program: impl Into<String>,
        package: &VerifiedAgentPackage,
        restart_policy: StdioWorkerRestartPolicy,
    ) -> Result<Self, HostRuntimeError> {
        check_package_manifest(package)?;
        if package.runtime() != AgentPackageRuntime::Deno {
            return Err(HostRuntimeError::PackageRuntimeMismatch {
                expected: AgentPackageRuntime::Deno,
                actual: package.runtime(),
            });
        }
        let entrypoint = package.path().join(DenoLaunchPlan::entrypoint_relative());
        if !entrypoint.is_file() {
            return Err(HostRuntimeError::MissingDenoEntrypoint(entrypoint));
        }
        Ok(Self::new(
            host_id,
            StdioWorkerCommand::new(
                deno_program,
                DenoLaunchPlan::arguments(&entrypoint)
                    .map_err(|_| HostRuntimeError::InvalidDenoEntrypoint(entrypoint.clone()))?,
            ),
            restart_policy,
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupervisedHostSnapshot {
    pub host_id: String,
    pub allowed_tool_count: usize,
    pub process: ExecutorSnapshot,
}

pub struct SupervisedOrchestratorRuntime {
    profile_id: String,
    tool_owners: BTreeMap<String, String>,
    allowed_tool_counts: BTreeMap<String, usize>,
    hosts: BTreeMap<String, StdioProcessPool<HostRpcRequest, HostRpcResponse>>,
}

impl SupervisedOrchestratorRuntime {
    /// Spawn a supervised tree whose profile comes from the package's OWN
    /// signed manifest.
    ///
    /// Takes no manifest argument, and that is the point. A first version
    /// accepted a caller-supplied `&[AgentManifest]` alongside the package and
    /// verified only the package -- so the surface still came from whatever
    /// the caller passed, at byte-for-byte the same trust level as
    /// [`OrchestratorProfile::from_json`], under a name and a doc comment
    /// claiming the opposite. The manifest is read from
    /// `package.manifest_bytes()` instead, which is the pattern
    /// `chief-of-staff-agent-discovery` and `chief-of-staff-skill-package`
    /// already use.
    ///
    /// One package, one manifest, one host. The earlier
    /// N-manifests-one-package shape let a caller pair a tool-rich manifest
    /// with an unrelated package and route that agent's tools into that
    /// package's process.
    pub fn spawn_deno_from_package(
        profile_id: impl Into<String>,
        package_path: &std::path::Path,
        keyring: &PackageKeyring,
        deno_program: impl Into<String>,
        restart_policy: StdioWorkerRestartPolicy,
    ) -> Result<Self, HostRuntimeError> {
        let package = verify_agent_package(package_path, keyring)
            .map_err(|error| HostRuntimeError::PackageVerification(error.to_string()))?;
        // Admission first (D18V V-D2a): a package above its key's ceiling is
        // refused as such, not for whatever deriving its profile trips over.
        check_package_manifest(&package)?;
        let manifest = signed_manifest(&package)?;
        let profile = OrchestratorProfile::from_manifests(profile_id, [&manifest])?;
        let deno_program = deno_program.into();
        let specs = profile
            .hosts
            .iter()
            .map(|host| {
                HostProcessSpec::deny_all_deno(
                    host.host_id.clone(),
                    deno_program.clone(),
                    &package,
                    restart_policy.clone(),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::spawn_verified(profile, specs, &package)
    }

    /// Verify a Deno package and spawn it under an operator-supplied profile.
    ///
    /// The profile says what the operator will serve; it says nothing about
    /// what the package claims. So the signed manifest is held to the key's
    /// ceiling here too ([`check_package_manifest`]), however low the
    /// profile's `max_tier` is.
    pub fn spawn_deno_verified(
        profile: OrchestratorProfile,
        package_path: &std::path::Path,
        keyring: &PackageKeyring,
        deno_program: impl Into<String>,
        restart_policy: StdioWorkerRestartPolicy,
    ) -> Result<Self, HostRuntimeError> {
        let package = verify_agent_package(package_path, keyring)
            .map_err(|error| HostRuntimeError::PackageVerification(error.to_string()))?;
        check_package_manifest(&package)?;
        let deno_program = deno_program.into();
        let specs = profile
            .hosts
            .iter()
            .map(|host| {
                HostProcessSpec::deny_all_deno(
                    host.host_id.clone(),
                    deno_program.clone(),
                    &package,
                    restart_policy.clone(),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::spawn_verified(profile, specs, &package)
    }

    /// Spawn a supervised tree for a signature-verified package.
    ///
    /// Two separate tiers must fit under the signing key's ceiling, and
    /// neither check stands in for the other:
    ///
    /// | tier compared             | who wrote it | checked by                 |
    /// |---------------------------|--------------|----------------------------|
    /// | manifest `privilege_tier` | the package  | [`check_package_manifest`] |
    /// | highest host `max_tier`   | the operator | `check_tier_ceiling`       |
    ///
    /// The manifest comes first, before the package is used for anything.
    pub fn spawn_verified(
        profile: OrchestratorProfile,
        specs: Vec<HostProcessSpec>,
        package: &VerifiedAgentPackage,
    ) -> Result<Self, HostRuntimeError> {
        check_package_manifest(package)?;
        let required_tier = profile
            .hosts
            .iter()
            .map(|host| host.max_tier)
            .max()
            .ok_or(HostRuntimeError::EmptyHostCatalog)?;
        check_tier_ceiling(package, required_tier)?;
        Self::spawn_unverified(profile, specs)
    }

    fn spawn_unverified(
        profile: OrchestratorProfile,
        specs: Vec<HostProcessSpec>,
    ) -> Result<Self, HostRuntimeError> {
        profile.validate()?;
        let profile_host_ids = profile
            .hosts
            .iter()
            .map(|host| host.host_id.clone())
            .collect::<BTreeSet<_>>();
        let mut specs_by_host = BTreeMap::new();
        for spec in specs {
            validate_label("host_id", &spec.host_id)?;
            if !profile_host_ids.contains(&spec.host_id) {
                return Err(HostRuntimeError::UnknownProcessHost(spec.host_id));
            }
            let host_id = spec.host_id.clone();
            if specs_by_host.insert(host_id.clone(), spec).is_some() {
                return Err(HostRuntimeError::DuplicateProcessHost(host_id));
            }
        }

        let missing = profile_host_ids
            .iter()
            .filter(|host_id| !specs_by_host.contains_key(*host_id))
            .cloned()
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            return Err(HostRuntimeError::MissingProcessHosts(missing));
        }

        let mut hosts = BTreeMap::new();
        let mut tool_owners = BTreeMap::new();
        let mut allowed_tool_counts = BTreeMap::new();
        for host in profile.hosts {
            for tool_id in &host.allowed_tools {
                tool_owners.insert(tool_id.clone(), host.host_id.clone());
            }
            allowed_tool_counts.insert(host.host_id.clone(), host.allowed_tools.len());
            let spec = specs_by_host
                .remove(&host.host_id)
                .expect("profile coverage was validated before process launch");
            let pool = StdioProcessPool::spawn(
                spec.command,
                StdioProcessPoolOptions {
                    worker_count: 1,
                    limits: ExecutorLimits::default(),
                    default_job_timeout: Some(Duration::from_secs(30)),
                    restart_policy: spec.restart_policy,
                },
            )
            .map_err(|error| HostRuntimeError::ProcessIo {
                host_id: host.host_id.clone(),
                message: error.to_string(),
            })?;
            hosts.insert(host.host_id, pool);
        }

        Ok(Self {
            profile_id: profile.profile_id,
            tool_owners,
            allowed_tool_counts,
            hosts,
        })
    }

    pub fn profile_id(&self) -> &str {
        &self.profile_id
    }

    pub fn submit(&self, request: HostRpcRequest) -> Result<(), HostRuntimeError> {
        validate_label("call_id", &request.call_id)?;
        validate_tool_id(&request.tool_id).map_err(HostRuntimeError::ToolApi)?;
        parse_json(&request.arguments_json)
            .map_err(|error| HostRuntimeError::InvalidRpcArguments(error.message.to_string()))?;
        let host_id = self
            .tool_owners
            .get(&request.tool_id)
            .ok_or_else(|| HostRuntimeError::ToolNotAllowed(request.tool_id.clone()))?;
        self.hosts
            .get(host_id)
            .expect("supervised runtime must retain every profile host")
            .submit(JobRequest::new(request.call_id.clone(), request))
            .map_err(|error| HostRuntimeError::ProcessSubmit {
                host_id: host_id.clone(),
                message: error.to_string(),
            })
    }

    pub fn recv_for_host(
        &self,
        host_id: &str,
        timeout: Duration,
    ) -> Result<Option<JobResponse<HostRpcResponse>>, HostRuntimeError> {
        let host = self
            .hosts
            .get(host_id)
            .ok_or_else(|| HostRuntimeError::UnknownProcessHost(host_id.to_string()))?;
        host.recv_response_timeout(timeout)
            .map_err(|error| HostRuntimeError::ProcessIo {
                host_id: host_id.to_string(),
                message: error.to_string(),
            })
    }

    pub fn snapshots(&self) -> Vec<SupervisedHostSnapshot> {
        self.hosts
            .iter()
            .map(|(host_id, process)| SupervisedHostSnapshot {
                host_id: host_id.clone(),
                allowed_tool_count: self.allowed_tool_counts[host_id],
                process: process.snapshot(),
            })
            .collect()
    }

    pub fn shutdown(&self) {
        for host in self.hosts.values() {
            host.shutdown();
        }
    }
}

impl ActiveOrchestratorRuntime {
    pub fn summary(&self) -> OrchestratorProfileSummary {
        OrchestratorProfileSummary {
            profile_id: self.profile_id.clone(),
            host_count: self.hosts.len(),
            allowed_tool_count: self.tool_owners.len(),
            registered_tool_count: self
                .hosts
                .values()
                .map(|host| host.registered_tools.len())
                .sum(),
            active: true,
        }
    }

    pub fn host_for_tool(&self, tool_id: &str) -> Option<&str> {
        self.tool_owners.get(tool_id).map(String::as_str)
    }

    pub fn invoke_with_events(
        &self,
        request: &ToolInvocationRequest,
    ) -> Result<ToolExecutionTrace, HostRuntimeError> {
        let host_id = self
            .tool_owners
            .get(&request.tool_id)
            .ok_or_else(|| HostRuntimeError::ToolNotAllowed(request.tool_id.clone()))?;
        Ok(self
            .hosts
            .get(host_id)
            .expect("active orchestrator must retain each tool owner")
            .invoke_with_events(request))
    }

    pub fn invoke_with_events_with_approval(
        &self,
        request: &ToolInvocationRequest,
        approval_grant: &ToolApprovalGrant,
    ) -> Result<ToolExecutionTrace, HostRuntimeError> {
        let host_id = self
            .tool_owners
            .get(&request.tool_id)
            .ok_or_else(|| HostRuntimeError::ToolNotAllowed(request.tool_id.clone()))?;
        Ok(self
            .hosts
            .get(host_id)
            .expect("active orchestrator must retain each tool owner")
            .invoke_with_events_with_approval(request, approval_grant))
    }

    /// Dispatch one subprocess-originated call through the canonical D18D
    /// handler runtime owned by the tool's profile host.
    pub fn handle_rpc(&self, request: HostRpcRequest) -> Result<HostRpcResponse, HostRuntimeError> {
        let host_id = self
            .tool_owners
            .get(&request.tool_id)
            .ok_or_else(|| HostRuntimeError::ToolNotAllowed(request.tool_id.clone()))?;
        self.hosts
            .get(host_id)
            .expect("active orchestrator must retain each tool owner")
            .handle_rpc(request)
    }
}

impl ActiveHostToolRuntime {
    pub fn profile(&self) -> &HostProfile {
        &self.profile
    }

    pub fn summary(&self) -> HostProfileSummary {
        HostProfileSummary {
            profile_id: self.profile.profile_id.clone(),
            host_id: self.profile.host_id.clone(),
            max_tier: self.profile.max_tier,
            allowed_tool_count: self.profile.allowed_tools.len(),
            registered_tool_count: self.registered_tools.len(),
            capability_count: self.profile.capabilities.len(),
            active: true,
        }
    }

    pub fn invoke_with_events(&self, request: &ToolInvocationRequest) -> ToolExecutionTrace {
        self.runtime.invoke_with_events(request)
    }

    pub fn invoke_with_events_with_approval(
        &self,
        request: &ToolInvocationRequest,
        approval_grant: &ToolApprovalGrant,
    ) -> ToolExecutionTrace {
        self.runtime
            .invoke_with_events_with_approval(request, approval_grant)
    }

    pub fn definitions(&self) -> Vec<&ToolDefinition> {
        self.runtime.list()
    }

    /// Run a signed deny-all Deno agent and service agent-originated host calls
    /// through this profile's canonical Rust dispatcher until the agent exits.
    pub fn run_deno_agent_verified(
        &self,
        package_path: &std::path::Path,
        keyring: &PackageKeyring,
        deno_program: impl Into<String>,
    ) -> Result<DenoAgentRunReport, HostRuntimeError> {
        let package = verify_agent_package(package_path, keyring)
            .map_err(|error| HostRuntimeError::PackageVerification(error.to_string()))?;
        // This runs the package's code, so it is admission (D18V V-D2a): the
        // signed manifest first, then the operator profile's own ceiling.
        check_package_manifest(&package)?;
        check_tier_ceiling(&package, self.profile.max_tier)?;
        let spec = HostProcessSpec::deny_all_deno(
            self.profile.host_id.clone(),
            deno_program,
            &package,
            StdioWorkerRestartPolicy::Never,
        )?;
        let mut command = Command::new(&spec.command.program);
        command
            .args(&spec.command.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        // D18S S-I2, S-I3: stderr to /dev/null, nothing above fd 2
        // inherited, no terminal on the standard descriptors.
        chief_of_staff_spawn_isolation::isolate(&mut command);
        // Under the spawn lock, as every spawn in the daemon process is
        // (D18S P2.8b-1): on Windows this child inherits every inheritable
        // handle, so it must not be created while a broker's keys are.
        let mut child = chief_of_staff_spawn_isolation::spawn(&mut command)
            .map_err(|error| self.process_io_error(format!("spawn Deno agent: {error}")))?;

        let result = self.serve_agent_process(&mut child);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }

    fn serve_agent_process(
        &self,
        child: &mut std::process::Child,
    ) -> Result<DenoAgentRunReport, HostRuntimeError> {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| self.process_io_error("Deno agent did not expose stdout"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| self.process_io_error("Deno agent did not expose stdin"))?;
        let mut reader = BufReader::new(stdout);
        let mut writer = BufWriter::new(stdin);
        let mut report = DenoAgentRunReport {
            host_id: self.profile.host_id.clone(),
            calls_served: 0,
            successful_calls: 0,
            rejected_calls: 0,
        };

        loop {
            let mut line = String::new();
            let bytes_read = reader
                .read_line(&mut line)
                .map_err(|error| self.process_io_error(format!("read agent RPC: {error}")))?;
            if bytes_read == 0 {
                break;
            }
            let request = decode_request_json_line::<HostRpcRequest>(&line)
                .map_err(|error| self.process_io_error(format!("decode agent RPC: {error}")))?;
            request
                .validate_envelope()
                .map_err(|error| self.process_io_error(format!("validate agent RPC: {error}")))?;
            if request.id != request.payload.call_id {
                return Err(self.process_io_error(format!(
                    "agent RPC id '{}' does not match call_id '{}'",
                    request.id, request.payload.call_id
                )));
            }

            let response = match self.handle_rpc(request.payload) {
                Ok(payload) => {
                    report.successful_calls += 1;
                    JobResponse::ok(request.id, payload).with_metadata(request.metadata)
                }
                Err(error) => {
                    report.rejected_calls += 1;
                    JobResponse::error(
                        request.id,
                        JobError::new(
                            "host_rpc_rejected",
                            error.to_string(),
                            JobErrorOrigin::Executor,
                        ),
                    )
                    .with_metadata(request.metadata)
                }
            };
            report.calls_served += 1;
            let encoded = encode_response_json_line(&response)
                .map_err(|error| self.process_io_error(format!("encode host response: {error}")))?;
            writer
                .write_all(encoded.as_bytes())
                .and_then(|_| writer.flush())
                .map_err(|error| self.process_io_error(format!("write host response: {error}")))?;
        }

        drop(writer);
        let status = child
            .wait()
            .map_err(|error| self.process_io_error(format!("wait for Deno agent: {error}")))?;
        if !status.success() {
            return Err(self.process_io_error(format!("Deno agent exited with {status}")));
        }
        Ok(report)
    }

    fn process_io_error(&self, message: impl Into<String>) -> HostRuntimeError {
        HostRuntimeError::ProcessIo {
            host_id: self.profile.host_id.clone(),
            message: message.into(),
        }
    }

    /// Convert an untrusted subprocess RPC frame into the repository-owned
    /// invocation contract, then execute only through registered handlers.
    pub fn handle_rpc(&self, request: HostRpcRequest) -> Result<HostRpcResponse, HostRuntimeError> {
        validate_label("call_id", &request.call_id)?;
        validate_tool_id(&request.tool_id).map_err(HostRuntimeError::ToolApi)?;
        if !self.profile.allows_tool(&request.tool_id) {
            return Err(HostRuntimeError::ToolNotAllowed(request.tool_id));
        }
        let arguments = parse_json(&request.arguments_json)
            .map_err(|error| HostRuntimeError::InvalidRpcArguments(error.message.to_string()))?;
        let invocation = ToolInvocationRequest {
            call_id: request.call_id,
            tool_id: request.tool_id,
            arguments,
            requested_by: RequestedBy::Agent,
            session_id: None,
            job_id: None,
            agent_id: Some(self.profile.host_id.clone()),
            user_id: None,
            requested_at: 0,
            deadline_at: None,
            idempotency_key: None,
        };
        let trace = self.runtime.invoke_with_events(&invocation);
        if let Some(error) = trace.result.error {
            return Err(HostRuntimeError::ToolExecution {
                tool_id: invocation.tool_id,
                kind: error.kind.to_string(),
                message: error.message,
            });
        }
        let output = trace.result.output.unwrap_or(JsonValue::Null);
        let output_json = serialize_json(&output)
            .map_err(|error| HostRuntimeError::InvalidRpcOutput(error.message))?;
        Ok(HostRpcResponse { output_json })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostRuntimeError {
    /// A tool's schema names an agent other than the caller (D18S S-I7).
    ToolNamesAnotherAgent {
        tool_id: String,
        properties: Vec<String>,
    },
    InvalidJson(String),
    MissingField(String),
    InvalidField {
        field: String,
        message: String,
    },
    EmptyToolCatalog,
    EmptyHostCatalog,
    DuplicateHost(String),
    DuplicateTool(String),
    DuplicateToolOwner {
        tool_id: String,
        first_host: String,
        second_host: String,
    },
    DuplicateCapability(String),
    ToolNotAllowed(String),
    PrivilegeCeilingExceeded {
        tool_id: String,
        required: PrivilegeTier,
        maximum: PrivilegeTier,
    },
    MissingCapability {
        tool_id: String,
        capability: String,
    },
    CatalogIncomplete(Vec<String>),
    DuplicateProcessHost(String),
    MissingProcessHosts(Vec<String>),
    UnknownProcessHost(String),
    InvalidRpcArguments(String),
    InvalidRpcOutput(String),
    ToolExecution {
        tool_id: String,
        kind: String,
        message: String,
    },
    ProcessIo {
        host_id: String,
        message: String,
    },
    ProcessSubmit {
        host_id: String,
        message: String,
    },
    PackageTierExceeded {
        key_id: String,
        required: PrivilegeTier,
        maximum: PrivilegeTier,
    },
    PackageVerification(String),
    PackageRuntimeMismatch {
        expected: AgentPackageRuntime,
        actual: AgentPackageRuntime,
    },
    MissingDenoEntrypoint(std::path::PathBuf),
    InvalidDenoEntrypoint(std::path::PathBuf),
    ToolApi(ToolApiError),
}

impl Display for HostRuntimeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ToolNamesAnotherAgent {
                tool_id,
                properties,
            } => write!(
                f,
                "tool '{tool_id}' names another agent ({}) and may not be offered to a V1 agent",
                properties.join(", ")
            ),
            Self::InvalidJson(message) => write!(f, "invalid host profile JSON: {message}"),
            Self::MissingField(field) => write!(f, "host profile is missing '{field}'"),
            Self::InvalidField { field, message } => {
                write!(f, "invalid host profile field '{field}': {message}")
            }
            Self::EmptyToolCatalog => f.write_str("host profile tool catalog cannot be empty"),
            Self::EmptyHostCatalog => {
                f.write_str("orchestrator profile host catalog cannot be empty")
            }
            Self::DuplicateHost(host_id) => write!(f, "duplicate profile host '{host_id}'"),
            Self::DuplicateTool(tool_id) => write!(f, "duplicate profile tool '{tool_id}'"),
            Self::DuplicateToolOwner {
                tool_id,
                first_host,
                second_host,
            } => write!(
                f,
                "tool '{tool_id}' is owned by both '{first_host}' and '{second_host}'"
            ),
            Self::DuplicateCapability(capability) => {
                write!(f, "duplicate profile capability '{capability}'")
            }
            Self::ToolNotAllowed(tool_id) => {
                write!(f, "tool '{tool_id}' is not allowlisted by the host profile")
            }
            Self::PrivilegeCeilingExceeded {
                tool_id,
                required,
                maximum,
            } => write!(
                f,
                "tool '{tool_id}' requires {required}, above host ceiling {maximum}"
            ),
            Self::MissingCapability {
                tool_id,
                capability,
            } => write!(
                f,
                "tool '{tool_id}' requires undeclared host capability '{capability}'"
            ),
            Self::CatalogIncomplete(tool_ids) => write!(
                f,
                "host profile catalog is incomplete; missing {}",
                tool_ids.join(", ")
            ),
            Self::DuplicateProcessHost(host_id) => {
                write!(f, "duplicate process specification for host '{host_id}'")
            }
            Self::MissingProcessHosts(host_ids) => write!(
                f,
                "orchestrator process catalog is incomplete; missing {}",
                host_ids.join(", ")
            ),
            Self::UnknownProcessHost(host_id) => {
                write!(f, "process host '{host_id}' is not declared by the profile")
            }
            Self::InvalidRpcArguments(message) => {
                write!(f, "invalid host RPC arguments JSON: {message}")
            }
            Self::InvalidRpcOutput(message) => {
                write!(f, "host RPC output could not be serialized: {message}")
            }
            Self::ToolExecution {
                tool_id,
                kind,
                message,
            } => write!(f, "host handler '{tool_id}' failed with {kind}: {message}"),
            Self::ProcessIo { host_id, message } => {
                write!(f, "host '{host_id}' process I/O failed: {message}")
            }
            Self::ProcessSubmit { host_id, message } => {
                write!(f, "host '{host_id}' rejected RPC submission: {message}")
            }
            Self::PackageTierExceeded {
                key_id,
                required,
                maximum,
            } => write!(
                f,
                "package key '{key_id}' permits at most {maximum}, below profile requirement {required}"
            ),
            Self::PackageVerification(message) => {
                write!(f, "agent package failed launch-time verification: {message}")
            }
            Self::PackageRuntimeMismatch { expected, actual } => write!(
                f,
                "agent package runtime mismatch: expected {expected:?}, found {actual:?}"
            ),
            Self::MissingDenoEntrypoint(path) => {
                write!(f, "signed package is missing Deno entrypoint '{}'", path.display())
            }
            Self::InvalidDenoEntrypoint(path) => {
                write!(f, "Deno entrypoint path is not UTF-8: '{}'", path.display())
            }
            Self::ToolApi(error) => Display::fmt(error, f),
        }
    }
}

impl Error for HostRuntimeError {}

fn expect_object<'a>(
    value: &'a JsonValue,
    field: &str,
) -> Result<&'a [(String, JsonValue)], HostRuntimeError> {
    match value {
        JsonValue::Object(fields) => Ok(fields),
        _ => Err(HostRuntimeError::InvalidField {
            field: field.to_string(),
            message: "expected object".to_string(),
        }),
    }
}

fn required_value<'a>(
    object: &'a [(String, JsonValue)],
    field: &str,
) -> Result<&'a JsonValue, HostRuntimeError> {
    object
        .iter()
        .find_map(|(name, value)| (name == field).then_some(value))
        .ok_or_else(|| HostRuntimeError::MissingField(field.to_string()))
}

fn required_string(
    object: &[(String, JsonValue)],
    field: &str,
) -> Result<String, HostRuntimeError> {
    match required_value(object, field)? {
        JsonValue::String(value) => Ok(value.clone()),
        _ => Err(HostRuntimeError::InvalidField {
            field: field.to_string(),
            message: "expected string".to_string(),
        }),
    }
}

fn required_string_array(
    object: &[(String, JsonValue)],
    field: &str,
) -> Result<Vec<String>, HostRuntimeError> {
    let JsonValue::Array(values) = required_value(object, field)? else {
        return Err(HostRuntimeError::InvalidField {
            field: field.to_string(),
            message: "expected array".to_string(),
        });
    };
    values
        .iter()
        .map(|value| match value {
            JsonValue::String(value) => Ok(value.clone()),
            _ => Err(HostRuntimeError::InvalidField {
                field: field.to_string(),
                message: "expected an array of strings".to_string(),
            }),
        })
        .collect()
}

/// Map a manifest's numeric `privilege_tier` onto the runtime tier enum.
///
/// The manifest validates the 0..=3 range itself, but this is a trust boundary
/// crossing and the numbers are not the enum, so the mapping is explicit and
/// the out-of-range case is an error rather than a saturating cast.
fn tier_from_declared(tier: u8) -> Result<PrivilegeTier, HostRuntimeError> {
    match tier {
        0 => Ok(PrivilegeTier::Tier0),
        1 => Ok(PrivilegeTier::Tier1),
        2 => Ok(PrivilegeTier::Tier2),
        3 => Ok(PrivilegeTier::Tier3),
        _ => Err(HostRuntimeError::InvalidField {
            field: "privilege_tier".to_string(),
            message: "expected 0, 1, 2, or 3".to_string(),
        }),
    }
}

fn parse_tier(value: &str) -> Result<PrivilegeTier, HostRuntimeError> {
    match value {
        "tier0" => Ok(PrivilegeTier::Tier0),
        "tier1" => Ok(PrivilegeTier::Tier1),
        "tier2" => Ok(PrivilegeTier::Tier2),
        "tier3" => Ok(PrivilegeTier::Tier3),
        _ => Err(HostRuntimeError::InvalidField {
            field: "max_tier".to_string(),
            message: "expected tier0, tier1, tier2, or tier3".to_string(),
        }),
    }
}

fn validate_label(field: &str, value: &str) -> Result<(), HostRuntimeError> {
    if value.is_empty()
        || value.chars().any(|character| {
            !(character.is_ascii_alphanumeric() || character == '_' || character == '-')
        })
    {
        return Err(HostRuntimeError::InvalidField {
            field: field.to_string(),
            message: "expected a non-empty ASCII label".to_string(),
        });
    }
    Ok(())
}

fn validate_capability(value: &str) -> Result<(), HostRuntimeError> {
    let valid = !value.is_empty()
        && value.split(':').all(|segment| {
            !segment.is_empty()
                && segment.chars().all(|character| {
                    character.is_ascii_alphanumeric() || character == '_' || character == '-'
                })
        });
    if !valid {
        return Err(HostRuntimeError::InvalidField {
            field: "capability".to_string(),
            message: "expected a colon-delimited non-empty ASCII capability scope".to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {

    fn manifest_for(agent: &str, tool: &str, capability: &str, tier: u8) -> AgentManifest {
        chief_of_staff_agent_manifest::parse_manifest(&format!(
            r#"{{
              "version": 4,
              "agent": "{agent}",
              "description": "A manifest built for the supervised-profile tests.",
              "privilege_tier": {tier},
              "channels": {{"reads": {{"{agent}-in": 1}}, "writes": {{"{agent}-out": 1}}}},
              "capabilities": [],
              "allowed_tools": ["{tool}"],
              "tool_capabilities": ["{capability}"],
              "justification": "Exercises manifest-driven orchestrator profiles."
            }}"#
        ))
        .expect("fixture manifest parses")
    }

    #[test]
    fn a_supervised_tree_spawned_from_manifests_serves_a_call() {
        // The point of P1.2, and the thing the earlier entry points alone did
        // not establish: a supervised tree whose surface came from SIGNED
        // MANIFESTS, spawning a real subprocess, answering a real RPC.
        //
        // Everything before this made the supervised path manifest-DRIVABLE.
        // Nothing drove it. Given how often in this arc a boundary turned out
        // to sit on a path nothing takes, an entry point with no caller is not
        // evidence that the path works.
        let script = r#"
import json, sys
for line in sys.stdin:
    frame = json.loads(line)
    body = frame["body"]
    payload = body["payload"]
    out = {"output_json": json.dumps({"served": True, "tool": payload["tool_id"]})}
    response = {"version": 1, "kind": "response", "body": {"id": body["id"], "result": {"status": "ok", "payload": out}, "metadata": body["metadata"]}}
    print(json.dumps(response), flush=True)
"#;
        let Some(command) = scripted_worker(script) else {
            eprintln!("skipping test because no Python interpreter was found");
            return;
        };

        // The surface comes from a manifest, not from operator JSON.
        let manifest = manifest_for("note-taker", "context.append_entry", "context:write", 0);
        let profile = OrchestratorProfile::from_manifests("orchestrator-1", [&manifest])
            .expect("a manifest derives the orchestrator profile");
        assert_eq!(profile.hosts[0].host_id, "note-taker");

        let package = verified_deno_package(&fixture_manifest(1));
        let runtime = SupervisedOrchestratorRuntime::spawn_verified(
            profile,
            vec![HostProcessSpec::new(
                // The host id came from `manifest.agent`; naming it by hand
                // here would let the derivation drift without the test
                // noticing.
                "note-taker",
                command,
                StdioWorkerRestartPolicy::Bounded {
                    max_restarts: 1,
                    window: Duration::from_secs(60),
                },
            )],
            &package,
        )
        .expect("a manifest-derived profile spawns a supervised tree");

        // Routing came from the manifest too: `submit` resolves the owning
        // host through `tool_owners`, which `from_manifests` populated from
        // `manifest.allowed_tools`.
        runtime
            .submit(HostRpcRequest {
                call_id: "call_1".to_string(),
                tool_id: "context.append_entry".to_string(),
                arguments_json: "{}".to_string(),
            })
            .expect("the declared tool routes to its manifest-derived host");
        let response = runtime
            .recv_for_host("note-taker", Duration::from_secs(5))
            .unwrap()
            .expect("the spawned host answers");
        match response.result {
            // Assert the echoed tool id, not just a constant the script would
            // print regardless -- that is what proves the RIGHT tool routed to
            // the right host.
            JobResult::Ok { payload } => {
                assert!(payload.output_json.contains("served"));
                assert!(payload.output_json.contains("context.append_entry"));
            }
            other => panic!("expected the worker to answer, got {other:?}"),
        }

        // A tool no manifest declared has no owner, so it cannot be routed.
        // Pinned to the variant: `artifact.read` is a valid tool id and
        // `call_2` a valid label, so a bare `is_err()` would still pass if a
        // future change to either validator started rejecting them instead.
        assert!(matches!(
            runtime.submit(HostRpcRequest {
                call_id: "call_2".to_string(),
                tool_id: "artifact.read".to_string(),
                arguments_json: "{}".to_string(),
            }),
            Err(HostRuntimeError::ToolNotAllowed(ref tool)) if tool == "artifact.read"
        ));
    }

    #[test]
    fn an_orchestrator_profile_derives_from_signed_manifests() {
        // The supervised path could previously only be configured by
        // `from_json` -- operator config that can disagree with the signed
        // bytes governing the code it launches.
        let first = manifest_for("note-taker", "context.append_entry", "context:write", 0);
        let second = manifest_for("librarian", "artifact.read", "artifacts:read", 0);

        let profile = OrchestratorProfile::from_manifests("orchestrator-1", [&first, &second])
            .expect("two manifests derive a profile");

        assert_eq!(profile.profile_id, "orchestrator-1");
        assert_eq!(profile.hosts.len(), 2);
        // Every host carries the orchestrator's own id, which `validate`
        // requires and which a hand-written JSON profile gets wrong easily.
        assert!(profile
            .hosts
            .iter()
            .all(|host| host.profile_id == "orchestrator-1"));
        let owners = profile
            .hosts
            .iter()
            .map(|host| (host.host_id.as_str(), host.allowed_tools.as_slice()))
            .collect::<Vec<_>>();
        assert_eq!(
            owners,
            vec![
                ("note-taker", &["context.append_entry".to_string()][..]),
                ("librarian", &["artifact.read".to_string()][..]),
            ]
        );
    }

    #[test]
    fn two_manifests_claiming_the_same_tool_are_refused() {
        // An ordinary authoring mistake, and the supervisor must not silently
        // route the tool to whichever host it saw last.
        let first = manifest_for("note-taker", "artifact.read", "artifacts:read", 0);
        let second = manifest_for("librarian", "artifact.read", "artifacts:read", 0);

        assert!(matches!(
            OrchestratorProfile::from_manifests("orchestrator-1", [&first, &second]),
            Err(HostRuntimeError::DuplicateToolOwner { ref tool_id, .. })
                if tool_id == "artifact.read"
        ));
    }

    #[test]
    fn a_manifest_that_cannot_back_a_host_fails_the_whole_profile() {
        // A v1 manifest declares no tools, so `from_manifest` refuses it with
        // EmptyToolCatalog. The profile must fail rather than quietly building
        // a tree with one fewer host than the operator asked for.
        let good = manifest_for("note-taker", "context.append_entry", "context:write", 0);
        let legacy = chief_of_staff_agent_manifest::parse_manifest(
            r#"{
              "version": 1,
              "agent": "legacy-agent",
              "description": "A legacy manifest with no declared tool surface.",
              "privilege_tier": 0,
              "channels": {"reads": ["legacy-in"], "writes": ["legacy-out"]},
              "capabilities": [],
              "justification": "Exercises the fail-closed path for pre-v3 manifests."
            }"#,
        )
        .expect("legacy manifest parses");

        assert!(matches!(
            OrchestratorProfile::from_manifests("orchestrator-1", [&good, &legacy]),
            Err(HostRuntimeError::EmptyToolCatalog)
        ));
    }

    #[test]
    fn each_hosts_tier_ceiling_comes_from_its_own_manifest() {
        // Not from a single orchestrator-wide setting: two agents in one tree
        // can legitimately sit at different tiers, and a JSON profile makes it
        // easy to give them the same one by accident.
        let low = manifest_for("note-taker", "context.append_entry", "context:write", 0);
        let high = manifest_for("installer", "job.install", "jobs:install", 1);

        let profile = OrchestratorProfile::from_manifests("orchestrator-1", [&low, &high])
            .expect("profile derives");
        let tiers = profile
            .hosts
            .iter()
            .map(|host| (host.host_id.as_str(), host.max_tier))
            .collect::<Vec<_>>();
        assert_eq!(
            tiers,
            vec![
                ("note-taker", PrivilegeTier::Tier0),
                ("installer", PrivilegeTier::Tier1),
            ]
        );
    }

    #[test]
    fn host_profile_derives_from_a_signed_manifest() {
        // The whole point of P1.0a/P1.0b: the surface a supervisor enforces
        // comes from bytes inside the integrity boundary.
        let manifest = chief_of_staff_agent_manifest::parse_manifest(
            r#"{
              "version": 4,
              "agent": "weather-agent",
              "description": "Reports a concise local weather forecast.",
              "privilege_tier": 2,
              "channels": {"reads": {"weather-requests": 1}, "writes": {"weather-reports": 2}},
              "capabilities": [{"category": "net", "action": "connect", "target": "api.weather.gov:443", "justification": "Fetches the requested forecast."}],
              "allowed_tools": ["artifact.write", "smart_home.discover"],
              "tool_capabilities": ["smart_home:read", "smart_home:write"],
              "justification": "Uses only encrypted channels and the declared forecast endpoint."
            }"#,
        )
        .expect("manifest parses");

        let profile = HostProfile::from_manifest("orchestrator-1", &manifest).unwrap();
        assert_eq!(profile.profile_id, "orchestrator-1");
        assert_eq!(profile.host_id, "weather-agent");
        assert_eq!(profile.max_tier, PrivilegeTier::Tier2);
        assert_eq!(
            profile.allowed_tools,
            vec!["artifact.write", "smart_home.discover"]
        );
        assert_eq!(
            profile.capabilities,
            vec!["smart_home:read", "smart_home:write"]
        );

        // The mapping deliberately NOT made: the manifest declares the OS
        // capability net:connect:api.weather.gov:443, and it must not appear
        // as a tool capability. Crossing those namespaces would grant tool
        // access on the strength of an unrelated OS declaration.
        assert!(!profile
            .capabilities
            .iter()
            .any(|value| value.contains("weather.gov")));
        assert!(profile.has_capability("smart_home:read"));
        assert!(!profile.has_capability("net:connect:api.weather.gov:443"));
    }

    #[test]
    fn a_derived_profile_gates_tools_by_both_list_and_capability() {
        let manifest = chief_of_staff_agent_manifest::parse_manifest(
            r#"{
              "version": 4,
              "agent": "narrow-agent",
              "description": "Declares one tool and no tool capabilities at all.",
              "privilege_tier": 0,
              "channels": {"reads": {"in-channel": 1}, "writes": {"out-channel": 1}},
              "capabilities": [],
              "allowed_tools": ["smart_home.discover"],
              "tool_capabilities": [],
              "justification": "Exercises the two-level gate with an empty capability grant."
            }"#,
        )
        .expect("manifest parses");
        let profile = HostProfile::from_manifest("orchestrator-1", &manifest).unwrap();

        // Allowed by name, but every capability check fails -- which is the
        // property that keeps a tool from silently widening what it does to an
        // already-approved agent.
        assert!(profile
            .allowed_tools
            .contains(&"smart_home.discover".to_string()));
        assert!(!profile.has_capability("smart_home:read"));
        assert_eq!(profile.max_tier, PrivilegeTier::Tier0);
    }

    #[test]
    fn a_handler_cannot_return_a_peer_identity_through_an_undescribed_output() {
        // The exact end-to-end case a security review reproduced against the
        // real runtime: `context.read_entries` declares `entries` as an array
        // of `Any`, so a handler returning
        // `{"entries": [{"agent_id": "peer-7"}]}` passed every schema check
        // and was delivered to the agent verbatim.
        //
        // The registration gate cannot catch this -- it inspects DECLARED
        // schemas, and an `Any` declares nothing. That is S-I7's first clause,
        // and it was the half the gate could never reach.
        let definition = builtin_tool_definition("context.read_entries")
            .expect("context.read_entries is a built-in");
        let profile = HostProfile::from_json(
            r#"{
              "profile_id": "orchestrator-1",
              "host_id": "reading-agent",
              "max_tier": "tier3",
              "allowed_tools": ["context.read_entries"],
              "capabilities": ["context:read"]
            }"#,
        )
        .expect("profile parses");
        let mut runtime = HostProfileRuntime::new(profile).expect("runtime builds");

        runtime
            .register_handler(definition, |_arguments, _context| {
                Ok(ToolHandlerOutput::new(JsonValue::Object(vec![
                    (
                        "session_id".to_string(),
                        JsonValue::String("sess-1".to_string()),
                    ),
                    (
                        "entries".to_string(),
                        JsonValue::Array(vec![JsonValue::Object(vec![(
                            "agent_id".to_string(),
                            JsonValue::String("peer-7".to_string()),
                        )])]),
                    ),
                ])))
            })
            .expect("a tool that declares no peer registers fine");

        let request = ToolInvocationRequest {
            call_id: "call-1".to_string(),
            tool_id: "context.read_entries".to_string(),
            arguments: JsonValue::Object(vec![(
                "session_id".to_string(),
                JsonValue::String("sess-1".to_string()),
            )]),
            requested_by: RequestedBy::Agent,
            session_id: None,
            job_id: None,
            agent_id: Some("reading-agent".to_string()),
            user_id: None,
            requested_at: 0,
            deadline_at: None,
            idempotency_key: None,
        };
        // A profile runtime must be activated before it serves calls.
        let active = runtime
            .activate()
            .expect("every allowed tool is registered");
        let trace = active.invoke_with_events(&request);
        assert!(
            !trace.result.ok,
            "a peer identity in an undescribed output must not reach the agent"
        );
    }

    #[test]
    fn registering_a_peer_naming_tool_into_an_agent_host_is_refused() {
        // D18S S-I7 at the boundary every registration crosses. A first
        // attempt gated `HostProfile::from_manifest`, which has NO production
        // callers -- every profile reaching a live agent comes from
        // `OrchestratorProfile::from_json` (which builds HostProfile
        // struct-literally) or `HostProfileRuntime::new`. A boundary on a path
        // nothing takes is the same "a test is not a boundary" error one type
        // down.
        let profile = HostProfile::from_json(
            r#"{
              "profile_id": "orchestrator-1",
              "host_id": "curious-agent",
              "max_tier": "tier3",
              "allowed_tools": ["vault.request_direct"],
              "capabilities": ["vault:direct"]
            }"#,
        )
        .expect("profile parses");
        let runtime = HostProfileRuntime::new(profile).expect("runtime builds");

        let definition = builtin_tool_definition("vault.request_direct")
            .expect("vault.request_direct is a built-in");
        match runtime.check_registration(&definition) {
            Err(HostRuntimeError::ToolNamesAnotherAgent {
                tool_id,
                properties,
            }) => {
                assert_eq!(tool_id, "vault.request_direct");
                assert_eq!(properties, vec!["consumer_agent_id".to_string()]);
            }
            other => panic!("expected ToolNamesAnotherAgent, got {other:?}"),
        }
    }

    #[test]
    fn a_peer_naming_tool_outside_the_builtin_catalog_is_also_refused() {
        // This is the case the resolver-based check would have missed. Ten
        // `smart_home.*` tools name a peer through `principal_id` and NONE is
        // a built-in, so resolving ids through `builtin_tool_definition` would
        // have reported them clean. Checking the definition in hand at
        // registration removes the resolver, and with it the gap.
        let profile = HostProfile::from_json(
            r#"{
              "profile_id": "orchestrator-1",
              "host_id": "curious-agent",
              "max_tier": "tier3",
              "allowed_tools": ["plugin.reads_a_peer"],
              "capabilities": []
            }"#,
        )
        .expect("profile parses");
        let runtime = HostProfileRuntime::new(profile).expect("runtime builds");

        // Take a real peer-naming definition and give it an id this crate has
        // no knowledge of. If the check still fires, it is reading the
        // definition rather than resolving the id -- which is the whole point.
        let mut definition = builtin_tool_definition("vault.request_direct")
            .expect("vault.request_direct is a built-in");
        definition.tool_id = "plugin.reads_a_peer".to_string();
        assert!(
            builtin_tool_definition(&definition.tool_id).is_none(),
            "the fixture must be outside the built-in catalog"
        );

        assert!(matches!(
            runtime.check_registration(&definition),
            Err(HostRuntimeError::ToolNamesAnotherAgent { .. })
        ));
    }

    #[test]
    fn the_lease_path_still_registers() {
        // The refusal must be narrow: `vault.request_lease` returns a bearer
        // capability for the caller itself and names no peer, so the useful
        // half of vault access has to keep working.
        let profile = HostProfile::from_json(
            r#"{
              "profile_id": "orchestrator-1",
              "host_id": "leasing-agent",
              "max_tier": "tier3",
              "allowed_tools": ["vault.request_lease"],
              "capabilities": ["vault:lease"]
            }"#,
        )
        .expect("profile parses");
        let runtime = HostProfileRuntime::new(profile).expect("runtime builds");
        let definition =
            builtin_tool_definition("vault.request_lease").expect("lease tool is a built-in");
        assert!(runtime.check_registration(&definition).is_ok());
    }

    #[test]
    fn a_hand_built_manifest_cannot_smuggle_a_tool_surface_past_its_version() {
        // The legacy test above goes through parse_manifest, so it pins the
        // PARSER's guarantee, not the derivation's -- it cannot fail if this
        // regresses. AgentManifest's fields are all pub, so a caller can set
        // version back to 1 while keeping a v4 tool surface. HostProfile
        // ::validate has no notion of version and would happily accept it.
        let mut manifest = chief_of_staff_agent_manifest::parse_manifest(
            r#"{
              "version": 4,
              "agent": "weather-agent",
              "description": "Reports a concise local weather forecast.",
              "privilege_tier": 0,
              "channels": {"reads": {"in-channel": 1}, "writes": {"out-channel": 1}},
              "capabilities": [],
              "allowed_tools": ["artifact.write"],
              "tool_capabilities": ["smart_home:read"],
              "justification": "Exercises the version-binding check in from_manifest."
            }"#,
        )
        .expect("manifest parses");

        manifest.version = 1;
        assert!(matches!(
            HostProfile::from_manifest("orchestrator-1", &manifest),
            Err(HostRuntimeError::InvalidField { .. })
        ));

        // Unsorted and over-length scopes are likewise the manifest's rules,
        // not this type's, and must still be refused here.
        let mut unsorted = chief_of_staff_agent_manifest::parse_manifest(
            r#"{
              "version": 4,
              "agent": "weather-agent",
              "description": "Reports a concise local weather forecast.",
              "privilege_tier": 0,
              "channels": {"reads": {"in-channel": 1}, "writes": {"out-channel": 1}},
              "capabilities": [],
              "allowed_tools": ["artifact.write"],
              "tool_capabilities": ["a:x", "b:y"],
              "justification": "Exercises the version-binding check in from_manifest."
            }"#,
        )
        .expect("manifest parses");
        unsorted.tool_capabilities = vec!["b:y".to_string(), "a:x".to_string()];
        assert!(matches!(
            HostProfile::from_manifest("orchestrator-1", &unsorted),
            Err(HostRuntimeError::InvalidField { .. })
        ));
    }

    #[test]
    fn a_legacy_manifest_cannot_back_a_profile_at_all() {
        // v1 and v2 declare no tools, so the derived catalog is empty and
        // `HostProfile::validate` refuses it. That is the correct answer, and
        // the one worth pinning: the failure mode to avoid is a legacy
        // manifest quietly producing a profile that allows everything, and the
        // second-worst is one that silently allows nothing while looking
        // healthy. This errors instead.
        let manifest = chief_of_staff_agent_manifest::parse_manifest(
            r#"{
              "version": 1,
              "agent": "legacy-agent",
              "description": "A legacy schema-v1 agent with no declared tool surface.",
              "privilege_tier": 0,
              "channels": {"reads": ["in-channel"], "writes": ["out-channel"]},
              "capabilities": [],
              "justification": "Exercises the fail-closed path for pre-v3 manifests."
            }"#,
        )
        .expect("manifest parses");
        assert!(matches!(
            HostProfile::from_manifest("orchestrator-1", &manifest),
            Err(HostRuntimeError::EmptyToolCatalog)
        ));
    }
    use super::*;
    use chief_of_staff_tool_api::{
        ApprovalAssurance, ApprovalState, JsonSchema, RequestedBy, ToolApprovalChallenge,
        ToolConcurrency, ToolHandlerOutput, ToolIdempotency, ToolInvocationRequest,
        ToolPolicyProfile, ToolSideEffects, ToolStability, ToolStreaming,
    };
    use coding_adventures_ed25519::{generate_keypair, sign};
    use generic_job_protocol::JobResult;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT_PACKAGE_ID: AtomicU64 = AtomicU64::new(0);

    const PROFILE: &str = r#"{
      "profile_id": "test_profile",
      "host_id": "test_host",
      "max_tier": "tier1",
      "allowed_tools": ["demo.read"],
      "capabilities": ["demo_read"]
    }"#;

    const ORCHESTRATOR_PROFILE: &str = r#"{
      "profile_id": "demo_orchestrator",
      "hosts": [
        {
          "host_id": "reader_host",
          "max_tier": "tier1",
          "allowed_tools": ["demo.read"],
          "capabilities": ["demo_read"]
        },
        {
          "host_id": "writer_host",
          "max_tier": "tier2",
          "allowed_tools": ["demo.write"],
          "capabilities": ["demo_write"]
        }
      ]
    }"#;

    fn definition(tool_id: &str, tier: PrivilegeTier, capabilities: &[&str]) -> ToolDefinition {
        ToolDefinition {
            tool_id: tool_id.to_string(),
            display_name: "Demo".to_string(),
            description: "Demo tool".to_string(),
            input_schema: JsonSchema::Object {
                properties: vec![],
                required: vec![],
                allow_unknown_fields: false,
            },
            output_schema: Some(JsonSchema::String),
            side_effects: ToolSideEffects::Read,
            idempotency: ToolIdempotency::Always,
            concurrency: ToolConcurrency::Safe,
            streaming: ToolStreaming::None,
            required_tier: tier,
            required_capabilities: capabilities.iter().map(|value| value.to_string()).collect(),
            preferred_lock_scope: None,
            timeout_seconds: Some(5),
            tags: vec!["demo".to_string()],
            stability: ToolStability::Stable,
        }
    }

    fn request(tool_id: &str) -> ToolInvocationRequest {
        ToolInvocationRequest {
            call_id: "call_1".to_string(),
            tool_id: tool_id.to_string(),
            arguments: JsonValue::Object(vec![]),
            requested_by: RequestedBy::Agent,
            session_id: Some("session_1".to_string()),
            job_id: Some("job_1".to_string()),
            agent_id: Some("agent_1".to_string()),
            user_id: Some("user_1".to_string()),
            requested_at: 100,
            deadline_at: Some(200),
            idempotency_key: Some("idem_1".to_string()),
        }
    }

    fn scripted_worker(script: &str) -> Option<StdioWorkerCommand> {
        let candidates = if cfg!(windows) {
            vec!["python"]
        } else {
            vec!["python3", "python"]
        };
        candidates.into_iter().find_map(|program| {
            Command::new(program)
                .arg("-c")
                .arg("import json, sys")
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|_| {
                    StdioWorkerCommand::new(
                        program.to_string(),
                        vec!["-c".to_string(), script.to_string()],
                    )
                })
        })
    }

    /// A well-formed, tool-less v1 manifest at `tier`.
    ///
    /// Every launch entry point reads the signed manifest (D18V V-D2a), so a
    /// fixture that is meant to launch needs one admission accepts.
    fn fixture_manifest(tier: u8) -> String {
        format!(
            r#"{{"version":1,"agent":"fixture-agent","description":"A package built for the launch tests.","privilege_tier":{tier},"channels":{{"reads":["agent-input"],"writes":["agent-output"]}},"capabilities":[],"justification":"Uses only declared encrypted channels."}}"#
        )
    }

    /// Verify a fresh developer-signed (ceiling Tier 1) Deno package whose
    /// signed manifest is `manifest`. The directory is removed again: callers
    /// only need the authenticated bytes, not the entrypoint on disk.
    fn verified_deno_package(manifest: &str) -> VerifiedAgentPackage {
        let (path, keyring) = signed_deno_package_with(manifest);
        let package = verify_agent_package(&path, &keyring).unwrap();
        std::fs::remove_dir_all(path).unwrap();
        package
    }

    fn signed_deno_package() -> (std::path::PathBuf, PackageKeyring) {
        signed_deno_package_with(&fixture_manifest(1))
    }

    fn signed_deno_package_with(manifest: &str) -> (std::path::PathBuf, PackageKeyring) {
        let path = std::env::temp_dir().join(format!(
            "chief-deno-package-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_PACKAGE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(path.join("code")).unwrap();
        std::fs::write(path.join("manifest.json"), manifest).unwrap();
        DenoLaunchPlan::write_launch_script(&path).unwrap();
        std::fs::write(path.join("PUBKEY_ID"), b"dev-deno").unwrap();
        std::fs::write(
            path.join("code/agent_runtime.ts"),
            r#"
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const reader = Deno.stdin.readable.getReader();
const writer = Deno.stdout.writable.getWriter();
let pending = "";

async function deniedChecks() {
  const denied = { env: false, read: false, write: false, run: false, net: false };
  try { Deno.env.get("HOME"); } catch { denied.env = true; }
  try { await Deno.readTextFile("/etc/hosts"); } catch { denied.read = true; }
  try { await Deno.writeTextFile("chief-denied.txt", "no"); } catch { denied.write = true; }
  try { new Deno.Command("echo").outputSync(); } catch { denied.run = true; }
  try { await fetch("http://127.0.0.1:9"); } catch { denied.net = true; }
  return denied;
}

async function respond(line) {
  const frame = JSON.parse(line);
  const body = frame.body;
  const payload = { output_json: JSON.stringify(await deniedChecks()) };
  const response = { version: 1, kind: "response", body: { id: body.id, result: { status: "ok", payload }, metadata: body.metadata } };
  await writer.write(encoder.encode(JSON.stringify(response) + "\n"));
}

while (true) {
  const { value, done } = await reader.read();
  if (done) break;
  pending += decoder.decode(value, { stream: true });
  while (pending.includes("\n")) {
    const index = pending.indexOf("\n");
    const line = pending.slice(0, index);
    pending = pending.slice(index + 1);
    if (line) await respond(line);
  }
}
"#,
        )
        .unwrap();
        let (public_key, secret_key) = generate_keypair(&[23; 32]);
        let (digest, _) = crate::package::hash_package_contents(&path).unwrap();
        std::fs::write(path.join("SIGNATURE"), sign(&digest, &secret_key)).unwrap();
        let mut keyring = PackageKeyring::new();
        keyring
            .trust(
                TrustedPackageKey::new(
                    "dev-deno",
                    PackageKeyType::Developer,
                    public_key,
                    PrivilegeTier::Tier1,
                )
                .unwrap(),
            )
            .unwrap();
        (path, keyring)
    }

    /// Developer-sign (ceiling Tier 1) a skill-layout package holding exactly
    /// `manifest`, and report what admission says about it.
    fn admission_of(manifest: &str) -> Result<(), HostRuntimeError> {
        let (path, _) = signed_skill_package();
        std::fs::remove_file(path.join("SIGNATURE")).unwrap();
        std::fs::remove_file(path.join("PUBKEY_ID")).unwrap();
        std::fs::write(path.join("manifest.json"), manifest).unwrap();
        let (public_key, secret_key) = generate_keypair(&[29; 32]);
        crate::sign_agent_package(&path, "dev-admit", &secret_key).unwrap();
        let mut keyring = PackageKeyring::new();
        let key = TrustedPackageKey::new(
            "dev-admit",
            PackageKeyType::Developer,
            public_key,
            PrivilegeTier::Tier1,
        )
        .unwrap();
        keyring.trust(key).unwrap();
        let verdict = check_package_manifest(&verify_agent_package(&path, &keyring).unwrap());
        std::fs::remove_dir_all(path).unwrap();
        verdict
    }

    /// D18V V-D2a: an agent with no tools is still an agent, and is still
    /// held to its signing key's ceiling.
    #[test]
    fn admission_allows_a_tool_less_agent_only_up_to_the_keys_ceiling() {
        let manifest = |tier: u8| {
            format!(
                r#"{{"version":1,"agent":"quiet-agent","description":"Declares no tools at all.","privilege_tier":{tier},"channels":{{"reads":["agent-input"],"writes":["agent-output"]}},"capabilities":[],"justification":"Uses only declared encrypted channels."}}"#
            )
        };
        assert_eq!(admission_of(&manifest(1)), Ok(()));
        assert!(matches!(
            admission_of(&manifest(2)),
            Err(HostRuntimeError::PackageTierExceeded {
                required: PrivilegeTier::Tier2,
                maximum: PrivilegeTier::Tier1,
                ..
            })
        ));
        assert!(matches!(
            admission_of("{}"),
            Err(HostRuntimeError::PackageVerification(_))
        ));
    }

    fn signed_skill_package() -> (std::path::PathBuf, PackageKeyring) {
        let path = std::env::temp_dir().join(format!(
            "chief-skill-package-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_PACKAGE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("manifest.json"), fixture_manifest(1)).unwrap();
        std::fs::write(
            path.join("SKILL.md"),
            b"# Weather\n\nReport forecasts.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n",
        )
        .unwrap();
        let (public_key, secret_key) = generate_keypair(&[29; 32]);
        sign_agent_package(&path, "dev-skill", &secret_key).unwrap();
        let mut keyring = PackageKeyring::new();
        keyring
            .trust(
                TrustedPackageKey::new(
                    "dev-skill",
                    PackageKeyType::Developer,
                    public_key,
                    PrivilegeTier::Tier1,
                )
                .unwrap(),
            )
            .unwrap();
        (path, keyring)
    }

    fn signed_deno_agent_package(code: &str) -> (std::path::PathBuf, PackageKeyring) {
        let path = std::env::temp_dir().join(format!(
            "chief-deno-agent-package-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_PACKAGE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(path.join("code")).unwrap();
        std::fs::write(path.join("manifest.json"), fixture_manifest(1)).unwrap();
        DenoLaunchPlan::write_launch_script(&path).unwrap();
        std::fs::write(path.join("PUBKEY_ID"), b"dev-deno-agent").unwrap();
        std::fs::write(path.join("code/agent_runtime.ts"), code).unwrap();
        let (public_key, secret_key) = generate_keypair(&[31; 32]);
        let (digest, _) = crate::package::hash_package_contents(&path).unwrap();
        std::fs::write(path.join("SIGNATURE"), sign(&digest, &secret_key)).unwrap();
        let mut keyring = PackageKeyring::new();
        keyring
            .trust(
                TrustedPackageKey::new(
                    "dev-deno-agent",
                    PackageKeyType::Developer,
                    public_key,
                    PrivilegeTier::Tier1,
                )
                .unwrap(),
            )
            .unwrap();
        (path, keyring)
    }

    #[test]
    fn profile_activates_complete_allowlisted_catalog_and_invokes() {
        let mut runtime = HostProfileRuntime::from_json(PROFILE).unwrap();
        runtime
            .register_handler(
                definition("demo.read", PrivilegeTier::Tier1, &["demo_read"]),
                |_arguments, _context| {
                    Ok(ToolHandlerOutput::new(JsonValue::String("ok".to_string())))
                },
            )
            .unwrap();

        let active = runtime.activate().unwrap();
        assert!(active.summary().active);
        assert_eq!(active.summary().registered_tool_count, 1);
        assert_eq!(
            active
                .invoke_with_events(&request("demo.read"))
                .result
                .output,
            Some(JsonValue::String("ok".to_string()))
        );
    }

    #[test]
    fn active_host_dispatches_rpc_through_profile_gated_handler() {
        let mut runtime = HostProfileRuntime::from_json(PROFILE).unwrap();
        runtime
            .register_handler(
                definition("demo.read", PrivilegeTier::Tier1, &["demo_read"]),
                |arguments, context: chief_of_staff_tool_api::ToolExecutionContext| {
                    assert_eq!(context.requested_by, RequestedBy::Agent);
                    assert_eq!(context.agent_id.as_deref(), Some("test_host"));
                    assert_eq!(arguments, JsonValue::Object(vec![]));
                    Ok(ToolHandlerOutput::new(JsonValue::String(
                        "rust".to_string(),
                    )))
                },
            )
            .unwrap();
        let active = runtime.activate().unwrap();

        let response = active
            .handle_rpc(HostRpcRequest {
                call_id: "rpc_1".to_string(),
                tool_id: "demo.read".to_string(),
                arguments_json: "{}".to_string(),
            })
            .unwrap();

        assert_eq!(
            parse_json(&response.output_json).unwrap(),
            JsonValue::String("rust".to_string())
        );
    }

    #[test]
    fn active_host_rejects_rpc_before_unregistered_handler_execution() {
        let mut runtime = HostProfileRuntime::from_json(PROFILE).unwrap();
        runtime
            .register_handler(
                definition("demo.read", PrivilegeTier::Tier1, &["demo_read"]),
                |_arguments, _context| {
                    Ok(ToolHandlerOutput::new(JsonValue::String("ok".to_string())))
                },
            )
            .unwrap();
        let active = runtime.activate().unwrap();

        assert!(matches!(
            active.handle_rpc(HostRpcRequest {
                call_id: "rpc_2".to_string(),
                tool_id: "demo.write".to_string(),
                arguments_json: "{}".to_string(),
            }),
            Err(HostRuntimeError::ToolNotAllowed(tool_id)) if tool_id == "demo.write"
        ));
    }

    #[test]
    fn deno_process_arguments_match_signed_launch_plan() {
        let (package_path, keyring) = signed_deno_package();
        let package = verify_agent_package(&package_path, &keyring).unwrap();
        let spec = HostProcessSpec::deny_all_deno(
            "deno_host",
            "deno",
            &package,
            StdioWorkerRestartPolicy::Never,
        )
        .unwrap();
        let expected = DenoLaunchPlan::launch_script()
            .lines()
            .nth(1)
            .unwrap()
            .strip_prefix("exec deno ")
            .unwrap()
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        assert_eq!(
            spec.command.args[..spec.command.args.len() - 1],
            expected[..expected.len() - 1]
        );
        assert!(spec
            .command
            .args
            .last()
            .unwrap()
            .ends_with(expected.last().unwrap()));
        std::fs::remove_dir_all(package_path).unwrap();
    }

    #[test]
    fn deno_launch_rejects_a_verified_skill_runtime() {
        let (package_path, keyring) = signed_skill_package();
        let package = verify_agent_package(&package_path, &keyring).unwrap();
        assert!(matches!(
            HostProcessSpec::deny_all_deno(
                "skill_host",
                "deno",
                &package,
                StdioWorkerRestartPolicy::Never,
            ),
            Err(HostRuntimeError::PackageRuntimeMismatch {
                expected: AgentPackageRuntime::Deno,
                actual: AgentPackageRuntime::Skill,
            })
        ));
        std::fs::remove_dir_all(package_path).unwrap();
    }

    #[test]
    fn profile_rejects_unlisted_tools_privilege_escalation_and_capability_drift() {
        let mut runtime = HostProfileRuntime::from_json(PROFILE).unwrap();
        assert!(matches!(
            runtime.register_handler(
                definition("demo.write", PrivilegeTier::Tier1, &["demo_read"]),
                |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
            ),
            Err(HostRuntimeError::ToolNotAllowed(_))
        ));
        assert!(matches!(
            runtime.register_handler(
                definition("demo.read", PrivilegeTier::Tier2, &["demo_read"]),
                |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
            ),
            Err(HostRuntimeError::PrivilegeCeilingExceeded { .. })
        ));
        assert!(matches!(
            runtime.register_handler(
                definition("demo.read", PrivilegeTier::Tier1, &["undeclared"]),
                |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
            ),
            Err(HostRuntimeError::MissingCapability { .. })
        ));
    }

    #[test]
    fn profile_accepts_scoped_capabilities_and_rejects_empty_segments() {
        let scoped = PROFILE.replace("demo_read", "demo:read:account-one");
        let mut runtime = HostProfileRuntime::from_json(&scoped).unwrap();
        runtime
            .register_handler(
                definition(
                    "demo.read",
                    PrivilegeTier::Tier1,
                    &["demo:read:account-one"],
                ),
                |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
            )
            .unwrap();
        assert!(runtime.activate().is_ok());

        for invalid in ["demo::read", ":demo", "demo:", "demo/read"] {
            let profile = PROFILE.replace("demo_read", invalid);
            assert!(matches!(
                HostProfile::from_json(&profile),
                Err(HostRuntimeError::InvalidField { field, .. }) if field == "capability"
            ));
        }
    }

    #[test]
    fn profile_cannot_activate_with_missing_catalog_entries() {
        let runtime = HostProfileRuntime::from_json(PROFILE).unwrap();
        assert!(matches!(
            runtime.activate(),
            Err(HostRuntimeError::CatalogIncomplete(tool_ids))
                if tool_ids == vec!["demo.read".to_string()]
        ));
    }

    #[test]
    fn orchestrator_profile_routes_tools_to_isolated_owners() {
        let mut runtime = OrchestratorProfileRuntime::from_json(ORCHESTRATOR_PROFILE).unwrap();
        runtime
            .register_handler(
                definition("demo.read", PrivilegeTier::Tier1, &["demo_read"]),
                |_arguments, _context| {
                    Ok(ToolHandlerOutput::new(JsonValue::String(
                        "read".to_string(),
                    )))
                },
            )
            .unwrap();
        runtime
            .register_handler(
                definition("demo.write", PrivilegeTier::Tier1, &["demo_write"]),
                |_arguments, _context| {
                    Ok(ToolHandlerOutput::new(JsonValue::String(
                        "write".to_string(),
                    )))
                },
            )
            .unwrap();

        let active = runtime.activate().unwrap();
        assert_eq!(active.summary().host_count, 2);
        assert_eq!(active.host_for_tool("demo.read"), Some("reader_host"));
        assert_eq!(active.host_for_tool("demo.write"), Some("writer_host"));
        assert_eq!(
            active
                .invoke_with_events(&request("demo.read"))
                .unwrap()
                .result
                .output,
            Some(JsonValue::String("read".to_string()))
        );
    }

    #[test]
    fn orchestrator_profile_enforces_scoped_approval_before_write_handler() {
        let mut runtime = OrchestratorProfileRuntime::from_json(ORCHESTRATOR_PROFILE).unwrap();
        runtime
            .register_handler(
                definition("demo.read", PrivilegeTier::Tier1, &["demo_read"]),
                |_arguments, _context| {
                    Ok(ToolHandlerOutput::new(JsonValue::String(
                        "read".to_string(),
                    )))
                },
            )
            .unwrap();
        let mut write_definition = definition("demo.write", PrivilegeTier::Tier2, &["demo_write"]);
        write_definition.side_effects = ToolSideEffects::Write;
        let challenge_definition = write_definition.clone();
        runtime
            .register_handler(write_definition, |_arguments, _context| {
                Ok(ToolHandlerOutput::new(JsonValue::String(
                    "written".to_string(),
                )))
            })
            .unwrap();
        runtime
            .set_host_policy(
                "writer_host",
                ToolPolicyProfile::allow_all()
                    .with_approval_required_for(vec![ToolSideEffects::Write])
                    .with_approval_required_at_or_above(PrivilegeTier::Tier2),
            )
            .unwrap();
        let active = runtime.activate().unwrap();
        let write_request = request("demo.write");

        let pending = active.invoke_with_events(&write_request).unwrap();
        assert_eq!(pending.record.approval_state, ApprovalState::Pending);
        assert!(!pending.result.ok);

        let challenge =
            ToolApprovalChallenge::for_invocation(&challenge_definition, &write_request);
        let weak = challenge.grant("user_1", 100, ApprovalAssurance::ExplicitConsent);
        let denied = active
            .invoke_with_events_with_approval(&write_request, &weak)
            .unwrap();
        assert_eq!(denied.record.approval_state, ApprovalState::Denied);

        let grant = challenge.grant("user_1", 100, ApprovalAssurance::Biometric);
        let approved = active
            .invoke_with_events_with_approval(&write_request, &grant)
            .unwrap();
        assert_eq!(approved.record.approval_state, ApprovalState::Granted);
        assert_eq!(
            approved.record.approval_assurance,
            Some(ApprovalAssurance::Biometric)
        );
        assert_eq!(
            approved.result.output,
            Some(JsonValue::String("written".to_string()))
        );
    }

    #[test]
    fn orchestrator_profile_rejects_cross_host_tool_ownership() {
        let profile = ORCHESTRATOR_PROFILE.replace("demo.write", "demo.read");
        assert!(matches!(
            OrchestratorProfile::from_json(&profile),
            Err(HostRuntimeError::DuplicateToolOwner { .. })
        ));
    }

    #[test]
    fn supervised_profile_requires_exact_process_coverage() {
        let profile = OrchestratorProfile {
            profile_id: "test_profile".to_string(),
            hosts: vec![HostProfile::from_json(PROFILE).unwrap()],
        };
        assert!(matches!(
            SupervisedOrchestratorRuntime::spawn_unverified(profile, vec![]),
            Err(HostRuntimeError::MissingProcessHosts(host_ids))
                if host_ids == vec!["test_host".to_string()]
        ));
    }

    #[test]
    fn supervised_profile_routes_rpc_and_recovers_crashed_host() {
        let marker = std::env::temp_dir().join(format!(
            "chief-host-runtime-restart-once-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        let marker_literal = format!("{:?}", marker.to_string_lossy());
        let script = format!(
            r#"
import json, os, sys
marker_path = {marker_literal}
for line in sys.stdin:
    frame = json.loads(line)
    body = frame["body"]
    payload = body["payload"]
    if not os.path.exists(marker_path):
        open(marker_path, "w").close()
        sys.exit(1)
    out = {{"output_json": json.dumps({{"host": "test_host", "tool": payload["tool_id"]}})}}
    response = {{"version": 1, "kind": "response", "body": {{"id": body["id"], "result": {{"status": "ok", "payload": out}}, "metadata": body["metadata"]}}}}
    print(json.dumps(response), flush=True)
"#
        );
        let Some(command) = scripted_worker(&script) else {
            eprintln!("skipping test because no Python interpreter was found");
            return;
        };
        let profile = OrchestratorProfile {
            profile_id: "test_profile".to_string(),
            hosts: vec![HostProfile::from_json(PROFILE).unwrap()],
        };
        let package = verified_deno_package(&fixture_manifest(1));
        let runtime = SupervisedOrchestratorRuntime::spawn_verified(
            profile,
            vec![HostProcessSpec::new(
                "test_host",
                command,
                StdioWorkerRestartPolicy::Bounded {
                    max_restarts: 1,
                    window: Duration::from_secs(60),
                },
            )],
            &package,
        )
        .unwrap();

        runtime
            .submit(HostRpcRequest {
                call_id: "call_1".to_string(),
                tool_id: "demo.read".to_string(),
                arguments_json: "{}".to_string(),
            })
            .unwrap();
        let first = runtime
            .recv_for_host("test_host", Duration::from_secs(5))
            .unwrap()
            .expect("crashed host should fail its in-flight RPC");
        assert!(matches!(first.result, JobResult::Error { .. }));

        runtime
            .submit(HostRpcRequest {
                call_id: "call_2".to_string(),
                tool_id: "demo.read".to_string(),
                arguments_json: "{}".to_string(),
            })
            .unwrap();
        let second = runtime
            .recv_for_host("test_host", Duration::from_secs(5))
            .unwrap()
            .expect("restarted host should answer the next RPC");
        match second.result {
            JobResult::Ok { payload } => {
                assert!(payload.output_json.contains("test_host"));
                assert!(payload.output_json.contains("demo.read"));
            }
            other => panic!("expected restarted host success, got {other:?}"),
        }
        assert_eq!(runtime.snapshots()[0].process.live_workers, 1);
        runtime.shutdown();
        assert!(runtime.snapshots()[0].process.shutting_down);
        let _ = std::fs::remove_file(marker);
    }

    #[test]
    fn verified_package_key_tier_gates_process_launch() {
        let profile = OrchestratorProfile {
            profile_id: "test_profile".to_string(),
            hosts: vec![HostProfile {
                profile_id: "test_profile".to_string(),
                host_id: "test_host".to_string(),
                max_tier: PrivilegeTier::Tier2,
                allowed_tools: vec!["demo.read".to_string()],
                capabilities: vec!["demo_read".to_string()],
            }],
        };
        let package = verified_deno_package(&fixture_manifest(1));
        assert!(matches!(
            SupervisedOrchestratorRuntime::spawn_verified(profile, vec![], &package),
            Err(HostRuntimeError::PackageTierExceeded {
                required: PrivilegeTier::Tier2,
                maximum: PrivilegeTier::Tier1,
                ..
            })
        ));
    }

    /// The two packages every launch entry point must refuse for a developer
    /// key, whatever the operator profile says: a signed manifest above the
    /// key's ceiling, and one that does not parse.
    fn refused_manifests() -> [String; 2] {
        [fixture_manifest(2), "{}".to_string()]
    }

    fn assert_refused_by_admission(manifest: &str, error: Option<HostRuntimeError>) {
        match error {
            Some(HostRuntimeError::PackageTierExceeded {
                required: PrivilegeTier::Tier2,
                maximum: PrivilegeTier::Tier1,
                ..
            }) if manifest != "{}" => {}
            Some(HostRuntimeError::PackageVerification(_)) if manifest == "{}" => {}
            other => panic!("admission did not refuse {manifest}: {other:?}"),
        }
    }

    /// A program that cannot be spawned. A launch that gets as far as the
    /// process therefore shows up as `ProcessIo`, without needing Deno.
    const NO_SUCH_DENO: &str = "chief-test-no-such-deno-program";

    /// A Tier 1 operator profile: under the developer key's ceiling, so only
    /// the manifest itself can be the reason for a refusal.
    fn tier_one_profile() -> OrchestratorProfile {
        OrchestratorProfile {
            profile_id: "test_profile".to_string(),
            hosts: vec![HostProfile::from_json(PROFILE).unwrap()],
        }
    }

    #[test]
    fn spawn_verified_refuses_what_admission_refuses() {
        for manifest in refused_manifests() {
            let package = verified_deno_package(&manifest);
            let result =
                SupervisedOrchestratorRuntime::spawn_verified(tier_one_profile(), vec![], &package);
            assert_refused_by_admission(&manifest, result.err());
        }
    }

    #[test]
    fn deny_all_deno_refuses_what_admission_refuses() {
        for manifest in refused_manifests() {
            let (path, keyring) = signed_deno_package_with(&manifest);
            let package = verify_agent_package(&path, &keyring).unwrap();
            let result = HostProcessSpec::deny_all_deno(
                "test_host",
                NO_SUCH_DENO,
                &package,
                StdioWorkerRestartPolicy::Never,
            );
            assert_refused_by_admission(&manifest, result.err());
            std::fs::remove_dir_all(path).unwrap();
        }
    }

    #[test]
    fn spawn_deno_verified_refuses_what_admission_refuses() {
        for manifest in refused_manifests() {
            let (path, keyring) = signed_deno_package_with(&manifest);
            let result = SupervisedOrchestratorRuntime::spawn_deno_verified(
                tier_one_profile(),
                &path,
                &keyring,
                NO_SUCH_DENO,
                StdioWorkerRestartPolicy::Never,
            );
            assert_refused_by_admission(&manifest, result.err());
            std::fs::remove_dir_all(path).unwrap();
        }
    }

    #[test]
    fn spawn_deno_from_package_refuses_what_admission_refuses() {
        for manifest in refused_manifests() {
            let (path, keyring) = signed_deno_package_with(&manifest);
            let result = SupervisedOrchestratorRuntime::spawn_deno_from_package(
                "test_profile",
                &path,
                &keyring,
                NO_SUCH_DENO,
                StdioWorkerRestartPolicy::Never,
            );
            assert_refused_by_admission(&manifest, result.err());
            std::fs::remove_dir_all(path).unwrap();
        }
    }

    #[test]
    fn run_deno_agent_verified_refuses_what_admission_refuses() {
        let active = HostProfileRuntime::from_json(PROFILE).map(|mut runtime| {
            runtime
                .register_handler(
                    definition("demo.read", PrivilegeTier::Tier1, &["demo_read"]),
                    |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
                )
                .unwrap();
            runtime.activate().unwrap()
        });
        let active = active.unwrap();
        for manifest in refused_manifests() {
            let (path, keyring) = signed_deno_package_with(&manifest);
            let result = active.run_deno_agent_verified(&path, &keyring, NO_SUCH_DENO);
            assert_refused_by_admission(&manifest, result.err());
            std::fs::remove_dir_all(path).unwrap();
        }
    }

    #[test]
    fn signed_package_launches_deny_all_deno_rpc_worker() {
        if !Command::new("deno")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
        {
            eprintln!("skipping test because Deno is unavailable");
            return;
        }
        let (package_path, keyring) = signed_deno_package();
        let profile = OrchestratorProfile {
            profile_id: "deno_profile".to_string(),
            hosts: vec![HostProfile {
                profile_id: "deno_profile".to_string(),
                host_id: "deno_host".to_string(),
                max_tier: PrivilegeTier::Tier1,
                allowed_tools: vec!["demo.read".to_string()],
                capabilities: vec!["demo_read".to_string()],
            }],
        };
        let runtime = SupervisedOrchestratorRuntime::spawn_deno_verified(
            profile,
            &package_path,
            &keyring,
            "deno",
            StdioWorkerRestartPolicy::Never,
        )
        .unwrap();
        runtime
            .submit(HostRpcRequest {
                call_id: "deno_call".to_string(),
                tool_id: "demo.read".to_string(),
                arguments_json: "{}".to_string(),
            })
            .unwrap();
        let response = runtime
            .recv_for_host("deno_host", Duration::from_secs(10))
            .unwrap()
            .expect("Deno worker response");
        match response.result {
            JobResult::Ok { payload } => {
                for denied in ["env", "read", "write", "run", "net"] {
                    assert!(payload.output_json.contains(&format!("\"{denied}\":true")));
                }
            }
            other => panic!("expected deny-all Deno response, got {other:?}"),
        }
        runtime.shutdown();
        std::fs::remove_dir_all(package_path).unwrap();
    }

    #[test]
    fn deny_all_deno_agent_calls_profile_gated_rust_dispatcher() {
        if !Command::new("deno")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
        {
            eprintln!("skipping test because Deno is unavailable");
            return;
        }
        let agent = r#"
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const reader = Deno.stdin.readable.getReader();
const writer = Deno.stdout.writable.getWriter();
let pending = "";

async function readLine() {
  while (!pending.includes("\n")) {
    const { value, done } = await reader.read();
    if (done) throw new Error("host closed stdin before responding");
    pending += decoder.decode(value, { stream: true });
  }
  const index = pending.indexOf("\n");
  const line = pending.slice(0, index);
  pending = pending.slice(index + 1);
  return line;
}

async function hostCall(id, toolId) {
  const body = { id, payload: { call_id: id, tool_id: toolId, arguments_json: "{}" }, metadata: {} };
  await writer.write(encoder.encode(JSON.stringify({ version: 1, kind: "request", body }) + "\n"));
  return JSON.parse(await readLine()).body;
}

const allowed = await hostCall("agent_call_1", "demo.read");
if (allowed.result.status !== "ok" || allowed.result.payload.output_json !== "\"from-rust\"") {
  throw new Error("allowed host call did not return the Rust handler output");
}
const denied = await hostCall("agent_call_2", "demo.write");
if (denied.result.status !== "error" || denied.result.error.code !== "host_rpc_rejected") {
  throw new Error("unknown host call was not rejected by Rust");
}
writer.releaseLock();
reader.releaseLock();
"#;
        let (package_path, keyring) = signed_deno_agent_package(agent);
        let invocation_count = std::rc::Rc::new(std::cell::Cell::new(0));
        let observed_count = std::rc::Rc::clone(&invocation_count);
        let mut runtime = HostProfileRuntime::from_json(PROFILE).unwrap();
        runtime
            .register_handler(
                definition("demo.read", PrivilegeTier::Tier1, &["demo_read"]),
                move |_arguments, _context| {
                    observed_count.set(observed_count.get() + 1);
                    Ok(ToolHandlerOutput::new(JsonValue::String(
                        "from-rust".to_string(),
                    )))
                },
            )
            .unwrap();

        let report = runtime
            .activate()
            .unwrap()
            .run_deno_agent_verified(&package_path, &keyring, "deno")
            .unwrap();
        assert_eq!(report.calls_served, 2);
        assert_eq!(report.successful_calls, 1);
        assert_eq!(report.rejected_calls, 1);
        assert_eq!(invocation_count.get(), 1);
        std::fs::remove_dir_all(package_path).unwrap();
    }

    #[test]
    fn deno_launch_reverifies_package_after_tampering() {
        let (package_path, keyring) = signed_deno_package();
        std::fs::write(
            package_path.join("code/agent_runtime.ts"),
            b"console.log('tampered')",
        )
        .unwrap();
        let profile = OrchestratorProfile {
            profile_id: "deno_profile".to_string(),
            hosts: vec![HostProfile::from_json(PROFILE).unwrap()],
        };
        assert!(matches!(
            SupervisedOrchestratorRuntime::spawn_deno_verified(
                profile,
                &package_path,
                &keyring,
                "deno",
                StdioWorkerRestartPolicy::Never,
            ),
            Err(HostRuntimeError::PackageVerification(_))
        ));
        std::fs::remove_dir_all(package_path).unwrap();
    }
}
