//! D171b's VOS-specific adapter foundation.
//!
//! The generic report crate validates one exact host snapshot. This module
//! keeps the same borrowed bytes beside that opaque result so later VOS checks
//! can join checked roles and native source without rereading a path or parsing
//! the test manifest a second time.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use coding_adventures_ca_assurance_report::evidence::{
    validate_host_snapshot, HostSnapshotInput, ValidatedHostRun,
};
use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::StateRole;
use coding_adventures_warrant_grammar::binding::{parse_evidence_bindings, EvidenceBindingFile};
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, CheckedStateRole, CheckedStateRolePlan, EvidenceSourceContext,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use coding_adventures_warrant_ir::source_frame::{parse_warrant_source_frame, SourceTreeSnapshot};
use vos_manifest::caps::CONTRACT_MAX_BYTES;
use vos_manifest::contract::{is_ident, parse_contract};
use vos_shape_check::lexer::lex;
use vos_shape_check::manifest::{parse_vos_toml, Kind, CARGO_TOML_MAX_BYTES, VOS_TOML_MAX_BYTES};
use vos_shape_check::syntax::FileCtx;
use vos_shape_check::toml::{
    parse_with_origins as parse_cargo_toml, Entry as CargoEntry, EntryOrigin as CargoEntryOrigin,
    HeaderKind as CargoHeaderKind, InlineTableOrigin as CargoInlineTableOrigin,
    KeyValueAssignment as CargoKeyValueAssignment, SourceEvent as CargoSourceEvent,
    Value as CargoValue,
};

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
    contract_package: String,
    contract_interface: String,
    contract_vos_sha256: String,
    contract_cargo_sha256: Option<String>,
    component_kind: crate::inputs::ImplKind,
    component_obligations: Vec<vos_manifest::Tier>,
    config: BTreeMap<String, u64>,
}

struct ParsedCargo {
    entries: Vec<CargoEntry>,
    headers: Vec<vos_shape_check::toml::Header>,
    origins: Vec<CargoEntryOrigin>,
    inline_tables: Vec<CargoInlineTableOrigin>,
    assignments: Vec<CargoKeyValueAssignment>,
    events: Vec<CargoSourceEvent>,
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

/// A read-only identity match against a descriptor compiled into this
/// library. It is not a proof, a compiled-code check, or an authenticated run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedAdapterMatch {
    descriptor_id: &'static str,
    fingerprint: String,
    source_sha256: String,
    configuration_label: Option<(&'static str, u64)>,
}

impl ReviewedAdapterMatch {
    pub fn descriptor_id(&self) -> &'static str {
        self.descriptor_id
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn source_sha256(&self) -> &str {
        &self.source_sha256
    }

    pub fn configuration_label(&self) -> Option<(&'static str, u64)> {
        self.configuration_label
    }
}

#[derive(Clone, Copy)]
struct ReviewedConfigurationPin {
    contract_package: &'static str,
    contract_interface: &'static str,
    contract_vos_sha256: &'static str,
    contract_cargo_identity_required: bool,
    key: &'static str,
    value: u64,
    getter_operation: &'static str,
    getter_export: &'static str,
    example_name: &'static str,
    source_body: &'static str,
}

#[derive(Clone, Copy)]
struct ReviewedComponentMetadataPin {
    kind: crate::inputs::ImplKind,
    obligations: &'static [vos_manifest::Tier],
}

#[derive(Clone, Copy)]
struct ReviewedRolePin {
    operation: &'static str,
    export: &'static str,
    role: StateRole,
    model: &'static str,
    state_type: &'static str,
    closure_required: bool,
    init_example: Option<&'static str>,
    source_body: &'static str,
}

#[derive(Clone, Copy)]
struct ReviewedAdapterDescriptor {
    id: &'static str,
    version: &'static str,
    package_id: &'static str,
    warrant_module: &'static str,
    logical_spec_path: &'static str,
    spec_sha256: &'static str,
    bindings_sha256: &'static str,
    source_path: &'static str,
    source_sha256: &'static str,
    rust_crate: &'static str,
    module_marker: &'static str,
    trait_path: &'static str,
    associated_state: &'static str,
    associated_state_type: &'static str,
    ghost_image: &'static str,
    component_metadata: ReviewedComponentMetadataPin,
    roles: &'static [ReviewedRolePin],
    configuration: Option<ReviewedConfigurationPin>,
}

// This is intentionally a fixture descriptor only. None of the current five
// split-wrapper adopters are registered as paired adapters.
const PAIRED_FIXTURE_ROLES: &[ReviewedRolePin] = &[
    ReviewedRolePin {
        operation: "init",
        export: "vos_ghost_init",
        role: StateRole::Init,
        model: "inv_impl",
        state_type: "Image",
        closure_required: false,
        init_example: Some("init_honest"),
        source_body: "{ let State { live, code } = < Fixture as Stepper > :: init ( cfg ) ; Image { live, code } }",
    },
    ReviewedRolePin {
        operation: "advance",
        export: "vos_ghost_advance",
        role: StateRole::Step,
        model: "inv_impl",
        state_type: "Image",
        closure_required: true,
        init_example: None,
        source_body: "{ let ( answer, State { live, code } ) = < Fixture as Stepper > :: advance ( State { live : s . live, code : s . code, } , mode , ) ; ( answer, Image { live, code } ) }",
    },
];

const PAIRED_FIXTURE_DESCRIPTOR: ReviewedAdapterDescriptor = ReviewedAdapterDescriptor {
    id: "d171b-paired-fixture-v1",
    version: "1",
    package_id: "rust/d171b-paired-fixture",
    warrant_module: "d171b_paired_fixture",
    logical_spec_path: "code/specs/d171b-paired-fixture.warrant",
    spec_sha256: "7addb7ffb7c830812bd2783804bd205085a384da4bd58557626374a9940ef2ab",
    bindings_sha256: "8635231ef59e15cef7f353d5805aa4ab54edcfb2382ab68daab6f42d42de1cc9",
    source_path: "lib.rs",
    source_sha256: "6f7d7f16e985d675f3ecfd5d8545ccc8a02997523a9a9e083de7e7324b5f622b",
    rust_crate: "d171b_paired_fixture",
    module_marker: "Fixture",
    trait_path: "Stepper",
    associated_state: "State",
    associated_state_type: "State",
    ghost_image: "Image",
    component_metadata: ReviewedComponentMetadataPin {
        kind: crate::inputs::ImplKind::Production,
        obligations: &[vos_manifest::Tier::Safety],
    },
    roles: PAIRED_FIXTURE_ROLES,
    configuration: Some(ReviewedConfigurationPin {
        contract_package: "d171b-paired-contract",
        contract_interface: "paired",
        contract_vos_sha256: "811e3de6d206a5dd3e0f85d64d4003adf13f3a86e59aa4061b561f77bedcc888",
        contract_cargo_identity_required: true,
        key: "B",
        value: 8,
        getter_operation: "cfg_b",
        getter_export: "vos_ghost_cfg_b",
        example_name: "cfg_b_is_eight",
        source_body: "{ CfgB { value : < Fixture as Stepper > :: B , } }",
    }),
};

fn reviewed_descriptor(id: &str) -> Option<&'static ReviewedAdapterDescriptor> {
    (id == PAIRED_FIXTURE_DESCRIPTOR.id).then_some(&PAIRED_FIXTURE_DESCRIPTOR)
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

