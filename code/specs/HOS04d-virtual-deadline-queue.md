# HOS04d — Virtual Deadline Queue v2

## Status and provenance

This is a new HOS04d contract and corpus identity. The former reviewed timer
implementation and corpus were local-only and are unavailable from the
recovered checkout. This document does not claim byte, API, or behavior
compatibility with that unpublished work. Its language-neutral examples are in
`code/specs/fixtures/virtual-deadline-queue-v2/timers.json`.

## Purpose and boundary

The queue stores timers against an explicit virtual time. It is deterministic
data machinery: it has no host clock, thread, callback, file access, or
scheduler. It does not decide whether a timer should wake a process. An owner
advances virtual time and receives expired timer records in a stable order.

HOS03 logical ticks count machine transitions. They are not elapsed time and
must not advance this queue. A future HOS03 profile may translate an explicit
clock stimulus into an absolute-time `advance` operation; this package has no
runtime dependency on the HOS03 machine or any process-table package.

## Numeric and JSON domains

Configuration, timer IDs, delays, absolute times, and deadlines are exact
integers in the interoperable range `0..=9,007,199,254,740,991` (timer IDs
start at 1; capacity starts at 1). Booleans and numeric strings are not
integers. JSON number tokens such as `1`, `1.0`, and `1e0` denote the same
integer when their exact mathematical value is integral and in range. A
fractional, non-finite, or out-of-range value is `E_INVALID_REQUEST`.
A JSON adapter must preserve enough token precision to test that exact value;
it must not round a fractional token to an integral floating-point value before
validating an operation's integer field.

Timer payloads are copied JSON values: null, booleans, finite binary64 numbers,
strings, arrays, and plain records with string keys. Numeric payloads use
finite binary64 semantics; a parser must reject values that become non-finite,
and canonical copied zero is `0`. An integer payload token outside the safe
integer range is rounded to its nearest binary64 value; implementations reject
it if that conversion is non-finite. Each scalar, array, or record is one JSON
node; record keys are bounded strings but do not count as nodes. Depth starts
at zero for the root and increases once for each containing array or record.
Strings and keys are limited to 1,000,000 UTF-16 code units each. Normalized
JSON is limited to depth 64 and 100,000 nodes. These limits apply to the
complete snapshot envelope, including timer payloads and history, not just each
record separately. An operation result must also fit these structural bounds.
A successful operation must fit both its result and resulting envelope before
it commits. A rejected over-budget candidate leaves queue state and history
unchanged.

## State

Construction requires a `capacity` from 1 through 10,000. A missing, malformed,
boolean, or out-of-range capacity raises `E_INVALID_CAPACITY` before a queue is
created. Initial state is
`now = 0`, `nextTimerId = 1`, no active timers, and empty operation history.
Active timers are sorted by `(deadline, timerId)` in snapshots. Their shape is
`{timerId, deadline, payload}`. Timer IDs are allocated sequentially and are
never reused after cancellation or expiry. The 10,000-operation history limit
makes safe-integer ID exhaustion unreachable from a valid initial state:
`nextTimerId` remains a positive integer, and no `E_TIMER_ID_EXHAUSTED`
result exists in this profile. A snapshot's allocator must equal one plus the
number of committed schedule operations in its replayable history.

The queue also limits history to 10,000 committed operations. If either that
limit or the complete-snapshot JSON limit would be exceeded, the candidate
operation fails atomically with `E_LIMIT_EXCEEDED`.

## Operations

Requests are plain JSON objects with exactly the keys shown. Unknown,
additional, missing, or wrongly typed fields are malformed.

```json
{"kind":"schedule","delay":3,"payload":{"tag":"worker-a"}}
{"kind":"cancel","timerId":1}
{"kind":"advance","to":8}
```

### Schedule

`delay` is a positive safe integer. The deadline is `now + delay`; if that sum
exceeds the safe-integer maximum, the operation fails with
`E_DEADLINE_EXHAUSTED`. The payload is deep-copied JSON data. A successful
request allocates `nextTimerId`, enqueues one timer, advances the ID allocator,
and returns `{timerId, deadline}`. Scheduling never fires a timer inline.

