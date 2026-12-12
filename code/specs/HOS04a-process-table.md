# HOS-04a — Profile-neutral process table

## Status and provenance

This document defines the first public HOS-04a v1 contract and its new
`process-table-v1` fixture corpus. It is a fresh reconstruction. The earlier
private HOS-04a draft and fixture bytes were not present in the public
repository or recovered object stores, so this v1 has new independently
derived examples and a new digest. It does not claim byte compatibility with
the unavailable historical fixture.

## Purpose and boundary

The process table stores stable process identities, an optional parent
identity, one caller-owned state label, and an optional exit result. It is a
bounded deterministic data component. It does not choose which process runs
or when a process is ready.

`created`, `ready`, `running`, and `blocked` are stored labels. In particular,
the default `created` label is not a scheduler enqueue. The table permits a
caller to set any nonterminal label from any other nonterminal label; a
profile owns whether such a transition is meaningful. `exited` is terminal
within one table epoch. The table never deletes or reaps a record. It never
reuses a PID before explicit reset.

Fork/exec/wait/kill, child lists, zombie/reap policy, signals, scheduling,
syscalls, CPU time, descriptors, address spaces, interrupts, machine ticks,
and host services are outside this component. A parent PID is only a
historical relationship to a previously allocated record; it creates no child
list or lifecycle policy. A parent may already be exited when a later record
names it.

## Configuration and state

Construction requires `capacity` and `pidLimit`:

- `capacity` is an integer from 1 through 10,000.
- `pidLimit` is an integer from 1 through 9,007,199,254,740,991.
- Both are interoperable safe integers. Booleans are not integers for this
  contract. A JSON number written with a decimal point or exponent is accepted
  for these fields only when its exact mathematical value is integral and in
  range (`1`, `1.0`, and `1e0` denote the same value).

The public constructor takes both fields explicitly. A missing, wrongly typed,
boolean, fractional, or out-of-range constructor value raises
`E_INVALID_CAPACITY` or `E_INVALID_PID_LIMIT`; it creates no usable table. If
both values are invalid, `capacity` is checked first. The Python constructor
accepts `int` values only (with `bool` explicitly excluded); the external
fixture decoder first canonicalizes exact integral JSON number tokens to
integers. It does not coerce numeric strings.

The initial table has no records and `nextPid = 1`. Successful creation
allocates the next contiguous PID, starting at 1. Parent PIDs are either null
or identify an existing record with a smaller PID. Records are retained in
ascending PID order until reset.

The configured capacity and PID limit are independent. If the table is full
before the PID limit, `nextPid` still reports the next sequential PID while
creation is denied for capacity. When the last permitted PID has been
allocated, `nextPid` is null. Capacity must not exceed 10,000 so a simple
record set remains comfortably inside the shared JSON node bound; large exit
results can still make a candidate snapshot exceed that bound and are rejected
atomically.

## Operations and validation

Every request is a plain JSON object with exactly the keys shown here. Unknown,
missing, or wrongly typed keys are malformed requests.

```json
{"kind":"create","parentPid":null}
{"kind":"setState","pid":1,"state":"blocked"}
{"kind":"exit","pid":1,"result":{"status":0}}
{"kind":"reset"}
```

`create` accepts a null parent or a positive safe integer naming an existing
record. It creates the new record in state `created` with a null exit result.
`setState` accepts one of `created`, `ready`, `running`, or `blocked`. It may
set the current label to the same value; the emitted effect records the
requested label. `exit` accepts any JSON result, including null, and changes a
non-exited record to `exited`. `reset` clears every record and restarts the
allocator at PID 1 without changing configuration.

An unknown or wrongly typed `state` is malformed and raises
`E_INVALID_REQUEST` before the table looks up the requested PID. A well-formed
state request then checks PID existence before terminal-state denial.

For `create`, a non-null `parentPid` must be a positive safe integer. Zero,
negative, boolean, fractional, and out-of-range values are malformed and raise
`E_INVALID_REQUEST`; a positive safe integer not present in the table is the
semantic `E_PARENT_UNKNOWN`. For `setState` and `exit`, `pid` has the same
positive-safe-integer domain: out-of-domain values raise `E_INVALID_REQUEST`
before lookup, while an in-domain but unallocated PID raises `E_PID_UNKNOWN`.
Thus malformed PID domains take precedence over unknown or exited-record
checks.

The table validates shape, JSON normalization, and numeric domains before
semantic checks. A malformed request raises `E_INVALID_REQUEST`. For a
well-formed `create`, validation then checks parent existence, PID exhaustion,
and capacity, in that order. Its semantic errors are `E_PARENT_UNKNOWN`,
`E_PID_EXHAUSTED`, and `E_CAPACITY_EXHAUSTED`. For `setState` and `exit`, the
table checks PID existence before checking whether its record is already
exited; the error codes are `E_PID_UNKNOWN` and `E_PROCESS_EXITED`.

These are typed transition failures, not effect-bearing denials. A failed
operation returns no effect and leaves the complete snapshot unchanged. A
request that fails its own shape, number-domain, or HOS03 JSON-bound check
raises `E_INVALID_REQUEST`. A well-formed request whose detached candidate
effect or whole candidate snapshot exceeds an HOS03 JSON bound raises
`E_LIMIT_EXCEEDED`. The latter must be detected before state commit.

This leaf is not itself an HOS03 machine profile; if a later profile wraps it,
the profile must preserve HOS03's distinction between malformed input and a
failed transition rather than inventing a committed rejection effect.

## Effects

