//! D171b's VOS-specific adapter foundation.
//!
//! The generic report crate validates one exact host snapshot. This module
//! keeps the same borrowed bytes beside that opaque result so later VOS checks
//! can join checked roles and native source without rereading a path or parsing
//! the test manifest a second time.

use std::fmt;
use std::path::Path;

use coding_adventures_ca_assurance_report::evidence::{
    validate_host_snapshot, HostSnapshotInput, ValidatedHostRun,
};
use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, CheckedStateRolePlan, EvidenceSourceContext,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use coding_adventures_warrant_ir::source_frame::{parse_warrant_source_frame, SourceTreeSnapshot};
use vos_manifest::caps::CONTRACT_MAX_BYTES;
use vos_manifest::contract::{is_ident, parse_contract};
use vos_shape_check::manifest::{
    parse_vos_toml, Kind, VosToml, CARGO_TOML_MAX_BYTES, VOS_TOML_MAX_BYTES,
};
use vos_shape_check::syntax::FileCtx;
use vos_shape_check::toml::{parse as parse_cargo_toml, Entry as CargoEntry, Value as CargoValue};

use crate::fsio::{ensure_plain_dirs, read_regular_opt};
use crate::inputs::resolve_layout;

/// A malformed or mismatched VOS adapter input. It is deliberately separate
/// from `Finding`: adapter refusal does not become a VOS component verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterInputError(String);

impl AdapterInputError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for AdapterInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AdapterInputError {}

/// One same-capture input to the VOS adapter. The host bytes are passed to the
/// D171a validator and then retained by reference for source-derived D171b
/// joins; callers cannot substitute a different manifest after validation.
#[derive(Clone, Copy, Debug)]
pub struct VOSAdapterSnapshotInput<'a> {
    host: HostSnapshotInput<'a>,
    dependencies: Option<&'a CapturedDependencyFiles>,
}

impl<'a> VOSAdapterSnapshotInput<'a> {
    /// Build a D171b input around the exact bytes already captured for D171a.
    pub fn from_host_snapshot(host: HostSnapshotInput<'a>) -> Self {
        Self {
            host,
            dependencies: None,
        }
    }

    /// Attach one set of already captured VOS/Cargo dependency bytes. The
    /// dependency snapshot is parsed and bound to this host package; its
    /// presence alone never labels a configuration observation.
    pub fn with_dependencies(
        host: HostSnapshotInput<'a>,
        dependencies: &'a CapturedDependencyFiles,
    ) -> Self {
        Self {
            host,
            dependencies: Some(dependencies),
        }
    }
}

/// One set of dependency files captured through `vos-link`'s bounded,
/// symlink-safe reader. The raw buffers are retained so their digests and
/// parsed values come from the same read.
#[derive(Debug)]
pub struct CapturedDependencyFiles {
    component_package: String,
    contract_package: String,
    component_manifest: VosToml,
    component_vos_toml: Vec<u8>,
    component_cargo_toml: Vec<u8>,
    contract_vos_toml: Vec<u8>,
    contract_vos: Vec<u8>,
    contract_cargo_toml: Option<Vec<u8>>,
}

/// Parsed and pinned metadata from one captured dependency snapshot.
#[derive(Clone, Debug)]
struct ValidatedDependencySnapshot {
    fingerprint: String,
}

/// The exact generic host result plus borrowed checked inputs for a VOS join.
///
/// This is not an execution authenticator. Its host points and telemetry are
/// the D171a-validated values; source files and role identities are derived
/// from the same immutable byte slices supplied to that validator.
#[derive(Debug)]
pub struct ValidatedVOSHostSnapshot<'a> {
    host: ValidatedHostRun,
    input: VOSAdapterSnapshotInput<'a>,
    source_tree: SourceTreeSnapshot<'a>,
    roles: Option<CheckedStateRolePlan>,
    dependencies: Option<ValidatedDependencySnapshot>,
    fingerprint: String,
}