Validation order is request shape and JSON normalization, delay domain, then
deadline overflow and active capacity. Capacity is from construction and
counts active timers. The semantic errors are `E_DEADLINE_EXHAUSTED` followed
by `E_CAPACITY_EXHAUSTED` when both apply.

### Cancel

`timerId` must be a positive safe integer. An active timer is removed and the
operation returns `{timerId, cancelled: true}`. A well-formed ID that is not
active fails with `E_TIMER_UNKNOWN`. Cancellation does not rewind or reuse the
allocator.

### Advance

`to` is a nonnegative safe integer absolute time. A target below `now` fails
with `E_TIME_REVERSED`. Equal time is accepted. Otherwise `now` becomes `to`;
all timers whose deadline is at most `to` expire. The operation returns
`{now, expired}`, where `expired` is ordered by deadline then timer ID and each
item includes its copied payload. There are no zero-delay timers, so an equal-
time advance cannot make a newly scheduled timer expire.

## Results and failure atomicity

Each successful operation returns its defined result and appends the normalized
request to history. History records successful queue operations only; it does
not contain rejected requests or returned results. Each rejected request
returns one stable error code and changes neither `now`, allocator, active
timers, nor history. The error precedence is:

1. Malformed operation shape, JSON normalization, or operation integer-domain
   violations: `E_INVALID_REQUEST`. Invalid constructor capacity is
   `E_INVALID_CAPACITY`; an invalid snapshot is `E_INVALID_SNAPSHOT`.
2. For `schedule`: deadline overflow, then capacity exhaustion.
3. For `cancel`: unknown active ID, `E_TIMER_UNKNOWN`.
4. For `advance`: target earlier than `now`, `E_TIME_REVERSED`.
5. Candidate history/snapshot bounds: `E_LIMIT_EXCEEDED` before commit.

No operation invokes application code or performs an external side effect.

## Snapshot and restore

The versioned snapshot has exactly these fields:

```json
{
  "version": 1,
  "capacity": 4,
  "now": 0,
  "nextTimerId": 1,
  "timers": [],
  "history": []
}
```

Snapshot values and returned payloads are detached copies. Restore rejects an
unknown version, extra or missing envelope keys, invalid bounds, unsorted or
duplicate timer IDs, expired active timers, an inconsistent allocator, or
history that cannot reproduce the stored state, using `E_INVALID_SNAPSHOT`.
It replays successful history from the initial state for the stored capacity,
then compares `now`, allocator, and active timer records before accepting the
snapshot. The restored queue can continue with the same results as an
uninterrupted queue.

The snapshot history is the queue's own operation log. It is not the HOS03
machine's consumed-stimulus history. A wrapper may include queue state in its
profile state, but must preserve the machine's ownership of its own ticks,
pending stimuli, effects, and snapshots.

## Acceptance

The v2 fixture covers stable deadline/tie ordering, cancellation without ID
reuse, explicit monotonic advance, same-time advance, payload copying,
integer-valued decimal/exponent forms, a fractional token adjacent to the
safe-integer limit, safe-integer boundaries, malformed requests, overflow,
capacity, unknown IDs, and failure atomicity. Each
`expected` entry corresponds to the operation at the same zero-based index;
`{"error": code, "unchanged": true}` requires the entire snapshot to equal
its value immediately before that request. `restoreAfter` contains one-based
operation-prefix lengths. At each marked prefix an adapter snapshots and
restores the native queue, then runs the remaining suffix and compares every
result and the final snapshot to uninterrupted execution. The fixture also
carries invalid constructor capacities and compact invalid snapshots; each
must fail with its stated code before exposing a queue. Native implementations
must test payload detachment in unit cases in addition to replaying the shared
corpus. The fixture is evidence input, not an implementation, trace source, or
license to depend on another language's runtime.
