# NN59c: Invocation-owned VM observation

## Purpose and boundary

This change replaces the test instrumenter's process-wide assignments to
`neural_graph_vm` with explicit, per-invocation VM callables. It observes only
forward-bytecode compilation, training steps, and forward execution in the
NN59 train, resume, and infer CLI paths. The default path must continue to use
the same VM functions and produce the same CLI status, log schemas, selected
module origins, and output bytes.

The work does not change the graph VM, its training algorithm, file or process
capabilities, artifact formats, or the NN59 producer and release gates.
Injected callables are trusted test collaborators; their behavior is not
validated or sandboxed by this interface.

## Invocation interface

`lifecycle.py` defines a frozen, slotted `VmOperations` value with exactly
these callables:

| Field | Existing default |
| --- | --- |
| `compile_forward` | `neural_graph_vm.compile_neural_graph_to_bytecode` |
| `training_step` | `neural_graph_vm.run_neural_bytecode_training_step` |
| `forward` | `neural_graph_vm.run_neural_bytecode_forward` |

One value is threaded from the CLI entrypoint through train and resume to
`TrainingRun`, and through infer to the projection and scoring helpers. Existing
callers may omit it and receive an immutable default value containing the
current functions. Each call to the test recorder factory creates a new
`VmOperations`, new step/compile/forward event lists, and new mutation options.
No recorder state or operation selection is stored by assigning to an imported
module, a class, or a process-global mutable variable.

Training-bytecode compilation remains unchanged and outside this recorder's
three-operation contract. The caller still owns normal CLI input/output and
environment setup. Reusable lifecycle code receives callables only and gains
no host access.

## Regression oracles

Before implementation, a new isolated test runs the current instrumenter with
`--help` in a child process. It records the identity of the three imported VM
functions before and after the help invocation and reports each changed name.
The current implementation must fail this assertion while the help command
itself exits successfully; it must not train, read artifacts, or change source
files. Retain that actual semantic failure before changing production code.

The repaired behavior is checked with these independent controls:

1. The three VM function identities stay unchanged across help, normal, and
   failing instrumented calls.
2. Two recorder values can be interleaved. Each receives only its own calls
   and mutation options, including target, update, and forward-weight mutants.
3. Default and recording paths keep the same status, stdout/stderr contract,
   and serialized output bytes when mutations are disabled.
4. Existing exact `Fraction`-based state and inference oracles continue to
   reject target, parameter-update, and forward-execution mutations.
5. The instrumenter's PY1 allowlist count is removed in the same change and
   `code/scripts/monkey_patch_policy.py check` passes at the committed source.

Tests must exercise the CLI boundary as a process, as well as interleaved
injected values. Direct helper tests alone are insufficient to establish
argument forwarding and exit behavior.

## Security and limits

The issue concerns concurrent invocations sharing mutable imported function
bindings (CWE-362) and accidental effects on another package's namespace
(CWE-668). Explicit immutable operation bundles remove this process-wide
selection path; they do not authenticate injected implementations or provide
thread isolation if a caller shares a mutable fake behind a callable.

No provider writes or ambient VM service are added. Existing lifecycle and
descriptor Warrant results do not prove this behavior. Record applicable model
checks and gaps, keep local promotion flags false and admitted evidence null,
and make no producer or release qualification claim.