impl ValidatedVOSHostSnapshot<'_> {
    /// The opaque D171a host-run view. It retains complete registered points
    /// and only the telemetry active for the validated producer profile.
    pub fn host_run(&self) -> &ValidatedHostRun {
        &self.host
    }

    /// Borrowed files from the structurally validated, exact source frame.
    pub fn source_files(
        &self,
    ) -> &[coding_adventures_warrant_ir::source_frame::SourceSnapshotFile<'_>] {
        &self.source_tree.files
    }

    /// Lex and bracket-index one file from the checked frame with the
    /// repository Rust grammar. Frame paths are relative to `src/`, while
    /// `FileCtx` uses the crate-relative `src/<path>` spelling.
    pub fn lex_source_file(&self, path: &str) -> Result<FileCtx, AdapterInputError> {
        let index = self
            .source_tree
            .files
            .binary_search_by(|file| file.path.cmp(path))
            .map_err(|_| AdapterInputError::new(format!("source frame has no file {path:?}")))?;
        let file = self.source_tree.files[index];
        let text = std::str::from_utf8(file.contents).map_err(|error| {
            AdapterInputError::new(format!("source file {path:?} is not UTF-8: {error}"))
        })?;
        let crate_path = format!("src/{path}");
        FileCtx::load(&crate_path, text)
            .map_err(|error| AdapterInputError::new(format!("source file {path:?}: {error:?}")))
    }

    /// Source-derived, type-checked state roles, if bindings selected roles.
    pub fn state_roles(&self) -> Option<&CheckedStateRolePlan> {
        self.roles.as_ref()
    }

    /// Exact Warrant bytes retained from the same D171a capture.
    pub fn spec_bytes(&self) -> &'_ [u8] {
        self.input.host.spec_bytes
    }

    /// Exact raw binding bytes retained from the same D171a capture.
    pub fn bindings_bytes(&self) -> Option<&'_ [u8]> {
        self.input.host.bindings_bytes
    }

    /// Exact source-frame bytes retained from the same D171a capture.
    pub fn source_frame_bytes(&self) -> &'_ [u8] {
        self.input.host.source_frame
    }

    /// Digest of the host snapshot combined with any captured dependency
    /// metadata. It identifies the admitted bytes; it is not an execution
    /// authenticator or an adopter descriptor pin.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Whether dependency files were captured and checked. This does not mean
    /// a configuration value was joined to a getter or passing example.
    pub fn has_dependency_snapshot(&self) -> bool {
        self.dependencies.is_some()
    }

    /// Digest of the checked dependency bytes, if they were captured.
    pub fn dependency_fingerprint(&self) -> Option<&str> {
        self.dependencies
            .as_ref()
            .map(|snapshot| snapshot.fingerprint.as_str())
    }

    /// No configuration label is issued until a reviewed closed descriptor
    /// joins the captured contract value, getter, typed example and parent
    /// verdict. Raw config in a dependency snapshot remains unlabelled.
    pub fn configuration_label(&self) -> Option<(&str, u64)> {
        None
    }
}

