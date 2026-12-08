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

The previously recorded v14 focused/full/trace/Ruff results came from a stale
private baseline. That baseline changed the existing `run_command` cwd/environment
parameters and removed three legacy `RunCommandContext` tests. Those results are
historical evidence for that stale candidate only; they do not qualify an additive
change on the pinned main source.

The current candidate is rebuilt from the exact pinned main helper and test-file
preimages. It retains the existing `run_command` implementation and all existing
test classes unchanged, and adds only the typed capture API, its imports, and the
new fake-provider contract tests. Fresh focused, full, statement-trace, project
Ruff, and externally judged mutation-control results are pending for this rebased
candidate. No native provider, producer, compiler, or CI execution is claimed.
