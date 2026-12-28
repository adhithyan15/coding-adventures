//! # chief-of-staff-tool-api
//!
//! `chief-of-staff-tool-api` is the repository-owned contract between Chief of
//! Staff agents and the tools they can call.
//!
//! The D18D spec divides that contract into three stable pieces:
//!
//! ```text
//! ToolDefinition  -- what exists and what it is allowed to do
//! ToolInvocation  -- one requested call with arguments and provenance
//! ToolEvents      -- the observable execution stream and final result
//! ```
//!
//! This crate owns those nouns plus validation helpers. It deliberately does not
//! launch processes, talk to a model, or perform side effects. Runtime crates can
//! layer approval checks, sandbox execution, and built-in handlers on top of
//! these types without changing the model-facing shape.

#![forbid(unsafe_code)]

use coding_adventures_json_value::{JsonNumber, JsonValue};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::{self, Display, Formatter};

/// Milliseconds since the Unix epoch.
pub type TimestampMs = u64;

// ============================================================================
// ToolDefinition
// ============================================================================

/// Repository-owned dotted identifier for a tool.
///
/// D18D uses lowercase dotted names such as `context.open_session` and
/// `artifact.create`. Each segment must start with an ASCII lowercase letter and
/// may then contain ASCII lowercase letters, digits, or underscores.
pub type ToolId = String;

/// How much side effect risk a tool carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSideEffects {
    None,
    Read,
    Write,
    External,
}

impl ToolSideEffects {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Read => "read",
            Self::Write => "write",
            Self::External => "external",
        }
    }
}

impl Display for ToolSideEffects {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether a tool can be safely retried by a runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolIdempotency {
    Always,
    Conditional,
    Never,
}

impl ToolIdempotency {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Conditional => "conditional",
            Self::Never => "never",
        }
    }
}

impl Display for ToolIdempotency {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether multiple calls to the same tool can run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolConcurrency {
    Safe,
    Serialized,
}

impl ToolConcurrency {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Serialized => "serialized",
        }
    }
}

impl Display for ToolConcurrency {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether a tool emits only a final result or an event stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStreaming {
    None,
    Events,
}

impl ToolStreaming {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Events => "events",
        }
    }
}

impl Display for ToolStreaming {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Stability level advertised by a tool definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStability {
    Experimental,
    Stable,
    Deprecated,
}

impl ToolStability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Experimental => "experimental",
            Self::Stable => "stable",
            Self::Deprecated => "deprecated",
        }
    }
}

impl Display for ToolStability {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Chief of Staff privilege tier required to call a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrivilegeTier {
    Tier0,
    Tier1,
    Tier2,
    Tier3,
}

impl PrivilegeTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tier0 => "tier0",
            Self::Tier1 => "tier1",
            Self::Tier2 => "tier2",
            Self::Tier3 => "tier3",
        }
    }
}

impl Display for PrivilegeTier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One model-facing tool definition.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDefinition {
    pub tool_id: ToolId,
    pub display_name: String,
    pub description: String,
    pub input_schema: JsonSchema,
    pub output_schema: Option<JsonSchema>,
    pub side_effects: ToolSideEffects,
    pub idempotency: ToolIdempotency,
    pub concurrency: ToolConcurrency,
    pub streaming: ToolStreaming,
    pub required_tier: PrivilegeTier,
    pub required_capabilities: Vec<String>,
    pub preferred_lock_scope: Option<String>,
    pub timeout_seconds: Option<u32>,
    pub tags: Vec<String>,
    pub stability: ToolStability,
}

/// Schema-light catalog row for list/read tools that need to inspect tool
/// policy shape before fetching full schemas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDefinitionSummary {
    pub tool_id: ToolId,
    pub display_name: String,
    pub side_effects: ToolSideEffects,
    pub idempotency: ToolIdempotency,
    pub concurrency: ToolConcurrency,
    pub streaming: ToolStreaming,
    pub required_tier: PrivilegeTier,
    pub required_capabilities: Vec<String>,
    pub preferred_lock_scope: Option<String>,
    pub timeout_seconds: Option<u32>,
    pub tags: Vec<String>,
    pub stability: ToolStability,
    pub has_output_schema: bool,
}

impl ToolDefinitionSummary {
    pub fn from_definition(definition: &ToolDefinition) -> Self {
        Self {
            tool_id: definition.tool_id.clone(),
            display_name: definition.display_name.clone(),
            side_effects: definition.side_effects,
            idempotency: definition.idempotency,
            concurrency: definition.concurrency,
            streaming: definition.streaming,
            required_tier: definition.required_tier,
            required_capabilities: definition.required_capabilities.clone(),
            preferred_lock_scope: definition.preferred_lock_scope.clone(),
            timeout_seconds: definition.timeout_seconds,
            tags: definition.tags.clone(),
            stability: definition.stability,
            has_output_schema: definition.output_schema.is_some(),
        }
    }
}

impl ToolDefinition {
    /// Validate definition metadata and both schemas.
    pub fn validate(&self) -> ToolValidationReport {
        let mut report = ToolValidationReport::empty();
        push_id_issue(
            &mut report.errors,
            "tool_id",
            &validate_tool_id(&self.tool_id),
        );
        validate_non_empty("display_name", &self.display_name, &mut report.errors);
        validate_non_empty("description", &self.description, &mut report.errors);
        validate_labels(
            "required_capabilities",
            &self.required_capabilities,
            &mut report.errors,
        );
        validate_labels("tags", &self.tags, &mut report.errors);
        if let Some(scope) = &self.preferred_lock_scope {
            validate_non_empty("preferred_lock_scope", scope, &mut report.errors);
        }
        if self.timeout_seconds == Some(0) {
            report.errors.push(issue(
                "timeout_seconds",
                "timeout must be greater than zero",
            ));
        }
        self.input_schema
            .validate_schema("input_schema", &mut report.errors);
        if let Some(schema) = &self.output_schema {
            schema.validate_schema("output_schema", &mut report.errors);
        }
        report.ok = report.errors.is_empty();
        report
    }

    /// Project the input schema into a provider-neutral JSON Schema document.
    pub fn input_json_schema(&self) -> JsonValue {
        self.input_schema.to_json_schema_value()
    }

    /// Project the output schema into a provider-neutral JSON Schema document.
    pub fn output_json_schema(&self) -> Option<JsonValue> {
        self.output_schema
            .as_ref()
            .map(JsonSchema::to_json_schema_value)
    }

    /// Return the model-gateway-facing schema document for this tool.
    pub fn schema_document(&self) -> ToolSchemaDocument {
        ToolSchemaDocument {
            tool_id: self.tool_id.clone(),
            display_name: self.display_name.clone(),
            description: self.description.clone(),
            input_schema: self.input_json_schema(),
            output_schema: self.output_json_schema(),
        }
    }
}

/// Provider-neutral schema export for model gateway adapters.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSchemaDocument {
    pub tool_id: ToolId,
    pub display_name: String,
    pub description: String,
    pub input_schema: JsonValue,
    pub output_schema: Option<JsonValue>,
}

// ============================================================================
// JSON schema subset
// ============================================================================

/// Small JSON-schema-like validator for tool inputs and outputs.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonSchema {
    Any,
    /// An opaque position the tool DECLARES carries no agent identity.
    ///
    /// Accepts the same arbitrary structure as [`JsonSchema::Any`], and is
    /// walked with the strict `names_an_agent` vocabulary rather than the
    /// narrower `value_key_names_a_peer` one.
    ///
    /// The difference is the whole point. In an undescribed position the keys
    /// `agent`, `principal`, `host_id` and the `*_by` forms are allowed
    /// through, because there they are usually the blob's OWN annotation --
    /// `agent` is a first-class key in this repo's skill-manifest format, and
    /// pairing metadata carrying `initiated_by: "chief-of-staff-test"` is a
    /// label, not a peer reference. Refusing those would make `skill.install`
    /// unable to accept a real manifest.
    ///
    /// That leniency is a hole wherever the bag is NOT a foreign document: a
    /// handler that reaches into it for `requested_by` receives whatever peer
    /// the caller named, and neither S-I7 half objects. `Any` cannot tell the
    /// two cases apart because nothing in it says which one it is. This
    /// variant is the tool saying so.
    ///
    /// Use it for a bag the tool defines the meaning of -- device command
    /// arguments, a filter expression. Keep [`JsonSchema::Any`] for a
    /// document authored elsewhere and passed through.
    AnyWithoutIdentity,
    Null,
    Boolean,
    Integer,
    Number,
    String,
    Array {
        items: Box<JsonSchema>,
    },
    Object {
        properties: Vec<SchemaProperty>,
        required: Vec<String>,
        allow_unknown_fields: bool,
    },
    Enum {
        values: Vec<JsonValue>,
    },
}

impl JsonSchema {
    /// Project the repository-owned schema subset into JSON Schema shape.
    ///
    /// Provider adapters can translate this neutral document into OpenAI,
    /// Anthropic, local-model, or other concrete tool formats without reaching
    /// back into D18D internals.
    pub fn to_json_schema_value(&self) -> JsonValue {
        match self {
            // Projects identically: the distinction is an internal S-I7
            // control, not something a model provider can act on.
            Self::Any | Self::AnyWithoutIdentity => JsonValue::Bool(true),
            Self::Null => json_schema_type("null"),
            Self::Boolean => json_schema_type("boolean"),
            Self::Integer => json_schema_type("integer"),
            Self::Number => json_schema_type("number"),
            Self::String => json_schema_type("string"),
            Self::Array { items } => JsonValue::Object(vec![
                ("type".to_string(), JsonValue::String("array".to_string())),
                ("items".to_string(), items.to_json_schema_value()),
            ]),
            Self::Object {
                properties,
                required,
                allow_unknown_fields,
            } => {
                let mut fields = vec![
                    ("type".to_string(), JsonValue::String("object".to_string())),
                    (
                        "properties".to_string(),
                        JsonValue::Object(
                            properties
                                .iter()
                                .map(|property| {
                                    (
                                        property.name.clone(),
                                        property.schema.to_json_schema_value(),
                                    )
                                })
                                .collect(),
                        ),
                    ),
                    (
                        "additionalProperties".to_string(),
                        JsonValue::Bool(*allow_unknown_fields),
                    ),
                ];
                if !required.is_empty() {
                    fields.push((
                        "required".to_string(),
                        JsonValue::Array(
                            required
                                .iter()
                                .map(|name| JsonValue::String(name.clone()))
                                .collect(),
                        ),
                    ));
                }
                JsonValue::Object(fields)
            }
            Self::Enum { values } => {
                JsonValue::Object(vec![("enum".to_string(), JsonValue::Array(values.clone()))])
            }
        }
    }

    /// Validate a value against this schema.
    /// Validate a value the CALLER supplied, additionally refusing an agent
    /// identity smuggled through a position no schema describes.
    ///
    /// Separate from [`JsonSchema::validate_value`] on purpose. S-I7's second
    /// clause is *the agent cannot supply one*, which is about arguments. The
    /// first clause -- the view contains no agent identity -- is enforced by
    /// refusing peer-naming tools at registration, not by rejecting values.
    ///
    /// Applying this to outputs breaks tools that legitimately return
    /// principal ids: the smart-home audit and access-review readers exist to
    /// report on principals, and they are kept away from V1 agents by the
    /// registration gate rather than by mangling their results.
    pub fn validate_supplied_value(&self, value: &JsonValue) -> ToolValidationReport {
        let mut report = self.validate_value(value);
        let mut errors = Vec::new();
        self.reject_supplied_identities(value, "$", &mut errors);
        if !errors.is_empty() {
            report.errors.extend(errors);
            report.ok = false;
        }
        report
    }

    /// Walk only the positions the schema does not describe.
    fn reject_supplied_identities(
        &self,
        value: &JsonValue,
        path: &str,
        errors: &mut Vec<ToolValidationIssue>,
    ) {
        match (self, value) {
            (Self::Any, _) => reject_agent_identity_keys(value, path, errors),
            (Self::AnyWithoutIdentity, _) => reject_declared_identity_keys(value, path, errors),
            (
                Self::Object {
                    properties,
                    allow_unknown_fields,
                    ..
                },
                JsonValue::Object(fields),
            ) => {
                for (name, child) in fields {
                    let child_path = format!("{path}.{name}");
                    match properties.iter().find(|property| property.name == *name) {
                        Some(property) => {
                            property
                                .schema
                                .reject_supplied_identities(child, &child_path, errors);
                        }
                        None if *allow_unknown_fields => {
                            if value_key_names_a_peer(name) {
                                errors.push(issue(
                                    child_path.clone(),
                                    "field names an agent other than the caller",
                                ));
                            }
                            reject_agent_identity_keys(child, &child_path, errors);
                        }
                        None => {}
                    }
                }
            }
            (Self::Array { items }, JsonValue::Array(values)) => {
                for (index, item) in values.iter().enumerate() {
                    items.reject_supplied_identities(item, &format!("{path}[{index}]"), errors);
                }
            }
            _ => {}
        }
    }

    pub fn validate_value(&self, value: &JsonValue) -> ToolValidationReport {
        let mut report = ToolValidationReport::ok(value.clone());
        self.validate_value_at(value, "$", &mut report.errors);
        report.ok = report.errors.is_empty();
        report
    }

    fn validate_schema(&self, path: &str, errors: &mut Vec<ToolValidationIssue>) {
        match self {
            Self::Array { items } => {
                items.validate_schema(&format!("{path}.items"), errors);
            }
            Self::Object {
                properties,
                required,
                ..
            } => {
                let mut names = BTreeMap::new();
                for property in properties {
                    validate_schema_key(&format!("{path}.properties"), &property.name, errors);
                    if names.insert(property.name.as_str(), ()).is_some() {
                        errors.push(issue(
                            format!("{path}.properties.{}", property.name),
                            "duplicate property",
                        ));
                    }
                    property
                        .schema
                        .validate_schema(&format!("{path}.properties.{}", property.name), errors);
                }
                for name in required {
                    validate_schema_key(&format!("{path}.required"), name, errors);
                    if !properties.iter().any(|property| property.name == *name) {
                        errors.push(issue(
                            format!("{path}.required.{name}"),
                            "required field is not declared as a property",
                        ));
                    }
                }
            }
            Self::Enum { values } if values.is_empty() => {
                errors.push(issue(path, "enum must contain at least one value"));
            }
            Self::Any
            | Self::AnyWithoutIdentity
            | Self::Null
            | Self::Boolean
            | Self::Integer
            | Self::Number
            | Self::String
            | Self::Enum { .. } => {}
        }
    }

    fn validate_value_at(
        &self,
        value: &JsonValue,
        path: &str,
        errors: &mut Vec<ToolValidationIssue>,
    ) {
        match self {
            Self::Any | Self::AnyWithoutIdentity => {}
            Self::Null => {
                if !matches!(value, JsonValue::Null) {
                    errors.push(type_issue(path, "null", value));
                }
            }
            Self::Boolean => {
                if !matches!(value, JsonValue::Bool(_)) {
                    errors.push(type_issue(path, "boolean", value));
                }
            }
            Self::Integer => {
                if !matches!(value, JsonValue::Number(JsonNumber::Integer(_))) {
                    errors.push(type_issue(path, "integer", value));
                }
            }
            Self::Number => match value {
                JsonValue::Number(JsonNumber::Integer(_)) => {}
                JsonValue::Number(JsonNumber::Float(number)) if number.is_finite() => {}
                JsonValue::Number(JsonNumber::Float(_)) => {
                    errors.push(issue(path, "number must be finite"));
                }
                _ => errors.push(type_issue(path, "number", value)),
            },
            Self::String => {
                if !matches!(value, JsonValue::String(_)) {
                    errors.push(type_issue(path, "string", value));
                }
            }
            Self::Array { items } => match value {
                JsonValue::Array(values) => {
                    for (index, item) in values.iter().enumerate() {
                        items.validate_value_at(item, &format!("{path}[{index}]"), errors);
                    }
                }
                _ => errors.push(type_issue(path, "array", value)),
            },
            Self::Object {
                properties,
                required,
                allow_unknown_fields,
            } => match value {
                JsonValue::Object(fields) => {
                    for required_name in required {
                        if !fields.iter().any(|(name, _)| name == required_name) {
                            errors.push(issue(
                                format!("{path}.{required_name}"),
                                "required field is missing",
                            ));
                        }
                    }
                    for (field_name, field_value) in fields {
                        if let Some(property) = properties
                            .iter()
                            .find(|property| property.name == *field_name)
                        {
                            property.schema.validate_value_at(
                                field_value,
                                &format!("{path}.{field_name}"),
                                errors,
                            );
                        } else if !allow_unknown_fields {
                            errors.push(issue(
                                format!("{path}.{field_name}"),
                                "unknown field is not allowed",
                            ));
                        }
                    }
                }
                _ => errors.push(type_issue(path, "object", value)),
            },
            Self::Enum { values } => {
                if !values.iter().any(|candidate| candidate == value) {
                    errors.push(issue(path, "value is not in enum"));
                }
            }
        }
    }
}

/// One named property inside a [`JsonSchema::Object`].
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaProperty {
    pub name: String,
    pub schema: JsonSchema,
}

impl SchemaProperty {
    pub fn new(name: impl Into<String>, schema: JsonSchema) -> Self {
        Self {
            name: name.into(),
            schema,
        }
    }
}

// ============================================================================
// Built-in tool catalog
// ============================================================================

/// Built-in D18D tool families backed by repository services.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuiltinToolFamily {
    Context,
    Artifact,
    Skill,
    Memory,
    Job,
    Vault,
}

impl BuiltinToolFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Context => "context",
            Self::Artifact => "artifact",
            Self::Skill => "skill",
            Self::Memory => "memory",
            Self::Job => "job",
            Self::Vault => "vault",
        }
    }
}

impl Display for BuiltinToolFamily {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Query options for selecting model-facing tool definitions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCatalogQuery {
    pub family: Option<BuiltinToolFamily>,
    pub side_effects: Option<ToolSideEffects>,
    pub max_tier: Option<PrivilegeTier>,
    pub required_capabilities: Vec<String>,
    pub tags: Vec<String>,
    pub stability: Option<ToolStability>,
    pub limit: Option<usize>,
}

impl ToolCatalogQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_family(mut self, family: BuiltinToolFamily) -> Self {
        self.family = Some(family);
        self
    }

    pub fn with_side_effects(mut self, side_effects: ToolSideEffects) -> Self {
        self.side_effects = Some(side_effects);
        self
    }

    pub fn with_max_tier(mut self, max_tier: PrivilegeTier) -> Self {
        self.max_tier = Some(max_tier);
        self
    }

    pub fn requiring_capability(mut self, capability: impl Into<String>) -> Self {
        self.required_capabilities.push(capability.into());
        self
    }

    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    pub fn with_stability(mut self, stability: ToolStability) -> Self {
        self.stability = Some(stability);
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Summary counts for a catalog export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCatalogSummary {
    pub total_tools: usize,
    pub by_family: BTreeMap<String, usize>,
    pub by_required_capability: BTreeMap<String, usize>,
    pub by_tag: BTreeMap<String, usize>,
    pub by_side_effects: BTreeMap<String, usize>,
    pub by_idempotency: BTreeMap<String, usize>,
    pub by_concurrency: BTreeMap<String, usize>,
    pub by_required_tier: BTreeMap<String, usize>,
    pub by_stability: BTreeMap<String, usize>,
    pub streaming_tools: usize,
    pub write_or_external_tools: usize,
    pub serialized_tools: usize,
    pub non_idempotent_tools: usize,
    pub tools_requiring_capabilities: usize,
    pub tools_with_lock_scope: usize,
    pub tools_with_timeout: usize,
    pub tools_with_output_schema: usize,
}

impl ToolCatalogSummary {
    pub fn empty() -> Self {
        Self {
            total_tools: 0,
            by_family: BTreeMap::new(),
            by_required_capability: BTreeMap::new(),
            by_tag: BTreeMap::new(),
            by_side_effects: BTreeMap::new(),
            by_idempotency: BTreeMap::new(),
            by_concurrency: BTreeMap::new(),
            by_required_tier: BTreeMap::new(),
            by_stability: BTreeMap::new(),
            streaming_tools: 0,
            write_or_external_tools: 0,
            serialized_tools: 0,
            non_idempotent_tools: 0,
            tools_requiring_capabilities: 0,
            tools_with_lock_scope: 0,
            tools_with_timeout: 0,
            tools_with_output_schema: 0,
        }
    }

    pub fn from_definitions<'a, I>(definitions: I) -> Self
    where
        I: IntoIterator<Item = &'a ToolDefinition>,
    {
        let mut summary = Self::empty();
        for definition in definitions {
            summary.total_tools += 1;
            increment_count(
                &mut summary.by_family,
                tool_family_label(&definition.tool_id),
            );
            increment_count(
                &mut summary.by_side_effects,
                definition.side_effects.as_str(),
            );
            increment_count(&mut summary.by_idempotency, definition.idempotency.as_str());
            increment_count(&mut summary.by_concurrency, definition.concurrency.as_str());
            increment_count(
                &mut summary.by_required_tier,
                definition.required_tier.as_str(),
            );
            increment_count(&mut summary.by_stability, definition.stability.as_str());
            if definition.streaming == ToolStreaming::Events {
                summary.streaming_tools += 1;
            }
            if matches!(
                definition.side_effects,
                ToolSideEffects::Write | ToolSideEffects::External
            ) {
                summary.write_or_external_tools += 1;
            }
            if definition.concurrency == ToolConcurrency::Serialized {
                summary.serialized_tools += 1;
            }
            if definition.idempotency == ToolIdempotency::Never {
                summary.non_idempotent_tools += 1;
            }
            if !definition.required_capabilities.is_empty() {
                summary.tools_requiring_capabilities += 1;
            }
            if definition.preferred_lock_scope.is_some() {
                summary.tools_with_lock_scope += 1;
            }
            if definition.timeout_seconds.is_some() {
                summary.tools_with_timeout += 1;
            }
            if definition.output_schema.is_some() {
                summary.tools_with_output_schema += 1;
            }
            for capability in &definition.required_capabilities {
                increment_count(&mut summary.by_required_capability, capability.as_str());
            }
            for tag in &definition.tags {
                increment_count(&mut summary.by_tag, tag.as_str());
            }
        }
        summary
    }

    pub fn has_write_or_external_tools(&self) -> bool {
        self.write_or_external_tools > 0
    }

    pub fn has_serialized_tools(&self) -> bool {
        self.serialized_tools > 0
    }

    pub fn has_capability_gates(&self) -> bool {
        self.tools_requiring_capabilities > 0
    }

    pub fn has_timeout_bound_tools(&self) -> bool {
        self.tools_with_timeout > 0
    }

    pub fn required_capability_count(&self, capability: &str) -> usize {
        self.by_required_capability
            .get(capability)
            .copied()
            .unwrap_or(0)
    }

    pub fn tag_count(&self, tag: &str) -> usize {
        self.by_tag.get(tag).copied().unwrap_or(0)
    }

    pub fn has_required_capability(&self, capability: &str) -> bool {
        self.required_capability_count(capability) > 0
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tag_count(tag) > 0
    }
}

/// Provider-facing catalog export for model gateways and portability checks.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCatalogExport {
    pub schema_documents: Vec<ToolSchemaDocument>,
    pub summary: ToolCatalogSummary,
    pub validation: ToolValidationReport,
}

impl ToolCatalogExport {
    pub fn from_definitions<'a, I>(definitions: I) -> Self
    where
        I: IntoIterator<Item = &'a ToolDefinition>,
    {
        let definitions: Vec<&ToolDefinition> = definitions.into_iter().collect();
        Self {
            schema_documents: definitions
                .iter()
                .map(|definition| definition.schema_document())
                .collect(),
            summary: ToolCatalogSummary::from_definitions(definitions.iter().copied()),
            validation: validate_tool_catalog(definitions.iter().copied()),
        }
    }

    pub fn ok(&self) -> bool {
        self.validation.ok
    }

    pub fn tool_ids(&self) -> Vec<&str> {
        self.schema_documents
            .iter()
            .map(|document| document.tool_id.as_str())
            .collect()
    }
}

/// Return the first-phase built-in store/job tool definitions from D18D.
pub fn builtin_tool_catalog() -> Vec<ToolDefinition> {
    [
        context_open_session_definition(),
        context_append_entry_definition(),
        context_read_entries_definition(),
        context_create_snapshot_definition(),
        context_compact_definition(),
        context_archive_session_definition(),
        artifact_create_definition(),
        artifact_write_revision_definition(),
        artifact_read_definition(),
        artifact_read_revision_definition(),
        artifact_list_definition(),
        artifact_tag_definition(),
        artifact_mark_retention_definition(),
        skill_list_definition(),
        skill_read_manifest_definition(),
        skill_read_asset_definition(),
        skill_install_definition(),
        skill_activate_definition(),
        skill_deactivate_definition(),
        skill_uninstall_definition(),
        memory_remember_definition(),
        memory_search_definition(),
        memory_list_by_class_definition(),
        memory_list_by_tag_definition(),
        memory_supersede_definition(),
        memory_expire_definition(),
        memory_tombstone_definition(),
        job_validate_definition(),
        job_install_definition(),
        job_uninstall_definition(),
        job_run_now_definition(),
        job_list_definition(),
        job_status_definition(),
        vault_request_lease_definition(),
        vault_request_direct_definition(),
    ]
    .into()
}

/// Return first-phase built-ins for one family.
pub fn builtin_tools_for_family(family: BuiltinToolFamily) -> Vec<ToolDefinition> {
    builtin_tools_matching(ToolCatalogQuery::new().for_family(family))
}

/// Query first-phase built-in definitions by catalog metadata.
pub fn builtin_tools_matching(query: ToolCatalogQuery) -> Vec<ToolDefinition> {
    if query.limit == Some(0) {
        return Vec::new();
    }

    let mut definitions = Vec::new();
    for definition in builtin_tool_catalog() {
        if !definition_matches_catalog_query(&definition, &query) {
            continue;
        }
        definitions.push(definition);
        if let Some(limit) = query.limit {
            if definitions.len() >= limit {
                break;
            }
        }
    }
    definitions
}

/// Export built-in catalog schemas, summary counts, and validation state.
pub fn builtin_tool_catalog_export(query: ToolCatalogQuery) -> ToolCatalogExport {
    let definitions = builtin_tools_matching(query);
    ToolCatalogExport::from_definitions(definitions.iter())
}

/// Export built-in schema documents for a model gateway adapter.
pub fn builtin_tool_schema_documents(query: ToolCatalogQuery) -> Vec<ToolSchemaDocument> {
    builtin_tool_catalog_export(query).schema_documents
}

/// Export schema-light built-in catalog summaries for read-side tools.
pub fn builtin_tool_definition_summaries(query: ToolCatalogQuery) -> Vec<ToolDefinitionSummary> {
    builtin_tools_matching(query)
        .iter()
        .map(ToolDefinitionSummary::from_definition)
        .collect()
}

/// Look up one first-phase built-in definition by id.
pub fn builtin_tool_definition(tool_id: &str) -> Option<ToolDefinition> {
    builtin_tool_catalog()
        .into_iter()
        .find(|definition| definition.tool_id == tool_id)
}

/// Property names that name an agent other than the caller.
///
/// Matched on the whole name and on `*_agent_id` / `agent_id_*` shapes, not by
/// substring: `agent` alone is too common a word to bar, and a check that
/// over-matches gets weakened by the first false positive rather than fixed.
/// Names that denote an agent other than the caller, normalized.
///
/// Not a guess at what an identity *could* be called: every entry below is a
/// name this repository actually uses for an agent identity.
///
/// - `host_id`, `host_name` -- the host name IS the agent id;
///   `chief-of-staff-daemon` sets `agent_id` from `registration().host_name()`
///   and `host-runtime` sets it from `profile.host_id`.
/// - `principal_id` -- `smart-home-tools` declares
///   `default_principal_id: AgentId` and builds it via `AgentId::trusted(...)`.
/// - `originator_id`, `receiver_id` -- the D18P/D18F wire fields for the
///   sending and receiving agents. Note they end in `_id`, not `_agent_id`.
const AGENT_IDENTITY_PROPERTY_NAMES: &[&str] = &[
    "agent",
    "agentid",
    "peeragent",
    "targetagent",
    "fromagent",
    "foragent",
    "onbehalfof",
    "delegate",
    "peer",
    "peerid",
    "recipient",
    "recipients",
    "receiver",
    "consumer",
    "requesterid",
    "principalid",
    "hostid",
    "hostname",
    // Bare `host` too, and for the same reason `host_id` and `hostname` are
    // here: on a `HostProfile` the host name IS the agent id in this system.
    // Reviewing the declared/undeclared split turned this up as the one name
    // the strict vocabulary was missing while the lenient one already listed
    // it defensively -- so a tool declaring `host: String` was unchecked in an
    // ORDINARY object position, not only an undescribed one.
    //
    // Safe to add: no tool in the repo declares a property named `host`, and
    // `value_key_names_a_peer` still excludes it via `SELF_OR_MACHINE`, so a
    // job spec naming a machine inside an opaque blob is unaffected.
    "host",
    "originatorid",
    "receiverid",
];

/// Normalize a property name before matching.
///
/// Lowercases and strips every character that is not an ASCII letter or
/// digit, so `agentId`, `AGENT_ID`, `agent-id` and `agent id` are all the same
/// name. Nothing in the catalog is non-snake_case today --
/// `validate_schema_key` permits it though, and `to_json_schema_value` exists
/// to project these into provider formats where camelCase is idiomatic, so the
/// convention is not enforced anywhere and should not be relied on.
/// Reject an agent identity appearing anywhere inside an unverified value.
///
/// Walks the actual JSON rather than a schema, because this runs where a
/// schema stopped describing things. Recurses through objects and arrays so a
/// peer buried at `spec.deliver_to.agent_id` is caught as surely as one at the
/// top.
fn reject_agent_identity_keys(
    value: &JsonValue,
    path: &str,
    errors: &mut Vec<ToolValidationIssue>,
) {
    match value {
        JsonValue::Object(fields) => {
            for (name, child) in fields {
                let child_path = format!("{path}.{name}");
                if key_is_confusable(name) {
                    errors.push(issue(
                        child_path.clone(),
                        "field name is not ASCII and cannot be checked in an undescribed position",
                    ));
                } else if value_key_names_a_peer(name) {
                    errors.push(issue(
                        child_path.clone(),
                        "field names an agent other than the caller",
                    ));
                }
                reject_agent_identity_keys(child, &child_path, errors);
            }
        }
        JsonValue::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                reject_agent_identity_keys(item, &format!("{path}[{index}]"), errors);
            }
        }
        _ => {}
    }
}

/// The strict twin of [`reject_agent_identity_keys`], for a position the tool
/// has declared identity-free ([`JsonSchema::AnyWithoutIdentity`]).
///
/// Same walk, but matches with `names_an_agent` instead of
/// `value_key_names_a_peer` -- so all twelve names that mean "the blob's own
/// annotation" in a foreign document (`agent`, `agents`, `principal`, `host`,
/// `host_id`, `hostname` and the five `*_by` forms) are refused here, where
/// the tool owns the bag's meaning and they can only be a peer reference.
///
/// The confusable check is kept: a non-ASCII key is unmatchable by either
/// vocabulary, and in a position claiming to be identity-free that is exactly
/// the claim it would defeat.
///
/// # What this does NOT establish
///
/// Key NAMES only. Neither this nor its lenient twin inspects values, so
/// `{"arguments": "agent:peer-7"}` passes both -- no key names anything. A
/// declaration buys the key half of the position, not the whole of it.
fn reject_declared_identity_keys(
    value: &JsonValue,
    path: &str,
    errors: &mut Vec<ToolValidationIssue>,
) {
    match value {
        JsonValue::Object(fields) => {
            for (name, child) in fields {
                let child_path = format!("{path}.{name}");
                if key_is_confusable(name) {
                    errors.push(issue(
                        child_path.clone(),
                        "field name is not ASCII and cannot be checked in a position \
                         declared identity-free",
                    ));
                } else if names_an_agent(name) {
                    errors.push(issue(
                        child_path.clone(),
                        "field names an agent other than the caller",
                    ));
                }
                reject_declared_identity_keys(child, &child_path, errors);
            }
        }
        JsonValue::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                reject_declared_identity_keys(item, &format!("{path}[{index}]"), errors);
            }
        }
        _ => {}
    }
}