/// Capture component and contract dependency metadata for one host package.
/// The component's checked `vos.toml` selects the sibling contract directory;
/// the caller may request its `Cargo.toml` only when a reviewed descriptor
/// asserts that package identity.
pub fn capture_dependency_files(
    repository_root: &Path,
    package_id: &str,
    contract_cargo_identity_required: bool,
) -> Result<CapturedDependencyFiles, AdapterInputError> {
    let package = package_id
        .strip_prefix("rust/")
        .filter(|package| !package.is_empty() && !package.contains('/'))
        .ok_or_else(|| AdapterInputError::new("D171b package id must be rust/<package>"))?;
    if !is_ident(package) {
        return Err(AdapterInputError::new(
            "D171b package id has an invalid Rust package name",
        ));
    }
    let component_dir = repository_root
        .join("code")
        .join("packages")
        .join("rust")
        .join(package);
    let layout = resolve_layout(&component_dir, Some(repository_root))
        .map_err(|error| AdapterInputError::new(format!("D171b component layout: {error}")))?;
    ensure_plain_dirs(
        &layout.root,
        &["code", "packages", "rust", layout.impl_pkg.as_str()],
    )
    .map_err(|error| AdapterInputError::new(format!("D171b component path: {error}")))?;

    let component_vos_toml = read_required(
        &layout.impl_dir.join("vos.toml"),
        VOS_TOML_MAX_BYTES,
        "component vos.toml",
    )?;
    let component_text = std::str::from_utf8(&component_vos_toml).map_err(|error| {
        AdapterInputError::new(format!("component vos.toml is not UTF-8: {error}"))
    })?;
    let component_manifest = parse_vos_toml(component_text)
        .map_err(|(_, error)| AdapterInputError::new(format!("component vos.toml: {error}")))?;
    let contract_package = component_manifest
        .contract
        .clone()
        .ok_or_else(|| AdapterInputError::new("component vos.toml has no contract package"))?;
    if !is_ident(&contract_package) {
        return Err(AdapterInputError::new(
            "component vos.toml has an invalid contract package name",
        ));
    }

    let component_cargo_toml = read_required(
        &layout.impl_dir.join("Cargo.toml"),
        CARGO_TOML_MAX_BYTES,
        "component Cargo.toml",
    )?;
    let contract_dir = layout.package_dir(&contract_package);
    ensure_plain_dirs(
        &layout.root,
        &["code", "packages", "rust", contract_package.as_str()],
    )
    .map_err(|error| AdapterInputError::new(format!("D171b contract path: {error}")))?;
    let contract_vos_toml = read_required(
        &contract_dir.join("vos.toml"),
        VOS_TOML_MAX_BYTES,
        "contract vos.toml",
    )?;
    let contract_vos = read_required(
        &contract_dir.join("contract.vos"),
        CONTRACT_MAX_BYTES,
        "contract.vos",
    )?;
    let contract_cargo_toml = if contract_cargo_identity_required {
        Some(read_required(
            &contract_dir.join("Cargo.toml"),
            CARGO_TOML_MAX_BYTES,
            "contract Cargo.toml",
        )?)
    } else {
        None
    };

    let captured = CapturedDependencyFiles {
        component_package: layout.impl_pkg,
        contract_package,
        component_manifest,
        component_vos_toml,
        component_cargo_toml,
        contract_vos_toml,
        contract_vos,
        contract_cargo_toml,
    };
    Ok(captured)
}

fn read_required(path: &Path, cap: usize, label: &str) -> Result<Vec<u8>, AdapterInputError> {
    read_regular_opt(path, cap)
        .map_err(|error| AdapterInputError::new(format!("{label}: {error}")))?
        .ok_or_else(|| AdapterInputError::new(format!("{label} is missing")))
}

fn cargo_value<'a>(entries: &'a [CargoEntry], path: &[&str]) -> Option<&'a CargoValue> {
    entries
        .iter()
        .find(|entry| {
            entry
                .path
                .iter()
                .map(String::as_str)
                .eq(path.iter().copied())
        })
        .map(|entry| &entry.value)
}

fn cargo_string<'a>(
    entries: &'a [CargoEntry],
    path: &[&str],
) -> Result<&'a str, AdapterInputError> {
    match cargo_value(entries, path) {
        Some(CargoValue::Str(value)) => Ok(value),
        _ => Err(AdapterInputError::new(format!(
            "Cargo.toml is missing the string field {}",
            path.join(".")
        ))),
    }
}

fn parse_cargo_entries(bytes: &[u8], label: &str) -> Result<Vec<CargoEntry>, AdapterInputError> {
    if bytes.len() > CARGO_TOML_MAX_BYTES {
        return Err(AdapterInputError::new(format!(
            "{label} exceeds the Cargo.toml cap"
        )));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|error| AdapterInputError::new(format!("{label} is not UTF-8: {error}")))?;
    parse_cargo_toml(text).map_err(|error| {
        AdapterInputError::new(format!("{label}: line {}: {}", error.line, error.message))
    })
}

