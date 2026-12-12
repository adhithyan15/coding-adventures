# VER04t — Warrant Bounded Byte Capture

**Status:** Helper-layer contract only. It adds no native process
adapter and does not freeze the consumer's role table. The seven role names below
remain provisional until the consuming application reviews and binds exact commands.

## 1. Purpose and boundary

The existing `warrant_negctl.run_command` API returns decoded output and remains
unchanged. This preview defines a separate typed byte-capture entry point for a
future exact-role capture adapter. The reusable helper receives an injected
capability and never selects a default backend, constructs `Popen`, creates temp
files, reads ambient environment, opens paths, or writes output artifacts. The
consumer constructs the role table and owns its command, environment, resource-ID,
and filesystem grants.

This preview does not implement the consuming Warrant coordinator, a native
process adapter, exact filesystem access, an artifact writer, process-tree
ownership, or a run envelope. It does not establish OS confinement, custody, or
native execution safety.

## 2. Request contract

`CaptureRole` currently names `oracle_verify_v2`, `rust_manifest_build`,
`rust_manifest_subject`, `rust_crc_rows_build`, `rust_crc_rows_subject`,
`host_snapshot_bridge_build`, and `host_snapshot_bridge`. The consumer binds each
role to its exact argv, absolute cwd, complete allowlisted environment tuple,
distinct stdout and stderr resource IDs, per-stream byte limits, aggregate byte
limit, and timeout.

Resource IDs are opaque safe ASCII identifiers, not paths. The injected capability
maps them only through its own exact grant. Environment keys are explicit, unique,
and canonically ordered; the helper does not read or merge `os.environ`. Unknown
roles and changed requests are rejected before launch by the consumer's role table.

Constructing a `CaptureRequest` raises `TypeError` for exactly two shape errors:
`role` is not a `CaptureRole`, or `env` is not a tuple. Other request validation
failures raise `ValueError`.

## 3. Capture and refusal contract

`capture_command_bytes(request, capability=...)` requires an explicit capability;
its only host interaction is `capability.capture(request)`. A missing or denied
capability raises `CaptureRefused` before launch. No path falls back to
`run_command`.

A returned `CaptureAttempt` echoes the role, argv, cwd, environment, and exact
stream resource IDs. It carries raw output bytes, provider-neutral termination
kind, optional exit code or signal name, optional opaque platform status,
launch/timeout state, per-stream and aggregate completeness, cap-breach reason,
reap status, and cleanup error. Both output streams must be exact built-in `bytes`
objects. Subclasses are rejected so an overridden `__len__` cannot conceal the
size of a backing buffer. The helper checks sizes before any conversion and imposes
no POSIX negative-return-code convention on Windows or other providers.

The wrapper verifies internal status consistency, request identity, exact output
types and lengths against all three caps, and successful cleanup. It raises
`CaptureRefused` for mismatches, launch failures, timeouts, external termination,
cap overflow, partial streams, missing status, unreaped children, or cleanup
failure. `CaptureRefused` retains the request and any partial attempt for a
caller-owned failure artifact. A complete nonzero child exit remains a complete
capture; the caller's independent judge decides whether the status is acceptable.

## 4. Provider obligations

The provider contract requires concurrent stdout and stderr draining. It must
enforce each per-stream cap and the aggregate cap while the child is running. On
any overflow it must terminate the owned run, reap it, and return the bytes
actually captured with an incomplete attempt. Any post-launch failure returns an
incomplete attempt with partial output instead of discarding it. `CaptureDenied` is
reserved for denials before launch.

The helper's returned-size checks defend against oversized results; they do not
prove that the provider enforced caps while the child was running.

## 5. Authority and evidence limits

The reusable helper receives no filesystem root, ambient environment, default
backend, shell permission, or arbitrary-command process object. It receives an
explicit command tuple so the consumer-owned capability can compare it against
the consumer's exact role grant. Exact file-input capabilities and run-output
writing remain separate host capabilities outside this preview.

Fake-provider tests can establish request forwarding, refusal semantics, exact
byte preservation, and structural cap checks only. They do not establish native
execution, custody, process ownership, OS confinement, or concurrent-drain
behavior. The legacy decoded `run_command` is not an evidence-byte source.

## 6. Gates before native execution

1. Review this contract and the helper/test diff, including the caller-side grant
   boundary and the distinction between fake and native evidence.
2. Freeze the consumer-bound exact-role table and exact resource IDs. Do not begin
   producer or compiler invocation before the consuming application has reviewed the exact role configuration and resource bounds.
3. Implement a real host adapter only at the application boundary. Prove
   concurrent draining, limits while running, exact argv/cwd/environment
   enforcement, launch/timeout/overflow/refusal records, cleanup, and no implicit
   fallback.
4. Pass a controlled native test and independent byte-count/hash oracle on the
   assigned platform. Until then, claim no custody or native-process proof.

## 7. Validation record

The implementation was rebuilt additively on the authenticated pinned-main
preimages (commit `2a3580b6f521c7a1cc145c18df8417295d88ac77`). The original
`run_command` implementation and all 69 existing test methods remain unchanged;
14 fake-provider tests were added. The helper keeps its upstream executable mode
and the test file keeps its upstream non-executable mode.

Fresh guarded results for the byte-identical implementation and test contents:

- The focused capture suite passed 14/14 tests.
- The full helper and workflow suite passed 83/83 tests: 69 retained tests and
  14 new capture tests.
- Python's standard-library statement tracer passed all 83 tests. It observed
  426/453 helper statements (94% rounded) and 791/805 test-module statements
  (98% rounded). The added API interval, including adjacent constants, covered
  184/185 statements; the sole unexecuted statement was the `Protocol` ellipsis.
  The new test class covered 265/267 statements; its fake provider's success
  branch was not reached because that test exercises denials. These are statement
  counts, with no branch-coverage claim.
- Ruff 0.17.4 passed both files using normal config discovery and `--no-cache`
  after the candidate's file modes were corrected to match pinned main. The first
  mode-mismatched attempt reported `EXE001`; the corrected helper mode was
  verified against the pinned tree and lint passed.
- Three baseline-selected tests passed, and exact one-clause mutants for the
  aggregate byte cap, returned-request identity, and cleanup-error checks each
  failed their paired assertion with the externally judged expected subcase.

The full and trace runs preceded the mode-only correction; their source bytes are
identical to the final candidate, and all source modes now match pinned main.
No native adapter, real process capture, producer/compiler invocation, CI run,
filesystem custody, or OS-confinement result is claimed.
