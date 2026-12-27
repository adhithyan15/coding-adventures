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

Before implementation, the issue 23759 isolated test runs the current
instrumenter with `--help` in a child process. It records the identity of the
three imported VM functions before and after the help invocation and reports
each changed name. That historical identity regression remains in the test
history; it must not train, read artifacts, or change source files. The
separate issue 23760 context-selection regression observes module context
identity during real capture requests, including a provider exception, as
specified below.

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

## Case-owned CLI context selection (issue 23760)

The public CLI test harness may select a context provider for one owned
`PublicLifecycleCliTests` instance. The provider is an optional, case-local
callable; an unset provider preserves the existing ordinary context bytes and
installed-profile selection. The local producer controller supplies the
provider to its own case instead of assigning `test_public_cli._context`.
There must be no module-level context replacement on either the normal or
exception path. The existing 4096-byte context limit and canonical run record
shape remain unchanged. The controller's four provider run IDs are exactly
`full-run`, `checkpoint-137`, `prefix-137`, and `resumed-run`; it must reject
unknown IDs and wrong source revisions before invoking the CLI. Installed
execution keeps its existing profile behavior and is not opted into this local
provider.

Before changing the controller, retain a public regression against the actual
capture path. An owned observer records the identity of
`test_public_cli._context` synchronously when the case requests each context,
while capture is in progress. It must observe the original function during
both a successful capture and a provider exception raised after capture has
started. An assertion made only after capture restoration does not satisfy
this oracle. A small optional observation callback on the owned test case is
permitted as a test seam; it reports identity at the request boundary and does
not change module/class/global state. The failure case must prove the observer
ran before the exception and must still check identity after cleanup.

The bound case accepts a provider output only when it is exact text containing
canonical UTF-8 JSON within 4096 bytes, with the existing ordered
`NN59-context-v1` keys, the requested run ID, and the exact bound source
revision. Wrong type, malformed or noncanonical JSON, wrong run ID, wrong
revision, invalid UTF-8 text, and over-cap output refuse before CLI
invocation. Provider exceptions remain visible to the caller. A provider is
used only for the four owned primary IDs; a non-owned negative-sidecar ID
continues through its existing ordinary or installed default path.

The regression also creates two independent cases with distinct revision
sentinels and alternates provider requests across all 24 deterministic
permutations of the four run IDs. Each case must return only its own run ID
and revision. A provider-free case must preserve the existing ordinary
context bytes, and an installed-profile case must preserve its profile bytes.
On both successful capture and provider-exception capture, record module
identity during each request and verify the module function is restored after
capture cleanup. The existing four run IDs, ordinary and installed defaults,
exact serialized context format, and 4096-byte cap are fixed. The
controller's PY1 allowlist count becomes zero; PY2 allowance and unrelated
capture behavior remain unchanged.

The regression is about per-case selection and namespace interference
(CWE-362, CWE-668). It does not authenticate injected providers, qualify
installed environments, or change producer, promotion, or release status.

## Current-commit source binding (issue 23762)

Tests that exercise `actual_controller` bind their supplied source revision to
the current Git commit and the controller's fixed source-role/path inventory.
Their positive revision must therefore come from the owned fixture's actual
current commit; a synthetic revision remains appropriate only for provider
tests that do not invoke the source-bound controller. A wrong current revision
must refuse before planning or capture, with no subprocess started. This is a
local consistency check, not source provenance or producer qualification.
