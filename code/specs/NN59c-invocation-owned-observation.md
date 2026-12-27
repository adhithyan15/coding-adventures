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

## Retained evidence for a local capture (issue 23761)

### Scope and lifecycle

This is an opt-in lifecycle for the one local capture controller. Ordinary
`PublicLifecycleCliTests` setup and cleanup, installed-profile execution,
serialized outputs, and all unrelated fixtures keep their current behavior.
The change does not add a reusable storage service or change the producer
admission result. The selected profile remains `LOCAL_DEVELOPMENT`,
`publishable` remains false, and admitted evidence remains null.

The owner has one preparation and one terminal close state. Its ordered phases
are `PREPARED`, `CHILDREN_REAPED`, `SNAPSHOT_FROZEN`, `ACKNOWLEDGED`, and
`CLOSED`, or `HELD` on a failure. Preparation records the exact owned-root
identity and the deterministic set of allowed relative evidence names. The
capture runs once. Before collection, every child started by this owner must
have exited and been reaped; an unreaped child, timed-out join, or uncertain
ownership fails closed and leaves the root held. There are no collection,
copy, callback, or cleanup retries.

The outer caller owns finalization, not the `capture` callback. It invokes
`run_local_producer_output_check(plan_raw, capture=owner.capture)` exactly
once. `owner.capture` runs and returns the existing five-part output tuple
without cleanup. The outer caller records either the checker result or its
original exception and traceback. It then calls `owner.finish(...)` exactly
once, for both success and failure. `finish` reaps any remaining owned
children, freezes one `CaptureEvidenceV1`, invokes the retainer once, and
explicitly closes only after exact acknowledgement. A returned output tuple
is already checked by the independent admission oracle before `finish`; if
the callback raises, the checker has failed before admission and that
callback's original failure is the outcome passed to `finish`. The retainer
cannot acknowledge before the outer checker outcome exists. If capture
returns but the outer checker rejects its data, the same evidence is still
collected and retained before the checker exception is re-raised.

The retainer receives only the frozen data value. It receives no live root,
path, file descriptor, process handle, mutable buffer, filesystem service, or
callback that can reopen the root. The callback returns exact boolean `True`
to acknowledge the snapshot; every other return or exception is a failed
acknowledgment. Only a successful acknowledgment permits explicit cleanup of
the verified owned root. A later successful `close()` is idempotent and does
not call the retainer again. Any failed collection, copy, acknowledgment, or
cleanup moves the owner to `HELD`; subsequent close attempts do not retry or
erase evidence.

The owner must not use an automatic `TemporaryDirectory` finalizer, unittest
cleanup, destructor, weakref callback, or garbage-collection hook that could
remove a `HELD` root after control returns. It uses explicit cleanup after
acknowledgment. If a cleanup action fails or ownership cannot be proved, the
root remains for manual inspection. A cleanup failure after acknowledgment is
still `HELD`; the acknowledged immutable copy is retained and no second
cleanup attempt is made.

### Frozen data contract

`CaptureEvidenceV1` is a frozen, slotted data value composed only of exact
`str`, `bytes`, `int`, `bool`, and immutable tuples of those values. It has a
fixed format tag and an ordered tuple of `EvidenceItemV1` values. Each item
contains an exact POSIX relative name, a fixed role, exact bytes, byte length,
and SHA-256 of those same bytes. The roles are `plan`, `invocation_ledger`,
`returned_record`, and `physical_file`. Names are unique and in canonical
lexical order. The required control items are `capture/plan.json` and
`capture/invocation-ledger.json`. Returned records use fixed names for the
observation, each returned `CAPS` member under `full-run/` and `resumed-run/`,
the checkpoint bytes, and the exact-asset inference output. Physical records
are the files found in the one exclusively owned fixture root, including
`runs/full-run/`, `runs/checkpoint-137/`, `runs/prefix-137/`,
`runs/resumed-run/`, `exact-asset-infer/`, the damaged-bundle negative-control
tree, and the step, forward, compile, and origin sidecars written by the
instrumented CLI. This list names known fixture content, not an exclusion
list: a bounded recursive scan includes every valid regular file actually
present in that root, so normal sidecars and negative-control records are not
silently dropped. The scan never follows directory links and cannot escape
the pinned root. Plan and ledger are always required. Missing files for a
completed invocation, or a returned record that differs from its physical
bytes, fails collection. No content in another root is included. The plan
item preserves the exact bytes supplied to the capture; the ledger item
preserves the exact canonical invocation ledger; returned-record items
preserve each exact byte string returned to the output oracle; physical-file
items preserve each exact named file read from the owned root. No value is
reconstructed from parsed JSON when an original byte string is available. A
snapshot is not a claim of durable storage or independent source
authentication.

