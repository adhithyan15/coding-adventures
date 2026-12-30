# Swift scalar Neural Graph to MatrixIR JSON

The Swift Neural Graph VM exports a bounded graph authored with the
[NN02 graph helpers](NN02-neural-track-language-ports.md) as MatrixIR V1
JSON. The caller owns execution, input data, and backend selection.
This is the Swift authoring boundary for
[#20853](https://github.com/adhithyan15/coding-adventures/issues/20853).

## API and bindings

`exportNeuralGraphToMatrixIRJSON(_ graph: NeuralGraph, batchSize: Int = 1)`
returns a value `NeuralMatrixIRExport` with three immutable fields.

- `graphJSON: Data` holds UTF-8 JSON in the existing
  [MatrixIR schema](../packages/rust/matrix-ir-json/README.md).
- `inputNames: [String]` names the ordered graph inputs.
- `outputNames: [String]` names the ordered graph outputs.

Every tensor has dtype F32 and shape `[batchSize, 1]`. The batch size
is 1 through 16. Inputs are submitted as a column per name, one value per
sample, and outputs return a column in the same sample order. Repeated
input names share one tensor. Runtime inputs use the lowest contiguous
tensor IDs. Distinct output names can reference the
same tensor. If an output name is stored several times, the last value
wins and the name keeps its first position in `outputNames`. Binding
order otherwise follows the compiled Swift instructions. Names travel
alongside the JSON graph and do not change its wire schema.

## Lowering

The existing scalar graph compiler provides topological order, edge
order, and defaults. Exporter support includes input, constant,
weighted sum, output, and `tanh`, `relu`, and `none` activations.
`none` is identity. Activations outside that set fail explicitly.
Omitted constant values use zero and omitted activation values use
ReLU, as in the current scalar VM. Cycles and malformed activation or
output fan-in fail through the shared compiler.

Numeric literals and weighted-sum coefficients are narrowed once to
binary32.
The source and narrowed values must both be finite. Rounding to adjacent
representable values, signed zero, and underflow to zero are permitted.
The exact resulting little-endian F32 bits are repeated for each sample
and encoded as lowercase hexadecimal literals. A weighted sum emits
`Mul` for its terms and folds `Add` from literal positive zero in the
same edge order as the scalar VM. `Tanh` uses the backend unary op.
ReLU uses `Max` with zero, whose numeric zero is equivalent to scalar
ReLU regardless of backend zero-sign convention. The evaluator's
positive and negative zero bits need only match for uploaded or
constant values passed through an identity. Native arithmetic and tanh
rounding can differ from the Double scalar VM. A caller selects a
finite F32 workload and compares numerical results within its
required tolerance.

## Resource and ownership contract

The source has at most 128 nodes and 512 edges. Source node and edge
IDs and input/output names may contain at most 128 UTF-8 bytes each.
Edge IDs must be unique. At least one named output is required.
These constraints apply before JSON serialization. The exporter
reads the caller's mutable authoring graph synchronously and detaches
all returned data. As for the scalar compiler, the caller must exclude
concurrent mutation while it is being read.

Export builds data in memory. It reads no input samples and acquires
no executor, filesystem, or device authority. The Rust consumer may
decode the returned data with `matrix_ir_json::decode` and validate
the graph using the existing MatrixIR API before placement.