    /// Match a descriptor selected from the closed in-library descriptor
    /// table. Unknown IDs refuse. The only descriptor currently registered is
    /// a synthetic paired fixture; current split-wrapper adopters are not
    /// treated as paired implementations.
    pub fn match_reviewed_descriptor(
        &self,
        descriptor_id: &str,
    ) -> Result<ReviewedAdapterMatch, AdapterInputError> {
        let descriptor = reviewed_descriptor(descriptor_id).ok_or_else(|| {
            AdapterInputError::new(format!(
                "no reviewed D171b descriptor for {descriptor_id:?}"
            ))
        })?;
        if descriptor.package_id != self.host.package_id()
            || descriptor.logical_spec_path != self.host.spec_path()
            || descriptor.spec_sha256 != self.host.spec_sha256()
            || Some(descriptor.bindings_sha256) != self.host.bindings_sha256()
        {
            return Err(AdapterInputError::new(
                "D171b snapshot identity differs from the reviewed descriptor",
            ));
        }
        let raw_bindings = self.input.host.bindings_bytes.ok_or_else(|| {
            AdapterInputError::new("D171b reviewed descriptor requires raw bindings")
        })?;
        let bindings_text = std::str::from_utf8(raw_bindings)
            .map_err(|error| AdapterInputError::new(format!("bindings are not UTF-8: {error}")))?;
        let bindings = parse_evidence_bindings(bindings_text)
            .map_err(|error| AdapterInputError::new(format!("bindings parse: {error}")))?;
        if bindings.manifest.package != descriptor.rust_crate {
            return Err(AdapterInputError::new(
                "D171b Rust crate identity differs from the reviewed descriptor",
            ));
        }
        let file = self
            .source_tree
            .files
            .iter()
            .find(|file| file.path == descriptor.source_path)
            .ok_or_else(|| AdapterInputError::new("reviewed native source file is missing"))?;
        let source_sha256 = sha256_hex(file.contents);
        if source_sha256 != descriptor.source_sha256 {
            return Err(AdapterInputError::new(
                "native source digest differs from the reviewed descriptor",
            ));
        }
        let source = std::str::from_utf8(file.contents).map_err(|error| {
            AdapterInputError::new(format!("native source is not UTF-8: {error}"))
        })?;
        let context = FileCtx::load(&format!("src/{}", descriptor.source_path), source)
            .map_err(|error| AdapterInputError::new(format!("native source lex: {error:?}")))?;

        let impl_header = format!(
            "impl {} for {} {{ type {} = {};",
            descriptor.trait_path,
            descriptor.module_marker,
            descriptor.associated_state,
            descriptor.associated_state_type
        );
        require_token_sequence(&context, &impl_header)?;
        require_token_sequence(
            &context,
            &format!("pub struct {} {{", descriptor.ghost_image),
        )?;
        validate_role_binding_exports(&bindings, descriptor.roles)?;
        for pin in descriptor.roles {
            require_function_body(&context, pin.export, pin.source_body)?;
        }

        let descriptor_configuration =
            reviewed_dependency_match(descriptor, self.dependencies.as_ref())?;

        let configuration_label = if let Some(pin) = descriptor.configuration {
            debug_assert_eq!(descriptor_configuration, Some((pin.key, pin.value)));
            let getter = bindings
                .manifest
                .bindings
                .get(pin.getter_operation)
                .and_then(|binding| binding.export.as_deref());
            if getter != Some(pin.getter_export) {
                return Err(AdapterInputError::new(
                    "Warrant getter binding differs from the reviewed configuration descriptor",
                ));
            }
            require_function_body(&context, pin.getter_export, pin.source_body)?;
            let example_id = format!(
                "warrant/{}/example/{}",
                descriptor.warrant_module, pin.example_name
            );
            let example = self
                .host
                .points()
                .ok_or_else(|| AdapterInputError::new("host registration plan is unavailable"))?
                .iter()
                .find(|point| point.id() == example_id)
                .ok_or_else(|| {
                    AdapterInputError::new("typed configuration example is not registered")
                })?;
            if example.kind() != "example"
                || example.op() != pin.getter_operation
                || example.verdict() != "pass"
            {
                return Err(AdapterInputError::new(
                    "typed configuration example lacks a passing same-snapshot parent point",
                ));
            }
            descriptor_configuration
        } else {
            debug_assert!(descriptor_configuration.is_none());
            None
        };

        let roles = self.roles.as_ref().ok_or_else(|| {
            AdapterInputError::new("reviewed D171b descriptor requires checked state roles")
        })?;
        validate_role_pins(&roles.roles, descriptor.roles)?;

        Ok(ReviewedAdapterMatch {
            descriptor_id: descriptor.id,
            fingerprint: reviewed_match_fingerprint(self, descriptor),
            source_sha256,
            configuration_label,
        })
    }
}

