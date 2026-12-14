# NN58: Scalar Affine Training Step in the Neural Graph VM

Status: draft

## Purpose and scope

NN58 defines one deliberately bounded training operation in the existing
Neural Graph VM Python CPU reference: execute a graph-authored scalar affine
model, squared-error loss, reverse pass, gradient accumulation, and plain SGD
update in the VM. It establishes an executable training seam for later model
work. It does not define general automatic differentiation, a tensor runtime,
an optimizer framework, or another VM.

The model is exactly `y = w*x + b`, with one scalar input `x`, one literal
constant `1.0` for the bias input, two distinct trainable weighted-sum edges,
and one scalar output. The two trainable edge identities are stable parameter
IDs. The training runner accepts only the bytecode emitted for this admitted
graph shape. Unsupported or extra graph structure is rejected at compile
time; it is never silently ignored.

All execution described here uses the existing Neural Graph VM module,
function, instruction, and CPU reference executor route. Calling Tensor
autograd, Python-side SGD, or a host-side hard-coded parameter update does not
implement NN58. The existing forward-only executor remains a forward-only API:
it must reject trainable NN58 modules. Training and stateful inference use
explicit parameter-state APIs.

NN00 is a broader draft vocabulary, not evidence that its proposed parameter,
tape, backward, or optimizer instructions already exist. NN58 adds only the
instructions and state needed for this exact model.

## Graph admission and parameter binding

The compiler admits exactly four nodes: input `x` with `nn.op: "input"` and
`nn.input: "x"`; constant `one` with `nn.op: "constant"` and `nn.value: 1.0`;
weighted sum `affine` with `nn.op: "weighted_sum"`; and output `y` with
`nn.op: "output"` and `nn.output: "y"`. It admits exactly three edges: two
incoming edges to `affine`, one from `x` and one from `one`, and one edge from
`affine` to `y`. The `affine`-to-`y` edge has weight exactly `1.0` and no
trainability, parameter, gradient, port, or other interpretation-changing
annotations. No other nodes or edges are allowed. The weighted sum therefore
represents the affine expression, with the constant edge serving as the bias
contribution. Node annotations are restricted to the listed operation and
value/name properties; unknown `nn.*` properties are rejected.

Both edges must declare `nn.trainable: true`, a distinct non-empty ASCII
`nn.param` ID of at most 64 bytes, and a finite binary64 initial edge weight.
The edge from `x` is `w`; the edge from the constant is `b`. IDs are treated
as opaque strings and sorted only for canonical serialization; their semantic
roles come from graph topology. Missing, duplicate, empty, non-ASCII, or
overlong IDs, false or wrongly typed trainability metadata, extra metadata
that changes interpretation, non-finite weights, duplicate edges, and any
unsupported or extraneous graph structure are errors. For these two edges,
the only permitted annotations are `nn.trainable` and `nn.param`; the standard
edge weight is the initial value. Unknown `nn.*` and other edge annotations
are rejected by this narrow compiler.

Compilation copies the two initial edge weights into an immutable module
parameter-binding table containing each stable ID and scalar shape/dtype.
The module also carries a deterministic model identity. To compute it, form
the byte string `NN58-model-v1\0`, then append records in role order `w`, `b`.
Each record is the one-byte ASCII role, one NUL byte, the ASCII parameter ID
bytes, one NUL byte, and the initial value encoded as IEEE-754 binary64
big-endian bytes. The model ID is lowercase hexadecimal SHA-256 of that byte
string. IDs cannot contain NUL and are ASCII, so the encoding is unambiguous.
Restore requires an exact identity match. This identity algorithm does not
depend on host JSON or float formatting.
The executable parameter values come from runtime parameter state, never from
graph metadata after compilation. Mutating the source graph after compile
cannot change the module, its parameter IDs, or its initial values. A module
must carry an explicit NN58 training capability/version marker; the legacy
forward executor rejects it instead of accidentally interpreting
`LOAD_PARAM` as a constant edge load.

## VM instruction and execution contract

The emitted function has a deterministic instruction trace with explicit
parameter loads and operations for affine forward evaluation, squared error,
reverse propagation, per-ID accumulation, and SGD. The trace must include
operations equivalent to:

