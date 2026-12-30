use std::{collections::BTreeSet, error::Error as StdError, fmt};

use coding_adventures_json_parser::try_parse_json;
use coding_adventures_json_value::{from_ast, JsonValue};
use matrix_ir::{Graph, IrError, Op, Tensor, TensorId};

use crate::{
    decode_graph_value, expect_array, expect_object, expect_string, expect_u64, get_field,
    graph_to_json_value, serialize, u32_v, Error,
};

/// Version of the inference binding envelope, independent of MatrixIR.
pub const INFERENCE_MANIFEST_VERSION: u32 = 1;

const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
const MAX_SYNTAX_BYTES: usize = 256 * 1024;
const MAX_TABLE_ROWS: usize = 2_048;
const MAX_BINDINGS: usize = 256;
const MAX_NAME_BYTES: usize = 128;
const MAX_RANK: usize = 16;
const MAX_OPERAND_ITEMS: usize = 16_384;
const MAX_TENSOR_BYTES: u64 = 16 * 1024 * 1024;
const MAX_LOGICAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_LITERAL_BYTES: usize = 512 * 1024;

/// Refusal to construct or decode one frozen inference artifact.
#[derive(Debug, PartialEq)]
pub enum InferenceManifestError {
    /// Document text or its non-string syntax exceeds the V1 budget.
    DocumentLimit,
    /// The inline graph exceeds a V1 shape, table or storage bound.
    GraphLimit,
    /// The wrapper version is not supported.
    UnsupportedVersion(u64),
    /// The wrapper or inline MatrixIR value does not match its JSON schema.
    Json(Error),
    /// Names are invalid or the list disagrees with the graph declaration.
    InvalidBindings {
        direction: &'static str,
        reason: &'static str,
    },
    /// A declaration disagrees with its table entry or producer.
    InvalidDeclarations,
    /// A reduction lists the same axis more than once.
    DuplicateReductionAxis,
    /// MatrixIR rejected the operation, shape or value references.
    InvalidGraph(IrError),
}

impl fmt::Display for InferenceManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DocumentLimit => write!(f, "inference manifest exceeds the JSON budget"),
            Self::GraphLimit => write!(f, "inference manifest exceeds the graph budget"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported inference manifest version {version}")
            }
            Self::Json(error) => error.fmt(f),
            Self::InvalidBindings { direction, reason } => {
                write!(f, "invalid {direction} bindings: {reason}")
            }
            Self::InvalidDeclarations => write!(f, "invalid MatrixIR tensor declarations"),
            Self::DuplicateReductionAxis => write!(f, "reduction axis occurs more than once"),
            Self::InvalidGraph(error) => write!(f, "invalid MatrixIR graph: {error:?}"),
        }
    }
}

impl StdError for InferenceManifestError {}

impl From<Error> for InferenceManifestError {
    fn from(error: Error) -> Self {
        Self::Json(error)
    }
}

/// One caller-visible name and its existing MatrixIR tensor declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InferenceBinding<'a> {
    pub name: &'a str,
    pub tensor: &'a Tensor,
    /// Exact byte extent of a single little-endian tensor payload.
    pub byte_len: u64,
}

/// Refusal to bind one invocation's payloads to a validated manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InferenceBindingError {
    /// The supplied name is absent from the input namespace.
    UnknownInput { supplied_index: usize },
    /// The input was already supplied at an earlier position.
    DuplicateInput {
        supplied_index: usize,
        input_index: usize,
    },
    /// No payload was supplied for the input at this graph position.
    MissingInput { input_index: usize },
    /// An input's payload length differs from its tensor byte extent.
    InputLength {
        input_index: usize,
        expected: u64,
        actual: usize,
    },
    /// The runtime returned a different number of outputs than declared.
    OutputCount { expected: usize, actual: usize },
    /// An output's payload length differs from its tensor byte extent.
    OutputLength {
        output_index: usize,
        expected: u64,
        actual: usize,
    },
}

impl fmt::Display for InferenceBindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::UnknownInput { supplied_index } => {
                write!(
                    f,
                    "unknown input name at supplied position {supplied_index}"
                )
            }
            Self::DuplicateInput {
                supplied_index,
                input_index,
            } => {
                write!(
                    f,
                    "input {input_index} repeated at supplied position {supplied_index}"
                )
            }
            Self::MissingInput { input_index } => write!(f, "input {input_index} is missing"),
            Self::InputLength {
                input_index,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "input {input_index} requires {expected} bytes and received {actual}"
                )
            }
            Self::OutputCount { expected, actual } => {
                write!(f, "expected {expected} outputs and received {actual}")
            }
            Self::OutputLength {
                output_index,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "output {output_index} requires {expected} bytes and received {actual}"
                )
            }
        }
    }
}