fn validate_role_pins(
    roles: &[CheckedStateRole],
    expected_roles: &[ReviewedRolePin],
) -> Result<(), AdapterInputError> {
    if roles.len() != expected_roles.len() {
        return Err(AdapterInputError::new(
            "checked Warrant role roster differs from the reviewed descriptor",
        ));
    }
    for (actual, expected) in roles.iter().zip(expected_roles) {
        if actual.op != expected.operation
            || actual.role != expected.role
            || actual.role_inv != expected.model
            || actual.state_type != expected.state_type
            || actual.closure.is_some() != expected.closure_required
            || actual
                .init_example
                .as_ref()
                .map(|example| example.name.as_str())
                != expected.init_example
        {
            return Err(AdapterInputError::new(format!(
                "checked Warrant role `{}` differs from the reviewed descriptor",
                expected.operation
            )));
        }
    }
    Ok(())
}

/// Join every reviewed operation to the exact export in the same parsed
/// binding snapshot before the source checker considers a wrapper body.
/// A sibling function may have the expected body, but it cannot satisfy a
/// different operation's reviewed binding edge.
fn validate_role_binding_exports(
    bindings: &EvidenceBindingFile,
    expected_roles: &[ReviewedRolePin],
) -> Result<(), AdapterInputError> {
    for expected in expected_roles {
        let actual_export = bindings
            .manifest
            .bindings
            .get(expected.operation)
            .and_then(|binding| binding.export.as_deref());
        if actual_export != Some(expected.export) {
            return Err(AdapterInputError::new(format!(
                "Warrant role `{}` binding does not name reviewed export `{}`",
                expected.operation, expected.export
            )));
        }
    }
    Ok(())
}

fn component_metadata_matches(
    actual_kind: crate::inputs::ImplKind,
    actual_obligations: &[vos_manifest::Tier],
    expected: ReviewedComponentMetadataPin,
) -> bool {
    actual_kind == expected.kind && actual_obligations == expected.obligations
}

fn reviewed_dependency_match(
    descriptor: &ReviewedAdapterDescriptor,
    dependencies: Option<&ValidatedDependencySnapshot>,
) -> Result<Option<(&'static str, u64)>, AdapterInputError> {
    let dependency = dependencies.ok_or_else(|| {
        AdapterInputError::new("reviewed D171b descriptor requires captured component metadata")
    })?;
    if !component_metadata_matches(
        dependency.component_kind,
        &dependency.component_obligations,
        descriptor.component_metadata,
    ) {
        return Err(AdapterInputError::new(
            "captured component kind or ordered obligations differ from the reviewed descriptor",
        ));
    }
    if let Some(pin) = descriptor.configuration {
        if dependency.contract_package != pin.contract_package
            || dependency.contract_interface != pin.contract_interface
            || dependency.contract_vos_sha256 != pin.contract_vos_sha256
            || dependency.config.get(pin.key) != Some(&pin.value)
            || (pin.contract_cargo_identity_required && dependency.contract_cargo_sha256.is_none())
        {
            return Err(AdapterInputError::new(
                "captured contract metadata does not match the reviewed configuration descriptor",
            ));
        }
        Ok(Some((pin.key, pin.value)))
    } else {
        Ok(None)
    }
}

fn token_texts_equal(
    actual: &[vos_shape_check::lexer::Token],
    expected: &[vos_shape_check::lexer::Token],
) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(left, right)| left.kind == right.kind && left.text == right.text)
}

fn reviewed_match_fingerprint(
    snapshot: &ValidatedVOSHostSnapshot<'_>,
    descriptor: &ReviewedAdapterDescriptor,
) -> String {
    reviewed_match_fingerprint_for(snapshot.fingerprint.as_str(), descriptor)
}

fn reviewed_match_fingerprint_for(
    host_dependency_fingerprint: &str,
    descriptor: &ReviewedAdapterDescriptor,
) -> String {
    let fields = [
        ("host-dependency", host_dependency_fingerprint),
        ("descriptor-id", descriptor.id),
        ("descriptor-version", descriptor.version),
        ("package", descriptor.package_id),
        ("warrant-path", descriptor.logical_spec_path),
        ("spec-sha256", descriptor.spec_sha256),
        ("bindings-sha256", descriptor.bindings_sha256),
        ("source-path", descriptor.source_path),
        ("source-sha256", descriptor.source_sha256),
    ];
    let mut record = b"vos-d171b-reviewed-adapter-v2\0".to_vec();
    for (label, value) in fields {
        append_reviewed_fingerprint_field(&mut record, label, value);
    }
    append_reviewed_fingerprint_field(
        &mut record,
        "component-kind",
        descriptor.component_metadata.kind.name(),
    );
    append_reviewed_fingerprint_field(
        &mut record,
        "component-obligation-count",
        &descriptor.component_metadata.obligations.len().to_string(),
    );
    for tier in descriptor.component_metadata.obligations {
        append_reviewed_fingerprint_field(&mut record, "component-obligation", tier.name());
    }
    if let Some(config) = descriptor.configuration {
        let numeric_value = config.value.to_string();
        for (label, value) in [
            ("config-contract", config.contract_package),
            ("config-interface", config.contract_interface),
            ("config-contract-vos-sha256", config.contract_vos_sha256),
            ("config-key", config.key),
            ("config-value", numeric_value.as_str()),
            ("config-getter", config.getter_operation),
            ("config-export", config.getter_export),
            ("config-example", config.example_name),
        ] {
            append_reviewed_fingerprint_field(&mut record, label, value);
        }
    }
    sha256_hex(&record)
}

fn append_reviewed_fingerprint_field(record: &mut Vec<u8>, label: &str, value: &str) {
    let label_len = u64::try_from(label.len()).unwrap_or(u64::MAX);
    let value_len = u64::try_from(value.len()).unwrap_or(u64::MAX);
    record.extend_from_slice(&label_len.to_le_bytes());
    record.extend_from_slice(label.as_bytes());
    record.extend_from_slice(&value_len.to_le_bytes());
    record.extend_from_slice(value.as_bytes());
}

