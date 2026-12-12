# VER35v — Restorable diagnostic bytes through shared CAS02

Work item #21224 under #21161. Reuse public CAS02 Digest/VerifiedCAS and
explicit hash/backend application binding. No new object store or release
policy in CAS core. This profile persists diagnostic objects, not a complete
authenticated source/tool/support closure, build receipt or release decision.

Reusable recording/restoration receives the shared facade explicitly. The
application selects SHA-256 and a caller-granted private held-root FileBackend
or memory/file-like backend. No implicit filesystem provider, listing, deletion,
repair, candidate-selected root or package execution. Insertion may leave
unreferenced objects on failure; never return a root reference until every
object and index has been independently read/verified. This is not a transaction
or crash-durability guarantee. Preserve CAS02's private/cooperative namespace,
ancestor/import/provider trust and manual-interface generation assumptions.

The first closed profile has exactly seven byte roles: archive, diagnostic,
compiled-library, native-validator, subject-stdout, subject-stderr, subject-trace.
Archive and exact diagnostic document at most16MiB each, compiled library512KiB,
native output8MiB and each capture stream1MiB; combined at most64MiB. A chosen
backend must enforce an independent16MiB object-read ceiling before allocation;
the facade does not add a streaming/bounded-get operation. In-memory/provider
substitution retains this trusted bound contract. Metadata budgets are checked
before each delegation, and returned bytes/length/hash are checked again.

Recording snapshots the two explicit input files through existing hardened
bounded readers at the application boundary; reusable code receives immutable
bytes. Strict JSON rejects duplicates, nonfinite values, malformed/deep input.
This initial diagnostic profile uses integer numeric fields only; reject float
literals, including exponent overflow. Compare recomputed structured reports
canonically so booleans/floats cannot alias required integer values.
Require the known schema-v2 installed diagnostic and externally supplied
expected source revision/version. Validate the fixed package and match expected
context to the build record, not the report as its own source authority. Actual
archive bytes must match its reported compressed SHA-256/length. Source/export
admission is recorded rather than re-run by this storage-only boundary.

Verify canonical bounded compiler/native/capture streams and their exact byte
identities. The compiled library must match its linked installed-library role;
native bytes must match linked/captured subject projections. Recompute strict
trace framing, normal-exit consistency and independent startup/filter reports
from actual trace/argv/staged runtime identities, and compare their reported
values. This checks data consistency without authenticating the observer,
compiler, support, artifact source or runtime origins. Keep existing unknowns.

Each CAS role record contains exactly algorithm sha256, lowercase64hex sha256
and exact length. Compare returned CAS addresses against independently computed
expected SHA-256 identities; a wrong algorithm/provider cannot mint a valid
reference. Preflight reads validate selection and existing contents; absence is
allowed before put. After insertion read each object again and verify exact
bytes. Do not overwrite corrupt existing objects or treat them as cache hits.

The canonical compact sorted JSON root index is at most64KiB and contains only
schema ver35-installed-diagnostic-store-v1, fixed unqualified states, expected
context and the exact seven role records. States are eligibility/capability
not-evaluated, receipt not-authenticated and closure diagnostic-objects-only.
Store/verify index last. Return frozen root reference (SHA-256/length), actual
immutable index bytes and frozen role/payload assets for in-process consumers.
The index is an identity, never authorization; do not call a digest-only record
restorable or claim complete release closure.

Cold restore takes the expected root digest/length and expected context from
the caller. Read/verify root, require exact canonical schema/fields/states and
role/aggregate budgets before delegating object reads, then verify every object
and recompute the same cross-stage consistency. Missing/corrupt/unknown/duplicate
or mismatched data refuses with fixed errors and no raw payload/path disclosure.
CLI restore emits metadata only; byte-bearing API remains available. It does
not write restored files to arbitrary paths or acquire execution authority.

Application CLI uses isolated Python and fixed trusted monorepo CAS source.
Record requires explicit diagnostic/artifact/store-root/source/version. Restore
requires explicit root identity/length/store-root/source/version. FileBackend
receives the existing caller-granted root and16MiB object bound; never create a
global/default store. Pure core imports select no native adapter; FileBackend
is imported only in application assembly. No legacy SHA-1 provider is selected.

Tests use inert diagnostic/ELF/trace fixtures and memory/file-like providers,
then explicit temporary native roots. Cover cold restore, missing/corrupt bytes,
wrong algorithm/provider, context/role/cross-stage drift, strict canonical root,
bounds before reads, partial insertion and immutable returned assets. Separately
persist/restore the actual installed diagnostic locally. Independent security
review before push. F13 stays unavailable. Full static/generated interfaces,
authenticated complete closure, KILN07 action bindings, Warrant and hardware
approval remain requirements. No registry/account/key operation.