impl StdError for InferenceBindingError {}

/// One named output with its borrowed, extent-checked little-endian payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedInferenceOutput<'manifest, 'data> {
    pub binding: InferenceBinding<'manifest>,
    pub bytes: &'data [u8],
}

/// Owned graph and ordered names for frozen inference in another runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InferenceManifest {
    graph: Graph,
    input_names: Vec<String>,
    output_names: Vec<String>,
}

impl InferenceManifest {
    /// Validate and bind names to an owned graph. Input and output names
    /// are separate namespaces. Outputs may alias an existing tensor.
    pub fn new(
        graph: Graph,
        input_names: Vec<String>,
        output_names: Vec<String>,
    ) -> Result<Self, InferenceManifestError> {
        validate_names("input", &input_names, graph.inputs.len())?;
        validate_names("output", &output_names, graph.outputs.len())?;
        validate_graph(&graph)?;
        Ok(Self {
            graph,
            input_names,
            output_names,
        })
    }

    /// Borrow the immutable canonical graph for the caller's runtime.
    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Bind names and byte extents in the graph's input order.
    pub fn input_bindings(&self) -> impl ExactSizeIterator<Item = InferenceBinding<'_>> {
        self.input_names
            .iter()
            .zip(&self.graph.inputs)
            .map(|(name, tensor)| binding(name, tensor))
    }

    /// Bind names and byte extents in the graph's output order.
    pub fn output_bindings(&self) -> impl ExactSizeIterator<Item = InferenceBinding<'_>> {
        self.output_names
            .iter()
            .zip(&self.graph.outputs)
            .map(|(name, id)| binding(name, &self.graph.tensors[id.0 as usize]))
    }

    /// Borrow exactly one payload per input and return them in graph input order.
    /// The supplied pairs may be in any order. Name matching is case-sensitive.
    pub fn bind_inputs<'data>(
        &self,
        inputs: &[(&str, &'data [u8])],
    ) -> Result<Vec<&'data [u8]>, InferenceBindingError> {
        use InferenceBindingError::{DuplicateInput, InputLength, MissingInput, UnknownInput};

        let mut ordered = vec![None; self.input_names.len()];
        for (supplied_index, &(name, bytes)) in inputs.iter().enumerate() {
            let input_index = self
                .input_names
                .iter()
                .position(|expected| expected == name)
                .ok_or(UnknownInput { supplied_index })?;
            let slot = &mut ordered[input_index];
            if slot.is_some() {
                return Err(DuplicateInput {
                    supplied_index,
                    input_index,
                });
            }
            let expected = binding(name, &self.graph.inputs[input_index]).byte_len;
            let actual = bytes.len();
            if usize::try_from(expected) != Ok(actual) {
                return Err(InputLength {
                    input_index,
                    expected,
                    actual,
                });
            }
            *slot = Some(bytes);
        }
        ordered
            .into_iter()
            .enumerate()
            .map(|(input_index, bytes)| bytes.ok_or(MissingInput { input_index }))
            .collect()
    }

    /// Attach the existing output names to positional runtime payloads.
    /// The result is returned only after every count and byte-extent check.
    pub fn bind_outputs<'manifest, 'data>(
        &'manifest self,
        outputs: &'data [impl AsRef<[u8]>],
    ) -> Result<Vec<NamedInferenceOutput<'manifest, 'data>>, InferenceBindingError> {
        use InferenceBindingError::{OutputCount, OutputLength};

        let bindings = self.output_bindings();
        let expected = bindings.len();
        let actual = outputs.len();
        if actual != expected {
            return Err(OutputCount { expected, actual });
        }
        bindings
            .zip(outputs)
            .enumerate()
            .map(|(output_index, (binding, output))| {
                let bytes = output.as_ref();
                let expected = binding.byte_len;
                let actual = bytes.len();
                if usize::try_from(expected) != Ok(actual) {
                    return Err(OutputLength {
                        output_index,
                        expected,
                        actual,
                    });
                }
                Ok(NamedInferenceOutput { binding, bytes })
            })
            .collect()
    }
}

fn binding<'a>(name: &'a str, tensor: &'a Tensor) -> InferenceBinding<'a> {
    InferenceBinding {
        name,
        tensor,
        byte_len: tensor
            .shape
            .byte_size(tensor.dtype)
            .expect("manifest tensor was validated"),
    }
}

