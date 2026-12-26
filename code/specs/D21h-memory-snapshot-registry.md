# D21h — Private memory snapshot registry, before generated guard activation

Work item #22040 under #22033, stacked on reviewed D21f/g. Commit this exact
API/trust/packaging contract before tests or runtime code. Implement a bounded
memory-only engine in D21a's planned capability-registry owner. No generated
library guard or native/browser provider is activated; the remaining #22032/
#22033 checks are not presumed complete. No release qualification or F13.

## 1. Public entries and trusted configuration

Create @coding-adventures/capability-registry with runtime dependencies empty.
The public root exports verifySnapshotReadHandle(handle, expectedBinding) and
read-only metadata types. The sole privileged public subpath /host exports
createMemorySnapshotIssuer(snapshotBytes, resourceLabel, readBytes,
reservedBytes, readAttempts), exactly five arguments. No default backend,
provider callback, parser/verifier, native origin string or global sentinel.
Internal implementation modules are not declared package exports. No /testing
entry is shipped. Reuse private registry ownership, not a VER35-local store.

The host constructor is an explicit trusted program-composition authority
boundary, not a library API or DATA admission function. snapshotBytes are
untrusted byte data; the label/three limits are trusted program decisions but
still strictly validated. They are primitive arguments, never an alleged grant
or admitted-catalog object. Before using this lane with declared requirements,
the program must admit original manifest/catalog/binding bytes through D21g and
pass the resulting exact label/limits, bounded by its own authorization. The
constructor cannot authenticate the chosen catalog or certify that this wiring
happened. That actual generated context/source/artifact/CI binding remains
#22032/#21161; this engine does not weaken D21f's composition obligation.

Validate label as D21c's lowercase ASCII component1..64. Limits are positive
true safe integers, read<=reserved, within fixed profile hard ceilings65536,
8388608 and4096. They can be lower. Unknown/nonprimitive/coercible values,
negative zero, wrong arity and invalid ordinary byte storage refuse with fixed
SnapshotRegistryError (name SnapshotRegistryError, message
"snapshot registry input is unsupported", code InvalidRequest). Error
codes Denied/BudgetExceeded/Io represent identity/allocation/internal-source
construction refusals, without caller text or native exception details.
Unsupported profiles/actions have no constructor or interpretation here.

Copy0..8388608 selected bytes into private ordinary memory, checking native
Uint8Array element kind, exact supported view prototype and ordinary backing
buffer before copying. Reject proxies/shared/detached/non-byte views and avoid
caller properties/iterators. Empty snapshots are valid; a detached empty view
must remain distinguishable/refused. Reuse the reviewed captured raw primitive
approach with this explicitly zero-length-capable role. VM intrinsics are
assumed intact; no hostile-realm/kernel guarantee or native path is acquired.

## 2. Issuer authority and sealed binding allocation

Return a frozen null-prototype authority object exposing only
issue(readBytes, reservedBytes, readAttempts), exactly three arguments. Only
the trusted program retains it. Its method requires the exact sealed authority
receiver; copied/cloned/proxy/foreign receivers refuse Denied without property
inspection/provider work. No name-based issuer lookup or caller origin flag.
One root owns exactly one private resource identity and permanently origin sim.
Identical labels/bytes in another root are different resources/issuers.

Validate child arguments against the immutable root per-read cap and root
original limits, then remaining root reserved-byte/attempt allocations and
maximum64 successful issuances per root lifetime. No partial/silent narrowing.
A rejected validation/allocation changes no balance and delegates no source
read/cleanup. An accepted allocation reserves its full child bytes/attempts and one of the
64 lifetime issuance slots before constructing the private reader or returning
a handle. If trusted reader construction subsequently fails, report fixed Io
without a handle and do not refund that accepted allocation/slot. This is
different from an allocation denial, which changes no balance. No refund on
short read, EOF, error, interruption or close. Later issuance cannot replenish
or reuse an earlier allocation. Authority is local to this root, not a global
process quota; trusted code can create another root, which remains a distinct
explicit authority decision rather than a bypass of an existing grant.

issue returns a frozen null-prototype pair with exactly binding and handle.
The binding is an empty frozen null-prototype opaque identity; handle exposes
only read/close. Private WeakMaps own root/binding/handle records and all cursor,
EOF, pending/terminal/cleanup and balance state. Never return provider, parent,
source bytes, mutable record or native descriptor. Independent handles have
independent cursors/state, even with shared private immutable backing bytes.
The program exports only its selected verification binding to a future fixed
consumer-bound guard context and gives the library only its reader bag.

