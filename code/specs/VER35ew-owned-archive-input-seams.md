# VER35ew — Own archive-input fault seams without weakening pinned opens

DESIGN ONLY #22111 under #22109/#21985/#21158. Baseline
6f8a9430d4771aa56e05146cd5fd87b656a72727. Commit before companion docs or any
future code. Current #22104/#22107 failures/conflicts/actual merges and two-PR
limit interrupt local work. No production API, provider, native profile or
policy allowance changes occur here. No additional archive-host qualification is established.

## 1. Existing source and reuse boundaries

`release_gate._artifact_file` borrows a descriptor from
`ver35_candidate._open_regular`; `os.fdopen(...,buffering=0,closefd=False)` owns
only its Python view. ExitStack retains the owning lease, closes it after the
view and calls owner cleanup without a consumer exception. This lets archive
parse errors reach their existing mapping while the pin's final check runs.
`inspect_artifact` separately checks the readable descriptor before/after gzip
and tar consumption and binds compressed length/hash from that same stream.

The pinned reader checks facilities first, rejects parent traversal and walks
all input ancestors with held no-follow directory descriptors. It pins the
leaf using O_PATH before any readable open, admits regular type and one link,
holds trusted current-process `/proc/self/fd`, follows only its fixed leaf pin
link and verifies exact read/pin metadata. Final pin/read checks and descriptor
ownership remain mandatory. Trusted host/procfs, immutable staging and unseen
ABA/multi-file atomicity assumptions remain; no new race or confinement proof.

Existing CAS02 Digest/HashAlgorithm/read ports remain the separate verified
object-store contract. Its LinuxFileBackend explicitly says its nonblocking
read-open then fstat is NOT a metadata-first device guarantee and does not
qualify hostile ancestor/namespace mutation. Do not substitute that weaker
profile for the release input pin, copy its filesystem implementation or create
another store. Archive byte identity is not authenticated source correspondence.

## 2. Smallest proposed owned composition

Keep public `inspect_artifact(path,expected_root=...)` behavior and fixed limits
unchanged in any future migration. Compose the existing trusted native adapter
at the application entry boundary, not from candidate metadata, environment,
caller backend options or a fallback inside reusable parsing. Separate:

- An application-owned pinned input lease factory for exactly the selected
  read-only resource. Its production implementation reuses the existing pin/
  directory/procfs helpers and their complete validation/cleanup ordering.
- A narrow borrowed archive view over that lease: bounded `read(count)` and
  descriptor metadata snapshot, with explicit view release. No path discovery,
  directory listing, write, network, process or independently closeable native
  descriptor is exposed to reusable archive parsing. Native descriptor details
  stay inside the selected adapter.
- Within that same owned native adapter, an explicitly injected private view
  wrapper collaborator permits deterministic view-construction failure tests.
  The lease owns descriptors even when wrapping fails; the wrapper cannot
  transfer ownership or silently change closefd=False. This is not a new
  filesystem operations framework or a public test-only override.

The future exact API/types/error precedence must be separately committed before
implementation. This design does not implicitly add function keywords, reader
protocols or a serialization schema. Every dependency is explicit in owned
constructors/functions; no globals, module/function/class/env/host replacement,
patch registry or source-selected factory. A fake's supported metadata is DATA,
not proof that a real host implements its claimed facility or pin semantics.

Python host-service interface generation is a migration gap. Future declarations
must describe the actual application's scoped read/metadata requirements and
the generated contract must be reviewed before claiming generated enforcement.
A manual bridge or a capability declaration alone grants/enforces nothing.
Consumer-bound attenuation must preserve exactly one selected resource; an
application's broader filesystem authority cannot leak through the read view.

## 3. Preserve each remaining assertion with owned failures

#22109 removes four earlier parser/identity patch sites only in its reviewed
warehouse shelf06a679c95c4ab49b8cec2dc90eead9d03664c591. This does not put that
migration on main. Its remaining three host-patch methods have distinct purposes:

1. Facility absence: an owned unsupported factory refuses BEFORE path walks,
   pin/readable opens or view creation. Verify zero recorded acquisition calls;
   real unsupported platforms still refuse, with no downgraded backend.
2. View-wrapper failure: acquire an owned lease, make its explicit wrapper
   raise a harmless private error, then prove view/pin/read/ancestor/procfs
   owners receive exactly their required cleanup attempts and fixed public
   diagnostics omit private provider text. An independently observed actual
   harmless descriptor is invalid after successful close. No imported fdopen
   spy or a fake close flag standing in for actual cleanup.
3. Observed metadata mutation: the owned lease snapshot seam supplies a
   complete explicit before/after pair differing in a real checked field.
   Require refusal and no promoted inspection result. Retain separate real
   harmless changed-file/stability observations where deterministically possible;
   an invented pair is a branch control, not kernel race/TOCTOU qualification.

Specify view-close/owner-close ordering and what happens when either operation
fails before code. Do not claim a close error proves release or retry a numeric
FD that may have been reused. Positive cleanup/ownership evidence must precede
any usable handoff; unresolved ownership stays failed/quarantined according to
the actual owner contract. No new cancellation/timeout/source backend protocol.

## 4. Delivery and unavailable claims

This three-stage migration requires: design/source preservation first; exact
owned-interface/lifecycle contract and tests before code; then a separately
reviewed implementation/real safe-adapter integration and allowance3->0 only
when actual scoped scan proves zero remaining sites. Preserve every unaffected
assertion, fixed parser budget and refusal. No new allowance, category cap or
enforcement change. Broader pinned-input legacy patches need their own backlog,
not silent removal as part of this slice.

For this docs-only increment inspect committed source/Git identities, preserve
all production/modes/APIs/policy, run docs/lessons/shards/whitespace and mandatory
independent exact-head review. No runtime tests are needed. Future owned fixture
fault controls and real adapter observations must be separately named; a fake,
type or source identity never qualifies Linux, macOS, Windows, arbitrary native
execution, source/effects/origin/F8/F13 or release eligibility. No native/source
SDK/candidate/LLVM/container/private actual artifact inspection/execution,
installer/signing/key/account/enrollment/registry or approval activation.