fn normalize_property_name(property: &str) -> String {
    // Strips EVERY non-alphanumeric, not just `_` and `-`. Value-object keys
    // are arbitrary JSON strings -- `validate_schema_key` constrains schema
    // keys, not these -- so `"agent id"`, `"agent.id"` and a zero-width space
    // inside `"agent\u200b_id"` are all writable and all reached the handler.
    //
    // Non-ASCII alphanumerics are kept as-is rather than folded, so a Cyrillic
    // homoglyph does NOT become its Latin lookalike. That is deliberate: it
    // means `\u0430gent_id` fails to match a Latin name, which is why
    // `key_is_confusable` refuses non-ASCII keys in undescribed positions
    // outright instead of trying to normalize them.
    property
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A key in an undescribed position that cannot be compared safely.
///
/// Homoglyph folding is a losing game, so a non-ASCII key is refused rather
/// than normalized. In an undescribed position the caller supplied the key.
/// Since P1.16 the same predicate also refuses non-ASCII *declared* names, in
/// `validate_schema_key` and in the agent-surface walk, because a declared
/// name is matched against the same vocabulary.
fn key_is_confusable(key: &str) -> bool {
    !key.is_ascii()
}

/// Peer-naming stems, closed over the plural and id/name suffixes.
///
/// Built as stem-plus-suffix rather than a hand-kept list, because the
/// hand-kept version had `fromagent`, `foragent` and `targetagent` but not
/// `toagent` -- the gaps were systematic, not exotic.
const PEER_STEMS: &[&str] = &[
    "agent",
    "peer",
    "principal",
    "recipient",
    "consumer",
    "receiver",
    "originator",
    "sender",
    "delegate",
    "assignee",
    "impersonate",
    // The by-whom forms. `RuntimePairingSession.requested_by` is typed
    // `AgentId` and is serialized into tool output, so this is not a
    // hypothetical shape -- it was declared on two tools already on the
    // production model surface and both gates reported them clean.
    "requestedby",
    "requester",
    "startedby",
    "createdby",
    "initiatedby",
    "ownedby",
];

/// Prefixes that turn a stem into a reference to somebody else.
const PEER_PREFIXES: &[&str] = &[
    "to",
    "from",
    "for",
    "target",
    "peer",
    "other",
    "runas",
    "as",
    "actingas",
    "onbehalfof",
];

fn matches_peer_vocabulary(normalized: &str) -> bool {
    let suffixes = ["", "s", "id", "ids", "name", "names"];
    for stem in PEER_STEMS {
        for suffix in suffixes {
            let bare = format!("{stem}{suffix}");
            if normalized == bare {
                return true;
            }
            for prefix in PEER_PREFIXES {
                if normalized == format!("{prefix}{bare}") {
                    return true;
                }
            }
            if normalized.ends_with(&bare) && normalized.len() > bare.len() {
                // `consumer_agent_id`, `run_as_agent_id`, `delivery_peer_id`.
                return true;
            }
        }
    }
    false
}

/// Names that are NOT peers despite matching the vocabulary.
///
/// Each is a real collision found in this repo, not a hypothetical:
/// `user_agent` is an HTTP header; `useragentstring` likewise.
const NOT_A_PEER: &[&str] = &["useragent", "useragentstring"];

fn names_an_agent(property: &str) -> bool {
    let normalized = normalize_property_name(property);
    if NOT_A_PEER.contains(&normalized.as_str()) {
        return false;
    }
    AGENT_IDENTITY_PROPERTY_NAMES.contains(&normalized.as_str())
        || matches_peer_vocabulary(&normalized)
}

/// Whether a key in an *undescribed* position names a peer.
///
/// Narrower than [`names_an_agent`], and the difference is load-bearing. A
/// schema property called `agent` is a tool asking the caller to name one. A
/// key called `agent` inside an opaque blob is usually the blob's OWN
/// identity -- `agent` is a first-class frontmatter key in this repo's skill
/// manifest format, so rejecting it would make `skill.install` unable to
/// accept any real manifest.
///
/// Likewise `host_id` and `hostname`: they ARE the agent id on a
/// `HostProfile`, and they are also just machine names in a job spec. In a
/// described position the schema settles which; in an opaque one nothing does,
/// and refusing every job spec that names a machine buys nothing.
fn value_key_names_a_peer(key: &str) -> bool {
    // Names that mean a peer when a TOOL declares them, and usually mean
    // something else inside an opaque blob:
    //
    //   agent / agents      a skill manifest's own name
    //   host* / principal   a machine, or a job's own principal
    //   *_by forms          an annotation the blob author wrote about itself --
    //                       pairing metadata carrying
    //                       `initiated_by: "chief-of-staff-test"` is a label,
    //                       not a peer reference
    //
    // As a SCHEMA property each still counts: a tool declaring
    // `requested_by: String` backed by an `AgentId` really is handing over an
    // identity, and `names_an_agent` catches that.
    const SELF_OR_MACHINE: &[&str] = &[
        "agent",
        "agents",
        "hostid",
        "hostname",
        "host",
        "principal",
        "requestedby",
        "requester",
        "startedby",
        "createdby",
        "initiatedby",
        "ownedby",
    ];
    let normalized = normalize_property_name(key);
    if SELF_OR_MACHINE.contains(&normalized.as_str()) {
        return false;
    }
    names_an_agent(key)
}

/// Every position in a schema that names -- or could carry -- an agent identity.
///
/// Walks nested objects and arrays, because a peer identity buried in
/// `delivery.recipients[].agent_id` authorizes exactly as much as one at the
/// top level and is easier to miss in review.
///
/// Reports two different things, and the second matters as much as the first:
///
/// - a **named** identity property, and
/// - an **unverifiable** position -- `JsonSchema::Any`, or an object with
///   `allow_unknown_fields`, which declares nothing and validates nothing.
///
/// Without the second, S-I7's clause "the agent cannot supply one" is not
/// established at all. `job.install` takes `spec: Any`, so
/// `{"spec": {"run_as_agent_id": "peer-7"}}` validates clean while naming a
/// peer. A hole the checker cannot see through is reported as a hole rather
/// than silently passed.
fn agent_identity_properties(
    schema: &JsonSchema,
    path: &str,
    found: &mut Vec<String>,
    holes: &mut Vec<String>,
) {
    let here = if path.is_empty() { "$" } else { path };
    match schema {
        JsonSchema::Any => holes.push(here.to_string()),
        // Not reported, and the exact reason matters. This position is walked
        // at call time with the strict vocabulary, so an identity cannot be
        // supplied under a KEY that names one -- which an `Any` position
        // above cannot say.
        //
        // It is not a clean bill of health. Both walkers match key NAMES;
        // neither inspects values. `{"arguments": "agent:peer-7"}` passes here
        // exactly as it passes an `Any`, because no key names anything. What
        // the declaration buys is the key half, and the report says only that.
        //
        // Stated rather than left to the `_` arm below, because "the checker
        // considered this and cleared it" and "the checker never saw it" look
        // identical from a fallthrough.
        JsonSchema::AnyWithoutIdentity => {}
        JsonSchema::Object {
            properties,
            allow_unknown_fields,
            ..
        } => {
            if *allow_unknown_fields {
                holes.push(format!("{here} (unknown fields allowed)"));
            }
            for property in properties {
                let child = if path.is_empty() {
                    property.name.clone()
                } else {
                    format!("{path}.{}", property.name)
                };
                // A non-ASCII name is reported as naming an agent, whether or
                // not validation has already refused it (D18S S-I7, P1.16).
                // This walk is the agent-surface gate, and a gate must not
                // depend on a different check having run first.
                if names_an_agent(&property.name) || key_is_confusable(&property.name) {
                    found.push(child.clone());
                }
                agent_identity_properties(&property.schema, &child, found, holes);
            }
        }
        JsonSchema::Array { items } => {
            agent_identity_properties(items, &format!("{path}[]"), found, holes);
        }
        // An enum's values are constants the tool author wrote, and they are
        // projected into the schema document the model reads. An object
        // constant can therefore carry a key naming a peer straight into the
        // agent's view. So the keys inside enum values get the same name check
        // as declared properties.
        JsonSchema::Enum { values } => {
            for value in values {
                if enum_value_names_an_agent(value) {
                    found.push(format!("{here} (enum value)"));
                    break;
                }
            }
        }
        _ => {}
    }
}

/// Whether any object key inside an enum constant names an agent, or is not
/// ASCII.
fn enum_value_names_an_agent(value: &JsonValue) -> bool {
    match value {
        JsonValue::Object(fields) => fields.iter().any(|(key, value)| {
            names_an_agent(key) || key_is_confusable(key) || enum_value_names_an_agent(value)
        }),
        JsonValue::Array(items) => items.iter().any(enum_value_names_an_agent),
        _ => false,
    }
}

/// Tool ids whose input names an agent other than the caller.
///
/// D18S S-I7, the V1 rule: *the agent's view contains no agent identity — not
/// a peer's, not its own — and the agent cannot supply one.* An agent
/// addresses a `channel_id`, never an agent; routing is the supervisor's, and
/// lives in `D18P` records the agent never sees.
///
/// This exists because the rule is stated as a property of the agent's view,
/// which makes it mechanically checkable — and a rule nobody can check is a
/// rule that drifts. It reports rather than filters, so a *new* violation
/// fails a test instead of being silently excluded from the surface.
pub fn tools_naming_another_agent<'a, I>(definitions: I) -> Vec<(String, Vec<String>)>
where
    I: IntoIterator<Item = &'a ToolDefinition>,
{
    let mut violations = Vec::new();
    for definition in definitions {
        let (named, _) = identity_positions(definition);
        if !named.is_empty() {
            violations.push((definition.tool_id.clone(), named));
        }
    }
    violations.sort();
    violations
}

/// Positions a checker cannot see through: `Any`, or objects allowing unknown
/// fields.
///
/// Reported SEPARATELY from named identities, and the separation is the point.
/// A hole is not a violation -- `job.install`'s `spec: Any` may well carry no
/// peer identity -- but it is not a clean bill of health either:
/// `{"spec": {"run_as_agent_id": "peer-7"}}` validates against it. Conflating
/// the two would either strip most of the catalog or, worse, let "no named
/// violations" read as "S-I7 holds", which it does not where the schema
/// declares nothing.
///
/// S-I7's clause *the agent cannot supply one* is established only for tools
/// absent from this list.
pub fn tools_with_unverifiable_schema<'a, I>(definitions: I) -> Vec<(String, Vec<String>)>
where
    I: IntoIterator<Item = &'a ToolDefinition>,
{
    let mut unverifiable = Vec::new();
    for definition in definitions {
        let (_, holes) = identity_positions(definition);
        if !holes.is_empty() {
            unverifiable.push((definition.tool_id.clone(), holes));
        }
    }
    unverifiable.sort();
    unverifiable
}

/// Walk a definition's input and output, returning (named identities, holes).
///
/// Output is walked too: S-I7 has two clauses -- the agent's VIEW contains no
/// agent identity, and the agent cannot SUPPLY one -- and checking only the
/// input establishes the second while leaving the first unchecked. A tool
/// returning `{agent_id, status}` puts a peer in the agent's view just as
/// surely as one accepting it.
fn identity_positions(definition: &ToolDefinition) -> (Vec<String>, Vec<String>) {
    let mut named = Vec::new();
    let mut holes = Vec::new();
    agent_identity_properties(&definition.input_schema, "", &mut named, &mut holes);
    if let Some(output) = &definition.output_schema {
        let mut out_named = Vec::new();
        let mut out_holes = Vec::new();
        agent_identity_properties(output, "", &mut out_named, &mut out_holes);
        named.extend(out_named.into_iter().map(|path| format!("output:{path}")));
        holes.extend(out_holes.into_iter().map(|path| format!("output:{path}")));
    }
    named.sort();
    holes.sort();
    (named, holes)
}

/// The built-in catalog restricted to what a V1 agent may be offered.
///
/// Excludes every tool whose input names another agent, per S-I7. Today that
/// is `vault.request_direct`, which requires a `consumer_agent_id`: it asks
/// the host to hand a secret to a peer the caller names, which a V1 agent
/// cannot know exists. `vault.request_lease` remains available and returns a
/// bearer capability for the caller itself, so the useful half of vault access
/// is unaffected.
///
/// The exclusion is not a fix for `vault.request_direct` -- the tool is still
/// correct on the supervisor-side path, where the consumer comes from wiring
/// rather than from an agent.
pub fn v1_agent_tool_catalog() -> Vec<ToolDefinition> {
    let catalog = builtin_tool_catalog();
    let excluded = tools_naming_another_agent(&catalog)
        .into_iter()
        .map(|(tool_id, _)| tool_id)
        .collect::<BTreeSet<_>>();
    catalog
        .into_iter()
        .filter(|definition| !excluded.contains(&definition.tool_id))
        .collect()
}

/// Validate catalog-wide invariants such as duplicate tool ids.
pub fn validate_tool_catalog<'a, I>(definitions: I) -> ToolValidationReport
where
    I: IntoIterator<Item = &'a ToolDefinition>,
{
    let mut report = ToolValidationReport::empty();
    let mut first_index_by_tool_id = BTreeMap::new();
    for (index, definition) in definitions.into_iter().enumerate() {
        let definition_report = definition.validate();
        report
            .errors
            .extend(definition_report.errors.into_iter().map(|error| {
                issue(
                    format!("tools[{index}].{}", error.path),
                    format!("{}: {}", definition.tool_id, error.message),
                )
            }));
        if let Some(first_index) = first_index_by_tool_id.insert(definition.tool_id.as_str(), index)
        {
            report.errors.push(issue(
                format!("tools[{index}].tool_id"),
                format!(
                    "duplicate tool id '{}' also appears at tools[{first_index}]",
                    definition.tool_id
                ),
            ));
        }
    }
    report.ok = report.errors.is_empty();
    report
}

fn definition_matches_catalog_query(definition: &ToolDefinition, query: &ToolCatalogQuery) -> bool {
    if let Some(family) = query.family {
        let family_prefix = format!("{}.", family.as_str());
        if !definition.tool_id.starts_with(&family_prefix) {
            return false;
        }
    }
    if let Some(side_effects) = query.side_effects {
        if definition.side_effects != side_effects {
            return false;
        }
    }
    if let Some(max_tier) = query.max_tier {
        if definition.required_tier > max_tier {
            return false;
        }
    }
    if let Some(stability) = query.stability {
        if definition.stability != stability {
            return false;
        }
    }
    query.required_capabilities.iter().all(|capability| {
        definition
            .required_capabilities
            .iter()
            .any(|candidate| candidate == capability)
    }) && query
        .tags
        .iter()
        .all(|tag| definition.tags.iter().any(|candidate| candidate == tag))
}

fn increment_count(counts: &mut BTreeMap<String, usize>, label: impl Into<String>) {
    *counts.entry(label.into()).or_insert(0) += 1;
}

fn tool_family_label(tool_id: &str) -> &str {
    tool_id
        .split_once('.')
        .map_or("unknown", |(family, _)| family)
}

fn context_open_session_definition() -> ToolDefinition {
    builtin_definition(
        "context.open_session",
        "Open context session",
        "Open a durable Chief of Staff context session by id.",
        object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("create_if_missing", JsonSchema::Boolean),
            ],
            vec!["session_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("status", JsonSchema::String),
            ],
            vec!["session_id", "status"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["context:read"],
        None,
        vec!["context", "store"],
    )
}

fn context_append_entry_definition() -> ToolDefinition {
    builtin_definition(
        "context.append_entry",
        "Append context entry",
        "Append one ordered transcript entry to a context session.",
        object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("role", JsonSchema::String),
                SchemaProperty::new("content", JsonSchema::String),
                SchemaProperty::new("metadata", JsonSchema::Any),
            ],
            vec!["session_id", "role", "content"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("entry_id", JsonSchema::String),
            ],
            vec!["session_id", "entry_id"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["context:write"],
        Some("context"),
        vec!["context", "store"],
    )
}

fn context_read_entries_definition() -> ToolDefinition {
    builtin_definition(
        "context.read_entries",
        "Read context entries",
        "Read ordered transcript entries from a durable context session.",
        object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("after_entry_id", JsonSchema::String),
                SchemaProperty::new("limit", JsonSchema::Integer),
            ],
            vec!["session_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new(
                    "entries",
                    JsonSchema::Array {
                        items: Box::new(JsonSchema::Any),
                    },
                ),
                SchemaProperty::new("next_after_entry_id", JsonSchema::String),
            ],
            vec!["session_id", "entries"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["context:read"],
        None,
        vec!["context", "store"],
    )
}

fn context_create_snapshot_definition() -> ToolDefinition {
    builtin_definition(
        "context.create_snapshot",
        "Create context snapshot",
        "Create a compact durable snapshot for a context session.",
        object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("basis_entry_id", JsonSchema::String),
                SchemaProperty::new("included_entry_ids", string_array_schema()),
                SchemaProperty::new("summary_refs", string_array_schema()),
                SchemaProperty::new("memory_refs", string_array_schema()),
                SchemaProperty::new("artifact_refs", string_array_schema()),
                SchemaProperty::new("token_estimate", JsonSchema::Integer),
            ],
            vec!["session_id", "basis_entry_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("snapshot_id", JsonSchema::String),
            ],
            vec!["session_id", "snapshot_id"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["context:write"],
        Some("context"),
        vec!["context", "store"],
    )
}

fn context_compact_definition() -> ToolDefinition {
    builtin_definition(
        "context.compact",
        "Compact context",
        "Compact older context entries into a durable summary reference.",
        object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("before_entry_id", JsonSchema::String),
                SchemaProperty::new("summary_ref", JsonSchema::String),
            ],
            vec!["session_id", "before_entry_id", "summary_ref"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("compacted_before_entry_id", JsonSchema::String),
                SchemaProperty::new("summary_ref", JsonSchema::String),
            ],
            vec!["session_id", "compacted_before_entry_id", "summary_ref"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["context:write"],
        Some("context"),
        vec!["context", "store"],
    )
}

