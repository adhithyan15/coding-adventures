# KILN12 — Generated change-checkpoint descriptor

**Status:** Pure checkpoint helper implemented in `ci/change_shards.py`, with
focused byte/admission tests. Application writing, CAS transfer and replay
shortcuts remain outside this increment.

**Builds on:** [KILN07](KILN07-changelog-package-pilot.md), especially its
immutable change shards, pure replay and generated snapshot. Delivery tracking
remains in [#20784](https://github.com/adhithyan15/coding-adventures/issues/20784).

## Scope and purpose

This increment defines one additive pure helper associating every supplied
immutable change shard with the exact existing generated snapshot. The
association makes the supplied byte closure inspectable and transferable.
It provides no replay or processing-speed improvement.

The existing `kiln-declared-package/1` manifest does not supply this contract.
`declared_package.prepare` receives reduced state and current source/SDK/tool
facts, without the original shard collection. Its `history` field is reduced
state, not a shard inventory. It separately writes `compact(state)` as
`snapshot.json` without binding that file's exact byte count and SHA-256.
That manifest also contains host staging paths and requires the selected Go
preparation pipeline. Its schema and behavior remain unchanged.

Reuse the existing `change_shards.replay`, `compact`, `canonical` and `digest`.
Do not introduce another reducer, snapshot representation, hash framework,
store abstraction or package. This increment adds no application CLI writer,
CAS transfer, snapshot loader, suffix replay, cache hit, work skipping,
history deletion, pruning, transaction service, WAL or LSM engine. Generated
artifacts remain uncommitted and all original shards remain retained.

## Pure API and input ownership

The additive API is:

```text
checkpoint(shards, package, *, max_snapshot_bytes, max_descriptor_bytes)
    -> (descriptor_bytes, snapshot_bytes)
```

`shards` must be an exact built-in Python `dict` (`type(shards) is dict`),
with exact built-in `str` keys and exact immutable built-in `bytes` values.
Reject subclasses, custom mappings, iterators, lazy readers and custom
conversion callbacks. Names are logical labels, never native paths or
handles. The caller has already acquired the bytes through its selected
bounded service; the helper performs no acquisition.

The caller must not mutate the input dict during the call. This stability
precondition is not protection against concurrent caller mutation or
arbitrary runtime hooks. During metadata admission, capture references only
to admitted exact strings and immutable bytes in one private stable
collection. Both replay and descriptor generation use that same capture;
do not re-read the original dict after capture. Internal replay-compatible
dicts or sorted row views derive only from the captured records.

`package` must be an exact built-in `str`, nonempty and at most 256
characters. Check that character bound and absence of NUL/CR/LF before
UTF-8 encoding; then require at most 256 encoded bytes. Invalid Unicode
encoding refuses, without replacement or repair. This logical identifier
grants no filesystem authority.

Both output budgets must be exact built-in positive `int` values, excluding
booleans and subclasses. They have no host/environment defaults. Callers
choose them explicitly; this contract specifies no fixture-specific values.

Every supplied key must be exactly `kiln-<64 lowercase hex SHA-256>.json`,
74 ASCII characters/bytes, and match its payload's exact SHA-256. Check
exact string type, 74-character count and the ASCII filename shape before
encoding a name. Reject ordinary Markdown, `_meta.md`, aliases, non-byte
payloads and non-shard names. A dict inherently has unique keys: this helper
cannot detect duplicate source keys already collapsed by its caller.

The application supplies the shard-only collection. Existing replay skips
non-`kiln-` entries; the helper must reject such entries rather than silently
omit them from its inventory. Do not normalize paths or Unicode, reformat
JSON, trim notes, rewrite shards or regenerate them through the recorder.

An empty shard dict is valid, as with existing replay. It describes an empty
supplied history and does not assert that an executable recipe exists.

## Mandatory replay and snapshot preservation

Derive state with existing `replay(captured_shards, package)`, using its
default `allow_forks=False`. Caller-supplied reduced state, snapshots and
history digests cannot substitute for replay. Preserve existing closed JSON
decoding, field/type validation, per-key DAGs, missing/wrong-key predecessor
refusal, cycle detection, explicit joins, tombstones and `@recipe` semantics.
No timestamp, enumeration order or last-writer-wins rule selects a result.
Do not synthesize or delete a recipe.

The helper is language-neutral and requires no Go profile, SDK, source
checkout or current file bytes. It does not substitute for an application's
existing live-file and mode verification before generation or execution.

The returned snapshot is byte-for-byte existing `compact(state)`, including
the `kiln-change-snapshot/1` wrapper and single trailing LF. Existing snapshot
identities, golden vectors and behavior must remain unchanged. No new snapshot
parser or loader is introduced.

## Closed descriptor and content identity

The descriptor has exactly the following fields and nested shapes:

```json
{
  "schema": "kiln-change-checkpoint/1",
  "package": "go/bitset",
  "shards": [
    {"name": "kiln-<sha256>.json", "size": 123, "sha256": "<sha256>"}
  ],
  "snapshot": {"size": 456, "sha256": "<sha256>"}
}
```

The angle-bracket strings and sizes are illustrative, not a golden vector.
Serialize the actual descriptor with existing `canonical(value) + b"\n"`.
The closed schema identifier separates this new document domain. Do not add
a hash prefix or alter existing change, shard, history or snapshot identities.

Every `sha256` is existing `digest(exact_bytes)`, encoded as 64 lowercase hex
characters. Sizes are exact nonnegative byte counts, never text character
counts. The descriptor's own content identity is `digest(descriptor_bytes)`,
including LF; do not embed that identity recursively.

`shards` contains exactly one row for every captured supplied shard, sorted
by its ASCII name. Each row has exactly `name`, `size` and `sha256`; its
digest also occurs in the required filename. Retain this explicit inventory
despite the filename redundancy. The snapshot row has exactly `size` and
`sha256`, covering unchanged snapshot bytes including LF.

Do not add a top-level history digest: the preserved snapshot already
contains `state.history` under the existing replay contract. The descriptor
contains no timestamp, absolute path, SDK fact, signature, signer, storage
mode, availability flag or implementation registry.

Reordering input dict entries produces identical descriptor and snapshot
bytes. Identical structured change records deduplicate as existing replay
does. Changing a shard's note, JSON whitespace or LF changes its ShardID,
history digest, snapshot bytes and descriptor, even when structured ChangeID
and per-key heads remain identical. Notes never become instructions. The
recorder's existing note-strip behavior remains unchanged; this helper does
not invoke the recorder over supplied bytes.

Shard storage mode lies outside this byte-only interface: the helper neither
observes nor normalizes host modes. Structured file values retain their
existing required mode 420 (0644). Tool/action modes and current application
capture/staging rules remain unchanged. Equal file bytes do not authorize
changing a structured mode or dropping a source-path association.

## Input admission and complete-output budgets

Before iterating, admit exact dict type/count (at most 4096 entries), package
and exact positive-integer output budgets. In one bounded capture pass,
validate each exact key/value type, 74-character ASCII name shape, payload
length (at most 1 MiB) and incremental aggregate (at most `MAX_HISTORY`,
16 MiB) before retaining that entry. Do not copy the entire mapping before
admission. Sorting, payload hashing, JSON decoding and inventory serialization
follow complete metadata admission. These are current replay limits, not a
larger history profile.

The caller must bound acquisition before constructing input byte values;
this API cannot undo its caller's allocations. Keep JSON decoding within
admitted byte limits. Parser/depth/JSON failures produce no successful result.
This contract introduces no parser rewrite or token/depth resource profile.
Bounded input bytes do not establish a fixed memory or CPU ceiling.

Output budgets govern the two **complete returned serializations**, including
LF. They do not cap total/peak memory, interpreter allocations, replay work
or existing identity-encoding scratch. Current replay allocates decoded
objects, DAG/group/index structures and canonical ChangeID scratch. Sorting
and serializer iteration also allocate; this helper does not eliminate them
or claim they fit within its output budgets.

Use count-only standard JSON serializer iteration with the same shared
canonical settings as existing `canonical`: `sort_keys=True`,
`separators=(",", ":")`, `ensure_ascii=False`, `allow_nan=False`. Iterate
`JSONEncoder.iterencode` tokens, count each token's UTF-8 bytes and the final
LF, discard chunks and stop on exceeding the relevant budget. Never join or
retain the complete preflight serialization. Per-token strings, their UTF-8
byte representations and sorted-key scratch still allocate. A token can be
as large as an admitted string's encoded/escaped representation. Do not write
a separate string-escape/number formatter or second wire encoder. Invalid
Unicode or serializer failures refuse without a returned pair.

After replay, first measure the unchanged snapshot wrapper value
`{"schema": "kiln-change-snapshot/1", "state": state}` plus LF. Use that
measured size and a fixed lowercase 64-hex placeholder (for example 64 zeroes)
in the snapshot row while measuring the complete descriptor plus LF. Every
actual SHA-256 hex digest has the same encoded length as the placeholder.
Admit **both** final output sizes before calling `compact` or allocating
either complete output byte string.

Then call unchanged `compact(state)`, require its actual length to equal the
measured length, compute existing `digest(snapshot_bytes)`, substitute that
actual digest, encode the descriptor with existing `canonical` plus LF, and
require descriptor measured/actual length equality. Any mismatch refuses.

Current encoders provide no such preflight. A minimal internal factoring of
shared JSON configuration and, if needed, the snapshot wrapper frame may
prevent count/encode drift. Public APIs, encoder behavior and every existing
wire byte remain unchanged; this is no new serialization framework.

Return both immutable byte strings only after all validation and serialization
succeed. Invalid metadata/history, unresolved forks, serialization failure,
budget refusal or measurement mismatch returns no successful pair. The pure
operation has no persistent effects to roll back and defines no external
atomic publication guarantee.

## Closure, retention and authority limits

The logical bundle consists of descriptor bytes, the referenced snapshot and
every inventoried original shard payload. The return need not duplicate
shards: the caller already owns them and must retain them unchanged. Original
Git history and authored shards remain retained authority for replay;
generated artifacts remain uncommitted. There is no tar/container format,
compression, packfile, rewritten shard sequence or physical layout mandate.

Complete inventory means complete for the exact captured supplied dict. It
does not prove the caller supplied every shard in a checkout, branch, remote
or project's lifetime. A dependency-closed subset can replay successfully.
Neither history digests nor byte availability establishes trusted origin,
freshness, global completeness, current-checkout equivalence or authority.

Values, current heads and a history digest cannot validate arbitrary suffix
references to older ancestors, cross-key parents or cycles. Subsequent work
must replay the full original supplied DAG and any appended shards with the
existing reducer. A separately specified validated ancestry index would be
different future work. No snapshot bypass, cache reuse, consumer cutoff,
execution permission, hermeticity, certificate or Warrant claim follows from
this descriptor.

## Effect boundary and existing interfaces

The reusable helper has no ambient filesystem, network, process, standard
stream, environment, clock, randomness, native handle or default-backend
access. It consumes values/bytes and returns bytes; it needs no service
container or new reader/store interface. Concrete backend selection and
bounded source acquisition belong only to an explicitly selected application
boundary. No source capture, file writer, CAS transfer or implicit build/plan
hook is part of this increment.

If future separately specified transfer needs a store, reuse existing
[CAS02](CAS02-reusable-verified-object-store.md) and its narrow operations;
do not create a checkpoint-specific store protocol. Existing CAS02 and
`output_results` protocols are manual bridges. Consumer-bound capability and
interface generation, sealed bindings, independent analysis and runtime
enforcement remain incomplete. This byte-only helper closes none of those
gaps and establishes no host confinement. Any later host binding must declare
actual requirements through the existing capability schema and record its
generation gaps, without silently broadening grants or claiming generated
enforcement exists.

## Acceptance

Focused future checks must preserve existing replay/snapshot behavior and
establish deterministic descriptor bytes under reordered inputs; exact
shard/snapshot size and digest correspondence; note/whitespace identity
behavior; tombstones, recipe chains and explicit joins; refusal of forks,
missing/wrong-key parents and cycles; exact built-in type and bounded metadata
admission; shared captured ownership; and count/encode agreement at both
output-budget boundaries. Check that descriptor-budget failure precedes
complete snapshot serialization as required by the two-budget admission order.

Validate standard-serializer count/encode equivalence for the closed admitted
shapes, including UTF-8/escaping and invalid Unicode refusal, without changing
existing bytes or golden vectors. Pure use must require no host binding and
must not initialize a native backend. No fixture-fit, runtime-conformance,
peak-memory, performance or all-host migration claim is supplied by this
pure-helper increment.