The handle's public TypeScript carrier is unknown until runtime verification;
implementation-local result shapes are not a second generated capability-port
format. D21d's private nominal type brand is not replaced by a structural runtime
seal. Shared generated ports/typed guard remain #22032 work, not a reason to
claim this engine is a completed library binding.

## 3. Read-only verification and ordinary operation

verifySnapshotReadHandle takes exactly two unknown inputs. Wrong arity, invalid/
forged/structural/cloned/proxy/foreign handles, wrong bindings or closed handles
return undefined without invoking caller getters/traps/methods. Success requires
the private handle record and private binding record to designate the same
issued pair in this exact registry instance. Return frozen metadata only:
kind snapshot-read-grant-v1, profile single-snapshot-read-v1, category fs,
actions frozen [read], resourceLabel, origin sim and frozen limits with
readBytes/reservedBytes/readAttempts. No mint, grant parent, mutable budget,
provider or promise of authenticated source/policy origin. Read-only verify is
not a generated guard: its expected binding is a trusted composition argument;
the future library guard must take its fixed context, never caller substitute.

Each method requires its exact sealed handle receiver, even if a method was
borrowed from another handle. Invalid identity returns Promise(error Denied).
All read/close outcomes and error records are frozen ordinary data; returned
Uint8Array contents are owned mutable bytes detached from the retained source.
Read results are kind data/bytes/eof or kind error/error; close is kind closed
or the same error record. Error alphabet stays D21d's exact eight tags.

Implement D21c/D21f v1 ordering unchanged: identity, closed/terminal, request
arity/primitive integer/positive/per-read range, pending Busy, remaining
attempt/byte reservation, then synchronous debit and single-flight transition
before source delegation. No refund/retry/fallback. Sticky EOF still debits
and returns owned empty EOF without delegation. Source/byte/EOF validation and
terminal errors follow D21f; positive short read does not imply EOF. Immutable
memory bytes come only from this root's captured snapshot at the private cursor.

Close identity/arity validation precedes concurrent-read Busy, with no state
change or cancellation on Busy. An idle close logically disables reads before
one cleanup. Store the native close Promise/outcome so repeated valid close
joins it or returns the exact stored success/Io, never performs cleanup twice
or relabels a known failed cleanup successful. Terminal read and cleanup owed
are separate. No hidden timer, deadline, cancel method or never-resolving-source
success. Future native cancellation/orchestration remains independently blocked.

## 4. Explicit private trusted source and owned fault fixtures

The implementation may use a narrow private TrustedSnapshotSource factory and
per-reader source interface. Only the public host's fixed owned-memory source
and this package's trusted test fixtures construct it. Public constructors
accept no arbitrary source/provider. Memory source preparation is pure local
construction, has no host operation and cannot destroy a sibling's backing
bytes on cleanup. Source callbacks are trusted composition code, not untrusted
DATA whose purity/termination is magically verified by a structural interface.

Tests inject owned fixed-mode sources at that internal boundary using normal
explicit dependency injection. Their inert closed enum/finite counters select
normal, short, denied, interrupted, unsupported, Io, no-progress, malformed
result, cleanup failure and held read/cleanup outcomes. No code is evaluated
from plan bytes, user callbacks or environment flags. No public fault-plan
loader/schema is introduced, and unsupported future untrusted plans stay
unsupported. The planned capability-sim package remains separate future work;
private fixture sources are not shipped or library reachable.

Deferred controls belong only to their owned test composition; releasing them
settles the actual pending source Promise. No clock/sleep/limit replacement,
module/global/env/stdstream monkeypatch, process-wide registry or sentinel.
Recording source/cleanup counters prove validation and exhaustion precede
provider work. Test identity/receiver refusals before candidate property reads.
Adapter results are trusted-source data objects; no claim is made that arbitrary
hostile same-realm code or provider proxies are confined by this interface.

## 5. Package, actual compiled instance and negative copies

Use self-contained strict production/test TS configs, own BUILD/BUILD_windows,
README/CHANGELOG and empty required_capabilities.json. Dev compiler/type pins
match the existing reviewed Node/TypeScript lane; runtime/peer/optional/bundled
dependency tables are empty in source and actual packed manifest. Own source
files are ordinary package build inputs; no shared catalog/schema source file
is read by the registry's build/tests. Its hard ceilings are this fixed semantic
profile, while actual admitted configuration wiring remains separate above.

