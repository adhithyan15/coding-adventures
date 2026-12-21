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

## Reviewed budget dependency context

This local design preparation starts from reviewed budget shelf
dc94266246b4c4e5b1fec47dc7bdaa3c14a0567f, which includes actual main
033dfe31d22600a878b57523696473eabf2020af. The budget migration remains warehouse-only;
no main availability is inferred. The complete original design from
0800ddd7bafae05e425b476e6b815d19a32bb763 remains this document's prefix. Its original
source inventory describes the earlier baseline; five production/CAS/contract
references remain exact, while the selected test module and allowance now
come from the reviewed budget dependency (the sole archive row7->3 change).
Do not claim those two changed inputs retain their earlier identities.

This three-Markdown delta changes no dependency production/test/policy input.
Its README retains the complete budget dependency prefix, then the exact
original additive seam section; the original root changelog stays byte/mode
exact. Every other budget input and current-main path outside the known
budget/design stack remains exact. The earlier twenty-seven permitted owned
budget fixtures apply by identity; no runtime rerun is needed for this design.
Review the source/reference/prefix proof and docs/shards/whitespace at this
exact head. Manual interface generation, real ownership/effects/origin/consumer
and native/F8/F13/release qualification remain open; no provider activation,
SDK/source/candidate/device/private-artifact/key/account/registry action occurs.

## Fresh budget and current-main warehouse context

This design is prepared on reviewed budget head
ef70d77e8599be9abe7c0b472dd0a03ab156b61d and normal integration
afe2653468cfdf8d43f3e6c4ca7776143b640b70 of actual main
43982abc8c9a932ccd8cba0441c9c0ce69a177e8. These are selected local warehouse inputs;
neither the budget nor this design is thereby available on main. The complete
reviewed design fb2ee0e6dddbdbd9e977eb950763891340066c17 remains the exact prefix,
including its historical dependency observations. Those earlier observations
are historical, not a claim that all current inputs retain old identities.

The three design paths had identical before-inputs on the earlier reviewed
budget base and this fresh integration. Preserve the complete current README
prefix plus the exact original additive design tail and the original root
changelog mode/blob. All other integration paths, including the reviewed
budget controls, current shrink-only policy, parser and native pin sources,
remain unchanged by this design. Five original production/CAS/contract
references remain exact; the selected budget test and current policy are
intentionally newer inputs, not the original identities. Current-main changes
outside the known budget stack remain exact after normal integration.

The budget's 27 permitted fixtures and 18 pure policy contracts were verified
at its exact reviewed head; this three-Markdown increment does not rerun or
expand their coverage. Three remaining host-patched methods are still excluded
from that scoped evidence and remain tracked by the exact policy allowance.
Run full-checkout documentation, lessons, quirks and whitespace checks and an
independent exact-head source/design review here. No semantic expected-red
is manufactured for a documentation-only change. A subsequent main delivery
requires actual dependency availability, fresh integration and review within
the two-main-PR limit. Interface generation, ownership/effects/origin, native
and consumer enforcement, F8/F13 and package release eligibility remain open.
No candidate, private source/artifact, SDK, device, key, account, signing or
registry operation is activated.

## Active budget PR and fresh main context

This design refresh selects archive-budget PR #22301 at
b56e61ac2e405e66b55df7cee73d4bbdeef642f1, then normally integrates actual main
884272449e7ba938e229595fec786b2a96ebfd25 at
2e065031d1522e6e08e2d06210e55658ec041131. The selected PR is still open; neither
its temporary merge SHA nor local ancestry establishes actual main availability.
The complete 170-line reviewed design c7f82391fe9d37d4ee68bbbf851c3638c210c404
remains the exact prefix, including all original historical contexts. New context
is appended rather than replacing those observations or claiming old identities.

The selected budget contributes exactly fifteen paths relative to its shared
main ancestor 7201cbeaa163324c8778a8bc7af3adee4a8d3a8a. The whole actual-main
policy ledger is preserved byte-for-byte except the reviewed archive row count
7->3; all newer upstream allowance deletions, caps, ordering, whitespace, reasons
and references survive. All fourteen non-ledger budget paths retain the selected
PR's exact modes/blobs. Every other newer-main path is retained by integration.

Five original production/CAS/contract references still match. The selected test
modules and current policy are intentionally newer inputs. Twenty-seven permitted
archive controls and eighteen pure policy contracts were checked in the exact
reviewed budget context; their unchanged identities support that scoped evidence,
not a fresh runtime run or expanded coverage here. The three legacy host-patched
methods remain excluded and covered by the remaining exact allowance of three.

This refresh owns three design Markdown paths plus one exact CLI workflow lesson
from the separate observer-design audit. Preserve the original root changelog
mode/blob, append the exact original design README tail after the entire current
README prefix, and keep all production, tests, policy and registry commands exact.
The lesson records private phrase-assertion and correction stops, not runtime
failures. Commit this complete specification before the companion documents.

Run full-view documentation, lessons/quirks, shards and whitespace checks, then
independent exact-head read-only source/design review. No runtime test or semantic
expected-red is manufactured. Two main PRs remain the limit; verified actual
merges/cleanup and concrete #22314 delivery take priority. Main delivery of this
design still requires actual budget availability and fresh integration/checks/
review. Generated host interfaces, attenuation/sealing, native ownership/races,
effects, source/tool/origin, consumers, F8/F13 and release eligibility remain open.
No candidate/private source/artifact/native SDK/device/key/account/signing/registry
action or observer backend is activated.


## Actual merged archive-budget dependency and fresh delivery context

