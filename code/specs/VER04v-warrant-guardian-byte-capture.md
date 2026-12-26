# VER04v — Guardian byte-capture provider for Warrant handoff

**Status:** Source-only contract proposal for review. It grants no provider qualification, runtime authority, language-lane adoption, cgroup delegation, or release claim.

**Parent:** VER04u (#21354, head 69e4a4792a45626dad2834b5fa0d93ca0a58dd00) defines the verifier-to-real-session handoff and companion evidence record. VER04r keeps the lane manifest closed. This contract specifies one additive implementation path for VER04u provider qualification, using the existing ADJ cgroup guardian. It does not define a new verifier, adapter, or supervisor.

## 1. Scope and compatibility

Implement a byte-capture sibling entry point in the existing guardian, named provisionally supervise_capture, backed by one shared private guardian core. The current supervise API, inherited-stdio behavior, control/status protocol, and existing callers remain byte-for-byte compatible. The guardian must run as its own dedicated process/subreaper; do not invoke its waitpid(-1) reaping path inside a caller process that may own unrelated children.

The injected Warrant ByteCaptureCapability remains the application boundary. It accepts a validated CaptureRequest and maps a closed role to a fixed command, working directory, complete allowlisted environment, output artifact policy, and finite CapturePlan. It never merges ambient environment or accepts caller-provided success. No default capability is added to warrant_negctl.capture_command_bytes.

The capture extension uses existing cgroup creation, child assignment before gate release, subreaper ownership, cgroup kill/empty confirmation, and bounded child reaping. It adds only request-bound launch context and bounded binary stream observation. It does not add general resource sandboxing, network isolation, memory/CPU limits, or writable cgroup setup. Capture/provider qualification remains distinct from public delegated-cgroup qualification.

## 2. Frozen request and result

The capability freezes the request before launch: exact role, argv, absolute cwd, complete sorted env, executable/source identity, stdout and stderr resource IDs, per-stream byte caps, aggregate byte cap, wall timeout, cleanup grace, fresh output location, and output-file count/size caps. Every member is finite. Invalid or missing inputs refuse before fork. Child stdin is /dev/null. At exec, only stdin/stdout/stderr and explicitly granted close-on-exec-safe descriptors remain; all unrelated descriptors are closed.

The sibling API takes an immutable capture plan containing those launch and resource values plus the delegated cgroup root. For the dedicated helper, the parent passes the exact bounded canonical plan on a dedicated read-only config FD; the helper validates it before cgroup creation or fork. The existing supervise API does not acquire new required parameters. The child receives exact cwd and env; it never calls execvpe with os.environ.copy for a Warrant capture.

Run the guardian as a dedicated helper process. The parent reconstructs the typed result from separate transport: subject stdout/stderr inherit pipe endpoints attached to the parent capability; a bounded status pipe (maximum 4 KiB) carries guardian launch, exec, subject, supervisor, and cleanup status only; a distinct control pipe carries EOF cancellation only. The parent drains stdout, stderr, and status concurrently and computes stream observations itself. Binary output never enters the status channel. It returns GuardianCaptureResult only after the guardian helper exits and is reaped. For each stream, record:
- bytes_observed: total bytes successfully read from the pipe; on cap detection it may be only a lower bound (normally cap + 1), never a claim about all bytes emitted;
- bytes_captured: retained prefix length, at most that stream's cap;
- bytes_written: exact prefix length accepted by the evidence writer, including a short-write count on failure;
- bytes_persisted: exact prefix length durably committed by the evidence writer after the bounded commit and atomic receipt publish; null until commit succeeds;
- prefix_sha256: digest of the exact captured prefix;
- eof_observed: true only after an actual zero-length read;
- read_error: absent or a typed OS read failure; never translate a read exception to EOF;
- complete: true only after EOF, no read error, no stream/aggregate cap breach, and confirmed terminal cleanup.

The result separately records launch outcome, exec handshake outcome, subject termination kind and exit/signal, wrapper status where present, guardian/supervisor completion status, timeout, per-stream/aggregate breach, root reap, adopted-child reap, cgroup-empty/removal result, and cleanup failures. Use a close-on-exec exec-error pipe with a bounded typed failure frame. A failure-frame write failure has its own reserved/refused classification. EOF alone on that pipe is not proof of successful exec: missing, contradictory, or unobservable handshake is `EXEC_STATE_UNKNOWN` and fails closed. Require independent exec-success evidence while the leader is live before classifying exit 127 as a subject exit. Distinguish a preflight missing-executable refusal (no fork) from an admitted command whose exec fails after fork. Record an observed return code before any later fallible drain or cleanup.

Companion evidence joins these observations to verifier, wrapper, subject, and supervisor statuses. It preserves the first failure as primary and appends cleanup, persistence, parse, identity-recheck, and reporting failures as secondary. Do not widen VER04r lane-manifest schema. Report acceptance only after identity recheck, manifest validation, complete capture and durable receipt publication. Missing or failed persistence is an explicit incomplete/evidence-persistence outcome, not PASS and not a reason to erase the original failure.

## 3. Capture, deadline, and cleanup rules

Before starting the guardian helper, the parent capability creates stdout, stderr, control, and status pipe pairs plus a bounded plan-config pipe. It makes only parent read ends nonblocking; inherited subject stdout/stderr write ends retain normal blocking semantics. The parent registers stdout/stderr/status readers, then starts the helper with only its designated stdout/stderr writers, control reader, status writer, and config reader passed. It closes its surplus copies, sends one canonical plan of at most 4 KiB through a nonblocking write loop under the launch deadline while the helper reads, and closes the config writer to end the frame. Early helper exit, EPIPE, short framing, or deadline expiry is a setup failure, never an unbounded blocking write. The guardian runs in its own dedicated process. After request validation and cgroup creation, the guardian creates its gate and close-on-exec exec-error pipe before forking the subject. The guardian parent assigns the child to its cgroup, closes child-only endpoints, registers its exec-error reader, and establishes control/status ownership before releasing the gate; the capture parent already has its read endpoints registered. A fault after subject fork but before endpoint registration/release must take the same bounded cleanup path. Child setup applies cwd/env, /dev/null stdin, inherited stdout/stderr, and descriptor closure before exec.

The parent capability uses nonblocking readers and one fair selector loop over stdout, stderr, and status while observing the dedicated guardian process; it retains the control writer only to request cleanup by closing it. Drain both streams without starvation and never block indefinitely on a status or artifact writer. The Guardian status writer sends one bounded record after cleanup through its independent status pipe; the parent drains that pipe concurrently and checks the helper exit code against the record. If a cap/read/deadline fault occurs, the parent closes control immediately, keeps draining stdout/stderr/status under the cleanup deadline, and requires Guardian EOF-triggered cgroup cleanup plus terminal status before any next command. Count every successfully read byte. Read at most the remaining cap plus one byte for a stream or aggregate cap; preserve only the allowed prefix. Apply one absolute monotonic deadline from accepted launch through subject termination and pipe handling. Aggregate-cap arbitration follows the actual fair selector read order; stream prefix allocation may vary with readiness, so record actual bytes and do not claim deterministic cross-stream allocation. Keep config/status writes bounded by their fixed frame ceilings and require complete single-frame parsing; partial or trailing bytes refuse. On timeout, overflow, read error, control EOF, setup exception after fork, or other post-launch exception, preserve the primary classification, stop further subject execution using the owned cgroup cleanup path, and continue bounded drain/reap only until the fixed cleanup deadline. Do not wait indefinitely for inherited pipe writers before initiating cleanup.

A zero-length read is EOF. EINTR and EAGAIN/EWOULDBLOCK are retried within the same absolute deadline. Any other read error marks the stream incomplete. A cap trip is determined by observing cap + 1, while retaining only cap bytes. Preserve partial bytes and counts on failure.

Observe and save the direct leader's terminal status before fallible draining. Do not send a process-group signal after the leader has been reaped or its identity is uncertain. Use cgroup kill/empty confirmation for descendants. Success requires the root's terminal wait/reap and adopted-child waitpid(-1) to reach ECHILD within the cleanup deadline, not merely a WNOHANG result of child=0. Because the guardian is a dedicated process, waitpid(-1) cannot reap unrelated caller children. Cgroup populated=0 and removal are separately recorded; uncertainty in ownership or terminal state blocks acceptance.

## 4. Independent controls

Every negative control begins with an independently judged positive premise, changes one condition, retains unrelated valid inputs, and asserts its exact expected failure class from outside the provider. A generic nonzero exit, a mocked cleanup assertion alone, or an earlier unrelated refusal does not count.

Required provider controls:
1. Exact binary stdout/stderr positive capture, including NUL and non-UTF-8 bytes, independently checking captured prefixes, counts, hashes, EOF, subject status, reap, and cgroup terminal state; include exact-cap followed by EOF as a successful boundary control.
2. Ordinary nonzero subject exit: capture is complete but handoff is refused with the subject status preserved.
3. Prelaunch invalid role/argv/cwd/env/cap/deadline/output policy or unavailable delegation: exact prelaunch refusal and prove no subject fork/exec (the dedicated helper may launch to validate delegation).
4. Separate stdout-cap + 1 and stderr-cap + 1 controls, each with aggregate cap larger than the tested stream cap and the other stream silent: assert the exact stream-limit class and corresponding cap-sized prefix. For aggregate cap + 1, use either one stream whose stream cap is strictly larger than the aggregate cap, or a deterministic two-stream fixture where both individual caps are larger than their writes but their combined bytes exceed aggregate cap: assert aggregate-limit class, total retained prefix equals aggregate cap, observed bytes at least aggregate cap + 1, owned cleanup and root/adopted reap confirmed. Add a separate two-stream stress case that checks fair draining and sum-retained <= aggregate cap without assuming deterministic inter-stream allocation.
5. Deadline: child and new-session descendant are stopped/reaped before return; exact timeout classification; no success marker.
6. Injected EIO after a valid prefix: read-error, not EOF or successful short capture; compare against true EOF and transient EINTR/EAGAIN positive controls.
7. Fault after fork before release/pipe setup and after release during capture: cleanup always entered, original fault remains primary, independent PID/start-identity and cgroup-empty checks prove terminal disposition.
8. Preflight missing executable refuses before subject fork; an admitted non-executable fails through the post-fork exec-error frame. A legitimate exit 127 fixture holds until the independent exec-success witness is observed while live; otherwise expected result is EXEC_STATE_UNKNOWN. Neither case is misreported as the other.
9. Missing, malformed, stale, or contradictory guardian/subject status: exact status disagreement refusal, with no next handoff command.
10. Failure while writing stream/companion evidence: preserve the capture/subject failure plus persistence failure, do not publish a success marker, and allow explicit incomplete reporting.
11. Mutate only the tool-identity map while parsed output is unchanged; reject at the named identity join.
12. Mix fixture/source commit and tree IDs; reject the exact identity mismatch.
13. Inject an early return that bypasses cleanup and an early success marker before durable completion; external checks detect both.
14. Make a control fail first for the wrong preliminary reason; reject it unless its intended target condition was reached.
15. Keep expression, requires, and profile mismatch controls distinct and each preceded by its own positive premise.

Existing unit tests may mock syscall boundaries to test deterministic branches, but those tests do not qualify actual containment. Real positive capture, enforced cap/deadline cleanup, descendant cleanup, and independent ownership proof require an externally delegated writable cgroup-v2 root. No local cgroup bootstrap or privilege change is permitted. If unavailable, run only safe prelaunch refusal and pure schema/validator checks under normal admission and report real-provider qualification as pending.

## 5. Canonical positive handoff and later stages

The first real handoff positive is the existing Rust Board VM CRC lane, bound to one current commit/tree and exact inputs: `code/specs/board-vm-crc.warrant` (blob `bd734a3c5c72302191823c081664eb0f53b242df` at current-main candidate `4d78a994…`); fixture directory `code/specs/fixtures/board-vm-crc-warrant-v2` as registered in `code/programs/go/build-tool/repository_inputs.go` (blob `75e59d25cae3091bde025e99875c6c452183e211`); Rust `evidence.bindings` (`022765ba…`); `code/packages/rust/board-vm-protocol/tests/warrant_evidence.rs` (`429cbb76…`); and committed baseline `code/packages/rust/board-vm-protocol/evidence/test-manifest.json` (`830986d2…`). The existing exporter `code/scripts/run_board_vm_crc_evidence.py` (`56848cc2…`) runs `cargo test --locked -q -p board-vm-protocol --test warrant_evidence` and compares fresh output to that baseline. Rebind every source and fixture identity to the selected current commit/tree before execution. Run the exact independent verify-v2 command on staged spec/profile/corpus/bindings first. Only after verifier success and terminal cleanup may the same qualified provider run the fixed Rust real-export subject. Compare fresh output to the pinned committed baseline from outside the lane, rehash all inputs after both children, and durably commit the companion result. The existing run_board_vm_crc_evidence.py command is a source locator and historical oracle only; its legacy text/unbounded run_command is not the new provider.

This positive proves CRC handoff only. It does not qualify a Go SDK or session behavior. Go-v2 requires the separately admitted/merged #21326 real Go export and its additive selector/binding/manifest stage. A session Warrant and generated real-export transcripts remain a later independent stage. No CRC, build, source-only, or mock result transfers qualification to session correctness.

## 6. Status and non-claims

This contract authorizes source review and implementation planning only. Provider qualification requires exact source/tool manifests, independent positive and named negative controls, raw captured results, external review, and its separately admitted execution profile. Public delegated-cgroup positive evidence remains pending. Fuzzing, general containment, security certification, release readiness, and hardware claims are outside scope.

## 7. Pure capture-grant preflight

### 7.1 Boundary and denial fields

On Linux/POSIX, `_preflight_capture_grant(expected, candidate) -> _CaptureGrant` is the pure validation boundary for a proposed capture grant. `expected` is trusted, consumer-owned authority and `candidate` is independently supplied. Both inputs must remain stable during the call. Each must be an exact instance of the frozen private `_CaptureGrant` type containing an exact frozen `CaptureRequest`.

Validation completes the whole expected grant before starting the candidate grant. For each grant, it checks the outer type, then the presence of all grant fields in §7.2 order before examining the request type or any field value. It next checks the exact request type. It then walks request fields in §7.2 order, checking each field's presence and validating that field's value completely before advancing to the next request field. There is no separate all-request-fields presence pass. After the request is complete, it checks the remaining grant values in §7.2 order. Both complete values must be valid before comparison. Comparison checks exact type before value, so integer `5` and float `5.0` differ. The first valid unequal field raises `_GrantDenied`, a private `CaptureDenied` subclass whose `.field` is the unprefixed field name, such as `request.argv`. An invalid or missing field reports a label-prefixed dotted or indexed name, such as `candidate.request.env[0].key`. A wrong outer type reports exactly `expected` or `candidate`. All malformed and drift denials raise `_GrantDenied`. Comparison visits the request members in §7.2 order before the remaining grant members in §7.2 order. Equal stream identifiers use `expected.request.resource_ids` or `candidate.request.resource_ids`.

#### Presence-order examples: defensive exact-instance states

Start with two complete, valid, matching grants and fresh requests. Modify
only the selected, self-owned exact fixture instance to model the row below;
the other grant remains complete and valid. Keep both inputs stable during
the call. These are normative expected outcomes, not recorded test results
or calls to public constructors.

`CaptureRequest` declares all ten fields in §7.2 without defaults. In these
examples, an absent `timeout_seconds` means the instance attribute is absent,
not set to `None` and not supplied by a class-level fallback. Such malformed
frozen states are defensive test inputs, not ordinary constructor behavior.
Future tests may prepare only their own fixture instance; they must not
change a class, module, imported object, or shared global state.

| Selected grant's defensive state; all unmentioned fields valid | Selected `expected`: exact `.field` | Selected `candidate`: exact `.field` |
|---|---|---|
| `request.role = CaptureRole.RUST_MANIFEST_BUILD`; `request.timeout_seconds` absent | `expected.request.role` | `candidate.request.role` |
| `request.role = CaptureRole.ORACLE_VERIFY_V2`; `request.timeout_seconds` absent | `expected.request.timeout_seconds` | `candidate.request.timeout_seconds` |
| Outer `cleanup_grace_seconds` absent; `request.role = CaptureRole.RUST_MANIFEST_BUILD` | `expected.cleanup_grace_seconds` | `candidate.cleanup_grace_seconds` |

The first row distinguishes paired request presence/value validation from an
upfront request-presence sweep. The second reaches the missing final request
field after every earlier request value succeeds. The third establishes
that all outer grant presence checks precede request validation.

This direct preflight rule does not change public constructor checks,
section 7.2 field order, or section 8's section-7-then-profile passes. The
wire parser still has its earlier structural key/type walk: it can refuse
SCHEMA before typed-grant validation. A missing JSON key is not an absent
attribute on a malformed exact frozen request.

### 7.2 Validation contract

Request fields are checked in this exact order: `role`, `argv`, `cwd`, `env`, `stdout_resource_id`, `stderr_resource_id`, `max_stdout_bytes`, `max_stderr_bytes`, `max_total_bytes`, `timeout_seconds`. Grant fields are checked in this exact order: `request`, `executable_sha256`, `source_sha256`, `tool_sha256`, `input_sha256`, `profile_sha256`, `delegated_root_sha256`, `ownership_policy`, `reap_policy`, `output_directory`, `output_count`, `max_output_file_bytes`, `max_output_total_bytes`, `cleanup_grace_seconds`.

The role must be the `CaptureRole.ORACLE_VERIFY_V2` enum member itself. All text fields require exact built-in `str`, excluding subclasses. `argv` is a nonempty exact tuple of exact strings. Text is nonempty except environment values, contains no NUL, and encodes as strict UTF-8. The executable path, `cwd`, and `output_directory` are normalized absolute lexical paths. POSIX paths beginning `//` are rejected. These checks do not resolve paths or establish filesystem containment.

`env` is an exact tuple of exact two-item tuples of strings. Keys are nonempty, contain no `=`, and are unique and sorted by case-folded value. Values may be empty. Resource identifiers match `[A-Za-z0-9][A-Za-z0-9._:-]{0,254}` and stdout and stderr identifiers differ.

Each request byte cap is an exact integer from 1 through 67,108,864 inclusive. Booleans and integer subclasses are excluded. The aggregate cap does not exceed the sum of the stream caps. Timeout is an exact integer or float, excluding booleans and numeric subclasses, finite, greater than zero and at most 86,400 seconds.

All six digest fields are exact 64-character lowercase hexadecimal strings. This validates syntax, not freshness or correspondence to a file. `ownership_policy` is exactly `guardian-owned-child`; `reap_policy` is exactly `root-and-adopted-reap`.

`output_count`, `max_output_file_bytes`, and `max_output_total_bytes` are exact positive integers, excluding booleans and subclasses. Total output bytes do not exceed count multiplied by per-file bytes. `cleanup_grace_seconds` is an exact positive integer or a finite positive float, excluding booleans and numeric subclasses. There is no global maximum for output count, file bytes, or cleanup grace. The trusted consumer sets practical bounds before use.

### 7.3 Result and constructor boundary

After validation and exact-type/value comparison succeed, preflight returns a fresh outer grant and fresh inner request rebuilt from `expected`. Immutable strings and tuples may be shared. It returns no value on denial. Public constructors retain their existing `TypeError` and `ValueError` behavior; those errors are distinct from preflight `CaptureDenied` results. Low-level mutation that creates malformed frozen values is tested as defensive internal state, not ordinary constructor coverage.

### 7.4 Evidence and limits

Promotion evidence calls the actual helper and includes an independently judged valid pair, a positive reconstruction check, and named negative controls with literal expected `.field` values. Controls cover expected-before-candidate ordering, invalid-before-drift ordering, request and grant validation, and valid field drift. A source-sensitive control must fail when a relevant preflight check is removed. Include a discriminator mutant proving that cleanup `5.0` and `5` are distinguished at the intended assertion.

For the exact source bytes under review, report coverage of all added executable lines, including unreachable lines, and all branch exits. Apply the 95% threshold to that scoped added-line profile with no exclusions. Report whole-module coverage separately as partial when appropriate, using those same source bytes; do not transfer coverage from stale source or an older broader program. These controls establish only pure preflight behavior. They do not establish provider qualification, generated Warrant behavior, filesystem containment, digest freshness, serialization safety, output freshness, process launch safety, or hardware or language adoption. This section adds no default launcher, cgroup, execution, delegation, or release authority. §§1–6 remain unchanged. No universal vulnerability claim follows.

## 8. Bounded capture configuration frame

### 8.1 Scope and commitment order

This section fixes the configuration transport prerequisite in sections 2-3.
Sections 1-7 remain byte-for-byte unchanged. Commit this contract before
implementing a codec or transport.

Extend the existing guardian/shared private core, not a second supervisor or
default launcher. A pure codec only validates bytes and rebuilds immutable
values: no descriptors, clocks, streams, cgroups, child launch, or cleanup
attestation. Parent read accounting remains VER04x. A valid config requests
independently provisioned authority; it never establishes that authority or
writable cgroup delegation. Real provider positives and cleanup qualification
still require the separately admitted delegated environment in section 4.

### 8.2 Closed wire value and type fidelity

The complete wire value has exactly four keys:

| Key | Value |
|---|---|
| `schema` | Exactly `warrant-capture-config/v1`. |
| `grant` | Closed fourteen-field grant from section 7.2. |
| `deadline_monotonic_ns` | Exact JSON integer in 1 through 2^63-1. |
| `delegated_root_identity` | Four exact JSON integers `[dev,ino,uid,mode]`. |

The grant includes the closed ten-field `request` from section 7.2. No
extension keys, numeric file descriptors, arbitrary roles, success booleans,
or caller-supplied cleanup claims are admitted. Arrays reconstruct the exact
tuples required by section 7; each environment pair is a two-string array.
Preserve array order and string values, without sorting or repairing them.
Section 7's case-folded environment uniqueness/order checks still apply.

The role string is exactly `oracle_verify_v2`, reconstructed as the enum
member `CaptureRole.ORACLE_VERIFY_V2`. No Rust or snapshot role is admitted
by this wire version. Additional roles need separate additive contracts and
independently bound command/source tables.

Each of `request.timeout_seconds` and `cleanup_grace_seconds` is a closed
one-member tagged object:

| Exact wire object | Reconstructed type |
|---|---|
| `{"int":5}` | Exact built-in integer 5. |
| `{"binary64":"4014000000000000"}` | Exact binary64 float 5.0. |

An integer member is an exact JSON integer, excluding bool. A binary64 member
is sixteen lowercase hexadecimal digits encoding IEEE-754 binary64 bits in
most-significant-byte-first order. Decode bits without decimal rounding or
conversion through an integer. Preserve exact type even when values compare
numerically equal. Nonfinite, negative, positive-zero and negative-zero
times are invalid. A bare JSON number is not a tagged time.

### 8.3 Canonical bytes and bounds

The complete frame, including one final LF, is at most 4096 bytes. Observing
byte 4097 causes immediate SIZE refusal without waiting for EOF. No prefix
is accepted as a complete value.

Use strict UTF-8 without BOM; reject lone surrogates and duplicate keys at
every object depth. Reject invalid escapes, truncation and trailing JSON
values. Before constructing an object tree, bound structural nesting to
eight containers and JSON value nodes to 512 (including containers, excluding
key spellings). Structural-limit failure returns no partial value.

Canonical spelling is compact ASCII JSON: recursively sort object keys by
Unicode code point; commas/colons have no surrounding space; use lowercase
four-digit `\u` escapes for non-ASCII scalars (a valid surrogate pair for
non-BMP scalars), standard short JSON escapes for backspace/form feed/LF/CR/
tab, escapes for quote/backslash, and lowercase `\u00hh` for other controls.
DEL (U+007F) is encoded exactly as `\u007f`, never as a literal DEL byte.
Integers use shortest decimal spelling, without plus, redundant zeroes or
negative zero; literals are lowercase. Append exactly LF. Literal non-ASCII
bytes, alternative escapes, whitespace, CRLF, a second LF or missing final
LF are noncanonical. Object key order grants no authority.

Equivalently, on this value domain the spelling is
`json.dumps(value, sort_keys=True, ensure_ascii=True, allow_nan=False,
separators=(",", ":")) + "\n"`. The guardian's existing indented status
encoder is not the config encoder.

This wire profile adds practical ceilings, without changing section 7's
general pure-preflight domain:

- `argv`: 1-64 strings; environment: 0-32 pairs.
- Each text value: at most 1024 strict UTF-8 bytes; environment keys: at most
  128 bytes. Resource IDs retain their 255 ASCII-character section 7 bound.
- Capture caps retain exact integer 1..67,108,864 and the aggregate relation.
- `output_count`: 1..64; each output byte cap: 1..67,108,864; preserve
  `max_output_total_bytes <= output_count * max_output_file_bytes`.
- Timeout: at most 86,400 seconds; cleanup grace: at most 60 seconds. Each
  must convert to at least one whole nanosecond.
- Root device/inode: exact integers 1..2^63-1; UID: 0..2^63-1; mode: 0..4095.

Convert a tagged time using its exact integer or binary64 rational value,
multiply by 1,000,000,000, and floor once. Do not multiply an already rounded
float. A positive sub-nanosecond value flooring to zero is refused. These
representation ceilings do not reserve output space or justify a launch
whose independently admitted role budget is insufficient.

### 8.4 Trusted bootstrap, deadline and root

Outside the frame, the consumer provisions an immutable trusted context:
the exact expected section 7 grant; accepted-launch and absolute-deadline
CLOCK_MONOTONIC nanoseconds; the operator-provisioned cgroup path and expected
root identity; and the owned descriptor-role table. Validate the expected
grant completely before candidate authority comparison. Invalid trusted
context is bootstrap refusal, not discrimination of an adversarial frame.
Validate the entire expected grant in the full section 7 validation order
first. Only after that succeeds, run a separate wire-profile pass, in
request-member order followed by remaining-grant-member order. In this
profile pass check a container's cardinality before its elements, elements
by index, and an environment key before its value; check each field's
practical ceiling and exact whole-nanosecond condition at that field. Thus
no earlier profile-ceiling failure hides a later section 7 failure.
Then validate the expected root tuple and its digest agreement; then
accepted/deadline integer domains, accepted < deadline, and
deadline - accepted <= exact expected timeout; then clock domain and the
complete owned-FD metadata. The expected grant and context
must stay immutable. Any such failure is BOOTSTRAP before candidate reads,
with the first failing known field (expected grant order, root tuple then
its digest, accepted_ns, deadline_ns, clock_domain, fd_table).

Choose the deadline before helper creation. Frame deadline must equal that
trusted deadline, be after the accepted-launch timestamp, and have an
interval no larger than the exact converted request timeout. Parent and
helper use the same boot/monotonic-clock domain. Never rebase a deadline
after receipt or let a delayed frame purchase another timeout interval.

Frame root identity must equal the independent expected tuple. For this wire
profile, `delegated_root_sha256` hashes the canonical ASCII JSON array
`[dev,ino,uid,mode]` plus LF. Require both tuple equality and this digest.
A candidate-derived digest cannot provision its own root, and section 7's
digest syntax validation establishes neither live identity nor delegation.

The live guardian opens only the operator-provisioned path using its existing
safe root-opening policy; it verifies descriptor/name identity and cgroup-v2
type and confirms separately granted writable delegation before command
cgroup creation/fork. Record live identity separately. A stale, substituted,
unavailable or nondelegated root refuses before subject fork. A successful
pure decode is not this live check.

Valid command, source/tool/input/profile, output-authority or numeric-type
drift refuses by exact expected-grant comparison, in section 7's request-
before-remaining-grant order. There is no caller proof flag or role alias.

### 8.5 Owned descriptors and transport

Inherited helper roles remain exactly the subject stdout writer, stderr
writer, control reader, status writer and config reader from section 3.
There is no implicit sixth inherited root FD. The trusted root bootstrap
above is not a plan-provided descriptor.

Before any config read, establish the owned role table: exact nonnegative FD
integers, expected pipe types/access directions and retained identities, no
alias between distinct roles, and no unlisted inherited descriptor. The
config endpoint is a read-only pipe and status a separate write-only pipe.
Never select an FD from frame contents. Violations are FD_BINDING with zero
config reads and no subject fork.

The parent writes one frame through the designated nonblocking config writer
in chunks at most 4096. Advance only by bytes actually written. EINTR and
EAGAIN/EWOULDBLOCK retry within the same absolute deadline; EPIPE or another
write/read error is transport failure. Close the completed writer once.

The helper reads nonblockingly, requesting at most the remaining frame
allowance plus one overflow byte. EOF is required even after complete JSON
and LF. Short read is not EOF; partial/unvalidated config never forks or
releases a subject. Empty EOF, truncation and trailing/contradictory frames
refuse.

At each transport observation, control EOF cancellation precedes expired
deadline, which precedes a simultaneous transport fault. Continue these
checks after EOF and before binding or side effects. Immediate SIZE on the
4097th observed byte does not wait for another observation. Controls must
reach their intended gate; an unrelated earlier refusal cannot satisfy them.
These are observed safe-point rules, not atomic asynchronous-absence or
preemptive timing claims.

After helper creation, any failure closes control to request the existing
cleanup; drain bounded status/streams and wait for the helper within the
reserved cleanup interval. Any already-created subject uses unchanged owned
cgroup/root/adopted-child cleanup. A pre-fork config refusal records no
subject, not a fabricated successful reap. Cleanup/status/persistence failure
blocks acceptance and retains the primary then ordered secondary failures.

Once deadline expiry is observed, permit cleanup only; do not extend subject
work. This is enforced at the specified observations, not an atomic scheduling
guarantee. Drain/reap/evidence work may use only the independently reserved cleanup interval, bounded by
the admitted grace and outer phase deadline; it never extends target work.
Sections 2-6 still govern separate status and durable evidence. This section
does not define a replacement status codec or claim durable evidence from a
pure config denial.

### 8.6 Typed refusals and deterministic order

A denial has exactly `code` and `field`. Field is null or a known ASCII
dotted/indexed path of at most 128 characters. Never reflect an unknown
candidate key or value into it. Codes are BOOTSTRAP, FD_BINDING, CANCELLED,
DEADLINE, TRANSPORT, SIZE, SYNTAX, SCHEMA, TYPE, NONCANONICAL, VALUE,
DEADLINE_BINDING, ROOT_BINDING and ROLE_BINDING. The separate live-root
check additionally uses ROOT_UNAVAILABLE. Future status projection retains
these fields separately from subject/supervisor/cleanup observations.

After trusted context validation in 8.4, supplied descriptors whose actual
identity/type/access/alias violates valid role metadata yield FD_BINDING at
the relevant fixed role name, such as config_fd, before config reads.
Metadata itself must use exact FD integers in 0..2^31-1. Timestamp domains
are exact integers in 0..2^63-1, with a positive deadline. Wrong context
types/domains or consistency are BOOTSTRAP, never candidate TYPE or VALUE.

Use this candidate/transport order:

1. Before each read, handle already observed control EOF, expired deadline,
   then transport fault: CANCELLED before DEADLINE before TRANSPORT. If a
   read returns data, count it and check SIZE immediately, before post-read
   cancellation/deadline observations. Thus a returned 4097th byte wins over
   a later same-turn cancellation/deadline observation, whereas observed
   pre-read cancellation prevents that read entirely. Retain that event
   order; do not infer all facts were observed atomically.
2. Encoding/JSON/duplicate/surrogate/depth/node-bound errors are SYNTAX at
   null field. No partial tree is returned.
3. Walk structure and primitive types depth-first in declared field order:
   outer schema, grant, deadline_monotonic_ns, delegated_root_identity;
   grant and request use section 7 order. A nonobject at an object position
   is TYPE at its fixed path. At each object, missing known keys are checked
   first in that object's declared order; the first is SCHEMA at its known
   path. Only then check extra keys: SCHEMA at the fixed parent path
   config, grant, or grant.request, irrespective of the extra key's text,
   length or sorting. The schema value is checked immediately: nonstring
   is TYPE at schema, wrong version is SCHEMA there.
   A time object must have exactly one allowed member int or binary64;
   empty, unknown or multiple tags are SCHEMA at the known time-field path.
   Primitive member mismatches are TYPE at the known member path.
   Root identity must be an array of exactly four values; each environment
   pair must be an array of exactly two values. Wrong container or arity is
   TYPE at delegated_root_identity or grant.request.env[i]. Element types
   are then checked in index order. This is one ordered walk: an earlier
   TYPE can precede a later SCHEMA, not a global schema-before-type sweep.
4. Structurally typed but differently spelled bytes are NONCANONICAL at null
   field. Integer -0 is not claimed to retain a sign after JSON parsing:
   its raw spelling is refused here.
5. Complete all section 7 value checks first, in section 7 order, without
   interleaving wire-profile ceilings. Only after section 7 succeeds, run
   the separate profile pass in the request-then-remaining-grant order and
   within-field order defined in 8.4. Then check outer deadline/root integer
   domains. Failures are VALUE at known wire paths rooted at grant, or the
   outer deadline/root path. Binary64 bit syntax is checked at its time
   field before its finite/positive section 7 checks; whole-nanosecond and
   additional time ceilings belong to the later profile pass. Invalid outer timestamp/root integer ranges
   are VALUE; bool or another wrong primitive type already failed TYPE.
   Wire invalid-field paths use grant.request... or grant...; exact-grant
   comparison paths below retain section 7's unprefixed names.
6. After valid values, deadline inequality OR a candidate timeout shorter
   than deadline - accepted is DEADLINE_BINDING at deadline_monotonic_ns,
   even if its deadline equals the trusted deadline. Expected-context span
   inconsistency was already BOOTSTRAP before any candidate read.
7. Root tuple mismatch, then root digest mismatch, is ROOT_BINDING at
   delegated_root_identity then grant.delegated_root_sha256. These bindings
   run before exact expected-grant comparison.
8. A valid unequal typed grant is ROLE_BINDING at section 7's first unequal
   field. Compare the complete grant, including its root digest; preceding
   wrapper checks never widen expected authority.
9. The separate live-root check can report ROOT_UNAVAILABLE at
   delegated_root_identity. It cannot produce provider-positive evidence
   when writable delegation is unavailable.

The pure codec does not call a clock, touch an FD or open a root. Its trusted
context carries validated immutable numeric/identity inputs; owned outer
transport performs observations and operational refusals. Tests label the
layer. A wrong preliminary refusal never satisfies a later target condition.

### 8.7 Finite evidence and successor gates

Use independently specified literal bytes/typed expectations. Establish
separate valid integer-time and binary64-time premises under matching
trusted contexts. Vary one intended condition, or state an explicit priority
tie and expected first observation.

Required controls cover canonical/binary text; 4095/4096 valid frames and
immediate 4097 refusal; empty/truncated/trailing/invalid-UTF-8/BOM/duplicate/
surrogate/depth/node-overflow frames; closed keys/version, bool/bare/mistagged numerics,
noncanonical whitespace/escapes/integer negative zero, int-versus-float
drift; nonfinite/negative-zero/sub-ns/above-bound times; casefold duplicates,
roles, paths, resource aliases and cap relations; valid command/source/
profile drift; deadline rebasing, root tuple/digest drift; owned FD type/
direction/alias; partial-write/EPIPE, EOF gating and cancellation/deadline/
transport priority. Check each intended refusal after a successful premise.

Future implementation evidence must preserve raw bytes, contexts, actual
typed results and source identity, with a source-sensitive compiled control
discriminating numeric-type fidelity and pre-side-effect refusal. Label pure
inputs, source copies and synthetic contexts; they do not prove real kernel
signals, descriptors, cgroups, cleanup, provider or registered-route behavior.

The following matrix is a minimum finite subset, not complete coverage of
all mandatory boundaries above. It specifies expected observations, not
executed tests. Freeze independent literal bytes and trusted contexts before
future implementation execution. The public [literal/context casebook](fixtures/warrant-capture-config-v1/cases.json) retains all exact raw bytes.

For each row, copy trusted_fixture, then replace each listed context_delta
member at top level, with no recursive merge. A nested expected_grant is a
complete replacement. Its tags denote literal expected types constructed
independently, never by the decoder under test. All FD/event/root-availability
context facts are synthetic test inputs, not live observations or authority;
a production provider must not import this casebook or trust its booleans.
A no-EOF wait row is not acceptance or an executed transport result.

| ID | Layer | Intended condition | Expected outcome |
|---|---|---|---|
| P01 | Wire | Canonical integer-time frame | Valid under matching context |
| P02 | Wire | Canonical binary64-time frame | Valid under matching context |
| P03 | Wire | Canonical Unicode text | Valid under matching context |
| P04 | Wire | Valid 4095-byte frame | Valid under matching context |
| P05 | Wire | Valid 4096-byte frame | Valid under matching context |
| P06 | Wire | Canonical DEL escape | Valid under matching context |
| F01 | Wire | 4097th byte before EOF | SIZE |
| F02 | Wire | Empty EOF | SYNTAX |
| F03 | Wire | Invalid UTF-8 | SYNTAX |
| F04 | Wire | UTF-8 BOM | SYNTAX |
| F05 | Wire | Lone surrogate escape | SYNTAX |
| F06 | Wire | Duplicate schema key | SYNTAX |
| F07 | Wire | Truncated object | SYNTAX |
| F08 | Wire | Trailing second object | SYNTAX |
| F09 | Wire | Depth-nine syntax before wrong-root type (priority tie) | SYNTAX |
| F10 | Wire | Unknown closed key | SCHEMA at `config` |
| F11 | Wire | Wrong schema version | SCHEMA at `schema` |
| F12 | Wire | Boolean capture cap | TYPE at `grant.request.max_stdout_bytes` |
| F13 | Wire | Float in integer tag | TYPE at `grant.request.timeout_seconds.int` |
| F14 | Wire | Insignificant whitespace | NONCANONICAL |
| F15 | Wire | Integer negative-zero spelling | NONCANONICAL |
| F16 | Wire | Rust role in oracle wire version | VALUE at `grant.request.role` |
| F17 | Wire | Case-fold duplicate environment | VALUE at `grant.request.env[1].key` |
| F18 | Wire | Aliased stream resource IDs | VALUE at `grant.request.resource_ids` |
| F19 | Wire | Aggregate cap above stream sum | VALUE at `grant.request.max_total_bytes` |
| F20 | Wire | Binary64 NaN | VALUE at `grant.request.timeout_seconds` |
| F21 | Wire | Binary64 negative zero | VALUE at `grant.request.timeout_seconds` |
| F22 | Wire | Positive sub-nanosecond timeout | VALUE at `grant.request.timeout_seconds` |
| F23 | Wire | Cleanup above 60 seconds | VALUE at `grant.cleanup_grace_seconds` |
| F24 | Wire | Relative working directory | VALUE at `grant.request.cwd` |
| F25 | Wire | Literal DEL instead of canonical escape | NONCANONICAL |
| F26 | Wire | Root identity arity three | TYPE at `delegated_root_identity` |
| F27 | Wire | Environment pair arity three | TYPE at `grant.request.env[0]` |
| F28 | Wire | Multiple time tags | SCHEMA at `grant.request.timeout_seconds` |
| F29 | Wire | Unknown time tag | SCHEMA at `grant.request.timeout_seconds` |
| F30 | Wire | Bare numeric time | TYPE at `grant.request.timeout_seconds` |
| F31 | Wire | Long non-ASCII unknown key; fixed parent field | SCHEMA at `config` |
| F32 | Wire | Missing known argv before extra key | SCHEMA at `grant.request.argv` |
| F33 | Wire | 513 value nodes before wrong-root type | SYNTAX |
| F34 | Wire | Boolean root UID | TYPE at `delegated_root_identity[2]` |
| F35 | Wire | Deadline above signed-63-bit domain | VALUE at `deadline_monotonic_ns` |
| C01 | Binding | Valid int-to-binary64 type drift | ROLE_BINDING at `request.timeout_seconds` |
| C02 | Binding | Valid command drift | ROLE_BINDING at `request.argv` |
| C03 | Binding | Valid absolute-deadline drift | DEADLINE_BINDING at `deadline_monotonic_ns` |
| C04 | Binding | Root tuple mismatch | ROOT_BINDING at `delegated_root_identity` |
| C05 | Binding | Root digest mismatch | ROOT_BINDING at `grant.delegated_root_sha256` |
| C06 | Binding | Valid source digest drift | ROLE_BINDING at `source_sha256` |
| C07 | Binding | Valid profile digest drift | ROLE_BINDING at `profile_sha256` |
| C08 | Binding | Equal deadline but candidate timeout cannot cover span | DEADLINE_BINDING at `deadline_monotonic_ns` |
| T01 | Synthetic outer context | Config/status FD identity alias | FD_BINDING at `config_fd` |
| T02 | Synthetic outer context | Cancellation/deadline/EPIPE tie | CANCELLED |
| T03 | Synthetic outer context | Deadline/EPIPE tie | DEADLINE |
| T04 | Synthetic outer context | Partial write then EPIPE | TRANSPORT at `config_fd` |
| T05 | Synthetic outer context | Live delegated root unavailable | ROOT_UNAVAILABLE at `delegated_root_identity` |
| T06 | Synthetic outer context | Cancellation after config EOF | CANCELLED |
| T07 | Synthetic outer context | Regular-file config FD | FD_BINDING at `config_fd` |
| T08 | Synthetic outer context | Write-only config reader | FD_BINDING at `config_fd` |
| T09 | Synthetic outer context | Invalid expected trusted grant | BOOTSTRAP at `expected.request.timeout_seconds` |
| T10 | Synthetic outer context | Full bytes with EOF still absent | Wait for EOF; no subject fork |
| T11 | Synthetic outer context | Read overflow before post-read cancellation/deadline | SIZE |
| T12 | Synthetic outer context | Pre-read cancellation prevents overflow observation | CANCELLED |
| T13 | Synthetic outer context | Trusted root digest inconsistent with tuple | BOOTSTRAP at `expected.delegated_root_sha256` |
| T14 | Synthetic outer context | Trusted deadline span exceeds expected timeout | BOOTSTRAP at `deadline_ns` |
| T15 | Synthetic outer context | Trusted output count exceeds profile ceiling | BOOTSTRAP at `expected.output_count` |

Malformed trusted-grant rows describe defensive synthetic internal states;
they do not claim public constructors ordinarily produce malformed frozen
values. Their construction must remain labeled separately from normal APIs.

Independent exact-byte normative/security review of this contract and its
literal/context expectations precedes implementation. After commitment, pure
codec implementation is a separate admitted task; transport/shared-core real
controls follow later. Public delegated-provider qualification, real
verifier/CRC export, Go-v2/session work, SDK publication and all-language
adoption remain open. No runtime/source-writing permission, native execution,
fuzzing or cap expansion follows from this specification.