1. load scalar `x`, `w`, and `b`;
2. multiply `w*x`, add `b`, and expose scalar prediction `y`;
3. subtract target `t` from `y`, square the residual, and expose loss;
4. seed the loss derivative, propagate through square/subtract/multiply/add,
   and produce current-batch gradients for both parameter IDs;
5. add each current-batch gradient to its corresponding gradient buffer;
6. validate both candidate updates and atomically apply plain SGD.

No operation may be silently run by an alternate host execution path. The
public training entry point accepts only a compatible module and state, plus
one finite scalar `(x, target)` sample and its expected sequence identity and
position. A stateful inference entry point may execute only the forward
prefix of an NN58 module against an owned parameter snapshot; it must not
change parameters, gradients, optimizer state, or the training cursor.

The trace is inspectable and deterministic. Instruction validation rejects
unknown opcodes, missing operands, invalid parameter references, reordered or
duplicated update operations, and malformed NN58 modules before execution.
The module stores copied initial parameter values and stable bindings; the
mutable values are owned by the execution state.

## Numeric semantics and atomicity

All inputs, targets, learning rates, parameters, gradients, and intermediate
values are Python binary64 scalar floats. Booleans and integers are not
accepted as numeric values. The learning rate is finite and strictly positive
and remains fixed for one training state. The loss convention has no one-half
factor:

```text
y = w*x + b
r = y - target
loss = r*r
current_dw = (2*r)*x
current_db = 2*r
accumulated_dw = prior_dw + current_dw
accumulated_db = prior_db + current_db
new_w = w - learning_rate*accumulated_dw
new_b = b - learning_rate*accumulated_db
```

Every input and every derived intermediate, including products, sums,
residual, loss, gradient contributions, accumulated gradients, update
products, and candidate parameters, must be finite. Type/shape/identity errors
are rejected before execution; a non-finite derived value raises a numeric
execution error. A failed operation leaves the entire input state unchanged.
Both candidate parameter values are validated before either is committed.
On a successful completed step, the two gradient buffers are reset to zero
and the sample cursor advances exactly once.

The runner processes one sample per call in caller-declared fixed sequence
order. State includes a bounded sequence ID and next sample index. A call must
match both; these checks detect cursor skips, repeats, and reorderings in the
caller-supplied metadata only. The VM cannot verify that `(x, target)` belongs
to that sequence position or that the caller supplied dataset samples in the
declared order; the caller owns that responsibility. This is the complete
continuation contract for NN58: fixed finite learning rate, plain SGD, no
shuffle, no randomness, and no minibatch/reduction scheduling state.

## State, snapshots, and restore

The state owns parameter values and gradient buffers keyed by the exact two
compiled parameter IDs, plus the fixed learning rate, sequence ID, and next
sample index. Sequence IDs are non-empty ASCII strings of at most 64 bytes;
sample indices are integers (not booleans) in `[0, 2^31-1]`. The value
`2^31-1` is a terminal sentinel: restore may accept it, but a train-step call
at that position is rejected before VM execution or state mutation, because
incrementing would exceed the supported range. Each train-step call validates
the stored state sequence ID and next sample index independently of the caller
metadata before cursor equality checks and before any interpreter writes. A
publicly constructed or dataclass-replaced state is not trusted merely because
its cursor compares equal to a valid caller integer: stored booleans and float
values (including `False`, `True`, `0.0`, and `1.0`) must be rejected. The
caller sequence and cursor receive the same schema validation independently.
Invalid stored or caller metadata leaves parameter values, gradient buffers,
and continuation metadata unchanged. Valid state at cursor `2^31-2` may
advance once to the terminal sentinel; the next call must reject. State creation
copies values; it does not retain references to
the graph, module's source objects, or caller-owned dictionaries. Returned
snapshots are detached copies.