fn validate_dependency_files(
    package_id: &str,
    captured: &CapturedDependencyFiles,
) -> Result<ValidatedDependencySnapshot, AdapterInputError> {
    if package_id != format!("rust/{}", captured.component_package) {
        return Err(AdapterInputError::new(
            "D171b dependency snapshot belongs to a different host package",
        ));
    }
    if captured.component_manifest.contract.as_deref() != Some(captured.contract_package.as_str()) {
        return Err(AdapterInputError::new(
            "component vos.toml contract name differs from the captured dependency",
        ));
    }

    let component_entries =
        parse_cargo_entries(&captured.component_cargo_toml, "component Cargo.toml")?;
    if cargo_string(&component_entries, &["package", "name"])? != captured.component_package {
        return Err(AdapterInputError::new(
            "component Cargo.toml package name differs from the host package",
        ));
    }
    let dependency_path = cargo_string(
        &component_entries,
        &["dependencies", captured.contract_package.as_str(), "path"],
    )?;
    if dependency_path != format!("../{}", captured.contract_package) {
        return Err(AdapterInputError::new(
            "component Cargo.toml does not use the exact sibling contract path",
        ));
    }
    if let Some(CargoValue::Str(package)) = cargo_value(
        &component_entries,
        &[
            "dependencies",
            captured.contract_package.as_str(),
            "package",
        ],
    ) {
        if package != &captured.contract_package {
            return Err(AdapterInputError::new(
                "component Cargo.toml dependency package override differs from the contract",
            ));
        }
    } else if cargo_value(
        &component_entries,
        &[
            "dependencies",
            captured.contract_package.as_str(),
            "package",
        ],
    )
    .is_some()
    {
        return Err(AdapterInputError::new(
            "component Cargo.toml dependency package override is not a string",
        ));
    }

    let contract_vos_toml_text =
        std::str::from_utf8(&captured.contract_vos_toml).map_err(|error| {
            AdapterInputError::new(format!("contract vos.toml is not UTF-8: {error}"))
        })?;
    let contract_manifest = parse_vos_toml(contract_vos_toml_text)
        .map_err(|(_, error)| AdapterInputError::new(format!("contract vos.toml: {error}")))?;
    if contract_manifest.kind != Some(Kind::Contract) {
        return Err(AdapterInputError::new(
            "contract vos.toml does not declare kind = contract",
        ));
    }
    let contract = parse_contract(&captured.contract_vos)
        .map_err(|error| AdapterInputError::new(format!("contract.vos: {error}")))?;
    if contract.package != captured.contract_package {
        return Err(AdapterInputError::new(
            "contract.vos package name differs from the captured dependency",
        ));
    }

    if let Some(contract_cargo) = &captured.contract_cargo_toml {
        let entries = parse_cargo_entries(contract_cargo, "contract Cargo.toml")?;
        if cargo_string(&entries, &["package", "name"])? != captured.contract_package {
            return Err(AdapterInputError::new(
                "contract Cargo.toml package name differs from contract.vos",
            ));
        }
    }

    let component_vos_sha256 = sha256_hex(&captured.component_vos_toml);
    let component_cargo_sha256 = sha256_hex(&captured.component_cargo_toml);
    let contract_vos_toml_sha256 = sha256_hex(&captured.contract_vos_toml);
    let contract_vos_sha256 = sha256_hex(&captured.contract_vos);
    let contract_cargo_sha256 = captured.contract_cargo_toml.as_deref().map(sha256_hex);
    let fingerprint = dependency_fingerprint(
        &captured.component_package,
        &captured.contract_package,
        &component_vos_sha256,
        &component_cargo_sha256,
        &contract_vos_toml_sha256,
        &contract_vos_sha256,
        contract_cargo_sha256.as_deref(),
    );

    Ok(ValidatedDependencySnapshot { fingerprint })
}