Root/host package exports resolve to actual dist JS/declarations. Production
build includes only src, excluding all fixture/test sources. Static imports/
reexports inside the compiled artifact are relative and closed; reject unknown
bare/dynamic/require resolution in the fixed tested module graph. Exactly one
private registry module resolves on the root-verifier/host-issuer path. Shared
private implementation code necessarily owns both verify and mint; public
export boundaries do not prove a hostile library cannot deep-import it. The
independent source/import/effect checks and fixed generated guard are still
required before library activation, with no fabricated source-closure pass.

Test a real normal npm pack --ignore-scripts artifact into a private directory,
not registry publication. Inspect bounded safe regular-file entries, matching
source/shipped manifest name/version/license/dependencies, required dist entry
files and no test sources/dependencies. Execute a fixed trusted fixture using
that actual unpacked compiled artifact: issue via host, verify via root, and
read/close through the same private instance. Inspect the actual fixed module
graph rather than use a global exported registry ID or sentinel.

Create two actual separate unpacked compiled copies and load both. A handle/
binding from A must fail verification/borrowed-method use in B, even with the
same label/config/source bytes. Query-string reexports that resolve the same
private module are not a duplicate-copy control. No automatic installed-copy,
realm, worker or separately published-library interoperability is claimed.
This finite closed memory artifact fixture is not a qualified artifact-origin
receipt or full #22032 source/build/CI/effect closure. Reuse CAS02/KILN08 for
that later qualification; create no new store/executor/evidence authority.

## 6. Acceptance and known limits

Commit direct tests before runtime code. Exercise exact/one-over hard caps and
root64 issuance cap without shrinking limits, aggregate no-refund replay,
independent roots/cursors/bindings, invalid/borrowed/cloned/proxy/foreign handles,
mutation isolation, partial/empty/sticky EOF, request-before-Busy, concurrent
close Busy, terminal errors/cleanup owed, one cleanup/sticky Io and actual
deferred ordering. Cover absence of forbidden provider work with owned counters.
Validate source/packed metadata and graph/duplicate controls independently.

Run strict production build, all tests/meaningful coverage, new-package
portability/taxonomy/manifest/schema/policy checks and docs/lessons/whitespace.
Use actual audited inventory counts, not guessed increments. Report unreachable
defensive branches honestly. Review exact owned delta and obtain independent
exact-head security review before push; save a verified local bundle while two
main PRs queue. Preserve/restore the borrowed physical warehouse checkout.

Private identity prevents forged engine handles in the supported intact realm;
it does not make the calling JavaScript sandboxed, authenticate program decisions
or eliminate direct host APIs. Static/dependency effects, declared/static/
observed agreement, hostile runtime observation, native/browser acquisition,
authenticated source/tool/artifact/evidence/policy binding, Warrant and F13 all
remain separate blockers. No registry/key/account/enrollment or native SDK action.

## Local integration preparation

This preparation preserves the complete reviewed original normative contract
from 755064b6d7dff322cc0cfa7d0b6c23125fbfeeea. The local integration base is
47f6a16319f35ed7b5d6c1346cc22ad9039e946a, a normal merge of binding-data delivery head
458068eecec5727939cebcffe84f53b4debae1f4 with fetched main
51a7222bf44b0d47fe10f3c9b5ab935bac2fac45. At initial preparation, binding-data PR #22114 was still open; its subsequent
actual merge is recorded below. Preserve
all original runtime/test/package inputs and both modified base inputs exactly;
all incoming main paths remain exact. Repeat the missing-source compiler red
before replaying runtime source, then run ordinary memory/actual packed-copy
controls and independent exact-head review. No generated guard, native/browser
provider, source-origin proof, publication or release qualification is enabled.

## Actual dependency integration

PR #22114 subsequently merged its exact reviewed head
458068eecec5727939cebcffe84f53b4debae1f4 as
ef785f4e2cbfccc7363b23d031c4a4d927e4dfe4. Two fresh GitHub observations
confirmed that head and completed successful native CI gate and Human Languages
Books gate checks. This branch now includes that actual main commit through a
normal merge. The original twenty-four non-spec own inputs and their modes
remain exact; the complete original normative D21h contract is the prefix of
this document. Incoming main content and all generator prerequisites remain
exact. The runtime/provider/guard/source-origin/qualification limits above
continue to apply. Ordinary memory and actual packed-copy controls pass; they
do not certify an arbitrary library, native origin or runtime confinement.