fn context_archive_session_definition() -> ToolDefinition {
    builtin_definition(
        "context.archive_session",
        "Archive context session",
        "Archive a durable context session without deleting its entries.",
        object_schema(
            vec![SchemaProperty::new("session_id", JsonSchema::String)],
            vec!["session_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new("status", JsonSchema::String),
            ],
            vec!["session_id", "status"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Always,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["context:write"],
        Some("context"),
        vec!["context", "store"],
    )
}

fn artifact_create_definition() -> ToolDefinition {
    builtin_definition(
        "artifact.create",
        "Create artifact",
        "Create a durable artifact manifest and first revision.",
        object_schema(
            vec![
                SchemaProperty::new("collection", JsonSchema::String),
                SchemaProperty::new("name", JsonSchema::String),
                SchemaProperty::new("content_type", JsonSchema::String),
                SchemaProperty::new("body_base64", JsonSchema::String),
                SchemaProperty::new("labels", string_array_schema()),
            ],
            vec!["collection", "name", "content_type", "body_base64"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("revision_id", JsonSchema::String),
            ],
            vec!["artifact_id", "revision_id"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["artifacts:create"],
        None,
        vec!["artifact", "store"],
    )
}

fn artifact_write_revision_definition() -> ToolDefinition {
    builtin_definition(
        "artifact.write_revision",
        "Write artifact revision",
        "Append a new opaque revision to a durable artifact.",
        object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("parent_revision_id", JsonSchema::String),
                SchemaProperty::new("content_type", JsonSchema::String),
                SchemaProperty::new("body_base64", JsonSchema::String),
                SchemaProperty::new("metadata", JsonSchema::Any),
            ],
            vec!["artifact_id", "content_type", "body_base64"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("revision_id", JsonSchema::String),
            ],
            vec!["artifact_id", "revision_id"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["artifacts:write"],
        Some("artifact"),
        vec!["artifact", "store"],
    )
}

fn artifact_read_definition() -> ToolDefinition {
    builtin_definition(
        "artifact.read",
        "Read artifact",
        "Read a durable artifact manifest and latest revision reference.",
        object_schema(
            vec![SchemaProperty::new("artifact_id", JsonSchema::String)],
            vec!["artifact_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("latest_revision_id", JsonSchema::String),
                SchemaProperty::new("content_type", JsonSchema::String),
                SchemaProperty::new("body_base64", JsonSchema::String),
            ],
            vec!["artifact_id"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["artifacts:read"],
        None,
        vec!["artifact", "store"],
    )
}

fn artifact_read_revision_definition() -> ToolDefinition {
    builtin_definition(
        "artifact.read_revision",
        "Read artifact revision",
        "Read one opaque artifact revision by id.",
        object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("revision_id", JsonSchema::String),
            ],
            vec!["artifact_id", "revision_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("revision_id", JsonSchema::String),
                SchemaProperty::new("parent_revision_id", JsonSchema::String),
                SchemaProperty::new("content_type", JsonSchema::String),
                SchemaProperty::new("body_base64", JsonSchema::String),
            ],
            vec!["artifact_id", "revision_id", "content_type", "body_base64"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["artifacts:read"],
        None,
        vec!["artifact", "store"],
    )
}

fn artifact_list_definition() -> ToolDefinition {
    builtin_definition(
        "artifact.list",
        "List artifacts",
        "List durable artifacts by collection and labels.",
        object_schema(
            vec![
                SchemaProperty::new("collection", JsonSchema::String),
                SchemaProperty::new("labels", string_array_schema()),
                SchemaProperty::new("limit", JsonSchema::Integer),
            ],
            Vec::new(),
            false,
        ),
        Some(object_schema(
            vec![SchemaProperty::new(
                "artifacts",
                JsonSchema::Array {
                    items: Box::new(JsonSchema::Any),
                },
            )],
            vec!["artifacts"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["artifacts:list"],
        None,
        vec!["artifact", "store"],
    )
}

fn artifact_tag_definition() -> ToolDefinition {
    builtin_definition(
        "artifact.tag",
        "Tag artifact",
        "Attach labels to a durable artifact manifest.",
        object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("labels", string_array_schema()),
            ],
            vec!["artifact_id", "labels"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("labels", string_array_schema()),
            ],
            vec!["artifact_id", "labels"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Always,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["artifacts:tag"],
        Some("artifact"),
        vec!["artifact", "store"],
    )
}

fn artifact_mark_retention_definition() -> ToolDefinition {
    builtin_definition(
        "artifact.mark_retention",
        "Mark artifact retention",
        "Mark a durable artifact as retained, temporary, or exported.",
        object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new(
                    "retention",
                    string_enum(&["retained", "temporary", "exported"]),
                ),
            ],
            vec!["artifact_id", "retention"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("artifact_id", JsonSchema::String),
                SchemaProperty::new("retention", JsonSchema::String),
            ],
            vec!["artifact_id", "retention"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Always,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["artifacts:retention"],
        Some("artifact"),
        vec!["artifact", "store"],
    )
}

fn skill_list_definition() -> ToolDefinition {
    builtin_definition(
        "skill.list",
        "List skills",
        "List installed Chief of Staff skills.",
        object_schema(
            vec![SchemaProperty::new("active_only", JsonSchema::Boolean)],
            Vec::new(),
            false,
        ),
        Some(object_schema(
            vec![SchemaProperty::new(
                "skills",
                JsonSchema::Array {
                    items: Box::new(object_schema(
                        vec![
                            SchemaProperty::new("skill_id", JsonSchema::String),
                            SchemaProperty::new("version", JsonSchema::String),
                            SchemaProperty::new("name", JsonSchema::String),
                            SchemaProperty::new("active", JsonSchema::Boolean),
                        ],
                        vec!["skill_id", "version", "name", "active"],
                        false,
                    )),
                },
            )],
            vec!["skills"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["skills:read"],
        None,
        vec!["skill", "store"],
    )
}

fn skill_read_manifest_definition() -> ToolDefinition {
    builtin_definition(
        "skill.read_manifest",
        "Read skill manifest",
        "Read one installed Chief of Staff skill manifest.",
        object_schema(
            vec![
                SchemaProperty::new("skill_id", JsonSchema::String),
                SchemaProperty::new("version", JsonSchema::String),
            ],
            vec!["skill_id", "version"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("skill_id", JsonSchema::String),
                SchemaProperty::new("version", JsonSchema::String),
                SchemaProperty::new("manifest", JsonSchema::Any),
            ],
            vec!["skill_id", "version", "manifest"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["skills:read"],
        None,
        vec!["skill", "store"],
    )
}

fn skill_read_asset_definition() -> ToolDefinition {
    builtin_definition(
        "skill.read_asset",
        "Read skill asset",
        "Read one opaque skill asset by logical path.",
        object_schema(
            vec![
                SchemaProperty::new("skill_id", JsonSchema::String),
                SchemaProperty::new("version", JsonSchema::String),
                SchemaProperty::new("asset_path", JsonSchema::String),
            ],
            vec!["skill_id", "version", "asset_path"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("skill_id", JsonSchema::String),
                SchemaProperty::new("version", JsonSchema::String),
                SchemaProperty::new("asset_path", JsonSchema::String),
                SchemaProperty::new("content_type", JsonSchema::String),
                SchemaProperty::new("checksum_hex", JsonSchema::String),
                SchemaProperty::new("body_base64", JsonSchema::String),
            ],
            vec![
                "skill_id",
                "version",
                "asset_path",
                "content_type",
                "checksum_hex",
                "body_base64",
            ],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["skills:read"],
        None,
        vec!["skill", "store"],
    )
}

fn skill_install_definition() -> ToolDefinition {
    builtin_definition(
        "skill.install",
        "Install skill",
        "Install a Chief of Staff skill manifest and bundled assets.",
        object_schema(
            vec![
                SchemaProperty::new("manifest", JsonSchema::Any),
                SchemaProperty::new(
                    "assets",
                    JsonSchema::Array {
                        items: Box::new(JsonSchema::Any),
                    },
                ),
                SchemaProperty::new("idempotency_key", JsonSchema::String),
            ],
            vec!["manifest", "assets"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("skill_id", JsonSchema::String),
                SchemaProperty::new("version", JsonSchema::String),
                SchemaProperty::new("installed", JsonSchema::Boolean),
            ],
            vec!["skill_id", "version", "installed"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["skills:install"],
        Some("skill"),
        vec!["skill", "store"],
    )
}

fn skill_activate_definition() -> ToolDefinition {
    builtin_definition(
        "skill.activate",
        "Activate skill",
        "Make one installed Chief of Staff skill version active.",
        skill_version_input_schema(),
        Some(skill_activation_output_schema()),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["skills:activate"],
        Some("skill"),
        vec!["skill", "store"],
    )
}

fn skill_deactivate_definition() -> ToolDefinition {
    builtin_definition(
        "skill.deactivate",
        "Deactivate skill",
        "Deactivate one installed Chief of Staff skill version.",
        skill_version_input_schema(),
        Some(skill_activation_output_schema()),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["skills:deactivate"],
        Some("skill"),
        vec!["skill", "store"],
    )
}

fn skill_uninstall_definition() -> ToolDefinition {
    builtin_definition(
        "skill.uninstall",
        "Uninstall skill",
        "Remove one installed Chief of Staff skill version and its assets.",
        skill_version_input_schema(),
        Some(object_schema(
            vec![
                SchemaProperty::new("skill_id", JsonSchema::String),
                SchemaProperty::new("version", JsonSchema::String),
                SchemaProperty::new("uninstalled", JsonSchema::Boolean),
            ],
            vec!["skill_id", "version", "uninstalled"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["skills:uninstall"],
        Some("skill"),
        vec!["skill", "store"],
    )
}

fn memory_remember_definition() -> ToolDefinition {
    builtin_definition(
        "memory.remember",
        "Remember",
        "Write one durable memory record.",
        object_schema(
            vec![
                SchemaProperty::new("class", JsonSchema::String),
                SchemaProperty::new("subject", JsonSchema::String),
                SchemaProperty::new("body", JsonSchema::String),
                SchemaProperty::new("tags", string_array_schema()),
                SchemaProperty::new("confidence", JsonSchema::Number),
            ],
            vec!["class", "body"],
            false,
        ),
        Some(object_schema(
            vec![SchemaProperty::new("memory_id", JsonSchema::String)],
            vec!["memory_id"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["memory:write"],
        Some("memory"),
        vec!["memory", "store"],
    )
}

fn memory_search_definition() -> ToolDefinition {
    builtin_definition(
        "memory.search",
        "Search memory",
        "Search durable memory records.",
        object_schema(
            vec![
                SchemaProperty::new("query", JsonSchema::String),
                SchemaProperty::new("classes", string_array_schema()),
                SchemaProperty::new("tags", string_array_schema()),
                SchemaProperty::new("limit", JsonSchema::Integer),
            ],
            vec!["query"],
            false,
        ),
        Some(object_schema(
            vec![SchemaProperty::new(
                "matches",
                JsonSchema::Array {
                    items: Box::new(object_schema(
                        vec![
                            SchemaProperty::new("memory_id", JsonSchema::String),
                            SchemaProperty::new("score", JsonSchema::Number),
                        ],
                        vec!["memory_id"],
                        false,
                    )),
                },
            )],
            vec!["matches"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["memory:read"],
        None,
        vec!["memory", "store"],
    )
}

fn memory_list_by_class_definition() -> ToolDefinition {
    builtin_definition(
        "memory.list_by_class",
        "List memories by class",
        "List durable memory records by memory class.",
        object_schema(
            vec![
                SchemaProperty::new("class", memory_class_schema()),
                SchemaProperty::new("limit", JsonSchema::Integer),
            ],
            vec!["class"],
            false,
        ),
        Some(memory_matches_output_schema()),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["memory:read"],
        None,
        vec!["memory", "store"],
    )
}

fn memory_list_by_tag_definition() -> ToolDefinition {
    builtin_definition(
        "memory.list_by_tag",
        "List memories by tag",
        "List durable memory records by tag.",
        object_schema(
            vec![
                SchemaProperty::new("tag", JsonSchema::String),
                SchemaProperty::new("limit", JsonSchema::Integer),
            ],
            vec!["tag"],
            false,
        ),
        Some(memory_matches_output_schema()),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["memory:read"],
        None,
        vec!["memory", "store"],
    )
}

fn memory_supersede_definition() -> ToolDefinition {
    builtin_definition(
        "memory.supersede",
        "Supersede memory",
        "Record that one durable memory supersedes earlier memory records.",
        object_schema(
            vec![
                SchemaProperty::new("memory_id", JsonSchema::String),
                SchemaProperty::new("supersedes", string_array_schema()),
                SchemaProperty::new("reason", JsonSchema::String),
            ],
            vec!["memory_id", "supersedes"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("memory_id", JsonSchema::String),
                SchemaProperty::new("supersedes", string_array_schema()),
            ],
            vec!["memory_id", "supersedes"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Always,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["memory:write"],
        Some("memory"),
        vec!["memory", "store"],
    )
}

fn memory_expire_definition() -> ToolDefinition {
    builtin_definition(
        "memory.expire",
        "Expire memory",
        "Mark a durable memory record as expired.",
        object_schema(
            vec![
                SchemaProperty::new("memory_id", JsonSchema::String),
                SchemaProperty::new("expires_at_ms", JsonSchema::Integer),
                SchemaProperty::new("reason", JsonSchema::String),
            ],
            vec!["memory_id", "expires_at_ms"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("memory_id", JsonSchema::String),
                SchemaProperty::new("expired", JsonSchema::Boolean),
            ],
            vec!["memory_id", "expired"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Always,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier0,
        vec!["memory:expire"],
        Some("memory"),
        vec!["memory", "store"],
    )
}

fn memory_tombstone_definition() -> ToolDefinition {
    builtin_definition(
        "memory.tombstone",
        "Tombstone memory",
        "Forget a durable memory record by replacing it with a tombstone.",
        object_schema(
            vec![
                SchemaProperty::new("memory_id", JsonSchema::String),
                SchemaProperty::new("reason", JsonSchema::String),
            ],
            vec!["memory_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("memory_id", JsonSchema::String),
                SchemaProperty::new("tombstoned", JsonSchema::Boolean),
            ],
            vec!["memory_id", "tombstoned"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Always,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["memory:forget"],
        Some("memory"),
        vec!["memory", "store"],
    )
}

fn job_validate_definition() -> ToolDefinition {
    builtin_definition(
        "job.validate",
        "Validate job",
        "Validate a Chief of Staff portable job specification.",
        object_schema(
            vec![SchemaProperty::new("spec", JsonSchema::Any)],
            vec!["spec"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("valid", JsonSchema::Boolean),
                SchemaProperty::new("portable", JsonSchema::Boolean),
                SchemaProperty::new(
                    "issues",
                    JsonSchema::Array {
                        items: Box::new(JsonSchema::Any),
                    },
                ),
            ],
            vec!["valid", "portable", "issues"],
            false,
        )),
        ToolSideEffects::None,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["jobs:validate"],
        None,
        vec!["job", "scheduler"],
    )
}

fn job_install_definition() -> ToolDefinition {
    builtin_definition(
        "job.install",
        "Install job",
        "Validate and install a portable Chief of Staff job.",
        object_schema(
            vec![
                SchemaProperty::new("spec", JsonSchema::Any),
                SchemaProperty::new("idempotency_key", JsonSchema::String),
            ],
            vec!["spec"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("job_id", JsonSchema::String),
                SchemaProperty::new("installed", JsonSchema::Boolean),
            ],
            vec!["job_id", "installed"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["jobs:install"],
        Some("job"),
        vec!["job", "scheduler"],
    )
}

fn job_uninstall_definition() -> ToolDefinition {
    builtin_definition(
        "job.uninstall",
        "Uninstall job",
        "Uninstall a portable Chief of Staff job.",
        object_schema(
            vec![SchemaProperty::new("job_id", JsonSchema::String)],
            vec!["job_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("job_id", JsonSchema::String),
                SchemaProperty::new("uninstalled", JsonSchema::Boolean),
            ],
            vec!["job_id", "uninstalled"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Always,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["jobs:uninstall"],
        Some("job"),
        vec!["job", "scheduler"],
    )
}

fn job_run_now_definition() -> ToolDefinition {
    builtin_definition(
        "job.run_now",
        "Run job now",
        "Request an immediate run for an installed Chief of Staff job.",
        object_schema(
            vec![
                SchemaProperty::new("job_id", JsonSchema::String),
                SchemaProperty::new("idempotency_key", JsonSchema::String),
            ],
            vec!["job_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("job_id", JsonSchema::String),
                SchemaProperty::new("run_id", JsonSchema::String),
                SchemaProperty::new("queued", JsonSchema::Boolean),
            ],
            vec!["job_id", "run_id", "queued"],
            false,
        )),
        ToolSideEffects::Write,
        ToolIdempotency::Conditional,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier1,
        vec!["jobs:run"],
        Some("job"),
        vec!["job", "scheduler"],
    )
}

fn job_list_definition() -> ToolDefinition {
    builtin_definition(
        "job.list",
        "List jobs",
        "List installed Chief of Staff jobs.",
        object_schema(
            vec![
                SchemaProperty::new("status", JsonSchema::String),
                SchemaProperty::new("limit", JsonSchema::Integer),
            ],
            Vec::new(),
            false,
        ),
        Some(object_schema(
            vec![SchemaProperty::new(
                "jobs",
                JsonSchema::Array {
                    items: Box::new(JsonSchema::Any),
                },
            )],
            vec!["jobs"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["jobs:read"],
        None,
        vec!["job", "scheduler"],
    )
}

fn job_status_definition() -> ToolDefinition {
    builtin_definition(
        "job.status",
        "Read job status",
        "Read status and recent run metadata for an installed Chief of Staff job.",
        object_schema(
            vec![SchemaProperty::new("job_id", JsonSchema::String)],
            vec!["job_id"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("job_id", JsonSchema::String),
                SchemaProperty::new("status", JsonSchema::String),
                SchemaProperty::new("latest_run_id", JsonSchema::String),
            ],
            vec!["job_id", "status"],
            false,
        )),
        ToolSideEffects::Read,
        ToolIdempotency::Always,
        ToolConcurrency::Safe,
        ToolStreaming::None,
        PrivilegeTier::Tier0,
        vec!["jobs:read"],
        None,
        vec!["job", "scheduler"],
    )
}

fn vault_request_lease_definition() -> ToolDefinition {
    builtin_definition(
        "vault.request_lease",
        "Request vault lease",
        "Issue a short-lived opaque VaultRef for use by a trusted host tool.",
        object_schema(
            vec![
                SchemaProperty::new("secret_name", JsonSchema::String),
                SchemaProperty::new("ttl_ms", JsonSchema::Integer),
            ],
            vec!["secret_name", "ttl_ms"],
            false,
        ),
        Some(object_schema(
            vec![
                SchemaProperty::new("vault_ref", JsonSchema::String),
                SchemaProperty::new("expires_at_ms", JsonSchema::Integer),
            ],
            vec!["vault_ref", "expires_at_ms"],
            false,
        )),
        ToolSideEffects::External,
        ToolIdempotency::Never,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier2,
        vec!["vault:lease"],
        Some("vault"),
        vec!["vault", "lease", "secret"],
    )
}

fn vault_request_direct_definition() -> ToolDefinition {
    builtin_definition(
        "vault.request_direct",
        "Request direct vault delivery",
        "Ask the trusted host to deliver a named secret to an approved consumer without returning secret bytes to the caller.",
        object_schema(
            vec![
                SchemaProperty::new("secret_name", JsonSchema::String),
                SchemaProperty::new("consumer_agent_id", JsonSchema::String),
            ],
            vec!["secret_name", "consumer_agent_id"],
            false,
        ),
        Some(JsonSchema::Null),
        ToolSideEffects::External,
        ToolIdempotency::Never,
        ToolConcurrency::Serialized,
        ToolStreaming::Events,
        PrivilegeTier::Tier2,
        vec!["vault:direct"],
        Some("vault"),
        vec!["vault", "direct", "delivery", "secret"],
    )
}

#[allow(clippy::too_many_arguments)]
fn builtin_definition(
    tool_id: &str,
    display_name: &str,
    description: &str,
    input_schema: JsonSchema,
    output_schema: Option<JsonSchema>,
    side_effects: ToolSideEffects,
    idempotency: ToolIdempotency,
    concurrency: ToolConcurrency,
    streaming: ToolStreaming,
    required_tier: PrivilegeTier,
    required_capabilities: Vec<&str>,
    preferred_lock_scope: Option<&str>,
    tags: Vec<&str>,
) -> ToolDefinition {
    ToolDefinition {
        tool_id: tool_id.to_string(),
        display_name: display_name.to_string(),
        description: description.to_string(),
        input_schema,
        output_schema,
        side_effects,
        idempotency,
        concurrency,
        streaming,
        required_tier,
        required_capabilities: required_capabilities
            .into_iter()
            .map(str::to_string)
            .collect(),
        preferred_lock_scope: preferred_lock_scope.map(str::to_string),
        timeout_seconds: Some(30),
        tags: tags.into_iter().map(str::to_string).collect(),
        stability: ToolStability::Experimental,
    }
}

fn object_schema(
    properties: Vec<SchemaProperty>,
    required: Vec<&str>,
    allow_unknown_fields: bool,
) -> JsonSchema {
    JsonSchema::Object {
        properties,
        required: required.into_iter().map(str::to_string).collect(),
        allow_unknown_fields,
    }
}

fn string_array_schema() -> JsonSchema {
    JsonSchema::Array {
        items: Box::new(JsonSchema::String),
    }
}

fn string_enum(values: &[&str]) -> JsonSchema {
    JsonSchema::Enum {
        values: values
            .iter()
            .map(|value| JsonValue::String((*value).to_string()))
            .collect(),
    }
}

fn memory_class_schema() -> JsonSchema {
    string_enum(&["profile", "fact", "episodic", "procedure", "warning"])
}

fn memory_matches_output_schema() -> JsonSchema {
    object_schema(
        vec![SchemaProperty::new(
            "matches",
            JsonSchema::Array {
                items: Box::new(JsonSchema::Any),
            },
        )],
        vec!["matches"],
        false,
    )
}

fn skill_version_input_schema() -> JsonSchema {
    object_schema(
        vec![
            SchemaProperty::new("skill_id", JsonSchema::String),
            SchemaProperty::new("version", JsonSchema::String),
        ],
        vec!["skill_id", "version"],
        false,
    )
}

fn skill_activation_output_schema() -> JsonSchema {
    object_schema(
        vec![
            SchemaProperty::new("skill_id", JsonSchema::String),
            SchemaProperty::new("version", JsonSchema::String),
            SchemaProperty::new("active", JsonSchema::Boolean),
        ],
        vec!["skill_id", "version", "active"],
        false,
    )
}

// ============================================================================
// Invocation, events, and results
// ============================================================================

/// Origin category for a tool request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestedBy {
    User,
    Session,
    Job,
    Agent,
    System,
}

impl RequestedBy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Session => "session",
            Self::Job => "job",
            Self::Agent => "agent",
            Self::System => "system",
        }
    }
}

impl Display for RequestedBy {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One requested tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolInvocationRequest {
    pub call_id: String,
    pub tool_id: ToolId,
    pub arguments: JsonValue,
    pub requested_by: RequestedBy,
    pub session_id: Option<String>,
    pub job_id: Option<String>,
    pub agent_id: Option<String>,
    pub user_id: Option<String>,
    pub requested_at: TimestampMs,
    pub deadline_at: Option<TimestampMs>,
    pub idempotency_key: Option<String>,
}

impl ToolInvocationRequest {
    /// Validate request metadata without resolving the tool definition.
    pub fn validate_metadata(&self) -> ToolValidationReport {
        let mut report = ToolValidationReport::ok(self.arguments.clone());
        validate_non_empty("call_id", &self.call_id, &mut report.errors);
        push_id_issue(
            &mut report.errors,
            "tool_id",
            &validate_tool_id(&self.tool_id),
        );
        validate_optional_id("session_id", &self.session_id, &mut report.errors);
        validate_optional_id("job_id", &self.job_id, &mut report.errors);
        validate_optional_id("agent_id", &self.agent_id, &mut report.errors);
        validate_optional_id("user_id", &self.user_id, &mut report.errors);
        validate_optional_id("idempotency_key", &self.idempotency_key, &mut report.errors);
        if self
            .deadline_at
            .is_some_and(|deadline| deadline < self.requested_at)
        {
            report.errors.push(issue(
                "deadline_at",
                "deadline cannot be before requested_at",
            ));
        }
        report.ok = report.errors.is_empty();
        report
    }
}

/// Streaming event kind for one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolEventKind {
    Started,
    Progress,
    Output,
    Artifact,
    Memory,
    Warning,
    Completed,
    Failed,
    Cancelled,
}

impl ToolEventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Progress => "progress",
            Self::Output => "output",
            Self::Artifact => "artifact",
            Self::Memory => "memory",
            Self::Warning => "warning",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

impl Display for ToolEventKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One event in the execution stream for a call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolEvent {
    pub call_id: String,
    pub sequence: u64,
    pub at: TimestampMs,
    pub kind: ToolEventKind,
    pub payload: JsonValue,
}

impl ToolEvent {
    /// Return whether a terminal event is consistent with the final result.
    pub fn terminal_matches_result(&self, result: &ToolResult) -> bool {
        if self.call_id != result.call_id || !self.kind.is_terminal() {
            return false;
        }
        match self.kind {
            ToolEventKind::Completed => result.ok,
            ToolEventKind::Failed => !result.ok,
            ToolEventKind::Cancelled => {
                !result.ok
                    && result
                        .error
                        .as_ref()
                        .is_some_and(|error| error.kind == ToolErrorKind::ToolCancelled)
            }
            _ => false,
        }
    }
}

/// D18D error taxonomy for failed calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolErrorKind {
    ToolNotFound,
    ToolValidationError,
    ToolPermissionDenied,
    ToolTierDenied,
    ToolApprovalRequired,
    ToolApprovalDenied,
    ToolConflict,
    ToolTimeout,
    ToolCancelled,
    ToolExecutionError,
}

impl ToolErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ToolNotFound => "ToolNotFound",
            Self::ToolValidationError => "ToolValidationError",
            Self::ToolPermissionDenied => "ToolPermissionDenied",
            Self::ToolTierDenied => "ToolTierDenied",
            Self::ToolApprovalRequired => "ToolApprovalRequired",
            Self::ToolApprovalDenied => "ToolApprovalDenied",
            Self::ToolConflict => "ToolConflict",
            Self::ToolTimeout => "ToolTimeout",
            Self::ToolCancelled => "ToolCancelled",
            Self::ToolExecutionError => "ToolExecutionError",
        }
    }
}

impl Display for ToolErrorKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Structured error returned by a failed tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallError {
    pub kind: ToolErrorKind,
    pub message: String,
    pub details: JsonValue,
}

impl ToolCallError {
    pub fn new(kind: ToolErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            details: JsonValue::Null,
        }
    }
}

/// Timing and byte metrics for one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToolMetrics {
    pub queued_ms: u64,
    pub run_ms: u64,
    pub validation_ms: u64,
    pub approval_ms: Option<u64>,
    pub bytes_in: Option<u64>,
    pub bytes_out: Option<u64>,
}

/// Final result for one tool call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolResult {
    pub call_id: String,
    pub ok: bool,
    pub output: Option<JsonValue>,
    pub error: Option<ToolCallError>,
    pub artifact_refs: Vec<String>,
    pub memory_refs: Vec<String>,
    pub metrics: ToolMetrics,
}

impl ToolResult {
    pub fn completed(call_id: impl Into<String>, output: JsonValue) -> Self {
        Self {
            call_id: call_id.into(),
            ok: true,
            output: Some(output),
            error: None,
            artifact_refs: Vec::new(),
            memory_refs: Vec::new(),
            metrics: ToolMetrics::default(),
        }
    }

    pub fn failed(call_id: impl Into<String>, error: ToolCallError) -> Self {
        Self {
            call_id: call_id.into(),
            ok: false,
            output: None,
            error: Some(error),
            artifact_refs: Vec::new(),
            memory_refs: Vec::new(),
            metrics: ToolMetrics::default(),
        }
    }
}

// ============================================================================
// Read-side queries
// ============================================================================

/// Sort order for tool invocation request queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolInvocationSort {
    #[default]
    RequestedAtAsc,
    RequestedAtDesc,
    ToolIdThenRequestedAt,
    CallId,
}

/// Query options for selecting pending or persisted invocation requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolInvocationQuery {
    pub tool_id: Option<ToolId>,
    pub requested_by: Option<RequestedBy>,
    pub session_id: Option<String>,
    pub job_id: Option<String>,
    pub agent_id: Option<String>,
    pub user_id: Option<String>,
    pub requested_since: Option<TimestampMs>,
    pub requested_until: Option<TimestampMs>,
    pub deadline_before: Option<TimestampMs>,
    pub sort: ToolInvocationSort,
    pub limit: Option<usize>,
}

impl ToolInvocationQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_tool(mut self, tool_id: impl Into<String>) -> Self {
        self.tool_id = Some(tool_id.into());
        self
    }

    pub fn requested_by(mut self, requested_by: RequestedBy) -> Self {
        self.requested_by = Some(requested_by);
        self
    }

    pub fn in_session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn for_job(mut self, job_id: impl Into<String>) -> Self {
        self.job_id = Some(job_id.into());
        self
    }

    pub fn for_agent(mut self, agent_id: impl Into<String>) -> Self {
        self.agent_id = Some(agent_id.into());
        self
    }

    pub fn for_user(mut self, user_id: impl Into<String>) -> Self {
        self.user_id = Some(user_id.into());
        self
    }

    pub fn requested_since(mut self, requested_since: TimestampMs) -> Self {
        self.requested_since = Some(requested_since);
        self
    }

    pub fn requested_until(mut self, requested_until: TimestampMs) -> Self {
        self.requested_until = Some(requested_until);
        self
    }

    pub fn deadline_before(mut self, deadline_before: TimestampMs) -> Self {
        self.deadline_before = Some(deadline_before);
        self
    }

    pub fn sorted_by(mut self, sort: ToolInvocationSort) -> Self {
        self.sort = sort;
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Query invocation requests without binding the contract to a storage backend.
pub fn query_tool_invocation_requests<'a, I>(
    requests: I,
    query: &ToolInvocationQuery,
) -> Vec<&'a ToolInvocationRequest>
where
    I: IntoIterator<Item = &'a ToolInvocationRequest>,
{
    if query.limit == Some(0) {
        return Vec::new();
    }

    let mut requests = requests
        .into_iter()
        .filter(|request| tool_invocation_matches_query(request, query))
        .collect::<Vec<_>>();
    sort_tool_invocation_requests(&mut requests, query.sort);
    apply_limit(&mut requests, query.limit);
    requests
}

/// Sort order for durable tool call record queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolCallRecordSort {
    #[default]
    StartedAtAsc,
    StartedAtDesc,
    CompletedAtDesc,
    StatusThenToolId,
    CallId,
}

/// Query options for selecting durable tool call lifecycle records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCallRecordQuery {
    pub tool_id: Option<ToolId>,
    pub statuses: Vec<ToolCallStatus>,
    pub approval_states: Vec<ApprovalState>,
    pub lock_scope: Option<String>,
    pub started_since: Option<TimestampMs>,
    pub started_until: Option<TimestampMs>,
    pub completed_since: Option<TimestampMs>,
    pub completed_until: Option<TimestampMs>,
    pub active_only: bool,
    pub sort: ToolCallRecordSort,
    pub limit: Option<usize>,
}

impl ToolCallRecordQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_tool(mut self, tool_id: impl Into<String>) -> Self {
        self.tool_id = Some(tool_id.into());
        self
    }

    pub fn with_status(mut self, status: ToolCallStatus) -> Self {
        self.statuses.push(status);
        self
    }

    pub fn with_approval_state(mut self, approval_state: ApprovalState) -> Self {
        self.approval_states.push(approval_state);
        self
    }

    pub fn with_lock_scope(mut self, lock_scope: impl Into<String>) -> Self {
        self.lock_scope = Some(lock_scope.into());
        self
    }

    pub fn started_since(mut self, started_since: TimestampMs) -> Self {
        self.started_since = Some(started_since);
        self
    }

    pub fn started_until(mut self, started_until: TimestampMs) -> Self {
        self.started_until = Some(started_until);
        self
    }

    pub fn completed_since(mut self, completed_since: TimestampMs) -> Self {
        self.completed_since = Some(completed_since);
        self
    }

    pub fn completed_until(mut self, completed_until: TimestampMs) -> Self {
        self.completed_until = Some(completed_until);
        self
    }

    pub fn active_only(mut self) -> Self {
        self.active_only = true;
        self
    }

    pub fn sorted_by(mut self, sort: ToolCallRecordSort) -> Self {
        self.sort = sort;
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Query durable call records without binding the contract to a storage backend.
pub fn query_tool_call_records<'a, I>(
    records: I,
    query: &ToolCallRecordQuery,
) -> Vec<&'a ToolCallRecord>
where
    I: IntoIterator<Item = &'a ToolCallRecord>,
{
    if query.limit == Some(0) {
        return Vec::new();
    }

    let mut records = records
        .into_iter()
        .filter(|record| tool_call_record_matches_query(record, query))
        .collect::<Vec<_>>();
    sort_tool_call_records(&mut records, query.sort);
    apply_limit(&mut records, query.limit);
    records
}

/// Sort order for tool event stream queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolEventSort {
    #[default]
    TimeAsc,
    TimeDesc,
    SequenceAsc,
    SequenceDesc,
}

/// Query options for selecting events from a tool execution stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolEventQuery {
    pub call_id: Option<String>,
    pub kinds: Vec<ToolEventKind>,
    pub terminal_only: bool,
    pub since: Option<TimestampMs>,
    pub until: Option<TimestampMs>,
    pub sequence_min: Option<u64>,
    pub sequence_max: Option<u64>,
    pub sort: ToolEventSort,
    pub limit: Option<usize>,
}

impl ToolEventQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_call(mut self, call_id: impl Into<String>) -> Self {
        self.call_id = Some(call_id.into());
        self
    }

    pub fn with_kind(mut self, kind: ToolEventKind) -> Self {
        self.kinds.push(kind);
        self
    }

    pub fn terminal_only(mut self) -> Self {
        self.terminal_only = true;
        self
    }

    pub fn since(mut self, since: TimestampMs) -> Self {
        self.since = Some(since);
        self
    }

    pub fn until(mut self, until: TimestampMs) -> Self {
        self.until = Some(until);
        self
    }

    pub fn sequence_min(mut self, sequence_min: u64) -> Self {
        self.sequence_min = Some(sequence_min);
        self
    }

    pub fn sequence_max(mut self, sequence_max: u64) -> Self {
        self.sequence_max = Some(sequence_max);
        self
    }

    pub fn sorted_by(mut self, sort: ToolEventSort) -> Self {
        self.sort = sort;
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Query tool events without binding the contract to an event-store backend.
pub fn query_tool_events<'a, I>(events: I, query: &ToolEventQuery) -> Vec<&'a ToolEvent>
where
    I: IntoIterator<Item = &'a ToolEvent>,
{
    if query.limit == Some(0) {
        return Vec::new();
    }

    let mut events = events
        .into_iter()
        .filter(|event| tool_event_matches_query(event, query))
        .collect::<Vec<_>>();
    sort_tool_events(&mut events, query.sort);
    apply_limit(&mut events, query.limit);
    events
}

/// Sort order for terminal tool result queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolResultSort {
    #[default]
    CallId,
    RunMsAsc,
    RunMsDesc,
}

/// Query options for selecting terminal tool results.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolResultQuery {
    pub call_id: Option<String>,
    pub ok: Option<bool>,
    pub error_kind: Option<ToolErrorKind>,
    pub has_artifact_refs: Option<bool>,
    pub has_memory_refs: Option<bool>,
    pub min_run_ms: Option<u64>,
    pub max_run_ms: Option<u64>,
    pub sort: ToolResultSort,
    pub limit: Option<usize>,
}

impl ToolResultQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn for_call(mut self, call_id: impl Into<String>) -> Self {
        self.call_id = Some(call_id.into());
        self
    }

    pub fn with_success(mut self, ok: bool) -> Self {
        self.ok = Some(ok);
        self
    }

    pub fn with_error_kind(mut self, error_kind: ToolErrorKind) -> Self {
        self.error_kind = Some(error_kind);
        self
    }

    pub fn with_artifact_refs(mut self, has_artifact_refs: bool) -> Self {
        self.has_artifact_refs = Some(has_artifact_refs);
        self
    }

    pub fn with_memory_refs(mut self, has_memory_refs: bool) -> Self {
        self.has_memory_refs = Some(has_memory_refs);
        self
    }

    pub fn min_run_ms(mut self, min_run_ms: u64) -> Self {
        self.min_run_ms = Some(min_run_ms);
        self
    }

    pub fn max_run_ms(mut self, max_run_ms: u64) -> Self {
        self.max_run_ms = Some(max_run_ms);
        self
    }

    pub fn sorted_by(mut self, sort: ToolResultSort) -> Self {
        self.sort = sort;
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Query terminal results without binding the contract to a result-store backend.
pub fn query_tool_results<'a, I>(results: I, query: &ToolResultQuery) -> Vec<&'a ToolResult>
where
    I: IntoIterator<Item = &'a ToolResult>,
{
    if query.limit == Some(0) {
        return Vec::new();
    }

    let mut results = results
        .into_iter()
        .filter(|result| tool_result_matches_query(result, query))
        .collect::<Vec<_>>();
    sort_tool_results(&mut results, query.sort);
    apply_limit(&mut results, query.limit);
    results
}

fn audit_record_matches(record: &ToolAuditRecord, query: &ToolAuditRecordQuery) -> bool {
    query
        .tool_id
        .as_ref()
        .is_none_or(|tool_id| record.tool_id == *tool_id)
        && query
            .requested_by
            .is_none_or(|requested_by| record.requested_by == requested_by)
        && query.status.is_none_or(|status| record.status == status)
        && query
            .approval_state
            .is_none_or(|approval_state| record.approval_state == approval_state)
        && query
            .result_ok
            .is_none_or(|ok| record.result_summary.ok == ok)
        && query
            .has_error
            .is_none_or(|has_error| record.result_summary.has_error == has_error)
        && query.has_references.is_none_or(|has_references| {
            record.result_summary.emitted_references() == has_references
        })
}

fn sort_audit_records(records: &mut Vec<&ToolAuditRecord>, sort: ToolAuditRecordSort) {
    match sort {
        ToolAuditRecordSort::OriginalOrder => {}
        ToolAuditRecordSort::ToolId => records.sort_by(|left, right| {
            left.tool_id
                .cmp(&right.tool_id)
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolAuditRecordSort::StartedAtAsc => records.sort_by(|left, right| {
            left.started_at
                .unwrap_or(0)
                .cmp(&right.started_at.unwrap_or(0))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolAuditRecordSort::StartedAtDesc => records.sort_by(|left, right| {
            right
                .started_at
                .unwrap_or(0)
                .cmp(&left.started_at.unwrap_or(0))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolAuditRecordSort::CompletedAtAsc => records.sort_by(|left, right| {
            left.completed_at
                .unwrap_or(0)
                .cmp(&right.completed_at.unwrap_or(0))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolAuditRecordSort::CompletedAtDesc => records.sort_by(|left, right| {
            right
                .completed_at
                .unwrap_or(0)
                .cmp(&left.completed_at.unwrap_or(0))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
    }
}

fn tool_invocation_matches_query(
    request: &ToolInvocationRequest,
    query: &ToolInvocationQuery,
) -> bool {
    query
        .tool_id
        .as_ref()
        .is_none_or(|tool_id| request.tool_id == *tool_id)
        && query
            .requested_by
            .is_none_or(|requested_by| request.requested_by == requested_by)
        && optional_string_matches(&request.session_id, &query.session_id)
        && optional_string_matches(&request.job_id, &query.job_id)
        && optional_string_matches(&request.agent_id, &query.agent_id)
        && optional_string_matches(&request.user_id, &query.user_id)
        && timestamp_matches_range(
            request.requested_at,
            query.requested_since,
            query.requested_until,
        )
        && query.deadline_before.is_none_or(|deadline_before| {
            request
                .deadline_at
                .is_some_and(|deadline_at| deadline_at <= deadline_before)
        })
}

fn sort_tool_invocation_requests(
    requests: &mut Vec<&ToolInvocationRequest>,
    sort: ToolInvocationSort,
) {
    match sort {
        ToolInvocationSort::RequestedAtAsc => requests.sort_by(|left, right| {
            left.requested_at
                .cmp(&right.requested_at)
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolInvocationSort::RequestedAtDesc => requests.sort_by(|left, right| {
            right
                .requested_at
                .cmp(&left.requested_at)
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolInvocationSort::ToolIdThenRequestedAt => requests.sort_by(|left, right| {
            left.tool_id
                .cmp(&right.tool_id)
                .then_with(|| left.requested_at.cmp(&right.requested_at))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolInvocationSort::CallId => {
            requests.sort_by(|left, right| left.call_id.cmp(&right.call_id))
        }
    }
}

fn tool_call_record_matches_query(record: &ToolCallRecord, query: &ToolCallRecordQuery) -> bool {
    query
        .tool_id
        .as_ref()
        .is_none_or(|tool_id| record.tool_id == *tool_id)
        && (query.statuses.is_empty() || query.statuses.contains(&record.status))
        && (query.approval_states.is_empty()
            || query.approval_states.contains(&record.approval_state))
        && optional_string_matches(&record.lock_scope, &query.lock_scope)
        && optional_timestamp_matches_range(
            record.started_at,
            query.started_since,
            query.started_until,
        )
        && optional_timestamp_matches_range(
            record.completed_at,
            query.completed_since,
            query.completed_until,
        )
        && (!query.active_only || record.status.is_active())
}

fn sort_tool_call_records(records: &mut Vec<&ToolCallRecord>, sort: ToolCallRecordSort) {
    match sort {
        ToolCallRecordSort::StartedAtAsc => records.sort_by(|left, right| {
            left.started_at
                .unwrap_or(u64::MAX)
                .cmp(&right.started_at.unwrap_or(u64::MAX))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolCallRecordSort::StartedAtDesc => records.sort_by(|left, right| {
            right
                .started_at
                .unwrap_or(0)
                .cmp(&left.started_at.unwrap_or(0))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolCallRecordSort::CompletedAtDesc => records.sort_by(|left, right| {
            right
                .completed_at
                .unwrap_or(0)
                .cmp(&left.completed_at.unwrap_or(0))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolCallRecordSort::StatusThenToolId => records.sort_by(|left, right| {
            left.status
                .as_str()
                .cmp(right.status.as_str())
                .then_with(|| left.tool_id.cmp(&right.tool_id))
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolCallRecordSort::CallId => {
            records.sort_by(|left, right| left.call_id.cmp(&right.call_id))
        }
    }
}

fn tool_event_matches_query(event: &ToolEvent, query: &ToolEventQuery) -> bool {
    query
        .call_id
        .as_ref()
        .is_none_or(|call_id| event.call_id == *call_id)
        && (query.kinds.is_empty() || query.kinds.contains(&event.kind))
        && (!query.terminal_only || event.kind.is_terminal())
        && timestamp_matches_range(event.at, query.since, query.until)
        && query
            .sequence_min
            .is_none_or(|sequence_min| event.sequence >= sequence_min)
        && query
            .sequence_max
            .is_none_or(|sequence_max| event.sequence <= sequence_max)
}

fn sort_tool_events(events: &mut Vec<&ToolEvent>, sort: ToolEventSort) {
    match sort {
        ToolEventSort::TimeAsc => events.sort_by(|left, right| {
            left.at
                .cmp(&right.at)
                .then_with(|| left.call_id.cmp(&right.call_id))
                .then_with(|| left.sequence.cmp(&right.sequence))
        }),
        ToolEventSort::TimeDesc => events.sort_by(|left, right| {
            right
                .at
                .cmp(&left.at)
                .then_with(|| left.call_id.cmp(&right.call_id))
                .then_with(|| left.sequence.cmp(&right.sequence))
        }),
        ToolEventSort::SequenceAsc => events.sort_by(|left, right| {
            left.call_id
                .cmp(&right.call_id)
                .then_with(|| left.sequence.cmp(&right.sequence))
        }),
        ToolEventSort::SequenceDesc => events.sort_by(|left, right| {
            left.call_id
                .cmp(&right.call_id)
                .then_with(|| right.sequence.cmp(&left.sequence))
        }),
    }
}

fn tool_result_matches_query(result: &ToolResult, query: &ToolResultQuery) -> bool {
    query
        .call_id
        .as_ref()
        .is_none_or(|call_id| result.call_id == *call_id)
        && query.ok.is_none_or(|ok| result.ok == ok)
        && query.error_kind.is_none_or(|error_kind| {
            result
                .error
                .as_ref()
                .is_some_and(|error| error.kind == error_kind)
        })
        && query
            .has_artifact_refs
            .is_none_or(|has_refs| result.artifact_refs.is_empty() != has_refs)
        && query
            .has_memory_refs
            .is_none_or(|has_refs| result.memory_refs.is_empty() != has_refs)
        && query
            .min_run_ms
            .is_none_or(|min_run_ms| result.metrics.run_ms >= min_run_ms)
        && query
            .max_run_ms
            .is_none_or(|max_run_ms| result.metrics.run_ms <= max_run_ms)
}

fn sort_tool_results(results: &mut Vec<&ToolResult>, sort: ToolResultSort) {
    match sort {
        ToolResultSort::CallId => results.sort_by(|left, right| left.call_id.cmp(&right.call_id)),
        ToolResultSort::RunMsAsc => results.sort_by(|left, right| {
            left.metrics
                .run_ms
                .cmp(&right.metrics.run_ms)
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
        ToolResultSort::RunMsDesc => results.sort_by(|left, right| {
            right
                .metrics
                .run_ms
                .cmp(&left.metrics.run_ms)
                .then_with(|| left.call_id.cmp(&right.call_id))
        }),
    }
}

fn optional_string_matches(candidate: &Option<String>, expected: &Option<String>) -> bool {
    expected
        .as_ref()
        .is_none_or(|expected| candidate.as_deref() == Some(expected.as_str()))
}

fn timestamp_matches_range(
    value: TimestampMs,
    since: Option<TimestampMs>,
    until: Option<TimestampMs>,
) -> bool {
    since.is_none_or(|since| value >= since) && until.is_none_or(|until| value <= until)
}

fn optional_timestamp_matches_range(
    value: Option<TimestampMs>,
    since: Option<TimestampMs>,
    until: Option<TimestampMs>,
) -> bool {
    if since.is_none() && until.is_none() {
        return true;
    }

    value.is_some_and(|value| timestamp_matches_range(value, since, until))
}

fn apply_limit<T>(items: &mut Vec<T>, limit: Option<usize>) {
    if let Some(limit) = limit {
        items.truncate(limit);
    }
}

// ============================================================================
// Registry
// ============================================================================

/// Deterministic in-memory registry for tool definitions.
#[derive(Debug, Clone, Default)]
pub struct InMemoryToolRegistry {
    definitions: BTreeMap<ToolId, ToolDefinition>,
}

impl InMemoryToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register one definition.
    pub fn register(&mut self, definition: ToolDefinition) -> Result<(), ToolApiError> {
        let report = definition.validate();
        if !report.ok {
            return Err(ToolApiError::InvalidDefinition(report.errors));
        }
        // A built-in tool id names one definition. Without this, the schema a
        // tool is validated against is a property of whichever `ToolDefinition`
        // value happened to reach this function rather than of the tool id --
        // so anything holding a registry could register
        // `vault.request_direct` with `output_schema: None` ahead of the real
        // binding (duplicate ids were already refused, so the hole was getting
        // in first, not replacing) and silently
        // disable the output validation that binding's guarantees rest on,
        // while the resulting registry looked entirely normal.
        //
        // Only ids the catalog claims are constrained. Smart-home device tools,
        // host-local tools, and anything else outside it are untouched.
        if let Some(canonical) = builtin_tool_definition(&definition.tool_id) {
            if canonical != definition {
                return Err(ToolApiError::BuiltinDefinitionMismatch(definition.tool_id));
            }
        }
        if self.definitions.contains_key(&definition.tool_id) {
            return Err(ToolApiError::DuplicateToolId(definition.tool_id));
        }
        self.definitions
            .insert(definition.tool_id.clone(), definition);
        Ok(())
    }

    /// Fetch a definition by id.
    pub fn get(&self, tool_id: &str) -> Option<&ToolDefinition> {
        self.definitions.get(tool_id)
    }

    /// List definitions sorted by `tool_id`.
    pub fn list(&self) -> Vec<&ToolDefinition> {
        self.definitions.values().collect()
    }

    /// Query definitions sorted by `tool_id`.
    pub fn query(&self, query: &ToolCatalogQuery) -> Vec<&ToolDefinition> {
        if query.limit == Some(0) {
            return Vec::new();
        }

        let mut definitions = Vec::new();
        for definition in self.definitions.values() {
            if !definition_matches_catalog_query(definition, query) {
                continue;
            }
            definitions.push(definition);
            if let Some(limit) = query.limit {
                if definitions.len() >= limit {
                    break;
                }
            }
        }
        definitions
    }

    /// Export registered tool schemas, summary counts, and validation state.
    pub fn export(&self, query: &ToolCatalogQuery) -> ToolCatalogExport {
        ToolCatalogExport::from_definitions(self.query(query))
    }

    /// Export registered schema documents for a model gateway adapter.
    pub fn schema_documents(&self, query: &ToolCatalogQuery) -> Vec<ToolSchemaDocument> {
        self.export(query).schema_documents
    }

    /// Export schema-light registered catalog summaries.
    pub fn definition_summaries(&self, query: &ToolCatalogQuery) -> Vec<ToolDefinitionSummary> {
        self.query(query)
            .iter()
            .map(|definition| ToolDefinitionSummary::from_definition(definition))
            .collect()
    }

    /// Summarize all registered definitions.
    pub fn summary(&self) -> ToolCatalogSummary {
        ToolCatalogSummary::from_definitions(self.definitions.values())
    }

    /// Validate request metadata and arguments against the registered schema.
    pub fn validate_call(&self, request: &ToolInvocationRequest) -> ToolValidationReport {
        let mut report = request.validate_metadata();
        let Some(definition) = self.get(&request.tool_id) else {
            report.ok = false;
            report
                .errors
                .push(issue("tool_id", "tool is not registered"));
            return report;
        };

        let argument_report = definition
            .input_schema
            .validate_supplied_value(&request.arguments);
        report.errors.extend(argument_report.errors);
        report.warnings.extend(argument_report.warnings);
        report.ok = report.errors.is_empty();
        report.normalized_arguments = Some(request.arguments.clone());
        report
    }
}

// ============================================================================
// Runtime
// ============================================================================

/// Canonical call status used by runtime records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCallStatus {
    Queued,
    Validating,
    AwaitingApproval,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl ToolCallStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Validating => "validating",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Validating | Self::AwaitingApproval | Self::Running
        )
    }
}

impl Display for ToolCallStatus {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Approval state recorded for one invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalState {
    NotRequired,
    Pending,
    Granted,
    Denied,
    Expired,
}

/// Strength of the user authentication attached to an approval grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ApprovalAssurance {
    /// An explicit user confirmation without strong re-authentication.
    ExplicitConsent,
    /// A biometric assertion produced by a trusted device boundary.
    Biometric,
    /// A hardware-backed assertion suitable for the highest privilege tier.
    HardwareKey,
}

impl ApprovalAssurance {
    /// Stable wire label for audit and user-facing summaries.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExplicitConsent => "explicit_consent",
            Self::Biometric => "biometric",
            Self::HardwareKey => "hardware_key",
        }
    }

    /// Minimum assurance required by one Chief privilege tier.
    pub fn required_for(tier: PrivilegeTier) -> Self {
        match tier {
            PrivilegeTier::Tier0 | PrivilegeTier::Tier1 => Self::ExplicitConsent,
            PrivilegeTier::Tier2 => Self::Biometric,
            PrivilegeTier::Tier3 => Self::HardwareKey,
        }
    }
}

impl Display for ApprovalAssurance {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl ApprovalState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRequired => "not_required",
            Self::Pending => "pending",
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Expired => "expired",
        }
    }
}

impl Display for ApprovalState {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Explicit approval token for replaying a previously blocked invocation.
///
/// The grant is intentionally scoped to one call id and one tool id. Policy
/// engines still decide whether approval is required; the runtime only accepts
/// this token for the `RequiresApproval` path and never lets it override
/// permission or tier denials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolApprovalGrant {
    pub call_id: String,
    pub tool_id: ToolId,
    pub granted_by: String,
    pub granted_at: TimestampMs,
    pub expires_at: Option<TimestampMs>,
    /// Challenge this grant answers. Tier 2+ grants must be challenge-bound.
    pub challenge_id: Option<String>,
    /// Authentication strength asserted by the trusted approval surface.
    pub assurance: ApprovalAssurance,
}

impl ToolApprovalGrant {
    pub fn new(
        call_id: impl Into<String>,
        tool_id: impl Into<String>,
        granted_by: impl Into<String>,
        granted_at: TimestampMs,
    ) -> Self {
        Self {
            call_id: call_id.into(),
            tool_id: tool_id.into(),
            granted_by: granted_by.into(),
            granted_at,
            expires_at: None,
            challenge_id: None,
            assurance: ApprovalAssurance::ExplicitConsent,
        }
    }

    pub fn with_expires_at(mut self, expires_at: TimestampMs) -> Self {
        self.expires_at = Some(expires_at);
        self
    }

    /// Bind this grant to a specific approval challenge.
    pub fn with_challenge_id(mut self, challenge_id: impl Into<String>) -> Self {
        self.challenge_id = Some(challenge_id.into());
        self
    }

    /// Attach the authentication assurance supplied by the trusted UI.
    pub fn with_assurance(mut self, assurance: ApprovalAssurance) -> Self {
        self.assurance = assurance;
        self
    }
}

/// User-visible approval challenge derived from a validated invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolApprovalChallenge {
    pub challenge_id: String,
    pub call_id: String,
    pub tool_id: ToolId,
    pub display_name: String,
    pub required_tier: PrivilegeTier,
    pub required_assurance: ApprovalAssurance,
    pub requested_at: TimestampMs,
    pub expires_at: Option<TimestampMs>,
}

impl ToolApprovalChallenge {
    /// Derive the challenge id expected for one call without exposing payloads.
    pub fn id_for(
        call_id: impl AsRef<str>,
        tool_id: impl AsRef<str>,
        requested_at: TimestampMs,
    ) -> String {
        format!(
            "approval:{}:{}:{}",
            call_id.as_ref(),
            tool_id.as_ref(),
            requested_at
        )
    }

    /// Derive the stable challenge shown by the trusted approval surface.
    pub fn for_invocation(definition: &ToolDefinition, request: &ToolInvocationRequest) -> Self {
        Self {
            challenge_id: approval_challenge_id(request),
            call_id: request.call_id.clone(),
            tool_id: request.tool_id.clone(),
            display_name: definition.display_name.clone(),
            required_tier: definition.required_tier,
            required_assurance: ApprovalAssurance::required_for(definition.required_tier),
            requested_at: request.requested_at,
            expires_at: request.deadline_at,
        }
    }

    /// Create a challenge-bound grant after the trusted UI authenticates a user.
    pub fn grant(
        &self,
        granted_by: impl Into<String>,
        granted_at: TimestampMs,
        assurance: ApprovalAssurance,
    ) -> ToolApprovalGrant {
        let mut grant = ToolApprovalGrant::new(
            self.call_id.clone(),
            self.tool_id.clone(),
            granted_by,
            granted_at,
        )
        .with_challenge_id(self.challenge_id.clone())
        .with_assurance(assurance);
        grant.expires_at = self.expires_at;
        grant
    }

    fn details(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "challenge_id".to_string(),
                JsonValue::String(self.challenge_id.clone()),
            ),
            (
                "call_id".to_string(),
                JsonValue::String(self.call_id.clone()),
            ),
            (
                "tool_id".to_string(),
                JsonValue::String(self.tool_id.clone()),
            ),
            (
                "display_name".to_string(),
                JsonValue::String(self.display_name.clone()),
            ),
            (
                "required_tier".to_string(),
                JsonValue::String(self.required_tier.as_str().to_string()),
            ),
            (
                "required_assurance".to_string(),
                JsonValue::String(self.required_assurance.as_str().to_string()),
            ),
        ])
    }
}

fn approval_challenge_id(request: &ToolInvocationRequest) -> String {
    ToolApprovalChallenge::id_for(&request.call_id, &request.tool_id, request.requested_at)
}

/// Durable summary of one tool call lifecycle.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallRecord {
    pub call_id: String,
    pub tool_id: ToolId,
    pub status: ToolCallStatus,
    pub started_at: Option<TimestampMs>,
    pub completed_at: Option<TimestampMs>,
    pub lock_scope: Option<String>,
    pub approval_state: ApprovalState,
    pub approval_assurance: Option<ApprovalAssurance>,
    pub metrics: ToolMetrics,
}

impl ToolCallRecord {
    fn new(request: &ToolInvocationRequest, definition: Option<&ToolDefinition>) -> Self {
        Self {
            call_id: request.call_id.clone(),
            tool_id: request.tool_id.clone(),
            status: ToolCallStatus::Queued,
            started_at: None,
            completed_at: None,
            lock_scope: definition.and_then(|definition| definition.preferred_lock_scope.clone()),
            approval_state: ApprovalState::NotRequired,
            approval_assurance: None,
            metrics: ToolMetrics::default(),
        }
    }
}

/// Payload-free result shape embedded in audit records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolResultAuditSummary {
    pub ok: bool,
    pub has_output: bool,
    pub has_error: bool,
    pub error_kind: Option<ToolErrorKind>,
    pub artifact_ref_count: usize,
    pub memory_ref_count: usize,
    pub bytes_in: Option<u64>,
    pub bytes_out: Option<u64>,
}

impl ToolResultAuditSummary {
    /// Summarize one terminal result without exposing output, error messages,
    /// referenced identifiers, or metric payloads.
    pub fn from_result(result: &ToolResult) -> Self {
        Self {
            ok: result.ok,
            has_output: result.output.is_some(),
            has_error: result.error.is_some(),
            error_kind: result.error.as_ref().map(|error| error.kind),
            artifact_ref_count: result.artifact_refs.len(),
            memory_ref_count: result.memory_refs.len(),
            bytes_in: result.metrics.bytes_in,
            bytes_out: result.metrics.bytes_out,
        }
    }

    /// Return whether the result emitted durable references.
    pub fn emitted_references(&self) -> bool {
        self.artifact_ref_count > 0 || self.memory_ref_count > 0
    }
}

/// Minimum D18D audit record for reconstructing one tool call lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolAuditRecord {
    pub call_id: String,
    pub tool_id: ToolId,
    pub requested_by: RequestedBy,
    pub started_at: Option<TimestampMs>,
    pub completed_at: Option<TimestampMs>,
    pub status: ToolCallStatus,
    pub approval_state: ApprovalState,
    pub lock_scope: Option<String>,
    pub result_summary: ToolResultAuditSummary,
}

impl ToolAuditRecord {
    /// Build an audit record from the canonical request, call record, and
    /// terminal result.
    pub fn from_parts(
        request: &ToolInvocationRequest,
        record: &ToolCallRecord,
        result: &ToolResult,
    ) -> Self {
        Self {
            call_id: record.call_id.clone(),
            tool_id: record.tool_id.clone(),
            requested_by: request.requested_by,
            started_at: record.started_at,
            completed_at: record.completed_at,
            status: record.status,
            approval_state: record.approval_state,
            lock_scope: record.lock_scope.clone(),
            result_summary: ToolResultAuditSummary::from_result(result),
        }
    }

    /// Build an audit record from one runtime execution trace.
    pub fn from_trace(request: &ToolInvocationRequest, trace: &ToolExecutionTrace) -> Self {
        Self::from_parts(request, &trace.record, &trace.result)
    }

    /// Return whether this record represents a terminal call.
    pub fn is_terminal(&self) -> bool {
        !self.status.is_active()
    }

    /// Return whether a human or supervisor should inspect this record.
    pub fn requires_follow_up(&self) -> bool {
        self.status.is_active()
            || self.result_summary.has_error
            || matches!(
                self.approval_state,
                ApprovalState::Pending | ApprovalState::Denied | ApprovalState::Expired
            )
    }
}

/// Where a runtime publishes payload-free audit records.
pub trait ToolAuditSink {
    fn record_tool_audit(&mut self, record: ToolAuditRecord);
}

/// Deterministic audit sink for tests, small hosts, and adapters that batch
/// before persisting to a store-backed journal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InMemoryToolAuditSink {
    records: Vec<ToolAuditRecord>,
}

impl InMemoryToolAuditSink {
    /// Create an empty sink.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return immutable audit records in insertion order.
    pub fn records(&self) -> &[ToolAuditRecord] {
        &self.records
    }

    /// Query records without exposing payloads.
    pub fn query(&self, query: &ToolAuditRecordQuery) -> Vec<&ToolAuditRecord> {
        query_tool_audit_records(self.records.iter(), query)
    }

    /// Remove all records and return them to the caller.
    pub fn drain(&mut self) -> Vec<ToolAuditRecord> {
        std::mem::take(&mut self.records)
    }
}

impl ToolAuditSink for InMemoryToolAuditSink {
    fn record_tool_audit(&mut self, record: ToolAuditRecord) {
        self.records.push(record);
    }
}

/// Sort order for audit read-side queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolAuditRecordSort {
    #[default]
    OriginalOrder,
    ToolId,
    StartedAtAsc,
    StartedAtDesc,
    CompletedAtAsc,
    CompletedAtDesc,
}

/// Storage-neutral query for payload-free audit records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolAuditRecordQuery {
    pub tool_id: Option<ToolId>,
    pub requested_by: Option<RequestedBy>,
    pub status: Option<ToolCallStatus>,
    pub approval_state: Option<ApprovalState>,
    pub result_ok: Option<bool>,
    pub has_error: Option<bool>,
    pub has_references: Option<bool>,
    pub sort: ToolAuditRecordSort,
    pub limit: Option<usize>,
}

impl Default for ToolAuditRecordQuery {
    fn default() -> Self {
        Self {
            tool_id: None,
            requested_by: None,
            status: None,
            approval_state: None,
            result_ok: None,
            has_error: None,
            has_references: None,
            sort: ToolAuditRecordSort::OriginalOrder,
            limit: None,
        }
    }
}

impl ToolAuditRecordQuery {
    /// Create an unconstrained audit query.
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict records to one tool id.
    pub fn for_tool(mut self, tool_id: impl Into<String>) -> Self {
        self.tool_id = Some(tool_id.into());
        self
    }

    /// Restrict records by request origin.
    pub fn requested_by(mut self, requested_by: RequestedBy) -> Self {
        self.requested_by = Some(requested_by);
        self
    }

    /// Restrict records to one lifecycle status.
    pub fn with_status(mut self, status: ToolCallStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// Restrict records to one approval state.
    pub fn with_approval_state(mut self, approval_state: ApprovalState) -> Self {
        self.approval_state = Some(approval_state);
        self
    }

    /// Restrict records by terminal success.
    pub fn with_result_ok(mut self, ok: bool) -> Self {
        self.result_ok = Some(ok);
        self
    }

    /// Restrict records by whether a terminal error exists.
    pub fn with_error(mut self, has_error: bool) -> Self {
        self.has_error = Some(has_error);
        self
    }

    /// Restrict records by whether artifact or memory references were emitted.
    pub fn with_references(mut self, has_references: bool) -> Self {
        self.has_references = Some(has_references);
        self
    }

    /// Select audit sort order.
    pub fn sorted_by(mut self, sort: ToolAuditRecordSort) -> Self {
        self.sort = sort;
        self
    }

    /// Limit returned rows.
    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Query audit records using the storage-neutral D18D audit shape.
pub fn query_tool_audit_records<'a, I>(
    records: I,
    query: &ToolAuditRecordQuery,
) -> Vec<&'a ToolAuditRecord>
where
    I: IntoIterator<Item = &'a ToolAuditRecord>,
{
    let mut records: Vec<&ToolAuditRecord> = records
        .into_iter()
        .filter(|record| audit_record_matches(record, query))
        .collect();
    sort_audit_records(&mut records, query.sort);
    if let Some(limit) = query.limit {
        records.truncate(limit);
    }
    records
}

/// Cooperative cancellation handle passed into handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CancellationToken {
    cancelled: bool,
}

impl CancellationToken {
    pub fn active() -> Self {
        Self { cancelled: false }
    }

    pub fn cancelled() -> Self {
        Self { cancelled: true }
    }

    pub fn is_cancelled(self) -> bool {
        self.cancelled
    }
}

/// Explicit execution context passed to a handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolExecutionContext {
    pub call_id: String,
    pub tool_id: ToolId,
    pub requested_by: RequestedBy,
    pub session_id: Option<String>,
    pub job_id: Option<String>,
    pub agent_id: Option<String>,
    pub user_id: Option<String>,
    pub requested_at: TimestampMs,
    pub deadline_at: Option<TimestampMs>,
    pub cancellation_token: CancellationToken,
}

impl ToolExecutionContext {
    pub fn from_request(request: &ToolInvocationRequest) -> Self {
        Self {
            call_id: request.call_id.clone(),
            tool_id: request.tool_id.clone(),
            requested_by: request.requested_by,
            session_id: request.session_id.clone(),
            job_id: request.job_id.clone(),
            agent_id: request.agent_id.clone(),
            user_id: request.user_id.clone(),
            requested_at: request.requested_at,
            deadline_at: request.deadline_at,
            cancellation_token: CancellationToken::active(),
        }
    }
}

// ============================================================================
// Policy
// ============================================================================

/// Policy outcome for one validated tool call.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolPolicyOutcome {
    Allowed,
    Denied { error_kind: ToolErrorKind },
    RequiresApproval,
}

/// Decision made by the policy layer before handler execution.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolPolicyDecision {
    pub outcome: ToolPolicyOutcome,
    pub message: String,
    pub details: JsonValue,
}

impl ToolPolicyDecision {
    pub fn allow() -> Self {
        Self {
            outcome: ToolPolicyOutcome::Allowed,
            message: "allowed".to_string(),
            details: JsonValue::Null,
        }
    }

    pub fn deny(error_kind: ToolErrorKind, message: impl Into<String>) -> Self {
        Self {
            outcome: ToolPolicyOutcome::Denied { error_kind },
            message: message.into(),
            details: JsonValue::Null,
        }
    }

    pub fn require_approval(message: impl Into<String>) -> Self {
        Self {
            outcome: ToolPolicyOutcome::RequiresApproval,
            message: message.into(),
            details: JsonValue::Null,
        }
    }

    pub fn with_details(mut self, details: JsonValue) -> Self {
        self.details = details;
        self
    }

    pub fn is_allowed(&self) -> bool {
        matches!(self.outcome, ToolPolicyOutcome::Allowed)
    }
}

/// Object-safe policy hook used by tool runtimes.
pub trait ToolPolicyEngine {
    fn decide(
        &self,
        definition: &ToolDefinition,
        request: &ToolInvocationRequest,
    ) -> ToolPolicyDecision;
}

impl<F> ToolPolicyEngine for F
where
    F: Fn(&ToolDefinition, &ToolInvocationRequest) -> ToolPolicyDecision,
{
    fn decide(
        &self,
        definition: &ToolDefinition,
        request: &ToolInvocationRequest,
    ) -> ToolPolicyDecision {
        self(definition, request)
    }
}

/// Default policy for local tests and runtimes that enforce policy elsewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AllowAllToolPolicy;

impl ToolPolicyEngine for AllowAllToolPolicy {
    fn decide(
        &self,
        _definition: &ToolDefinition,
        _request: &ToolInvocationRequest,
    ) -> ToolPolicyDecision {
        ToolPolicyDecision::allow()
    }
}

/// Small deterministic policy profile for repository runtimes and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPolicyProfile {
    pub max_tier: PrivilegeTier,
    pub allowed_capabilities: Vec<String>,
    pub allowed_side_effects: Vec<ToolSideEffects>,
    pub approval_required_side_effects: Vec<ToolSideEffects>,
    /// Require approval for tools at or above this privilege tier.
    pub approval_required_at_or_above: Option<PrivilegeTier>,
}

impl ToolPolicyProfile {
    pub fn allow_all() -> Self {
        Self {
            max_tier: PrivilegeTier::Tier3,
            allowed_capabilities: vec!["*".to_string()],
            allowed_side_effects: vec![
                ToolSideEffects::None,
                ToolSideEffects::Read,
                ToolSideEffects::Write,
                ToolSideEffects::External,
            ],
            approval_required_side_effects: Vec::new(),
            approval_required_at_or_above: None,
        }
    }

    pub fn read_only(max_tier: PrivilegeTier) -> Self {
        Self {
            max_tier,
            allowed_capabilities: vec!["*".to_string()],
            allowed_side_effects: vec![ToolSideEffects::None, ToolSideEffects::Read],
            approval_required_side_effects: Vec::new(),
            approval_required_at_or_above: None,
        }
    }

    pub fn with_allowed_capabilities(mut self, capabilities: Vec<String>) -> Self {
        self.allowed_capabilities = capabilities;
        self
    }

    pub fn with_approval_required_for(mut self, side_effects: Vec<ToolSideEffects>) -> Self {
        self.approval_required_side_effects = side_effects;
        self
    }

    /// Require challenge-bound approval for tools at or above `minimum_tier`.
    pub fn with_approval_required_at_or_above(mut self, minimum_tier: PrivilegeTier) -> Self {
        self.approval_required_at_or_above = Some(minimum_tier);
        self
    }

    fn capability_allowed(&self, capability: &str) -> bool {
        self.allowed_capabilities
            .iter()
            .any(|allowed| allowed == "*" || allowed == capability)
    }
}

impl ToolPolicyEngine for ToolPolicyProfile {
    fn decide(
        &self,
        definition: &ToolDefinition,
        _request: &ToolInvocationRequest,
    ) -> ToolPolicyDecision {
        if definition.required_tier > self.max_tier {
            return ToolPolicyDecision::deny(
                ToolErrorKind::ToolTierDenied,
                format!(
                    "tool requires {}, but policy allows up to {}",
                    definition.required_tier, self.max_tier
                ),
            );
        }

        if let Some(capability) = definition
            .required_capabilities
            .iter()
            .find(|capability| !self.capability_allowed(capability))
        {
            return ToolPolicyDecision::deny(
                ToolErrorKind::ToolPermissionDenied,
                format!("required capability '{capability}' is not allowed by policy"),
            );
        }

        if !self.allowed_side_effects.contains(&definition.side_effects) {
            return ToolPolicyDecision::deny(
                ToolErrorKind::ToolPermissionDenied,
                format!(
                    "tool side effect '{}' is not allowed by policy",
                    definition.side_effects
                ),
            );
        }

        if self
            .approval_required_side_effects
            .contains(&definition.side_effects)
            || self
                .approval_required_at_or_above
                .is_some_and(|minimum_tier| definition.required_tier >= minimum_tier)
        {
            return ToolPolicyDecision::require_approval(format!(
                "tool '{}' at {} requires approval with '{}' assurance",
                definition.tool_id,
                definition.required_tier,
                ApprovalAssurance::required_for(definition.required_tier)
            ));
        }

        ToolPolicyDecision::allow()
    }
}

/// One non-terminal event requested by a handler.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolHandlerEvent {
    pub kind: ToolEventKind,
    pub payload: JsonValue,
}

/// Domain output returned by a handler before runtime wrapping.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolHandlerOutput {
    pub output: JsonValue,
    pub artifact_refs: Vec<String>,
    pub memory_refs: Vec<String>,
    pub events: Vec<ToolHandlerEvent>,
}

impl ToolHandlerOutput {
    pub fn new(output: JsonValue) -> Self {
        Self {
            output,
            artifact_refs: Vec::new(),
            memory_refs: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn with_artifact_ref(mut self, artifact_ref: impl Into<String>) -> Self {
        self.artifact_refs.push(artifact_ref.into());
        self
    }

    pub fn with_memory_ref(mut self, memory_ref: impl Into<String>) -> Self {
        self.memory_refs.push(memory_ref.into());
        self
    }

    pub fn with_event(mut self, kind: ToolEventKind, payload: JsonValue) -> Self {
        self.events.push(ToolHandlerEvent { kind, payload });
        self
    }
}

/// Handler contract for in-process tool runtimes.
pub trait ToolHandler {
    fn invoke(
        &self,
        arguments: JsonValue,
        context: ToolExecutionContext,
    ) -> Result<ToolHandlerOutput, ToolCallError>;
}

/// Wrap a handler so it cannot use the three unvalidated output channels.
///
/// The runtime validates `output` against the declared schema, and rejects a
/// handler that emits a terminal event kind directly. Beyond that:
/// `artifact_refs` and `memory_refs` are copied to the result unchecked, and
/// the content of `events` is the handler's own. That is deliberate — a tool that creates an artifact is
/// supposed to reference it — so there is no general rule making them empty.
///
/// For a tool that handles secrets there *is* such a rule, and it cannot come
/// from the runtime, which has no way to know. This is how a binding supplies
/// it: wrap at registration, and the property is then checked on every call
/// rather than asserted in a comment and hoped for.
///
/// A violation is an execution error rather than a silent scrub, because a
/// handler reaching for a channel it was declared not to use is a bug in the
/// handler, and scrubbing would hide it.
pub fn forbidding_side_channels<H>(
    handler: H,
) -> impl Fn(JsonValue, ToolExecutionContext) -> Result<ToolHandlerOutput, ToolCallError>
where
    H: ToolHandler,
{
    move |arguments: JsonValue, context: ToolExecutionContext| {
        let output = handler.invoke(arguments, context)?;
        if !output.artifact_refs.is_empty()
            || !output.memory_refs.is_empty()
            || !output.events.is_empty()
        {
            return Err(ToolCallError::new(
                ToolErrorKind::ToolExecutionError,
                "handler used an output channel it is declared not to use",
            ));
        }
        Ok(output)
    }
}

impl<F> ToolHandler for F
where
    F: Fn(JsonValue, ToolExecutionContext) -> Result<ToolHandlerOutput, ToolCallError>,
{
    fn invoke(
        &self,
        arguments: JsonValue,
        context: ToolExecutionContext,
    ) -> Result<ToolHandlerOutput, ToolCallError> {
        self(arguments, context)
    }
}

/// Result plus event stream and call record for one invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolExecutionTrace {
    pub record: ToolCallRecord,
    pub events: Vec<ToolEvent>,
    pub result: ToolResult,
}

impl ToolExecutionTrace {
    /// Produce a payload-free summary for read-side trace views.
    pub fn summary(&self) -> ToolExecutionTraceSummary {
        ToolExecutionTraceSummary::from_trace(self)
    }
}

/// Payload-free summary for one [`ToolExecutionTrace`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolExecutionTraceSummary {
    pub call_id: String,
    pub tool_id: ToolId,
    pub status: ToolCallStatus,
    pub approval_state: ApprovalState,
    pub event_count: usize,
    pub terminal_event_count: usize,
    pub progress_event_count: usize,
    pub warning_event_count: usize,
    pub artifact_event_count: usize,
    pub memory_event_count: usize,
    pub result_ok: bool,
    pub result_has_output: bool,
    pub result_has_error: bool,
    pub artifact_ref_count: usize,
    pub memory_ref_count: usize,
    pub has_lock_scope: bool,
    pub queued_ms: u64,
    pub run_ms: u64,
    pub validation_ms: u64,
    pub approval_ms: Option<u64>,
    pub terminal_event_matches_result: bool,
}

impl ToolExecutionTraceSummary {
    /// Summarize one trace without exposing arguments, outputs, errors, or event
    /// payloads.
    pub fn from_trace(trace: &ToolExecutionTrace) -> Self {
        let mut summary = Self {
            call_id: trace.record.call_id.clone(),
            tool_id: trace.record.tool_id.clone(),
            status: trace.record.status,
            approval_state: trace.record.approval_state,
            event_count: trace.events.len(),
            terminal_event_count: 0,
            progress_event_count: 0,
            warning_event_count: 0,
            artifact_event_count: 0,
            memory_event_count: 0,
            result_ok: trace.result.ok,
            result_has_output: trace.result.output.is_some(),
            result_has_error: trace.result.error.is_some(),
            artifact_ref_count: trace.result.artifact_refs.len(),
            memory_ref_count: trace.result.memory_refs.len(),
            has_lock_scope: trace.record.lock_scope.is_some(),
            queued_ms: trace.record.metrics.queued_ms,
            run_ms: trace.record.metrics.run_ms,
            validation_ms: trace.record.metrics.validation_ms,
            approval_ms: trace.record.metrics.approval_ms,
            terminal_event_matches_result: trace
                .events
                .iter()
                .rev()
                .find(|event| event.kind.is_terminal())
                .is_some_and(|event| event.terminal_matches_result(&trace.result)),
        };

        for event in &trace.events {
            if event.kind.is_terminal() {
                summary.terminal_event_count += 1;
            }
            match event.kind {
                ToolEventKind::Progress => summary.progress_event_count += 1,
                ToolEventKind::Warning => summary.warning_event_count += 1,
                ToolEventKind::Artifact => summary.artifact_event_count += 1,
                ToolEventKind::Memory => summary.memory_event_count += 1,
                ToolEventKind::Started
                | ToolEventKind::Output
                | ToolEventKind::Completed
                | ToolEventKind::Failed
                | ToolEventKind::Cancelled => {}
            }
        }

        summary
    }

    pub fn is_terminal(&self) -> bool {
        !self.status.is_active()
    }

    pub fn succeeded(&self) -> bool {
        self.status == ToolCallStatus::Completed && self.result_ok
    }

    pub fn emitted_references(&self) -> bool {
        self.artifact_ref_count > 0 || self.memory_ref_count > 0
    }

    pub fn requires_follow_up(&self) -> bool {
        self.status.is_active() || self.result_has_error || !self.terminal_event_matches_result
    }
}

/// Append-only read model for D18D tool execution history.
///
/// The in-process runtime returns a [`ToolExecutionTrace`] for each invocation.
/// Durable hosts can persist those pieces in storage-backed logs; tests and
/// small hosts can use this journal to keep the same request, lifecycle record,
/// event stream, and terminal result together without inventing a separate
/// query shape.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolExecutionJournal {
    requests: Vec<ToolInvocationRequest>,
    records: Vec<ToolCallRecord>,
    events: Vec<ToolEvent>,
    results: Vec<ToolResult>,
    audit_records: Vec<ToolAuditRecord>,
}

impl ToolExecutionJournal {
    /// Create an empty journal.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return whether the journal has no recorded invocations.
    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
            && self.records.is_empty()
            && self.events.is_empty()
            && self.results.is_empty()
            && self.audit_records.is_empty()
    }

    /// Return the number of recorded invocation requests.
    pub fn len(&self) -> usize {
        self.requests.len()
    }

    /// Return immutable recorded invocation requests.
    pub fn invocation_requests(&self) -> &[ToolInvocationRequest] {
        &self.requests
    }

    /// Return immutable call lifecycle records.
    pub fn call_records(&self) -> &[ToolCallRecord] {
        &self.records
    }

    /// Return immutable execution events.
    pub fn events(&self) -> &[ToolEvent] {
        &self.events
    }

    /// Return immutable terminal results.
    pub fn results(&self) -> &[ToolResult] {
        &self.results
    }

    /// Return immutable payload-free audit records.
    pub fn audit_records(&self) -> &[ToolAuditRecord] {
        &self.audit_records
    }

    /// Append one invocation request and its canonical execution trace.
    pub fn record_trace(&mut self, request: ToolInvocationRequest, trace: ToolExecutionTrace) {
        let audit_record = ToolAuditRecord::from_trace(&request, &trace);
        self.requests.push(request);
        self.records.push(trace.record);
        self.events.extend(trace.events);
        self.results.push(trace.result);
        self.audit_records.push(audit_record);
    }

    /// Query recorded invocation requests using the storage-neutral D18D query.
    pub fn query_invocation_requests(
        &self,
        query: &ToolInvocationQuery,
    ) -> Vec<&ToolInvocationRequest> {
        query_tool_invocation_requests(self.requests.iter(), query)
    }

    /// Query recorded call lifecycle records using the storage-neutral D18D query.
    pub fn query_call_records(&self, query: &ToolCallRecordQuery) -> Vec<&ToolCallRecord> {
        query_tool_call_records(self.records.iter(), query)
    }

    /// Query recorded execution events using the storage-neutral D18D query.
    pub fn query_events(&self, query: &ToolEventQuery) -> Vec<&ToolEvent> {
        query_tool_events(self.events.iter(), query)
    }

    /// Query recorded terminal results using the storage-neutral D18D query.
    pub fn query_results(&self, query: &ToolResultQuery) -> Vec<&ToolResult> {
        query_tool_results(self.results.iter(), query)
    }

    /// Query payload-free audit records using the storage-neutral D18D query.
    pub fn query_audit_records(&self, query: &ToolAuditRecordQuery) -> Vec<&ToolAuditRecord> {
        query_tool_audit_records(self.audit_records.iter(), query)
    }

    /// Produce payload-free runtime health coverage for the journal.
    pub fn health_summary(&self) -> ToolExecutionJournalHealthSummary {
        ToolExecutionJournalHealthSummary::from_journal(self)
    }

    /// Produce count-only read-side coverage for the journal.
    pub fn summary(&self) -> ToolExecutionJournalSummary {
        ToolExecutionJournalSummary::from_journal(self)
    }
}

/// Count-only summary for a [`ToolExecutionJournal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolExecutionJournalSummary {
    pub invocation_count: usize,
    pub call_record_count: usize,
    pub event_count: usize,
    pub terminal_result_count: usize,
    pub completed_count: usize,
    pub failed_count: usize,
    pub awaiting_approval_count: usize,
    pub cancelled_count: usize,
}

impl ToolExecutionJournalSummary {
    /// Summarize journal contents without exposing arguments, outputs, or event
    /// payloads.
    pub fn from_journal(journal: &ToolExecutionJournal) -> Self {
        let mut summary = Self {
            invocation_count: journal.requests.len(),
            call_record_count: journal.records.len(),
            event_count: journal.events.len(),
            terminal_result_count: journal.results.len(),
            completed_count: 0,
            failed_count: 0,
            awaiting_approval_count: 0,
            cancelled_count: 0,
        };

        for record in &journal.records {
            match record.status {
                ToolCallStatus::Completed => summary.completed_count += 1,
                ToolCallStatus::Failed => summary.failed_count += 1,
                ToolCallStatus::AwaitingApproval => summary.awaiting_approval_count += 1,
                ToolCallStatus::Cancelled => summary.cancelled_count += 1,
                ToolCallStatus::Queued | ToolCallStatus::Validating | ToolCallStatus::Running => {}
            }
        }

        summary
    }
}

/// Payload-free health summary for a [`ToolExecutionJournal`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolExecutionJournalHealthSummary {
    pub invocation_count: usize,
    pub call_record_count: usize,
    pub event_count: usize,
    pub terminal_result_count: usize,
    pub active_call_count: usize,
    pub terminal_call_count: usize,
    pub completed_count: usize,
    pub failed_count: usize,
    pub awaiting_approval_count: usize,
    pub approval_not_required_count: usize,
    pub approval_pending_count: usize,
    pub approval_granted_count: usize,
    pub approval_denied_count: usize,
    pub approval_expired_count: usize,
    pub approval_explicit_consent_count: usize,
    pub approval_biometric_count: usize,
    pub approval_hardware_key_count: usize,
    pub terminal_event_count: usize,
    pub terminal_event_mismatch_count: usize,
    pub results_without_terminal_event_count: usize,
    pub results_with_output_count: usize,
    pub results_with_error_count: usize,
    pub results_with_artifact_refs_count: usize,
    pub results_with_memory_refs_count: usize,
}

impl ToolExecutionJournalHealthSummary {
    /// Summarize journal health without exposing invocation arguments, event
    /// payloads, result output, or error details.
    pub fn from_journal(journal: &ToolExecutionJournal) -> Self {
        let mut summary = Self {
            invocation_count: journal.requests.len(),
            call_record_count: journal.records.len(),
            event_count: journal.events.len(),
            terminal_result_count: journal.results.len(),
            ..Self::default()
        };

        for record in &journal.records {
            if record.status.is_active() {
                summary.active_call_count += 1;
            } else {
                summary.terminal_call_count += 1;
            }
            match record.status {
                ToolCallStatus::Completed => summary.completed_count += 1,
                ToolCallStatus::Failed => summary.failed_count += 1,
                ToolCallStatus::AwaitingApproval => summary.awaiting_approval_count += 1,
                ToolCallStatus::Cancelled => {}
                ToolCallStatus::Queued | ToolCallStatus::Validating | ToolCallStatus::Running => {}
            }
            match record.approval_state {
                ApprovalState::NotRequired => summary.approval_not_required_count += 1,
                ApprovalState::Pending => summary.approval_pending_count += 1,
                ApprovalState::Granted => summary.approval_granted_count += 1,
                ApprovalState::Denied => summary.approval_denied_count += 1,
                ApprovalState::Expired => summary.approval_expired_count += 1,
            }
            match record.approval_assurance {
                Some(ApprovalAssurance::ExplicitConsent) => {
                    summary.approval_explicit_consent_count += 1
                }
                Some(ApprovalAssurance::Biometric) => summary.approval_biometric_count += 1,
                Some(ApprovalAssurance::HardwareKey) => summary.approval_hardware_key_count += 1,
                None => {}
            }
        }

        for event in &journal.events {
            if event.kind.is_terminal() {
                summary.terminal_event_count += 1;
                let terminal_matches_result = journal
                    .results
                    .iter()
                    .find(|result| result.call_id == event.call_id)
                    .is_some_and(|result| event.terminal_matches_result(result));
                if !terminal_matches_result {
                    summary.terminal_event_mismatch_count += 1;
                }
            }
        }

        for result in &journal.results {
            if result.output.is_some() {
                summary.results_with_output_count += 1;
            }
            if result.error.is_some() {
                summary.results_with_error_count += 1;
            }
            if !result.artifact_refs.is_empty() {
                summary.results_with_artifact_refs_count += 1;
            }
            if !result.memory_refs.is_empty() {
                summary.results_with_memory_refs_count += 1;
            }
            let has_matching_terminal_event = journal.events.iter().any(|event| {
                event.kind.is_terminal()
                    && event.call_id == result.call_id
                    && event.terminal_matches_result(result)
            });
            if !has_matching_terminal_event {
                summary.results_without_terminal_event_count += 1;
            }
        }

        summary
    }

    pub fn is_empty(&self) -> bool {
        self.invocation_count == 0
            && self.call_record_count == 0
            && self.event_count == 0
            && self.terminal_result_count == 0
    }

    pub fn has_active_calls(&self) -> bool {
        self.active_call_count > 0
    }

    pub fn has_failures(&self) -> bool {
        self.failed_count > 0 || self.results_with_error_count > 0
    }

    pub fn has_approval_work(&self) -> bool {
        self.awaiting_approval_count > 0 || self.approval_pending_count > 0
    }

    pub fn has_terminal_event_gaps(&self) -> bool {
        self.terminal_event_mismatch_count > 0 || self.results_without_terminal_event_count > 0
    }

    pub fn emitted_references(&self) -> bool {
        self.results_with_artifact_refs_count > 0 || self.results_with_memory_refs_count > 0
    }

    pub fn requires_follow_up(&self) -> bool {
        self.has_active_calls()
            || self.has_failures()
            || self.has_approval_work()
            || self.approval_denied_count > 0
            || self.approval_expired_count > 0
            || self.has_terminal_event_gaps()
    }
}

/// Deterministic in-memory runtime for tests, built-ins, and small hosts.
pub struct InMemoryToolRuntime {
    registry: InMemoryToolRegistry,
    handlers: BTreeMap<ToolId, Box<dyn ToolHandler>>,
    policy: Box<dyn ToolPolicyEngine>,
    agent_surface: bool,
}

impl Default for InMemoryToolRuntime {
    fn default() -> Self {
        Self {
            registry: InMemoryToolRegistry::new(),
            handlers: BTreeMap::new(),
            policy: Box::new(AllowAllToolPolicy),
            agent_surface: false,
        }
    }
}

impl InMemoryToolRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_policy<P>(policy: P) -> Self
    where
        P: ToolPolicyEngine + 'static,
    {
        Self {
            registry: InMemoryToolRegistry::new(),
            handlers: BTreeMap::new(),
            policy: Box::new(policy),
            agent_surface: false,
        }
    }

    /// Mark this runtime as a V1 agent surface, enabling the D18S S-I7 output
    /// check.
    ///
    /// Scoped by RUNTIME rather than by a per-tool exemption list, because the
    /// exemption is a property of who is looking rather than of the tool. The
    /// smart-home audit and access-review readers exist to report on
    /// principals and must keep doing so; they simply cannot be registered
    /// into a `HostProfileRuntime`, since `check_registration` refuses a tool
    /// that names a peer in its schema. So "is this an agent surface" is
    /// answerable here and a per-tool list would have to be maintained
    /// forever.
    /// A CONSTRUCTOR rather than a `self`-consuming modifier, and that is the
    /// point. While this was `as_agent_surface(mut self) -> Self`, the input
    /// refusal in `register_handler` held only if the flag was set first:
    /// `new()`, register a peer-naming tool, *then* mark it, and you had an
    /// agent surface still holding the tool -- exactly the state the refusal
    /// exists to prevent. Every call site happened to construct-then-mark, so
    /// nothing was broken, but the type permitted the wrong order and the
    /// guarantee was documented as if it did not.
    ///
    /// A runtime that begins its life as an agent surface cannot be in that
    /// state, so the ordering hazard is gone rather than merely unused.
    #[must_use]
    pub fn agent_surface() -> Self {
        Self {
            agent_surface: true,
            ..Self::default()
        }
    }

    pub fn set_policy<P>(&mut self, policy: P)
    where
        P: ToolPolicyEngine + 'static,
    {
        self.policy = Box::new(policy);
    }

    /// Whether this runtime is a V1 agent surface.
    ///
    /// Exposed so a bulk registrar can pre-flight its catalog against the
    /// same rule instead of discovering the refusal partway through.
    #[must_use]
    pub fn is_agent_surface(&self) -> bool {
        self.agent_surface
    }

    /// Register one definition and its in-process handler.
    ///
    /// On an **agent surface** (see [`InMemoryToolRuntime::agent_surface`])
    /// a definition that names a peer agent is refused here, before the tool
    /// can be held at all.
    ///
    /// The input side has to carry this, not the output walk. The walk runs
    /// *after* the handler returns, so for a reader it merely withholds the
    /// answer -- but for a tool that ACTS it withholds nothing that matters:
    /// the write has already been committed, attributed to whatever peer the
    /// caller named. `smart_home.set_desired_state` is exactly that shape; it
    /// takes a caller-supplied `requested_by` and persists it.
    ///
    /// # What this does NOT establish
    ///
    /// Only positions the schema DECLARES. [`tools_naming_another_agent`]
    /// reports the `named` half of the walk; the `holes` half -- `Any` and
    /// `allow_unknown_fields` positions, see
    /// [`tools_with_unverifiable_schema`] -- is deliberately not refused here,
    /// because `pair_bridge` and `complete_pairing` both carry an `Any`
    /// metadata bag and both are on the shipping model surface. Refusing them
    /// would trade this hole for an outage. (`smart_home.command` was a third
    /// until it declared [`JsonSchema::AnyWithoutIdentity`]; the daemon pins
    /// those two as the only undescribed inputs left there.)
    ///
    /// Those positions are covered only by the value-level check in
    /// `validate_supplied_value`, which uses the NARROWER
    /// `value_key_names_a_peer` vocabulary -- and that vocabulary deliberately
    /// allows `requested_by`, since in an undescribed blob it is usually the
    /// author's own annotation. So a handler that reaches into an `Any` bag
    /// for an identity is NOT covered by either half. Nothing in the shipped
    /// catalog does that today; it is a gap in the control, not in the
    /// catalog.
    pub fn register_handler<H>(
        &mut self,
        definition: ToolDefinition,
        handler: H,
    ) -> Result<(), ToolApiError>
    where
        H: ToolHandler + 'static,
    {
        self.check_registration(&definition)?;
        let tool_id = definition.tool_id.clone();
        self.registry.register(definition)?;
        self.handlers.insert(tool_id, Box::new(handler));
        Ok(())
    }

    /// Decide, without mutating anything, whether `definition` would register.
    ///
    /// Exists so a BULK registrar can pre-flight its whole catalog and refuse
    /// as a unit, rather than wiring tools until one is rejected and leaving a
    /// runtime whose contents depend on catalog order.
    ///
    /// It must stay co-total with [`InMemoryToolRuntime::register_handler`],
    /// which is why that method calls this one instead of repeating the
    /// checks. A pre-flight that tested a SUBSET would report "this catalog
    /// will register" and then half-wire the runtime anyway -- the failure it
    /// was added to prevent, now with a check in front of it saying otherwise.
    /// So this mirrors every rejection `InMemoryToolRegistry::register` can
    /// make -- invalid definition, built-in mismatch, duplicate id -- plus the
    /// agent-surface S-I7 refusal.
    pub fn check_registration(&self, definition: &ToolDefinition) -> Result<(), ToolApiError> {
        if self.agent_surface {
            let named = tools_naming_another_agent(std::slice::from_ref(definition));
            if let Some((tool_id, positions)) = named.into_iter().next() {
                return Err(ToolApiError::ToolNamesAnotherAgent { tool_id, positions });
            }
        }
        let report = definition.validate();
        if !report.ok {
            return Err(ToolApiError::InvalidDefinition(report.errors));
        }
        if let Some(canonical) = builtin_tool_definition(&definition.tool_id) {
            if canonical != *definition {
                return Err(ToolApiError::BuiltinDefinitionMismatch(
                    definition.tool_id.clone(),
                ));
            }
        }
        if self.registry.get(&definition.tool_id).is_some() {
            return Err(ToolApiError::DuplicateToolId(definition.tool_id.clone()));
        }
        Ok(())
    }

    /// Fetch a registered definition.
    pub fn get(&self, tool_id: &str) -> Option<&ToolDefinition> {
        self.registry.get(tool_id)
    }

    /// List registered definitions sorted by tool id.
    pub fn list(&self) -> Vec<&ToolDefinition> {
        self.registry.list()
    }

    /// Query registered definitions sorted by tool id.
    pub fn query(&self, query: &ToolCatalogQuery) -> Vec<&ToolDefinition> {
        self.registry.query(query)
    }

    /// Validate request metadata and arguments without invoking the handler.
    pub fn validate(&self, request: &ToolInvocationRequest) -> ToolValidationReport {
        self.registry.validate_call(request)
    }

    /// Invoke a tool and return only the terminal result.
    pub fn invoke(&self, request: &ToolInvocationRequest) -> ToolResult {
        self.invoke_with_events(request).result
    }

    /// Invoke a tool with an explicit approval grant and return only the result.
    pub fn invoke_with_approval(
        &self,
        request: &ToolInvocationRequest,
        approval_grant: &ToolApprovalGrant,
    ) -> ToolResult {
        self.invoke_with_events_with_approval(request, approval_grant)
            .result
    }

    /// Invoke a tool and return the canonical event stream plus call record.
    pub fn invoke_with_events(&self, request: &ToolInvocationRequest) -> ToolExecutionTrace {
        self.invoke_with_events_inner(request, None)
    }

    /// Invoke a tool with an explicit approval grant and return the full trace.
    pub fn invoke_with_events_with_approval(
        &self,
        request: &ToolInvocationRequest,
        approval_grant: &ToolApprovalGrant,
    ) -> ToolExecutionTrace {
        self.invoke_with_events_inner(request, Some(approval_grant))
    }

    fn invoke_with_events_inner(
        &self,
        request: &ToolInvocationRequest,
        approval_grant: Option<&ToolApprovalGrant>,
    ) -> ToolExecutionTrace {
        let definition = self.registry.get(&request.tool_id);
        let mut record = ToolCallRecord::new(request, definition);
        record.status = ToolCallStatus::Validating;

        let validation = self.registry.validate_call(request);
        if !validation.ok {
            let result = ToolResult::failed(
                request.call_id.clone(),
                ToolCallError {
                    kind: ToolErrorKind::ToolValidationError,
                    message: "tool invocation failed validation".to_string(),
                    details: validation_errors_to_json(&validation.errors),
                },
            );
            record.status = ToolCallStatus::Failed;
            record.completed_at = Some(request.requested_at);
            return trace_with_terminal(record, request, Vec::new(), result);
        }

        let Some(definition) = self.registry.get(&request.tool_id) else {
            let result = ToolResult::failed(
                request.call_id.clone(),
                ToolCallError::new(ToolErrorKind::ToolNotFound, "tool is not registered"),
            );
            record.status = ToolCallStatus::Failed;
            record.completed_at = Some(request.requested_at);
            return trace_with_terminal(record, request, Vec::new(), result);
        };

        let policy_decision = self.policy.decide(definition, request);
        match policy_decision.outcome {
            ToolPolicyOutcome::Allowed => {
                record.approval_state = ApprovalState::NotRequired;
            }
            ToolPolicyOutcome::Denied { error_kind } => {
                let result = ToolResult::failed(
                    request.call_id.clone(),
                    ToolCallError {
                        kind: error_kind,
                        message: policy_decision.message,
                        details: policy_decision.details,
                    },
                );
                record.status = ToolCallStatus::Failed;
                record.approval_state = ApprovalState::Denied;
                record.completed_at = Some(request.requested_at);
                return trace_with_terminal(record, request, Vec::new(), result);
            }
            ToolPolicyOutcome::RequiresApproval => {
                let challenge = ToolApprovalChallenge::for_invocation(definition, request);
                if let Some(approval_grant) = approval_grant {
                    match validate_approval_grant(approval_grant, request, definition, &challenge) {
                        Ok(()) => {
                            record.approval_state = ApprovalState::Granted;
                            record.approval_assurance = Some(approval_grant.assurance);
                        }
                        Err((approval_state, error)) => {
                            let result = ToolResult::failed(request.call_id.clone(), error);
                            record.status = ToolCallStatus::Failed;
                            record.approval_state = approval_state;
                            record.completed_at = Some(request.requested_at);
                            return trace_with_terminal(record, request, Vec::new(), result);
                        }
                    }
                } else {
                    let result = ToolResult::failed(
                        request.call_id.clone(),
                        ToolCallError {
                            kind: ToolErrorKind::ToolApprovalRequired,
                            message: policy_decision.message,
                            details: challenge.details(),
                        },
                    );
                    record.status = ToolCallStatus::AwaitingApproval;
                    record.approval_state = ApprovalState::Pending;
                    record.completed_at = Some(request.requested_at);
                    return trace_with_terminal(record, request, Vec::new(), result);
                }
            }
        }

        let Some(handler) = self.handlers.get(&request.tool_id) else {
            let result = ToolResult::failed(
                request.call_id.clone(),
                ToolCallError::new(
                    ToolErrorKind::ToolNotFound,
                    "tool handler is not registered",
                ),
            );
            record.status = ToolCallStatus::Failed;
            record.completed_at = Some(request.requested_at);
            return trace_with_terminal(record, request, Vec::new(), result);
        };

        record.status = ToolCallStatus::Running;
        record.started_at = Some(request.requested_at);
        let context = ToolExecutionContext::from_request(request);
        if context.cancellation_token.is_cancelled() {
            let result = ToolResult::failed(
                request.call_id.clone(),
                ToolCallError::new(ToolErrorKind::ToolCancelled, "tool call was cancelled"),
            );
            record.status = ToolCallStatus::Cancelled;
            record.completed_at = Some(request.requested_at);
            return trace_with_terminal(record, request, started_event(request), result);
        }

        match handler.invoke(request.arguments.clone(), context) {
            Ok(output) if output.events.iter().any(|event| event.kind.is_terminal()) => {
                let result = ToolResult::failed(
                    request.call_id.clone(),
                    ToolCallError::new(
                        ToolErrorKind::ToolExecutionError,
                        "handlers must not emit terminal events directly",
                    ),
                );
                record.status = ToolCallStatus::Failed;
                record.completed_at = Some(request.requested_at);
                trace_with_terminal(record, request, started_event(request), result)
            }
            Ok(output) => {
                // Validate BEFORE building the handler's events into the
                // stream. Assembling them first and publishing them on the
                // rejection path would mean the runtime declares a call invalid
                // and forwards that call's side effects anyway -- a handler
                // whose output was refused could still say anything it liked to
                // every event sink.
                // On an agent surface the output is walked for peer
                // identities too, closing S-I7's FIRST clause -- the agent's
                // view contains no agent identity.
                //
                // The registration gate covers tools that DECLARE a peer,
                // which is precisely not the hole case: an `Any` output
                // declares nothing, so `context.read_entries` could return
                // `{"entries": [{"agent_id": "peer-7"}]}` unchallenged while
                // passing every schema check.
                //
                // An ABSENT output schema is treated as `Any`, because it
                // describes exactly as much. Without that, `output_schema:
                // None` is a one-field opt-out of this control -- and
                // `check_registration` pins canonical definitions for BUILT-IN
                // ids only, so a host-local tool could register schemaless and
                // return anything.
                let output_validation = match (&definition.output_schema, self.agent_surface) {
                    (Some(schema), true) => Some(schema.validate_supplied_value(&output.output)),
                    (Some(schema), false) => Some(schema.validate_value(&output.output)),
                    (None, true) => {
                        let mut errors = Vec::new();
                        reject_agent_identity_keys(&output.output, "$", &mut errors);
                        (!errors.is_empty()).then(|| {
                            let mut report = ToolValidationReport::empty();
                            report.ok = false;
                            report.errors = errors;
                            report
                        })
                    }
                    (None, false) => None,
                };
                if let Some(output_validation) = output_validation {
                    if !output_validation.ok {
                        let result = ToolResult::failed(
                            request.call_id.clone(),
                            ToolCallError {
                                kind: ToolErrorKind::ToolValidationError,
                                message: "tool handler output failed validation".to_string(),
                                details: validation_errors_to_json(&output_validation.errors),
                            },
                        );
                        record.status = ToolCallStatus::Failed;
                        record.completed_at = Some(request.requested_at);
                        // Only the runtime's framing events. The started event
                        // carries a Null payload and describes the call alone;
                        // the terminal event does describe the result, and is
                        // kept because a caller has to learn the failure -- but
                        // its payload is bounded to the error kind and the
                        // runtime's own static message, with `details` withheld
                        // from the broadcast (see `terminal_payload`).
                        return trace_with_terminal(
                            record,
                            request,
                            started_event(request),
                            result,
                        );
                    }
                }

                let mut events = started_event(request);
                events.extend(handler_events(request, output.events, events.len() as u64));

                let mut result = ToolResult::completed(request.call_id.clone(), output.output);
                result.artifact_refs = output.artifact_refs;
                result.memory_refs = output.memory_refs;
                record.status = ToolCallStatus::Completed;
                record.completed_at = Some(request.requested_at);
                trace_with_terminal(record, request, events, result)
            }
            Err(error) => {
                let status = if error.kind == ToolErrorKind::ToolCancelled {
                    ToolCallStatus::Cancelled
                } else {
                    ToolCallStatus::Failed
                };
                let result = ToolResult::failed(request.call_id.clone(), error);
                record.status = status;
                record.completed_at = Some(request.requested_at);
                trace_with_terminal(record, request, started_event(request), result)
            }
        }
    }
}

fn validate_approval_grant(
    grant: &ToolApprovalGrant,
    request: &ToolInvocationRequest,
    definition: &ToolDefinition,
    challenge: &ToolApprovalChallenge,
) -> Result<(), (ApprovalState, ToolCallError)> {
    if grant.call_id != request.call_id {
        return Err((
            ApprovalState::Denied,
            approval_error(
                "approval grant call_id does not match invocation",
                grant_details(grant),
            ),
        ));
    }
    if grant.tool_id != request.tool_id {
        return Err((
            ApprovalState::Denied,
            approval_error(
                "approval grant tool_id does not match invocation",
                grant_details(grant),
            ),
        ));
    }
    if grant.granted_by.trim().is_empty() {
        return Err((
            ApprovalState::Denied,
            approval_error("approval grant is missing granted_by", grant_details(grant)),
        ));
    }
    let required_assurance = ApprovalAssurance::required_for(definition.required_tier);
    if grant.assurance < required_assurance {
        return Err((
            ApprovalState::Denied,
            approval_error(
                format!(
                    "approval assurance '{}' is weaker than required '{}'",
                    grant.assurance, required_assurance
                ),
                challenge.details(),
            ),
        ));
    }
    if definition.required_tier >= PrivilegeTier::Tier2
        && grant.challenge_id.as_deref() != Some(challenge.challenge_id.as_str())
    {
        return Err((
            ApprovalState::Denied,
            approval_error(
                "Tier 2+ approval grant is not bound to the active challenge",
                challenge.details(),
            ),
        ));
    }
    if grant
        .challenge_id
        .as_deref()
        .is_some_and(|challenge_id| challenge_id != challenge.challenge_id)
    {
        return Err((
            ApprovalState::Denied,
            approval_error(
                "approval grant challenge_id does not match invocation",
                challenge.details(),
            ),
        ));
    }
    if grant
        .expires_at
        .is_some_and(|expires_at| expires_at < request.requested_at)
    {
        return Err((
            ApprovalState::Expired,
            approval_error("approval grant has expired", grant_details(grant)),
        ));
    }

    Ok(())
}

fn approval_error(message: impl Into<String>, details: JsonValue) -> ToolCallError {
    ToolCallError {
        kind: ToolErrorKind::ToolApprovalDenied,
        message: message.into(),
        details,
    }
}

fn grant_details(grant: &ToolApprovalGrant) -> JsonValue {
    let mut fields = vec![
        (
            "call_id".to_string(),
            JsonValue::String(grant.call_id.clone()),
        ),
        (
            "tool_id".to_string(),
            JsonValue::String(grant.tool_id.clone()),
        ),
        (
            "granted_by".to_string(),
            JsonValue::String(grant.granted_by.clone()),
        ),
        (
            "granted_at".to_string(),
            JsonValue::Number(JsonNumber::Integer(grant.granted_at as i64)),
        ),
        (
            "assurance".to_string(),
            JsonValue::String(grant.assurance.as_str().to_string()),
        ),
    ];
    if let Some(challenge_id) = &grant.challenge_id {
        fields.push((
            "challenge_id".to_string(),
            JsonValue::String(challenge_id.clone()),
        ));
    }
    if let Some(expires_at) = grant.expires_at {
        fields.push((
            "expires_at".to_string(),
            JsonValue::Number(JsonNumber::Integer(expires_at as i64)),
        ));
    }
    JsonValue::Object(fields)
}

fn started_event(request: &ToolInvocationRequest) -> Vec<ToolEvent> {
    vec![ToolEvent {
        call_id: request.call_id.clone(),
        sequence: 0,
        at: request.requested_at,
        kind: ToolEventKind::Started,
        payload: JsonValue::Null,
    }]
}

fn handler_events(
    request: &ToolInvocationRequest,
    events: Vec<ToolHandlerEvent>,
    sequence_start: u64,
) -> Vec<ToolEvent> {
    events
        .into_iter()
        .enumerate()
        .map(|(index, event)| ToolEvent {
            call_id: request.call_id.clone(),
            sequence: sequence_start + index as u64,
            at: request.requested_at,
            kind: event.kind,
            payload: event.payload,
        })
        .collect()
}

fn trace_with_terminal(
    mut record: ToolCallRecord,
    request: &ToolInvocationRequest,
    mut events: Vec<ToolEvent>,
    result: ToolResult,
) -> ToolExecutionTrace {
    record.metrics = result.metrics;
    events.push(ToolEvent {
        call_id: request.call_id.clone(),
        sequence: events.len() as u64,
        at: request.requested_at,
        kind: terminal_kind(&result),
        payload: terminal_payload(&result),
    });
    ToolExecutionTrace {
        record,
        events,
        result,
    }
}

fn terminal_kind(result: &ToolResult) -> ToolEventKind {
    if result.ok {
        ToolEventKind::Completed
    } else if result
        .error
        .as_ref()
        .is_some_and(|error| error.kind == ToolErrorKind::ToolCancelled)
    {
        ToolEventKind::Cancelled
    } else {
        ToolEventKind::Failed
    }
}

fn terminal_payload(result: &ToolResult) -> JsonValue {
    if let Some(output) = &result.output {
        output.clone()
    } else if let Some(error) = &result.error {
        JsonValue::Object(vec![
            (
                "kind".to_string(),
                JsonValue::String(error.kind.as_str().to_string()),
            ),
            (
                "message".to_string(),
                JsonValue::String(error.message.clone()),
            ),
            // `details` is deliberately absent.
            //
            // It is a structured diagnostic for the immediate caller, and it
            // reaches them intact on `ToolResult`. The event stream is a
            // broadcast: `ToolExecutionJournal::record_trace` fans it out to
            // every sink and makes it queryable.
            //
            // The distinction matters because `details` can carry strings the
            // *handler* chose. On an output-validation failure it holds one
            // `path` per offending field, and those paths are built from the
            // handler's own output object -- so a handler whose output the
            // runtime just refused could still broadcast arbitrary text, one
            // string per unknown field, by naming its fields carefully. That is
            // the same covert channel this crate closed for handler events,
            // reached through a different field.
            //
            // `message` is a different matter and is deliberately still here.
            // On the handler-error path it is whatever the handler chose, and
            // it has to be: some description of the failure must reach the
            // caller. Bounding it is the binding's job -- D18D 7.1 V2 requires
            // a closed set of `&'static str` for exactly this reason -- not
            // something the runtime can do without discarding every error
            // message in the system.
        ])
    } else {
        JsonValue::Null
    }
}

fn validation_errors_to_json(errors: &[ToolValidationIssue]) -> JsonValue {
    JsonValue::Array(
        errors
            .iter()
            .map(|error| {
                JsonValue::Object(vec![
                    ("path".to_string(), JsonValue::String(error.path.clone())),
                    (
                        "message".to_string(),
                        JsonValue::String(error.message.clone()),
                    ),
                ])
            })
            .collect(),
    )
}

// ============================================================================
// Validation reports and crate errors
// ============================================================================

/// One validation issue with a stable path and human-readable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolValidationIssue {
    pub path: String,
    pub message: String,
}

/// Result of validating a definition or invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolValidationReport {
    pub ok: bool,
    pub normalized_arguments: Option<JsonValue>,
    pub errors: Vec<ToolValidationIssue>,
    pub warnings: Vec<ToolValidationIssue>,
}

impl ToolValidationReport {
    pub fn empty() -> Self {
        Self {
            ok: true,
            normalized_arguments: None,
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn ok(normalized_arguments: JsonValue) -> Self {
        Self {
            ok: true,
            normalized_arguments: Some(normalized_arguments),
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

/// Errors raised by registry-level operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolApiError {
    InvalidToolId(String),
    DuplicateToolId(String),
    UnknownTool(String),
    InvalidDefinition(Vec<ToolValidationIssue>),
    /// A definition was registered under a built-in tool id but differs from
    /// the catalog entry for that id. See D18D, "Built-in definitions are
    /// canonical".
    BuiltinDefinitionMismatch(String),
    /// A definition naming a peer agent was offered to an **agent-surface**
    /// runtime. See D18S S-I7: the agent's view contains no agent identity and
    /// the agent cannot supply one.
    ///
    /// Carries the schema positions that name the peer, so the refusal names
    /// the field rather than only the tool.
    ToolNamesAnotherAgent {
        tool_id: String,
        positions: Vec<String>,
    },
}

impl Display for ToolApiError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToolId(tool_id) => write!(f, "invalid tool id '{tool_id}'"),
            Self::DuplicateToolId(tool_id) => write!(f, "duplicate tool id '{tool_id}'"),
            Self::UnknownTool(tool_id) => write!(f, "unknown tool '{tool_id}'"),
            Self::BuiltinDefinitionMismatch(tool_id) => write!(
                f,
                "definition for built-in tool '{tool_id}' does not match the catalog"
            ),
            Self::InvalidDefinition(issues) => {
                write!(f, "invalid tool definition with {} issue(s)", issues.len())
            }
            Self::ToolNamesAnotherAgent { tool_id, positions } => write!(
                f,
                "tool '{tool_id}' names another agent at {} and cannot be \
                 registered on an agent surface",
                positions.join(", ")
            ),
        }
    }
}

impl Error for ToolApiError {}

/// Validate a D18D dotted tool identifier.
pub fn validate_tool_id(tool_id: &str) -> Result<(), ToolApiError> {
    if tool_id.is_empty() {
        return Err(ToolApiError::InvalidToolId(tool_id.to_string()));
    }

    for segment in tool_id.split('.') {
        if segment.is_empty() {
            return Err(ToolApiError::InvalidToolId(tool_id.to_string()));
        }
        let mut chars = segment.chars();
        let Some(first) = chars.next() else {
            return Err(ToolApiError::InvalidToolId(tool_id.to_string()));
        };
        if !first.is_ascii_lowercase() {
            return Err(ToolApiError::InvalidToolId(tool_id.to_string()));
        }
        if chars.any(|ch| !(ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')) {
            return Err(ToolApiError::InvalidToolId(tool_id.to_string()));
        }
    }

    Ok(())
}

fn validate_non_empty(path: impl Into<String>, value: &str, errors: &mut Vec<ToolValidationIssue>) {
    if value.trim().is_empty() {
        errors.push(issue(path, "value cannot be empty"));
    }
}

fn validate_optional_id(
    path: &'static str,
    value: &Option<String>,
    errors: &mut Vec<ToolValidationIssue>,
) {
    if let Some(value) = value {
        validate_non_empty(path, value, errors);
    }
}

fn validate_labels(path: &str, values: &[String], errors: &mut Vec<ToolValidationIssue>) {
    for (index, value) in values.iter().enumerate() {
        validate_non_empty(format!("{path}[{index}]"), value, errors);
        if value.contains(char::is_whitespace) {
            errors.push(issue(
                format!("{path}[{index}]"),
                "label cannot contain whitespace",
            ));
        }
    }
}

fn validate_schema_key(path: &str, value: &str, errors: &mut Vec<ToolValidationIssue>) {
    if value.is_empty() {
        errors.push(issue(path, "schema key cannot be empty"));
    }
    if value.contains('.') {
        errors.push(issue(path, "schema key cannot contain dots"));
    }
    // D18S S-I7, P1.16: the identity checks match property NAMES, so a name
    // must be one they can read. `аgent_id` with a Cyrillic `а` normalizes to
    // a string no vocabulary lists, and would otherwise register on an agent
    // surface as a peer-naming field nobody checked. ASCII only: no shipped
    // definition needs more, and a schema key is an identifier, not prose.
    if key_is_confusable(value) {
        errors.push(issue(path, "schema key must be ASCII"));
    }
}

fn push_id_issue(
    errors: &mut Vec<ToolValidationIssue>,
    path: impl Into<String>,
    result: &Result<(), ToolApiError>,
) {
    if result.is_err() {
        errors.push(issue(path, "invalid dotted tool id"));
    }
}

fn issue(path: impl Into<String>, message: impl Into<String>) -> ToolValidationIssue {
    ToolValidationIssue {
        path: path.into(),
        message: message.into(),
    }
}

fn type_issue(path: &str, expected: &str, value: &JsonValue) -> ToolValidationIssue {
    issue(
        path,
        format!("expected {expected}, got {}", json_type_name(value)),
    )
}

fn json_type_name(value: &JsonValue) -> &'static str {
    match value {
        JsonValue::Object(_) => "object",
        JsonValue::Array(_) => "array",
        JsonValue::String(_) => "string",
        JsonValue::Number(JsonNumber::Integer(_)) => "integer",
        JsonValue::Number(JsonNumber::UInteger(_)) => "integer",
        JsonValue::Number(JsonNumber::Float(_)) => "number",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Null => "null",
    }
}

fn json_schema_type(type_name: &str) -> JsonValue {
    JsonValue::Object(vec![(
        "type".to_string(),
        JsonValue::String(type_name.to_string()),
    )])
}

#[cfg(test)]
mod tests {

    /// A tool that names a peer in its input, and its peerless twin.
    ///
    /// `side_effects: Write` is deliberate: the write case is the one the
    /// output walk cannot protect, because the handler commits before the
    /// walk ever sees a result.
    fn peer_naming_definition(tool_id: &str, name_a_peer: bool) -> ToolDefinition {
        let mut properties = vec![SchemaProperty::new("entity_id", JsonSchema::String)];
        if name_a_peer {
            properties.push(SchemaProperty::new("requested_by", JsonSchema::String));
        }
        ToolDefinition {
            tool_id: tool_id.to_string(),
            display_name: "Set desired state".to_string(),
            description: "Persist a desired entity state".to_string(),
            input_schema: JsonSchema::Object {
                properties,
                required: vec!["entity_id".to_string()],
                allow_unknown_fields: false,
            },
            output_schema: Some(JsonSchema::Object {
                properties: vec![SchemaProperty::new("entity_id", JsonSchema::String)],
                required: vec!["entity_id".to_string()],
                allow_unknown_fields: false,
            }),
            side_effects: ToolSideEffects::Write,
            idempotency: ToolIdempotency::Conditional,
            concurrency: ToolConcurrency::Serialized,
            streaming: ToolStreaming::None,
            required_tier: PrivilegeTier::Tier1,
            required_capabilities: vec!["smart_home.write".to_string()],
            preferred_lock_scope: None,
            timeout_seconds: Some(30),
            tags: vec![],
            stability: ToolStability::Stable,
        }
    }

    #[test]
    fn an_agent_surface_refuses_to_hold_a_tool_that_names_a_peer() {
        // D18S S-I7, input half. The runtime must not be able to HOLD such a
        // tool, because holding it is what lets a handler run -- and a handler
        // that writes has already done the damage by the time the output walk
        // could object.
        let mut runtime = InMemoryToolRuntime::agent_surface();
        let refused = runtime.register_handler(
            peer_naming_definition("smart_home.set_desired_state", true),
            |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
        );
        assert!(
            matches!(
                refused,
                Err(ToolApiError::ToolNamesAnotherAgent { ref tool_id, ref positions })
                    if tool_id == "smart_home.set_desired_state"
                        && positions == &["requested_by".to_string()]
            ),
            "expected a refusal naming requested_by, got {refused:?}"
        );
        assert!(
            runtime.get("smart_home.set_desired_state").is_none(),
            "a refused tool must not remain in the registry"
        );
    }

    /// The twelve names `value_key_names_a_peer` lets through in an
    /// UNDESCRIBED position, because there they are usually the blob's own
    /// annotation rather than a peer reference -- and which the strict
    /// vocabulary has to catch once a tool declares it owns the bag.
    ///
    /// All twelve, with no exceptions: reviewing this split is what turned up
    /// that bare `host` was in neither vocabulary, and it is now in the
    /// strict one.
    const SELF_OR_MACHINE_NAMES: &[&str] = &[
        "agent",
        "agents",
        "host_id",
        "hostname",
        "host",
        "principal",
        "requested_by",
        "requester",
        "started_by",
        "created_by",
        "initiated_by",
        "owned_by",
    ];

    fn bag(key: &str) -> JsonValue {
        obj(vec![(key, text("agent:some-other-peer"))])
    }

    #[test]
    fn a_plain_any_still_admits_the_self_or_machine_names() {
        // The negative control, and the reason `AnyWithoutIdentity` had to be
        // a separate variant rather than a tightening of `Any`. `agent` is a
        // first-class key in this repo's skill-manifest format and
        // `initiated_by` is a label pairing metadata writes about itself --
        // refusing them here would make `skill.install` unable to accept a
        // real manifest.
        for name in SELF_OR_MACHINE_NAMES {
            assert!(
                JsonSchema::Any.validate_supplied_value(&bag(name)).ok,
                "an opaque document must still be allowed to carry `{name}`"
            );
        }
    }

    #[test]
    fn a_declared_identity_free_position_refuses_them() {
        // Same twelve names, opposite verdict, because the tool has said it
        // owns this bag's meaning. There they can only be a peer reference.
        for name in SELF_OR_MACHINE_NAMES {
            let report = JsonSchema::AnyWithoutIdentity.validate_supplied_value(&bag(name));
            assert!(
                !report.ok,
                "a position declared identity-free must refuse `{name}`"
            );
            assert!(
                report
                    .errors
                    .iter()
                    .any(|error| error.path == format!("$.{name}")),
                "the error must name the offending key, got {:?}",
                report.errors
            );
        }
    }

    #[test]
    fn both_variants_agree_on_everything_else() {
        // The declaration must buy S-I7 coverage, not general strictness. A
        // command bag is still arbitrary structure, and a key that names no
        // agent is still fine -- otherwise tools would stop declaring.
        let ordinary = vec![
            obj(vec![(
                "brightness",
                JsonValue::Number(JsonNumber::Integer(80)),
            )]),
            obj(vec![(
                "color",
                obj(vec![
                    ("hue", JsonValue::Number(JsonNumber::Integer(120))),
                    ("saturation", JsonValue::Number(JsonNumber::Integer(50))),
                ]),
            )]),
            JsonValue::Array(vec![text("a"), JsonValue::Bool(true)]),
            text("a bare string"),
            JsonValue::Null,
        ];
        for value in ordinary {
            assert!(
                JsonSchema::Any.validate_supplied_value(&value).ok
                    && JsonSchema::AnyWithoutIdentity
                        .validate_supplied_value(&value)
                        .ok,
                "both variants must accept {value:?}"
            );
        }

        // And both still refuse the names that mean a peer anywhere.
        for name in ["agent_id", "peer_id", "on_behalf_of", "delegate"] {
            assert!(!JsonSchema::Any.validate_supplied_value(&bag(name)).ok);
            assert!(
                !JsonSchema::AnyWithoutIdentity
                    .validate_supplied_value(&bag(name))
                    .ok
            );
        }
    }

    #[test]
    fn a_declared_position_is_refused_nested_and_in_arrays() {
        // A peer buried at `$.color.requested_by` authorizes exactly as much
        // as one at the top, and is easier to miss.
        let nested = obj(vec![(
            "scene",
            obj(vec![("requested_by", text("agent:some-other-peer"))]),
        )]);
        let in_array = JsonValue::Array(vec![obj(vec![("principal", text("agent:peer"))])]);
        for value in [nested, in_array] {
            assert!(
                !JsonSchema::AnyWithoutIdentity
                    .validate_supplied_value(&value)
                    .ok,
                "the walk must recurse: {value:?}"
            );
        }
    }

    #[test]
    fn a_declared_position_is_not_reported_as_a_hole() {
        // A hole is a position where the agent could supply an identity
        // unchallenged. This one is checked -- just by a vocabulary rather
        // than a shape -- so reporting it would drown the real holes.
        let declared = ToolDefinition {
            input_schema: JsonSchema::Object {
                properties: vec![SchemaProperty::new(
                    "arguments",
                    JsonSchema::AnyWithoutIdentity,
                )],
                required: vec![],
                allow_unknown_fields: false,
            },
            ..peer_naming_definition("smart_home.command", false)
        };
        assert!(
            tools_with_unverifiable_schema(std::slice::from_ref(&declared)).is_empty(),
            "a declared identity-free position is not a hole"
        );

        // ...but an undeclared one still is, or the report would stop meaning
        // anything.
        let undeclared = ToolDefinition {
            input_schema: JsonSchema::Object {
                properties: vec![SchemaProperty::new("metadata", JsonSchema::Any)],
                required: vec![],
                allow_unknown_fields: false,
            },
            ..peer_naming_definition("smart_home.pair_bridge", false)
        };
        assert_eq!(
            tools_with_unverifiable_schema(std::slice::from_ref(&undeclared)),
            vec![(
                "smart_home.pair_bridge".to_string(),
                vec!["metadata".to_string()]
            )]
        );
    }

    #[test]
    fn the_refusal_message_names_the_offending_field() {
        // The message is what a host operator reads when a registration is
        // refused. "names another agent" without the position sends them
        // hunting through a schema; the field name ends the search.
        let refused = InMemoryToolRuntime::agent_surface()
            .register_handler(
                peer_naming_definition("smart_home.set_desired_state", true),
                |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
            )
            .expect_err("a peer-naming tool must be refused");
        assert_eq!(
            refused.to_string(),
            "tool 'smart_home.set_desired_state' names another agent at \
             requested_by and cannot be registered on an agent surface"
        );
    }

    #[test]
    fn a_runtime_reports_which_surface_it_is() {
        // `register_all`-style bulk registrars branch on this to pre-flight
        // their catalog, so it has to answer for both constructors.
        assert!(InMemoryToolRuntime::agent_surface().is_agent_surface());
        assert!(!InMemoryToolRuntime::new().is_agent_surface());
    }

    #[test]
    fn a_non_agent_surface_still_holds_the_same_tool() {
        // The refusal is scoped to the agent surface, not to the tool. Audit
        // and access-review callers report on principals by design and must
        // keep working -- scoping this by the tool would break them.
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(
                peer_naming_definition("smart_home.set_desired_state", true),
                |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
            )
            .expect("a non-agent surface serves peer-naming tools");
        assert!(runtime.get("smart_home.set_desired_state").is_some());
    }

    #[test]
    fn an_agent_surface_still_holds_a_tool_that_names_no_peer() {
        // The negative control. Without it, a refusal that rejected
        // everything would pass the two tests above.
        let mut runtime = InMemoryToolRuntime::agent_surface();
        runtime
            .register_handler(
                peer_naming_definition("smart_home.set_desired_state", false),
                |_arguments, _context| Ok(ToolHandlerOutput::new(JsonValue::Null)),
            )
            .expect("a peerless tool must still register on an agent surface");
        assert!(runtime.get("smart_home.set_desired_state").is_some());
    }

    fn obj(fields: Vec<(&str, JsonValue)>) -> JsonValue {
        JsonValue::Object(
            fields
                .into_iter()
                .map(|(name, value)| (name.to_string(), value))
                .collect(),
        )
    }

    fn text(value: &str) -> JsonValue {
        JsonValue::String(value.to_string())
    }

    #[test]
    fn an_any_position_still_takes_arbitrary_structure() {
        // The point of the value-level check is that it closes S-I7's second
        // clause WITHOUT closing the open-by-design positions. A job spec and
        // a metadata bag must keep working.
        let schema = JsonSchema::Any;
        let cases = vec![
            obj(vec![
                ("command", text("build")),
                ("args", JsonValue::Array(vec![text("--release")])),
            ]),
            obj(vec![(
                "nested",
                obj(vec![("deeply", JsonValue::Bool(true))]),
            )]),
            JsonValue::Array(vec![
                JsonValue::Bool(false),
                obj(vec![("still", text("fine"))]),
            ]),
            text("a bare string"),
            JsonValue::Null,
        ];
        for value in cases {
            assert!(
                schema.validate_supplied_value(&value).ok,
                "an Any position must still accept {value:?}"
            );
        }
    }

    #[test]
    fn an_any_position_rejects_a_smuggled_agent_identity() {
        // `job.install` takes `spec: Any`, and the first case is the exact
        // payload `tools_with_unverifiable_schema`'s doc cites as validating
        // clean before this change.
        let schema = JsonSchema::Any;
        let cases = vec![
            obj(vec![("run_as_agent_id", text("peer-7"))]),
            obj(vec![(
                "deliver_to",
                obj(vec![("agent_id", text("peer-7"))]),
            )]),
            obj(vec![("recipients", JsonValue::Array(vec![text("peer-7")]))]),
            JsonValue::Array(vec![obj(vec![("consumer_agent_id", text("peer-7"))])]),
            obj(vec![(
                "a",
                obj(vec![(
                    "b",
                    JsonValue::Array(vec![obj(vec![("principal_id", text("peer-7"))])]),
                )]),
            )]),
            // Variants the first hand-kept list missed. The gaps were
            // systematic: it had from/for/target-agent but not `to_agent`.
            obj(vec![("to_agent", text("peer-7"))]),
            obj(vec![("recipient_id", text("peer-7"))]),
            obj(vec![("peers", JsonValue::Array(vec![text("peer-7")]))]),
            obj(vec![("sender_id", text("peer-7"))]),
            obj(vec![("run_as_agent", text("peer-7"))]),
            obj(vec![("assignee", text("peer-7"))]),
            // Normalization now strips every non-alphanumeric, so a space, a
            // period and a zero-width space no longer smuggle a name past.
            obj(vec![("agent id", text("peer-7"))]),
            obj(vec![("agent.id", text("peer-7"))]),
            obj(vec![("agent\u{200b}_id", text("peer-7"))]),
            // A Cyrillic homoglyph is refused rather than folded: chasing
            // lookalikes is a losing game, so a non-ASCII key in a position no
            // schema describes is rejected outright.
            obj(vec![("\u{430}gent_id", text("peer-7"))]),
        ];
        for value in cases {
            let report = schema.validate_supplied_value(&value);
            assert!(!report.ok, "an Any position must reject {value:?}");
            // Either refusal is correct and says why: the name matched the
            // peer vocabulary, or it was non-ASCII in a position no schema
            // describes and so could not be compared safely.
            assert!(
                report.errors.iter().any(|error| {
                    error.message.contains("names an agent") || error.message.contains("not ASCII")
                }),
                "the error must say why, got {:?}",
                report.errors
            );
        }
    }

    #[test]
    fn an_opaque_blobs_own_identity_is_not_a_peer() {
        // `agent` is a first-class frontmatter key in this repo's SKILL.md
        // manifest format, so `skill.install`'s `manifest: Any` must still
        // accept one -- rejecting it would make the tool unable to install any
        // real skill. Likewise `host_id`/`hostname` in a job spec are usually
        // a machine, and refusing every spec that names one buys nothing.
        //
        // The distinction is position, not spelling: as a SCHEMA property
        // `agent` is a tool asking the caller to name one, and
        // `names_an_agent` still says so.
        let schema = JsonSchema::Any;
        for allowed in [
            obj(vec![("agent", text("weather-reporter"))]),
            obj(vec![("host_id", text("laptop"))]),
            obj(vec![("hostname", text("example.com"))]),
        ] {
            assert!(
                schema.validate_supplied_value(&allowed).ok,
                "an opaque blob's own identity must not be refused: {allowed:?}"
            );
        }
        assert!(
            names_an_agent("agent"),
            "as a schema property it still counts"
        );
        assert!(!value_key_names_a_peer("agent"));
    }

    #[test]
    fn unknown_fields_are_open_but_may_not_name_an_agent() {
        // `allow_unknown_fields` is an unverified position for the same reason
        // `Any` is: nothing describes what may appear there.
        let schema = JsonSchema::Object {
            properties: vec![SchemaProperty::new("known", JsonSchema::String)],
            required: vec!["known".to_string()],
            allow_unknown_fields: true,
        };
        let fine = obj(vec![
            ("known", text("x")),
            ("extra", obj(vec![("anything", JsonValue::Bool(true))])),
        ]);
        assert!(schema.validate_supplied_value(&fine).ok);

        let smuggled = obj(vec![
            ("known", text("x")),
            ("consumer_agent_id", text("peer-7")),
        ]);
        assert!(!schema.validate_supplied_value(&smuggled).ok);

        let nested = obj(vec![
            ("known", text("x")),
            ("extra", obj(vec![("agent_id", text("peer-7"))])),
        ]);
        assert!(!schema.validate_supplied_value(&nested).ok);
    }

    #[test]
    fn the_check_runs_on_the_invocation_path_for_a_real_builtin() {
        // Not a synthetic schema: `job.install` is a real Tier1 built-in whose
        // `spec` is `Any`, and this is the path an agent's arguments take.
        let definition = builtin_tool_definition("job.install").expect("job.install is a built-in");

        let smuggled = obj(vec![
            ("spec", obj(vec![("run_as_agent_id", text("peer-7"))])),
            ("idempotency_key", text("k")),
        ]);
        assert!(
            !definition
                .input_schema
                .validate_supplied_value(&smuggled)
                .ok
        );

        let ordinary = obj(vec![(
            "spec",
            obj(vec![
                ("schedule", text("0 * * * *")),
                ("command", text("sync")),
            ]),
        )]);
        assert!(
            definition
                .input_schema
                .validate_supplied_value(&ordinary)
                .ok,
            "an ordinary job spec must still install"
        );
    }

    #[test]
    fn the_builtin_catalog_names_another_agent_in_exactly_one_place() {
        // D18S S-I7 (V1): the agent's view contains no agent identity and the
        // agent cannot supply one. This pins the CURRENT exception list, so a
        // newly added tool that takes a peer identity fails here instead of
        // quietly joining the surface.
        let catalog = builtin_tool_catalog();
        let violations = tools_naming_another_agent(&catalog);
        assert_eq!(
            violations,
            vec![(
                "vault.request_direct".to_string(),
                vec!["consumer_agent_id".to_string()]
            )],
            "a tool naming another agent was added or removed; \
             update S-I7's exception list deliberately, not incidentally"
        );
    }

    /// A copy of `vault.request_lease` whose input declares `name` as well,
    /// optionally one level down.
    fn lease_with_property(name: &str, nested: bool) -> ToolDefinition {
        let mut definition = builtin_tool_definition("vault.request_lease").unwrap();
        let property = SchemaProperty::new(name, JsonSchema::String);
        let added = if nested {
            SchemaProperty::new(
                "options",
                JsonSchema::Object {
                    properties: vec![property],
                    required: vec![],
                    allow_unknown_fields: false,
                },
            )
        } else {
            property
        };
        if let JsonSchema::Object { properties, .. } = &mut definition.input_schema {
            properties.push(added);
        }
        definition
    }

    #[test]
    fn a_homoglyph_property_name_is_refused_by_both_gates() {
        // P1.16: `аgent_id` with a CYRILLIC `а` (U+0430). It normalizes to a
        // string the peer vocabulary has never seen, so before this both S-I7
        // gates passed it.
        let homoglyph = "\u{0430}gent_id";
        assert!(!names_an_agent(homoglyph), "the vocabulary alone misses it");
        for nested in [false, true] {
            let definition = lease_with_property(homoglyph, nested);

            // Gate 1: validation, which every registration path runs.
            let report = definition.validate();
            assert!(
                report
                    .errors
                    .iter()
                    .any(|issue| issue.message == "schema key must be ASCII"),
                "{report:?}"
            );

            // Gate 2: the agent-surface walk, independently of gate 1.
            let named = tools_naming_another_agent(std::slice::from_ref(&definition));
            assert_eq!(named.len(), 1, "nested={nested}: {named:?}");
            let expected = if nested {
                format!("options.{homoglyph}")
            } else {
                homoglyph.to_string()
            };
            assert_eq!(named[0].1, vec![expected]);
        }
        // An ASCII name that names nothing is still fine on both.
        let plain = lease_with_property("label", false);
        assert!(plain.validate().ok);
        assert!(tools_naming_another_agent(std::slice::from_ref(&plain)).is_empty());
    }

    #[test]
    fn an_enum_constant_cannot_carry_a_peer_key() {
        let mut definition = builtin_tool_definition("vault.request_lease").unwrap();
        if let JsonSchema::Object { properties, .. } = &mut definition.input_schema {
            properties.push(SchemaProperty::new(
                "mode",
                JsonSchema::Enum {
                    values: vec![
                        JsonValue::String("plain".into()),
                        JsonValue::Object(vec![(
                            "agent_id".to_string(),
                            JsonValue::String("peer-7".into()),
                        )]),
                    ],
                },
            ));
        }
        let named = tools_naming_another_agent(std::slice::from_ref(&definition));
        assert_eq!(named[0].1, vec!["mode (enum value)".to_string()]);
        // Scalar enums, which is every shipped one, are untouched: the
        // catalog pin above still holds.
    }

    #[test]
    fn a_non_ascii_required_name_is_refused() {
        let mut definition = lease_with_property("\u{00e9}tat", false);
        if let JsonSchema::Object { required, .. } = &mut definition.input_schema {
            required.push("\u{00e9}tat".to_string());
        }
        let report = definition.validate();
        let ascii_errors = report
            .errors
            .iter()
            .filter(|issue| issue.message == "schema key must be ASCII")
            .count();
        assert_eq!(ascii_errors, 2, "{report:?}");
    }

    #[test]
    fn the_unverifiable_positions_in_the_catalog_are_known_and_pinned() {
        // Not violations -- positions the checker cannot see through, because
        // the schema declares nothing there. `job.install`'s `spec: Any`
        // accepts `{"run_as_agent_id": "peer-7"}` and reports clean, so
        // S-I7's "the agent cannot supply one" is NOT established for these.
        // Pinned so a new `Any` in an agent-facing schema is a deliberate
        // decision rather than an accident.
        let holes = tools_with_unverifiable_schema(&builtin_tool_catalog())
            .into_iter()
            .map(|(tool_id, _)| tool_id)
            .collect::<Vec<_>>();
        assert_eq!(
            holes,
            vec![
                "artifact.list",
                "artifact.write_revision",
                "context.append_entry",
                "context.read_entries",
                "job.install",
                "job.list",
                "job.validate",
                "memory.list_by_class",
                "memory.list_by_tag",
                "skill.install",
                "skill.read_manifest",
            ],
            "an agent-facing schema gained or lost an unverifiable position"
        );
    }

    #[test]
    fn the_v1_agent_catalog_names_no_other_agent() {
        let v1 = v1_agent_tool_catalog();
        assert!(
            tools_naming_another_agent(&v1).is_empty(),
            "the V1 surface must be free of peer identities"
        );
        // The exclusion is narrow: only request_direct goes, and the lease
        // path -- which returns a bearer capability for the caller itself --
        // stays, so the useful half of vault access is unaffected.
        let ids = v1
            .iter()
            .map(|definition| definition.tool_id.as_str())
            .collect::<Vec<_>>();
        assert!(!ids.contains(&"vault.request_direct"));
        assert!(ids.contains(&"vault.request_lease"));
        assert_eq!(v1.len(), builtin_tool_catalog().len() - 1);
    }

    #[test]
    fn agent_identity_detection_matches_shapes_not_substrings() {
        // `agent` is too common a word to bar by substring: a check that
        // over-matches gets weakened after the first false positive rather
        // than fixed, so the matcher is anchored.
        for named in [
            "agent_id",
            "agent",
            "consumer_agent_id",
            "originator_agent_id",
            "peer_agent",
            "target_agent",
        ] {
            assert!(names_an_agent(named), "{named} names an agent");
        }
        for benign in [
            "agent_count",
            "user_agent",
            "management_style",
            "channel_id",
            "secret_name",
            "agentic_mode",
        ] {
            assert!(!names_an_agent(benign), "{benign} does not name an agent");
        }
        // `user_agent` is the one worth calling out: an HTTP header, not a
        // peer, and barring it by substring would have been the first false
        // positive that got the whole rule relaxed.
        assert!(!names_an_agent("user_agent"));
    }

    #[test]
    fn a_peer_identity_nested_in_an_array_is_still_found() {
        // A peer buried in `delivery.recipients[].agent_id` authorizes exactly
        // as much as one at the top level and is easier to miss in review.
        let schema = JsonSchema::Object {
            properties: vec![SchemaProperty::new(
                "delivery",
                JsonSchema::Object {
                    properties: vec![SchemaProperty::new(
                        "recipients",
                        JsonSchema::Array {
                            items: Box::new(JsonSchema::Object {
                                properties: vec![SchemaProperty::new(
                                    "agent_id",
                                    JsonSchema::String,
                                )],
                                required: vec!["agent_id".to_string()],
                                allow_unknown_fields: false,
                            }),
                        },
                    )],
                    required: vec!["recipients".to_string()],
                    allow_unknown_fields: false,
                },
            )],
            required: vec!["delivery".to_string()],
            allow_unknown_fields: false,
        };
        let mut found = Vec::new();
        let mut holes = Vec::new();
        agent_identity_properties(&schema, "", &mut found, &mut holes);
        // Both are reported: `recipients` names peers on its own, and the
        // nested `agent_id` is the identity it carries.
        assert_eq!(
            found,
            vec![
                "delivery.recipients".to_string(),
                "delivery.recipients[].agent_id".to_string(),
            ]
        );
        assert!(holes.is_empty());
    }
    /// Tool id for the synthetic fixture below. Deliberately outside the
    /// built-in catalog: a test tool that claims a real id would be rejected,
    /// and would be testing the wrong thing if it were not.
    const SYNTHETIC_TOOL_ID: &str = "test.artifact_create";
    /// A second id outside the catalog, for tests that need two entries.
    const SYNTHETIC_SECOND_TOOL_ID: &str = "test.remember";

    use super::*;

    fn json_object_lookup<'a>(value: &'a JsonValue, key: &str) -> Option<&'a JsonValue> {
        match value {
            JsonValue::Object(fields) => fields
                .iter()
                .find(|(candidate, _)| candidate == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn json_string(value: &str) -> JsonValue {
        JsonValue::String(value.to_string())
    }

    #[test]
    fn dotted_tool_ids_are_lowercase_and_segmented() {
        assert!(validate_tool_id("context.open_session").is_ok());
        assert!(validate_tool_id("artifact.create_v2").is_ok());
        assert!(validate_tool_id("Context.open_session").is_err());
        assert!(validate_tool_id("context..open").is_err());
        assert!(validate_tool_id("context/open").is_err());
        assert!(validate_tool_id("9context.open").is_err());
    }

    #[test]
    fn schema_validates_required_fields_and_unknowns() {
        let schema = artifact_create_schema();
        let valid = JsonValue::Object(vec![
            (
                "collection".to_string(),
                JsonValue::String("session-artifacts".to_string()),
            ),
            (
                "name".to_string(),
                JsonValue::String("brief.md".to_string()),
            ),
            (
                "body_base64".to_string(),
                JsonValue::String("SGVsbG8=".to_string()),
            ),
        ]);

        assert!(schema.validate_value(&valid).ok);

        let invalid = JsonValue::Object(vec![
            ("collection".to_string(), JsonValue::String("x".to_string())),
            (
                "surprise".to_string(),
                JsonValue::String("not allowed".to_string()),
            ),
        ]);
        let report = schema.validate_value(&invalid);
        assert!(!report.ok);
        assert!(report
            .errors
            .iter()
            .any(|error| error.path == "$.name" && error.message == "required field is missing"));
        assert!(report
            .errors
            .iter()
            .any(|error| error.path == "$.surprise"
                && error.message == "unknown field is not allowed"));
    }

    #[test]
    fn json_schema_projection_renders_strict_object_schema() {
        let schema = object_schema(
            vec![
                SchemaProperty::new("session_id", JsonSchema::String),
                SchemaProperty::new(
                    "limit",
                    JsonSchema::Enum {
                        values: vec![
                            JsonValue::Number(JsonNumber::Integer(10)),
                            JsonValue::Number(JsonNumber::Integer(25)),
                        ],
                    },
                ),
                SchemaProperty::new(
                    "tags",
                    JsonSchema::Array {
                        items: Box::new(JsonSchema::String),
                    },
                ),
            ],
            vec!["session_id"],
            false,
        );

        let projected = schema.to_json_schema_value();

        assert_eq!(
            json_object_lookup(&projected, "type"),
            Some(&json_string("object"))
        );
        assert_eq!(
            json_object_lookup(&projected, "additionalProperties"),
            Some(&JsonValue::Bool(false))
        );
        assert_eq!(
            json_object_lookup(&projected, "required"),
            Some(&JsonValue::Array(vec![json_string("session_id")]))
        );

        let properties = json_object_lookup(&projected, "properties")
            .expect("properties object should be present");
        let session_id = json_object_lookup(properties, "session_id")
            .expect("session_id schema should be present");
        let limit =
            json_object_lookup(properties, "limit").expect("limit schema should be present");
        let tags = json_object_lookup(properties, "tags").expect("tags schema should be present");

        assert_eq!(
            json_object_lookup(session_id, "type"),
            Some(&json_string("string"))
        );
        assert_eq!(
            json_object_lookup(limit, "enum"),
            Some(&JsonValue::Array(vec![
                JsonValue::Number(JsonNumber::Integer(10)),
                JsonValue::Number(JsonNumber::Integer(25)),
            ]))
        );
        assert_eq!(
            json_object_lookup(tags, "type"),
            Some(&json_string("array"))
        );
        assert_eq!(
            json_object_lookup(json_object_lookup(tags, "items").unwrap(), "type"),
            Some(&json_string("string"))
        );
    }

    #[test]
    fn tool_schema_document_exports_builtin_input_and_output_schemas() {
        let definition =
            builtin_tool_definition("context.read_entries").expect("builtin should exist");

        let document = definition.schema_document();

        assert_eq!(document.tool_id, "context.read_entries");
        assert_eq!(document.display_name, "Read context entries");
        assert!(document.description.contains("durable context session"));
        assert_eq!(
            json_object_lookup(&document.input_schema, "type"),
            Some(&json_string("object"))
        );
        assert!(json_object_lookup(&document.input_schema, "properties").is_some());
        assert!(document.output_schema.is_some());
        assert_eq!(definition.input_json_schema(), document.input_schema);
        assert_eq!(definition.output_json_schema(), document.output_schema);
    }

    #[test]
    fn definition_validation_catches_metadata_and_schema_errors() {
        let definition = ToolDefinition {
            tool_id: "Artifact.Create".to_string(),
            display_name: String::new(),
            description: "Create an artifact".to_string(),
            input_schema: JsonSchema::Object {
                properties: vec![SchemaProperty::new("name", JsonSchema::String)],
                required: vec!["missing".to_string()],
                allow_unknown_fields: false,
            },
            output_schema: None,
            side_effects: ToolSideEffects::Write,
            idempotency: ToolIdempotency::Conditional,
            concurrency: ToolConcurrency::Serialized,
            streaming: ToolStreaming::Events,
            required_tier: PrivilegeTier::Tier1,
            required_capabilities: vec!["artifact.write".to_string()],
            preferred_lock_scope: Some("artifact".to_string()),
            timeout_seconds: Some(30),
            tags: vec!["artifact".to_string()],
            stability: ToolStability::Experimental,
        };

        let report = definition.validate();
        assert!(!report.ok);
        assert!(report.errors.iter().any(|error| error.path == "tool_id"));
        assert!(report
            .errors
            .iter()
            .any(|error| error.path == "display_name"));
        assert!(report
            .errors
            .iter()
            .any(|error| error.path == "input_schema.required.missing"));
    }

    #[test]
    fn registry_rejects_duplicates_and_validates_registered_calls() {
        let definition = artifact_create_definition();
        let mut registry = InMemoryToolRegistry::new();

        registry.register(definition.clone()).unwrap();
        assert_eq!(
            registry.register(definition).unwrap_err(),
            ToolApiError::DuplicateToolId(SYNTHETIC_TOOL_ID.to_string())
        );

        let request = ToolInvocationRequest {
            call_id: "call_1".to_string(),
            tool_id: SYNTHETIC_TOOL_ID.to_string(),
            arguments: JsonValue::Object(vec![
                (
                    "collection".to_string(),
                    JsonValue::String("session-artifacts".to_string()),
                ),
                (
                    "name".to_string(),
                    JsonValue::String("brief.md".to_string()),
                ),
                (
                    "body_base64".to_string(),
                    JsonValue::String("SGVsbG8=".to_string()),
                ),
            ]),
            requested_by: RequestedBy::Agent,
            session_id: Some("session_1".to_string()),
            job_id: None,
            agent_id: Some("agent_1".to_string()),
            user_id: None,
            requested_at: 100,
            deadline_at: Some(200),
            idempotency_key: Some("artifact-create-1".to_string()),
        };

        assert!(registry.validate_call(&request).ok);

        let unknown = ToolInvocationRequest {
            tool_id: "artifact.delete".to_string(),
            ..request
        };
        let report = registry.validate_call(&unknown);
        assert!(!report.ok);
        assert!(report
            .errors
            .iter()
            .any(|error| error.path == "tool_id" && error.message == "tool is not registered"));
    }

    #[test]
    fn registry_lists_definitions_by_tool_id() {
        let mut registry = InMemoryToolRegistry::new();
        registry
            // Was `memory.remember` with an artifact.create body -- a
            // look-alike under a real built-in id, which registration now
            // rejects. Any second id outside the catalog serves the purpose,
            // which is only to have two entries to list.
            .register(ToolDefinition {
                tool_id: SYNTHETIC_SECOND_TOOL_ID.to_string(),
                display_name: "Remember".to_string(),
                ..artifact_create_definition()
            })
            .unwrap();
        registry.register(artifact_create_definition()).unwrap();

        let ids: Vec<_> = registry
            .list()
            .into_iter()
            .map(|definition| definition.tool_id.as_str())
            .collect();
        assert_eq!(ids, vec![SYNTHETIC_TOOL_ID, SYNTHETIC_SECOND_TOOL_ID]);
    }

    #[test]
    fn registry_queries_definitions_by_catalog_metadata() {
        let mut registry = InMemoryToolRegistry::new();
        for definition in [
            memory_search_definition(),
            memory_remember_definition(),
            artifact_create_definition(),
        ] {
            registry.register(definition).unwrap();
        }

        let read_memory = registry.query(
            &ToolCatalogQuery::new()
                .for_family(BuiltinToolFamily::Memory)
                .with_side_effects(ToolSideEffects::Read)
                .with_max_tier(PrivilegeTier::Tier0)
                .requiring_capability("memory:read")
                .with_tag("store"),
        );
        assert_eq!(
            read_memory
                .iter()
                .map(|definition| definition.tool_id.as_str())
                .collect::<Vec<_>>(),
            vec!["memory.search"]
        );

        assert!(registry
            .query(&ToolCatalogQuery::new().with_limit(0))
            .is_empty());
    }

    #[test]
    fn builtin_catalog_definitions_are_valid_and_registerable() {
        let catalog = builtin_tool_catalog();
        let mut registry = InMemoryToolRegistry::new();

        assert_eq!(catalog.len(), 35);
        for definition in catalog {
            assert!(
                definition.validate().ok,
                "builtin definition {} should validate",
                definition.tool_id
            );
            registry.register(definition).unwrap();
        }

        let ids: Vec<_> = registry
            .list()
            .into_iter()
            .map(|definition| definition.tool_id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "artifact.create",
                "artifact.list",
                "artifact.mark_retention",
                "artifact.read",
                "artifact.read_revision",
                "artifact.tag",
                "artifact.write_revision",
                "context.append_entry",
                "context.archive_session",
                "context.compact",
                "context.create_snapshot",
                "context.open_session",
                "context.read_entries",
                "job.install",
                "job.list",
                "job.run_now",
                "job.status",
                "job.uninstall",
                "job.validate",
                "memory.expire",
                "memory.list_by_class",
                "memory.list_by_tag",
                "memory.remember",
                "memory.search",
                "memory.supersede",
                "memory.tombstone",
                "skill.activate",
                "skill.deactivate",
                "skill.install",
                "skill.list",
                "skill.read_asset",
                "skill.read_manifest",
                "skill.uninstall",
                "vault.request_direct",
                "vault.request_lease",
            ]
        );
    }

    #[test]
    fn builtin_catalog_can_filter_by_family_and_lookup_by_id() {
        let memory_tools = builtin_tools_for_family(BuiltinToolFamily::Memory);
        let memory_ids: Vec<_> = memory_tools
            .iter()
            .map(|definition| definition.tool_id.as_str())
            .collect();
        let skill_tools = builtin_tools_for_family(BuiltinToolFamily::Skill);
        let skill_ids: Vec<_> = skill_tools
            .iter()
            .map(|definition| definition.tool_id.as_str())
            .collect();
        let vault_tools = builtin_tools_for_family(BuiltinToolFamily::Vault);
        let vault_ids: Vec<_> = vault_tools
            .iter()
            .map(|definition| definition.tool_id.as_str())
            .collect();

        assert_eq!(
            memory_ids,
            vec![
                "memory.remember",
                "memory.search",
                "memory.list_by_class",
                "memory.list_by_tag",
                "memory.supersede",
                "memory.expire",
                "memory.tombstone",
            ]
        );
        assert_eq!(
            skill_ids,
            vec![
                "skill.list",
                "skill.read_manifest",
                "skill.read_asset",
                "skill.install",
                "skill.activate",
                "skill.deactivate",
                "skill.uninstall",
            ]
        );
        assert_eq!(
            vault_ids,
            vec!["vault.request_lease", "vault.request_direct"]
        );
        assert_eq!(
            builtin_tool_definition("job.install")
                .unwrap()
                .required_capabilities,
            vec!["jobs:install"]
        );
        assert_eq!(
            builtin_tool_definition("job.run_now")
                .unwrap()
                .required_capabilities,
            vec!["jobs:run"]
        );
        assert_eq!(
            builtin_tool_definition("skill.install")
                .unwrap()
                .required_capabilities,
            vec!["skills:install"]
        );
        assert_eq!(
            builtin_tool_definition("vault.request_lease")
                .unwrap()
                .required_capabilities,
            vec!["vault:lease"]
        );
        assert_eq!(
            builtin_tool_definition("vault.request_direct")
                .unwrap()
                .required_capabilities,
            vec!["vault:direct"]
        );
    }

    #[test]
    fn vault_lease_builtin_has_opaque_tier2_contract() {
        let definition =
            builtin_tool_definition("vault.request_lease").expect("vault built-in should exist");

        assert_eq!(definition.side_effects, ToolSideEffects::External);
        assert_eq!(definition.idempotency, ToolIdempotency::Never);
        assert_eq!(definition.concurrency, ToolConcurrency::Serialized);
        assert_eq!(definition.streaming, ToolStreaming::Events);
        assert_eq!(definition.required_tier, PrivilegeTier::Tier2);
        assert_eq!(definition.preferred_lock_scope.as_deref(), Some("vault"));

        let arguments = JsonValue::Object(vec![
            (
                "secret_name".to_string(),
                JsonValue::String("weather-api-key".to_string()),
            ),
            (
                "ttl_ms".to_string(),
                JsonValue::Number(JsonNumber::Integer(30_000)),
            ),
        ]);
        assert!(definition.input_schema.validate_value(&arguments).ok);

        let receipt = JsonValue::Object(vec![
            (
                "vault_ref".to_string(),
                JsonValue::String("vault-lease:opaque".to_string()),
            ),
            (
                "expires_at_ms".to_string(),
                JsonValue::Number(JsonNumber::Integer(1_800_000_000_000)),
            ),
        ]);
        let output = definition.output_schema.as_ref().unwrap();
        assert!(output.validate_value(&receipt).ok);

        let exposed_secret = JsonValue::Object(vec![
            (
                "vault_ref".to_string(),
                JsonValue::String("vault-lease:opaque".to_string()),
            ),
            (
                "expires_at_ms".to_string(),
                JsonValue::Number(JsonNumber::Integer(1_800_000_000_000)),
            ),
            (
                "secret_b64".to_string(),
                JsonValue::String("must-not-cross-boundary".to_string()),
            ),
        ]);
        assert!(!output.validate_value(&exposed_secret).ok);
    }

    #[test]
    fn vault_direct_builtin_has_no_secret_return_channel() {
        let definition = builtin_tool_definition("vault.request_direct")
            .expect("direct vault built-in should exist");

        assert_eq!(definition.side_effects, ToolSideEffects::External);
        assert_eq!(definition.idempotency, ToolIdempotency::Never);
        assert_eq!(definition.concurrency, ToolConcurrency::Serialized);
        assert_eq!(definition.streaming, ToolStreaming::Events);
        assert_eq!(definition.required_tier, PrivilegeTier::Tier2);
        assert_eq!(definition.preferred_lock_scope.as_deref(), Some("vault"));

        let arguments = JsonValue::Object(vec![
            (
                "secret_name".to_string(),
                JsonValue::String("browser-session".to_string()),
            ),
            (
                "consumer_agent_id".to_string(),
                JsonValue::String("browser-agent".to_string()),
            ),
        ]);
        assert!(definition.input_schema.validate_value(&arguments).ok);

        let unexpected_argument = JsonValue::Object(vec![
            (
                "secret_name".to_string(),
                JsonValue::String("browser-session".to_string()),
            ),
            (
                "consumer_agent_id".to_string(),
                JsonValue::String("browser-agent".to_string()),
            ),
            (
                "ttl_ms".to_string(),
                JsonValue::Number(JsonNumber::Integer(1)),
            ),
        ]);
        assert!(
            !definition
                .input_schema
                .validate_value(&unexpected_argument)
                .ok
        );

        let output = definition.output_schema.as_ref().unwrap();
        assert!(output.validate_value(&JsonValue::Null).ok);
        assert!(
            !output
                .validate_value(&JsonValue::String("secret material".to_string()))
                .ok
        );
    }

    #[test]
    fn builtin_catalog_can_query_by_capability_tag_and_limit() {
        let read_memory = builtin_tools_matching(
            ToolCatalogQuery::new()
                .for_family(BuiltinToolFamily::Memory)
                .with_side_effects(ToolSideEffects::Read)
                .requiring_capability("memory:read")
                .with_tag("store")
                .with_limit(2),
        );
        let read_memory_ids: Vec<_> = read_memory
            .iter()
            .map(|definition| definition.tool_id.as_str())
            .collect();

        assert_eq!(
            read_memory_ids,
            vec!["memory.search", "memory.list_by_class"]
        );
        assert!(read_memory
            .iter()
            .all(|definition| definition.required_tier <= PrivilegeTier::Tier0));
        assert!(builtin_tools_matching(
            ToolCatalogQuery::new().with_stability(ToolStability::Stable)
        )
        .is_empty());
    }

    #[test]
    fn builtin_catalog_export_summarizes_schema_documents_and_validation() {
        let export = builtin_tool_catalog_export(ToolCatalogQuery::new());

        assert!(export.ok());
        assert_eq!(export.summary.total_tools, 35);
        assert_eq!(export.schema_documents.len(), 35);
        assert_eq!(export.summary.by_family.get("context"), Some(&6));
        assert_eq!(export.summary.by_family.get("artifact"), Some(&7));
        assert_eq!(export.summary.by_family.get("skill"), Some(&7));
        assert_eq!(export.summary.by_family.get("memory"), Some(&7));
        assert_eq!(export.summary.by_family.get("job"), Some(&6));
        assert_eq!(export.summary.by_family.get("vault"), Some(&2));
        assert_eq!(export.summary.tag_count("store"), 27);
        assert_eq!(export.summary.tag_count("scheduler"), 6);
        assert_eq!(export.summary.required_capability_count("memory:read"), 3);
        assert_eq!(export.summary.required_capability_count("skills:read"), 3);
        assert!(export.summary.has_tag("store"));
        assert!(export.summary.has_required_capability("jobs:run"));
        assert!(export.summary.has_required_capability("vault:direct"));
        assert!(export.summary.has_required_capability("vault:lease"));
        assert_eq!(export.summary.streaming_tools, 19);
        assert!(export.summary.has_write_or_external_tools());
        assert!(export.summary.has_serialized_tools());
        assert!(export.summary.has_capability_gates());
        assert!(export.summary.has_timeout_bound_tools());
        assert_eq!(
            export.summary.by_concurrency.get("serialized"),
            Some(&export.summary.serialized_tools)
        );
        assert_eq!(
            export.summary.tools_with_output_schema,
            export
                .schema_documents
                .iter()
                .filter(|document| document.output_schema.is_some())
                .count()
        );
        assert_eq!(
            export.tool_ids().first().copied(),
            Some("context.open_session")
        );

        let read_export = builtin_tool_catalog_export(
            ToolCatalogQuery::new()
                .with_side_effects(ToolSideEffects::Read)
                .with_max_tier(PrivilegeTier::Tier0),
        );

        assert!(read_export.ok());
        assert!(read_export
            .schema_documents
            .iter()
            .any(|document| document.tool_id == "memory.search"));
        assert!(read_export
            .summary
            .by_side_effects
            .get("read")
            .is_some_and(|count| *count > 0));
        assert_eq!(read_export.summary.write_or_external_tools, 0);
    }

    #[test]
    fn builtin_catalog_exports_schema_light_definition_summaries() {
        let summaries = builtin_tool_definition_summaries(
            ToolCatalogQuery::new()
                .for_family(BuiltinToolFamily::Skill)
                .with_side_effects(ToolSideEffects::Read)
                .with_limit(2),
        );

        assert_eq!(
            summaries
                .iter()
                .map(|summary| summary.tool_id.as_str())
                .collect::<Vec<_>>(),
            vec!["skill.list", "skill.read_manifest"]
        );
        assert_eq!(summaries[0].display_name, "List skills");
        assert_eq!(summaries[0].side_effects, ToolSideEffects::Read);
        assert_eq!(summaries[0].idempotency, ToolIdempotency::Always);
        assert_eq!(summaries[0].concurrency, ToolConcurrency::Safe);
        assert_eq!(summaries[0].streaming, ToolStreaming::None);
        assert_eq!(summaries[0].required_tier, PrivilegeTier::Tier0);
        assert_eq!(summaries[0].required_capabilities, vec!["skills:read"]);
        assert_eq!(summaries[0].tags, vec!["skill", "store"]);
        assert!(summaries[0].has_output_schema);
    }

    #[test]
    fn catalog_validation_rejects_duplicate_tool_ids() {
        let definitions = [artifact_create_definition(), artifact_create_definition()];

        let report = validate_tool_catalog(definitions.iter());

        assert!(!report.ok);
        assert!(report.errors.iter().any(|error| {
            error.path == "tools[1].tool_id" && error.message.contains("duplicate tool id")
        }));
    }

    #[test]
    fn registry_exports_filtered_schema_documents_and_summary() {
        let mut registry = InMemoryToolRegistry::new();
        for definition in [
            memory_search_definition(),
            memory_remember_definition(),
            artifact_create_definition(),
        ] {
            registry.register(definition).unwrap();
        }

        let export = registry.export(
            &ToolCatalogQuery::new()
                .for_family(BuiltinToolFamily::Memory)
                .with_side_effects(ToolSideEffects::Read),
        );

        assert!(export.ok());
        assert_eq!(export.tool_ids(), vec!["memory.search"]);
        assert_eq!(export.summary.total_tools, 1);
        assert_eq!(export.summary.by_family.get("memory"), Some(&1));
        assert_eq!(registry.summary().total_tools, 3);
        assert_eq!(
            registry.summary().tools_requiring_capabilities,
            registry.summary().total_tools
        );
        assert_eq!(registry.summary().tag_count("store"), 2);
        assert_eq!(registry.summary().tag_count("memory"), 2);
        assert_eq!(registry.summary().tag_count("storage"), 1);
        assert_eq!(
            registry.summary().required_capability_count("memory:read"),
            1
        );
        assert_eq!(
            registry
                .summary()
                .required_capability_count("artifact.write"),
            1
        );
        assert_eq!(
            registry
                // Retargeted, not dropped: the fixture left the Artifact
                // family when its id became synthetic, so filter on a family
                // that still has members. What is under test is that
                // `schema_documents` honours the filter at all.
                .schema_documents(&ToolCatalogQuery::new().for_family(BuiltinToolFamily::Memory))
                .into_iter()
                .map(|document| document.tool_id)
                .collect::<Vec<_>>(),
            vec!["memory.remember", "memory.search"]
        );
        assert_eq!(
            registry
                .definition_summaries(
                    &ToolCatalogQuery::new().for_family(BuiltinToolFamily::Memory)
                )
                .into_iter()
                .map(|summary| (summary.tool_id, summary.has_output_schema))
                .collect::<Vec<_>>(),
            vec![
                ("memory.remember".to_string(), true),
                ("memory.search".to_string(), true)
            ]
        );
    }

    #[test]
    fn builtin_catalog_schemas_reject_malformed_calls_before_handlers() {
        let mut registry = InMemoryToolRegistry::new();
        registry
            .register(builtin_tool_definition("memory.search").unwrap())
            .unwrap();

        let missing_query = ToolInvocationRequest {
            call_id: "call_memory_search".to_string(),
            tool_id: "memory.search".to_string(),
            arguments: JsonValue::Object(vec![(
                "limit".to_string(),
                JsonValue::Number(JsonNumber::Integer(10)),
            )]),
            requested_by: RequestedBy::Session,
            session_id: Some("session_1".to_string()),
            job_id: None,
            agent_id: None,
            user_id: None,
            requested_at: 1_000,
            deadline_at: None,
            idempotency_key: None,
        };

        let report = registry.validate_call(&missing_query);

        assert!(!report.ok);
        assert!(report
            .errors
            .iter()
            .any(|error| error.path == "$.query" && error.message == "required field is missing"));

        let mut valid = missing_query;
        valid.arguments = JsonValue::Object(vec![
            (
                "query".to_string(),
                JsonValue::String("weekly briefing preferences".to_string()),
            ),
            (
                "limit".to_string(),
                JsonValue::Number(JsonNumber::Integer(10)),
            ),
        ]);

        assert!(registry.validate_call(&valid).ok);
    }

    #[test]
    fn builtin_skill_schemas_reject_malformed_asset_reads() {
        let mut registry = InMemoryToolRegistry::new();
        registry
            .register(builtin_tool_definition("skill.read_asset").unwrap())
            .unwrap();

        let missing_asset_path = ToolInvocationRequest {
            call_id: "call_skill_read_asset".to_string(),
            tool_id: "skill.read_asset".to_string(),
            arguments: JsonValue::Object(vec![
                (
                    "skill_id".to_string(),
                    JsonValue::String("daily_brief".to_string()),
                ),
                (
                    "version".to_string(),
                    JsonValue::String("1.0.0".to_string()),
                ),
            ]),
            requested_by: RequestedBy::Session,
            session_id: Some("session_1".to_string()),
            job_id: None,
            agent_id: None,
            user_id: None,
            requested_at: 1_000,
            deadline_at: None,
            idempotency_key: None,
        };

        let report = registry.validate_call(&missing_asset_path);

        assert!(!report.ok);
        assert!(report
            .errors
            .iter()
            .any(|error| error.path == "$.asset_path"
                && error.message == "required field is missing"));

        let mut valid = missing_asset_path;
        valid.arguments = JsonValue::Object(vec![
            (
                "skill_id".to_string(),
                JsonValue::String("daily_brief".to_string()),
            ),
            (
                "version".to_string(),
                JsonValue::String("1.0.0".to_string()),
            ),
            (
                "asset_path".to_string(),
                JsonValue::String("prompts/brief.md".to_string()),
            ),
        ]);

        assert!(registry.validate_call(&valid).ok);
    }

    #[test]
    fn expanded_builtin_schemas_enforce_store_specific_enums() {
        let mut registry = InMemoryToolRegistry::new();
        registry
            .register(builtin_tool_definition("artifact.mark_retention").unwrap())
            .unwrap();
        registry
            .register(builtin_tool_definition("memory.list_by_class").unwrap())
            .unwrap();

        let invalid_retention = ToolInvocationRequest {
            call_id: "call_artifact_retention".to_string(),
            tool_id: "artifact.mark_retention".to_string(),
            arguments: JsonValue::Object(vec![
                (
                    "artifact_id".to_string(),
                    JsonValue::String("artifact_1".to_string()),
                ),
                (
                    "retention".to_string(),
                    JsonValue::String("forever-ish".to_string()),
                ),
            ]),
            requested_by: RequestedBy::Session,
            session_id: Some("session_1".to_string()),
            job_id: None,
            agent_id: None,
            user_id: None,
            requested_at: 1_000,
            deadline_at: None,
            idempotency_key: None,
        };
        let invalid_class = ToolInvocationRequest {
            call_id: "call_memory_class".to_string(),
            tool_id: "memory.list_by_class".to_string(),
            arguments: JsonValue::Object(vec![(
                "class".to_string(),
                JsonValue::String("preference".to_string()),
            )]),
            requested_by: RequestedBy::Session,
            session_id: Some("session_1".to_string()),
            job_id: None,
            agent_id: None,
            user_id: None,
            requested_at: 1_000,
            deadline_at: None,
            idempotency_key: None,
        };

        assert!(registry
            .validate_call(&invalid_retention)
            .errors
            .iter()
            .any(|error| error.path == "$.retention" && error.message == "value is not in enum"));
        assert!(registry
            .validate_call(&invalid_class)
            .errors
            .iter()
            .any(|error| error.path == "$.class" && error.message == "value is not in enum"));

        let mut valid = invalid_retention;
        valid.arguments = JsonValue::Object(vec![
            (
                "artifact_id".to_string(),
                JsonValue::String("artifact_1".to_string()),
            ),
            (
                "retention".to_string(),
                JsonValue::String("retained".to_string()),
            ),
        ]);
        assert!(registry.validate_call(&valid).ok);
    }

    #[test]
    fn invocation_queries_filter_scope_time_and_sort_results() {
        let mut first = artifact_create_request();
        first.call_id = "call_1".to_string();
        first.session_id = Some("session_a".to_string());
        first.requested_at = 100;
        first.deadline_at = Some(250);

        let mut second = first.clone();
        second.call_id = "call_2".to_string();
        second.tool_id = "memory.search".to_string();
        second.requested_by = RequestedBy::Job;
        second.job_id = Some("job_1".to_string());
        second.requested_at = 200;
        second.deadline_at = Some(225);

        let mut third = first.clone();
        third.call_id = "call_3".to_string();
        third.session_id = Some("session_b".to_string());
        third.requested_at = 300;

        let query = ToolInvocationQuery::new()
            .in_session("session_a")
            .requested_since(150)
            .deadline_before(240)
            .sorted_by(ToolInvocationSort::RequestedAtDesc)
            .with_limit(1);
        let matches = query_tool_invocation_requests([&first, &second, &third], &query);

        assert_eq!(
            matches
                .iter()
                .map(|request| request.call_id.as_str())
                .collect::<Vec<_>>(),
            vec!["call_2"]
        );

        let by_tool = query_tool_invocation_requests(
            [&first, &second, &third],
            &ToolInvocationQuery::new().sorted_by(ToolInvocationSort::ToolIdThenRequestedAt),
        );
        assert_eq!(
            by_tool
                .iter()
                .map(|request| request.tool_id.as_str())
                .collect::<Vec<_>>(),
            // The synthetic id sorts after "memory.search"; the fixture used
            // to be named "artifact.create", which sorted before it.
            vec!["memory.search", SYNTHETIC_TOOL_ID, SYNTHETIC_TOOL_ID]
        );
    }

    #[test]
    fn call_record_queries_find_active_approval_work() {
        let queued = ToolCallRecord {
            call_id: "call_1".to_string(),
            tool_id: SYNTHETIC_TOOL_ID.to_string(),
            status: ToolCallStatus::Queued,
            started_at: None,
            completed_at: None,
            lock_scope: Some("artifact".to_string()),
            approval_state: ApprovalState::NotRequired,
            approval_assurance: None,
            metrics: ToolMetrics::default(),
        };
        let awaiting_approval = ToolCallRecord {
            call_id: "call_2".to_string(),
            status: ToolCallStatus::AwaitingApproval,
            started_at: Some(220),
            approval_state: ApprovalState::Pending,
            ..queued.clone()
        };
        let completed = ToolCallRecord {
            call_id: "call_3".to_string(),
            status: ToolCallStatus::Completed,
            started_at: Some(120),
            completed_at: Some(180),
            approval_state: ApprovalState::Granted,
            ..queued.clone()
        };

        assert!(ToolCallStatus::Running.is_active());
        assert!(!ToolCallStatus::Completed.is_active());

        let records = [queued, awaiting_approval, completed];
        let matches = query_tool_call_records(
            records.iter(),
            &ToolCallRecordQuery::new()
                .active_only()
                .with_approval_state(ApprovalState::Pending)
                .with_lock_scope("artifact")
                .started_since(200)
                .sorted_by(ToolCallRecordSort::StartedAtDesc),
        );

        assert_eq!(
            matches
                .iter()
                .map(|record| record.call_id.as_str())
                .collect::<Vec<_>>(),
            vec!["call_2"]
        );
    }

    #[test]
    fn event_queries_filter_terminal_events_and_sequences() {
        let events = [
            ToolEvent {
                call_id: "call_1".to_string(),
                sequence: 0,
                at: 100,
                kind: ToolEventKind::Started,
                payload: JsonValue::Null,
            },
            ToolEvent {
                call_id: "call_1".to_string(),
                sequence: 1,
                at: 110,
                kind: ToolEventKind::Progress,
                payload: JsonValue::String("half way".to_string()),
            },
            ToolEvent {
                call_id: "call_1".to_string(),
                sequence: 2,
                at: 120,
                kind: ToolEventKind::Failed,
                payload: JsonValue::Null,
            },
            ToolEvent {
                call_id: "call_2".to_string(),
                sequence: 0,
                at: 115,
                kind: ToolEventKind::Completed,
                payload: JsonValue::Null,
            },
        ];

        let terminal = query_tool_events(
            events.iter(),
            &ToolEventQuery::new()
                .for_call("call_1")
                .terminal_only()
                .sequence_min(1)
                .sorted_by(ToolEventSort::SequenceDesc),
        );
        assert_eq!(
            terminal.iter().map(|event| event.kind).collect::<Vec<_>>(),
            vec![ToolEventKind::Failed]
        );

        let progress = query_tool_events(
            events.iter(),
            &ToolEventQuery::new()
                .with_kind(ToolEventKind::Progress)
                .since(100)
                .until(115),
        );
        assert_eq!(progress[0].sequence, 1);
    }

    #[test]
    fn result_queries_filter_failures_refs_and_metrics() {
        let mut completed =
            ToolResult::completed("call_1", JsonValue::String("artifact written".to_string()));
        completed.artifact_refs.push("artifact_1/rev_1".to_string());
        completed.metrics.run_ms = 10;

        let mut denied = ToolResult::failed(
            "call_2",
            ToolCallError::new(ToolErrorKind::ToolPermissionDenied, "policy denied"),
        );
        denied.metrics.run_ms = 40;

        let mut failed = ToolResult::failed(
            "call_3",
            ToolCallError::new(ToolErrorKind::ToolExecutionError, "handler failed"),
        );
        failed.metrics.run_ms = 20;

        let results = [completed, denied, failed];
        let permission_failures = query_tool_results(
            results.iter(),
            &ToolResultQuery::new()
                .with_success(false)
                .with_error_kind(ToolErrorKind::ToolPermissionDenied)
                .min_run_ms(30)
                .sorted_by(ToolResultSort::RunMsDesc),
        );
        assert_eq!(permission_failures[0].call_id, "call_2");

        let artifact_results = query_tool_results(
            results.iter(),
            &ToolResultQuery::new().with_artifact_refs(true),
        );
        assert_eq!(
            artifact_results
                .iter()
                .map(|result| result.call_id.as_str())
                .collect::<Vec<_>>(),
            vec!["call_1"]
        );
    }

    #[test]
    fn terminal_events_must_agree_with_final_results() {
        let completed = ToolEvent {
            call_id: "call_1".to_string(),
            sequence: 2,
            at: 150,
            kind: ToolEventKind::Completed,
            payload: JsonValue::Null,
        };
        let result = ToolResult::completed("call_1", JsonValue::String("ok".to_string()));
        assert!(completed.terminal_matches_result(&result));

        let failed = ToolEvent {
            kind: ToolEventKind::Failed,
            ..completed
        };
        assert!(!failed.terminal_matches_result(&result));

        let cancelled_result = ToolResult::failed(
            "call_1",
            ToolCallError::new(ToolErrorKind::ToolCancelled, "cancelled by caller"),
        );
        let cancelled = ToolEvent {
            kind: ToolEventKind::Cancelled,
            sequence: 3,
            ..failed
        };
        assert!(cancelled.terminal_matches_result(&cancelled_result));
    }

    #[test]
    fn runtime_invokes_registered_handler_and_emits_ordered_events() {
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(
                artifact_create_definition(),
                |arguments: JsonValue, context: ToolExecutionContext| {
                    assert_eq!(context.call_id, "call_1");
                    assert!(matches!(arguments, JsonValue::Object(_)));
                    Ok(ToolHandlerOutput::new(JsonValue::Object(vec![(
                        "artifact_ref".to_string(),
                        JsonValue::String("artifact_1/rev_1".to_string()),
                    )]))
                    .with_artifact_ref("artifact_1/rev_1")
                    .with_event(
                        ToolEventKind::Progress,
                        JsonValue::String("writing revision".to_string()),
                    ))
                },
            )
            .unwrap();

        let trace = runtime.invoke_with_events(&artifact_create_request());

        assert!(trace.result.ok);
        assert_eq!(trace.result.artifact_refs, vec!["artifact_1/rev_1"]);
        assert_eq!(trace.record.status, ToolCallStatus::Completed);
        assert_eq!(
            trace
                .events
                .iter()
                .map(|event| event.kind)
                .collect::<Vec<_>>(),
            vec![
                ToolEventKind::Started,
                ToolEventKind::Progress,
                ToolEventKind::Completed,
            ]
        );
        assert!(trace
            .events
            .last()
            .unwrap()
            .terminal_matches_result(&trace.result));
    }

    #[test]
    fn execution_journal_records_and_queries_runtime_traces() {
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(artifact_create_definition(), |_, _| {
                Ok(ToolHandlerOutput::new(JsonValue::Object(vec![(
                    "artifact_ref".to_string(),
                    JsonValue::String("artifact_1/rev_1".to_string()),
                )]))
                .with_artifact_ref("artifact_1/rev_1")
                .with_event(
                    ToolEventKind::Progress,
                    JsonValue::String("writing revision".to_string()),
                ))
            })
            .unwrap();

        let request = artifact_create_request();
        let trace = runtime.invoke_with_events(&request);
        let trace_summary = trace.summary();
        let mut journal = ToolExecutionJournal::new();

        assert!(journal.is_empty());
        journal.record_trace(request.clone(), trace);
        assert_eq!(journal.audit_records().len(), 1);

        let audit = &journal.audit_records()[0];
        assert_eq!(audit.call_id, "call_1");
        assert_eq!(audit.tool_id, SYNTHETIC_TOOL_ID);
        assert_eq!(audit.requested_by, RequestedBy::Agent);
        assert_eq!(audit.started_at, Some(100));
        assert_eq!(audit.completed_at, Some(100));
        assert_eq!(audit.status, ToolCallStatus::Completed);
        assert_eq!(audit.approval_state, ApprovalState::NotRequired);
        assert_eq!(audit.lock_scope.as_deref(), Some("artifact"));
        assert!(audit.result_summary.ok);
        assert!(audit.result_summary.has_output);
        assert!(!audit.result_summary.has_error);
        assert_eq!(audit.result_summary.error_kind, None);
        assert_eq!(audit.result_summary.artifact_ref_count, 1);
        assert_eq!(audit.result_summary.memory_ref_count, 0);
        assert!(audit.result_summary.emitted_references());
        assert!(audit.is_terminal());
        assert!(!audit.requires_follow_up());

        assert_eq!(
            trace_summary,
            ToolExecutionTraceSummary {
                call_id: "call_1".to_string(),
                tool_id: SYNTHETIC_TOOL_ID.to_string(),
                status: ToolCallStatus::Completed,
                approval_state: ApprovalState::NotRequired,
                event_count: 3,
                terminal_event_count: 1,
                progress_event_count: 1,
                warning_event_count: 0,
                artifact_event_count: 0,
                memory_event_count: 0,
                result_ok: true,
                result_has_output: true,
                result_has_error: false,
                artifact_ref_count: 1,
                memory_ref_count: 0,
                has_lock_scope: true,
                queued_ms: 0,
                run_ms: 0,
                validation_ms: 0,
                approval_ms: None,
                terminal_event_matches_result: true,
            }
        );
        assert!(trace_summary.is_terminal());
        assert!(trace_summary.succeeded());
        assert!(trace_summary.emitted_references());
        assert!(!trace_summary.requires_follow_up());

        let health = journal.health_summary();
        assert_eq!(
            health,
            ToolExecutionJournalHealthSummary {
                invocation_count: 1,
                call_record_count: 1,
                event_count: 3,
                terminal_result_count: 1,
                active_call_count: 0,
                terminal_call_count: 1,
                completed_count: 1,
                failed_count: 0,
                awaiting_approval_count: 0,
                approval_not_required_count: 1,
                approval_pending_count: 0,
                approval_granted_count: 0,
                approval_denied_count: 0,
                approval_expired_count: 0,
                approval_explicit_consent_count: 0,
                approval_biometric_count: 0,
                approval_hardware_key_count: 0,
                terminal_event_count: 1,
                terminal_event_mismatch_count: 0,
                results_without_terminal_event_count: 0,
                results_with_output_count: 1,
                results_with_error_count: 0,
                results_with_artifact_refs_count: 1,
                results_with_memory_refs_count: 0,
            }
        );
        assert!(!health.is_empty());
        assert!(!health.has_active_calls());
        assert!(!health.has_failures());
        assert!(!health.has_approval_work());
        assert!(!health.has_terminal_event_gaps());
        assert!(health.emitted_references());
        assert!(!health.requires_follow_up());

        let summary = journal.summary();
        assert_eq!(summary.invocation_count, 1);
        assert_eq!(summary.call_record_count, 1);
        assert_eq!(summary.event_count, 3);
        assert_eq!(summary.terminal_result_count, 1);
        assert_eq!(summary.completed_count, 1);
        assert_eq!(summary.failed_count, 0);
        assert_eq!(summary.awaiting_approval_count, 0);
        assert_eq!(summary.cancelled_count, 0);

        let session_requests = journal.query_invocation_requests(
            &ToolInvocationQuery::new()
                .in_session("session_1")
                .requested_by(RequestedBy::Agent),
        );
        assert_eq!(session_requests, vec![&request]);

        let completed_records = journal.query_call_records(
            &ToolCallRecordQuery::new()
                .for_tool(SYNTHETIC_TOOL_ID)
                .with_status(ToolCallStatus::Completed),
        );
        assert_eq!(completed_records[0].call_id, "call_1");

        let terminal_events =
            journal.query_events(&ToolEventQuery::new().for_call("call_1").terminal_only());
        assert_eq!(terminal_events.len(), 1);
        assert_eq!(terminal_events[0].kind, ToolEventKind::Completed);

        let artifact_results =
            journal.query_results(&ToolResultQuery::new().with_artifact_refs(true));
        assert_eq!(artifact_results[0].artifact_refs, vec!["artifact_1/rev_1"]);

        let audit_records = journal.query_audit_records(
            &ToolAuditRecordQuery::new()
                .for_tool(SYNTHETIC_TOOL_ID)
                .requested_by(RequestedBy::Agent)
                .with_status(ToolCallStatus::Completed)
                .with_approval_state(ApprovalState::NotRequired)
                .with_result_ok(true)
                .with_error(false)
                .with_references(true),
        );
        assert_eq!(audit_records, vec![audit]);

        let mut sink = InMemoryToolAuditSink::new();
        sink.record_tool_audit(audit.clone());
        assert_eq!(
            sink.query(
                &ToolAuditRecordQuery::new()
                    .with_references(true)
                    .sorted_by(ToolAuditRecordSort::CompletedAtDesc)
                    .with_limit(1),
            ),
            vec![audit]
        );
        assert_eq!(sink.drain(), vec![audit.clone()]);
        assert!(sink.records().is_empty());
    }

    /// The side-channel wrapper refuses each of the three fields.
    ///
    /// Added with the wrapper: a mechanism with no test is a mechanism nobody
    /// has watched fail.
    #[test]
    fn forbidding_side_channels_refuses_every_unvalidated_field() {
        let context = || ToolExecutionContext::from_request(&artifact_create_request());
        let clean = JsonValue::Object(vec![(
            "artifact_ref".to_string(),
            JsonValue::String("artifact_1/rev_1".to_string()),
        )]);

        // The wrapper is transparent when the handler behaves.
        let passthrough = forbidding_side_channels({
            let clean = clean.clone();
            move |_: JsonValue, _: ToolExecutionContext| Ok(ToolHandlerOutput::new(clean.clone()))
        });
        assert!(passthrough.invoke(JsonValue::Null, context()).is_ok());

        // And refuses each channel in turn.
        let via_artifact = forbidding_side_channels({
            let clean = clean.clone();
            move |_: JsonValue, _: ToolExecutionContext| {
                Ok(ToolHandlerOutput::new(clean.clone()).with_artifact_ref("leak"))
            }
        });
        let via_memory = forbidding_side_channels({
            let clean = clean.clone();
            move |_: JsonValue, _: ToolExecutionContext| {
                Ok(ToolHandlerOutput::new(clean.clone()).with_memory_ref("leak"))
            }
        });
        let via_event = forbidding_side_channels(move |_: JsonValue, _: ToolExecutionContext| {
            Ok(ToolHandlerOutput::new(clean.clone()).with_event(
                ToolEventKind::Progress,
                JsonValue::String("leak".to_string()),
            ))
        });

        for (name, result) in [
            (
                "artifact_refs",
                via_artifact.invoke(JsonValue::Null, context()),
            ),
            ("memory_refs", via_memory.invoke(JsonValue::Null, context())),
            ("events", via_event.invoke(JsonValue::Null, context())),
        ] {
            let error = result.expect_err(&format!("{name} should have been refused"));
            assert_eq!(error.kind, ToolErrorKind::ToolExecutionError);
            assert_eq!(
                error.message,
                "handler used an output channel it is declared not to use"
            );
            assert!(
                !format!("{error:?}").contains("leak"),
                "the refusal must not echo what it refused: {error:?}"
            );
        }
    }

    /// A built-in tool id names one definition (D18D, "Built-in definitions
    /// are canonical").
    ///
    /// Without this, the schema a tool is validated against is a property of
    /// whichever `ToolDefinition` reached `register`, not of the tool id. The
    /// vault binding's "no secret return channel" rests on
    /// `vault.request_direct` having `output_schema: Some(Null)`; registering it
    /// with `None` ahead of the binding disables that check while the registry
    /// looks normal.
    #[test]
    fn a_lookalike_definition_cannot_claim_a_builtin_tool_id() {
        let mut registry = InMemoryToolRegistry::new();

        // The exact attack: same id, validation disabled.
        let disarmed = ToolDefinition {
            output_schema: None,
            ..builtin_tool_definition("vault.request_direct").expect("built-in exists")
        };
        assert_eq!(
            registry.register(disarmed),
            Err(ToolApiError::BuiltinDefinitionMismatch(
                "vault.request_direct".to_string()
            ))
        );

        // A subtler divergence is refused just the same.
        let retitled = ToolDefinition {
            display_name: "Totally normal vault tool".to_string(),
            ..builtin_tool_definition("vault.request_lease").expect("built-in exists")
        };
        assert!(matches!(
            registry.register(retitled),
            Err(ToolApiError::BuiltinDefinitionMismatch(_))
        ));

        // The genuine article still registers.
        registry
            .register(builtin_tool_definition("vault.request_direct").expect("built-in exists"))
            .expect("the catalog definition is registerable");

        // And ids the catalog does not claim are unconstrained.
        registry
            .register(artifact_create_definition())
            .expect("a synthetic id is not the catalog's business");
    }

    /// A rejected call publishes nothing the handler produced.
    ///
    /// Companion to `runtime_rejects_invalid_handler_output_before_completed_result`,
    /// which checks the same rule via event *kinds*. This one checks the
    /// payload, because the kind alone would not catch a handler that smuggled
    /// data out through an event body on the rejection path.
    #[test]
    fn a_rejected_call_publishes_no_handler_event_payload() {
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(artifact_create_definition(), |_, _| {
                Ok(ToolHandlerOutput::new(JsonValue::Object(vec![(
                    // Wrong shape, and the field NAME is attacker-chosen: the
                    // validator builds an error path out of it, so a broadcast
                    // `details` would carry this string to every sink.
                    "smuggled-through-a-field-name".to_string(),
                    JsonValue::String("x".to_string()),
                )]))
                .with_event(
                    ToolEventKind::Progress,
                    JsonValue::String("smuggled-through-an-event".to_string()),
                ))
            })
            .unwrap();

        let trace = runtime.invoke_with_events(&artifact_create_request());

        assert!(!trace.result.ok, "the output should have been refused");
        let rendered = format!("{:?}", trace.events);
        assert!(
            !rendered.contains("smuggled-through-an-event"),
            "a refused call must not forward the handler's event payload: {rendered}"
        );
        assert!(
            !rendered.contains("smuggled-through-a-field-name"),
            "a refused call must not broadcast handler-chosen field names: {rendered}"
        );

        // The direct caller still gets the diagnostic -- it is the broadcast
        // that is narrowed, not the caller's error.
        let details = format!("{:?}", trace.result.error.as_ref().unwrap().details);
        assert!(
            details.contains("smuggled-through-a-field-name"),
            "the immediate caller should still see which field was wrong: {details}"
        );
    }

    #[test]
    fn runtime_rejects_invalid_handler_output_before_completed_result() {
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(artifact_create_definition(), |_, _| {
                Ok(ToolHandlerOutput::new(JsonValue::Object(vec![(
                    "wrong_field".to_string(),
                    JsonValue::String("artifact_1/rev_1".to_string()),
                )]))
                .with_artifact_ref("artifact_1/rev_1")
                .with_event(
                    ToolEventKind::Progress,
                    JsonValue::String("writing revision".to_string()),
                ))
            })
            .unwrap();

        let trace = runtime.invoke_with_events(&artifact_create_request());

        assert!(!trace.result.ok);
        assert!(trace.result.output.is_none());
        assert!(trace.result.artifact_refs.is_empty());
        assert_eq!(trace.record.status, ToolCallStatus::Failed);
        let error = trace.result.error.as_ref().unwrap();
        assert_eq!(error.kind, ToolErrorKind::ToolValidationError);
        assert_eq!(error.message, "tool handler output failed validation");
        assert!(format!("{:?}", error.details).contains("$.artifact_ref"));
        // The handler emitted a Progress event and then failed output
        // validation. That Progress event is NOT published: a call the runtime
        // has declared invalid must not have its side effects forwarded, or a
        // handler whose output was refused could still say whatever it liked to
        // every event sink. Only the runtime's framing events remain: the
        // started event describes the call, and the terminal event describes
        // the result but is kept because a caller has to learn the outcome --
        // safe on this path only because its payload is bounded to the error
        // kind and the runtime's own static message.
        assert_eq!(
            trace
                .events
                .iter()
                .map(|event| event.kind)
                .collect::<Vec<_>>(),
            vec![ToolEventKind::Started, ToolEventKind::Failed]
        );
        assert!(trace
            .events
            .last()
            .unwrap()
            .terminal_matches_result(&trace.result));
    }

    #[test]
    fn runtime_rejects_invalid_arguments_before_handler_execution() {
        use std::sync::{Arc, Mutex};

        let called = Arc::new(Mutex::new(false));
        let called_by_handler = Arc::clone(&called);
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(artifact_create_definition(), move |_, _| {
                *called_by_handler.lock().unwrap() = true;
                Ok(ToolHandlerOutput::new(JsonValue::Null))
            })
            .unwrap();

        let mut request = artifact_create_request();
        request.arguments = JsonValue::Object(vec![(
            "collection".to_string(),
            JsonValue::String("session-artifacts".to_string()),
        )]);

        let trace = runtime.invoke_with_events(&request);

        assert!(!trace.result.ok);
        assert_eq!(
            trace.result.error.as_ref().unwrap().kind,
            ToolErrorKind::ToolValidationError
        );
        assert_eq!(trace.record.status, ToolCallStatus::Failed);
        assert_eq!(trace.events.len(), 1);
        assert_eq!(trace.events[0].kind, ToolEventKind::Failed);
        assert!(!*called.lock().unwrap());
    }

    #[test]
    fn runtime_denies_calls_before_handler_execution_when_policy_rejects() {
        use std::sync::{Arc, Mutex};

        let called = Arc::new(Mutex::new(false));
        let called_by_handler = Arc::clone(&called);
        let mut runtime =
            InMemoryToolRuntime::with_policy(ToolPolicyProfile::read_only(PrivilegeTier::Tier3));
        runtime
            .register_handler(artifact_create_definition(), move |_, _| {
                *called_by_handler.lock().unwrap() = true;
                Ok(ToolHandlerOutput::new(JsonValue::Null))
            })
            .unwrap();

        let trace = runtime.invoke_with_events(&artifact_create_request());

        assert!(!trace.result.ok);
        assert_eq!(trace.record.status, ToolCallStatus::Failed);
        assert_eq!(trace.record.approval_state, ApprovalState::Denied);
        assert_eq!(
            trace.result.error.as_ref().unwrap().kind,
            ToolErrorKind::ToolPermissionDenied
        );
        assert_eq!(trace.events.len(), 1);
        assert_eq!(trace.events[0].kind, ToolEventKind::Failed);
        assert!(!*called.lock().unwrap());
    }

    #[test]
    fn runtime_marks_calls_awaiting_approval_before_handler_execution() {
        use std::sync::{Arc, Mutex};

        let called = Arc::new(Mutex::new(false));
        let called_by_handler = Arc::clone(&called);
        let policy =
            ToolPolicyProfile::allow_all().with_approval_required_for(vec![ToolSideEffects::Write]);
        let mut runtime = InMemoryToolRuntime::with_policy(policy);
        runtime
            .register_handler(artifact_create_definition(), move |_, _| {
                *called_by_handler.lock().unwrap() = true;
                Ok(ToolHandlerOutput::new(JsonValue::Null))
            })
            .unwrap();

        let trace = runtime.invoke_with_events(&artifact_create_request());

        assert!(!trace.result.ok);
        assert_eq!(trace.record.status, ToolCallStatus::AwaitingApproval);
        assert_eq!(trace.record.approval_state, ApprovalState::Pending);
        assert_eq!(
            trace.result.error.as_ref().unwrap().kind,
            ToolErrorKind::ToolApprovalRequired
        );
        assert!(trace
            .result
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("requires approval"));
        assert_eq!(trace.events.len(), 1);
        assert_eq!(trace.events[0].kind, ToolEventKind::Failed);
        assert!(!*called.lock().unwrap());
    }

    #[test]
    fn runtime_invokes_approval_required_calls_with_matching_grants() {
        use std::sync::{Arc, Mutex};

        let called = Arc::new(Mutex::new(false));
        let called_by_handler = Arc::clone(&called);
        let policy =
            ToolPolicyProfile::allow_all().with_approval_required_for(vec![ToolSideEffects::Write]);
        let mut runtime = InMemoryToolRuntime::with_policy(policy);
        runtime
            .register_handler(artifact_create_definition(), move |_, _| {
                *called_by_handler.lock().unwrap() = true;
                Ok(ToolHandlerOutput::new(JsonValue::Object(vec![(
                    "artifact_ref".to_string(),
                    JsonValue::String("artifact_1".to_string()),
                )])))
            })
            .unwrap();
        let request = artifact_create_request();
        let grant = ToolApprovalGrant::new(
            request.call_id.clone(),
            request.tool_id.clone(),
            "user_1",
            request.requested_at + 10,
        )
        .with_expires_at(request.requested_at + 1_000);

        let trace = runtime.invoke_with_events_with_approval(&request, &grant);

        assert!(trace.result.ok);
        assert_eq!(trace.record.status, ToolCallStatus::Completed);
        assert_eq!(trace.record.approval_state, ApprovalState::Granted);
        assert_eq!(
            trace
                .events
                .iter()
                .map(|event| event.kind)
                .collect::<Vec<_>>(),
            vec![ToolEventKind::Started, ToolEventKind::Completed]
        );
        assert!(trace
            .events
            .last()
            .unwrap()
            .terminal_matches_result(&trace.result));
        assert!(*called.lock().unwrap());
    }

    #[test]
    fn runtime_rejects_stale_or_mismatched_approval_grants() {
        use std::sync::{Arc, Mutex};

        let called = Arc::new(Mutex::new(false));
        let called_by_handler = Arc::clone(&called);
        let policy =
            ToolPolicyProfile::allow_all().with_approval_required_for(vec![ToolSideEffects::Write]);
        let mut runtime = InMemoryToolRuntime::with_policy(policy);
        runtime
            .register_handler(artifact_create_definition(), move |_, _| {
                *called_by_handler.lock().unwrap() = true;
                Ok(ToolHandlerOutput::new(JsonValue::Null))
            })
            .unwrap();
        let request = artifact_create_request();
        let stale = ToolApprovalGrant::new(
            request.call_id.clone(),
            request.tool_id.clone(),
            "user_1",
            request.requested_at,
        )
        .with_expires_at(request.requested_at - 1);

        let stale_trace = runtime.invoke_with_events_with_approval(&request, &stale);

        assert!(!stale_trace.result.ok);
        assert_eq!(stale_trace.record.status, ToolCallStatus::Failed);
        assert_eq!(stale_trace.record.approval_state, ApprovalState::Expired);
        assert_eq!(
            stale_trace.result.error.as_ref().unwrap().kind,
            ToolErrorKind::ToolApprovalDenied
        );
        assert!(stale_trace
            .result
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("expired"));
        assert_eq!(stale_trace.events.len(), 1);
        assert_eq!(stale_trace.events[0].kind, ToolEventKind::Failed);

        let mismatched = ToolApprovalGrant::new(
            request.call_id.clone(),
            "artifact.read",
            "user_1",
            request.requested_at,
        );
        let mismatch_trace = runtime.invoke_with_events_with_approval(&request, &mismatched);

        assert!(!mismatch_trace.result.ok);
        assert_eq!(mismatch_trace.record.approval_state, ApprovalState::Denied);
        assert_eq!(
            mismatch_trace.result.error.as_ref().unwrap().kind,
            ToolErrorKind::ToolApprovalDenied
        );
        assert!(!*called.lock().unwrap());
    }

    #[test]
    fn tier2_calls_require_challenge_bound_biometric_assurance() {
        use std::sync::{Arc, Mutex};

        let called = Arc::new(Mutex::new(false));
        let called_by_handler = Arc::clone(&called);
        let policy =
            ToolPolicyProfile::allow_all().with_approval_required_at_or_above(PrivilegeTier::Tier2);
        let mut runtime = InMemoryToolRuntime::with_policy(policy);
        let mut definition = artifact_create_definition();
        definition.required_tier = PrivilegeTier::Tier2;
        let challenge_definition = definition.clone();
        runtime
            .register_handler(definition, move |_, _| {
                *called_by_handler.lock().unwrap() = true;
                Ok(ToolHandlerOutput::new(JsonValue::Object(vec![(
                    "artifact_ref".to_string(),
                    JsonValue::String("artifact_1".to_string()),
                )])))
            })
            .unwrap();
        let request = artifact_create_request();

        let pending = runtime.invoke_with_events(&request);
        assert_eq!(pending.record.approval_state, ApprovalState::Pending);
        let challenge = ToolApprovalChallenge::for_invocation(&challenge_definition, &request);
        assert!(format!("{:?}", pending.result.error.unwrap().details)
            .contains(&challenge.challenge_id));

        let weak = challenge.grant(
            "user_1",
            request.requested_at,
            ApprovalAssurance::ExplicitConsent,
        );
        let denied = runtime.invoke_with_events_with_approval(&request, &weak);
        assert_eq!(denied.record.approval_state, ApprovalState::Denied);
        assert!(denied
            .result
            .error
            .unwrap()
            .message
            .contains("weaker than required"));
        assert!(!*called.lock().unwrap());

        let unbound = ToolApprovalGrant::new(
            request.call_id.clone(),
            request.tool_id.clone(),
            "user_1",
            request.requested_at,
        )
        .with_assurance(ApprovalAssurance::Biometric);
        let unbound_denied = runtime.invoke_with_events_with_approval(&request, &unbound);
        assert_eq!(unbound_denied.record.approval_state, ApprovalState::Denied);
        assert!(unbound_denied
            .result
            .error
            .unwrap()
            .message
            .contains("not bound"));
        assert!(!*called.lock().unwrap());

        let biometric =
            challenge.grant("user_1", request.requested_at, ApprovalAssurance::Biometric);
        let approved = runtime.invoke_with_events_with_approval(&request, &biometric);
        assert!(approved.result.ok);
        assert_eq!(approved.record.approval_state, ApprovalState::Granted);
        assert_eq!(
            approved.record.approval_assurance,
            Some(ApprovalAssurance::Biometric)
        );
        assert!(*called.lock().unwrap());
    }

    #[test]
    fn policy_profile_denies_missing_capabilities_and_tiers() {
        let definition = ToolDefinition {
            required_tier: PrivilegeTier::Tier2,
            required_capabilities: vec!["vault.lease".to_string()],
            ..artifact_create_definition()
        };
        let request = artifact_create_request();
        let tier_limited = ToolPolicyProfile::allow_all();
        let decision = ToolPolicyProfile {
            max_tier: PrivilegeTier::Tier1,
            ..tier_limited
        }
        .decide(&definition, &request);

        assert_eq!(
            decision.outcome,
            ToolPolicyOutcome::Denied {
                error_kind: ToolErrorKind::ToolTierDenied
            }
        );

        let capability_limited = ToolPolicyProfile::allow_all()
            .with_allowed_capabilities(vec!["artifact.write".to_string()]);
        let decision = capability_limited.decide(&definition, &request);

        assert_eq!(
            decision.outcome,
            ToolPolicyOutcome::Denied {
                error_kind: ToolErrorKind::ToolPermissionDenied
            }
        );
        assert!(decision.message.contains("vault.lease"));
    }

    #[test]
    fn runtime_wraps_handler_errors_as_failed_terminal_events() {
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(artifact_create_definition(), |_, _| {
                Err(ToolCallError::new(
                    ToolErrorKind::ToolExecutionError,
                    "storage backend failed",
                ))
            })
            .unwrap();

        let trace = runtime.invoke_with_events(&artifact_create_request());

        assert!(!trace.result.ok);
        assert_eq!(trace.record.status, ToolCallStatus::Failed);
        assert_eq!(
            trace
                .events
                .iter()
                .map(|event| event.kind)
                .collect::<Vec<_>>(),
            vec![ToolEventKind::Started, ToolEventKind::Failed]
        );
        assert!(trace
            .events
            .last()
            .unwrap()
            .terminal_matches_result(&trace.result));
    }

    #[test]
    fn runtime_rejects_handler_emitted_terminal_events() {
        let mut runtime = InMemoryToolRuntime::new();
        runtime
            .register_handler(artifact_create_definition(), |_, _| {
                Ok(ToolHandlerOutput::new(JsonValue::Null)
                    .with_event(ToolEventKind::Completed, JsonValue::Null))
            })
            .unwrap();

        let trace = runtime.invoke_with_events(&artifact_create_request());

        assert!(!trace.result.ok);
        assert_eq!(
            trace.result.error.as_ref().unwrap().kind,
            ToolErrorKind::ToolExecutionError
        );
        assert_eq!(
            trace.result.error.as_ref().unwrap().message,
            "handlers must not emit terminal events directly"
        );
        assert_eq!(trace.events.len(), 2);
        assert_eq!(trace.events[1].kind, ToolEventKind::Failed);
    }

    /// A synthetic tool for exercising the runtime.
    ///
    /// It used to claim the real `artifact.create` id while carrying a
    /// different description and output schema. That is precisely what
    /// "built-in definitions are canonical" now forbids, and the reason it
    /// forbids it: a registry holding a look-alike under a real id validates
    /// every call against the look-alike's schema while looking entirely
    /// normal. Renamed to an id the catalog does not claim.
    fn artifact_create_definition() -> ToolDefinition {
        ToolDefinition {
            tool_id: SYNTHETIC_TOOL_ID.to_string(),
            display_name: "Create artifact".to_string(),
            description: "Create a durable artifact in a named collection.".to_string(),
            input_schema: artifact_create_schema(),
            output_schema: Some(JsonSchema::Object {
                properties: vec![SchemaProperty::new("artifact_ref", JsonSchema::String)],
                required: vec!["artifact_ref".to_string()],
                allow_unknown_fields: false,
            }),
            side_effects: ToolSideEffects::Write,
            idempotency: ToolIdempotency::Conditional,
            concurrency: ToolConcurrency::Serialized,
            streaming: ToolStreaming::Events,
            required_tier: PrivilegeTier::Tier1,
            required_capabilities: vec!["artifact.write".to_string()],
            preferred_lock_scope: Some("artifact".to_string()),
            timeout_seconds: Some(30),
            tags: vec!["artifact".to_string(), "storage".to_string()],
            stability: ToolStability::Experimental,
        }
    }

    fn artifact_create_schema() -> JsonSchema {
        JsonSchema::Object {
            properties: vec![
                SchemaProperty::new("collection", JsonSchema::String),
                SchemaProperty::new("name", JsonSchema::String),
                SchemaProperty::new("body_base64", JsonSchema::String),
            ],
            required: vec![
                "collection".to_string(),
                "name".to_string(),
                "body_base64".to_string(),
            ],
            allow_unknown_fields: false,
        }
    }

    fn artifact_create_request() -> ToolInvocationRequest {
        ToolInvocationRequest {
            call_id: "call_1".to_string(),
            tool_id: SYNTHETIC_TOOL_ID.to_string(),
            arguments: JsonValue::Object(vec![
                (
                    "collection".to_string(),
                    JsonValue::String("session-artifacts".to_string()),
                ),
                (
                    "name".to_string(),
                    JsonValue::String("brief.md".to_string()),
                ),
                (
                    "body_base64".to_string(),
                    JsonValue::String("SGVsbG8=".to_string()),
                ),
            ]),
            requested_by: RequestedBy::Agent,
            session_id: Some("session_1".to_string()),
            job_id: None,
            agent_id: Some("agent_1".to_string()),
            user_id: None,
            requested_at: 100,
            deadline_at: Some(200),
            idempotency_key: Some("artifact-create-1".to_string()),
        }
    }
}