fn require_token_sequence(context: &FileCtx, source: &str) -> Result<(), AdapterInputError> {
    let expected = lex(source).map_err(|error| {
        AdapterInputError::new(format!("invalid reviewed token pattern: {error:?}"))
    })?;
    let width = expected.len();
    if width == 0
        || !context
            .toks
            .windows(width)
            .any(|window| token_texts_equal(window, &expected))
    {
        return Err(AdapterInputError::new(
            "native source does not match the reviewed token pattern",
        ));
    }
    Ok(())
}

fn require_function_body(
    context: &FileCtx,
    function: &str,
    expected_body: &str,
) -> Result<(), AdapterInputError> {
    let mut candidates = context
        .toks
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0].is_ident("fn") && pair[1].is_ident(function));
    let Some((start, _)) = candidates.next() else {
        return Err(AdapterInputError::new(format!(
            "native source is missing reviewed export {function}"
        )));
    };
    if candidates.next().is_some() {
        return Err(AdapterInputError::new(format!(
            "native source duplicates reviewed export {function}"
        )));
    }
    let open = (start + 2..context.toks.len())
        .find(|index| context.toks[*index].is_punct("{"))
        .ok_or_else(|| AdapterInputError::new(format!("export {function} has no body")))?;
    let close = context.pair[open];
    let pattern = FileCtx::load(
        "<reviewed-function-body>",
        &format!("fn expected() {expected_body}"),
    )
    .map_err(|error| AdapterInputError::new(format!("invalid reviewed body: {error:?}")))?;
    let pattern_open = pattern
        .toks
        .iter()
        .position(|token| token.is_punct("{"))
        .ok_or_else(|| AdapterInputError::new("reviewed function body is malformed"))?;
    let pattern_close = pattern.pair[pattern_open];
    if !token_texts_equal(
        &context.toks[open..=close],
        &pattern.toks[pattern_open..=pattern_close],
    ) {
        return Err(AdapterInputError::new(format!(
            "export {function} does not match the reviewed closed source grammar"
        )));
    }
    Ok(())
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

fn cargo_values<'a>(entries: &'a [CargoEntry], path: &[&str]) -> Vec<&'a CargoValue> {
    entries
        .iter()
        .filter_map(|entry| {
            entry
                .path
                .iter()
                .map(String::as_str)
                .eq(path.iter().copied())
                .then_some(&entry.value)
        })
        .collect()
}

fn cargo_string<'a>(
    entries: &'a [CargoEntry],
    path: &[&str],
) -> Result<&'a str, AdapterInputError> {
    let mut values = cargo_values(entries, path).into_iter();
    match (values.next(), values.next()) {
        (Some(CargoValue::Str(value)), None) => Ok(value),
        (_, Some(_)) => Err(AdapterInputError::new(format!(
            "Cargo.toml has duplicate fields for {}",
            path.join(".")
        ))),
        _ => Err(AdapterInputError::new(format!(
            "Cargo.toml is missing the string field {}",
            path.join(".")
        ))),
    }
}

fn reject_array_table_prefix(
    cargo: &ParsedCargo,
    prefix: &[&str],
    label: &str,
) -> Result<(), AdapterInputError> {
    if cargo.headers.iter().any(|header| {
        let path = header.path.iter().map(String::as_str).collect::<Vec<_>>();
        header.kind == CargoHeaderKind::ArrayTable && prefix.starts_with(path.as_slice())
    }) {
        return Err(AdapterInputError::new(format!(
            "Cargo.toml {label} is declared in an array-of-tables context"
        )));
    }
    Ok(())
}

fn reject_duplicate_table_header(
    cargo: &ParsedCargo,
    path: &[&str],
    label: &str,
) -> Result<(), AdapterInputError> {
    for prefix_len in 1..=path.len() {
        let prefix = &path[..prefix_len];
        let mut count = cargo.headers.iter().filter(|header| {
            header
                .path
                .iter()
                .map(String::as_str)
                .eq(prefix.iter().copied())
        });
        if count.next().is_some() && count.next().is_some() {
            return Err(AdapterInputError::new(format!(
                "Cargo.toml has duplicate {label} table headers"
            )));
        }
    }
    Ok(())
}

fn reject_closed_inline_ancestor(
    cargo: &ParsedCargo,
    consumed_field: &[&str],
    label: &str,
) -> Result<(), AdapterInputError> {
    let consumed_index = cargo
        .entries
        .iter()
        .enumerate()
        .find(|entry| {
            entry
                .1
                .path
                .iter()
                .map(String::as_str)
                .eq(consumed_field.iter().copied())
        })
        .map(|(index, _)| index)
        .ok_or_else(|| {
            AdapterInputError::new(format!(
                "Cargo.toml is missing the {label} identity field {}",
                consumed_field.join(".")
            ))
        })?;
    if cargo.entries.iter().any(|entry| {
        let entry_path = entry.path.iter().map(String::as_str).collect::<Vec<_>>();
        entry_path.len() > consumed_field.len() && entry_path.starts_with(consumed_field)
    }) {
        return Err(AdapterInputError::new(format!(
            "Cargo.toml {label} scalar field has descendant keys"
        )));
    }
    for prefix_len in 1..consumed_field.len() {
        let prefix = &consumed_field[..prefix_len];
        let mut tables = cargo.inline_tables.iter().filter(|table| {
            cargo.entries.get(table.marker_entry).is_some_and(|entry| {
                entry
                    .path
                    .iter()
                    .map(String::as_str)
                    .eq(prefix.iter().copied())
            })
        });
        let Some(table) = tables.next() else {
            continue;
        };
        if tables.next().is_some() {
            return Err(AdapterInputError::new(format!(
                "Cargo.toml {label} has multiple inline definitions for {}",
                prefix.join(".")
            )));
        }
        let marker_valid = cargo
            .entries
            .get(table.marker_entry)
            .zip(cargo.origins.get(table.marker_entry))
            .is_some_and(|(entry, origin)| {
                matches!(entry.value, CargoValue::Table)
                    && entry
                        .path
                        .iter()
                        .map(String::as_str)
                        .eq(prefix.iter().copied())
                    && matches!(origin, CargoEntryOrigin::Assignment(_))
            });
        if !marker_valid {
            return Err(AdapterInputError::new(format!(
                "Cargo.toml {label} has inconsistent inline table provenance"
            )));
        }
        if cargo.headers.iter().any(|header| {
            header
                .path
                .iter()
                .map(String::as_str)
                .eq(prefix.iter().copied())
        }) {
            return Err(AdapterInputError::new(format!(
                "Cargo.toml {label} mixes an inline table with an explicit table"
            )));
        }
        let interval = table.first_entry..table.end_entry;
        let has_entry_outside_inline = cargo.entries.iter().enumerate().any(|(index, entry)| {
            let entry_path = entry.path.iter().map(String::as_str).collect::<Vec<_>>();
            entry_path.starts_with(prefix)
                && index != table.marker_entry
                && !interval.contains(&index)
        });
        if has_entry_outside_inline || !interval.contains(&consumed_index) {
            return Err(AdapterInputError::new(format!(
                "Cargo.toml {label} extends a closed inline table"
            )));
        }
    }
    Ok(())
}

