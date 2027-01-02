# NN38b — Full-roster grouped Rust paged state

`GroupedPagedState<B: Backing>` commits one complete generation of the pages
described by NN38a's existing `Profile`. The host supplies the storage session
and computes the numerical update. This boundary supports a dense training
step that needs its previous weights while updating each tile.

## Request and working set

A grouped store has its own initialize and open methods. Its update accepts
`GroupRequest { sequence, fingerprint }`. The roster is every page in
the immutable profile, in ascending order. The request identity and the
training/data profile have the same caller-defined meanings as NN38a.

`update_all` lends a temporary `Group` to an outer callback.
`Group::with_previous_weights` validates and lends a weights prefix from
the captured previous manifest, including after that page's future bank is
staged. `Group::transform_next` reads the full previous page at the next
index, lends the private weights and optimizer slices, validates finite
output, and stages the pair at the next revision. A page borrow finishes
before the next page operation.

Each successful stage counts toward the roster once. Previous-page reads
leave the roster count unchanged. Even a page whose numerical payload
stays the same needs a fresh stage in V2. Use NN38a for a selected-page
update that carries the remaining pages forward. Publication requires every fresh stage
and a successful return from the outer callback. The store reports an
incomplete roster as a typed error. An extra stage, failed page access,
callback refusal, nonfinite value or reported stage error aborts the
attempt. A callback that catches a group operation's failure or unwind
cannot continue that attempt. Numeric work retains one encoded page and
at most two decoded vectors, within NN38a's bounds. Metadata is bounded
by the same 256 pages. The host owns external callback effects and any
publication of auxiliary results such as input adjoints.

## Records and compatibility

New grouped stores use version 2 of the `NVSTATE1` manifest. It has the same
length, profile identities, little-endian table and SHA-256 integrity fields
as NN38a. Use 65,534 in the last-page field for a committed group and
65,535 for an empty cursor. A zero cursor has a zero request fingerprint.
Every per-page revision equals the global cursor. On a group commit, each
page and the cursor advance by one.

The `NVPAGE01` records retain page version 1, the index and revision tags,
fixed extents, both integrity checks and the two-bank parity rule. V1 and
V2 opens are separate and each rejects the other version. The existing
selected-page API and V1 revision invariant apply to V1 stores. A new V2
store starts with grouped initialization.

## Publication and recovery

The previous manifest remains authoritative until publication. Its pages
occupy the opposite banks from the proposed revisions. Each new attempt
rewrites the inactive banks it stages, including any apparently complete
files left by a failed attempt. Presence of an inactive file confers no
receipt. The store calls the backing's whole-manifest publication once,
after the complete roster and final callback validation.

The existing backing reports success, definitive refusal or an unresolved
outcome. A refusal permits another attempt against the previous manifest.
Unresolved publication latches the store until reopen. A fresh session
reads the authoritative manifest. An exact duplicate at the durable cursor
matches the group kind and fingerprint and acknowledges without a page
read or callback. Older requests, gaps and mismatched fingerprints are
refused before page I/O. The injected backing supplies one exclusive
session and owns physical durability.