Each successful operation returns exactly one detached JSON effect:

```json
{"kind":"process.created","pid":1,"parentPid":null,"state":"created"}
{"kind":"process.state-set","pid":1,"from":"created","to":"blocked"}
{"kind":"process.exited","pid":1,"result":{"status":0}}
{"kind":"process-table.reset","recordsDiscarded":1}
```

Effects are data only. They do not trigger host actions or imply machine ticks.

## JSON bounds and atomic commit

Requests, exit results, effects, snapshots, and candidate snapshots use the
HOS03 finite-JSON boundary: nesting depth at most 64, at most 100,000 JSON
nodes, and at most 1,000,000 UTF-16 code units in each string or object key.
Non-finite numbers, non-JSON Python values, non-string object keys, and
out-of-bound values are rejected. The integer fields named above use their
stricter safe-integer ranges; general finite JSON result numbers follow the
HOS03 JSON value rules. A result number is interpreted using the ordinary
JSON/binary64 numeric model, not as an exact PID-like integer: fractions and
finite values outside the safe-integer range are allowed, but a number that
parses to positive or negative infinity is rejected. Host-language integers
that overflow the finite binary64 range are rejected too; implementations
must not let a conversion overflow escape as an unrelated runtime exception.

An operation is staged on detached candidate records. The implementation
validates the complete candidate snapshot and the returned effect against the
same bounds before replacing live state. Validation failure at any stage
leaves live records, allocator state, and externally returned data untouched.
The caller cannot mutate the table through an input object, effect, record
view, or returned snapshot.

## Snapshot and restore

The canonical snapshot shape is:

```json
{
  "version": 1,
  "config": {"capacity": 4, "pidLimit": 8},
  "nextPid": 3,
  "records": [
    {"pid": 1, "parentPid": null, "state": "exited", "exitResult": null},
    {"pid": 2, "parentPid": 1, "state": "blocked", "exitResult": null}
  ]
}
```

Snapshots have exactly these top-level and record keys. `records` are strictly
ordered and contiguous from PID 1. Each parent is null or a previously
allocated PID. Non-exited records have a null `exitResult`; an exited record
may have any bounded JSON result, including null. The record count may not
exceed either configured limit or `capacity`. `nextPid` is record count plus
one unless the PID limit has been reached, in which case it is null. A full
capacity with unused PIDs does not make `nextPid` null.

`from_snapshot` validates all structural, numeric, and JSON-bound invariants
before constructing a table. It rejects noncanonical or impossible allocator
states rather than repairing them. Any malformed JSON value, invalid shape,
non-finite/out-of-bound payload, or structurally impossible snapshot raises
`E_INVALID_SNAPSHOT`; JSON bounds and exact shape/type checks precede
cross-record and allocator invariants. Restored state is detached from the input.
Calling `snapshot()` returns a fresh detached value in the same canonical
array order.

Snapshot `version` is the exact integer 1; the JSON decoder may accept its
`1.0` or `1e0` spelling only after proving the mathematical value is integral.
Snapshot `config.capacity` and `config.pidLimit` use the same exact-integral
and range rules as constructor/fixture config fields.

## Portable fixture evidence

`code/specs/fixtures/process-table-v1/processes.json` is the canonical,
language-neutral corpus. It is newly authored for this public reconstruction;
its digest is recorded in the fixture README after the JSON and schema are
final. Each case contains a bounded initial config, an exact request sequence,
an expected effect or typed error and full expected snapshot after every
request, plus optional restore checkpoints. The external adapter validates
the document and every case rather than trusting a nonempty list or a
recorded trace.

The fixture also contains `invalidConfigs` and `invalidSnapshots` with their
expected constructor/restore error codes, plus a `snapshotSeeds` section for
valid noncanonical JSON number spellings. Each seed names the parsed canonical
snapshot, then runs an operation suffix and optional restore checkpoint. A
`candidateLimitCases` entry starts from a valid snapshot and attempts an
operation whose complete candidate snapshot crosses the shared node bound;
`snapshotUnchanged: true` means the post-error snapshot must equal the input
snapshot exactly. These boundary cases keep error precedence and commit
atomicity portable without encoding a generated trace as oracle.

To keep the source corpus reviewable, a candidate-limit case uses the
schema-declared `exit-result-null-array` snapshot recipe instead of spelling
out a very large literal array. Its external adapter validates the fixed,
bounded recipe fields before allocation, expands the recipe into the ordinary
snapshot shape, and passes only that expanded JSON value to the native
implementation. For the v1 node-bound case, 99,987 null values produce an
initial snapshot with 99,999 value nodes; `create` adds a record object and
four fields for 100,004 candidate nodes. The adapter verifies those counts,
the `E_LIMIT_EXCEEDED` result, and unchanged post-error snapshot. This is a
fixture encoding rule, not a runtime API or a second expected-state format.

Checkpoint evidence restores the exact expected snapshot with
`from_snapshot`, executes the suffix from that restored table, and compares
each effect and snapshot to both the case oracle and the uninterrupted run.
This is a real state restore and continuation, not a replayed prefix mislabeled
as restoration. Negative cases cover malformed shape and type, invalid parent
and PID, both exhaustion conditions, terminal records, invalid snapshots,
mutation isolation, reset and no-partial-mutation guarantees.

The native package consumes no repository fixture at runtime. Only the
fixture-adjacent external replay adapter reads this JSON. The replay claims
only that the Python implementation follows this portable record-table
contract; it does not claim a Unix process manager or HOS03 tick integration.