Archive-budget PR #22301 is actually merged at
9d951f65437b545dacb890acb03e4cd35016414a. Its final reviewed source and original
shelf are archived remotely with explicit fetched reachability; the clean owned
worktree was removed only after output custody. This design refresh normally
merges actual main 95170cf394d828887791deaf6fb64eb3a7f19bea into reviewed
898138fff539dc7513a2704728b0c5a53acc5046. Preserve this entire 212-line reviewed
contract as a byte-exact prefix; earlier statements about open dependencies are
historical checkpoints, not current main availability.

Retain all three non-spec own mode/blob identities, every newer actual-main
path and the whole current shrink-only policy ledger. The actual main archive
allowance is three; do not restore its old seven count, other removed rows or
older caps. All five original production/CAS/pin contract inputs and thirteen
other non-ledger archive-budget blobs remain exact. Preserve the entire current
3572-byte budget guide as an exact prefix before the original 698-byte design
tail. Resolve their overlapping append conflict using those complete original
bytes, with no dropped or normalized text. The prior 27 fixture controls and
18 pure policy controls carry only by exact source/test/input identity; the
three legacy host-patched fault methods remain excluded and are not a pass.

This increment stays documentation-only: no collaborator API, backend/provider,
parser, open/close path, native operation, test or policy code changes. Preserve
pin-before-readable-open, exact file/descriptor identity and ownership rules.
Proposed owned fault seams and injected native bridges remain future reviewed
implementation work; fake sequences do not qualify a real host or concurrency,
ABA, failed-close, provider trust or platform availability guarantees.

Require fresh complete current documentation and whitespace checks, explicit
mode/blob/prefix/known-path preservation and independent exact-head review before
a named verified private shelf. Keep the two-main-PR limit while #22331 and
#22344 queue; actual merges, failures and conflicts interrupt this work. Recheck
the independent root changelog rank at actual push time. Preserve all owned
outputs and all 354 observed shared ignored entries, then restore the borrowed
checkout clean without removing it. No actual source/capture factory, native
SDK/candidate/container, registry/key/signing, F8/F13 or release qualification.


## Main delivery after the direct-child bytecode fix merges

This delivery normally merges actual main
751b979db8ab44a118a1b061b8a9b38a89926aca into reviewed archive seam shelf
a214ac016acf757dc4ebb6d6383c181171eab6f2. The direct-child bytecode fix
PR #22331 is actually merged at that main revision; both required native gates
were successful on its exact reviewed head. Its final/original shelves are
archived with explicit fetched reachability and its clean owned worktree was
removed after full output custody. Keep this document's full 251-line reviewed
prefix as historical context rather than rewriting earlier open-PR observations.

Budget #22301 remains actually merged. All four reviewed own paths are exact at
integration, including the complete current budget guide plus original698-byte
design tail. Preserve all newer TypeScript parser changes, the main child-runner
fix, every other incoming path and the entire current shrink-only policy ledger.
All five original production/CAS/pin contract inputs and thirteen other budget
blobs remain exact; no runtime, test, provider, native operation or policy code
changes belong to this design delivery.

Commit this context before selecting the root changelog rank at actual push
time. Rename only this unpublished independent shard to max-rank-plus-one,
retain its entire mode/blob content and heading digest, check its new rank is
unique, and keep every existing main shard unchanged. No shared history rewrite
or invented semantic red is needed for documentation-only delivery.

Fresh complete current documentation, lessons/shards, whitespace and explicit
source/mode/blob/prefix/path preservation precede independent final exact-head
review and a verified named bundle. Prior27 fixture and18 pure-policy evidence
carries only through exact protected source/test/input identities; three legacy
host-patched fault methods remain excluded. Open the prepared PR, attach it
immediately and enable protected squash auto-merge while #22344 continues CI.
Keep at most two main PRs and interrupt for failures/conflicts/actual merges.
Native/provider/procfs/staging/failed-close/ABA/source/effects/origin/consumer/
F8/F13 and release qualification remain unavailable; no signing/registry action.


## Preserve the current approved dependency shrink before CI delivery

The metadata job for reviewed head
05ae02a709558d918238c2177c2f33beda2dcb57 failed because actual main removed
pytest-asyncio from its approved Python dependency names after this branch
started. The shrink-only check correctly refuses the older branch's larger
approved set. The native failure is real, not an expected-red test or permission
to restore a removed dependency. Preserve the complete287-line reviewed design
above before this integration context.

Normally merge current main85768e7dfb2b3f1ea8ec0beaa1e6ce1f96a3bbc4 into
this reviewed design. Retain the entire current approved Python dependency set
and constraints exactly, including pytest-asyncio removal, every monkey-patch
ledger shrink/deletion/cap and all upstream bootstrap/diagnostic/lexer/parser
paths. Do not change ratchet logic, add an exception, reintroduce a name, weaken
checks or edit unrelated upstream whitespace to repair this metadata baseline.

The design still changes only its four original Markdown paths. Keep original
production/CAS/source references, selected guide and all previous runtime/test
inputs exact. This current-main integration creates no archive API or new
semantic red, and earns no new runtime/coverage/native qualification. Earlier
fixture evidence carries only through exact executable/test/input identities.

Freshly run the actual Python third-party dependency check against current main,
whole-ledger/manifest preservation, full current documentation/lessons/quirks
and own whitespace. The failed native job and its cause remain recorded; do not
rerun or cancel it to hide the failure. Obtain mandatory independent exact-head
review, save a verified named bundle and normally push the same PR. Monitor the
new expected head and retain protected squash auto-merge; actual CI failures,
conflicts or merges interrupt warehouse work and the two-PR cap remains.

No native SDK/source acquisition, Rust/LLVM/container/candidate/Q/private actual
source or artifact/device/key/account/enrollment/registry/signing/F13 operation.
This remains DESIGN ONLY; provider/source/effects/origin/consumer/native and
package release qualification stay open.