Serialization is canonical, versioned, strict data-only JSON. It has no
pickle, executable hooks, filesystem access, or custom object decoding. The
encoded artifact is at most 4096 UTF-8 bytes. In this Python reference,
serialization emits finite float values using Python's round-trip `repr`
decimal spelling. It emits top-level keys in the order shown below, nested
parameter/gradient keys in ASCII byte-sorted ID order, no insignificant
whitespace (comma and colon separators only), and Python `json.dumps`
string escaping with `ensure_ascii=True` and `allow_nan=False`. Parsing uses
the JSON `parse_float` path for binary64 values and
`parse_int` only for `next_sample_index`; integer-form tokens in float fields
and decimal/exponent-form tokens for the cursor are rejected. The cursor must
be an integer token in range, with booleans rejected by the schema. This is a
local Python JSON representation rule, not a cross-language canonical
snapshot encoding. The schema has exactly the
documented top-level and nested keys; duplicate or unknown keys, wrong
version, wrong model identity, missing/extra/duplicate parameter IDs,
wrong scalar shape/type, booleans, integers, NaN, infinity, invalid sequence
positions, and invalid learning rates are rejected. JSON parsing must reject
non-standard NaN/Infinity tokens. All data and all parameter bindings are
validated before a restored state is created; a failed restore cannot mutate
an existing state. A successful restore creates a fresh owned state and
produces the same next-step result as uninterrupted execution for the same
sample sequence.

The schema is:

```json
{
  "format": "NN58-v1",
  "model_id": "compiler-derived-identity",
  "learning_rate": 0.01,
  "sequence_id": "training-order-1",
  "next_sample_index": 4,
  "parameters": {"bias-id": 0.2, "weight-id": 0.3},
  "gradient_buffers": {"bias-id": 0.0, "weight-id": 0.0}
}
```

Parameter and gradient maps contain exactly the compiled IDs.

Snapshots are allowed only at completed step boundaries, where gradient
buffers are zero. A narrowly scoped state factory may accept explicit finite
initial gradient buffers so the VM's accumulation instruction can be tested;
such intermediate states are not serializable continuation checkpoints.

## Validation contract

Tests must demonstrate an actual public route through compile, inspect,
execute-forward, loss, backward, accumulate, update, snapshot, restore, and
continuation. No test may substitute a host-computed update for VM execution.

For a nonzero residual and nonzero input, independent hand calculations and
central finite differences check the current-batch gradient of each
coordinate `w` and `b`; both coordinates must have nonzero gradients in these
fixtures. Finite differences check the current loss contribution only, not a
prior accumulation buffer. Separate tests seed nonzero incoming gradient
buffers and compare accumulated gradients and updates against the hand
formula. Tests also verify both bindings are live, graph mutation after
compile is irrelevant, snapshots are detached, malformed restores are
atomic, and resumed execution matches uninterrupted fixed-order execution.

The scoped security obligation is CWE-20 (improper input validation) at the
graph admission, bytecode/module validation, numeric scalar, and snapshot
parser boundaries. Negative controls exercise malformed graph topology and
annotations, invalid parameter bindings, wrong scalar types/non-finite
values, malformed JSON/schema/IDs, and out-of-range cursor positions. This
scope makes no CWE-400 resource-exhaustion or class-wide absence claim; the
4096-byte snapshot bound is one explicit parser resource limit, not a general
resource-safety proof.

Property/fuzz tests use bounded finite scalar inputs, targets, weights,
learning rates, and sequence positions with reproducible seeds and explicit
case limits. Negative controls must show that constant-folding a trainable
edge, swapping parameter IDs, omitting a gradient contribution, applying an
update after only one candidate was validated, or accepting a malformed
snapshot is detected. Overflow and non-finite derived values are covered.
Run the existing neural graph, neural network, and VM package suites, plus
scoped lint/coverage for changed code. A package-local Warrant may model the
bounded integer projection of the per-parameter contribution/accumulation
rules; it does not prove Python source binding, binary64 behavior, the VM
instruction implementation, or general framework correctness. State such
limits beside any model result. No SAT, source-proof, cross-language, or
security-class-wide claim follows from these checks.

## Non-goals and limits

NN58 does not promise general graph training, arbitrary reverse-mode
automatic differentiation, multiple layers, vector/tensor batches, alternate
losses, Adam, mixed precision, GPU execution, concurrent training states,
thread/task isolation, or byte-for-byte cross-platform floating-point
reproducibility. It does not define filesystem persistence or a complete
experiment artifact. Those are separate contracts.