/// Encode the V1 wrapper with the existing MatrixIR JSON object inline.
pub fn encode_inference_manifest(
    manifest: &InferenceManifest,
) -> Result<String, InferenceManifestError> {
    let names =
        |names: &[String]| JsonValue::Array(names.iter().cloned().map(JsonValue::String).collect());
    let value = JsonValue::Object(vec![
        ("manifest_version".into(), u32_v(INFERENCE_MANIFEST_VERSION)),
        ("graph".into(), graph_to_json_value(&manifest.graph)),
        ("input_names".into(), names(&manifest.input_names)),
        ("output_names".into(), names(&manifest.output_names)),
    ]);
    let text = serialize(&value).map_err(|error| Error::JsonSyntax {
        message: error.to_string(),
    })?;
    check_document_budget(&text)?;
    Ok(text)
}

/// Decode one bounded V1 wrapper and validate the embedded logical graph.
pub fn decode_inference_manifest(text: &str) -> Result<InferenceManifest, InferenceManifestError> {
    check_document_budget(text)?;
    let value = {
        let ast = try_parse_json(text).map_err(|message| Error::JsonSyntax { message })?;
        from_ast(&ast).map_err(|error| Error::JsonSyntax {
            message: error.message,
        })?
    };
    check_object_keys(&value)?;
    let fields = expect_object(&value, "/")?;
    // Exactly four fields plus presence of all required names also refuses
    // duplicates and extra fields without changing the legacy graph parser.
    if fields.len() != 4 {
        return Err(Error::SchemaMismatch {
            path: "/".into(),
            reason: "expected four manifest fields".into(),
        }
        .into());
    }
    let version = expect_u64(
        get_field(fields, "manifest_version", "/")?,
        "/manifest_version",
    )?;
    if version != u64::from(INFERENCE_MANIFEST_VERSION) {
        return Err(InferenceManifestError::UnsupportedVersion(version));
    }
    let graph = get_field(fields, "graph", "/")?;
    let input_names = decode_names(get_field(fields, "input_names", "/")?, "input")?;
    let output_names = decode_names(get_field(fields, "output_names", "/")?, "output")?;
    let manifest = InferenceManifest::new(decode_graph_value(graph)?, input_names, output_names)?;
    check_graph_fields(graph, &graph_to_json_value(manifest.graph()))?;
    Ok(manifest)
}

// The legacy decoder has already checked field values. Match the encoder's
// object structure without comparing member order or normalized values.
fn check_graph_fields(actual: &JsonValue, canonical: &JsonValue) -> Result<(), Error> {
    match (actual, canonical) {
        (JsonValue::Object(actual), JsonValue::Object(expected)) => {
            for (name, value) in actual {
                let field = expected
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, field)| field)
                    .ok_or_else(|| Error::SchemaMismatch {
                        path: "/graph".into(),
                        reason: format!("unknown embedded MatrixIR field {name:?}"),
                    })?;
                check_graph_fields(value, field)?;
            }
        }
        (JsonValue::Array(actual), JsonValue::Array(expected)) => {
            for (value, field) in actual.iter().zip(expected) {
                check_graph_fields(value, field)?;
            }
        }
        _ => {}
    }
    Ok(())
}

