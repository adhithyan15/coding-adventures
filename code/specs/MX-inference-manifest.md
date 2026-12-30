# MatrixIR inference manifest V1

An inference manifest carries a frozen [MatrixIR](MX01-matrix-ir.md) graph
and names its inputs and outputs for a caller in another language. A
trainer owns its architecture-specific checkpoints. Export freezes the
weights as MatrixIR constants. An inference caller can load the graph
without a trainer, its checkpoint decoder, or its optimizer state.

## Wire and bindings

A manifest is one UTF-8 JSON object with four required keys. The version
is the integer `1`. The inline graph uses the existing
[matrix-ir-json schema](../packages/rust/matrix-ir-json/README.md),
including its own integer `matrix_ir_version`.

| Field | Meaning |
|---|---|
| `manifest_version` | Version of these named bindings. |
| `graph` | Frozen MatrixIR JSON object. |
| `input_names` | Names in the order of `graph.inputs`. |
| `output_names` | Names in the order of `graph.outputs`. |

Each name is 1 to 128 ASCII bytes from `A–Z`, `a–z`, `0–9`, `_`, `-`
and `.`. Names are case-sensitive and unique within each direction.
The alphabet keeps name equality consistent across language runtimes,
including runtimes that compare Unicode strings in normalized form. An input and an output
may share a name. Several output names may refer to the same tensor ID
and retain their individual positions. A graph may have zero inputs.
At least one output is required.

The Rust `matrix-ir-json` package exposes
`InferenceManifest::new(graph, input_names, output_names)`,
`decode_inference_manifest` and `encode_inference_manifest`. Read-only
accessors expose the graph and ordered input and output bindings.
Each binding provides its name, tensor declaration, and byte length
derived from the declared dtype and shape. Scalar and zero-extent shape
semantics are those of MatrixIR. The graph fixes the batch and all other
extents. Parameter provenance, training state and device choice are
outside the manifest. Languages can use this metadata with their
existing native MatrixIR execution APIs.

## Admission

This version limits JSON text to 2 MiB and non-whitespace syntax
outside quoted strings, plus their opening quotes, to 256 KiB.
Each graph table is limited to 2,048 records. Each binding
direction has at most 256 entries. Tensor ranks are at most 16.
One tensor may describe up to 16 MiB, the tensor table up to 64 MiB
of logical storage, and the stored literal byte arrays up to 512 KiB.
Output bindings may request up to 64 MiB in total, counting aliases at
each requested position.
Variable-length operand lists carry at most 16,384 items in aggregate.
Explicit reduction axes must be distinct. The limits apply to this
container only. They estimate neither executor resident memory nor
kernel work.

Decode first checks the document budget, then rejects unsupported
versions and invalid names or counts. V1 closes the wrapper and every
embedded object to the fields emitted by the canonical MatrixIR JSON
encoder for the declared record or operation kind. It rejects unknown
and repeated member names. Object member order is immaterial, and
the legacy decoder's value forms, including either case for hexadecimal
digits, are accepted. Graph admission checks input and literal
declarations against the tensor table, refuses duplicate producers and
unproduced tensor entries, and calls MatrixIR semantic validation. Input IDs occupy the
lowest contiguous ID block, with declaration order carried explicitly.
Graph encoders and decoders used outside this manifest retain their
existing contracts. The manifest preserves owned constant bytes without
normalizing the floating-point values they represent.

An inference consumer validates each caller payload against its
binding, including any additional numeric constraints of that model.
For example, the native LSTM adapter bounds samples to finite F32
values in [−2, 2]. The consumer passes positional little-endian payloads
to its existing runtime and selects an executor at the call site.
The manifest library does no I/O, backend selection, execution, or
parameter updates. JSON lexer and syntax failures return ordinary
errors without invoking the process panic hook.

## Borrowed Rust payload bindings

`InferenceManifest::bind_inputs` accepts name and byte-slice pairs in
any order. It returns borrowed byte slices in graph input order after
checking the exact byte extent of each tensor. Unknown names and
repeated names fail at their supplied positions. A missing name fails
at its graph input position. A zero-input manifest accepts an empty
list. Names use the manifest's existing case-sensitive equality.

`InferenceManifest::bind_outputs` accepts positional runtime results in
graph output order. It checks the exact count and each declared byte
extent, then returns named outputs with their existing tensor descriptors
and borrowed data. Repeated output tensor IDs keep their separate names
and positions. Zero-extent bindings require empty slices.

Both methods allocate only binding metadata and copy no tensor payloads.
They return structured binding errors and publish a complete binding
list only on success. Model-specific numeric restrictions and runtime
execution remain with the caller.

## Conformance

The shared fixture uses the existing affine MatrixIR graph and adds
one named alias of the output. Check it with the canonical Rust parser
and an independent language's JSON reader, then use their established
typed payload conventions. Bad versions, binding lengths, nonportable labels, duplicates,
declarations, out-of-budget shapes and malformed wire data must return
errors. Successful encode/decode preserves graph operations, literal
bytes, binding order and aliases.