fn dependency_fingerprint(
    component_package: &str,
    contract_package: &str,
    component_vos_sha256: &str,
    component_cargo_sha256: &str,
    contract_vos_toml_sha256: &str,
    contract_vos_sha256: &str,
    contract_cargo_sha256: Option<&str>,
) -> String {
    let fields = [
        ("component-package", component_package),
        ("contract-package", contract_package),
        ("component-vos", component_vos_sha256),
        ("component-cargo", component_cargo_sha256),
        ("contract-vos-metadata", contract_vos_toml_sha256),
        ("contract-vocabulary", contract_vos_sha256),
        ("contract-cargo", contract_cargo_sha256.unwrap_or("")),
    ];
    let mut record = b"vos-d171b-dependencies-v1\0".to_vec();
    for (label, value) in fields {
        let label_len = u64::try_from(label.len()).unwrap_or(u64::MAX);
        let value_len = u64::try_from(value.len()).unwrap_or(u64::MAX);
        record.extend_from_slice(&label_len.to_le_bytes());
        record.extend_from_slice(label.as_bytes());
        record.extend_from_slice(&value_len.to_le_bytes());
        record.extend_from_slice(value.as_bytes());
    }
    sha256_hex(&record)
}

fn adapter_snapshot_fingerprint(
    host: &ValidatedHostRun,
    dependencies: Option<&ValidatedDependencySnapshot>,
) -> String {
    let dependency_digest = dependencies.map_or("", |snapshot| snapshot.fingerprint.as_str());
    let mut record = b"vos-d171b-host-snapshot-v1\0".to_vec();
    for value in [host.fingerprint(), dependency_digest] {
        let len = u64::try_from(value.len()).unwrap_or(u64::MAX);
        record.extend_from_slice(&len.to_le_bytes());
        record.extend_from_slice(value.as_bytes());
    }
    sha256_hex(&record)
}

/// Validate the generic host snapshot once, then derive checked Warrant roles
/// and the bounded native source view from those same borrowed bytes.
///
/// This function performs no filesystem reads, does not accept a manifest path
/// or caller-supplied registration list, and does not load report sidecars.
pub fn validate_vos_adapter_snapshot<'a>(
    input: VOSAdapterSnapshotInput<'a>,
) -> Result<ValidatedVOSHostSnapshot<'a>, AdapterInputError> {
    let host = validate_host_snapshot(input.host)
        .map_err(|error| AdapterInputError::new(format!("D171a host validation: {error}")))?;

    let source_tree = parse_warrant_source_frame(input.host.source_frame)
        .map_err(|error| AdapterInputError::new(format!("D171b source frame: {error}")))?;

    let dependencies = input
        .dependencies
        .map(|captured| validate_dependency_files(input.host.package_id, captured))
        .transpose()?;

    let source_doc = SourceDocument::admit(input.host.spec_bytes, SourceLimits::default())
        .map_err(|error| AdapterInputError::new(format!("D171b Warrant admission: {error}")))?;
    let layout = capture_layout(&source_doc, LayoutLimits::default())
        .map_err(|error| AdapterInputError::new(format!("D171b Warrant layout: {error}")))?;
    let warrant = parse_document(&layout, &source_doc, ParserLimits::default())
        .map_err(|error| AdapterInputError::new(format!("D171b Warrant parse: {error}")))?;
    let checked = check_warrant(&warrant)
        .map_err(|error| AdapterInputError::new(format!("D171b Warrant type check: {error}")))?;

    let roles = match input.host.bindings_bytes {
        None => None,
        Some(raw_bindings) => {
            let text = std::str::from_utf8(raw_bindings).map_err(|error| {
                AdapterInputError::new(format!("D171b bindings are not UTF-8: {error}"))
            })?;
            let bindings = parse_evidence_bindings(text).map_err(|error| {
                AdapterInputError::new(format!("D171b bindings parse: {error}"))
            })?;
            let context = EvidenceSourceContext {
                warrant: &source_doc,
                bindings: raw_bindings,
            };
            let plan = derive_checked_state_roles(
                &warrant,
                &checked,
                &bindings,
                context,
                host.spec_sha256(),
            )
            .map_err(|error| {
                AdapterInputError::new(format!("D171b source role derivation: {error}"))
            })?;
            (!plan.roles.is_empty()).then_some(plan)
        }
    };

    let fingerprint = adapter_snapshot_fingerprint(&host, dependencies.as_ref());
    Ok(ValidatedVOSHostSnapshot {
        host,
        input,
        source_tree,
        roles,
        dependencies,
        fingerprint,
    })
}