// The legacy decoder accepts duplicate object fields. The wrapper refuses
// them throughout so readers that use first-wins and last-wins semantics
// cannot disagree about the frozen calculation.
fn check_object_keys(value: &JsonValue) -> Result<(), InferenceManifestError> {
    match value {
        JsonValue::Object(fields) => {
            let mut seen = BTreeSet::new();
            for (key, child) in fields {
                if !seen.insert(key.as_str()) {
                    return Err(Error::SchemaMismatch {
                        path: "/".into(),
                        reason: "duplicate JSON object field".into(),
                    }
                    .into());
                }
                check_object_keys(child)?;
            }
        }
        JsonValue::Array(items) => {
            for item in items {
                check_object_keys(item)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn decode_names(
    value: &JsonValue,
    direction: &'static str,
) -> Result<Vec<String>, InferenceManifestError> {
    let values = expect_array(value, direction)?;
    if values.len() > MAX_BINDINGS {
        return Err(invalid_binding(direction, "too many names"));
    }
    values
        .iter()
        .map(|item| {
            let name = expect_string(item, direction)?;
            if !portable_name(name) {
                return Err(invalid_binding(
                    direction,
                    "expected a portable ASCII label",
                ));
            }
            Ok(name.to_owned())
        })
        .collect()
}

// Keep identity independent of the string equality rules in the host
// language. Unicode-canonical equivalents need a separate binding policy.
fn portable_name(name: &str) -> bool {
    (1..=MAX_NAME_BYTES).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn invalid_binding(direction: &'static str, reason: &'static str) -> InferenceManifestError {
    InferenceManifestError::InvalidBindings { direction, reason }
}

fn validate_names(
    direction: &'static str,
    names: &[String],
    expected: usize,
) -> Result<(), InferenceManifestError> {
    if names.len() != expected
        || names.len() > MAX_BINDINGS
        || (direction == "output" && names.is_empty())
    {
        return Err(invalid_binding(
            direction,
            "name count does not match the graph",
        ));
    }
    let mut unique = BTreeSet::new();
    for name in names {
        if !portable_name(name) {
            return Err(invalid_binding(
                direction,
                "expected a portable ASCII label",
            ));
        }
        if !unique.insert(name.as_str()) {
            return Err(invalid_binding(direction, "duplicate name"));
        }
    }
    Ok(())
}

fn check_document_budget(text: &str) -> Result<(), InferenceManifestError> {
    if text.len() > MAX_DOCUMENT_BYTES {
        return Err(InferenceManifestError::DocumentLimit);
    }
    // Large hex strings need few JSON tokens. Counting syntax outside
    // strings bounds tokenizer/AST growth without interpreting the JSON.
    let mut quoted = false;
    let mut escaped = false;
    let mut syntax = 0;
    for byte in text.bytes() {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else if !byte.is_ascii_whitespace() {
            syntax += 1;
            if syntax > MAX_SYNTAX_BYTES {
                return Err(InferenceManifestError::DocumentLimit);
            }
            quoted = byte == b'"';
        }
    }
    Ok(())
}

fn validate_graph(graph: &Graph) -> Result<(), InferenceManifestError> {
    use InferenceManifestError::{GraphLimit, InvalidDeclarations};
    if [graph.tensors.len(), graph.ops.len(), graph.constants.len()]
        .into_iter()
        .any(|len| len > MAX_TABLE_ROWS)
    {
        return Err(GraphLimit);
    }

    let mut sizes = Vec::with_capacity(graph.tensors.len());
    for tensor in &graph.tensors {
        if tensor.shape.rank() > MAX_RANK {
            return Err(GraphLimit);
        }
        let size = tensor
            .shape
            .byte_size(tensor.dtype)
            .filter(|&n| n <= MAX_TENSOR_BYTES)
            .ok_or(GraphLimit)?;
        sizes.push(size);
    }
    if sizes.iter().sum::<u64>() > MAX_LOGICAL_BYTES {
        return Err(GraphLimit);
    }

    let mut produced = vec![false; graph.tensors.len()];
    for input in &graph.inputs {
        if input.id.0 as usize >= graph.inputs.len() || graph.tensor(input.id) != Some(input) {
            return Err(InvalidDeclarations);
        }
        introduce(&mut produced, input.id)?;
    }
    let mut literal_bytes = 0_usize;
    for constant in &graph.constants {
        if graph.tensor(constant.tensor.id) != Some(&constant.tensor) {
            return Err(InvalidDeclarations);
        }
        literal_bytes = literal_bytes
            .checked_add(constant.bytes.len())
            .filter(|&n| n <= MAX_LITERAL_BYTES)
            .ok_or(GraphLimit)?;
        introduce(&mut produced, constant.tensor.id)?;
    }

    let mut operand_items = 0_usize;
    for op in &graph.ops {
        let count = match op {
            Op::ReduceSum { axes, .. }
            | Op::ReduceMax { axes, .. }
            | Op::ReduceMean { axes, .. } => {
                if axes.len() > MAX_RANK {
                    return Err(GraphLimit);
                }
                if axes
                    .iter()
                    .enumerate()
                    .any(|(i, axis)| axes[..i].contains(axis))
                {
                    return Err(InferenceManifestError::DuplicateReductionAxis);
                }
                axes.len()
            }
            Op::Transpose { perm, .. } => perm.len(),
            Op::Reshape { new_shape, .. } => new_shape.rank(),
            Op::Broadcast { target_shape, .. } => target_shape.rank(),
            Op::Concat { inputs, .. } => inputs.len(),
            _ => 0,
        };
        operand_items = operand_items
            .checked_add(count)
            .filter(|&n| n <= MAX_OPERAND_ITEMS)
            .ok_or(GraphLimit)?;
        introduce(&mut produced, op.output())?;
    }
    if produced.contains(&false) {
        return Err(InvalidDeclarations);
    }

    graph
        .validate()
        .map_err(InferenceManifestError::InvalidGraph)?;
    // Repeated outputs have distinct result positions even when they
    // alias storage in the graph. Bound the caller's requested readback.
    if graph
        .outputs
        .iter()
        .map(|id| sizes[id.0 as usize])
        .sum::<u64>()
        > MAX_LOGICAL_BYTES
    {
        return Err(GraphLimit);
    }
    Ok(())
}

fn introduce(produced: &mut [bool], id: TensorId) -> Result<(), InferenceManifestError> {
    let already = produced
        .get_mut(id.0 as usize)
        .ok_or(InferenceManifestError::InvalidDeclarations)?;
    if std::mem::replace(already, true) {
        return Err(InferenceManifestError::InvalidDeclarations);
    }
    Ok(())
}
