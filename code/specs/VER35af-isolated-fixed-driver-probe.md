# VER35af — Isolated fixed compiler callback probe

Work item #21235 under VER35aa/ac/ad. A built driver is not evidence that its
callback executes. Run only the fixed candidate-free probe in a separate
isolated runtime root before any installed structured extraction. This is a
finite unauthenticated selftest, not a semantic or capability certificate.

Accept only the existing trusted compiler/metadata/support roots and external
fixed-source SHA context. Compose VER35ac build, recheck bounded canonical
native stream bytes and passive projection, then retain those exact bytes.
No output pathname re-open or host ldd/execution. Caller flags, fixture/source
overrides and candidate context are not accepted. Incomplete/contradictory
build records refuse before any runtime tool/session.

Add exactly two closed session cases: fixed-driver-valid and
fixed-driver-type-error. Each runs /opt/rust/bin/ver35-fixed-driver without
arguments. The binary ignores process arguments and reads only
/input/fixed-driver-fixture.rs. Its observation is
/out/fixed-driver-observation.txt. Run separate owned images so each has one
immutable fixed fixture: the existing compiler valid wrapping-add source, then
the existing deliberate type-error source. No writable source swap between
cases. The valid case must succeed before the refusal case begins.

Use ordinary256-file/768MiB runtime tool selection, reserving the driver and
fixture before snapshots. Runtime tool identities must match their entries
in the retained build tool snapshot before image import/execution. Refuse
known compiler-development metadata/support basenames in the runtime bundle;
do not forward either build snapshot, compiler-support assets, native linker
resources or the LLVM linker script. The regular trusted compiler/runtime/
stdlib selection remains an input-processing TCB; this does not authenticate
it or prove a universally minimal dependency closure.

Stage the exact driver read/execute-only under /opt/rust/bin and the one fixed
source under /input. Use current nonroot/offline/read-only/capability-free/
no-host-mount roots, bounded noexec output, proxy unsets and confirmed owned
cleanup. Run through the scrubbed environment with command-local fixed
LD_LIBRARY_PATH=/opt/rust/lib:/opt/rust/lib/rustlib/x86_64-unknown-linux-gnu/lib.
No RUSTC_BOOTSTRAP or driver-build source/features/context enters this runtime
command. It does not compile/link another native program or execute candidate
package code. Each of the build/two runtime sessions has its existing180s
budget and bounded cleanup; composition remains finite (three sessions).

Keep ordinary1MiB transport/512KiB decoded limits. Positive requires exit0,
empty streams and exactly ver35-fixed-driver-observation-v1 LF followed by a
canonical decimal local definition count and final LF. Bound count1..4096 and
require the pinned valid fixture's expected count4: crate root, the explicit
function and two implicit standard-library imports. The first live run
correctly refused an initial count2 assumption. The pinned compiler's
[standard-library injection](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_builtin_macros/src/standard_library_imports.rs)
adds extern crate std and the edition2021 prelude use item before analysis.
This explains the selected fixture count without mistaking all definitions
for callable bodies or effects. The reviewed probe checks
contiguous local indices/root internally; the exported count remains a
self-reported diagnostic, not an independent compiler receipt. Negative
requires exit1, empty stdout, specific E0308 diagnostic and no observation.
Crashes, unknown status, missing/truncated/noncanonical output or arbitrary
compiler failure refuse. Missing-output fake-frame controls must fail rather
than turning absence into a completed callback.

Return a versioned diagnostic with nested build and both runtime records,
exact driver/fixture input identities, tools/images/invocations/output and
fixed build/runtime command scripts (including local environment/exporter
semantics). Runtime case tool contexts must agree. These scripts are useful
unqualified context, not authenticated execution receipts or complete tool/
assembler source/provenance/policy closure. Store detailed live output locally.

Keep eligibility/capability verdict not-evaluated, semantic completeness
not-established and build receipt not-authenticated. No full callable/instance
inventory, external/implicit glue/callback/dispatch/effect/dependency closure,
generated interface conformance, source-to-binary correspondence or owner
approval is established. Structured schema/receiver/installed extraction and
independent declared/static/observed agreement, Warrant/evidence/policy binding
remain required. CAS02 requires a separate future static profile; F13 unavailable.

Acceptance: real fixed build/positive/type-refusal in isolated roots; immutable
stream admission and metadata/projection drift before runtime; exact fixed
inputs and ordinary reservations; no development-asset forwarding, context
drift, command/environment/argument framing and count bounds; specific refusal/
missing-output/cleanup failures; unqualified CLI. Run clean-interpreter
regressions, coverage/lint/docs/lessons and mandatory independent review before
push. No registry, key/account/enrollment or hardware operation.
