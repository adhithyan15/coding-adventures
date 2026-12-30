# NN58 Go CPU profile

This profile implements the admission, model identity, binary64 execution and
continuation semantics of [NN58](NN58-vm-scalar-affine-training-step.md) in
`code/packages/go/neural-graph-vm` for [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853).
Train one scalar affine model through the existing graph API, a closed
bytecode program and a Go CPU interpreter. The existing forward `Module`
keeps its behavior and has a distinct type from the training module.

## Graph and compiled module

`CompileScalarTraining` consumes the exact NN58 `x`, `one`, `affine`, `y`
graph. Node properties are exactly those in NN58, graph properties are
`nn.version: "0"` and optional string `nn.name`, and edge properties include
the Go graph's intrinsic `weight`. The initial weights must be finite, and
parameter IDs must be distinct ASCII strings of 1–64 bytes without NUL. The
compiled module owns copied bindings in weight, bias order. Its model ID is
the lowercase SHA-256 hex string from NN58, including binary64 initial
values in big-endian order.

`ScalarTrainingModule` has no public instruction constructor or mutable
instruction fields. The compiler builds the closed program, and the module
exposes detached bindings and an instruction disassembly for inspection.
Both the forward-prefix and train-step interpreters only accept this module
type. They reject a zero-value module, including when used with a zero-value
state. This profile has no instruction deserialization path. The training
entry point has no host callback or ambient capability.

## Training and state

`StartScalarTraining` creates value-owned state from the compiled weights,
positive finite learning rate, and validated sequence ID. Its optional weight
and bias gradient seeds must be finite. A zero gradient seed is normalized to
positive zero. A training state cannot be reused with a different model ID.

`RunScalarTrainingForward` executes the forward prefix using a supplied
state. `RunScalarTrainingStep` executes a single finite sample supplied with
its sequence ID and expected cursor. The sequence ID has the same 1–64 byte
ASCII/no-NUL grammar as a parameter ID. The `uint32` cursor is bounded at
`2^31 - 1`; a step at the terminal cursor is refused. The caller supplies
samples in the claimed ordering. The VM checks metadata and advances the
cursor by exactly one on success.

The closed instruction stream loads inputs, parameters, target and gradient
buffers, evaluates the forward affine prediction, computes squared error,
propagates both current gradients, accumulates incoming gradients, and
validates both SGD candidates before `APPLY_SGD`. Each arithmetic instruction
rounds separately to binary64. Every result and intermediate must be finite.
Success returns the pre-update prediction and gradients plus a fresh value
state with both gradient buffers cleared. Failure returns the original state
and a zero result. Out-of-range sequence metadata, missing graph structure
and numerical overflow are explicit errors.

## Data-only checkpoint

`SerializeScalarTrainingState` and `RestoreScalarTrainingState` operate on
bytes supplied by the caller. A snapshot covers a completed step or an
initial state with two zero gradients. The output is Go-local and uses the
following exact bytes in order. Multi-byte numeric values use big-endian
encoding.

| Field | Encoding |
| --- | --- |
| Format/version | Eight bytes `NN58GO1\0` |
| Model identity | 32 raw digest bytes |
| Learning rate, weight, bias | Three binary64 values in this order |
| Next expected sample index | One `uint32` |
| Sequence ID size | One byte in `1..64` |
| Sequence ID | The specified number of ASCII bytes |

The valid byte length is 70–133. Restore refuses wrong length, magic or
model identity, trailing bytes, disallowed sequence IDs and non-finite or
out-of-range fields. Gradient buffers are implicitly positive zero. Restored
state is detached from the input bytes. The format is independent of Python's
NN58 JSON snapshot. This profile shares model identity and execution semantics
with the Python reference and makes no checkpoint interchange claim.

## Evidence

Exercise graph admission, instruction inspection, independent current-gradient
checks, nonzero incoming gradient accumulation, both parameter updates,
inference, rollback on a late overflow, detached checkpoint replay, terminal
cursor handling and strict snapshot validation through the public Go APIs.
Compare every field and resulting model identity for a bounded deterministic
fixture generated using the existing public Python reference. Also cover an
SGD candidate that stays finite even though evaluating another forward pass
at that candidate would overflow. Run the existing Go graph, neural network
and VM package builds and report scoped coverage and tools used.

This profile covers one scalar affine graph, one sample per step, plain SGD
and CPU execution. Larger trainable graphs, tensor batching, scheduling and
accelerator execution are independent work.