Relative names must be nonempty slash-separated paths with no absolute form,
empty component, `.` or `..` component, backslash, or NUL. Components are
bounded by the filesystem's `NAME_MAX`; the whole UTF-8 relative name is at
most 1024 bytes and 16 components deep. These checks apply before any name is
opened.
The root identity is derived once during preparation; the scan is limited to
that exclusively owned fixture namespace. Duplicate, missing required,
malformed, or escaping names fail collection. Descriptor-relative operations
open each path component from the pinned root descriptor without following
links (`openat` with directory and no-follow flags on this POSIX profile).
Before collection and cleanup, a no-follow lookup from the pinned parent
descriptor must still name the prepared root device/inode. For each file,
`fstat` before and after the bounded read must show the same device, inode,
regular-file type, and single-link count. Root replacement, symlink,
hardlink, nonregular file, or any identity change fails closed. Cleanup is
descriptor-relative and may remove only the verified owned tree. The owner
never deletes a replacement root, a foreign file, or any held root.

The limits apply cumulatively to one capture and all its evidence items:
64 MiB total exact payload bytes, 1024 counted entries, and 10 seconds total
for child reap, collection, copy, acknowledgment, and explicit cleanup. Each
visited physical entry, including a directory, consumes one entry slot; each
plan, ledger, or returned-record item consumes one additional slot. Emitting a
physical-file item reuses that file entry slot. Empty directory trees cannot
bypass the entry bound.
Limits are checked before accepting each item and after every blocking stage;
overflow is a failure and is never truncated into an apparent pass. The clock
is an explicit narrow dependency. Boundary tests use explicitly lower
injected byte and entry limits while production defaults stay at 64 MiB and
1024; they cover exact and one-over values. Time tests use a deterministic
clock for exactly 10 seconds and one tick over, without sleeping. A synchronous
retainer cannot be forcibly preempted by this Python interface: elapsed time
is checked when it returns, and an over-budget return leaves the root held.
This is a measured acceptance bound, not a hard real-time guarantee, process
kill guarantee, or native filesystem confinement claim.

### Outcome and error precedence

The public-test Fraction oracle and, when capture returns, the independent
output admission oracle run before retention acknowledgment. Their first
exception and traceback are primary. If an oracle fails and retention also
fails, the caller re-raises the original oracle exception; retention failure
is recorded as bounded secondary diagnostic data and the root remains held.
A retention failure after all applicable oracles pass is surfaced as a
retention failure and also leaves the root held. The retainer is never called
with partial data. A failed collection or copy has no snapshot to
acknowledge. No failure path reports a successful retained-evidence status.

`unittest` passes `exc_info` to result hooks but normally stores formatted
failure text. The owned case uses a narrow result subclass that records the
first incoming failure/error tuple before the base hook formats it. When the one case run reports a failure, the
controller re-raises the original exception object with its captured
traceback; it does not raise a tuple-shaped `AssertionError` instead. The
outer wrapper captures that original exception information before calling
`finish`. If retention or cleanup also fails, it re-raises that same primary
exception and keeps the secondary failure only as bounded diagnostic data.
If the independent output checker itself is the first failure, its original
exception and traceback receive the same precedence.

