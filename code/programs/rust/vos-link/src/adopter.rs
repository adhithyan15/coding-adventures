//! D171b's VOS-specific adapter foundation.
//!
//! The generic report crate validates one exact host snapshot. This module
//! keeps the same borrowed bytes beside that opaque result so later VOS checks
//! can join checked roles and native source without rereading a path or parsing
//! the test manifest a second time.

use std::fmt;

use coding_adventures_ca_assurance_report::evidence::{
    validate_host_snapshot, HostSnapshotInput, ValidatedHostRun,
};
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::state_roles::{
    derive_checked_state_roles, CheckedStateRolePlan, EvidenceSourceContext,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use coding_adventures_warrant_ir::source_frame::{parse_warrant_source_frame, SourceTreeSnapshot};
use vos_shape_check::syntax::FileCtx;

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
}

impl<'a> VOSAdapterSnapshotInput<'a> {
    /// Build a D171b input around the exact bytes already captured for D171a.
    pub fn from_host_snapshot(host: HostSnapshotInput<'a>) -> Self {
        Self { host }
    }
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
            Some(
                derive_checked_state_roles(
                    &warrant,
                    &checked,
                    &bindings,
                    context,
                    host.spec_sha256(),
                )
                .map_err(|error| {
                    AdapterInputError::new(format!("D171b source role derivation: {error}"))
                })?,
            )
        }
    };

    Ok(ValidatedVOSHostSnapshot {
        host,
        input,
        source_tree,
        roles,
    })
}