fn reject_non_table_ancestor(
    cargo: &ParsedCargo,
    required_path: &[&str],
    label: &str,
) -> Result<(), AdapterInputError> {
    for prefix_len in 1..required_path.len() {
        let prefix = &required_path[..prefix_len];
        if cargo.entries.iter().any(|entry| {
            entry
                .path
                .iter()
                .map(String::as_str)
                .eq(prefix.iter().copied())
                && !matches!(entry.value, CargoValue::Table)
        }) {
            return Err(AdapterInputError::new(format!(
                "Cargo.toml {label} has a non-table ancestor"
            )));
        }
    }
    Ok(())
}

/// Refuse source-order transitions that TOML treats as reopening or
/// traversing a table created by a dotted key. The bounded adapter only
/// checks the handful of package/dependency prefixes it consumes; it does
/// not attempt to validate arbitrary Cargo TOML semantics.
fn reject_conflicting_table_transitions(
    cargo: &ParsedCargo,
    prefix: &[&str],
    label: &str,
) -> Result<(), AdapterInputError> {
    let mut dotted_created = false;
    let mut explicit_header_seen = false;
    for event in &cargo.events {
        match *event {
            CargoSourceEvent::Header(index) => {
                let header = cargo.headers.get(index).ok_or_else(|| {
                    AdapterInputError::new("Cargo.toml source header index is inconsistent")
                })?;
                let path = header.path.iter().map(String::as_str).collect::<Vec<_>>();
                if path == prefix {
                    if dotted_created {
                        return Err(AdapterInputError::new(format!(
                            "Cargo.toml {label} table is reopened after a dotted key"
                        )));
                    }
                    explicit_header_seen = true;
                }
            }
            CargoSourceEvent::Assignment(index) => {
                let assignment = cargo.assignments.get(index).ok_or_else(|| {
                    AdapterInputError::new("Cargo.toml source assignment index is inconsistent")
                })?;
                let header = assignment.header_path.as_slice();
                let suffix_len = prefix.len().saturating_sub(header.len());
                let header_matches = prefix
                    .iter()
                    .take(header.len())
                    .zip(header.iter())
                    .all(|(expected, actual)| *expected == actual);
                if header.len() < prefix.len()
                    && header_matches
                    && assignment.key_path.len() > suffix_len
                    && assignment
                        .key_path
                        .iter()
                        .map(String::as_str)
                        .take(suffix_len)
                        .eq(prefix[header.len()..].iter().copied())
                {
                    if explicit_header_seen {
                        return Err(AdapterInputError::new(format!(
                            "Cargo.toml {label} dotted key traverses a previously declared table"
                        )));
                    }
                    dotted_created = true;
                }
            }
        }
    }
    Ok(())
}

fn reject_absent_optional_table(
    cargo: &ParsedCargo,
    path: &[&str],
    label: &str,
) -> Result<(), AdapterInputError> {
    if cargo.entries.iter().any(|entry| {
        let entry_path = entry.path.iter().map(String::as_str).collect::<Vec<_>>();
        entry_path.len() > path.len() && entry_path.starts_with(path)
    }) || cargo.headers.iter().any(|header| {
        let header_path = header.path.iter().map(String::as_str).collect::<Vec<_>>();
        header_path.len() >= path.len() && header_path.starts_with(path)
    }) {
        return Err(AdapterInputError::new(format!(
            "Cargo.toml {label} has descendants without its optional scalar"
        )));
    }
    Ok(())
}