The old behavior provides the pre-fix regression: a real public CLI run uses
the existing `mutate_first_update=True` option only for the named `full-run`
invocation, writes its physical output and invocation record, and the public
test's independent exact-rational Fraction oracle rejects the wrong update.
This option is forwarded through one narrow case-owned invocation-options
seam; it does not change the other four commands. The old controller removes
its root before that oracle failure can be inspected. The regression must
assert the public CLI actually ran, the `runs/full-run/vm-state.json` asset
and corresponding ledger record existed, and the intended Fraction mismatch
occurred; an import, setup, missing-file, or callback exception is not this
RED. Before the old cleanup runs, a separate test-only diagnostic observer
receives one immutable witness containing the selected invocation ledger row
and the asset's relative name, byte length, and SHA-256. It receives no root,
path, handle, or bytes, does not retain product evidence, and does not affect
the existing cleanup. The witness, completed CLI, and genuine Fraction-mismatch assertions are
preconditions, not the RED assertion. The failing postcondition requires one
acknowledged retained snapshot containing the exact vm-state bytes and its
invocation ledger after the original failure is raised. This fails on the
baseline: old cleanup erased the root and no retainer snapshot was delivered. For the repair, that witness remains diagnostic only; the
separate data-only retainer receives the exact frozen bytes while the owner
still has the root. A separate passing capture proves successful retention
too.

### Bounded controls and security limits

Independent tests cover one successful acknowledgment, retainer exception,
wrong acknowledgment type/value, collection and copy failure, repeated
successful close, and preservation of the original oracle exception when
retention fails. They assert no retry and no root deletion in every held case.
Filesystem controls cover replacement of the root between phases, symlink,
hardlink, nonregular file, missing/extra entry, and malformed or seeded
malicious relative names. Budget controls use explicitly lower injected byte and entry limits at exact
and one-over values, leaving production caps unchanged; time uses exactly
10 seconds and one clock tick over, without sleeping. No repeated full-size
64 MiB/1024-entry allocation is required. A finalizer/garbage-collection
control verifies that a held root is not later removed automatically. Tests
also verify that the callback can inspect and retain the immutable bytes but
cannot obtain a live filesystem capability from its argument.

Validation requires at least 95% coverage of both new/changed executable
implementation lines and branch arcs across the retention and controller
consumers, with zero exclusions. Report whole-module and test-file coverage
separately, retain the genuine failing control, and run the package BUILD,
focused/property/fuzz controls, Ruff, scoped policy, and registered changelog
check. Applicable model checks and all unexecuted gates remain explicit.

This bounded test-owned protocol addresses path traversal (CWE-22), link
following and replacement races (CWE-59 and CWE-367), resource exhaustion
(CWE-400), and accidental cleanup of retained evidence (CWE-459). It does not
prove hostile-process isolation, defend against a privileged filesystem
attacker, guarantee crash durability, or establish native OS confinement.
Those limitations remain open; no Warrant, source-proof, type-proof, SAT,
installed-runtime, hardware, producer, or release gate is satisfied by this
local evidence-retention behavior.

### Source binding before plan exposure

The F capture owner is composed with the G current-commit source binding
observer. The observer binds the fixed twenty selected source paths and their
committed blob IDs and modes before a capture plan can be exposed. A final
commit, tree, and repository-root identity observation immediately precedes
plan exposure and occurs before `owner.set_plan`. If that observation fails
while the F owner has not accepted a plan, invocation ledger, or returned
records, rollback may remove only the verified empty `runs` directory and
owned root through the owner's already-open directory descriptors. It closes
both descriptors and preserves the source-binding error as the primary
failure; rollback or descriptor-close errors are secondary and do not trigger
broader deletion or retries. It does not call the retainer, run capture, or use
the acknowledged-evidence cleanup path. Once `owner.set_plan` succeeds, the
normal acknowledgment and held-evidence rules apply even if the plan has not
yet escaped to the caller, and no rollback deletion is allowed.