fn parse_cargo_entries(bytes: &[u8], label: &str) -> Result<ParsedCargo, AdapterInputError> {
    if bytes.len() > CARGO_TOML_MAX_BYTES {
        return Err(AdapterInputError::new(format!(
            "{label} exceeds the Cargo.toml cap"
        )));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|error| AdapterInputError::new(format!("{label} is not UTF-8: {error}")))?;
    let parsed = parse_cargo_toml(text).map_err(|error| {
        AdapterInputError::new(format!("{label}: line {}: {}", error.line, error.message))
    })?;
    let entries = parsed.entries;
    let headers = parsed.headers;
    let origins = parsed.entry_origins;
    let inline_tables = parsed.inline_tables;
    let assignments = parsed.assignments;
    let events = parsed.events;
    if entries.len() != origins.len() {
        return Err(AdapterInputError::new(format!(
            "{label} parser origin index is inconsistent"
        )));
    }
    Ok(ParsedCargo {
        entries,
        headers,
        origins,
        inline_tables,
        assignments,
        events,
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
    let component_vos_text =
        std::str::from_utf8(&captured.component_vos_toml).map_err(|error| {
            AdapterInputError::new(format!("component vos.toml is not UTF-8: {error}"))
        })?;
    let component_manifest = parse_vos_toml(component_vos_text)
        .map_err(|(_, error)| AdapterInputError::new(format!("component vos.toml: {error}")))?;
    let (component_kind, component_contract) =
        crate::inputs::validate_impl_identity(&component_manifest)
            .map_err(|errors| AdapterInputError::new(errors.join("; ")))?;
    if component_contract != captured.contract_package {
        return Err(AdapterInputError::new(
            "component vos.toml contract name differs from the captured dependency",
        ));
    }

    let component_entries =
        parse_cargo_entries(&captured.component_cargo_toml, "component Cargo.toml")?;
    reject_array_table_prefix(&component_entries, &["package"], "package identity")?;
    reject_duplicate_table_header(&component_entries, &["package"], "package")?;
    reject_conflicting_table_transitions(&component_entries, &["package"], "package identity")?;
    reject_non_table_ancestor(&component_entries, &["package", "name"], "package identity")?;
    reject_closed_inline_ancestor(&component_entries, &["package", "name"], "package identity")?;
    if cargo_string(&component_entries.entries, &["package", "name"])? != captured.component_package
    {
        return Err(AdapterInputError::new(
            "component Cargo.toml package name differs from the host package",
        ));
    }
    let dependency_prefix = ["dependencies", captured.contract_package.as_str()];
    reject_conflicting_table_transitions(
        &component_entries,
        &["dependencies"],
        "dependency table",
    )?;
    reject_array_table_prefix(&component_entries, &dependency_prefix, "direct dependency")?;
    reject_duplicate_table_header(&component_entries, &dependency_prefix, "dependency")?;
    reject_conflicting_table_transitions(
        &component_entries,
        &dependency_prefix,
        "direct dependency",
    )?;
    reject_non_table_ancestor(&component_entries, &dependency_prefix, "direct dependency")?;
    let dependency_path_key = ["dependencies", captured.contract_package.as_str(), "path"];
    reject_non_table_ancestor(
        &component_entries,
        &dependency_path_key,
        "direct dependency",
    )?;
    reject_closed_inline_ancestor(
        &component_entries,
        &dependency_path_key,
        "direct dependency",
    )?;
    let dependency_path = cargo_string(&component_entries.entries, &dependency_path_key)?;
    if dependency_path != format!("../{}", captured.contract_package) {
        return Err(AdapterInputError::new(
            "component Cargo.toml does not use the exact sibling contract path",
        ));
    }
    let mut package_values = cargo_values(
        &component_entries.entries,
        &[
            "dependencies",
            captured.contract_package.as_str(),
            "package",
        ],
    )
    .into_iter();
    if let Some(value) = package_values.next() {
        if package_values.next().is_some() {
            return Err(AdapterInputError::new(
                "component Cargo.toml has duplicate dependency package fields",
            ));
        }
        reject_closed_inline_ancestor(
            &component_entries,
            &[
                "dependencies",
                captured.contract_package.as_str(),
                "package",
            ],
            "dependency package override",
        )?;
        match value {
            CargoValue::Str(package) if package == &captured.contract_package => {}
            CargoValue::Str(_) => {
                return Err(AdapterInputError::new(
                    "component Cargo.toml dependency package override differs from the contract",
                ));
            }
            _ => {
                return Err(AdapterInputError::new(
                    "component Cargo.toml dependency package override is not a string",
                ));
            }
        }
    } else {
        reject_absent_optional_table(
            &component_entries,
            &[
                "dependencies",
                captured.contract_package.as_str(),
                "package",
            ],
            "dependency package override",
        )?;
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
    let component_obligations = crate::inputs::validate_impl_obligations(
        &component_manifest,
        &captured.contract_package,
        &contract,
    )
    .map_err(|errors| AdapterInputError::new(errors.join("; ")))?;

    if let Some(contract_cargo) = &captured.contract_cargo_toml {
        let entries = parse_cargo_entries(contract_cargo, "contract Cargo.toml")?;
        reject_array_table_prefix(&entries, &["package"], "package identity")?;
        reject_duplicate_table_header(&entries, &["package"], "package")?;
        reject_conflicting_table_transitions(&entries, &["package"], "contract package")?;
        reject_non_table_ancestor(&entries, &["package", "name"], "package identity")?;
        reject_closed_inline_ancestor(&entries, &["package", "name"], "package identity")?;
        if cargo_string(&entries.entries, &["package", "name"])? != captured.contract_package {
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

    let config = contract
        .config
        .into_iter()
        .map(|entry| (entry.key, entry.value))
        .collect();
    Ok(ValidatedDependencySnapshot {
        fingerprint,
        contract_package: contract.package,
        contract_interface: contract.iface,
        contract_vos_sha256,
        contract_cargo_sha256,
        component_kind,
        component_obligations,
        config,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use coding_adventures_warrant_grammar::evidence::state_roles::InitArgumentKind;
    use std::time::{SystemTime, UNIX_EPOCH};

    const PAIRED_SOURCE: &str = include_str!("../tests/fixtures/d171b_paired/src/lib.rs");
    const PAIRED_BINDINGS: &str = include_str!("../tests/fixtures/d171b_paired/evidence.bindings");
    const COMPONENT_VOS: &[u8] =
        include_bytes!("../tests/fixtures/d171b_paired/dependencies/component.vos.toml");
    const COMPONENT_CARGO: &[u8] =
        include_bytes!("../tests/fixtures/d171b_paired/dependencies/component.Cargo.toml");
    const CONTRACT_VOS_TOML: &[u8] =
        include_bytes!("../tests/fixtures/d171b_paired/dependencies/contract.vos.toml");
    const CONTRACT_CARGO: &[u8] =
        include_bytes!("../tests/fixtures/d171b_paired/dependencies/contract.Cargo.toml");
    const CONTRACT_VOS: &[u8] =
        include_bytes!("../tests/fixtures/d171b_paired/dependencies/contract.vos");
    const POLICY_SAFETY: &[vos_manifest::Tier] =
        &[vos_manifest::Tier::Policy, vos_manifest::Tier::Safety];
    const SAFETY_POLICY: &[vos_manifest::Tier] =
        &[vos_manifest::Tier::Safety, vos_manifest::Tier::Policy];
    const POLICY_ONLY: &[vos_manifest::Tier] = &[vos_manifest::Tier::Policy];

    fn capture_fixture_dependencies() -> (std::path::PathBuf, ValidatedDependencySnapshot) {
        let trusted_temp = std::env::temp_dir()
            .canonicalize()
            .expect("the operating-system temp directory is trusted");
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the system clock is after the Unix epoch")
            .as_nanos();
        let root = trusted_temp.join(format!("vos-d194-metadata-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&root).expect("the unique fixture root must not already exist");
        let component = root.join("code/packages/rust/d171b-paired-fixture");
        let contract = root.join("code/packages/rust/d171b-paired-contract");
        std::fs::create_dir_all(&component).unwrap();
        std::fs::create_dir_all(&contract).unwrap();
        std::fs::create_dir_all(root.join("code/specs")).unwrap();
        std::fs::write(component.join("vos.toml"), COMPONENT_VOS).unwrap();
        std::fs::write(component.join("Cargo.toml"), COMPONENT_CARGO).unwrap();
        std::fs::write(contract.join("vos.toml"), CONTRACT_VOS_TOML).unwrap();
        std::fs::write(contract.join("Cargo.toml"), CONTRACT_CARGO).unwrap();
        std::fs::write(contract.join("contract.vos"), CONTRACT_VOS).unwrap();

        let captured = capture_dependency_files(&root, "rust/d171b-paired-fixture", true)
            .expect("capture exact fixture dependency files through the production reader");
        let validated = validate_dependency_files("rust/d171b-paired-fixture", &captured)
            .expect("admit the exact fixture dependency metadata");
        (root, validated)
    }

    #[test]
    fn descriptor_component_metadata_is_typed_ordered_and_fingerprinted() {
        let descriptor = PAIRED_FIXTURE_DESCRIPTOR;
        let expected = descriptor.component_metadata;
        assert!(component_metadata_matches(
            crate::inputs::ImplKind::Production,
            &[vos_manifest::Tier::Safety],
            expected,
        ));
        assert!(!component_metadata_matches(
            crate::inputs::ImplKind::Reference,
            &[vos_manifest::Tier::Safety],
            expected,
        ));
        assert!(!component_metadata_matches(
            crate::inputs::ImplKind::Production,
            &[],
            expected,
        ));
        assert!(!component_metadata_matches(
            crate::inputs::ImplKind::Production,
            POLICY_SAFETY,
            expected,
        ));

        let metadata_only = ReviewedAdapterDescriptor {
            component_metadata: ReviewedComponentMetadataPin {
                kind: crate::inputs::ImplKind::Production,
                obligations: POLICY_SAFETY,
            },
            configuration: None,
            ..descriptor
        };
        assert!(component_metadata_matches(
            crate::inputs::ImplKind::Production,
            POLICY_SAFETY,
            metadata_only.component_metadata,
        ));
        assert!(!component_metadata_matches(
            crate::inputs::ImplKind::Production,
            &[vos_manifest::Tier::Safety],
            metadata_only.component_metadata,
        ));
        assert!(!component_metadata_matches(
            crate::inputs::ImplKind::Production,
            SAFETY_POLICY,
            metadata_only.component_metadata,
        ));

        let (root, validated_dependencies) = capture_fixture_dependencies();
        let no_configuration = ReviewedAdapterDescriptor {
            component_metadata: descriptor.component_metadata,
            configuration: None,
            ..descriptor
        };
        let configuration_label =
            reviewed_dependency_match(&no_configuration, Some(&validated_dependencies))
                .expect("the private no-config descriptor validates captured metadata");
        assert_eq!(configuration_label, None);
        let missing_metadata =
            reviewed_dependency_match(&metadata_only, Some(&validated_dependencies))
                .expect_err("the private multi-tier pin refuses captured single-tier metadata");
        assert!(missing_metadata
            .to_string()
            .contains("component kind or ordered obligations"));
        let missing = reviewed_dependency_match(&metadata_only, None)
            .expect_err("the no-config descriptor must refuse when dependency metadata is absent");
        assert!(missing
            .to_string()
            .contains("requires captured component metadata"));
        std::fs::remove_dir_all(root).expect("remove the isolated metadata fixture");

        let changed_pin = ReviewedAdapterDescriptor {
            component_metadata: ReviewedComponentMetadataPin {
                kind: descriptor.component_metadata.kind,
                obligations: POLICY_SAFETY,
            },
            ..descriptor
        };
        let first = reviewed_match_fingerprint_for("same-snapshot", &descriptor);
        let repeated = reviewed_match_fingerprint_for("same-snapshot", &descriptor);
        assert_eq!(
            first, repeated,
            "the same snapshot and descriptor are stable"
        );

        let kind_only_change = ReviewedAdapterDescriptor {
            component_metadata: ReviewedComponentMetadataPin {
                kind: crate::inputs::ImplKind::Reference,
                obligations: descriptor.component_metadata.obligations,
            },
            ..descriptor
        };
        assert_ne!(
            first,
            reviewed_match_fingerprint_for("same-snapshot", &kind_only_change),
            "the expected implementation kind is fingerprinted",
        );

        let tier_name_only_change = ReviewedAdapterDescriptor {
            component_metadata: ReviewedComponentMetadataPin {
                kind: descriptor.component_metadata.kind,
                obligations: POLICY_ONLY,
            },
            ..descriptor
        };
        assert_ne!(
            first,
            reviewed_match_fingerprint_for("same-snapshot", &tier_name_only_change),
            "same-cardinality tier-name changes are fingerprinted",
        );

        assert_ne!(
            first,
            reviewed_match_fingerprint_for("same-snapshot", &changed_pin),
            "obligation count and ordered tier names are fingerprinted",
        );

        let ordered_pin = ReviewedAdapterDescriptor {
            component_metadata: ReviewedComponentMetadataPin {
                kind: descriptor.component_metadata.kind,
                obligations: POLICY_SAFETY,
            },
            ..descriptor
        };
        let reversed_pin = ReviewedAdapterDescriptor {
            component_metadata: ReviewedComponentMetadataPin {
                kind: descriptor.component_metadata.kind,
                obligations: SAFETY_POLICY,
            },
            ..descriptor
        };
        assert_ne!(
            reviewed_match_fingerprint_for("same-snapshot", &ordered_pin),
            reviewed_match_fingerprint_for("same-snapshot", &reversed_pin),
            "the expected obligation order is fingerprinted",
        );
    }

    #[test]
    fn closed_paired_wrapper_tokens_reject_old_or_split_successors() {
        let good = FileCtx::load("src/lib.rs", PAIRED_SOURCE).unwrap();
        for pin in PAIRED_FIXTURE_DESCRIPTOR.roles {
            require_function_body(&good, pin.export, pin.source_body).unwrap();
        }

        let getter = PAIRED_FIXTURE_DESCRIPTOR.configuration.unwrap();
        require_function_body(&good, getter.getter_export, getter.source_body).unwrap();
        let changed_getter = PAIRED_SOURCE.replace("value: <Fixture as Stepper>::B,", "value: 7,");
        let changed_getter_ctx = FileCtx::load("src/lib.rs", &changed_getter).unwrap();
        assert!(require_function_body(
            &changed_getter_ctx,
            getter.getter_export,
            getter.source_body,
        )
        .is_err());
        let duplicated_getter =
            format!("{PAIRED_SOURCE}\npub fn vos_ghost_cfg_b() -> CfgB {{ CfgB {{ value: 8 }} }}");
        let duplicated_getter_ctx = FileCtx::load("src/lib.rs", &duplicated_getter).unwrap();
        assert!(require_function_body(
            &duplicated_getter_ctx,
            getter.getter_export,
            getter.source_body,
        )
        .is_err());

        let mismatched_roles = [CheckedStateRole {
            op: "init".to_owned(),
            role: StateRole::Init,
            role_inv: "different_model".to_owned(),
            state_type: "Image".to_owned(),
            closure: None,
            init_example: None,
            init_argument: Some(InitArgumentKind::Ground {
                config_type: "U8".to_owned(),
            }),
        }];
        assert!(validate_role_pins(&mismatched_roles, &PAIRED_FIXTURE_ROLES[..1]).is_err());

        let old_state = PAIRED_SOURCE.replace(
            "(answer, Image { live, code })",
            "(answer, Image { live: s.live, code: s.code })",
        );
        let old_state_ctx = FileCtx::load("src/lib.rs", &old_state).unwrap();
        let advance = &PAIRED_FIXTURE_DESCRIPTOR.roles[1];
        assert!(
            require_function_body(&old_state_ctx, advance.export, advance.source_body).is_err()
        );

        let changed_answer = PAIRED_SOURCE.replace(
            "(answer, Image { live, code })",
            "(mode, Image { live, code })",
        );
        let changed_answer_ctx = FileCtx::load("src/lib.rs", &changed_answer).unwrap();
        assert!(
            require_function_body(&changed_answer_ctx, advance.export, advance.source_body)
                .is_err()
        );

        let multiple_calls = PAIRED_SOURCE.replace(
            "let (answer, State { live, code }) = <Fixture as Stepper>::advance(",
            "let _extra = <Fixture as Stepper>::advance(State { live: s.live, code: s.code }, mode); let (answer, State { live, code }) = <Fixture as Stepper>::advance(",
        );
        let multiple_calls_ctx = FileCtx::load("src/lib.rs", &multiple_calls).unwrap();
        assert!(
            require_function_body(&multiple_calls_ctx, advance.export, advance.source_body,)
                .is_err()
        );

        let split_image =
            PAIRED_SOURCE.replace("(answer, Image { live, code })", "Image { live, code }");
        let split_image_ctx = FileCtx::load("src/lib.rs", &split_image).unwrap();
        assert!(
            require_function_body(&split_image_ctx, advance.export, advance.source_body).is_err()
        );
    }

    #[test]
    fn reviewed_role_pins_join_the_parsed_binding_export() {
        let roles = PAIRED_FIXTURE_DESCRIPTOR.roles;
        let parsed = parse_evidence_bindings(PAIRED_BINDINGS)
            .expect("parse the actual checked-in fixture binding bytes");
        validate_role_binding_exports(&parsed, roles)
            .expect("the baseline fixture binds each reviewed role to its exact export");

        let missing_operation = PAIRED_BINDINGS
            .lines()
            .filter(|line| !line.starts_with("op advance "))
            .collect::<Vec<_>>()
            .join("\n");
        let parsed_missing = parse_evidence_bindings(&missing_operation)
            .expect("a syntactically valid binding file may omit an operation");
        assert!(validate_role_binding_exports(&parsed_missing, roles)
            .expect_err("the reviewed advance role requires its operation binding")
            .to_string()
            .contains("role `advance`"));

        let wrong_export = PAIRED_BINDINGS.replace(
            "op advance export=vos_ghost_advance ",
            "op advance export=vos_ghost_wrong_advance ",
        );
        let parsed_wrong = parse_evidence_bindings(&wrong_export)
            .expect("a different well-formed export is a parsed binding, not a parser error");
        assert!(validate_role_binding_exports(&parsed_wrong, roles)
            .expect_err("the operation must use the reviewed export")
            .to_string()
            .contains("does not name reviewed export"));

        let advance = roles
            .iter()
            .find(|role| role.operation == "advance")
            .expect("the closed fixture descriptor contains its step role");
        let sibling = "vos_ghost_advance_sibling";
        let sibling_source = format!(
            "{PAIRED_SOURCE}\npub fn {sibling}(s: Image, mode: u8) -> (u8, Image) {}",
            advance.source_body
        );
        let sibling_context = FileCtx::load("src/lib.rs", &sibling_source).unwrap();
        require_function_body(&sibling_context, sibling, advance.source_body)
            .expect("the negative control includes a real sibling wrapper with the pinned body");

        let sibling_export = PAIRED_BINDINGS.replace(
            "op advance export=vos_ghost_advance ",
            &format!("op advance export={sibling} "),
        );
        let parsed_sibling = parse_evidence_bindings(&sibling_export)
            .expect("the sibling wrapper is a syntactically valid export binding");
        assert!(validate_role_binding_exports(&parsed_sibling, roles)
            .expect_err("a sibling's existing source body cannot replace the reviewed edge")
            .to_string()
            .contains("does not name reviewed export"));
    }
}
